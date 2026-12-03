//! Calendar-day contract for the mainland Garmin Personal daily steps endpoint.
use crate::{Error, Result, provider_api::date};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use time::Duration;

pub const ORIGIN: &str = "GARMIN_PERSONAL_CN";
pub const METRIC: &str = "ACTIVITY.STEPS";
pub const KEY_PAGE: &str = "https://connect.garmin.cn/app/settings/personalApiToken";
pub const SERVICE: &str = "https://personal.connectapi.garmin.cn";
pub const TOKEN_PATH: &str = "/personalapitoken-service/personal-api/personal-api-key/token";
pub const DAILY_PATH: &str = "/usersummary-service/stats/steps/daily";
pub const MAX_REQUEST_DAYS: i64 = 28;
pub const MAX_BYTES: usize = 128 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interval {
    pub start: String,
    pub end: String,
}
impl Interval {
    pub fn validate(&self) -> Result<()> {
        let days = (date(&self.end)? - date(&self.start)?).whole_days() + 1;
        if !(1..=MAX_REQUEST_DAYS).contains(&days) {
            return Err(Error::new("GARMIN_PERSONAL_RANGE"));
        }
        Ok(())
    }
}

/// `today` is fixed once per user action. Each inclusive interval starts the day after the last.
pub fn intervals(today: &str, span: u8) -> Result<Vec<Interval>> {
    if !matches!(span, 7 | 14 | 30) {
        return Err(Error::new("GARMIN_PERSONAL_RANGE"));
    }
    let last = date(today)?;
    let mut start = last
        .checked_sub(Duration::days(i64::from(span) - 1))
        .ok_or(Error::new("INVALID_DATE"))?;
    let mut remaining = i64::from(span);
    let mut result = Vec::new();
    while remaining > 0 {
        let count = remaining.min(MAX_REQUEST_DAYS);
        let end = start
            .checked_add(Duration::days(count - 1))
            .ok_or(Error::new("INVALID_DATE"))?;
        let interval = Interval {
            start: start.to_string(),
            end: end.to_string(),
        };
        interval.validate()?;
        result.push(interval);
        remaining -= count;
        if remaining > 0 {
            start = end.next_day().ok_or(Error::new("INVALID_DATE"))?;
        }
    }
    Ok(result)
}

/// Next uncovered calendar dates, newest first. The lower bound is inclusive.
pub fn older_interval(covered_from: &str, start_year: u16) -> Result<Option<Interval>> {
    older_interval_to(covered_from,&format!("{start_year:04}-01-01"))
}
pub fn older_interval_to(covered_from:&str,from:&str)->Result<Option<Interval>> {
    let first=date(from)?;
    let covered = date(covered_from)?;
    if covered <= first { return Ok(None); }
    let end = covered.previous_day().ok_or(Error::new("INVALID_DATE"))?;
    let start = end.checked_sub(Duration::days(MAX_REQUEST_DAYS - 1))
        .ok_or(Error::new("INVALID_DATE"))?.max(first);
    Ok(Some(Interval { start: start.to_string(), end: end.to_string() }))
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Day {
    pub day: String,
    pub steps: Option<u32>,
}

/// Source rows retain the two admitted vendor fields, including their array order and
/// an explicitly null count. The observation projection is unique by calendar day.
pub struct DailyPage {
    days: Vec<Day>,
    source: Vec<serde_json::Value>,
}
impl DailyPage {
    pub fn days(&self) -> &[Day] { &self.days }
    pub fn source(&self) -> &[serde_json::Value] { &self.source }

    /// Earlier callers attest only a date and an optional measured count.
    pub fn from_days(days: &[Day]) -> Self {
        let source = days.iter().map(|d| {
            let mut row = serde_json::json!({"calendarDate": d.day});
            if let Some(steps) = d.steps { row["totalSteps"] = steps.into(); }
            row
        }).collect();
        Self { days: days.to_vec(), source }
    }
}

pub fn daily_steps(bytes: &[u8], interval: &Interval) -> Result<Vec<Day>> {
    Ok(daily_page(bytes, interval)?.days)
}

pub fn daily_page(bytes: &[u8], interval: &Interval) -> Result<DailyPage> {
    interval.validate()?;
    if bytes.len() > MAX_BYTES {
        return Err(Error::new("RESPONSE_LIMIT"));
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct VendorDay {
        calendar_date: String,
        #[serde(default, deserialize_with = "present_count")]
        total_steps: Option<Option<i32>>,
    }
    fn present_count<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<i32>>, D::Error> {
        Option::<i32>::deserialize(d).map(Some)
    }
    let rows: Vec<VendorDay> =
        serde_json::from_slice(bytes).map_err(|_| Error::new("PROVIDER_SCHEMA"))?;
    let mut days = BTreeMap::new();
    let mut source = Vec::with_capacity(rows.len());
    for row in rows {
        date(&row.calendar_date)?;
        if row.calendar_date < interval.start || row.calendar_date > interval.end {
            return Err(Error::new("OUTSIDE_WINDOW"));
        }
        let mut accepted = serde_json::json!({"calendarDate": row.calendar_date});
        if let Some(value) = row.total_steps {
            accepted["totalSteps"] = serde_json::json!(value);
        }
        source.push(accepted);
        let steps = row.total_steps.flatten()
            .map(u32::try_from)
            .transpose()
            .map_err(|_| Error::new("PROVIDER_SCHEMA"))?;
        if let Some(prior) = days.insert(row.calendar_date, steps) {
            if prior != steps {
                return Err(Error::new("GARMIN_PERSONAL_CONFLICT"));
            }
        }
    }
    Ok(DailyPage { days: days.into_iter().map(|(day, steps)| Day {day, steps}).collect(), source })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inclusive_calendar_examples() {
        for (span, first) in [(7, "2026-11-20"), (14, "2026-11-13"), (30, "2026-10-28")] {
            let p = intervals("2026-11-26", span).unwrap();
            assert_eq!(p[0].start, first);
            assert_eq!(p.last().unwrap().end, "2026-11-26");
            if span == 30 {
                assert_eq!(p[0].end, "2026-11-24");
                assert_eq!(p[1].start, "2026-11-25");
            }
        }
        assert_eq!(intervals("2024-03-01", 30).unwrap()[1].start, "2024-02-29");
        assert_eq!(intervals("2026-01-01", 7).unwrap()[0].start, "2025-12-26");
        assert!(intervals("2026-11-26", 28).is_err());
    }
    #[test]
    fn projection_distinguishes_zero_missing_empty_and_conflicts() {
        let w = &intervals("2026-11-26", 7).unwrap()[0];
        let values=daily_steps(br#"[{"calendarDate":"2026-11-25","totalSteps":null},{"calendarDate":"2026-11-26","totalSteps":0},{"calendarDate":"2026-11-26","totalSteps":0}]"#,w).unwrap();
        assert_eq!(values.len(), 2);
        assert_eq!(values[0].steps, None);
        assert_eq!(values[1].steps, Some(0));
        assert!(daily_steps(b"[]", w).unwrap().is_empty());
        for bad in [
            r#"[{"calendarDate":"2026-11-19","totalSteps":2}]"#,
            r#"[{"calendarDate":"2026-11-26","totalSteps":-1}]"#,
            r#"[{"calendarDate":"2026-11-26","totalSteps":3},{"calendarDate":"2026-11-26","totalSteps":4}]"#,
        ] {
            assert!(daily_steps(bad.as_bytes(), w).is_err());
        }
    }
}
