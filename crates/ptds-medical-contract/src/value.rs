use crate::{Error, Result, VALUE_SCHEMA};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Metric {
    Anc,
    Ast,
    Ferritin,
    Fib,
    Hb,
    Ldh,
    Plt,
    Scd25,
    Temp,
    Tg,
    Arthritis,
    CnsInvolvement,
    Fever,
    Hemophagocytosis,
    Hemorrhage,
    LabNotOtherwiseExplained,
    NkLow,
    SjiaKnownOrSuspected,
    Splenomegaly,
}
impl Metric {
    pub fn is_numeric(self) -> bool {
        matches!(
            self,
            Self::Anc
                | Self::Ast
                | Self::Ferritin
                | Self::Fib
                | Self::Hb
                | Self::Ldh
                | Self::Plt
                | Self::Scd25
                | Self::Temp
                | Self::Tg
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rational {
    pub numerator: String,
    pub denominator: String,
}

impl Rational {
    pub fn components(&self) -> Result<(i128, i128)> {
        fn integer(raw: &str, signed: bool) -> Result<i128> {
            let digits = if signed {
                raw.strip_prefix('-').unwrap_or(raw)
            } else {
                raw
            };
            if digits.is_empty()
                || digits.len() > 38
                || !digits.bytes().all(|b| b.is_ascii_digit())
                || (digits.len() > 1 && digits.starts_with('0'))
                || raw == "-0"
            {
                return Err(Error::new("NON_CANONICAL_RATIONAL"));
            }
            raw.parse().map_err(|_| Error::new("PRECISION_LIMIT"))
        }
        let n = integer(&self.numerator, true)?;
        let d = integer(&self.denominator, false)?;
        if d == 0 || gcd(n.unsigned_abs(), d as u128) != 1 {
            return Err(Error::new("NON_CANONICAL_RATIONAL"));
        }
        // Compare to 10^12 - 1/10^6 without multiplying potentially 38-digit operands.
        let a = n.unsigned_abs();
        let den = d as u128;
        let whole = a / den;
        if whole >= 1_000_000_000_000
            || (whole == 999_999_999_999 && (den - a % den) < den.div_ceil(1_000_000))
        {
            return Err(Error::new("PRECISION_LIMIT"));
        }
        Ok((n, d))
    }
    pub fn reduced(n: i128, d: i128) -> Result<Self> {
        if d <= 0 {
            return Err(Error::new("NON_POSITIVE_DENOMINATOR"));
        }
        let g = gcd(n.unsigned_abs(), d as u128) as i128;
        let value = Self {
            numerator: (n / g).to_string(),
            denominator: (d / g).to_string(),
        };
        value.components()?;
        Ok(value)
    }
}
fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Operator {
    Lt,
    Le,
    Gt,
    Ge,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MissingReason {
    NotMeasured,
    Withheld,
    ReportedUnknown,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UnknownFlagReason {
    NotAssessed,
    UnknownToReporter,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "UPPERCASE")]
pub enum ClinicalValue {
    Exact {
        amount: Rational,
    },
    Bound {
        operator: Operator,
        amount: Rational,
    },
    Missing {
        reason: MissingReason,
    },
    Flag {
        #[serde(deserialize_with = "explicit_nullable")]
        state: Option<bool>,
        #[serde(
            default,
            deserialize_with = "present_reason",
            skip_serializing_if = "Option::is_none"
        )]
        reason: Option<UnknownFlagReason>,
    },
}
fn explicit_nullable<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<bool>, D::Error> {
    Option::<bool>::deserialize(d)
}
fn present_reason<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<UnknownFlagReason>, D::Error> {
    UnknownFlagReason::deserialize(d).map(Some)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypedValue {
    pub schema: String,
    pub metric_id: Metric,
    pub value: ClinicalValue,
}
impl TypedValue {
    pub fn validate(&self) -> Result<()> {
        if self.schema != VALUE_SCHEMA {
            return Err(Error::new("UNSUPPORTED_VERSION"));
        }
        match &self.value {
            ClinicalValue::Flag { state, reason }
                if !self.metric_id.is_numeric() && state.is_some() != reason.is_some() =>
            {
                Ok(())
            }
            ClinicalValue::Exact { amount } | ClinicalValue::Bound { amount, .. }
                if self.metric_id.is_numeric() =>
            {
                amount.components().map(|_| ())
            }
            ClinicalValue::Missing { .. } if self.metric_id.is_numeric() => Ok(()),
            _ => Err(Error::new("METRIC_VALUE_MISMATCH")),
        }
    }
}
