use crate::{Error, Metric, PREVIEW_SCHEMA, Rational, Result, TypedValue, digest, is_sha256};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum ReportAnchor {
    Draft {
        draft_id: String,
    },
    Saved {
        original_id: String,
        transcription_revision: String,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceContext {
    pub anchor: ReportAnchor,
    pub source_sha256: String,
    pub timezone: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Location {
    pub page: String,
    #[serde(rename = "box")]
    pub bounds: [String; 4],
}
impl Location {
    fn validate(&self) -> Result<()> {
        fn coordinate(s: &str, max: u32) -> Result<u32> {
            let n = s
                .parse::<u32>()
                .map_err(|_| Error::new("LOCATION_INVALID"))?;
            if n > max || s != n.to_string() {
                return Err(Error::new("LOCATION_INVALID"));
            }
            Ok(n)
        }
        let page = coordinate(&self.page, 32)?;
        let [x, y, r, b] = [
            coordinate(&self.bounds[0], 10000)?,
            coordinate(&self.bounds[1], 10000)?,
            coordinate(&self.bounds[2], 10000)?,
            coordinate(&self.bounds[3], 10000)?,
        ];
        if page == 0 || x >= r || y >= b {
            return Err(Error::new("LOCATION_INVALID"));
        }
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fields {
    pub test: String,
    pub result: String,
    pub unit: String,
    pub range: String,
    pub flag: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Precision {
    Date,
    Minute,
    Second,
    Unknown,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceTime {
    pub value: Option<String>,
    pub precision: Precision,
    pub timezone: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceText {
    pub text: String,
    pub source_ref: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Conditions {
    pub specimen: Option<EvidenceText>,
    pub method: Option<EvidenceText>,
    pub calibration: Option<EvidenceText>,
    pub measure_property: Option<EvidenceText>,
    pub unit_basis: Option<EvidenceText>,
    pub catalog: Option<EvidenceText>,
    pub local_code: Option<EvidenceText>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedRow {
    pub row_key: String,
    pub location: Location,
    pub other_locations: Vec<Location>,
    pub raw_fields: Fields,
    pub reviewed_fields: Fields,
    pub review_status: String,
    pub clinical_time: SourceTime,
    pub report_time: Option<SourceTime>,
    pub entered_time: Option<SourceTime>,
    pub conditions: Conditions,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceSet {
    pub versions: BTreeMap<String, String>,
    pub sha256: BTreeMap<String, String>,
}
impl ResourceSet {
    pub fn fingerprint(&self) -> Result<String> {
        if self.versions.is_empty()
            || self.versions.keys().ne(self.sha256.keys())
            || self.sha256.values().any(|h| !is_sha256(h))
            || self
                .versions
                .iter()
                .any(|(k, v)| k.trim().is_empty() || v.trim().is_empty())
        {
            return Err(Error::new("RESOURCE_SET_INVALID"));
        }
        digest("P0-NORM/1/resources", self)
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewRequest {
    pub schema: String,
    pub nature: String,
    pub source_context: SourceContext,
    pub resource_set_digest: String,
    pub rows: Vec<ReviewedRow>,
}
impl PreviewRequest {
    pub fn validate(&self, rs: &ResourceSet) -> Result<()> {
        if self.schema != PREVIEW_SCHEMA {
            return Err(Error::new("UNSUPPORTED_VERSION"));
        }
        if self.nature != "SYNTHETIC" {
            return Err(Error::new("NATURE_NOT_ADMITTED"));
        }
        if self.resource_set_digest != rs.fingerprint()? {
            return Err(Error::new("RESOURCE_CHANGED"));
        }
        let c = &self.source_context;
        let anchored = match &c.anchor {
            ReportAnchor::Draft { draft_id } => !draft_id.trim().is_empty(),
            ReportAnchor::Saved {
                original_id,
                transcription_revision,
            } => !original_id.trim().is_empty() && !transcription_revision.trim().is_empty(),
        };
        if !anchored || !is_sha256(&c.source_sha256) || c.timezone.trim().is_empty() {
            return Err(Error::new("SOURCE_INVALID"));
        }
        if self.rows.len() > 256 {
            return Err(Error::new("ROW_LIMIT"));
        }
        let mut keys = BTreeSet::new();
        for r in &self.rows {
            if r.row_key.trim().is_empty() || !keys.insert(&r.row_key) {
                return Err(Error::new("ROW_KEY_INVALID"));
            }
            r.location.validate()?;
            for loc in &r.other_locations {
                loc.validate()?;
            }
            if r.clinical_time.value.is_none() != (r.clinical_time.precision == Precision::Unknown)
            {
                return Err(Error::new("TIME_PRECISION_INVALID"));
            }
        }
        Ok(())
    }
    pub fn row_digest(&self, r: &ReviewedRow) -> Result<String> {
        digest(
            "P0-NORM/1/row",
            &(
                &self.nature,
                &self.source_context,
                r,
                &self.resource_set_digest,
            ),
        )
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    Eligible,
    NeedsContext,
    Ambiguous,
    Unsupported,
    OutOfScope,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reason {
    pub code: String,
    pub fields: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conversion {
    pub original_operator: String,
    pub original_literal: String,
    pub original_unit: String,
    pub canonical_unit: String,
    pub factor: Rational,
    pub offset: Rational,
    pub conversion_ref: String,
    pub display: String,
    pub display_rounded: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    pub id: String,
    pub version: String,
    pub dictionary_version: String,
    pub conditions: Conditions,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Coding {
    pub system: String,
    pub code: String,
    pub version: String,
    pub basis: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovedCoding {
    pub coding: Coding,
    pub approval_ref: String,
    pub scope: String,
    pub effective_date: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub metric_id: Metric,
    pub typed_value: Option<TypedValue>,
    pub unresolved: Option<Reason>,
    pub source_evidence: Vec<EvidenceText>,
    pub conversion: Option<Conversion>,
    pub versioned_mapping: Mapping,
    pub candidate_codes: Vec<Coding>,
    pub approved_coding: Vec<ApprovedCoding>,
}
impl Choice {
    pub fn candidate_key(&self, request: &PreviewRequest, row: &ReviewedRow) -> Result<String> {
        if !self.metric_id.is_numeric()
            || !self.approved_coding.is_empty()
            || self.typed_value.is_some() == self.unresolved.is_some()
        {
            return Err(Error::new("CANDIDATE_INVALID"));
        }
        if let Some(value) = &self.typed_value {
            if value.metric_id != self.metric_id {
                return Err(Error::new("METRIC_VALUE_MISMATCH"));
            }
            value.validate()?;
        }
        if let Some(c) = &self.conversion {
            c.factor.components()?;
            c.offset.components()?;
        }
        digest("P0-NORM/1/candidate", &(request.row_digest(row)?, self))
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    pub candidate_key: String,
    pub choice: Choice,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowPreview {
    pub row_key: String,
    pub status: Status,
    pub reasons: Vec<Reason>,
    pub candidates: Vec<Candidate>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewResponse {
    pub schema: String,
    pub resource_set_digest: String,
    pub rows: Vec<RowPreview>,
}
impl PreviewResponse {
    /// Verify untrusted module responses before showing adoptable choices.
    pub fn validate(&self, request: &PreviewRequest, resources: &ResourceSet) -> Result<()> {
        request.validate(resources)?;
        if self.schema != PREVIEW_SCHEMA
            || self.resource_set_digest != request.resource_set_digest
            || self.rows.len() != request.rows.len()
        {
            return Err(Error::new("PREVIEW_MISMATCH"));
        }
        let mut rows: BTreeMap<_, _> = request
            .rows
            .iter()
            .map(|r| (r.row_key.as_str(), r))
            .collect();
        let mut last: Option<(u32, &str)> = None;
        for result in &self.rows {
            let row = rows
                .remove(result.row_key.as_str())
                .ok_or(Error::new("ROW_KEY_INVALID"))?;
            let order = (
                row.location
                    .page
                    .parse()
                    .map_err(|_| Error::new("LOCATION_INVALID"))?,
                row.row_key.as_str(),
            );
            if last.is_some_and(|prev| prev >= order) {
                return Err(Error::new("PREVIEW_ORDER"));
            }
            last = Some(order);
            if result.status == Status::Eligible {
                if result.candidates.len() != 1 || result.candidates[0].choice.typed_value.is_none()
                {
                    return Err(Error::new("CANDIDATE_INVALID"));
                }
            } else if result.reasons.is_empty() {
                return Err(Error::new("REASON_REQUIRED"));
            }
            let mut prior: Option<&str> = None;
            for candidate in &result.candidates {
                if prior.is_some_and(|v| v >= candidate.candidate_key.as_str())
                    || candidate.candidate_key != candidate.choice.candidate_key(request, row)?
                {
                    return Err(Error::new("CANDIDATE_KEY_MISMATCH"));
                }
                prior = Some(&candidate.candidate_key);
            }
        }
        Ok(())
    }
}
