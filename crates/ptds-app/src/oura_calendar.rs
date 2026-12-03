//! Calendar for a confirmed Oura connection. Never infer a zone from a record's offset.
use crate::{Error, Result};

fn unavailable() -> Error { Error::new("OURA_VENDOR_ZONE_REQUIRED") }

pub fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 128 || name.split('/').any(|part| {
        part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
    }) { return Err(unavailable()); }
    Ok(())
}

pub fn mac_zone() -> Result<String> {
    let path = std::fs::read_link("/etc/localtime").map_err(|_| unavailable())?;
    let name = ["/var/db/timezone/zoneinfo", "/usr/share/zoneinfo"].iter()
        .find_map(|prefix| path.strip_prefix(prefix).ok()) .and_then(|p| p.to_str()).ok_or_else(unavailable)?;
    validate_name(name)?;
    Ok(name.to_owned())
}

pub fn vendor_today(utc: &str, name: &str) -> Result<time::Date> {
    validate_name(name)?;
    let instant = time::OffsetDateTime::parse(utc, &time::format_description::well_known::Rfc3339)
        .map_err(|_| Error::new("INVALID_INSTANT"))?;
    vendor_date_at(name, instant.unix_timestamp())
}

/// Offset at this local midnight. A DST transition can give the two ends of a
/// multi-day window different offsets. A skipped midnight is not a valid bound.
#[cfg(target_os = "macos")]
pub fn midnight(zone: &str, day: time::Date) -> Result<String> {
    validate_name(zone)?;
    if !std::path::Path::new("/usr/share/zoneinfo").join(zone).is_file() { return Err(unavailable()); }
    let wall = format!("{day}T00:00:00");
    let output = std::process::Command::new("/bin/date")
        .env_clear().env("TZ",format!(":/usr/share/zoneinfo/{zone}")).env("LC_ALL","C")
        .args(["-j","-f","%Y-%m-%dT%H:%M:%S",&wall,"+%Y-%m-%dT%H:%M:%S%z"])
        .output().map_err(|_| unavailable())?;
    let raw = std::str::from_utf8(&output.stdout).map_err(|_| unavailable())?.trim_end();
    let offset = raw.strip_prefix(&wall).ok_or_else(unavailable)?;
    if !output.status.success() || offset.len()!=5 || !offset.is_ascii() { return Err(unavailable()); }
    let offset = format!("{}:{}", &offset[..3], &offset[3..]);
    crate::time_profile::offset(&offset)?;
    Ok(format!("{wall}{offset}"))
}
#[cfg(not(target_os = "macos"))]
pub fn midnight(_: &str, _: time::Date) -> Result<String> { Err(unavailable()) }

#[cfg(target_os = "macos")]
fn vendor_date_at(zone: &str, unix: i64) -> Result<time::Date> {
    // BSD date uses the installed IANA rules at the specified instant, including
    // historical DST. Make the file and child environment explicit so an invalid
    // zone cannot silently select a system default.
    if !std::path::Path::new("/usr/share/zoneinfo").join(zone).is_file() { return Err(unavailable()); }
    let output = std::process::Command::new("/bin/date")
        .env_clear().env("TZ", format!(":/usr/share/zoneinfo/{zone}")).env("LC_ALL", "C")
        .args(["-r", &unix.to_string(), "+%Y-%m-%d"]).output().map_err(|_| unavailable())?;
    if !output.status.success() { return Err(unavailable()); }
    let day = std::str::from_utf8(&output.stdout).map_err(|_| unavailable())?;
    crate::provider_api::date(day.trim_end())
}

#[cfg(not(target_os = "macos"))]
fn vendor_date_at(_: &str, _: i64) -> Result<time::Date> { Err(unavailable()) }
