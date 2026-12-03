use crate::{Error, Result};
use time::{
    Date, OffsetDateTime, UtcOffset,
    format_description::{self, well_known::Rfc3339},
};
pub fn offset(s: &str) -> Result<i16> {
    if s == "Z" {
        return Ok(0);
    }
    let b = s.as_bytes();
    if b.len() != 6
        || !matches!(b[0], b'+' | b'-')
        || b[3] != b':'
        || ![b[1], b[2], b[4], b[5]].iter().all(u8::is_ascii_digit)
        || s == "-00:00"
    {
        return Err(Error::new("INVALID_OFFSET"));
    }
    let h = (b[1] - b'0') as i16 * 10 + (b[2] - b'0') as i16;
    let m = (b[4] - b'0') as i16 * 10 + (b[5] - b'0') as i16;
    if h > 14 || m > 59 || (h == 14 && m != 0) {
        return Err(Error::new("INVALID_OFFSET"));
    }
    Ok((h * 60 + m) * if b[0] == b'-' { -1 } else { 1 })
}
fn date(s: &str) -> Result<Date> {
    if !s.is_ascii() || s.len() != 10 || &s[4..5] != "-" || &s[7..8] != "-" {
        return Err(Error::new("INVALID_DATE"));
    }
    let format =
        format_description::parse("[year]-[month]-[day]").map_err(|_| Error::new("TIME_FORMAT"))?;
    let d = Date::parse(s, &format).map_err(|_| Error::new("INVALID_DATE"))?;
    if !(1..=9999).contains(&d.year()) {
        return Err(Error::new("INVALID_DATE"));
    }
    Ok(d)
}
pub fn key(kind: &str, instant: &str, day: &str, utc_offset: &str) -> Result<String> {
    match kind {
        "UNKNOWN" if instant.is_empty() && day.is_empty() && utc_offset.is_empty() => {
            Ok("UNKNOWN".into())
        }
        "DATE" if instant.is_empty() => {
            date(day)?;
            let offset = offset(utc_offset)?;
            Ok(format!("D:{day}:{offset}"))
        }
        "INSTANT" if day.is_empty() && utc_offset.is_empty() => {
            if !instant.is_ascii() || instant.len() < 20 || instant.len() > 32 {
                return Err(Error::new("INVALID_INSTANT"));
            }
            let b = instant.as_bytes();
            if b[10] != b'T' || b[13] != b':' || b[16] != b':' {
                return Err(Error::new("INVALID_INSTANT"));
            }
            date(&instant[..10])?;
            let end = if instant.ends_with('Z') {
                instant.len() - 1
            } else {
                let i = instant.len() - 6;
                offset(&instant[i..])?;
                i
            };
            if end < 19
                || (end > 19
                    && (b[19] != b'.'
                        || !(21..=26).contains(&end)
                        || !b[20..end].iter().all(u8::is_ascii_digit)))
            {
                return Err(Error::new("INVALID_INSTANT"));
            }
            if ![b[11], b[12], b[14], b[15], b[17], b[18]]
                .iter()
                .all(u8::is_ascii_digit)
                || &instant[17..19] > "59"
                || &instant[11..13] > "23"
            {
                return Err(Error::new("INVALID_INSTANT"));
            }
            let dt = OffsetDateTime::parse(instant, &Rfc3339)
                .map_err(|_| Error::new("INVALID_INSTANT"))?;
            if !(1..=9999).contains(&dt.to_offset(UtcOffset::UTC).year()) {
                return Err(Error::new("INVALID_INSTANT"));
            }
            Ok(format!("I:{}", dt.unix_timestamp_nanos() / 1000))
        }
        _ => Err(Error::new("INVALID_TIME_ROLE")),
    }
}
pub fn utc_now() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "UNKNOWN".into())
}
