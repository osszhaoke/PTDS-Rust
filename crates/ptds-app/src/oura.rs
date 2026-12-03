//! Oura projection mapping only; no account, transport or formal-store authority.
use crate::{
    Error, Result, canonical,
    provider_api::{Collection, MAX_PAGE_BYTES, Record, Window},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    data: Vec<T>,
    next_token: Value,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Activity {
    id: String,
    day: String,
    steps: Value,
    timestamp: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Sleep {
    id: String,
    day: String,
    #[serde(deserialize_with = "required_value")]
    total_sleep_duration: Value,
    bedtime_start: String,
    bedtime_end: String,
    #[serde(deserialize_with = "required_value")]
    r#type: Value,
}

// Nullable is distinct from an absent projected field.
fn required_value<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Value, D::Error> {
    Value::deserialize(deserializer)
}

fn projected_json(collection: Collection, raw: &[u8]) -> Result<Value> {
    // Struct deserialization rejects duplicate and unknown fields at every
    // envelope/record boundary. Numeric vendor values never enter PTDS C14N.
    match collection {
        Collection::Cycle => Err(Error::new("PROVIDER_NOT_AVAILABLE")),
        Collection::DailyActivity => serde_json::from_slice::<Envelope<Activity>>(raw)
            .map_err(|_| Error::new("PROVIDER_SCHEMA"))
            .and_then(|v| serde_json::to_value(v).map_err(|_| Error::new("PROVIDER_SCHEMA"))),
        Collection::Sleep => serde_json::from_slice::<Envelope<Sleep>>(raw)
            .map_err(|_| Error::new("PROVIDER_SCHEMA"))
            .and_then(|v| serde_json::to_value(v).map_err(|_| Error::new("PROVIDER_SCHEMA"))),
    }
}

pub(crate) fn validate_sleep_interval(start: &str, end: &str, seconds: Option<&str>) -> Result<()> {
    let parse = |s: &str| time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339)
        .map_err(|_| Error::new("INVALID_INSTANT"));
    let elapsed = parse(end)? - parse(start)?;
    if elapsed.is_negative() { return Err(Error::new("PROVIDER_INTERVAL")); }
    if seconds.is_some_and(|s| s.parse::<u64>().map_or(true, |n| n > elapsed.whole_seconds() as u64)) {
        return Err(Error::new("PROVIDER_DURATION_CONFLICT"));
    }
    Ok(())
}
fn object<'a>(v: &'a Value, keys: &[&str]) -> Result<&'a Map<String, Value>> {
    let o = v.as_object().ok_or_else(|| Error::new("PROVIDER_SCHEMA"))?;
    if o.keys().any(|k| !keys.contains(&k.as_str())) {
        return Err(Error::new("UNREQUESTED_PROVIDER_FIELD"));
    }
    Ok(o)
}
fn string(o: &Map<String, Value>, name: &str) -> Result<String> {
    let s = o
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| Error::new("PROVIDER_SCHEMA"))?;
    if s.is_empty() || s.len() > 128 || s.chars().any(char::is_control) {
        return Err(Error::new("PROVIDER_SCHEMA"));
    }
    Ok(s.to_owned())
}
fn instant(o: &Map<String, Value>, name: &str) -> Result<String> {
    let s = string(o, name)?;
    crate::time_profile::key("INSTANT", &s, "", "")?;
    Ok(s)
}
fn exact(o: &Map<String, Value>, name: &str) -> Result<Option<String>> {
    match o.get(name) {
        Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) if n.is_u64() => {
            let s = n.to_string();
            ptds_core::numeric::Decimal::parse(&s)?;
            Ok(Some(s))
        }
        _ => Err(Error::new("PROVIDER_VALUE_NOT_EXACT")),
    }
}
pub fn parse_page(
    collection: Collection,
    raw: &[u8],
    window: &Window,
) -> Result<(Vec<Record>, Option<String>)> {
    parse_projected_page(collection, raw, window, false)
}

fn parse_projected_page(collection: Collection, raw: &[u8], window: &Window, standing: bool)
    -> Result<(Vec<Record>, Option<String>)> {
    window.validate_incremental()?;
    if raw.is_empty() || raw.len() > MAX_PAGE_BYTES {
        return Err(Error::new("PAGE_BYTE_LIMIT"));
    }
    let value = projected_json(collection, raw)?;
    let envelope = object(&value, &["data", "next_token"])?;
    let data = envelope
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::new("PROVIDER_SCHEMA"))?;
    let cursor = match envelope.get("next_token") {
        Some(Value::Null) => None,
        Some(Value::String(s))
            if !s.is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control) =>
        {
            Some(s.clone())
        }
        _ => return Err(Error::new("PROVIDER_CURSOR")),
    };
    if data.len() > crate::provider_api::MAX_RECORDS {
        return Err(Error::new("RECORD_LIMIT"));
    }
    let mut records = Vec::new();
    for (i, v) in data.iter().enumerate() {
        // The HTTP projection and retained original use the same field set.
        let fields: Vec<&str> = collection.fields().split(',').collect();
        let o = object(v, &fields)?;
        let vendor_id = string(o, "id")?;
        let vendor_day = string(o, "day")?;
        if let Err(error) = window.contains(&vendor_day) {
            if !standing || error.code != "OUTSIDE_WINDOW" { return Err(error); }
            let day = crate::provider_api::date(&vendor_day)?;
            let end = crate::provider_api::date(&window.end_day)?;
            let code = match (collection, day < crate::provider_api::date(&window.start_day)?, end.next_day() == Some(day)) {
                (Collection::Cycle, _, _) => return Err(Error::new("PROVIDER_NOT_AVAILABLE")),
                (Collection::DailyActivity, true, _) => "STEPS_BEFORE_WINDOW",
                (Collection::DailyActivity, false, true) => "STEPS_ON_FOLLOWING_DAY",
                (Collection::DailyActivity, false, false) => "STEPS_AFTER_WINDOW",
                (Collection::Sleep, true, _) => "SLEEP_BEFORE_WINDOW",
                (Collection::Sleep, false, true) => "SLEEP_ON_FOLLOWING_DAY",
                (Collection::Sleep, false, false) => "SLEEP_AFTER_WINDOW",
            };
            return Err(Error::new(code));
        }
        let (metric_id, unit, value, stamp, start, end, kind) = match collection {
            Collection::Cycle => return Err(Error::new("PROVIDER_NOT_AVAILABLE")),
            Collection::DailyActivity => (
                "ACTIVITY.STEPS",
                "count",
                exact(o, "steps")?,
                Some(instant(o, "timestamp")?),
                None,
                None,
                None,
            ),
            Collection::Sleep => {
                let start = instant(o, "bedtime_start")?;
                let end = instant(o, "bedtime_end")?;
                let value = exact(o, "total_sleep_duration")?;
                validate_sleep_interval(&start, &end, value.as_deref())?;
                (
                    "SLEEP.PERIOD_DURATION",
                    "s",
                    value,
                    None,
                    Some(start),
                    Some(end),
                    match o.get("type") {
                        Some(Value::Null) => None,
                        Some(Value::String(_)) => Some(string(o, "type")?),
                        _ => return Err(Error::new("PROVIDER_SCHEMA")),
                    },
                )
            }
        };
        // Stable content version is explicitly a normalized selected-field hash;
        // the page SHA separately preserves original response byte identity.
        let content_version =
            canonical::sha256(&serde_json::to_vec(v).map_err(|_| Error::new("PROVIDER_SCHEMA"))?);
        records.push(Record {
            vendor_id,
            vendor_day,
            collection,
            content_version,
            json_pointer: format!("/data/{i}"),
            metric_id: metric_id.into(),
            value,
            unit: unit.into(),
            provider_timestamp: stamp,
            bedtime_start: start,
            bedtime_end: end,
            sleep_type: kind,
            cycle_interval: None,
        });
    }
    Ok((records, cursor))
}

/// Versioned first-health projection. Legacy nullable/history parsing stays above.
pub fn parse_health7_page(collection:Collection,raw:&[u8],window:&Window)->Result<(Vec<Record>,Option<String>)> {
    parse_health7_projection(collection,raw,window,false)
}
pub(crate) fn parse_health7_projection(collection:Collection,raw:&[u8],window:&Window,standing:bool)->Result<(Vec<Record>,Option<String>)> {
    window.validate()?;
    let (records,cursor)=parse_projected_page(collection,raw,window,standing)?;
    for record in &records {
        if record.value.is_none() {return Err(Error::new("HEALTH7_NULL_VALUE"));}
        if collection==Collection::Sleep {
            match record.sleep_type.as_deref() {
                Some("sleep"|"long_sleep"|"late_nap")=>(),
                Some("rest")=>return Err(Error::new("HEALTH7_REST_NOT_ACCEPTED")),
                Some("deleted")=>return Err(Error::new("HEALTH7_VENDOR_DELETION")),
                None=>return Err(Error::new("HEALTH7_NULL_SLEEP_TYPE")),
                _=>return Err(Error::new("HEALTH7_UNKNOWN_SLEEP_TYPE")),
            }
        }
    }
    Ok((records,cursor))
}
