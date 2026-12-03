//! Calendar for a confirmed Oura connection. Never infer a zone from a record's offset.
use crate::{Error, Result};
use std::{io::Read, path::PathBuf};

fn unavailable() -> Error { Error::new("OURA_VENDOR_ZONE_REQUIRED") }

pub fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 128 || name.split('/').any(|part| {
        part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
    }) { return Err(unavailable()); }
    Ok(())
}

pub(crate) fn zone_file(name: &str) -> Result<PathBuf> {
    validate_name(name)?;
    let path = std::path::Path::new("/usr/share/zoneinfo").join(name);
    let mut magic = [0; 4];
    std::fs::File::open(&path)
        .and_then(|mut file| file.read_exact(&mut magic))
        .map_err(|_| unavailable())?;
    if &magic != b"TZif" {
        return Err(unavailable());
    }
    Ok(path)
}

pub fn mac_zone() -> Result<String> {
    let path = std::fs::read_link("/etc/localtime").map_err(|_| unavailable())?;
    #[cfg(target_os = "linux")]
    let path = if path.is_relative() { std::fs::canonicalize("/etc/localtime").map_err(|_| unavailable())? } else { path };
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

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn system_date(zone: &str, args: &[&str]) -> Result<String> {
    let path = zone_file(zone)?;
    let output = std::process::Command::new("/bin/date")
        .env_clear()
        .env("TZ", format!(":{}", path.display()))
        .env("LC_ALL", "C")
        .args(args)
        .output()
        .map_err(|_| unavailable())?;
    if !output.status.success() {
        return Err(unavailable());
    }
    Ok(std::str::from_utf8(&output.stdout).map_err(|_| unavailable())?.trim_end().to_owned())
}

/// Resolve the offset at this civil midnight. Reject normalization across a
/// skipped day or midnight, even when the host date command reports success.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn midnight(zone: &str, day: time::Date) -> Result<String> {
    let wall = format!("{day}T00:00:00");
    let format = "+%Y-%m-%dT%H:%M:%S%z";
    #[cfg(target_os = "macos")]
    let raw = system_date(zone, &["-j", "-f", "%Y-%m-%dT%H:%M:%S", &wall, format])?;
    #[cfg(target_os = "linux")]
    let raw = system_date(zone, &["-d", &wall, format])?;
    let offset = raw.strip_prefix(&wall).ok_or_else(unavailable)?;
    if offset.len() != 5 || !offset.is_ascii() {
        return Err(unavailable());
    }
    let offset = format!("{}:{}", &offset[..3], &offset[3..]);
    crate::time_profile::offset(&offset)?;
    Ok(format!("{wall}{offset}"))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn vendor_date_at(zone: &str, unix: i64) -> Result<time::Date> {
    #[cfg(target_os = "macos")]
    let day = system_date(zone, &["-r", &unix.to_string(), "+%Y-%m-%d"])?;
    #[cfg(target_os = "linux")]
    let day = system_date(zone, &["-d", &format!("@{unix}"), "+%Y-%m-%d"])?;
    crate::provider_api::date(&day)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn midnight(_: &str, _: time::Date) -> Result<String> { Err(unavailable()) }

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn vendor_date_at(_: &str, _: i64) -> Result<time::Date> { Err(unavailable()) }

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::*;

    #[test]
    fn vendor_day_uses_the_confirmed_zone_at_the_given_instant() {
        let instant = "2026-01-01T00:30:00Z";
        assert_eq!(vendor_today(instant, "Etc/UTC").unwrap().to_string(), "2026-01-01");
        assert_eq!(vendor_today(instant, "America/New_York").unwrap().to_string(), "2025-12-31");
        assert!(vendor_today(instant, "zone.tab").is_err());
        assert!(vendor_today(instant, "leapseconds").is_err());
        assert!(vendor_today(instant, "../UTC").is_err());
    }

    #[test]
    fn civil_midnight_tracks_dst_and_rejects_skipped_dates() {
        let at = |day| midnight("America/New_York", crate::provider_api::date(day).unwrap()).unwrap();
        assert_eq!(at("2026-03-08"), "2026-03-08T00:00:00-05:00");
        assert_eq!(at("2026-03-09"), "2026-03-09T00:00:00-04:00");
        assert_eq!(at("2026-11-02"), "2026-11-02T00:00:00-05:00");
        assert!(midnight("Pacific/Apia", crate::provider_api::date("2011-12-30").unwrap()).is_err());
    }
}
