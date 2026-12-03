use crate::catalog::Unit;
use ptds_medical_contract::{ClinicalValue, Conversion, Error, Operator, Rational, Result};

fn limit() -> Error {
    Error::new("PRECISION_LIMIT")
}

fn decimal(text: &str) -> Result<(i128, i128)> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let invalid = || Error::new("INVALID_DECIMAL");
    let (whole, frac) = match digits.split_once('.') {
        Some((_, "")) => return Err(invalid()),
        Some(pair) => pair,
        None => (digits, ""),
    };
    if whole.is_empty()
        || whole.len() > 1 && whole.starts_with('0')
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err(invalid());
    }
    if whole.len() > 12 || frac.len() > 6 {
        return Err(limit());
    }
    let scale = 10_i128.pow(frac.len() as u32);
    let integer: i128 = whole.parse().map_err(|_| invalid())?;
    let tail = if frac.is_empty() {
        0
    } else {
        frac.parse::<i128>().map_err(|_| invalid())?
    };
    let magnitude = integer
        .checked_mul(scale)
        .and_then(|w| w.checked_add(tail))
        .ok_or_else(limit)?;
    let signed = if text.starts_with('-') {
        -magnitude
    } else {
        magnitude
    };
    Rational::reduced(signed, scale)?.components()
}

fn operator(literal: &str) -> Result<(&str, Option<Operator>, &str)> {
    let trimmed = literal.trim();
    if trimmed.is_empty() {
        return Err(Error::new("VALUE_BLANK"));
    }
    if matches!(
        trimmed,
        "?" | "??" | "不可读" | "无法辨认" | "unreadable" | "UNREADABLE"
    ) {
        return Err(Error::new("VALUE_UNREADABLE"));
    }
    if trimmed.starts_with(['[', '('])
        || trimmed.contains("..")
        || trimmed.contains('~')
        || trimmed.contains('～')
        || trimmed.contains('–')
    {
        return Err(Error::new("INTERVAL_UNSUPPORTED"));
    }
    for (prefix, op) in [
        ("<=", Operator::Le),
        (">=", Operator::Ge),
        ("≤", Operator::Le),
        ("≥", Operator::Ge),
        ("<", Operator::Lt),
        (">", Operator::Gt),
    ] {
        if let Some(value) = trimmed.strip_prefix(prefix) {
            let value = value.trim_start();
            if value.is_empty() || value.starts_with(['<', '>', '≤', '≥', '=']) {
                return Err(Error::new("COMPARATOR_INVALID"));
            }
            return Ok((prefix, Some(op), value));
        }
    }
    if trimmed.starts_with('=') {
        return Err(Error::new("COMPARATOR_INVALID"));
    }
    Ok(("", None, trimmed))
}
fn ratio(parts: &[String; 2]) -> Result<Rational> {
    let r = Rational {
        numerator: parts[0].clone(),
        denominator: parts[1].clone(),
    };
    r.components()
        .map_err(|_| Error::new("BUNDLED_RESOURCE_INVALID"))?;
    Ok(r)
}
fn gcd(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.abs()
}
// Cross-cancel before multiplication. Check the magnitude only after the affine addition.
fn affine((n, d): (i128, i128), (f, g): (i128, i128), (a, b): (i128, i128)) -> Result<Rational> {
    let cancel_n = gcd(n, g);
    let cancel_f = gcd(f, d);
    let product_n = (n / cancel_n).checked_mul(f / cancel_f).ok_or_else(limit)?;
    let product_d = (d / cancel_f).checked_mul(g / cancel_n).ok_or_else(limit)?;
    let shared = gcd(product_d, b);
    let lhs = product_n.checked_mul(b / shared).ok_or_else(limit)?;
    let rhs = a.checked_mul(product_d / shared).ok_or_else(limit)?;
    let denominator = product_d.checked_mul(b / shared).ok_or_else(limit)?;
    Rational::reduced(lhs.checked_add(rhs).ok_or_else(limit)?, denominator)
}
fn render(amount: &Rational, places: u32) -> Result<(String, bool)> {
    let (n, d) = amount.components()?;
    let scale = 10_i128.checked_pow(places).ok_or_else(limit)?;
    let scaled = n.abs().checked_mul(scale).ok_or_else(limit)?;
    let (q, rem) = (scaled / d, scaled % d);
    let up = rem > d - rem || (rem == d - rem && q % 2 == 1);
    let rounded = q.checked_add(i128::from(up)).ok_or_else(limit)?;
    let sign = if n < 0 && rounded != 0 { "-" } else { "" };
    let mut output = format!("{sign}{}", rounded / scale);
    if rounded % scale != 0 {
        let fractional = format!("{:0width$}", rounded % scale, width = places as usize);
        output.push('.');
        output.push_str(fractional.trim_end_matches('0'));
    }
    Ok((output, rem != 0))
}
pub(crate) fn convert(
    literal: &str,
    original_unit: &str,
    rule: &Unit,
    version: &str,
) -> Result<(ClinicalValue, Conversion)> {
    let (symbol, op, number) = operator(literal)?;
    let input = decimal(number)?;
    let factor = ratio(&rule.factor)?;
    let offset = ratio(&rule.offset)?;
    let amount = affine(input, factor.components()?, offset.components()?)?;
    let (display, display_rounded) = render(&amount, rule.places)?;
    let value = match op {
        Some(operator) => ClinicalValue::Bound { operator, amount },
        None => ClinicalValue::Exact { amount },
    };
    Ok((
        value,
        Conversion {
            original_operator: symbol.into(),
            original_literal: literal.into(),
            original_unit: original_unit.into(),
            canonical_unit: rule.canonical.clone(),
            factor,
            offset,
            conversion_ref: format!("{version}/{}", rule.id),
            display,
            display_rounded,
        },
    ))
}
