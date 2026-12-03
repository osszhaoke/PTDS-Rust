//! Common candidate/observation types; no CSV, OCR runtime or database authority.
use crate::source::{Locator, Original, SourceKind};
use crate::{Definition, Error, Result, canonical};
use ptds_core::{
    model::{Nature, Observation, Value},
    numeric::Decimal,
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ObservationData {
    pub metric_id: String,
    pub value_state: String,
    pub value: String,
    pub canonical_value: Option<String>,
    pub unit: String,
    pub time_kind: String,
    pub observed_at: String,
    pub observed_date: String,
    pub utc_offset: String,
    pub time_key: String,
    pub nature: String,
    pub trust_tier: String,
    pub trust_basis: String,
    pub note: String,
    pub location: crate::source::Locator,
    pub ordinal: String,
    pub locator_id: String,
}
impl ObservationData {
    pub fn observation(&self, id: String, revision: u64) -> Result<Observation> {
        let value = match self.value_state.as_str() {
            "EXACT" => Value::Exact(Decimal::parse(&self.value)?),
            "MISSING" => Value::Missing,
            "UNKNOWN" => Value::Unknown,
            _ => return Err(Error::new("INVALID_VALUE_STATE")),
        };
        Ok(Observation {
            id,
            revision,
            metric_id: self.metric_id.clone(),
            value,
            unit: self.unit.clone(),
            nature: Nature::parse(&self.nature)?,
            time_key: self.time_key.clone(),
            retracted: false,
        })
    }
}

impl ObservationData {
    pub fn validate(&self, defs: &[Definition]) -> Result<()> {
        self.validate_nature(defs, "SYNTHETIC")
    }
    /// Validates the data contract, not permission to store or release it.
    pub fn validate_for_profile(
        &self,
        defs: &[Definition],
        profile: &crate::provider_admission::AssetProfile,
    ) -> Result<()> {
        profile.validate()?;
        self.validate_nature(defs, &profile.nature)
    }
    fn validate_nature(&self, defs: &[Definition], nature: &str) -> Result<()> {
        let soma = nature=="SYNTHETIC" && self.note==crate::device_delivery::SOMA
            && self.metric_id==crate::device_delivery::SPO2
            && matches!(self.location,crate::source::Locator::SyntheticEvent{..});
        let nonnegative = if let crate::source::Locator::EightSleepReading{field,tool,source_unit,evidence,..}=&self.location {
            if let Some(source)=evidence{
                if source_unit.as_deref()!=Some(self.unit.as_str()) || source.measured()?!=self.value || source.at.as_deref().unwrap_or("")!=self.observed_at {return Err(Error::new("EIGHT_SCHEMA"));}
            }
            let (metric,unit)=if evidence.is_some(){crate::eight_sleep::field_definition(field,true)}else{crate::eight_sleep::resolved(field,source_unit.as_deref())};
            if self.metric_id!=metric || self.unit!=unit || self.value_state!="EXACT" ||
                tool=="get_temperature_settings" && metric!="BED.THERMAL_LEVEL" { return Err(Error::new("EIGHT_SCHEMA")); }
            matches!(metric,"SLEEP.NIGHT_DURATION"|"SLEEP.HEART_RATE")
        } else if soma {
            if self.unit!="%" || self.value_state!="EXACT" || self.time_kind!="INSTANT"
                || !self.value.parse::<u64>().is_ok_and(|n|(1..=100).contains(&n) && n.to_string()==self.value) {
                return Err(Error::new("DEVICE_INPUT_INVALID"));
            }
            true
        } else {
            let def=defs.iter().find(|d|d.metric_id==self.metric_id).ok_or(Error::new("UNKNOWN_METRIC"))?;
            if self.unit!=def.from_unit {return Err(Error::new("UNIT_MISMATCH"));}
            def.nonnegative
        };
        if self.nature != nature {
            return Err(Error::new("NATURE_NOT_ADMITTED"));
        }
        let expected = match self.value_state.as_str() {
            "EXACT" => {
                let v = Decimal::parse(&self.value)?;
                if nonnegative && v.coefficient() < 0 {
                    return Err(Error::new("INVALID_INPUT"));
                }
                Some(v.canonical())
            }
            "UNKNOWN" | "MISSING" if self.value.is_empty() => None,
            _ => return Err(Error::new("INVALID_VALUE_STATE")),
        };
        if self.canonical_value != expected
            || self.time_key
                != crate::time_profile::key(
                    &self.time_kind,
                    &self.observed_at,
                    &self.observed_date,
                    &self.utc_offset,
                )?
        {
            return Err(Error::new("DECLARATION_MISMATCH"));
        }
        if !matches!(
            (self.trust_tier.as_str(), self.trust_basis.as_str()),
            ("UNASSESSED", "")
        ) && !(self.trust_tier == "DECLARED"
            && !self.trust_basis.is_empty()
            && self.trust_basis.len() <= 256)
        {
            return Err(Error::new("INVALID_TRUST"));
        }
        if self.note.len() > 1024 || self.ordinal.parse::<usize>().is_err() {
            return Err(Error::new("LIMIT_EXCEEDED"));
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    #[serde(skip)]
    pub bytes: Vec<u8>,
    pub source_kind: SourceKind,
    pub origin_kind: String,
    pub original: Original,
    pub rows: Vec<ObservationData>,
    pub base_rows: Vec<ObservationData>,
    pub locations: Vec<Locator>,
    pub locator_ids: Vec<String>,
    pub extraction: Option<ExtractionEvidence>,
    pub edits: Vec<serde_json::Value>,
    pub csv_bom: Option<bool>,
}
impl Candidate {
    pub fn validate(&self) -> Result<()> {
        self.validate_inner(None)
    }
    pub fn validate_correction(
        &self,
        profile: &crate::provider_admission::AssetProfile,
    ) -> Result<()> {
        profile.validate()?;
        if self.source_kind != SourceKind::Csv || self.rows.len() != 1 || !self.edits.is_empty() {
            return Err(Error::new("CORRECTION_SINGLE_ROW_REQUIRED"));
        }
        self.validate_inner(Some(profile))
    }
    fn validate_inner(
        &self,
        profile: Option<&crate::provider_admission::AssetProfile>,
    ) -> Result<()> {
        if self.bytes.is_empty()
            || self.bytes.len() > 10 * 1024 * 1024
            || self.rows.is_empty()
            || self.rows.len() > 10000
            || canonical::encoded_len(&canonical::value(self)?)? > 8 * 1024 * 1024
        {
            return Err(Error::new("LIMIT_EXCEEDED"));
        }
        if self.original.sha256 != canonical::sha256(&self.bytes)
            || self.original.byte_length != self.bytes.len().to_string()
            || self.original.availability != "AVAILABLE"
        {
            return Err(Error::new("SOURCE_INTEGRITY_ERROR"));
        }
        match self.source_kind {
            SourceKind::SyntheticEvent
                if self.origin_kind == "GENERATED_EVENT"
                    && self.original.media_type == "application/vnd.ptds.synthetic-event+json"
                    && self.original.dimensions.is_none()
                    && self.csv_bom.is_none()
                    && self.extraction.is_none()
                    && self.edits.is_empty() =>
            {
                crate::synthetic_events::validate_candidate(self)?;
            }
            SourceKind::Csv
                if (self.origin_kind == "GENERATED_CSV" || self.origin_kind==crate::official_oura::ORIGIN)
                    && self.original.media_type == "text/csv"
                    && self.original.dimensions.is_none()
                    && self.csv_bom.is_some()
                    && self.extraction.is_none() => {}
            SourceKind::Xlsx if self.origin_kind=="GENERATED_WORKBOOK" && self.original.media_type=="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" && self.original.dimensions.is_none() && self.extraction.is_none() && self.csv_bom.is_none()=>{},
            SourceKind::ImageOcr
                if self.origin_kind == "GENERATED_DOCUMENT"
                    && self.original.media_type == "image/png"
                    && self.csv_bom.is_none()
                    && self.extraction.is_some() =>
            {
                // Width/height here are independently supplied by the trusted host decoder;
                // the header is an additional cross-check, not a decoder or authenticity proof.
                if self.bytes.len() < 33
                    || &self.bytes[..8] != b"\x89PNG\r\n\x1a\n"
                    || &self.bytes[12..16] != b"IHDR"
                {
                    return Err(Error::new("IMAGE_FORMAT"));
                }
                let w = u32::from_be_bytes(
                    self.bytes[16..20]
                        .try_into()
                        .map_err(|_| Error::new("IMAGE_FORMAT"))?,
                );
                let h = u32::from_be_bytes(
                    self.bytes[20..24]
                        .try_into()
                        .map_err(|_| Error::new("IMAGE_FORMAT"))?,
                );
                if w == 0
                    || h == 0
                    || u64::from(w) * u64::from(h) > 4_000_000
                    || self.original.dimensions != Some([w, h])
                {
                    return Err(Error::new("IMAGE_DIMENSION_MISMATCH"));
                }
            }
            _ => return Err(Error::new("SOURCE_NOT_ADMITTED")),
        }
        if self.base_rows.len() != self.rows.len() {
            return Err(Error::new("CANDIDATE_SET_MISMATCH"));
        }
        if !self.original.original_id.is_empty()
            && (self.locator_ids.len() != self.locations.len()
                || self.locator_ids.iter().any(String::is_empty)
                || self
                    .locator_ids
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    != self.locator_ids.len())
        {
            return Err(Error::new("LOCATOR_SET"));
        }
        if self.origin_kind==crate::official_oura::ORIGIN {
            let nature=&self.rows[0].nature;
            let original=crate::official_oura::parse(self.bytes.clone(),nature)?;
            let mut expected=original.rows;
            for (r,b) in expected.iter_mut().zip(&self.base_rows){r.locator_id=b.locator_id.clone();}
            if !self.edits.is_empty() || self.extraction.is_some() || self.csv_bom!=original.csv_bom || expected!=self.base_rows || self.locations!=original.locations {return Err(Error::new("CSV_AUTHORITY_MISMATCH"));}
        }else if self.source_kind==SourceKind::Xlsx || matches!(self.locations.first(),Some(Locator::MappedCsvRecord{..})) {
            if profile.is_some(){return Err(Error::new("SOURCE_NOT_ADMITTED"))}
            let mut parsed=match (self.source_kind.clone(),self.locations.first()) {
                (SourceKind::Csv,Some(Locator::MappedCsvRecord{mapping,..}))=>{
                    let edits=self.locations.iter().filter_map(|l|match l{Locator::MappedCsvRecord{span,reviewed_date:Some(d),..}=>Some((span.line_start.clone(),d.clone())),_=>None}).collect();
                    crate::mapped_table::corrected_candidate(self.bytes.clone(),mapping,&edits,&||false)?
                },
                #[cfg(feature="file-engineering")]
                (SourceKind::Xlsx,Some(Locator::WorkbookCell{location}))=>crate::workbook::replay(self.bytes.clone(),location)?,
                _=>return Err(Error::new("SOURCE_NOT_ADMITTED"))
            };
            for (expected,base) in parsed.rows.iter_mut().zip(&self.base_rows){expected.locator_id.clone_from(&base.locator_id)}
            if parsed.locations!=self.locations || parsed.rows!=self.base_rows || parsed.csv_bom!=self.csv_bom{return Err(Error::new("FILE_AUTHORITY_MISMATCH"))}
        }else if self.source_kind == SourceKind::Csv {
            let standard = if let Some(p) = profile {
                crate::csv_input::parse_correction(
                    self.bytes.clone(),
                    &crate::definitions()?,
                    p,
                    &|| false,
                )
            } else {
                crate::csv_input::parse(self.bytes.clone(), &crate::definitions()?, &|| false)
            };
            let parsed=standard?;
            let mut expected = parsed.rows;
            for (row, base) in expected.iter_mut().zip(&self.base_rows) {
                row.locator_id = base.locator_id.clone();
            }
            if expected != self.base_rows
                || parsed
                    .locations
                    .into_iter()
                    .map(|span| Locator::CsvRecord { span })
                    .collect::<Vec<_>>()
                    != self.locations
            {
                return Err(Error::new("CSV_AUTHORITY_MISMATCH"));
            }
        }
        if let Some(extraction) = &self.extraction {
            extraction.validate(&self.base_rows, self.bytes.len(), self.original.dimensions)?;
        }
        let mut replay = self.base_rows.clone();
        let mut previous = 0u64;
        for edit in &self.edits {
            let ordinal = edit["ordinal"]
                .as_str()
                .and_then(|x| x.parse::<usize>().ok())
                .ok_or_else(|| Error::new("EDIT_CHAIN"))?;
            let revision = edit["from_revision"]
                .as_str()
                .and_then(|x| x.parse::<u64>().ok())
                .ok_or_else(|| Error::new("EDIT_CHAIN"))?;
            if ordinal == 0
                || ordinal > replay.len()
                || revision <= previous
                || canonical::value(&replay[ordinal - 1])? != edit["before"]
            {
                return Err(Error::new("EDIT_CHAIN"));
            }
            replay[ordinal - 1] = serde_json::from_value(edit["after"].clone())
                .map_err(|_| Error::new("EDIT_CHAIN"))?;
            previous = revision;
        }
        if replay != self.rows {
            return Err(Error::new("EDIT_CHAIN"));
        }
        let defs = crate::definitions()?;
        for (i, row) in self.rows.iter().enumerate() {
            if row.ordinal != (i + 1).to_string() {
                return Err(Error::new("CANDIDATE_SET_MISMATCH"));
            }
            if row.value_state != "UNRESOLVED" {
                if let Some(p) = profile {
                    row.validate_for_profile(&defs, p)?;
                } else if self.origin_kind==crate::official_oura::ORIGIN {row.validate_nature(&defs,&self.rows[0].nature)?;} else {
                    row.validate(&defs)?;
                }
            } else if self.source_kind != SourceKind::ImageOcr
                || row.canonical_value.is_some()
                || row.nature != "SYNTHETIC"
                || row.value.len() > 4096
            {
                return Err(Error::new("INVALID_UNRESOLVED"));
            }
            if !self.original.original_id.is_empty() {
                let index = self
                    .locations
                    .iter()
                    .position(|l| l == &row.location)
                    .ok_or_else(|| Error::new("LOCATOR_MISSING"))?;
                if row.locator_id != self.locator_ids[index] {
                    return Err(Error::new("LOCATOR_ID_MISMATCH"));
                }
            }
            row.location
                .validate(self.bytes.len(), self.original.dimensions)?;
            if !self.locations.contains(&row.location) {
                return Err(Error::new("LOCATOR_MISSING"));
            }
        }
        for loc in &self.locations {
            loc.validate(self.bytes.len(), self.original.dimensions)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtractionToken {
    pub id: String,
    pub text: String,
    pub confidence: Option<String>,
    pub location: Locator,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldMapping {
    pub ordinal: String,
    pub value_token: String,
    pub unit_token: String,
    pub metric_token: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtractionEvidence {
    pub extraction_id: String,
    pub engine: String,
    pub engine_version: String,
    pub runtime_identity: String,
    pub model_identity: String,
    pub config_identity: String,
    pub mapping_version: String,
    pub raw_output: serde_json::Value,
    pub tokens: Vec<ExtractionToken>,
    pub mappings: Vec<FieldMapping>,
}
impl ExtractionEvidence {
    fn validate(
        &self,
        rows: &[ObservationData],
        bytes: usize,
        dimensions: Option<[u32; 2]>,
    ) -> Result<()> {
        if self.tokens.len() > 1000
            || self.mappings.len() != rows.len()
            || [
                &self.engine,
                &self.engine_version,
                &self.runtime_identity,
                &self.model_identity,
                &self.config_identity,
                &self.mapping_version,
            ]
            .iter()
            .any(|s| s.is_empty() || s.len() > 256)
        {
            return Err(Error::new("EXTRACTION_IDENTITY"));
        }
        if self.mapping_version=="EXAM-SCREEN/2"{
            let invalid=||Error::new("MAPPING_MISMATCH");
            let dims=dimensions.ok_or_else(invalid)?;
            let mut dates=self.tokens.iter().filter(|t|crate::provider_api::date(&t.text).is_ok());
            let mut offsets=self.tokens.iter().filter(|t|crate::time_profile::offset(&t.text).is_ok());
            let date=dates.next().ok_or_else(invalid)?;let offset=offsets.next().ok_or_else(invalid)?;
            if dates.next().is_some()||offsets.next().is_some(){return Err(invalid())}
            let boxes=self.raw_output["boxes"].as_array().ok_or_else(invalid)?;
            if boxes.len()!=self.tokens.len(){return Err(invalid())}
            let mut rects=Vec::new();
            for (i,(token,b)) in self.tokens.iter().zip(boxes).enumerate(){
                let Locator::ImageRegion{rect,..}=&token.location else{return Err(invalid())};
                if token.id!=format!("box-{i}")||b["text"]!=token.text||b["score"].as_str()!=token.confidence.as_deref()
                    ||b["rect"]!=serde_json::json!(rect.map(|n|n.to_string())){return Err(invalid())}
                rects.push(*rect)
            }
            let grouped=crate::report_layout::group(&self.tokens,&rects,dims[0],&date.id,&offset.id)?;
            if grouped.lines.len()!=self.mappings.len(){return Err(invalid())}
            for ((l,v,u),m) in grouped.lines.into_iter().zip(&self.mappings){
                if (self.tokens[l].id.as_str(),self.tokens[v].id.as_str(),self.tokens[u].id.as_str())!=(m.metric_token.as_str(),m.value_token.as_str(),m.unit_token.as_str()){return Err(invalid())}
            }
        }
        let mut tokens = std::collections::BTreeMap::new();
        for t in &self.tokens {
            if t.id.is_empty() || t.text.len() > 4096 || tokens.insert(&t.id, t).is_some() {
                return Err(Error::new("TOKEN_SET"));
            }
            t.location.validate(bytes, dimensions)?;
        }
        let mut mapped = std::collections::BTreeSet::new();
        for (i, m) in self.mappings.iter().enumerate() {
            if m.ordinal != (i + 1).to_string() || !mapped.insert(&m.ordinal) {
                return Err(Error::new("MAPPING_SET"));
            }
            let value = tokens
                .get(&m.value_token)
                .ok_or_else(|| Error::new("TOKEN_MISSING"))?;
            let unit = tokens
                .get(&m.unit_token)
                .ok_or_else(|| Error::new("TOKEN_MISSING"))?;
            let label = tokens.get(&m.metric_token).ok_or_else(|| Error::new("TOKEN_MISSING"))?;
            let units_match = if self.mapping_version == "DEVICE-SCREEN/1" {
                crate::ocr_mapping::screen_field(&label.text, &unit.text)
                    == Some((rows[i].metric_id.as_str(), rows[i].unit.as_str()))
            } else if matches!(self.mapping_version.as_str(),"EXAM-SCREEN/1"|"EXAM-SCREEN/2") {
                crate::ocr_mapping::exam_field(&label.text, &unit.text)
                    == Some((rows[i].metric_id.as_str(), rows[i].unit.as_str(), rows[i].note.as_str()))
            } else { rows[i].unit == unit.text };
            if !units_match || rows[i].value != value.text
                || rows[i].location != value.location
            {
                return Err(Error::new("MAPPING_MISMATCH"));
            }
        }
        Ok(())
    }
}
