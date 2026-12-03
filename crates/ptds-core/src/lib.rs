//! Domain independent, deterministic value and admission rules. No I/O.
#![forbid(unsafe_code)]
pub mod confirmation;
pub mod grant;
pub mod model;
pub mod numeric;
pub mod selection;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    InvalidInput,
    UnsupportedInterval,
    UnsupportedComparator,
    Precision,
    Overflow,
    DivisionByZero,
    UnitMismatch,
    NatureMismatch,
    LimitExceeded,
    ConfirmationExpired,
    BindingMismatch,
    Cancelled,
}
impl Error {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidInput => "INVALID_INPUT",
            Self::UnsupportedInterval => "UNSUPPORTED_INTERVAL",
            Self::UnsupportedComparator => "UNSUPPORTED_COMPARATOR",
            Self::Precision => "PRECISION_EXCEEDED",
            Self::Overflow => "OVERFLOW",
            Self::DivisionByZero => "DIVISION_BY_ZERO",
            Self::UnitMismatch => "UNIT_MISMATCH",
            Self::NatureMismatch => "NATURE_MISMATCH",
            Self::LimitExceeded => "LIMIT_EXCEEDED",
            Self::ConfirmationExpired => "CONFIRMATION_EXPIRED",
            Self::BindingMismatch => "BINDING_MISMATCH",
            Self::Cancelled => "CANCELLED",
        }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}
impl std::error::Error for Error {}
