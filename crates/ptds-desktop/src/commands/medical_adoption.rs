use super::medical_preview::{RowEvidence, prepare, report_choices};
use ptds_app::{Error, Result, canonical, report};
use ptds_medical_contract::{Metric, ReportAnchor, Status, UnknownFlagReason};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Manual {
    metric: Metric,
    state: Option<bool>,
    reason: Option<UnknownFlagReason>,
    day: String,
}
fn invalid() -> Error {
    Error::new("MEDICAL_SELECTION_INVALID")
}
pub(super) fn material(
    document: &Value,
    anchor: ReportAnchor,
    q: &Value,
    cancel: &dyn Fn() -> bool,
) -> Result<Value> {
    let review: report::Review =
        serde_json::from_value(q["review"].clone()).map_err(|_| invalid())?;
    let verified: Vec<String> =
        serde_json::from_value(q["verified"].clone()).map_err(|_| invalid())?;
    let evidence: RowEvidence =
        serde_json::from_value(q["evidence"].clone()).map_err(|_| invalid())?;
    let choices: BTreeMap<String, String> =
        serde_json::from_value(q["choices"].clone()).map_err(|_| invalid())?;
    let manual: Vec<Manual> = serde_json::from_value(q["manual"].clone()).map_err(|_| invalid())?;
    if verified.len() > 256
        || choices.len() > 256
        || manual.len() > 9
        || choices.is_empty() && manual.is_empty()
    {
        return Err(invalid());
    }
    let (input, resources) = prepare(document, &review, anchor, &verified, &evidence)?;
    if q["resource_digest"] != input.resource_set_digest {
        return Err(Error::new("RESOURCE_CHANGED"));
    }
    let map = |e: ptds_medical_contract::Error| Error::new(e.code);
    let preview = report_choices(&input, &resources, cancel)?;
    let mut entries = vec![];
    for (key, selected) in choices {
        let row = input
            .rows
            .iter()
            .find(|r| r.row_key == key && r.review_status == "REVIEWED")
            .ok_or_else(invalid)?;
        let found = preview
            .rows
            .iter()
            .find(|r| r.row_key == key && r.status == Status::Eligible)
            .and_then(|r| r.candidates.iter().find(|c| c.candidate_key == selected))
            .ok_or(Error::new("PREVIEW_EXPIRED"))?;
        let typed = found.choice.typed_value.as_ref().ok_or_else(invalid)?;
        entries.push(json!({"kind":"REPORT_ROW","item_key":key,"candidate_key":selected,"typed":typed,
            "unit":found.choice.conversion.as_ref().map(|c|&c.canonical_unit),"clinical_time":row.clinical_time,
            "timezone":input.source_context.timezone,"row":row,"choice":found.choice,"status":"ACTIVE"}));
    }
    let mut manual_keys = BTreeSet::new();
    for flag in manual {
        ptds_app::provider_api::date(&flag.day)?;
        let value = ptds_medical_normalization::manual_flag(flag.metric, flag.state, flag.reason)
            .map_err(map)?;
        let metric = canonical::value(&flag.metric)?;
        let key = format!("{}:{}", metric.as_str().ok_or_else(invalid)?, flag.day);
        if !manual_keys.insert(key.clone()) {
            return Err(invalid());
        }
        entries.push(json!({"kind":"MANUAL","item_key":key,"typed":value,"unit":null,"status":"ACTIVE",
            "clinical_time":{"value":flag.day,"precision":"DATE","timezone":null},"timezone":input.source_context.timezone}));
    }
    entries.sort_by(|a, b| a["item_key"].as_str().cmp(&b["item_key"].as_str()));
    Ok(
        json!({"schema":"P0-OBS/1","resource_digest":input.resource_set_digest,"resources":resources,
        "review":review,"observations":entries,"expected":q.get("expected").cloned().unwrap_or_else(||json!({}))}),
    )
}

pub(super) fn withdrawal(saved: &Value, q: &Value) -> Result<Value> {
    let id = q["withdraw"]["id"].as_str().ok_or_else(invalid)?;
    let revision = q["withdraw"]["revision"].as_str().ok_or_else(invalid)?;
    let all = saved["report"]["observations"]
        .as_array()
        .ok_or_else(invalid)?;
    let head = all
        .iter()
        .filter(|f| f["id"] == id)
        .max_by_key(|f| f["revision"].as_str().and_then(|v| v.parse::<u64>().ok()))
        .ok_or_else(invalid)?;
    if head["revision"] != revision || head["item"]["status"] != "ACTIVE" {
        return Err(Error::new("VERSION_CONFLICT"));
    }
    let mut item = head["item"].clone();
    item["status"] = json!("RETRACTED");
    item["prior_revision"] = json!(revision);
    let resources = ptds_medical_normalization::resource_set().map_err(|e| Error::new(e.code))?;
    Ok(
        json!({"schema":"P0-OBS/1","resource_digest":resources.fingerprint().map_err(|e|Error::new(e.code))?,
        "resources":resources,"review":saved["report"]["history"][0]["review"],"observations":[item],"expected":{(id):revision}}),
    )
}
