use crate::Error;

pub const SCALE: i128 = 1_000_000;
pub const MAX_COEFFICIENT: i128 = 999_999_999_999_999_999;
pub const PROFILE: &str = "NUM-DEC18-S6/1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Decimal(i128);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scaled {
    pub value: Decimal,
    pub rounded: bool,
}
impl Decimal {
    pub fn parse(raw: &str) -> Result<Self, Error> {
        if raw.starts_with(['<', '>', '=']) {
            return Err(Error::UnsupportedComparator);
        }
        if raw.starts_with(['[', '(']) {
            return Err(Error::UnsupportedInterval);
        }
        let (negative, digits) = match raw.strip_prefix('-') {
            Some(s) => (true, s),
            None => (false, raw),
        };
        let (whole, fraction) = match digits.split_once('.') {
            Some((w, f)) => (w, Some(f)),
            None => (digits, None),
        };
        if whole.is_empty()
            || !whole.bytes().all(|c| c.is_ascii_digit())
            || (whole.len() > 1 && whole.starts_with('0'))
        {
            return Err(Error::InvalidInput);
        }
        if whole.len() > 12 {
            return Err(Error::Overflow);
        }
        let fraction = match fraction {
            Some(f) if f.is_empty() || !f.bytes().all(|c| c.is_ascii_digit()) => {
                return Err(Error::InvalidInput);
            }
            Some(f) if f.len() > 6 => return Err(Error::Precision),
            Some(f) => f,
            None => "",
        };
        let w: i128 = whole.parse().map_err(|_| Error::InvalidInput)?;
        let f: i128 = if fraction.is_empty() {
            0
        } else {
            fraction.parse().map_err(|_| Error::InvalidInput)?
        };
        let c = w
            .checked_mul(SCALE)
            .and_then(|v| v.checked_add(f * 10_i128.pow(6 - fraction.len() as u32)))
            .ok_or(Error::Overflow)?;
        Self::from_coefficient(if negative { -c } else { c })
    }
    pub fn from_coefficient(c: i128) -> Result<Self, Error> {
        if !(-MAX_COEFFICIENT..=MAX_COEFFICIENT).contains(&c) {
            return Err(Error::Overflow);
        }
        Ok(Self(c))
    }
    pub const fn coefficient(self) -> i128 {
        self.0
    }
    pub fn canonical(self) -> String {
        if self.0 == 0 {
            return "0".into();
        }
        let c = self.0.abs();
        let mut s = format!(
            "{}{}.{:06}",
            if self.0 < 0 { "-" } else { "" },
            c / SCALE,
            c % SCALE
        );
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
        s
    }
    pub fn scale_ratio(self, numerator: u32, denominator: u32) -> Result<Scaled, Error> {
        if denominator == 0 {
            return Err(Error::DivisionByZero);
        }
        if numerator == 0 || numerator > 1_000_000 || denominator > 1_000_000 {
            return Err(Error::InvalidInput);
        }
        let n = self
            .0
            .checked_mul(i128::from(numerator))
            .ok_or(Error::Overflow)?;
        let d = i128::from(denominator);
        let abs = n.abs();
        let mut q = abs / d;
        let remainder = abs % d;
        let twice = remainder.checked_mul(2).ok_or(Error::Overflow)?;
        if twice > d || (twice == d && q % 2 == 1) {
            q = q.checked_add(1).ok_or(Error::Overflow)?;
        }
        Ok(Scaled {
            value: Self::from_coefficient(if n < 0 { -q } else { q })?,
            rounded: remainder != 0,
        })
    }
}
