//! Fixed synthetic-table mapping. Engine output is evidence, never authority or confirmation.
use crate::ingest::{
    Candidate, ExtractionEvidence, ExtractionToken, FieldMapping, ObservationData,
};
use crate::source::{Locator, Original, SourceKind, inverse_rect};
use crate::{Error, Result, canonical};
use serde_json::Value;
const CROPS: [[u32; 4]; 7] = [
    [95, 460, 600, 550],
    [620, 460, 920, 550],
    [940, 460, 1110, 550],
    [95, 620, 600, 710],
    [620, 620, 920, 710],
    [940, 620, 1110, 710],
    [340, 830, 1100, 920],
];
fn text(v: &Value, key: &str) -> Result<String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|x| x.len() <= 4096)
        .map(str::to_owned)
        .ok_or_else(|| Error::new("OCR_SCHEMA"))
}
fn number(v: &Value) -> Result<u32> {
    let s = v.as_str().ok_or_else(|| Error::new("OCR_SCHEMA"))?;
    let n = s.parse::<u32>().map_err(|_| Error::new("OCR_SCHEMA"))?;
    if n.to_string() != s {
        return Err(Error::new("OCR_SCHEMA"));
    }
    Ok(n)
}
/// Known label words may be separated by OCR word-box spaces; values/units are never cleaned.
pub fn metric(label: &str) -> &str {
    match label.replace(' ', "").as_str() {
        "工序时长" => "EXAMPLE.DURATION",
        "材料长度" => "EXAMPLE.LENGTH",
        _ => "UNMAPPED",
    }
}
/// `decoded` is supplied by the trusted host's independent PNG decoder, not this worker.
/// `identity` comes from the admitted, hash-bound engine configuration.
pub fn candidate(
    bytes: Vec<u8>,
    decoded: [u32; 2],
    worker: Value,
    identity: &Value,
) -> Result<Candidate> {
    if canonical::bytes(&worker)?.len() > 8 * 1024 * 1024
        || worker["status"] != "CANDIDATE_ONLY"
        || &worker["identity"] != identity
        || worker["sha256"] != canonical::sha256(&bytes)
    {
        return Err(Error::new("OCR_IDENTITY_MISMATCH"));
    }
    let dimensions = worker["dimensions"]
        .as_array()
        .ok_or_else(|| Error::new("OCR_SCHEMA"))?;
    if dimensions.len() != 2 || [number(&dimensions[0])?, number(&dimensions[1])?] != decoded {
        return Err(Error::new("IMAGE_DIMENSION_MISMATCH"));
    }
    let rotation =
        u16::try_from(number(&worker["rotation"])?).map_err(|_| Error::new("OCR_SCHEMA"))?;
    let cells = worker["cells"]
        .as_array()
        .ok_or_else(|| Error::new("OCR_SCHEMA"))?;
    if cells.len() != 7 {
        return Err(Error::new("OCR_FIELD_SET"));
    }
    if !text(&cells[6], "text")?.is_empty() {
        return Err(Error::new("UNSUPPORTED_TIME"));
    }
    let mut locations = Vec::new();
    let mut tokens = Vec::new();
    for (i, cell) in cells.iter().enumerate() {
        let r = cell["engine_rect"]
            .as_array()
            .ok_or_else(|| Error::new("OCR_SCHEMA"))?;
        if r.len() != 4 {
            return Err(Error::new("OCR_SCHEMA"));
        }
        let rect = [
            number(&r[0])?,
            number(&r[1])?,
            number(&r[2])?,
            number(&r[3])?,
        ];
        if rect != CROPS[i] {
            return Err(Error::new("OCR_TEMPLATE_MISMATCH"));
        }
        let location = Locator::ImageRegion {
            page: 0,
            width: decoded[0],
            height: decoded[1],
            rect: inverse_rect(rect, decoded[0], decoded[1], rotation)?,
            rotation,
            engine_rect: rect,
            engine_coordinates: "TOP_LEFT_HALF_OPEN_PIXELS".into(),
        };
        location.validate(bytes.len(), Some(decoded))?;
        tokens.push(ExtractionToken {
            id: format!("cell-{}", i + 1),
            text: text(cell, "text")?,
            confidence: if cell["confidence"].is_null() {
                None
            } else {
                Some(text(cell, "confidence")?)
            },
            location: location.clone(),
        });
        locations.push(location);
    }
    let mut rows = Vec::new();
    let mut mappings = Vec::new();
    for i in 0..2 {
        let n = i * 3;
        rows.push(ObservationData {
            metric_id: metric(&tokens[n].text).into(),
            value_state: "UNRESOLVED".into(),
            value: tokens[n + 1].text.clone(),
            canonical_value: None,
            unit: tokens[n + 2].text.clone(),
            time_kind: "UNKNOWN".into(),
            observed_at: String::new(),
            observed_date: String::new(),
            utc_offset: String::new(),
            time_key: "UNKNOWN".into(),
            nature: "SYNTHETIC".into(),
            trust_tier: "UNASSESSED".into(),
            trust_basis: String::new(),
            note: String::new(),
            location: locations[n + 1].clone(),
            ordinal: (i + 1).to_string(),
            locator_id: String::new(),
        });
        mappings.push(FieldMapping {
            ordinal: (i + 1).to_string(),
            metric_token: tokens[n].id.clone(),
            value_token: tokens[n + 1].id.clone(),
            unit_token: tokens[n + 2].id.clone(),
        });
    }
    let extraction = ExtractionEvidence {
        extraction_id: String::new(),
        engine: text(&worker, "engine")?,
        engine_version: text(identity, "engine_version")?,
        runtime_identity: text(identity, "runtime_identity")?,
        model_identity: text(identity, "model_identity")?,
        config_identity: text(identity, "config_identity")?,
        mapping_version: "SYN-TABLE-CELLS/1-REVIEW-REQUIRED".into(),
        raw_output: worker,
        tokens,
        mappings,
    };
    let result = Candidate {
        original: Original {
            original_id: String::new(),
            media_type: "image/png".into(),
            sha256: canonical::sha256(&bytes),
            byte_length: bytes.len().to_string(),
            dimensions: Some(decoded),
            availability: "AVAILABLE".into(),
        },
        bytes,
        source_kind: SourceKind::ImageOcr,
        origin_kind: "GENERATED_DOCUMENT".into(),
        base_rows: rows.clone(),
        rows,
        locations,
        locator_ids: Vec::new(),
        extraction: Some(extraction),
        edits: Vec::new(),
        csv_bom: None,
    };
    result.validate()?;
    Ok(result)
}

/// Exact dictionary for the isolated device screenshot layout. Case matters for units.
pub(crate) fn screen_field(label: &str, unit: &str) -> Option<(&'static str, &'static str)> {
    match (label,unit) {
        ("Steps" | "每日步数" | "步数", "count" | "steps" | "步") => Some(("ACTIVITY.STEPS","count")),
        ("Sleep" | "逐段睡眠时长", "s" | "seconds" | "秒") => Some(("SLEEP.PERIOD_DURATION","s")),
        _ => None,
    }
}

fn screen_coordinates<const N: usize>(value: &Value) -> Result<[u32;N]> {
    let values=value.as_array().filter(|v|v.len()==N).ok_or(Error::new("OCR_SCHEMA"))?;
    let mut coordinates=[0;N];
    for (coordinate, item) in coordinates.iter_mut().zip(values) { *coordinate=number(item)?; }
    Ok(coordinates)
}

pub fn device_screen(bytes: Vec<u8>, output: Value, identity: &Value) -> Result<Candidate> {
    screen(bytes, output, identity, false)
}

pub(crate) fn exam_field(label: &str, unit: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match (label, unit) {
        ("Length" | "长度", "cm") => Some(("EXAMPLE.LENGTH", "cm", "Exam: length")),
        ("Time" | "时长", "ms") => Some(("EXAMPLE.DURATION", "ms", "Exam: elapsed time")),
        _ => None,
    }
}

pub fn exam_screen(bytes: Vec<u8>, output: Value, identity: &Value) -> Result<Candidate> {
    screen(bytes, output, identity, true)
}

fn screen(bytes: Vec<u8>, output: Value, identity: &Value, exam: bool) -> Result<Candidate> {
    let invalid = || Error::new("SCREEN_MAPPING_REQUIRED");
    let dims:[u32;2] = screen_coordinates(&output["dimensions"])?;
    if output["format"]!="DEVICE-SCREEN/1" || output["engine"]!="PADDLEOCR"
        || output["sha256"]!=canonical::sha256(&bytes) { return Err(Error::new("SOURCE_INTEGRITY_ERROR")); }
    let boxes=output["boxes"].as_array().ok_or_else(invalid)?;
    if boxes.is_empty() || boxes.len()>1000 {return Err(invalid());}
    let mut tokens=Vec::new();
    let mut rects=Vec::new();
    for (index,b) in boxes.iter().enumerate(){
        let rect:[u32;4]=screen_coordinates(&b["rect"])?;
        let location=Locator::ImageRegion{page:0,width:dims[0],height:dims[1],rect,rotation:0,
            engine_rect:rect,engine_coordinates:"TOP_LEFT_HALF_OPEN_PIXELS".into()};
        location.validate(bytes.len(),Some(dims))?;
        tokens.push(ExtractionToken{id:format!("box-{index}"),text:text(b,"text")?,
            confidence:Some(text(b,"score")?),location});
        rects.push(rect);
    }
    let dates:Vec<_>=tokens.iter().filter(|t|crate::provider_api::date(&t.text).is_ok()).collect();
    let offsets:Vec<_>=tokens.iter().filter(|t|crate::time_profile::offset(&t.text).is_ok()).collect();
    let ([date],[offset])=(dates.as_slice(),offsets.as_slice()) else {return Err(invalid())};
    let mut mapped=std::collections::BTreeSet::from([date.id.clone(),offset.id.clone()]);
    let mut rows=Vec::new();let mut mappings=Vec::new();
    let mut geometric=false;
    let lines = if exam {
        let layout=crate::report_layout::group(&tokens,&rects,dims[0],&date.id,&offset.id)?;
        geometric=layout.multiple_panels||!layout.auxiliary.is_empty();
        for i in layout.auxiliary {mapped.insert(tokens[i].id.clone());}
        layout.lines
    } else {
        let mut lines=Vec::new();
        for (index,label) in tokens.iter().enumerate() {
            if !matches!(label.text.as_str(),"Steps"|"每日步数"|"步数"|"Sleep"|"逐段睡眠时长"){continue}
            let bounds=rects[index];
            let mut adjacent:Vec<usize>=rects.iter().enumerate().filter_map(|(i,r)|{
                let mid=(r[1]+r[3])/2;
                (r[0]>=bounds[2] && (bounds[1]..bounds[3]).contains(&mid)).then_some(i)
            }).collect();
            adjacent.sort_by_key(|i|rects[*i][0]);
            let [v,u]=adjacent.as_slice() else{return Err(invalid())};
            lines.push((index,*v,*u));
        }
        lines
    };
    for (label,v,u) in &lines {
        let label=&tokens[*label];
        let value=&tokens[*v]; let unit=&tokens[*u];
        let (metric,canonical_unit,note)=if exam {
            exam_field(&label.text,&unit.text).ok_or_else(invalid)?
        } else {
            let (metric,unit)=screen_field(&label.text,&unit.text).ok_or_else(invalid)?;
            if value.text.is_empty() || !value.text.bytes().all(|c| c.is_ascii_digit()){return Err(invalid())}
            (metric,unit,"")
        };
        let parsed=ptds_core::numeric::Decimal::parse(&value.text);
        let canonical_value=if exam { parsed.ok().map(|v|v.canonical()) } else { Some(parsed?.canonical()) };
        for id in [&label.id,&value.id,&unit.id] {if !mapped.insert(id.clone()){return Err(invalid())}}
        let ordinal=(rows.len()+1).to_string();
        rows.push(ObservationData{metric_id:metric.into(),value_state:if canonical_value.is_some(){"EXACT"}else{"UNRESOLVED"}.into(),value:value.text.clone(),
            canonical_value,unit:canonical_unit.into(),
            time_kind:"DATE".into(),observed_at:String::new(),observed_date:date.text.clone(),utc_offset:offset.text.clone(),
            time_key:crate::time_profile::key("DATE","",&date.text,&offset.text)?,nature:"SYNTHETIC".into(),
            trust_tier:"UNASSESSED".into(),trust_basis:String::new(),note:note.into(),location:value.location.clone(),
            ordinal:ordinal.clone(),locator_id:String::new()});
        mappings.push(FieldMapping{ordinal,metric_token:label.id.clone(),value_token:value.id.clone(),unit_token:unit.id.clone()});
    }
    if rows.is_empty() || mapped.len()!=tokens.len(){return Err(invalid())}
    let locations=tokens.iter().map(|t|t.location.clone()).collect();
    let result=Candidate{original:Original{original_id:String::new(),media_type:"image/png".into(),sha256:canonical::sha256(&bytes),
        byte_length:bytes.len().to_string(),dimensions:Some(dims),availability:"AVAILABLE".into()},bytes,
        source_kind:SourceKind::ImageOcr,origin_kind:"GENERATED_DOCUMENT".into(),base_rows:rows.clone(),rows,locations,
        locator_ids:vec![],edits:vec![],csv_bom:None,extraction:Some(ExtractionEvidence{extraction_id:String::new(),engine:"PADDLEOCR".into(),
        engine_version:text(identity,"engine_version")?,runtime_identity:text(identity,"runtime_identity")?,model_identity:text(identity,"model_identity")?,
        config_identity:text(identity,"config_identity")?,mapping_version:if geometric {"EXAM-SCREEN/2"}else if exam {"EXAM-SCREEN/1"} else {"DEVICE-SCREEN/1"}.into(),raw_output:output,tokens,mappings})};
    result.validate()?;Ok(result)
}
