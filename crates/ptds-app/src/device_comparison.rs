//! Whole source observations only. Calendar chart points, IPC requests, clocks and
//! authorization switches are deliberately not inputs to these computations.
mod record;
#[cfg(feature = "file-engineering")]
pub mod export;
pub use record::{Binding, Owner, oura_main_type, Link, RawField, Reading, Saved, Skipped, project, skipped};

use serde::Serialize;
use std::collections::BTreeSet;

pub const SLEEP: &str = "SLEEP.PERIOD_DURATION";
pub const STEPS: &str = "ACTIVITY.STEPS";
pub const MIN_OVERLAP_MS: i64 = 30 * 60 * 1000;
const TOO_SHORT: &str = "REVIEW_OVERLAP";

/// Provisional engineering screen. A positive intersection alone proves nothing.
/// No substitution of the intersection for either complete sleep measurement.
pub fn overlap(a: (i64, i64), b: (i64, i64)) -> (i64, Option<&'static str>) {
    let length = (a.1 as i128 - a.0 as i128).max(b.1 as i128 - b.0 as i128);
    let n = a.1.min(b.1).saturating_sub(a.0.max(b.0)).max(0);
    let reason = if n == 0 {
        Some("DISJOINT")
    } else if n < MIN_OVERLAP_MS || 2 * i128::from(n) < length {
        Some(TOO_SHORT)
    } else {
        None
    };
    (n, reason)
}

pub fn score_exclusion(state: Option<&str>) -> Option<&'static str> {
    match state {
        Some("SCORED") => None,
        Some("PENDING_SCORE") => Some("PENDING_SCORE"),
        Some("UNSCORABLE") => Some("UNSCORABLE"),
        _ => Some("SCORE_UNKNOWN"),
    }
}

#[derive(Debug, Serialize)]
pub struct Receipt {
    pub brand: String,
    pub origin: String,
    pub metric: String,
    pub day: String,
    pub request: String,
    pub outcome: String,
    pub received: Option<u32>,
    pub originals: Vec<String>,
    pub skipped: Vec<Skipped>,
    pub sleep_pages_complete: Option<bool>,
}

#[derive(Serialize)]
struct Side<'a> {
    points: Vec<&'a Reading>,
    receipts: Vec<&'a Receipt>,
    selected: Option<usize>,
    reason: Option<&'static str>,
}

impl<'a> Side<'a> {
    fn chosen(&self) -> Option<&'a Reading> {
        self.selected.and_then(|i| self.points.get(i).copied())
    }

    fn eligibility(&self, whoop: bool) -> Result<usize, &'static str> {
        let receipt = match &self.receipts[..] {
            [one] => *one,
            [] => return Err("NO_RECEIPT"),
            _ => return Err("AMBIGUOUS_SOURCE"),
        };
        // A mixed WHOOP page may have retained sleeps that did not project into
        // observations. Never infer a physical absence from its daily summary.
        if whoop && receipt.sleep_pages_complete != Some(true) {
            return Err(if receipt.outcome == "VENDOR_EMPTY" { "NO_SCORED_EVIDENCE" } else { "INCOMPLETE" });
        }
        let mut unresolved = receipt.skipped.iter().filter(|x| !x.nap);
        if let Some(event) = unresolved.next() {
            if unresolved.next().is_some() || self.points.iter().any(|x| x.reason != Some("NAP")) {
                return Err("UNRESOLVED_EPISODES");
            }
            return Err(event.state);
        }
        match receipt.outcome.as_str() {
            "SAVED" | "UNCHANGED" => {}
            "FIELD_MISSING" => return Err("FIELD_MISSING"),
            "VENDOR_EMPTY" if whoop => return Err("NO_SCORED_EVIDENCE"),
            "VENDOR_EMPTY" => return Err("NO_PROJECTED_VALUE"),
            _ => return Err("INCOMPLETE"),
        }
        if self.points.is_empty() || receipt.received.map(|n| n as usize) != Some(self.points.len())
            || self.points.iter().any(|p| p.link.origin != receipt.origin
                || !receipt.originals.contains(&p.link.original))
        {
            return Err("VERSION_OR_COVERAGE");
        }
        let mut eligible = None;
        for (i, point) in self.points.iter().enumerate() {
            match point.reason {
                Some("NAP") => continue,
                Some(reason) => return Err(reason),
                None => {}
            }
            if point.quantity.is_none() { return Err("FIELD_MISSING"); }
            if eligible.replace(i).is_some() { return Err("CONFLICT"); }
        }
        eligible.ok_or("NAP")
    }
}

fn side<'a>(brand: &str, metric: &str, day: &str, points: &'a [Reading],
            receipts: &'a [Receipt], owner: Option<Owner<'_>>) -> Side<'a> {
    let mut side = Side {
        points: points.iter().filter(|p| p.link.brand == brand && p.link.metric == metric
            && p.link.day == day).collect(),
        receipts: receipts.iter().filter(|r| r.brand == brand && r.metric == metric
            && r.day == day).collect(),
        selected: None, reason: None,
    };
    // Remove values and locators BEFORE producing chart, summary, overlap or
    // drill-down data. Ordinary authorized source history remains separate.
    let unavailable = owner.is_none_or(|binding| {
        side.points.iter().any(|p| !binding.owns(p))
            || side.receipts.iter().any(|r| r.skipped.iter().any(|e| !binding.owns_event(r, e)))
    });
    if !unavailable && brand == "WHOOP" && side.receipts.iter().any(|r|r.sleep_pages_complete!=Some(true)) {
        side.points.clear();
        side.reason=Some(if side.receipts.iter().all(|r|r.outcome=="VENDOR_EMPTY") {
            "NO_SCORED_EVIDENCE"
        } else { "INCOMPLETE" });
        side.receipts.clear();
        return side;
    }
    if unavailable {
        side.points.clear();
        side.receipts.clear();
        side.reason = Some("UNMAPPED");
        return side;
    }
    match side.eligibility(brand == "WHOOP") {
        Ok(i) => side.selected = Some(i),
        Err(e) => side.reason = Some(e),
    }
    if side.points.is_empty() && side.receipts.iter().all(|r| r.skipped.is_empty()) {
        side.receipts.clear();
    }
    side
}

#[derive(Serialize)]
struct Daily<'a> {
    day: &'a str,
    a: Side<'a>,
    b: Side<'a>,
    overlap_ms: Option<i64>,
    delta: Option<i64>,
    reason: Option<&'static str>,
}

fn pair(a: &Reading, b: &Reading, sleep: bool, intersection: &mut Option<i64>)
    -> Result<i64, &'static str>
{
    let windows = a.interval.zip(b.interval);
    let screen = if sleep {
        let (x, y) = windows.ok_or("NO_SEGMENT")?;
        let (n, why) = overlap(x, y);
        *intersection = Some(n);
        why
    } else {
        let (x, y) = windows.ok_or("NO_DAY_BOUNDARY")?;
        (x != y).then_some("DIFFERENT_BOUNDARY")
    };
    if let Some(reason) = screen { return Err(reason); }
    let (x, y) = a.quantity.zip(b.quantity).ok_or("FIELD_MISSING")?;
    x.checked_sub(y).ok_or("OUT_OF_RANGE")
}

#[derive(Default, Serialize)]
struct Total<'a> {
    dates: Vec<&'a str>,
    sum: i64,
    n: usize,
}

impl<'a> Total<'a> {
    fn add(&mut self, day: &'a str, n: i64) -> Option<()> {
        self.sum = self.sum.checked_add(n)?;
        self.dates.push(day);
        self.n += 1;
        Some(())
    }
}

#[derive(Serialize)]
pub struct Panel<'a> {
    metric: &'static str,
    unit: &'static str,
    left: &'static str,
    right: &'static str,
    own_a: Total<'a>,
    own_b: Total<'a>,
    common_a: Total<'a>,
    common_b: Total<'a>,
    difference: Total<'a>,
    absolute_difference: Total<'a>,
    rows: Vec<Daily<'a>>,
}

pub fn compare<'a>(days: &'a [String], points: &'a [Reading], receipts: &'a [Receipt],
                   owner: Option<Owner<'_>>)
    -> Option<Vec<Panel<'a>>>
{
    if days.is_empty() || days.len() > 30 || days.windows(2).any(|w| w[0] >= w[1])
        || days.iter().any(|s| crate::provider_api::date(s).is_err()) {
        return None;
    }
    let mut identities = BTreeSet::new();
    if points.iter().any(|p| !identities.insert(&p.link.id)) { return None; }
    let mut panels = vec![];
    for (metric, unit, right) in [(SLEEP, "ms", "WHOOP"), (STEPS, "count", "GARMIN")] {
        let mut p = Panel {
            metric, unit, left: "OURA", right, own_a: Total::default(), own_b: Total::default(),
            common_a: Total::default(), common_b: Total::default(), difference: Total::default(),
            absolute_difference: Total::default(), rows: vec![],
        };
        for day in days {
            let a = side("OURA", metric, day, points, receipts, owner);
            let b = side(right, metric, day, points, receipts, owner);
            let mut overlap_ms = None;
            let mut delta = None;
            let mut reason = None;
            let (x, y) = (a.chosen(), b.chosen());
            if let Some(x) = x { p.own_a.add(day, x.quantity?)?; }
            if let Some(y) = y { p.own_b.add(day, y.quantity?)?; }
            if let (Some(x), Some(y)) = (x, y) {
                match pair(x, y, metric == SLEEP, &mut overlap_ms) {
                    Ok(n) => {
                        p.common_a.add(day, x.quantity?)?;
                        p.common_b.add(day, y.quantity?)?;
                        p.difference.add(day, n)?;
                        p.absolute_difference.add(day, n.checked_abs()?)?;
                        delta = Some(n);
                    }
                    Err(why) => reason = Some(why),
                }
            } else {
                reason = Some(if a.reason == Some("UNMAPPED") || b.reason == Some("UNMAPPED") {
                    "UNMAPPED"
                } else if metric == STEPS &&
                    (a.reason == Some("NO_DAY_BOUNDARY") || b.reason == Some("NO_DAY_BOUNDARY")) {
                    "NO_DAY_BOUNDARY"
                } else { "SEPARATE" });
            }
            p.rows.push(Daily { day, a, b, overlap_ms, delta, reason });
        }
        panels.push(p);
    }
    Some(panels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_boundaries() {
        let m = 60_000;
        let h = 60 * m;
        assert_eq!(overlap((0,h), (h,h*2)), (0,Some("DISJOINT")));
        assert_eq!(overlap((0,h), (h-m,h*2)), (m,Some(TOO_SHORT)));
        assert_eq!(overlap((0,h/2), (1,h/2+1)), (h/2-1,Some(TOO_SHORT)));
        assert_eq!(overlap((0,h/2), (0,h/2)), (h/2,None));
        assert_eq!(overlap((0,8*h), (4*h,10*h)), (4*h,None));
        assert_eq!(overlap((0,8*h), (4*h+1,10*h)), (4*h-1,Some(TOO_SHORT)));
        assert_eq!(overlap((4*h+1,10*h), (0,8*h)), (4*h-1,Some(TOO_SHORT)));
        assert_eq!(overlap((0,8*h), (h,2*h)), (h,Some(TOO_SHORT)));
    }

    #[test]
    fn unscored_is_not_absence_and_does_not_shift_positions() {
        let mut page = serde_json::json!({"records":[
            {"id":"a","end":"2025-06-01T18:00:00Z","timezone_offset":"+08:00",
             "score_state":"PENDING_SCORE","nap":false},
            {"id":"b","score_state":"SCORED"},
            {"id":"c","end":"2025-06-01T19:00:00Z","timezone_offset":"+08:00",
             "score_state":"UNSCORABLE","nap":false}
        ]});
        let mut retained = skipped(&page, "page-a").unwrap();
        assert_eq!(retained.len(), 2);
        assert_eq!(retained[0].day, "2025-06-02");
        assert_eq!(retained[0].state, "PENDING_SCORE");
        assert_eq!(retained[1].path, "/records/2/score_state");
        assert_eq!(retained[1].vendor_id.as_deref(), Some("c"));
        assert_eq!(retained[1].state, "UNSCORABLE");
        page["records"][0]["timezone_offset"] = serde_json::json!("-00:00");
        assert!(skipped(&page, "page-a").is_none());
        let mut receipt = Receipt {
            brand:"WHOOP".into(), origin:"connection".into(), metric:SLEEP.into(),
            day:"2025-06-02".into(), request:"batch".into(), outcome:"VENDOR_EMPTY".into(),
            received:Some(0), originals:Vec::new(), skipped:Vec::new(), sleep_pages_complete:None,
        };
        // The retained page and both skipped positions have independent evidence.
        for row in &mut retained { row.source_sha256 = "a".repeat(64); }
        let events: Vec<_> = retained.iter().map(|row| serde_json::json!({
            "request":receipt.request,"member":"one","origin":receipt.origin,
            "day":row.day,"source":row.source,"source_sha256":row.source_sha256,
            "path":row.path,"vendor_id":row.vendor_id
        })).collect();
        let binding:Binding=serde_json::from_value(serde_json::json!({
            "space":"s","principal":"one","branch":"b","epoch":"1",
            "purpose":"SYNTHETIC_DEVICE_COMPARISON","status":"CURRENT",
            "not_before":"2025-06-01T00:00:00Z","expires_at":"2025-08-01T00:00:00Z",
            "facts":[],"unscored":events
        })).unwrap();
        let ctx=crate::commands::Context {space:"s".into(),principal:"one".into(),
            branch:"b".into(),epoch:"1".into(),session:"test".into(),generation:"1".into()};
        assert!(binding.current(&ctx,"2025-08-01T00:00:00Z").is_none());
        let owner=binding.current(&ctx,"2025-06-01T00:00:00Z");
        assert!(owner.is_some());
        let check=|r:&Receipt| side("WHOOP", SLEEP, &r.day, &[], std::slice::from_ref(r),owner).reason;
        assert_eq!(check(&receipt), Some("NO_SCORED_EVIDENCE"));
        receipt.sleep_pages_complete=Some(true);
        receipt.skipped.push(retained.pop().unwrap());
        assert_eq!(check(&receipt), Some("UNSCORABLE"));
        receipt.skipped.push(retained.pop().unwrap());
        assert_eq!(check(&receipt), Some("UNRESOLVED_EPISODES"));
        receipt.sleep_pages_complete=Some(false);
        receipt.outcome="SAVED".into();
        assert_eq!(check(&receipt), Some("INCOMPLETE"));
    }

    #[test]
    fn old_merged_receipts_cannot_specify_a_score_state() {
        for state in [None, Some("VENDOR_EMPTY"), Some("PENDING_OR_UNSCORABLE"), Some("OTHER")] {
            assert_eq!(score_exclusion(state), Some("SCORE_UNKNOWN"));
        }
        assert_eq!(score_exclusion(Some("PENDING_SCORE")), Some("PENDING_SCORE"));
        assert_eq!(score_exclusion(Some("UNSCORABLE")), Some("UNSCORABLE"));
    }
}
