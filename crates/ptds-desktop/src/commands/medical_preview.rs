//! Read-only preview of reviewed rows in a synthetic node. The host owns the document and its hash.
use ptds_app::{report, Error, Result};
use ptds_medical_contract as medical;
use serde_json::Value;
use std::collections::BTreeMap;

fn invalid() -> Error {
    Error::new("REPORT_INVALID")
}
fn text(v: &Value) -> Result<String> {
    v.as_str().map(str::to_owned).ok_or_else(invalid)
}
fn decode<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|_| invalid())
}
fn location(page: &str, v: &Value) -> Result<medical::Location> {
    Ok(medical::Location {
        page: page.into(),
        bounds: decode(v)?,
    })
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BlockSelection {
    block: String,
    text: String,
}
pub(super) type RowEvidence = BTreeMap<String, BTreeMap<String, BlockSelection>>;

fn labelled_condition<'a>(field: &str, text: &'a str) -> Option<&'a str> {
    let (label, value) = text.split_once([':', '：'])?;
    let label = label.trim();
    let matches = label.eq_ignore_ascii_case(field)
        || matches!((field, label), ("specimen", "标本") | ("method", "检测方法"));
    matches.then(|| value.trim())
}

fn condition_matches(field: &str, literal: &str, block: &str, page: &Value) -> bool {
    if !matches!(field, "specimen" | "method") {
        return block.contains(literal);
    }
    // A reviewed excerpt can omit a negation. Compare the whole source value.
    let block = block.trim();
    let full_value = labelled_condition(field, block).unwrap_or(block);
    if literal != full_value && literal != block {
        return false;
    }
    // The existing report format has no row-to-block binding for two conflicting
    // page-level labels. Defer normalization until there is unambiguous evidence.
    page["blocks"].as_array().is_some_and(|blocks| {
        blocks.iter().filter_map(|b| labelled_condition(field, b["text"].as_str()?))
            .all(|value| value == full_value)
    })
}

fn row_conditions(
    selections: Option<&BTreeMap<String, BlockSelection>>,
    page: &Value,
    source: &str,
    _anchor: &medical::ReportAnchor,
    locations: &mut Vec<medical::Location>,
) -> Result<medical::Conditions> {
    let mut conditions = medical::Conditions::default();
    let Some(selections) = selections else {
        return Ok(conditions);
    };
    let number = page["number"].as_str().ok_or_else(invalid)?;
    for (field, selection) in selections {
        let slot = match field.as_str() {
            "catalog" => &mut conditions.catalog,
            "local_code" => &mut conditions.local_code,
            "specimen" => &mut conditions.specimen,
            "method" => &mut conditions.method,
            "calibration" => &mut conditions.calibration,
            "measure_property" => &mut conditions.measure_property,
            "unit_basis" => &mut conditions.unit_basis,
            _ => return Err(invalid()),
        };
        let index: usize = selection.block.parse().map_err(|_| invalid())?;
        let block = page["blocks"].get(index).ok_or_else(invalid)?;
        let literal = selection.text.trim();
        if index.to_string() != selection.block
            || literal.is_empty()
            || literal.len() > 512
            || !condition_matches(field, literal, block["text"].as_str().ok_or_else(invalid)?, page)
        {
            return Err(Error::new("REPORT_EVIDENCE_CHANGED"));
        }
        let loc = location(number, &block["box"])?;
        let digest = medical::digest(
            "P0-REPORT-BLOCK/1",
            &(source, number, &selection.block, &loc),
        )
        .map_err(|e| Error::new(e.code))?;
        *slot = Some(medical::EvidenceText {
            text: literal.to_owned(),
            source_ref: format!("report/{digest}/pages/{number}/blocks/{index}"),
        });
        if !locations.contains(&loc) {
            locations.push(loc);
        }
    }
    Ok(conditions)
}

/// Match independently reviewed collection labels on the same page. Multiple incompatible
/// candidates retain unknown precision. An exam date and a report date have distinct roles.
fn collection_time(page: &Value, review: &report::Review, role: &str) -> medical::SourceTime {
    let mut candidates = std::collections::BTreeSet::new();
    if let Some(dates) = page["dates"].as_array() {
        for (i, d) in dates.iter().enumerate().filter(|(_, d)| d["role"] == role) {
            let Some(number) = page["number"].as_str() else {
                continue;
            };
            let value = review
                .texts
                .get(&format!("{number}.dates.{i}"))
                .filter(|s| d["raw"] != s.as_str())
                .map(String::as_str)
                .or_else(|| d["value"].as_str());
            if let Some(v) = value.filter(|v| !v.is_empty()) {
                candidates.insert(v);
            }
        }
    }
    let known = if candidates.len() == 1 {
        candidates.pop_first()
    } else {
        None
    };
    let parsed = known.and_then(|v| {
        let b = v.as_bytes();
        let date = v.get(..10)?;
        ptds_app::provider_api::date(date).ok()?;
        if v.len() == 10 {
            return Some((v, medical::Precision::Date));
        }
        if !matches!(b.get(10), Some(b' ' | b'T')) || !matches!(b.len(), 16 | 19) || b[13] != b':' {
            return None;
        }
        let hour = v.get(11..13)?.parse::<u8>().ok()?;
        let minute = v.get(14..16)?.parse::<u8>().ok()?;
        if hour > 23 || minute > 59 {
            return None;
        }
        let precision = if b.len() == 19 {
            if b[16] != b':' || v.get(17..19)?.parse::<u8>().ok()? > 59 {
                return None;
            }
            medical::Precision::Second
        } else {
            medical::Precision::Minute
        };
        Some((v, precision))
    });
    match parsed {
        Some((v, precision)) => medical::SourceTime {
            value: Some(v.into()),
            precision,
            timezone: None,
        },
        None => medical::SourceTime {
            value: None,
            precision: medical::Precision::Unknown,
            timezone: None,
        },
    }
}

pub(super) fn prepare(
    document: &Value,
    review: &report::Review,
    anchor: medical::ReportAnchor,
    verified: &[String],
    evidence: &RowEvidence,
) -> Result<(medical::PreviewRequest, medical::ResourceSet)> {
    report::validate_draft(document)?;
    report::validate_review(document, review)?;
    let pages: BTreeMap<String, &Value> = document["pages"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .map(|p| Ok((text(&p["number"])?, p)))
        .collect::<Result<_>>()?;
    if evidence.len() > review.rows.len()
        || evidence
            .keys()
            .any(|key| !review.rows.iter().any(|r| r.included && &r.key == key))
    {
        return Err(invalid());
    }
    let source_sha = document["sha256"].as_str().ok_or_else(invalid)?;
    let mut rows = Vec::new();
    for (src, edited) in document["rows"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .zip(&review.rows)
    {
        if !edited.included {
            continue;
        }
        if (src["review"] == "CHECK" || edited.exam_date.is_empty())
            && !verified.contains(&edited.key)
        {
            return Err(Error::new("REPORT_REVIEW_REQUIRED"));
        }
        let page = text(&src["page"])?;
        let page_doc = pages.get(&page).ok_or_else(invalid)?;
        let cells = src["cells"].as_object().ok_or_else(invalid)?;
        let mut locations = cells
            .values()
            .map(|v| location(&page, v))
            .collect::<Result<Vec<_>>>()?;
        let conditions = row_conditions(
            evidence.get(&edited.key),
            page_doc,
            source_sha,
            &anchor,
            &mut locations,
        )?;
        rows.push(medical::ReviewedRow {
            row_key: edited.key.clone(),
            location: location(&page, &src["box"])?,
            other_locations: locations,
            raw_fields: decode(&src["fields"])?,
            reviewed_fields: decode(&ptds_app::canonical::value(&edited.fields)?)?,
            review_status: if verified.contains(&edited.key) {
                "REVIEWED".into()
            } else {
                text(&src["review"])?
            },
            clinical_time: collection_time(page_doc, review, "collection"),
            report_time: Some(collection_time(page_doc, review, "report")),
            entered_time: None,
            conditions,
        });
    }
    let map = |e: medical::Error| Error::new(e.code);
    let resources = ptds_medical_normalization::resource_set().map_err(map)?;
    let request = medical::PreviewRequest {
        schema: medical::PREVIEW_SCHEMA.into(),
        nature: "SYNTHETIC".into(),
        source_context: medical::SourceContext {
            anchor,
            source_sha256: text(&document["sha256"])?,
            timezone: "UTC".into(),
        },
        resource_set_digest: resources.fingerprint().map_err(map)?,
        rows,
    };
    request.validate(&resources).map_err(map)?;
    Ok((request, resources))
}

/// Report blocks have no verified row-level link between the specimen, the
/// method and an AST result. The report itself remains admissible as evidence.
pub(super) fn report_choices(
    request: &medical::PreviewRequest,
    resources: &medical::ResourceSet,
    cancel: &dyn Fn() -> bool,
) -> Result<medical::PreviewResponse> {
    let map = |error: medical::Error| Error::new(error.code);
    let mut preview = ptds_medical_normalization::preview_with_cancel(request, resources, cancel)
        .map_err(map)?;
    preview.validate(request, resources).map_err(map)?;
    for row in &mut preview.rows {
        if row.candidates.iter().any(|candidate| candidate.choice.metric_id == medical::Metric::Ast) {
            row.candidates.clear();
            row.status = medical::Status::Unsupported;
            row.reasons = vec![medical::Reason {
                code: "REPORT_AST_SOURCE_UNBOUND".to_owned(),
                fields: vec!["conditions.specimen".to_owned(), "conditions.method".to_owned()],
            }];
        }
    }
    Ok(preview)
}

pub(super) fn run(
    document: &Value,
    review: &report::Review,
    anchor: medical::ReportAnchor,
    verified: &[String],
    evidence: &RowEvidence,
    cancel: &dyn Fn() -> bool,
) -> Result<Value> {
    let (request, resources) = prepare(document, review, anchor, verified, evidence)?;
    let output = report_choices(&request, &resources, cancel)?;
    ptds_app::canonical::value(&output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn review() -> report::Review {
        report::Review {
            rows: vec![],
            texts: BTreeMap::new(),
            marks: vec![],
        }
    }
    #[test]
    fn collection_and_report_keep_their_own_clock() {
        let page = json!({"number":"1","dates":[
            {"role":"collection","raw":"sample","value":"2000-01-02 11:42"},
            {"role":"report","raw":"reported","value":"2000-01-03 11:17"}]});
        let edit = review();
        assert_eq!(
            collection_time(&page, &edit, "collection").value.as_deref(),
            Some("2000-01-02 11:42")
        );
        assert_eq!(
            collection_time(&page, &edit, "report").value.as_deref(),
            Some("2000-01-03 11:17")
        );
    }
    #[test]
    fn incompatible_same_page_times_and_report_only_stay_unknown() {
        let one =
            json!({"number":"1","dates":[{"role":"report","raw":"reported","value":"2000-01-03"}]});
        assert_eq!(
            collection_time(&one, &review(), "collection").precision,
            medical::Precision::Unknown
        );
        let two = json!({"number":"1","dates":[
            {"role":"collection","raw":"first","value":"2000-01-03 09:15"},
            {"role":"collection","raw":"second","value":"2000-01-03 10:05"}]});
        assert_eq!(
            collection_time(&two, &review(), "collection").precision,
            medical::Precision::Unknown
        );
    }
    #[test]
    fn reviewed_and_original_fields_stay_separate_and_ambiguous_rows_require_confirmation() {
        let fields = json!({"test":"synthetic","result":"<5","unit":"µg/L","range":"","flag":""});
        let bbox = json!(["1", "2", "100", "200"]);
        let page =
            json!({"number":"1","width":"100","height":"200","blocks":[],"dates":[],"notes":[]});
        let doc = json!({"format":report::FORMAT,"media":"application/pdf","sha256":"1".repeat(64),"pages":[page],
            "rows":[{"key":"1.1","page":"1","box":bbox,"cells":{"result":bbox},"fields":fields,"review":"CHECK"}]});
        let mut row: report::Fields = serde_json::from_value(fields).unwrap();
        row.result = "≤5".into();
        let mut edit = review();
        edit.rows.push(report::ReviewedRow {
            key: "1.1".into(),
            included: true,
            fields: row,
            exam_date: "2000-01-01".into(),
        });
        let anchor = medical::ReportAnchor::Draft {
            draft_id: "synthetic-draft".into(),
        };
        let evidence = RowEvidence::new();
        let err = prepare(&doc, &edit, anchor.clone(), &[], &evidence).unwrap_err();
        assert_eq!(err.code, "REPORT_REVIEW_REQUIRED");
        let (request, resources) =
            prepare(&doc, &edit, anchor, &["1.1".into()], &evidence).unwrap();
        request.validate(&resources).unwrap();
        assert_eq!(request.rows[0].raw_fields.result, "<5");
        assert_eq!(request.rows[0].reviewed_fields.result, "≤5");
        assert_eq!(request.rows[0].other_locations.len(), 1);
        assert!(request.rows[0].clinical_time.value.is_none());
        assert_eq!(request.rows[0].review_status, "REVIEWED");
    }

    #[test]
    fn verified_report_row_uses_the_frozen_resources_and_real_page_evidence() {
        let fields = json!({"test":"Ferritin","result":"<5","unit":"µg/L","range":"","flag":""});
        let bbox = json!(["1", "2", "100", "200"]);
        let doc = json!({"format":report::FORMAT,"media":"application/pdf","sha256":"c".repeat(64),
            "pages":[{"number":"1","width":"100","height":"200","dates":[],"notes":[],
                "blocks":[{"text":"Catalogue SYNTHETIC/1","box":bbox},{"text":"Specimen: serum","box":bbox}]}],
            "rows":[{"key":"1.1","page":"1","box":bbox,"cells":{"result":bbox},"fields":fields,"review":"READ"}]});
        let mut review = review();
        review.rows.push(report::ReviewedRow {
            key: "1.1".into(),
            included: true,
            fields: serde_json::from_value(fields).unwrap(),
            exam_date: "2000-01-01".into(),
        });
        let anchor = medical::ReportAnchor::Draft {
            draft_id: "synthetic-draft".into(),
        };
        let checked = ["1.1".to_string()];
        let mut evidence: RowEvidence = serde_json::from_value(json!({"1.1":{
            "catalog":{"block":"0","text":"SYNTHETIC/1"},"specimen":{"block":"1","text":"serum"}}}))
        .unwrap();
        let unreviewed = run(&doc, &review, anchor.clone(), &[], &evidence, &|| false).unwrap();
        assert_eq!(
            unreviewed["rows"][0]["reasons"][0]["code"],
            "REVIEW_REQUIRED"
        );
        let missing = run(
            &doc,
            &review,
            anchor.clone(),
            &checked,
            &RowEvidence::new(),
            &|| false,
        )
        .unwrap();
        assert_eq!(missing["rows"][0]["status"], "NEEDS_CONTEXT");
        let result = run(&doc, &review, anchor.clone(), &checked, &evidence, &|| {
            false
        })
        .unwrap();
        assert_eq!(
            result["resource_set_digest"],
            "c27de4257e95f5f23377c2b1f206e22749543c885813fa5db94b327ee06bfe35"
        );
        assert_eq!(result["rows"][0]["status"], "ELIGIBLE");
        let candidate = &result["rows"][0]["candidates"][0]["choice"];
        assert_eq!(candidate["metric_id"], "FERRITIN");
        assert_eq!(candidate["conversion"]["original_operator"], "<");
        assert_eq!(
            candidate["typed_value"]["value"],
            json!({"kind":"BOUND", "operator":"LT", "amount":{"numerator":"5", "denominator":"1"}})
        );
        assert_eq!(candidate["conversion"]["canonical_unit"], "ng/mL");
        assert_eq!(
            run(&doc, &review, anchor.clone(), &checked, &evidence, &|| true)
                .unwrap_err()
                .code,
            "CANCELLED"
        );
        evidence
            .get_mut("1.1")
            .unwrap()
            .get_mut("specimen")
            .unwrap()
            .text = "plasma".into();
        assert_eq!(
            run(&doc, &review, anchor, &checked, &evidence, &|| false)
                .unwrap_err()
                .code,
            "REPORT_EVIDENCE_CHANGED"
        );
    }
}
