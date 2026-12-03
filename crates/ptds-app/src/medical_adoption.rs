//! Command binding for adopted synthetic report evidence. No clinical interpretation lives here.
use crate::{Error, Result, canonical};
use serde_json::{Value, json};

pub const IMPORT: &str = "P0_IMPORT_AND_ADOPT";
pub const APPEND: &str = "P0_ADOPT_REPORT";
pub const PROFILE: &str = "P0-EXPLICIT-SELECTION/1";
pub fn is_action(op: &str) -> bool {
    matches!(op, IMPORT | APPEND)
}
pub fn digest(tag: &str, value: &Value) -> Result<String> {
    canonical::digest("input/1", &json!([tag, value]))
}
pub fn payload(
    document: &Value,
    label: &str,
    original: Option<&str>,
    previous: Option<&str>,
    material: &Value,
) -> Result<Value> {
    let rows = material["observations"]
        .as_array()
        .filter(|v| !v.is_empty() && v.len() <= 265)
        .ok_or(Error::new("MEDICAL_SELECTION_REQUIRED"))?;
    let mut summary = Vec::with_capacity(rows.len());
    for row in rows {
        let mut item = json!({"key":row["item_key"],"metric":row["typed"]["metric_id"],"value":row["typed"]["value"],
                            "unit":row["unit"],"day":row["clinical_time"]["value"]});
        if row["status"] == "RETRACTED" {
            item["intent"] = json!("RETRACT");
        }
        summary.push(item);
    }
    let review = &material["review"];
    let included = review["rows"]
        .as_array()
        .ok_or(Error::new("REPORT_INVALID"))?
        .iter()
        .filter(|r| r["included"] == true)
        .count();
    Ok(
        json!({"format":"P0-OBS/1","label":label,"original":original,"previous":previous,
        "sha256":document["sha256"],"draft_digest":canonical::digest("input/1",document)?,
        "transcription_digest":digest("P0-TRANSCRIPTION/1",review)?,"transcribed":included.to_string(),
        "selection_digest":digest("P0-ADOPTION/1",material)?,"items":rows.len().to_string(),
        "resources":material["resource_digest"],"selection_profile":PROFILE,"selection":summary}),
    )
}
