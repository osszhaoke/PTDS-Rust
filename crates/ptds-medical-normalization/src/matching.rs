use crate::catalog::{Item, Tables, Unit, name_is};
use crate::number;
use ptds_medical_contract::*;

fn reason(code: &str, fields: &[&str]) -> Reason {
    Reason {
        code: code.into(),
        fields: fields.iter().map(|s| (*s).into()).collect(),
    }
}
fn stopped(row: &ReviewedRow, status: Status, code: &str, fields: &[&str]) -> RowPreview {
    RowPreview {
        row_key: row.row_key.clone(),
        status,
        reasons: vec![reason(code, fields)],
        candidates: vec![],
    }
}

fn exclusion(row: &ReviewedRow, catalog: &crate::catalog::Catalog) -> Option<RowPreview> {
    let label = row.reviewed_fields.test.trim();
    let blocked = |code| {
        stopped(
            row,
            Status::OutOfScope,
            code,
            &[
                "reviewed_fields.test",
                "conditions.method",
                "conditions.unit_basis",
            ],
        )
    };
    if let Some(named) = catalog.manual.iter().find(|m| name_is(label, &m.names)) {
        let mut res = stopped(
            row,
            Status::OutOfScope,
            "MANUAL_FLAG_REQUIRED",
            &["reviewed_fields.test"],
        );
        res.reasons[0].fields.push(format!("manual.{}", named.id));
        return Some(res);
    }
    if label.eq_ignore_ascii_case("PCT") {
        let detail = row
            .conditions
            .measure_property
            .as_ref()
            .filter(|v| !v.source_ref.trim().is_empty());
        return Some(match detail.map(|v| v.text.trim()) {
            Some("platelet volume fraction") => blocked("PCT_PLATELETCRIT_OUT_OF_SCOPE"),
            Some("procalcitonin concentration") => blocked("PCT_PROCALCITONIN_OUT_OF_SCOPE"),
            _ => {
                let mut out = stopped(
                    row,
                    Status::Ambiguous,
                    "PCT_HAS_TWO_MEANINGS",
                    &["conditions.local_code", "conditions.measure_property"],
                );
                out.reasons.extend([
                    reason(
                        "PCT_PLATELETCRIT_OUT_OF_SCOPE",
                        &["conditions.measure_property"],
                    ),
                    reason(
                        "PCT_PROCALCITONIN_OUT_OF_SCOPE",
                        &["conditions.measure_property"],
                    ),
                ]);
                out
            }
        });
    }
    let explicit = match label.to_ascii_uppercase().as_str() {
        "血小板压积" | "PLATELETCRIT" => Some("PCT_PLATELETCRIT_OUT_OF_SCOPE"),
        "降钙素原" | "PROCALCITONIN" => Some("PCT_PROCALCITONIN_OUT_OF_SCOPE"),
        "NEUT%" | "NEUTROPHIL PERCENTAGE" | "中性粒细胞百分比" | "中性粒细胞百分数" => {
            Some("PERCENT_IS_NOT_ABSOLUTE_COUNT")
        }
        "NLR" | "BIOAGE" => Some("P1_ALGORITHM_OUT_OF_SCOPE"),
        "UREA/BUN" | "尿素/尿素氮" => {
            return Some(stopped(
                row,
                Status::Ambiguous,
                "UREA_OR_UREA_NITROGEN",
                &["conditions.local_code", "conditions.measure_property"],
            ));
        }
        "UREA" | "尿素" => Some("UREA_OUT_OF_SCOPE"),
        "BUN" | "UREA NITROGEN" | "尿素氮" => Some("UREA_NITROGEN_OUT_OF_SCOPE"),
        _ => None,
    };
    if let Some(code) = explicit {
        return Some(blocked(code));
    }
    let excluded = catalog.excluded.iter().find(|m| name_is(label, &m.names));
    let d_name = label
        .strip_suffix(" FEU")
        .or_else(|| label.strip_suffix(" DDU"))
        .unwrap_or(label);
    let ddimer = catalog
        .excluded
        .iter()
        .any(|m| m.id == "DDIMER" && name_is(d_name, &m.names))
        || d_name.eq_ignore_ascii_case("D-dimer");
    if ddimer {
        let confirmed = row
            .conditions
            .unit_basis
            .as_ref()
            .filter(|v| !v.source_ref.trim().is_empty())
            .map(|v| v.text.as_str());
        let mut seen = std::collections::BTreeSet::new();
        for word in label
            .split_whitespace()
            .chain(
                row.reviewed_fields
                    .unit
                    .split(|ch: char| ch.is_whitespace() || matches!(ch, '(' | ')' | '[' | ']')),
            )
            .chain(confirmed)
        {
            if matches!(word, "FEU" | "DDU") {
                seen.insert(word);
            }
        }
        return Some(blocked(if seen.len() > 1 {
            "DDIMER_BASIS_CONFLICT"
        } else {
            match seen.first() {
                Some(&"FEU") => "DDIMER_FEU_OUT_OF_SCOPE",
                Some(&"DDU") => "DDIMER_DDU_OUT_OF_SCOPE",
                _ => "DDIMER_BASIS_UNKNOWN",
            }
        }));
    }
    if let Some(item) = excluded {
        let code = match item.id.as_str() {
            "CRP"
                if row.conditions.method.as_ref().is_some_and(|e| {
                    !e.source_ref.trim().is_empty()
                        && matches!(e.text.as_str(), "high sensitivity" | "高敏法")
                }) =>
            {
                "HSCRP_METHOD_OUT_OF_SCOPE"
            }
            "CRP" => "CRP_OUT_OF_SCOPE",
            "HSCRP" => "HSCRP_METHOD_OUT_OF_SCOPE",
            _ => "INVENTORY_OUT_OF_SCOPE",
        };
        let mut res = blocked(code);
        res.reasons[0].fields.push(format!("inventory.{}", item.id));
        return Some(res);
    }
    None
}

fn evidence_fields(c: &Conditions) -> [(&'static str, Option<&EvidenceText>); 7] {
    [
        ("conditions.catalog", c.catalog.as_ref()),
        ("conditions.local_code", c.local_code.as_ref()),
        ("conditions.specimen", c.specimen.as_ref()),
        ("conditions.method", c.method.as_ref()),
        ("conditions.calibration", c.calibration.as_ref()),
        ("conditions.measure_property", c.measure_property.as_ref()),
        ("conditions.unit_basis", c.unit_basis.as_ref()),
    ]
}
fn check_conditions(
    row: &ReviewedRow,
    item: &Item,
    unit: Option<&Unit>,
    tables: &Tables,
) -> Option<RowPreview> {
    let c = &row.conditions;
    let mut missing = Vec::new();
    let mut mismatch = Vec::new();
    for (field, ev) in evidence_fields(c) {
        if let Some(e) = ev {
            if e.text.trim().is_empty() {
                missing.push(field.to_owned());
            }
            if e.source_ref.trim().is_empty() {
                missing.push(format!("{field}.source_ref"));
            }
        }
    }
    let mut check = |field: &str, ev: Option<&EvidenceText>, ok: bool| match ev {
        None => missing.push(field.to_owned()),
        Some(v) if !v.text.trim().is_empty() && !ok => mismatch.push(field.to_owned()),
        _ => (),
    };
    check(
        "conditions.catalog",
        c.catalog.as_ref(),
        c.catalog
            .as_ref()
            .is_some_and(|v| v.text == tables.catalog.version),
    );
    if let Some(code) = &c.local_code {
        check(
            "conditions.local_code",
            Some(code),
            code.text == item.local_code,
        );
    }
    if !item.specimens.is_empty() {
        check(
            "conditions.specimen",
            c.specimen.as_ref(),
            c.specimen
                .as_ref()
                .is_some_and(|v| name_is(&v.text, &item.specimens)),
        );
    } else if let Some(v) = &c.specimen {
        // Body temperature can have a documented site. A fluid temperature is a different measurement.
        check(
            "conditions.specimen",
            Some(v),
            matches!(
                v.text.trim(),
                "body"
                    | "oral"
                    | "axillary"
                    | "tympanic"
                    | "rectal"
                    | "身体"
                    | "腋下"
                    | "口腔"
                    | "耳温"
                    | "直肠"
            ),
        );
    }
    if !item.methods.is_empty() || c.method.is_some() {
        check(
            "conditions.method",
            c.method.as_ref(),
            c.method
                .as_ref()
                .is_some_and(|v| name_is(&v.text, &item.methods)),
        );
    }
    let property = unit
        .and_then(|u| u.property.as_deref())
        .unwrap_or(&item.property);
    if c.measure_property.is_some() || item.metric == Metric::Scd25 {
        check(
            "conditions.measure_property",
            c.measure_property.as_ref(),
            c.measure_property
                .as_ref()
                .is_some_and(|v| v.text == property),
        );
    }
    let expected_basis = unit.and_then(|u| u.basis.as_deref());
    if expected_basis.is_some() || c.unit_basis.is_some() {
        // An explicit conflicting basis cannot be ignored just because this unit has a default.
        let matches = c.unit_basis.as_ref().is_some_and(|v| match expected_basis {
            Some(basis) => v.text == basis,
            None => v.text == property,
        });
        check("conditions.unit_basis", c.unit_basis.as_ref(), matches);
    }
    if item.metric == Metric::Scd25 || c.calibration.is_some() {
        check(
            "conditions.calibration",
            c.calibration.as_ref(),
            item.metric == Metric::Scd25
                && c.calibration
                    .as_ref()
                    .is_some_and(|v| v.text == tables.basis.calibration),
        );
    }
    if missing.is_empty() && mismatch.is_empty() {
        return None;
    }
    let status = if mismatch.is_empty() {
        Status::NeedsContext
    } else {
        Status::Unsupported
    };
    let mut reasons = Vec::new();
    if !missing.is_empty() {
        reasons.push(Reason {
            code: "EVIDENCE_REQUIRED".into(),
            fields: missing,
        });
    }
    if !mismatch.is_empty() {
        reasons.push(Reason {
            code: "MAPPING_CONDITION_MISMATCH".into(),
            fields: mismatch,
        });
    }
    Some(RowPreview {
        row_key: row.row_key.clone(),
        status,
        reasons,
        candidates: vec![],
    })
}

fn documented_missing(literal: &str) -> Option<MissingReason> {
    match literal.trim() {
        "未测" | "未检测" | "Not measured" | "NOT_MEASURED" => {
            Some(MissingReason::NotMeasured)
        }
        "未披露" | "Withheld" | "WITHHELD" => Some(MissingReason::Withheld),
        "来源明确未知" | "Reported unknown" | "REPORTED_UNKNOWN" => {
            Some(MissingReason::ReportedUnknown)
        }
        _ => None,
    }
}

fn source_evidence(request: &PreviewRequest, row: &ReviewedRow) -> Result<Vec<EvidenceText>> {
    let source =
        serde_json::to_string(&request.source_context).map_err(|_| Error::new("SERIALIZATION"))?;
    let row_text = serde_json::to_string(row).map_err(|_| Error::new("SERIALIZATION"))?;
    fn segment(s: &str) -> String {
        s.replace('~', "~0").replace('/', "~1")
    }
    let row_key = segment(&row.row_key);
    let anchor = match &request.source_context.anchor {
        ReportAnchor::Draft { draft_id } => format!("draft/{}", segment(draft_id)),
        ReportAnchor::Saved {
            original_id,
            transcription_revision,
        } => format!(
            "original/{}/transcription/{}",
            segment(original_id),
            segment(transcription_revision)
        ),
    };
    let reference = format!("{anchor}/sha256/{}", request.source_context.source_sha256);
    Ok(vec![
        EvidenceText {
            text: source,
            source_ref: reference.clone(),
        },
        EvidenceText {
            text: row_text,
            source_ref: format!("{reference}/pages/{}/rows/{row_key}", row.location.page),
        },
    ])
}

pub(crate) fn match_row(
    request: &PreviewRequest,
    row: &ReviewedRow,
    tables: &Tables,
) -> Result<RowPreview> {
    // READ and CHECK describe OCR output. The adapter must supply REVIEWED after its verification step.
    if row.review_status != "REVIEWED" {
        return Ok(stopped(
            row,
            Status::NeedsContext,
            "REVIEW_REQUIRED",
            &["review_status"],
        ));
    }
    if let Some(field) = crate::time::invalid_field(row) {
        return Ok(stopped(row, Status::NeedsContext, "TIME_INVALID", &[field]));
    }
    if let Some(excluded) = exclusion(row, &tables.catalog) {
        return Ok(excluded);
    }
    let f = &row.reviewed_fields;
    let Some(item) = tables
        .catalog
        .numeric
        .iter()
        .find(|i| name_is(&f.test, &i.names) || i.local_code == f.test.trim())
    else {
        return Ok(stopped(
            row,
            Status::Unsupported,
            "UNLISTED_TEST",
            &["reviewed_fields.test", "conditions.local_code"],
        ));
    };
    if matches!(item.metric, Metric::Anc | Metric::Plt) && f.unit.trim() == "%" {
        return Ok(stopped(
            row,
            Status::Unsupported,
            "PERCENT_IS_NOT_ABSOLUTE_COUNT",
            &["reviewed_fields.unit", "conditions.measure_property"],
        ));
    }
    let unit =
        tables.units.rules.iter().find(|u| {
            u.metrics.contains(&item.metric) && u.aliases.iter().any(|s| s == f.unit.trim())
        });
    if let Some(blocked) = check_conditions(row, item, unit, tables) {
        return Ok(blocked);
    }
    let missing = documented_missing(&f.result);
    if missing.is_some() && !f.unit.trim().is_empty() && unit.is_none() {
        return Ok(stopped(
            row,
            Status::Unsupported,
            "UNIT_UNSUPPORTED",
            &["reviewed_fields.unit"],
        ));
    }
    let (value, conversion, code) = if let Some(missing) = missing {
        (ClinicalValue::Missing { reason: missing }, None, None)
    } else {
        if f.result.trim().is_empty() {
            return Ok(stopped(
                row,
                Status::NeedsContext,
                "VALUE_BLANK",
                &["reviewed_fields.result"],
            ));
        }
        let Some(rule) = unit else {
            return Ok(stopped(
                row,
                if f.unit.trim().is_empty() {
                    Status::NeedsContext
                } else {
                    Status::Unsupported
                },
                if f.unit.trim().is_empty() {
                    "UNIT_REQUIRED"
                } else {
                    "UNIT_UNSUPPORTED"
                },
                &["reviewed_fields.unit"],
            ));
        };
        let (value, conversion) =
            match number::convert(&f.result, &f.unit, rule, &tables.units.version) {
                Ok(pair) => pair,
                Err(err) => {
                    return Ok(stopped(
                        row,
                        if err.code == "VALUE_UNREADABLE" {
                            Status::NeedsContext
                        } else {
                            Status::Unsupported
                        },
                        err.code,
                        &["reviewed_fields.result"],
                    ));
                }
            };
        (
            value,
            Some(conversion),
            Some(rule.loinc.as_deref().unwrap_or(&item.loinc)),
        )
    };
    let term = code
        .map(|code| tables.terminology.lookup(code, item))
        .transpose()?;
    let candidate_codes = term
        .filter(|term| term.disposition.review_reason().is_none())
        .map(|term| Coding {
            system: "http://loinc.org".into(),
            code: term.code.clone(),
            version: tables.terminology.loinc_version.clone(),
            basis: format!(
                "{}#{};{}#LOINC_NUM={};CANDIDATE_ONLY",
                tables.catalog.version, item.local_code, tables.terminology.version, term.code
            ),
        })
        .into_iter()
        .collect();
    let choice = Choice {
        metric_id: item.metric,
        typed_value: Some(TypedValue {
            schema: VALUE_SCHEMA.into(),
            metric_id: item.metric,
            value,
        }),
        unresolved: None,
        source_evidence: source_evidence(request, row)?,
        conversion,
        versioned_mapping: Mapping {
            id: item.local_code.clone(),
            version: tables.catalog.version.clone(),
            dictionary_version: tables.catalog.dictionary.clone(),
            conditions: row.conditions.clone(),
        },
        candidate_codes,
        approved_coding: vec![],
    };
    let candidate_key = choice.candidate_key(request, row)?;
    let mut reasons = vec![reason(
        if missing.is_some() {
            "EXPLICIT_MISSING_REQUIRES_ADOPTION"
        } else {
            "REVIEW_CANDIDATE"
        },
        &["reviewed_fields.result"],
    )];
    if let Some(code) = term.and_then(|t| t.disposition.review_reason()) {
        reasons.push(reason(code, &["candidate_codes"]));
    }
    if row.clinical_time.precision == Precision::Unknown {
        reasons.push(reason("CLINICAL_TIME_UNKNOWN", &["clinical_time"]));
    }
    Ok(RowPreview {
        row_key: row.row_key.clone(),
        status: Status::Eligible,
        reasons,
        candidates: vec![Candidate {
            candidate_key,
            choice,
        }],
    })
}
