use ptds_medical_contract::{Precision, ReviewedRow, SourceTime};

fn digits(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}
fn day(text: &str) -> bool {
    if text.len() != 10 {
        return false;
    }
    let [y, m, d]: [&str; 3] = match text.split('-').collect::<Vec<_>>().try_into() {
        Ok(v) => v,
        Err(_) => return false,
    };
    if (y.len(), m.len(), d.len()) != (4, 2, 2) {
        return false;
    }
    let (Some(y), Some(m), Some(d)) = (digits(y), digits(m), digits(d)) else {
        return false;
    };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let end = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    y != 0 && d > 0 && d <= end
}
fn offset(s: &str) -> bool {
    if s.is_empty() || s == "Z" {
        return true;
    }
    let Some(t) = s.strip_prefix(['+', '-']) else {
        return false;
    };
    let Some((h, m)) = t.split_once(':') else {
        return false;
    };
    h.len() == 2
        && m.len() == 2
        && digits(h).is_some_and(|h| h < 24)
        && digits(m).is_some_and(|m| m < 60)
}
fn fixed_zone(zone: &str) -> Option<i32> {
    if matches!(zone, "Z" | "UTC" | "GMT" | "Etc/UTC") {
        return Some(0);
    }
    if zone.is_empty() || !offset(zone) {
        return None;
    }
    let (hours, minutes) = zone[1..].split_once(':')?;
    let minutes = (60 * digits(hours)? + digits(minutes)?) as i32;
    Some(if zone.starts_with('-') {
        -minutes
    } else {
        minutes
    })
}
fn valid(t: &SourceTime) -> bool {
    if t.timezone.as_ref().is_some_and(|s| s.trim().is_empty()) {
        return false;
    }
    let Some(raw) = t.value.as_deref() else {
        return t.precision == Precision::Unknown;
    };
    if t.precision == Precision::Date {
        return day(raw);
    }
    let len = match t.precision {
        Precision::Minute => 5,
        Precision::Second => 8,
        _ => return false,
    };
    let Some((d, clock)) = raw.split_once(['T', ' ']) else {
        return false;
    };
    let Some((local, zone)) = clock.split_at_checked(len) else {
        return false;
    };
    let parts: Vec<_> = local.split(':').collect();
    if !day(d) || !offset(zone) || parts.len() != if len == 5 { 2 } else { 3 } {
        return false;
    }
    if let (Some(in_literal), Some(declared)) =
        (fixed_zone(zone), t.timezone.as_deref().and_then(fixed_zone))
    {
        if in_literal != declared {
            return false;
        }
    }
    parts
        .iter()
        .enumerate()
        .all(|(i, p)| p.len() == 2 && digits(p).is_some_and(|n| n < if i == 0 { 24 } else { 60 }))
}
pub(crate) fn invalid_field(row: &ReviewedRow) -> Option<&'static str> {
    [
        ("clinical_time", Some(&row.clinical_time)),
        ("report_time", row.report_time.as_ref()),
        ("entered_time", row.entered_time.as_ref()),
    ]
    .into_iter()
    .find_map(|(field, t)| t.filter(|s| !valid(s)).map(|_| field))
}
