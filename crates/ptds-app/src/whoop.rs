//! WHOOP v2 resource projections. Each fetch belongs to one already authorized
//! account. This module neither opens connections nor retains response bodies.
#[path = "whoop_projection.rs"]
pub(crate) mod projection;
pub use projection::CycleInterval;
use crate::{Error, Result, provider_api::{MAX_PAGE_BYTES, MAX_PAGES, MAX_TOTAL_BYTES}, time_profile};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Resource { Sleep, Cycle }

/// WHOOP queries use instants. A cycle or sleep may straddle either end.
pub struct QueryPeriod {
    start: OffsetDateTime,
    end: OffsetDateTime,
}

impl QueryPeriod {
    pub fn new(start: &str, end: &str) -> Result<Self> {
        let start = instant(start)?;
        let end = instant(end)?;
        if start >= end {
            return Err(Error::new("PROVIDER_INTERVAL"));
        }
        Ok(Self { start, end })
    }

    pub fn wire(&self) -> Result<(String, String)> {
        Ok((self.start.format(&Rfc3339).map_err(|_| invalid())?,
            self.end.format(&Rfc3339).map_err(|_| invalid())?))
    }

    pub fn overlaps(&self, event: &Event) -> bool {
        event.start < self.end && event.end.is_none_or(|end| end > self.start)
    }
}

impl Resource {
    pub const fn path(self) -> &'static str {
        match self { Self::Sleep => "/developer/v2/activity/sleep", Self::Cycle => "/developer/v2/cycle" }
    }
    pub const fn scope(self) -> &'static str {
        match self { Self::Sleep => "read:sleep", Self::Cycle => "read:cycles" }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SleepScore { Pending, Unscorable, Scored { asleep_ms: u64, in_bed_ms: u64 } }

#[derive(Debug, PartialEq, Eq)]
pub enum Measurement {
    Sleep { id: String, cycle_id: i64, nap: bool, score: SleepScore },
    Cycle { id: i64, steps: Option<u64> },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Event {
    pub measurement: Measurement,
    pub start: OffsetDateTime,
    pub end: Option<OffsetDateTime>,
    pub offset_minutes: i16,
    pub updated_at: OffsetDateTime,
}

#[derive(Deserialize, Serialize)]
struct Page<T> { records: Vec<T>, next_token: Option<String> }
#[derive(Deserialize, Serialize)]
struct Period {
    user_id: i64, start: String, end: Option<String>, timezone_offset: String, updated_at: String,
}
#[derive(Deserialize, Serialize)]
struct Sleep {
    #[serde(flatten)] period: Period,
    id: String, cycle_id: i64, nap: bool, score_state: String, score: Option<Score>,
}
#[derive(Deserialize, Serialize)]
struct Score { stage_summary: Stages }
#[derive(Deserialize, Serialize)]
struct Stages {
    total_in_bed_time_milli: u64, total_light_sleep_time_milli: u64,
    total_slow_wave_sleep_time_milli: u64, total_rem_sleep_time_milli: u64,
}
#[derive(Deserialize, Serialize)]
struct Cycle { #[serde(flatten)] period: Period, id: i64, step_count: Option<u64> }

/// A commercial sleep grant retains only the declared projection. Project before a page
/// can enter a CompleteWindow. The vendor envelope and unrelated measurements stay transient.
pub fn projected_sleep_page(raw:&[u8]) -> Result<Vec<u8>> {
    if raw.len()>MAX_PAGE_BYTES {return Err(Error::new("PAGE_BYTE_LIMIT"));}
    let page:Page<Sleep>=serde_json::from_slice(raw).map_err(|_|invalid())?;
    if page.records.len()>25 {return Err(Error::new("RECORD_LIMIT"));}
    serde_json::to_vec(&page).map_err(|_|invalid())
}

fn invalid() -> Error { Error::new("WHOOP_V2_INVALID_RECORD") }
fn instant(s: &str) -> Result<OffsetDateTime> {
    OffsetDateTime::parse(s, &Rfc3339).map_err(|_| invalid())
}
/// Check the whole single-read projection, even records omitted from metrics.
/// Both endpoints must be inside the reviewed local dates. A page can overlap
/// the query even when an episode starts before it. Leave historical replay alone.
/// The wake date must agree both locally and at the event's recorded offset.
pub fn foreground_account(batch: &crate::provider_api::CompleteWindow,
    period: &crate::single_batch::LocalDays, expected: Option<i64>) -> Result<i64>
{
    if batch.provider() != "WHOOP" || &batch.plan().window != period.window() {
        return Err(Error::new("PROVIDER_BINDING"));
    }
    let mut owner = None;
    for page in batch.pages() {
        if page.collection != crate::provider_api::Collection::Sleep { return Err(invalid()); }
        let input: Page<Sleep> = serde_json::from_slice(&page.raw).map_err(|_| invalid())?;
        for sleep in input.records {
            let account = *owner.get_or_insert(sleep.period.user_id);
            period.local_date(&sleep.period.start)?;
            let local = period.local_date(sleep.period.end.as_deref().ok_or_else(invalid)?)?;
            let event = sleep.into_event(expected.unwrap_or(account))?;
            if wake_date(&event)?.to_string() != local {
                return Err(Error::new("LOCAL_WAKE_DAY_CONFLICT"));
            }
        }
    }
    owner.ok_or_else(|| Error::new("VENDOR_EMPTY"))
}

/// A changed WHOOP projection must move forward on the vendor's own clock.
pub fn check_sleep_revision(previous: Option<&str>, next: Option<&str>) -> Result<()> {
    let previous=instant(previous.ok_or_else(invalid)?)?;
    let next=instant(next.ok_or_else(invalid)?)?;
    match next.cmp(&previous) {
        std::cmp::Ordering::Greater => Ok(()),
        std::cmp::Ordering::Equal => Err(Error::new("WHOOP_SLEEP_REVISION_CONFLICT")),
        std::cmp::Ordering::Less => Err(Error::new("WHOOP_SLEEP_REVISION_STALE")),
    }
}
impl Period {
    fn event(self, owner: i64, measurement: Measurement) -> Result<Event> {
        if owner <= 0 || self.user_id != owner { return Err(Error::new("WHOOP_ACCOUNT_MISMATCH")); }
        let start = instant(&self.start)?;
        let end = self.end.as_deref().map(instant).transpose()?;
        if end.is_some_and(|e| e <= start) { return Err(invalid()); }
        Ok(Event { measurement, start, end, offset_minutes: time_profile::offset(&self.timezone_offset)?,
            updated_at: instant(&self.updated_at)? })
    }
}
impl Sleep {
    fn into_event(self, owner: i64) -> Result<Event> {
        if self.cycle_id <= 0 || self.period.end.is_none() || self.id.len() != 36 ||
            !self.id.bytes().enumerate().all(|(i,c)| if matches!(i,8|13|18|23) {c==b'-'} else {c.is_ascii_hexdigit()}) {
            return Err(invalid());
        }
        let score = match (self.score_state.as_str(), self.score) {
            ("PENDING_SCORE", None) => SleepScore::Pending,
            ("UNSCORABLE", None) => SleepScore::Unscorable,
            ("SCORED", Some(score)) => {
                let s = score.stage_summary;
                let asleep_ms = s.total_light_sleep_time_milli.checked_add(s.total_slow_wave_sleep_time_milli)
                    .and_then(|v| v.checked_add(s.total_rem_sleep_time_milli)).ok_or_else(invalid)?;
                if asleep_ms > s.total_in_bed_time_milli { return Err(invalid()); }
                SleepScore::Scored { asleep_ms, in_bed_ms: s.total_in_bed_time_milli }
            }
            _ => return Err(invalid()),
        };
        let event=self.period.event(owner, Measurement::Sleep { id: self.id.to_ascii_lowercase(), cycle_id: self.cycle_id, nap: self.nap, score })?;
        if let Measurement::Sleep { score: SleepScore::Scored {in_bed_ms,..}, .. } = &event.measurement {
            let end = event.end.ok_or_else(invalid)?;
            if i128::from(*in_bed_ms) > (end-event.start).whole_milliseconds() {
                return Err(Error::new("PROVIDER_DURATION_CONFLICT"));
            }
        }
        Ok(event)
    }
}

/// Keep the locator into the original v2 page even when a neighbouring sleep
/// has not been scored. The engineering transport supplies the expected account
/// on receipt; Store reconstruction parses the very same persisted bytes.
pub fn store_sleep_page(
    raw: &[u8],
    mut expected_account: Option<i64>,
    window: &crate::provider_api::Window,
) -> Result<(Vec<crate::provider_api::Record>, Option<String>)> {
    store_bound_sleep_page(raw, &mut expected_account, window, &mut SleepIds::default())
}

/// One fetch, not one page or wake date. A pending event occupies its identity
/// even though it will not generate an observation. A new request starts fresh.
#[derive(Default)]
pub(crate) struct SleepIds {
    seen: HashSet<String>,
    committed_foreground: bool,
}
impl SleepIds {
    pub(crate) fn committed_foreground() -> Self {
        Self { committed_foreground: true, ..Self::default() }
    }
    pub(crate) fn observe(&mut self, measurement: &Measurement) -> Result<()> {
        if let Measurement::Sleep { id, score, .. } = measurement {
            // The original foreground projection counted only scored observations.
            // Keep validating every row, including identity, interval and wake day.
            if self.committed_foreground && !matches!(score, SleepScore::Scored { .. }) { return Ok(()); }
            if !self.seen.insert(id.clone()) { return Err(Error::new("DUPLICATE_VENDOR_ID")); }
        }
        Ok(())
    }
}

// Both the transient reader and the retained projection use the event's own
// local end date. A corrected offset can change the day even for equal instants.
fn wake_date(event: &Event) -> Result<time::Date> {
    let offset = time::UtcOffset::from_whole_seconds(i32::from(event.offset_minutes) * 60)
        .map_err(|_| invalid())?;
    event.end.and_then(|end| end.checked_to_offset(offset)).map(|end| end.date()).ok_or_else(invalid)
}

/// The caller keeps the account binding across pages, including unscored rows.
pub(crate) fn store_bound_sleep_page(
    raw: &[u8], owner: &mut Option<i64>, window: &crate::provider_api::Window, ids: &mut SleepIds,
) -> Result<(Vec<crate::provider_api::Record>, Option<String>)> {
    use crate::provider_api::{Collection, Record};
    if raw.len() > MAX_PAGE_BYTES { return Err(Error::new("PAGE_BYTE_LIMIT")); }
    let page: Page<serde_json::Value> = serde_json::from_slice(raw).map_err(|_| invalid())?;
    if page.records.len() > 25 { return Err(Error::new("RECORD_LIMIT")); }
    let next_token = page.next_token.filter(|t| !t.is_empty());
    if next_token.as_ref().is_some_and(|t| t.len() > 1024 || t.chars().any(char::is_control)) {
        return Err(Error::new("PROVIDER_CURSOR"));
    }
    let mut mapped = Vec::new();
    for (index, value) in page.records.into_iter().enumerate() {
        let sleep: Sleep = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
        let account = *owner.get_or_insert(sleep.period.user_id);
        let event = sleep.into_event(account)?;
        ids.observe(&event.measurement)?;
        let day = wake_date(&event)?.to_string();
        let Measurement::Sleep { id, nap, score, .. } = event.measurement else { return Err(invalid()); };
        let end = event.end.ok_or_else(invalid)?;
        window.contains(&day)?;
        let SleepScore::Scored { asleep_ms, .. } = score else { continue; };
        let seconds = if asleep_ms % 1000 == 0 {
            (asleep_ms / 1000).to_string()
        } else {
            format!("{}.{:03}", asleep_ms / 1000, asleep_ms % 1000).trim_end_matches('0').to_owned()
        };
        mapped.push(Record {
            vendor_id: id, vendor_day: day, collection: Collection::Sleep,
            content_version: crate::canonical::sha256(&serde_json::to_vec(&value).map_err(|_| invalid())?),
            json_pointer: format!("/records/{index}"), metric_id: "SLEEP.PERIOD_DURATION".into(),
            cycle_interval: None, value: Some(seconds), unit: "s".into(), sleep_type: Some(if nap { "nap" } else { "main" }.into()),
            provider_timestamp: Some(event.updated_at.format(&Rfc3339).map_err(|_| invalid())?),
            bedtime_start: Some(event.start.format(&Rfc3339).map_err(|_| invalid())?),
            bedtime_end: Some(end.format(&Rfc3339).map_err(|_| invalid())?),
        });
    }
    Ok((mapped, next_token))
}

fn merge_events(events: Vec<Event>) -> Result<Vec<Event>> {
    let mut indexes = HashMap::<String, usize>::new();
    let mut unique = Vec::<Event>::new();
    for event in events {
        let id = match &event.measurement {
            Measurement::Cycle { id, .. } => id.to_string(),
            Measurement::Sleep { id, .. } => id.clone(),
        };
        if let Some(index) = indexes.get(&id) {
            let saved = &mut unique[*index];
            // A new score can update one event in this transient reader. Do
            // not fold distinct wake dates into it in either arrival order.
            if matches!(event.measurement, Measurement::Sleep { .. })
                && wake_date(saved)? != wake_date(&event)? {
                return Err(Error::new("DUPLICATE_VENDOR_ID"));
            }
            if saved.updated_at == event.updated_at && *saved != event {
                return Err(Error::new("WHOOP_EVENT_CONFLICT"));
            }
            if saved.updated_at < event.updated_at { *saved = event; }
        } else {
            indexes.insert(id, unique.len());
            unique.push(event);
        }
    }
    Ok(unique)
}

/// Returns a complete collection or an error. The caller can recheck the
/// connection generation in the transport and again before its Store commit.
pub fn fetch(
    resource: Resource, account: i64, scopes: &[&str],
    mut next_page: impl FnMut(Resource, Option<&str>) -> Result<Vec<u8>>,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<Event>> {
    if account <= 0 || !scopes.contains(&resource.scope()) { return Err(Error::new("PROVIDER_SCOPE_DENIED")); }
    let mut events = Vec::new();
    let mut seen = HashSet::new();
    let mut token: Option<String> = None;
    let mut bytes = 0;
    for _ in 0..MAX_PAGES {
        if cancelled() { return Err(Error::new("CANCELLED")); }
        let body = next_page(resource, token.as_deref())?;
        if cancelled() { return Err(Error::new("CANCELLED")); }
        if body.len() > MAX_PAGE_BYTES { return Err(Error::new("PAGE_BYTE_LIMIT")); }
        bytes += body.len();
        if bytes > MAX_TOTAL_BYTES { return Err(Error::new("WINDOW_BYTE_LIMIT")); }
        token = match resource {
            Resource::Sleep => {
                let p: Page<Sleep> = serde_json::from_slice(&body).map_err(|_| invalid())?;
                if p.records.len() > 25 { return Err(Error::new("RECORD_LIMIT")); }
                for r in p.records { events.push(r.into_event(account)?); }
                p.next_token
            }
            Resource::Cycle => {
                let p: Page<Cycle> = serde_json::from_slice(&body).map_err(|_| invalid())?;
                if p.records.len() > 25 { return Err(Error::new("RECORD_LIMIT")); }
                for r in p.records {
                    if r.id <= 0 { return Err(invalid()); }
                    events.push(r.period.event(account, Measurement::Cycle { id: r.id, steps: r.step_count })?);
                }
                p.next_token
            }
        };
        match token.as_deref() {
            None | Some("") => return merge_events(events),
            Some(s) if s.len() > 4096 || s.chars().any(char::is_control) => return Err(Error::new("PROVIDER_CURSOR")),
            Some(s) if !seen.insert(s.to_owned()) => return Err(Error::new("CURSOR_LOOP")),
            _ => {}
        }
    }
    Err(Error::new("PAGE_LIMIT"))
}
