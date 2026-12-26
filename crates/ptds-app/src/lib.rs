#![forbid(unsafe_code)]
pub mod access;
pub mod canonical;
pub mod commands;
pub mod compute;
pub mod csv_input;
pub mod device_comparison;
pub mod mapped_table;
mod table_encoding;
mod report_layout;
#[cfg(feature="file-engineering")]
pub mod workbook;
pub mod definitions;
pub mod device_delivery;
pub mod export;
pub mod grants;
pub mod garmin_personal;
pub mod eight_sleep;
pub mod host_contract;
pub mod ingest;
pub mod manual;
pub mod oura;
pub mod oura_calendar;
pub mod ports;
pub mod provider_admission;
pub mod provider_api;
pub mod source;
pub mod synthetic_events;
pub mod time_profile;
pub mod whoop;
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub code: &'static str,
    pub record: Option<usize>,
    pub byte_start: Option<usize>,
    pub physical_line: Option<usize>,
    /// One-based resource page, only for bounded standing-window diagnostics.
    pub provider_page: Option<usize>,
}
impl Error {
    pub const fn new(code: &'static str) -> Self {
        Self {
            code,
            record: None,
            byte_start: None,
            physical_line: None,
            provider_page: None,
        }
    }
    pub fn located(mut self, byte: usize, line: usize) -> Self {
        self.byte_start = Some(byte);
        self.physical_line = Some(line);
        self
    }
    pub fn at(mut self, n: usize) -> Self {
        self.record = Some(n);
        self
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.code)
    }
}
impl std::error::Error for Error {}
impl From<ptds_core::Error> for Error {
    fn from(e: ptds_core::Error) -> Self {
        Self::new(e.code())
    }
}
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub id: String,
    pub version: String,
    pub metric_id: String,
    pub dimension: String,
    pub from_unit: String,
    pub to_unit: String,
    pub numerator: String,
    pub denominator: String,
    pub nonnegative: bool,
    pub operation: String,
    pub numeric_profile: String,
    pub time_profile: String,
    pub selection_profile: String,
}
impl Definition {
    pub fn validate(&self) -> Result<ptds_core::model::Definition> {
        if self.operation != "SCALE_RATIO"
            || self.numeric_profile != ptds_core::numeric::PROFILE
            || self.time_profile != "TIME-FIXED-OFFSET/1"
            || self.selection_profile != "REQUIRE_SINGLE/1"
        {
            return Err(Error::new("UNSUPPORTED_DEFINITION"));
        }
        let n = self
            .numerator
            .parse::<u32>()
            .map_err(|_| Error::new("INVALID_DEFINITION"))?;
        let d = self
            .denominator
            .parse::<u32>()
            .map_err(|_| Error::new("INVALID_DEFINITION"))?;
        if n == 0
            || d == 0
            || n > 1_000_000
            || d > 1_000_000
            || n.to_string() != self.numerator
            || d.to_string() != self.denominator
            || self.id.is_empty()
            || self.version != "1"
        {
            return Err(Error::new("INVALID_DEFINITION"));
        }
        Ok(ptds_core::model::Definition {
            id: self.id.clone(),
            version: self.version.clone(),
            metric_id: self.metric_id.clone(),
            dimension: self.dimension.clone(),
            from_unit: self.from_unit.clone(),
            to_unit: self.to_unit.clone(),
            numerator: n,
            denominator: d,
            nonnegative: self.nonnegative,
        })
    }
}
pub fn definitions() -> Result<Vec<Definition>> {
    let mut definitions: Vec<Definition> = [
        include_bytes!("../../../resources/duration-seconds-v1.json").as_slice(),
        include_bytes!("../../../resources/length-meters-v1.json").as_slice(),
    ]
    .into_iter()
    .map(|b| {
        let v = canonical::parse(b)?;
        let d: Definition =
            serde_json::from_value(v).map_err(|_| Error::new("INVALID_DEFINITION"))?;
        d.validate()?;
        Ok(d)
    })
    .collect::<Result<Vec<_>>>()?;
    let additional: Vec<Definition> = serde_json::from_value(canonical::parse(include_bytes!(
        "../../../resources/oura-first-fields-v1.json"
    ))?)
    .map_err(|_| Error::new("INVALID_DEFINITION"))?;
    for definition in &additional {
        definition.validate()?;
    }
    definitions.extend(additional);
    definitions.sort_by(|a, b| a.id.cmp(&b.id).then(a.version.cmp(&b.version)));
    Ok(definitions)
}

pub mod ocr_mapping;

pub mod connect_contract;

pub mod official_oura;
pub mod single_batch;

pub mod ui_locale;
pub mod medical_adoption;
pub mod report;
