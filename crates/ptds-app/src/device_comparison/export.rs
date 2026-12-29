//! Strict engineering fixture adapter for a saved CSV and saved foreground pages.
//! The chart still uses the existing main-sleep, coverage and intersection rules.
use super::record::{self, Binding, Link, Owner, RawField, Reading};
use super::SLEEP;
use crate::{canonical, commands::Context, single_batch::LocalDays, source::CsvLocation};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SleepPair {
    pub binding: Binding,
    pub file: String,
    pub foreground: String,
    pub csv_subject: String,
    pub page_subject: i64,
    pub from: String,
    pub until: String,
    pub zone: String,
    pub bounds: (String, String),
}

impl SleepPair {
    pub fn owner(&self, ctx: &Context, utc: &str, period: &LocalDays) -> Option<Owner<'_>> {
        if self.csv_subject.is_empty() || self.page_subject <= 0 || self.foreground == self.file
            || self.from != period.window().start_day || self.until != period.window().end_day
            || self.zone != period.zone() || self.bounds != period.bounds().ok()?
        { return None; }
        self.binding.current(ctx, utc)
    }
}

// Only the reviewed small, flat sleep file shape is interpreted. No daily total,
// reconstructed API document, impression of a row based on its value or date,
// or processing of a quoted/multiline field by splitting delimiters.
pub const HEADER: &str = "day,type,id,bedtime_start,bedtime_end,total_sleep_duration,user_id";
pub fn export_row(
    mut link: Link, bytes: &[u8], span: &CsvLocation, saved: &str,
    period: &LocalDays, proof: &SleepPair,
) -> Option<Reading> {
    let lo = span.byte_start.parse::<usize>().ok()?;
    let hi = span.byte_end.parse::<usize>().ok()?;
    let raw = bytes.get(lo..hi)?;
    let text = std::str::from_utf8(raw).ok()?.trim_end_matches(['\r','\n']);
    if text.chars().any(|c| c.is_control() || c == '"') || span.line_start != span.line_end
        || span.kind != "DATA" || link.brand != "OURA" || link.original != proof.file
        || link.metric != SLEEP || link.unit != "s" || link.revision == 0 { return None; }
    let cols: Vec<_> = text.split(',').collect();
    let [day, kind, id, start, end, seconds, subject] = cols.as_slice() else { return None; };
    if *day != link.day || *subject != proof.csv_subject || *seconds != saved || id.is_empty()
        || period.local_date(end).ok()? != *day { return None; }
    period.local_date(start).ok()?;
    let interval = record::bounds(start, end).ok()?;
    let ms = saved.parse::<i64>().ok()?.checked_mul(1000)?;
    if ms <= 0 || ms > interval.1 - interval.0 { return None; }
    link.version = Some(canonical::sha256(raw));
    link.vendor_id = Some((*id).into());
    let nap = matches!(*kind,"late_nap"|"nap");
    if !nap && !record::oura_main_type(Some(kind)) { return None; }
    let member = proof.binding.sleep_member(&link, nap)?;
    Some(Reading {
        link, member: Some(member), interval: Some(interval), value: Some(saved.into()),
        started: Some((*start).into()), ended: Some((*end).into()),
        fields: vec![RawField { path: format!("csv/{}/total_sleep_duration",span.line_start),
            value: saved.into(), unit: "s" }],
        quantity: (!nap).then_some(ms), reason: nap.then_some("NAP"),
    })
}

// Call only after the complete window and exact saved versions have been
// checked. A measured zero survives as evidence, never as an eligible sleep.
// Do not change the general single-source or step-count interpretation of 0.
pub fn night_panel<'a>(
    days: &'a [String], points: &'a mut [Reading], receipts: &'a [super::Receipt],
    owner: Owner<'_>,
) -> Option<super::Panel<'a>> {
    if !owner.binding().covers_sleep(points) { return None; }
    for point in points.iter_mut() {
        match (point.reason, point.quantity) {
            (Some("NAP"), None) => {}
            (None, Some(0)) if point.link.brand == "WHOOP" => {
                point.reason = Some("ZERO_SLEEP_DURATION");
            }
            (None, Some(n)) if n > 0 => {}
            _ => return None,
        }
    }
    let mut panel = super::compare(days, points, receipts, Some(owner))?.into_iter().next()?;
    for night in &mut panel.rows {
        // A missing CSV line is known only for this fully verified file.
        // Missing WHOOP day receipts or conflicting versions are not missing values.
        if night.a.reason == Some("NO_RECEIPT") {
            night.a.reason = Some("NO_FILE_SLEEP_ROW");
        }
        for side in [&night.a, &night.b] {
            if !matches!(side.reason, None | Some("NAP" | "CONFLICT" | "NO_FILE_SLEEP_ROW"
                | "NO_SCORED_EVIDENCE" | "ZERO_SLEEP_DURATION")) { return None; }
        }
        // A conflict concerns the whole night. Retain the per-segment zero
        // reason even when two positive main sleeps were encountered first.
        // Do this only for an already excluded night, after the coverage guards.
        if matches!(night.b.reason, Some("ZERO_SLEEP_DURATION" | "CONFLICT"))
            && night.b.points.iter().filter(|p| p.reason != Some("NAP")).count() > 1
        {
            night.b.reason = Some("CONFLICT");
            night.reason = night.b.reason;
        } else if night.b.reason == Some("ZERO_SLEEP_DURATION") {
            night.reason = night.b.reason;
        } else if night.reason == Some("SEPARATE") && night.a.reason.is_some() != night.b.reason.is_some() {
            night.reason = night.a.reason.or(night.b.reason);
        }
    }
    Some(panel)
}

pub fn night_summary(panel: &super::Panel<'_>) -> serde_json::Value {
    let mean = |total: &super::Total<'_>| (total.n > 0).then(|| serde_json::json!({
        "numerator": total.sum, "denominator": total.n
    }));
    serde_json::json!({
        "selected_nights": panel.rows.len(), "oura_nights": panel.own_a.n,
        "whoop_nights": panel.own_b.n, "common_nights": panel.difference.n,
        "mean_delta_ms": mean(&panel.difference),
        "mean_absolute_delta_ms": mean(&panel.absolute_difference)
    })
}
