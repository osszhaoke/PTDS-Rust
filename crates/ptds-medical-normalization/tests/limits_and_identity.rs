mod common;
use common::{batch, evidence, request, resources};
use ptds_medical_contract::*;
use ptds_medical_normalization::{preview, preview_with_cancel};

fn observed(req: &PreviewRequest) -> PreviewResponse {
    let rs = resources();
    let out = preview(req, &rs).unwrap();
    out.validate(req, &rs).unwrap();
    out
}
fn key(req: &PreviewRequest, which: &str) -> String {
    observed(req)
        .rows
        .into_iter()
        .find(|r| r.row_key == which)
        .unwrap()
        .candidates[0]
        .candidate_key
        .clone()
}
#[test]
fn replay_order_and_one_byte_or_evidence_change() {
    let mut req = request();
    let original = observed(&req);
    let name = req.rows[0].row_key.clone();
    let kk = key(&req, &name);
    req.rows.reverse();
    assert_eq!(observed(&req), original);
    req.rows.reverse();
    assert_eq!(observed(&req), original);
    for edit in 0..9 {
        let mut changed = req.clone();
        match edit {
            0 => changed.rows[0].raw_fields.result = "5".into(),
            1 => changed.rows[0].reviewed_fields.result = "≤5".into(),
            2 => changed.rows[0].location.bounds[0] = "99".into(),
            3 => {
                changed.rows[0]
                    .conditions
                    .specimen
                    .as_mut()
                    .unwrap()
                    .source_ref = "sheet/other".into()
            }
            4 => {
                changed.source_context.anchor = ReportAnchor::Saved {
                    original_id: "synthetic-report".into(),
                    transcription_revision: "1".into(),
                }
            }
            5 => changed.source_context.source_sha256 = "b".repeat(64),
            6 => {
                changed.rows[0].clinical_time = SourceTime {
                    value: Some("2000-02-29".into()),
                    precision: Precision::Date,
                    timezone: None,
                }
            }
            7 => changed.rows[0].raw_fields.flag = "different".into(),
            _ => changed.rows[0].conditions.local_code = Some(evidence("SYN-FERRITIN")),
        }
        assert_ne!(key(&changed, &name), kk);
        assert!(original.validate(&changed, &resources()).is_err());
    }
    req.source_context.anchor = ReportAnchor::Saved {
        original_id: "same".into(),
        transcription_revision: "1".into(),
    };
    let v = key(&req, &name);
    if let ReportAnchor::Saved {
        transcription_revision,
        ..
    } = &mut req.source_context.anchor
    {
        *transcription_revision = "2".into();
    }
    assert_ne!(v, key(&req, &name));
}
#[test]
fn missing_changed_or_unsupported_resources_are_never_silently_substituted() {
    let req = request();
    let output = observed(&req);
    for variant in 0..4 {
        let mut rs = resources();
        match variant {
            0 => {
                rs.versions.insert("units".into(), "P0-UNITS/UNSUPPORTED".into());
            }
            1 => {
                rs.sha256.insert("catalog".into(), "3".repeat(64));
            }
            2 => {
                rs.versions.remove("basis");
                rs.sha256.remove("basis");
            }
            _ => {
                rs.versions.insert("extra".into(), "1".into());
                rs.sha256.insert("extra".into(), "4".repeat(64));
            }
        }
        assert_eq!(preview(&req, &rs).unwrap_err().code, "RESOURCE_CHANGED");
        let mut changed = req.clone();
        changed.resource_set_digest = rs.fingerprint().unwrap();
        assert!(output.validate(&changed, &rs).is_err());
        assert_eq!(
            preview(&changed, &rs).unwrap_err().code,
            "RESOURCE_SET_UNSUPPORTED"
        );
    }
    let mut req = request();
    req.source_context.source_sha256.clear();
    assert_eq!(
        preview(&req, &resources()).unwrap_err().code,
        "SOURCE_INVALID"
    );
}
#[test]
fn typed_times_keep_precision_and_never_substitute_report_or_entry_time() {
    let mut req = request();
    req.rows.truncate(1);
    let valid = SourceTime {
        value: Some("2024-02-29T23:59:57".into()),
        precision: Precision::Second,
        timezone: Some("Asia/Shanghai".into()),
    };
    req.rows[0].report_time = Some(valid.clone());
    let out = observed(&req);
    assert!(
        out.rows[0]
            .reasons
            .iter()
            .any(|r| r.code == "CLINICAL_TIME_UNKNOWN")
    );
    let text = &out.rows[0].candidates[0].choice.source_evidence[1].text;
    let back: ReviewedRow = decode(text.as_bytes()).unwrap();
    assert_eq!(back.clinical_time.precision, Precision::Unknown);
    assert_eq!(back.report_time, Some(valid.clone()));
    req.rows[0].clinical_time = valid;
    assert!(
        !observed(&req).rows[0]
            .reasons
            .iter()
            .any(|r| r.code == "CLINICAL_TIME_UNKNOWN")
    );
    for (s, precision) in [
        ("2023-02-29", Precision::Date),
        ("2024-02-29T24:01", Precision::Minute),
        ("2024-02-29T12:59:61", Precision::Second),
        ("2024-02-29T12:59:50", Precision::Minute),
        ("2024-02-29T12:59+98:12", Precision::Minute),
    ] {
        req.rows[0].clinical_time = SourceTime {
            value: Some(s.into()),
            precision,
            timezone: None,
        };
        let row = &observed(&req).rows[0];
        assert_eq!(row.status, Status::NeedsContext);
        assert_eq!(row.reasons[0].code, "TIME_INVALID");
    }
    req.rows[0].clinical_time = SourceTime {
        value: Some("2024-02-29T12:59+02:00".into()),
        precision: Precision::Minute,
        timezone: Some("UTC".into()),
    };
    assert_eq!(observed(&req).rows[0].status, Status::NeedsContext);
}
#[test]
fn row_page_and_identity_limits_and_cancellation_discard_partial_results() {
    let mut req = batch(256);
    let out = observed(&req);
    assert_eq!(out.rows.len(), 256);
    assert_eq!(out.rows.last().unwrap().row_key, "synthetic-255");
    let rs = resources();
    for after in [0, 1, 40, 256, 257] {
        let mut calls = 0;
        let result = preview_with_cancel(&req, &rs, || {
            let old = calls;
            calls += 1;
            old == after
        });
        assert_eq!(result.unwrap_err().code, "CANCELLED");
        assert_eq!(calls, after + 1);
    }
    assert_eq!(observed(&req), out);
    req.rows.push(req.rows[0].clone());
    assert_eq!(preview(&req, &rs).unwrap_err().code, "ROW_LIMIT");
    req.rows.pop();
    req.rows[0].other_locations = vec![Location {
        page: "33".into(),
        bounds: req.rows[0].location.bounds.clone(),
    }];
    assert_eq!(preview(&req, &rs).unwrap_err().code, "PAGE_LIMIT");
    req.rows[0].other_locations.clear();
    req.rows[0].location.page = "33".into();
    assert_eq!(preview(&req, &rs).unwrap_err().code, "PAGE_LIMIT");
    req.rows[0].location.page = "0".into();
    assert_eq!(preview(&req, &rs).unwrap_err().code, "LOCATION_INVALID");
    req.rows[0].location.page = "1".into();
    req.rows[1].row_key = req.rows[0].row_key.clone();
    assert_eq!(preview(&req, &rs).unwrap_err().code, "ROW_KEY_INVALID");
    req.rows.clear();
    assert!(observed(&req).rows.is_empty());
}
#[test]
fn valid_mixed_rows_survive_a_rejected_item_and_keep_both_versions_of_the_printed_text() {
    let mut req = request();
    req.rows[0].reviewed_fields.result = "≤4.75".into();
    req.rows[1].reviewed_fields.unit = "bogus".into();
    let r = observed(&req);
    assert_eq!(r.rows[0].status, Status::Eligible);
    assert_eq!(r.rows[1].status, Status::Unsupported);
    assert_eq!(r.rows[2].status, Status::Eligible);
    let c = &r.rows[0].candidates[0].choice;
    let back: ReviewedRow = decode(c.source_evidence[1].text.as_bytes()).unwrap();
    assert_eq!(back.raw_fields.result, "<5");
    assert_eq!(back.reviewed_fields.result, "≤4.75");
    assert_eq!(back.location, req.rows[0].location);
    let ctx: SourceContext = decode(c.source_evidence[0].text.as_bytes()).unwrap();
    assert_eq!(ctx, req.source_context);
}
#[test]
fn two_reports_with_identical_bytes_keep_distinct_source_references() {
    let mut a = request();
    a.rows[0].row_key = "part/1~2".into();
    a.source_context.anchor = ReportAnchor::Saved {
        original_id: "save/A".into(),
        transcription_revision: "1".into(),
    };
    let mut b = a.clone();
    b.source_context.anchor = ReportAnchor::Saved {
        original_id: "save~1A".into(),
        transcription_revision: "1".into(),
    };
    let ca = &observed(&a).rows[0].candidates[0];
    let cb = &observed(&b).rows[0].candidates[0];
    assert_ne!(ca.candidate_key, cb.candidate_key);
    for (x, y) in ca
        .choice
        .source_evidence
        .iter()
        .zip(&cb.choice.source_evidence)
    {
        assert_ne!(x.source_ref, y.source_ref);
    }
}

#[test]
fn contract_seed_without_lab_context_is_explained_per_row() {
    let mut req = request();
    req.rows[1].conditions = Conditions::default();
    req.rows[2].conditions = Conditions::default();
    let out = observed(&req);
    assert_eq!(out.rows[0].status, Status::Eligible);
    for r in &out.rows[1..] {
        assert_eq!(r.status, Status::NeedsContext);
        assert!(r.candidates.is_empty());
        assert!(r.reasons.iter().any(|why| why.code == "EVIDENCE_REQUIRED"));
    }
    req.nature = "OBSERVED".into();
    assert_eq!(
        preview(&req, &resources()).unwrap_err().code,
        "NATURE_NOT_ADMITTED"
    );
    req.nature = "SYNTHETIC".into();
    req.schema = "P0-NORM/2".into();
    assert_eq!(
        preview(&req, &resources()).unwrap_err().code,
        "UNSUPPORTED_VERSION"
    );
}
#[test]
fn cancellation_at_mid_batch_has_no_publishable_result() {
    use std::time::Instant;
    let report = std::env::var("PTDS_M1_MEASUREMENT").as_deref() == Ok("final");
    let rs = resources();
    for rows in [100, 256] {
        let req = batch(rows);
        for trial in 1..=if report { 5 } else { 1 } {
            let start = Instant::now();
            let mut checks = 0;
            let mut requested_at = None;
            let result = preview_with_cancel(&req, &rs, || {
                let cancel = checks == 1 + rows / 2;
                checks += 1;
                if cancel {
                    requested_at = Some(Instant::now());
                }
                cancel
            });
            let finish = Instant::now();
            assert_eq!(result.unwrap_err().code, "CANCELLED");
            assert_eq!(checks - 2, rows / 2);
            if report {
                println!(
                    "PTDS_CANCEL {rows} {trial} {} {} {}",
                    checks - 2,
                    finish.duration_since(start).as_micros(),
                    finish.duration_since(requested_at.unwrap()).as_nanos()
                );
            }
        }
    }
}
