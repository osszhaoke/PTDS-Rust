//! Self-scoped observations returned by the vendor's public read tools.
use crate::{Error, Result, garmin_personal::Interval, provider_api::date};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub mod compat;
pub mod owned_fields;

pub const VERSION: &str = "PTDS-OBSERVATION-DOMAINS/1";
pub const ORIGIN: &str = "EIGHT_SLEEP_API";
fn invalid() -> Error {
    Error::new("EIGHT_SCHEMA")
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reading {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub evidence:Option<compat::Evidence>,
    pub day: String,
    pub key: String,
    pub path: String,
    pub tool: String,
    pub source_unit: Option<String>,
    pub side: String,
    pub metric: String,
    pub unit: String,
    pub value: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bed {
    pub side: String,
    pub zone: String,
}
fn zone_required() -> Error {
    Error::new("EIGHT_ZONE_REQUIRED")
}
pub fn validate_zone(zone: &str) -> Result<()> {
    use std::io::Read;
    crate::oura_calendar::validate_name(zone).map_err(|_| zone_required())?;
    let path = std::path::Path::new("/usr/share/zoneinfo").join(zone);
    let mut head = [0; 4];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .map_err(|_| zone_required())?;
    if &head != b"TZif" {
        return Err(zone_required());
    }
    Ok(())
}
pub fn account_day(utc: &str, zone: Option<&str>) -> Result<String> {
    let zone = zone.ok_or_else(zone_required)?;
    validate_zone(zone)?;
    Ok(crate::oura_calendar::vendor_today(utc, zone)
        .map_err(|_| zone_required())?
        .to_string())
}
pub fn bed(status: &Value) -> Result<Bed> {
    let sides = status_sides(status);
    let side = match sides.as_slice() {
        [one] if matches!(one.as_str(), "left" | "right") => one.clone(),
        _ => return Err(Error::new("EIGHT_SIDE_REQUIRED")),
    };
    check_side(status, &side).map_err(|_| Error::new("EIGHT_SIDE_REQUIRED"))?;
    let mut zones = BTreeSet::new();
    for object in [
        Some(status),
        status.get("device"),
        status.get("user"),
        status.get("account"),
    ]
    .into_iter()
    .flatten()
    {
        for key in [
            "timezone",
            "timeZone",
            "time_zone",
            "accountTimezone",
            "account_timezone",
        ] {
            if let Some(value) = object.get(key) {
                zones.insert(value.as_str().ok_or_else(zone_required)?);
            }
        }
    }
    if zones.len() != 1 {
        return Err(zone_required());
    }
    let zone = zones.into_iter().next().ok_or_else(zone_required)?;
    validate_zone(zone)?;
    Ok(Bed {
        side,
        zone: zone.to_owned(),
    })
}
fn status_sides(v: &Value) -> Vec<String> {
    let mut sides = BTreeSet::new();
    for obj in [Some(v), v.get("user"), v.get("device"), v.get("bed")]
        .into_iter()
        .flatten()
    {
        for k in [
            "side",
            "bedSide",
            "bed_side",
            "userSide",
            "assignedSide",
            "sideOfBed",
            "side_of_bed",
        ] {
            if let Some(s) = obj.get(k) {
                sides.insert(s.as_str().unwrap_or("").to_ascii_lowercase());
            }
        }
    }
    sides.into_iter().collect()
}
fn check_side(v: &Value, own: &str) -> Result<()> {
    let mut declared = [Some(v), v.get("account"), v.get("subject")]
        .into_iter().flatten().flat_map(status_sides);
    if declared.any(|side| side != own) {
        return Err(Error::new("EIGHT_SIDE_CHANGED"));
    }
    Ok(())
}
// The authenticated tool contract determines the parameter spelling. Never substitute
// an unbounded request when a connector changes its date or subject parameters.
pub fn date_args(tools: &Value, name: &str, period: &Interval) -> Result<Value> {
    period.validate()?;
    let entries = tools["tools"].as_array().ok_or_else(invalid)?;
    let list: Vec<_> = entries.iter().filter(|t| t["name"] == name).collect();
    if list.len() != 1 {
        return Err(invalid());
    }
    let schema = &list[0]["inputSchema"];
    let props = schema["properties"].as_object().ok_or_else(invalid)?;
    let mut args = json!({});
    for (keys, day) in [
        (
            &["startDate", "start_date", "from", "start"][..],
            &period.start,
        ),
        (&["endDate", "end_date", "to", "end"][..], &period.end),
    ] {
        let key = keys
            .iter()
            .copied()
            .find(|key| {
                props
                    .get(*key)
                    .is_some_and(|p| p["type"] == "string" && p["format"] != "date-time")
            })
            .ok_or_else(invalid)?;
        args[key] = json!(day);
    }
    if schema.get("required").is_some_and(|v| {
        !v.as_array().is_some_and(|keys| {
            keys.iter()
                .all(|k| k.as_str().is_some_and(|k| args.get(k).is_some()))
        })
    }) {
        return Err(invalid());
    }
    Ok(args)
}
#[derive(Deserialize)]
struct Field {
    id: String,
    unit: String,
    keys: Vec<String>,
    #[serde(default)]
    compat_keys: Vec<String>,
}
#[derive(Deserialize)]
struct Dictionary {
    fields: Vec<Field>,
}
pub fn definition(key: &str) -> (&'static str, &'static str) {
    field_definition(key,false)
}
pub fn field_definition(key: &str, compat:bool) -> (&'static str,&'static str) {
    static FIELDS: std::sync::OnceLock<Dictionary> = std::sync::OnceLock::new();
    let dict = FIELDS.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../../desktop/src/observation-domains.json"
        ))
        .expect("validated product dictionary")
    });
    dict.fields
        .iter()
        .find(|f| (if compat {&f.compat_keys} else {&f.keys}).iter().any(|k| k == key))
        .map_or(("UNCLASSIFIED", ""), |f| (f.id.as_str(), f.unit.as_str()))
}
pub fn resolved<'a>(key: &str, explicit: Option<&'a str>) -> (&'static str, &'a str) {
    let (metric, unit) = definition(key);
    match explicit {
        None => (metric, unit),
        Some(u) if u == unit || unit == "°C" && matches!(u, "C" | "celsius") => (metric, unit),
        Some(u) => ("UNCLASSIFIED", u),
    }
}
fn number(v: &Value) -> Result<String> {
    let n = v.as_number().ok_or_else(invalid)?.to_string();
    Ok(ptds_core::numeric::Decimal::parse(&n)?.canonical())
}
pub fn inspect(
    days: &Value,
    settings: &Value,
    owner: &Bed,
    period: &Interval,
    checked_day: &str,
) -> Result<Vec<Reading>> {
    period.validate()?;
    date(checked_day)?;
    if !matches!(owner.side.as_str(), "left" | "right") {
        return Err(invalid());
    }
    check_side(days, &owner.side)?;
    check_side(settings, &owner.side)?;
    let rows = days
        .as_array()
        .or_else(|| {
            ["days", "sleepDays", "sleep_days", "data"]
                .iter()
                .find_map(|k| days[*k].as_array())
        })
        .ok_or_else(invalid)?;
    if rows.len() > 31 {
        return Err(invalid());
    }
    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    for row in rows {
        check_side(row, &owner.side)?;
        let day = ["date", "day", "localDate", "local_date"]
            .iter()
            .find_map(|k| row[*k].as_str())
            .ok_or_else(invalid)?;
        date(day)?;
        if day < period.start.as_str() || day > period.end.as_str() || !seen.insert(day) {
            return Err(invalid());
        }
        for (key, v) in row.as_object().ok_or_else(invalid)? {
            let (value, explicit) = if v.is_number() {
                (v, None)
            } else if v.is_object() && v["value"].is_number() {
                check_side(v, &owner.side)?;
                let unit = v
                    .get("unit")
                    .map(|u| {
                        u.as_str()
                            .filter(|s| s.len() <= 32 && !s.chars().any(char::is_control))
                            .ok_or_else(invalid)
                    })
                    .transpose()?;
                (&v["value"], unit)
            } else {
                continue;
            };
            let (metric, unit) = resolved(key, explicit);
            if key.len() > 96 || key.chars().any(char::is_control) {
                return Err(invalid());
            }
            result.push(Reading {
                evidence:None,
                day: day.into(),
                key: key.clone(),
                path: format!("/{}", key.replace('~', "~0").replace('/', "~1")),
                tool: "get_sleep_days".into(),
                source_unit: explicit.map(str::to_owned),
                side: owner.side.clone(),
                metric: metric.into(),
                unit: unit.into(),
                value: number(value)?,
            });
        }
    }
    // Settings describe the instant checked. Never replicate today's dial into past days.
    if checked_day >= period.start.as_str() && checked_day <= period.end.as_str() {
        for key in ["currentLevel", "current_level"] {
            if let Some(v) = settings.get(key).filter(|v| !v.is_null()) {
                let value = v
                    .as_i64()
                    .filter(|n| (-10..=10).contains(n))
                    .ok_or_else(invalid)?;
                result.push(Reading {
                evidence:None,
                    day: checked_day.into(),
                    key: key.into(),
                    path: format!("/{key}"),
                    tool: "get_temperature_settings".into(),
                    source_unit: None,
                    side: owner.side.clone(),
                    metric: "BED.THERMAL_LEVEL".into(),
                    unit: "level".into(),
                    value: value.to_string(),
                });
            }
        }
    }
    if result.len() > 1024 {
        return Err(invalid());
    }
    Ok(result)
}
