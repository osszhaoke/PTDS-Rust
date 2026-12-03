use crate::{Error, numeric::Decimal};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nature {
    Synthetic,
    Real,
    Unknown,
}
impl Nature {
    pub fn parse(s: &str) -> Result<Self, Error> {
        match s {
            "SYNTHETIC" => Ok(Self::Synthetic),
            "REAL" => Ok(Self::Real),
            "UNKNOWN" => Ok(Self::Unknown),
            _ => Err(Error::InvalidInput),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Exact(Decimal),
    Missing,
    Unknown,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub id: String,
    pub revision: u64,
    pub metric_id: String,
    pub value: Value,
    pub unit: String,
    pub nature: Nature,
    pub time_key: String,
    pub retracted: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    pub id: String,
    pub version: String,
    pub metric_id: String,
    pub dimension: String,
    pub from_unit: String,
    pub to_unit: String,
    pub numerator: u32,
    pub denominator: u32,
    pub nonnegative: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputRef {
    pub id: String,
    pub revision: u64,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultValue {
    Exact { value: Decimal, rounded: bool },
    Missing,
    Unknown,
    Conflict,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Computed {
    pub result: ResultValue,
    pub inputs: Vec<InputRef>,
    pub excluded: Vec<InputRef>,
}

/// Business accounting never consumes the maintenance class. Maintenance must
/// still acquire real transactional storage before any release (adapter duty).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuditBudget {
    pub business_limit: u64,
    pub max_queued: u64,
}
impl AuditBudget {
    pub fn warning_threshold(self) -> Result<u64, Error> {
        self.business_limit
            .checked_sub(self.max_queued)
            .ok_or(Error::InvalidInput)
    }
    pub fn accept_new_business(self, used: u64) -> Result<bool, Error> {
        Ok(used < self.warning_threshold()?)
    }
    pub fn commit_business(self, used: u64) -> bool {
        used < self.business_limit
    }
    pub const fn maintenance_events_for_complete_operation(self) -> u64 {
        1
    }
}
