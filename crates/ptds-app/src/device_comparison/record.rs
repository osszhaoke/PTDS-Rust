//! Evidence normalization. A witness describes an isolated fixture, never authority.
//! The Store determines access, latest version, nature and page eligibility.
use super::{SLEEP, STEPS, score_exclusion};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::{OffsetDateTime, Time, UtcOffset, format_description::well_known::Rfc3339};

/// These are authored statements about isolated fixtures. The current Store
/// principal is the only possible subject. Neither a row nor a pair elects it.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    space: String,
    principal: String,
    branch: String,
    epoch: String,
    purpose: String,
    status: String,
    not_before: String,
    expires_at: String,
    facts: Vec<Fact>,
    unscored: Vec<Unscored>,
}

/// No observation exists for an unscored WHOOP event. Its exact retained
/// position needs its own subject evidence, never an adjacent row's binding.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Unscored {
    member: String,
    request: String,
    origin: String,
    day: String,
    source: String,
    source_sha256: String,
    path: String,
    vendor_id: String,
}

/// Borrows the host-side fixture for this read only. Never serialized as a grant.
#[derive(Clone, Copy)]
pub struct Owner<'a>(&'a Binding);

impl Binding {
    pub fn current(&self, context: &crate::commands::Context, utc: &str) -> Option<Owner<'_>> {
        if self.space != context.space || self.principal != context.principal || self.principal.is_empty()
            || self.branch != context.branch || self.epoch != context.epoch
            || self.purpose != "SYNTHETIC_DEVICE_COMPARISON" || self.status != "CURRENT"
            || self.facts.len() + self.unscored.len() > 4096
        { return None; }
        let now = instant(utc).ok()?;
        (instant(&self.not_before).ok()? <= now && now < instant(&self.expires_at).ok()?)
            .then_some(Owner(self))
    }

    #[cfg(feature = "file-engineering")]
    pub(super) fn sleep_member(&self, link: &Link, nap: bool) -> Option<String> {
        let mut facts = self.facts.iter().filter(|f| &f.link == link);
        let f = facts.next()?;
        (facts.next().is_none() && f.member == self.principal
            && f.basis == if nap { "NAP" } else { "MAIN_SLEEP" }).then(|| f.member.clone())
    }

    #[cfg(feature = "file-engineering")]
    pub fn covers_sleep(&self, rows: &[Reading]) -> bool {
        self.unscored.is_empty() && self.facts.len() == rows.len() && !rows.is_empty()
            && rows.iter().all(|row| {
                matches!(row.reason, None | Some("NAP"))
                    && self.sleep_member(&row.link, row.reason == Some("NAP")).is_some()
            })
    }

    pub fn fixture_day(&self, context: &crate::commands::Context, utc: &str) -> Option<&str> {
        self.current(context, utc)?;
        self.facts.iter().filter(|f| f.member == self.principal)
            .map(|f| f.link.day.as_str()).filter(|day| crate::provider_api::date(day).is_ok()).max()
    }
}

impl Owner<'_> {
    pub fn binding(&self) -> &Binding { self.0 }

    pub fn fingerprint(&self) -> Option<String> {
        serde_json::to_vec(self.0).ok().map(|b| crate::canonical::sha256(&b))
    }

    pub fn expires_at(&self) -> &str { &self.0.expires_at }

    pub(super) fn owns(&self, point: &Reading) -> bool {
        point.member.as_deref() == Some(self.0.principal.as_str())
    }

    pub(super) fn owns_event(&self, receipt: &super::Receipt, row: &Skipped) -> bool {
        let mut matches = self.0.unscored.iter().filter(|item| item.request == receipt.request
            && item.origin == receipt.origin && item.day == row.day && item.source == row.source
            && item.source_sha256 == row.source_sha256 && item.path == row.path
            && Some(item.vendor_id.as_str()) == row.vendor_id.as_deref());
        matches.next().is_some_and(|f| f.member == self.0.principal) && matches.next().is_none()
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Fact {
    link: Link,
    member: String,
    basis: String,
    from: Option<String>,
    until: Option<String>,
}

/// Never replace this locator with the analysis date or computed unit.
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub brand: String,
    pub origin: String,
    pub source: String,
    pub source_sha256: String,
    pub original: String,
    pub vendor_id: Option<String>,
    pub version: Option<String>,
    pub id: String,
    pub revision: u32,
    pub day: String,
    pub metric: String,
    pub unit: String,
}

pub struct Saved {
    pub link: Link,
    pub value: Option<String>,
    pub exact: bool,
    pub episode: Option<String>,
    pub started: Option<String>,
    pub ended: Option<String>,
    pub path: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RawField {
    pub path: String,
    pub value: String,
    pub unit: &'static str,
}

#[derive(Debug, Serialize)]
pub struct Reading {
    pub link: Link,
    pub value: Option<String>,
    pub quantity: Option<i64>,
    pub started: Option<String>,
    pub ended: Option<String>,
    pub fields: Vec<RawField>,
    pub reason: Option<&'static str>,
    #[serde(skip)]
    pub(super) member: Option<String>,
    #[serde(skip)]
    pub(super) interval: Option<(i64, i64)>,
}

type Check<T> = Result<T, &'static str>;

fn millis(text: &str) -> Check<i64> {
    let (s, f) = text.split_once('.').unwrap_or((text, ""));
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) || f.len() > 3
        || !f.bytes().all(|c| c.is_ascii_digit()) || text.ends_with('.') {
        return Err("INVALID_VALUE");
    }
    let fraction = format!("{f:0<3}").parse::<i64>().map_err(|_| "INVALID_VALUE")?;
    s.parse::<i64>().ok().and_then(|n| n.checked_mul(1000))
        .and_then(|n| n.checked_add(fraction)).ok_or("OUT_OF_RANGE")
}

fn instant(text: &str) -> Check<OffsetDateTime> {
    if text.ends_with("-00:00") { return Err("OFFSET_UNKNOWN"); }
    let t = OffsetDateTime::parse(text, &Rfc3339).map_err(|_| "INVALID_TIME")?;
    if !t.nanosecond().is_multiple_of(1_000_000) { return Err("SUB_MS"); }
    Ok(t)
}

fn wake(end: OffsetDateTime, raw: &Value) -> Check<String> {
    let raw_offset = raw["timezone_offset"].as_str().ok_or("OFFSET_UNKNOWN")?;
    let m = crate::time_profile::offset(raw_offset).map_err(|_| "OFFSET_UNKNOWN")?;
    let offset = UtcOffset::from_whole_seconds(i32::from(m) * 60).map_err(|_| "OFFSET_UNKNOWN")?;
    Ok(end.checked_to_offset(offset).ok_or("INVALID_TIME")?.date().to_string())
}

pub(super) fn bounds(start: &str, end: &str) -> Check<(i64, i64)> {
    let tick = |s| i64::try_from(instant(s)?.unix_timestamp_nanos()/1_000_000).map_err(|_| "INVALID_TIME");
    let (a, b) = (tick(start)?, tick(end)?);
    if b <= a { return Err("INVALID_TIME"); }
    Ok((a, b))
}

fn civil(day: &str, from: &str, until: &str) -> Check<(i64,i64)> {
    let (a, b) = (instant(from)?, instant(until)?);
    if a.time() != Time::MIDNIGHT || b.time() != Time::MIDNIGHT
        || a.date().to_string() != day || a.date().next_day() != Some(b.date()) {
        return Err("NO_DAY_BOUNDARY");
    }
    bounds(from, until)
}

#[derive(Debug, Serialize)]
pub struct Skipped {
    #[serde(skip)]
    pub source_sha256: String,
    pub day: String,
    pub source: String,
    pub path: String,
    pub vendor_id: Option<String>,
    pub state: &'static str,
    pub nap: bool,
}

/// Inspect only retained, non-scored positions. There is no corresponding
/// observation ID to invent. A merged old summary provides no episode state.
pub fn skipped(page: &Value, source: &str) -> Option<Vec<Skipped>> {
    let mut out = vec![];
    for (i, r) in page["records"].as_array()?.iter().enumerate() {
        let Some(state) = score_exclusion(r["score_state"].as_str()) else { continue };
        // A missing wake day could hide an additional episode on any day of the request.
        let day = wake(instant(r["end"].as_str()?).ok()?, r).ok()?;
        out.push(Skipped { source_sha256: String::new(), day, source: source.into(), path: format!("/records/{i}/score_state"),
            vendor_id: r["id"].as_str().map(str::to_owned), state, nap: r["nap"] == true });
    }
    Some(out)
}

fn root(saved: &Saved, page: &Value) -> Check<String> {
    let link = &saved.link;
    if link.brand == "GARMIN" {
        // The retained source can contain more days than the changed observations.
        // Never use the ordinal of a changed row as an index into the source array.
        let mut matches = page.as_array().ok_or("NO_SOURCE")?.iter().enumerate()
            .filter(|(_, r)| r["calendarDate"] == link.day);
        let i = matches.next().ok_or("NO_SOURCE")?.0;
        if matches.next().is_some() { return Err("CONFLICT"); }
        return Ok(format!("/{i}"));
    }
    let path = saved.path.as_ref().ok_or("NO_SOURCE")?;
    let prefix = if link.brand == "WHOOP" {"/records/"} else {"/data/"};
    let index = path.strip_prefix(prefix).ok_or("NO_SOURCE")?;
    if index.parse::<usize>().ok().map(|n| n.to_string()).as_deref() != Some(index) {
        return Err("NO_SOURCE");
    }
    let r = page.pointer(path).ok_or("NO_SOURCE")?;
    let id = r["id"].as_str().ok_or("NO_SOURCE")?;
    let vendor = link.vendor_id.as_deref().ok_or("NO_SOURCE")?;
    if link.version.as_ref().is_none_or(|v| v.len()!=64)
        || (if link.brand == "WHOOP" { !id.eq_ignore_ascii_case(vendor) } else { id != vendor || r["day"] != link.day }) {
        return Err("SOURCE_MISMATCH");
    }
    Ok(path.clone())
}

/// A supported type is necessary, but does not by itself establish the main sleep.
pub fn oura_main_type(kind: Option<&str>) -> bool { matches!(kind, Some("long_sleep" | "sleep")) }

fn measure(saved: &Saved, page: Option<&Value>, binding: Option<&Binding>, out: &mut Reading)
    -> Check<i64>
{
    let link = &saved.link;
    if link.id.is_empty() || link.original.is_empty() || link.revision == 0 || link.origin.is_empty() { return Err("FIELD_MISSING"); }
    if link.source_sha256.len() != 64 { return Err("NO_SOURCE"); }
    let mut facts = binding.into_iter().flat_map(|v| &v.facts).filter(|f| &f.link == link);
    let witness = facts.next();
    if facts.next().is_some() { return Err("CONFLICT"); }
    if let Some(f) = witness {
        if f.member.trim().is_empty() || f.member.len() > 128 { return Err("UNMAPPED"); }
        out.member = Some(f.member.clone());
    }
    // A known missing reading still needs its own binding. It retains its date,
    // never the prior value and never eligibility to enter a mean.
    if !saved.exact { return Err("FIELD_MISSING"); }
    let value = saved.value.as_deref().ok_or("FIELD_MISSING")?;
    if link.brand == "WHOOP" && link.metric == STEPS { return Err("CYCLE_NOT_CIVIL"); }
    let page = page.ok_or("NO_SOURCE")?;
    let path = root(saved, page)?;
    let raw = page.pointer(&path).ok_or("NO_SOURCE")?;
    let mut number = |suffix: &str, unit| -> Check<i64> {
        let n = raw.pointer(suffix).and_then(Value::as_u64)
            .and_then(|x| i64::try_from(x).ok()).ok_or("FIELD_MISSING")?;
        out.fields.push(RawField { path: format!("{path}{suffix}"), value: n.to_string(), unit });
        Ok(n)
    };
    match (link.metric.as_str(), link.unit.as_str(), link.brand.as_str()) {
        (STEPS, "count", "OURA" | "GARMIN") => {
            let n = number(if link.brand=="OURA" {"/steps"} else {"/totalSteps"}, "count")?;
            if n > i64::from(i32::MAX) || n.to_string() != value { return Err("SOURCE_MISMATCH"); }
            // Preserve the original reading, but count neither own nor common
            // civil days on the strength of an unqualified date label.
            let f = witness.filter(|f| f.basis == "CIVIL_DAY").ok_or("NO_DAY_BOUNDARY")?;
            let (a,b) = f.from.as_ref().zip(f.until.as_ref()).ok_or("NO_DAY_BOUNDARY")?;
            out.interval = Some(civil(&link.day, a, b)?);
            out.started = Some(a.clone());
            out.ended = Some(b.clone());
            Ok(n)
        }
        (SLEEP, "s", "OURA" | "WHOOP") => {
            let (start, end) = saved.started.as_deref().zip(saved.ended.as_deref()).ok_or("NO_SEGMENT")?;
            let window = bounds(start,end)?;
            out.interval = Some(window);
            let n = if link.brand == "OURA" {
                let n = number("/total_sleep_duration","s")?.checked_mul(1000).ok_or("OUT_OF_RANGE")?;
                if matches!(saved.episode.as_deref(), Some("late_nap"|"nap"|"rest")) { return Err("NAP"); }
                if !oura_main_type(raw["type"].as_str()) || saved.episode.as_deref() != raw["type"].as_str()
                    || !witness.is_some_and(|f| f.basis == "MAIN_SLEEP") { return Err("MAIN_UNKNOWN"); }
                if instant(end)?.date().to_string() != link.day
                    || bounds(raw["bedtime_start"].as_str().ok_or("NO_SEGMENT")?,
                              raw["bedtime_end"].as_str().ok_or("NO_SEGMENT")?)? != window {
                    return Err("WAKE_MISMATCH");
                }
                n
            } else {
                if let Some(reason) = score_exclusion(raw["score_state"].as_str()) { return Err(reason); }
                let light = number("/score/stage_summary/total_light_sleep_time_milli","ms")?;
                let deep = number("/score/stage_summary/total_slow_wave_sleep_time_milli","ms")?;
                let rem = number("/score/stage_summary/total_rem_sleep_time_milli","ms")?;
                if raw["nap"] == true || saved.episode.as_deref() == Some("nap") { return Err("NAP"); }
                if raw["nap"] != false || saved.episode.as_deref() != Some("main")
                    || !witness.is_some_and(|f| f.basis == "MAIN_SLEEP") { return Err("MAIN_UNKNOWN"); }
                if wake(instant(end)?,raw)? != link.day
                    || bounds(raw["start"].as_str().ok_or("NO_SEGMENT")?,
                              raw["end"].as_str().ok_or("NO_SEGMENT")?)? != window {
                    return Err("WAKE_MISMATCH");
                }
                let total = light.checked_add(deep).and_then(|x| x.checked_add(rem)).ok_or("OUT_OF_RANGE")?;
                let bed = raw["score"]["stage_summary"]["total_in_bed_time_milli"]
                    .as_u64().ok_or("FIELD_MISSING")?;
                if total as u64 > bed { return Err("SOURCE_MISMATCH"); }
                total
            };
            if n != millis(value)? || n > window.1 - window.0 { return Err("SOURCE_MISMATCH"); }
            Ok(n)
        }
        _ => Err("METRIC_OR_UNIT"),
    }
}

pub fn project(saved: Saved, page: Option<&Value>, binding: Option<&Binding>) -> Reading {
    let mut out = Reading {
        link: saved.link.clone(), value: saved.value.clone(), quantity: None, fields: vec![],
        started: saved.started.clone(), ended: saved.ended.clone(), reason: None,
        member: None, interval: None,
    };
    match measure(&saved, page, binding, &mut out) {
        Ok(n) => out.quantity = Some(n),
        Err(e) => out.reason = Some(e),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_bound_main_sleep_uses_the_oura_interval() {
        let fixture = serde_json::json!({
            "space":"s","principal":"author","branch":"b","epoch":"1",
            "purpose":"SYNTHETIC_DEVICE_COMPARISON","status":"CURRENT",
            "not_before":"2026-11-01T00:00:00Z","expires_at":"2027-01-01T00:00:00Z",
            "facts":[{"link":{"brand":"OURA","origin":"origin","source":"page",
                "source_sha256":"a".repeat(64),"original":"request","vendor_id":"raw",
                "id":"id","version":"b".repeat(64),"revision":1,"day":"2026-11-24",
                "metric":SLEEP,"unit":"s"},"member":"author","basis":"MAIN_SLEEP"}],
            "unscored":[]
        });
        let mut binding: Binding=serde_json::from_value(fixture).unwrap();
        let observe=|binding:&Binding,stored:&str,kind:&str|{
            let start="2026-11-23T23:00:00+08:00";
            let end="2026-11-24T07:00:00+08:00";
            let page=serde_json::json!({"data":[{"day":"2026-11-24","id":"raw","type":kind,
                "total_sleep_duration":24000,"bedtime_start":start,"bedtime_end":end}]});
            let saved=Saved { link:binding.facts[0].link.clone(),value:Some("24000".into()),
                exact:true,episode:Some(stored.into()),started:Some(start.into()),
                ended:Some(end.into()),path:Some("/data/0".into()) };
            project(saved,Some(&page),Some(binding))
        };
        for kind in ["sleep","long_sleep"] {
            assert_eq!(observe(&binding,kind,kind).quantity,Some(24_000_000));
        }
        assert_eq!(observe(&binding,"sleep","long_sleep").reason,Some("MAIN_UNKNOWN"));
        for kind in ["late_nap","nap","rest"] {
            assert_eq!(observe(&binding,kind,kind).reason,Some("NAP"));
        }
        binding.facts[0].basis="UNKNOWN".into();
        for kind in ["sleep","long_sleep"] {
            assert_eq!(observe(&binding,kind,kind).reason,Some("MAIN_UNKNOWN"));
        }
    }

    #[test]
    fn exact_units_and_zoned_midnights() {
        assert_eq!(millis("24300.123"), Ok(24_300_123));
        assert_eq!(millis("0"), Ok(0));
        for invalid in ["", ".2", "1.", "-1", "1.0001", "1e9", "9223372036854775807"] {
            assert!(millis(invalid).is_err());
        }
        let spring = civil("2025-03-09","2025-03-09T00:00:00-05:00","2025-03-10T00:00:00-04:00").unwrap();
        assert_eq!(spring.1-spring.0, 23*3_600_000);
        assert!(civil("2025-03-09","2025-03-09T00:01:00Z","2025-03-10T00:00:00Z").is_err());
        assert!(instant("2025-03-09T00:00:00-00:00").is_err());
    }
}
