mod common;
use common::evidence as ev;
use ptds_medical_contract::*;
use ptds_medical_normalization::{manual_flag, preview, resource_set};
use serde_json::Value;

// Each positive input and expected endpoint below is independent of the production directory.
fn row(name: &str, literal: &str, unit: &str) -> ReviewedRow {
    let mut r = common::request().rows.remove(0);
    r.reviewed_fields.test = name.into();
    r.reviewed_fields.result = literal.into();
    r.reviewed_fields.unit = unit.into();
    r.raw_fields = r.reviewed_fields.clone();
    r.conditions = Conditions {
        catalog: Some(ev("SYNTHETIC/1")),
        ..Default::default()
    };
    let (spec, method) = match name {
        "ANC" | "PLT" => ("whole blood", "automated count"),
        "HB" => ("whole blood", ""),
        "FIB" => ("platelet-poor plasma", "clotting assay"),
        "FERRITIN" | "TG" => ("serum", ""),
        "AST" | "LDH" => ("serum", "catalytic activity"),
        "TEMP" => ("", "body thermometer"),
        "SCD25" => ("serum", "IL2R alpha immunoassay"),
        _ => ("", ""),
    };
    if !spec.is_empty() {
        r.conditions.specimen = Some(ev(spec));
    }
    if !method.is_empty() {
        r.conditions.method = Some(ev(method));
    }
    if name == "SCD25" {
        r.conditions.measure_property = Some(ev("arbitrary unit concentration"));
        r.conditions.calibration = Some(ev("SYN-CD25-CAL/1"));
    }
    if name == "TG" && unit == "mmol/L" {
        r.conditions.unit_basis = Some(ev("sjia-mas/0.1:TG:88.57"));
    }
    if matches!(name, "AST" | "LDH") && unit == "IU/L" {
        r.conditions.unit_basis = Some(ev("catalytic-U:1-umol/min"));
    }
    r
}
fn run(r: ReviewedRow) -> RowPreview {
    let mut req = common::request();
    req.rows = vec![r];
    let rs = common::resources();
    let mut resp = preview(&req, &rs).unwrap();
    resp.validate(&req, &rs).unwrap();
    resp.rows.remove(0)
}
fn refused(r: ReviewedRow, s: Status, code: &str) -> RowPreview {
    let out = run(r);
    assert_eq!(out.status, s, "{:?}", out.reasons);
    assert!(out.candidates.is_empty());
    assert!(
        out.reasons.iter().any(|v| v.code == code),
        "{code} {:?}",
        out.reasons
    );
    out
}
fn exact(r: ReviewedRow, n: i128, d: i128) -> Choice {
    let out = run(r);
    assert_eq!(out.status, Status::Eligible, "{:?}", out.reasons);
    let c = out.candidates.into_iter().next().unwrap().choice;
    assert_eq!(
        c.typed_value.as_ref().unwrap().value,
        ClinicalValue::Exact {
            amount: Rational::reduced(n, d).unwrap()
        }
    );
    assert!(c.approved_coding.is_empty());
    c
}
#[test]
fn ten_metrics_and_original_measurement_property() {
    let cases = [
        ("ANC", "1.25", "×10³/µL", 5, 4, "751-8"),
        ("AST", "3", "IU/L", 3, 1, "1920-8"),
        ("FERRITIN", "4", "μg/L", 4, 1, "2276-4"),
        ("FIB", "0.125", "g/L", 25, 2, "3255-7"),
        ("HB", "12.30", "g/dL", 123, 1, "718-7"),
        ("LDH", "4", "U/L", 4, 1, "2532-0"),
        ("PLT", "0", "10^9/L", 0, 1, "777-3"),
        ("SCD25", "0.75", "U/mL", 3, 4, "44422-4"),
        ("TEMP", "-40", "°F", -40, 1, "8310-5"),
        ("TG", "1.25", "mmol/L", 8857, 80, "14927-8"),
        ("TG", "5", "mg/dL", 5, 1, "2571-8"),
    ];
    for (id, literal, unit, n, d, loinc) in cases {
        let c = exact(row(id, literal, unit), n, d);
        assert_eq!(serde_json::to_value(c.metric_id).unwrap(), id);
        if id == "LDH" {
            assert!(
                c.candidate_codes.is_empty(),
                "2.83 discourages the methodless LDH code"
            );
        } else {
            assert_eq!(c.candidate_codes.len(), 1);
            assert_eq!(c.candidate_codes[0].code, loinc);
            assert!(
                c.candidate_codes[0]
                    .basis
                    .contains(&format!("#LOINC_NUM={loinc};"))
            );
        }
    }
}

#[test]
fn discouraged_ldh_keeps_the_local_value_and_neither_replacement_is_selected() {
    let out = run(row("LDH", "4", "U/L"));
    let choice = &out.candidates[0].choice;
    assert_eq!(out.status, Status::Eligible);
    assert!(
        out.reasons
            .iter()
            .any(|r| r.code == "LOINC_OFFICIAL_STATUS_REQUIRES_REVIEW")
    );
    assert_eq!(
        choice.typed_value.as_ref().unwrap().value,
        ClinicalValue::Exact {
            amount: Rational::reduced(4, 1).unwrap()
        }
    );
    assert!(choice.candidate_codes.is_empty() && choice.approved_coding.is_empty());
}

#[test]
fn real_r01_and_r02_source_requests_and_candidate_keys_are_version_bound() {
    let current = resource_set().unwrap();
    let req = common::request();
    let r02: ResourceSet = decode(include_bytes!("fixtures/resource-set-r02.json")).unwrap();
    let mut r02_req = req.clone();
    r02_req.resource_set_digest = r02.fingerprint().unwrap();
    assert_eq!(
        r02_req.resource_set_digest,
        "8a87f790b782d46b871a4e3d5c351eb25f718a15da687ae821bcf6cd9f313563"
    );
    assert_eq!(
        preview(&r02_req, &current).unwrap_err().code,
        "RESOURCE_CHANGED"
    );
    assert_eq!(
        preview(&r02_req, &r02).unwrap_err().code,
        "RESOURCE_SET_UNSUPPORTED"
    );
    let mut old = r02;
    old.versions.remove("terminology");
    old.sha256.remove("terminology");
    let mut old_req = req.clone();
    old_req.resource_set_digest = old.fingerprint().unwrap();
    assert_eq!(
        old_req.resource_set_digest,
        "c27de4257e95f5f23377c2b1f206e22749543c885813fa5db94b327ee06bfe35"
    );
    assert_eq!(
        preview(&old_req, &current).unwrap_err().code,
        "RESOURCE_CHANGED"
    );
    assert_eq!(
        preview(&old_req, &old).unwrap_err().code,
        "RESOURCE_SET_UNSUPPORTED"
    );
    let response = preview(&req, &current).unwrap();
    response.validate(&req, &current).unwrap();
    let candidate = &response.rows[0].candidates[0];
    let stale_key = candidate
        .choice
        .candidate_key(&r02_req, &r02_req.rows[0])
        .unwrap();
    assert_ne!(candidate.candidate_key, stale_key);
    let mut altered = response.clone();
    altered.rows[0].candidates[0].candidate_key = stale_key;
    assert!(altered.validate(&req, &current).is_err());
    assert_ne!(
        candidate.candidate_key,
        "b9490b49098cef666efc94426b43a1baedbcdac2cabea8a89a0a16f88203e093"
    );
    assert_ne!(
        candidate.candidate_key,
        candidate
            .choice
            .candidate_key(&old_req, &old_req.rows[0])
            .unwrap()
    );
}

#[test]
fn ast_microkatal_u02_u15_u16_and_e05_e06_keep_the_report_and_candidate_identity() {
    let cases = [
        ("U02", "AST", "1", "ukat/L", 60, 60),
        ("U15", "AST", "1", "µkat/L", 60, 60),
        ("U16", "AST", "1", "μkat/L", 60, 60),
        ("E05", "谷草转氨酶", "0.75", "ukat/L", 45, 60),
        ("E06", "AST", "45", "U/L", 45, 1),
    ];
    for specimen in ["serum", "plasma"] {
        let mut keys = std::collections::BTreeSet::new();
        for (id, name, literal, unit, expected, factor) in cases {
            let mut req = common::request();
            let mut source = row("AST", literal, unit);
            source.row_key = id.into();
            source.reviewed_fields.test = name.into();
            source.raw_fields.test = name.into();
            source.conditions.specimen = Some(ev(specimen));
            req.rows = vec![source.clone()];
            let rs = common::resources();
            let resp = preview(&req, &rs).unwrap();
            resp.validate(&req, &rs).unwrap();
            assert_eq!(resp.resource_set_digest, rs.fingerprint().unwrap());
            let result = &resp.rows[0];
            assert_eq!(result.row_key, id);
            assert_eq!(result.status, Status::Eligible, "{id} {specimen}");
            assert_eq!(result.candidates.len(), 1);
            let candidate = &result.candidates[0];
            let choice = &candidate.choice;
            assert_eq!(choice.metric_id, Metric::Ast);
            assert_eq!(
                choice.typed_value.as_ref().unwrap().value,
                ClinicalValue::Exact {
                    amount: Rational::reduced(expected, 1).unwrap()
                }
            );
            let trace = choice.conversion.as_ref().unwrap();
            assert_eq!(
                (
                    &*trace.original_literal,
                    &*trace.original_unit,
                    &*trace.canonical_unit
                ),
                (literal, unit, "U/L")
            );
            assert_eq!(trace.factor, Rational::reduced(factor, 1).unwrap());
            assert_eq!(trace.offset, Rational::reduced(0, 1).unwrap());
            assert_eq!(
                trace.conversion_ref,
                if factor == 60 {
                    "P0-UNITS/2/ast-microkatal-per-liter"
                } else {
                    "P0-UNITS/2/enzyme-catalytic"
                }
            );
            assert_eq!(choice.versioned_mapping.conditions, source.conditions);
            let context: SourceContext = decode(choice.source_evidence[0].text.as_bytes()).unwrap();
            assert_eq!(context, req.source_context);
            let original: ReviewedRow = decode(choice.source_evidence[1].text.as_bytes()).unwrap();
            assert_eq!(original, source);
            assert!(choice.source_evidence[1].source_ref.ends_with(&format!(
                "/sha256/{}/pages/1/rows/{id}",
                req.source_context.source_sha256
            )));
            assert_eq!(choice.candidate_codes.len(), 1);
            let code = &choice.candidate_codes[0];
            assert_eq!((&*code.code, &*code.version), ("1920-8", "2.83"));
            assert!(
                code.basis
                    .contains("PTDS-P0-TERMINOLOGY/3#LOINC_NUM=1920-8;CANDIDATE_ONLY")
            );
            assert!(choice.approved_coding.is_empty());
            assert_eq!(
                candidate.candidate_key,
                choice.candidate_key(&req, &source).unwrap()
            );
            assert!(keys.insert(candidate.candidate_key.clone()));
        }
    }
}

#[test]
fn ast_c04_c06_c08_c09_keep_incompatible_units_and_unproven_iu_refused() {
    for unit in [
        "ukat",
        "[IU]/L",
        "[iU]/L",
        "[arb'U]/L",
        "ukat/kg",
        "kat/L",
        "U/mL",
    ] {
        refused(
            row("AST", "1", unit),
            Status::Unsupported,
            "UNIT_UNSUPPORTED",
        );
    }
    let mut bracket = row("AST", "1", "[IU]/L");
    bracket.conditions.unit_basis = Some(ev("catalytic-U:1-umol/min"));
    refused(bracket, Status::Unsupported, "MAPPING_CONDITION_MISMATCH");
    let mut printed = row("AST", "1", "IU/L");
    printed.conditions.unit_basis = None;
    refused(printed, Status::NeedsContext, "EVIDENCE_REQUIRED");
    exact(row("AST", "1", "IU/L"), 1, 1);
    for unit in ["ukat/L", "µkat/L", "μkat/L"] {
        refused(
            row("LDH", "1", unit),
            Status::Unsupported,
            "UNIT_UNSUPPORTED",
        );
    }
    let ldh = exact(row("LDH", "4", "U/L"), 4, 1);
    assert!(ldh.candidate_codes.is_empty() && ldh.approved_coding.is_empty());
    assert_eq!(
        ldh.conversion.unwrap().factor,
        Rational::reduced(1, 1).unwrap()
    );
}

#[test]
fn ast_microkatal_requires_catalytic_method_and_supported_specimen() {
    for unit in ["ukat/L", "µkat/L", "μkat/L"] {
        let source = row("AST", "1", unit);
        let mut unsupported = source.clone();
        unsupported.conditions.specimen = Some(ev("urine"));
        refused(
            unsupported,
            Status::Unsupported,
            "MAPPING_CONDITION_MISMATCH",
        );
        let mut unsupported = source.clone();
        unsupported.conditions.method = Some(ev("immunoassay"));
        refused(
            unsupported,
            Status::Unsupported,
            "MAPPING_CONDITION_MISMATCH",
        );
        let mut missing = source;
        missing.conditions.method = None;
        refused(missing, Status::NeedsContext, "EVIDENCE_REQUIRED");
    }
}

#[test]
fn ast_microkatal_keeps_strict_bounds_explicit_zero_and_missing_distinct() {
    let strict = run(row("AST", "<0.75", "µkat/L"));
    let choice = &strict.candidates[0].choice;
    assert_eq!(
        choice.typed_value.as_ref().unwrap().value,
        ClinicalValue::Bound {
            operator: Operator::Lt,
            amount: Rational::reduced(45, 1).unwrap()
        }
    );
    assert_eq!(choice.conversion.as_ref().unwrap().original_operator, "<");
    exact(row("AST", "0", "μkat/L"), 0, 1);
    let missing = run(row("AST", "未测", "ukat/L"));
    let choice = &missing.candidates[0].choice;
    assert_eq!(
        choice.typed_value.as_ref().unwrap().value,
        ClinicalValue::Missing {
            reason: MissingReason::NotMeasured
        }
    );
    assert!(choice.conversion.is_none() && choice.candidate_codes.is_empty());
    refused(row("AST", "1", ""), Status::NeedsContext, "UNIT_REQUIRED");
}
#[test]
fn reports_never_create_manual_conditions_and_all_three_states_round_trip() {
    let list = [
        "ARTHRITIS",
        "CNS_INVOLVEMENT",
        "FEVER",
        "HEMOPHAGOCYTOSIS",
        "HEMORRHAGE",
        "LAB_NOT_OTHERWISE_EXPLAINED",
        "NK_LOW",
        "SJIA_KNOWN_OR_SUSPECTED",
        "SPLENOMEGALY",
    ];
    for name in list {
        let m = serde_json::from_value(Value::String(name.into())).unwrap();
        for (value, reason) in [
            (Some(true), None),
            (Some(false), None),
            (None, Some(UnknownFlagReason::NotAssessed)),
            (None, Some(UnknownFlagReason::UnknownToReporter)),
        ] {
            let flag = manual_flag(m, value, reason).unwrap();
            assert_eq!(
                decode::<TypedValue>(&serde_json::to_vec(&flag).unwrap()).unwrap(),
                flag
            );
        }
        assert!(manual_flag(m, None, None).is_err());
        assert!(manual_flag(m, Some(false), Some(UnknownFlagReason::UnknownToReporter)).is_err());
        for literal in ["1", "true", "false", "未评估"] {
            let mut source = row(name, literal, "");
            source.reviewed_fields.flag = "H".into();
            refused(source, Status::OutOfScope, "MANUAL_FLAG_REQUIRED");
        }
    }
    assert!(manual_flag(Metric::Temp, Some(true), None).is_err());
    let mut t = row("TEMP", "40", "°C");
    t.reviewed_fields.flag = "FEVER".into();
    assert_eq!(exact(t, 40, 1).metric_id, Metric::Temp);
}
#[test]
fn every_inventory_entry_classified_from_an_independent_list() {
    let inventory: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/inventory-oracle.json")).unwrap();
    assert_eq!(inventory.len(), 50);
    let mut counts = [0; 3];
    for item in inventory {
        let name = item["name"].as_str().unwrap();
        let mut r = row(name, "1", "°C");
        r.conditions = Conditions::default();
        let out = run(r);
        match item["kind"].as_str().unwrap() {
            "number" => {
                counts[0] += 1;
                assert_eq!(out.status, Status::NeedsContext, "{name}");
            }
            "manual" => {
                counts[1] += 1;
                assert!(
                    out.reasons.iter().any(|r| r.code == "MANUAL_FLAG_REQUIRED"),
                    "{name}"
                );
            }
            "excluded" => {
                counts[2] += 1;
                assert_eq!(out.status, Status::OutOfScope, "{name}");
            }
            _ => panic!("unknown oracle kind"),
        }
        assert!(out.candidates.is_empty());
    }
    assert_eq!(counts, [10, 9, 31]);
}
#[test]
fn evidence_is_local_and_a_contradictory_context_blocks_the_mapping() {
    let mut no = row("FERRITIN", "<5", "µg/L");
    no.conditions = Conditions::default();
    let r = refused(no, Status::NeedsContext, "EVIDENCE_REQUIRED");
    assert!(
        r.reasons[0].fields.contains(&"conditions.catalog".into())
            && r.reasons[0].fields.contains(&"conditions.specimen".into())
    );
    let mut fib = row("FIB", "1", "g/L");
    fib.conditions.method = Some(ev("antigen assay"));
    refused(fib, Status::Unsupported, "MAPPING_CONDITION_MISMATCH");
    let mut ferr = row("FERRITIN", "5", "µg/L");
    ferr.conditions.specimen = Some(ev("urine"));
    refused(ferr, Status::Unsupported, "MAPPING_CONDITION_MISMATCH");
    let mut plt = row("PLT", "1", "10^9/L");
    plt.conditions.local_code = Some(ev("SYN-ANC"));
    refused(plt, Status::Unsupported, "MAPPING_CONDITION_MISMATCH");
    let mut tg = row("TG", "1", "mmol/L");
    tg.conditions.unit_basis = None;
    refused(tg, Status::NeedsContext, "EVIDENCE_REQUIRED");
    let mut tg = row("TG", "1", "mmol/L");
    tg.conditions.unit_basis = Some(ev("generic ratio"));
    refused(tg, Status::Unsupported, "MAPPING_CONDITION_MISMATCH");
    let mut enzyme = row("AST", "1", "IU/L");
    enzyme.conditions.unit_basis = None;
    refused(enzyme, Status::NeedsContext, "EVIDENCE_REQUIRED");
    let mut scd = row("SCD25", "1", "U/mL");
    scd.conditions.calibration = None;
    refused(scd, Status::NeedsContext, "EVIDENCE_REQUIRED");
    for file in [
        ("SCD25", "IU/mL"),
        ("AST", "U/mL"),
        ("SCD25", "U/L"),
        ("LDH", "mU/L"),
    ] {
        refused(
            row(file.0, "1", file.1),
            Status::Unsupported,
            "UNIT_UNSUPPORTED",
        );
    }
}
#[test]
fn stated_methods_and_bases_must_not_contradict_the_directory() {
    let mut r = row("FERRITIN", "5", "ng/mL");
    r.conditions.method = Some(ev("unlisted method"));
    refused(r, Status::Unsupported, "MAPPING_CONDITION_MISMATCH");
    let mut r = row("SCD25", "1", "U/mL");
    r.conditions.unit_basis = Some(ev("international unit"));
    refused(r, Status::Unsupported, "MAPPING_CONDITION_MISMATCH");
}
#[test]
fn ambiguous_and_excluded_concepts_keep_distinct_reasons() {
    refused(
        row("PCT", "1", "%"),
        Status::Ambiguous,
        "PCT_HAS_TWO_MEANINGS",
    );
    for (test, why) in [
        ("plateletcrit", "PCT_PLATELETCRIT_OUT_OF_SCOPE"),
        ("降钙素原", "PCT_PROCALCITONIN_OUT_OF_SCOPE"),
        ("NEUT%", "PERCENT_IS_NOT_ABSOLUTE_COUNT"),
        ("CRP", "CRP_OUT_OF_SCOPE"),
        ("HSCRP", "HSCRP_METHOD_OUT_OF_SCOPE"),
        ("尿素氮", "UREA_NITROGEN_OUT_OF_SCOPE"),
        ("尿素", "UREA_OUT_OF_SCOPE"),
        ("NLR", "P1_ALGORITHM_OUT_OF_SCOPE"),
        ("BIOAGE", "P1_ALGORITHM_OUT_OF_SCOPE"),
    ] {
        refused(row(test, "13", "%"), Status::OutOfScope, why);
    }
    refused(
        row("尿素/尿素氮", "10", "mg/dL"),
        Status::Ambiguous,
        "UREA_OR_UREA_NITROGEN",
    );
    let mut crp = row("CRP", "1", "mg/L");
    crp.conditions.method = Some(ev("high sensitivity"));
    refused(crp, Status::OutOfScope, "HSCRP_METHOD_OUT_OF_SCOPE");
    refused(
        row("ANC", "5", "%"),
        Status::Unsupported,
        "PERCENT_IS_NOT_ABSOLUTE_COUNT",
    );
    for (basis, why) in [
        ("FEU", "DDIMER_FEU_OUT_OF_SCOPE"),
        ("DDU", "DDIMER_DDU_OUT_OF_SCOPE"),
        ("", "DDIMER_BASIS_UNKNOWN"),
    ] {
        let mut r = row("D-二聚体", "2", "mg/L");
        if !basis.is_empty() {
            r.conditions.unit_basis = Some(ev(basis));
        }
        refused(r, Status::OutOfScope, why);
    }
    let mut d = row("D-二聚体", "2", "mg/L DDU");
    d.conditions.unit_basis = Some(ev("FEU"));
    refused(d, Status::OutOfScope, "DDIMER_BASIS_CONFLICT");
    refused(
        row("unknown project", "1", "ng/mL"),
        Status::Unsupported,
        "UNLISTED_TEST",
    );
}
#[test]
fn explicit_reported_missing_is_only_a_candidate_and_blank_is_unresolved() {
    for (s, reason) in [
        ("未测", MissingReason::NotMeasured),
        ("未披露", MissingReason::Withheld),
        ("来源明确未知", MissingReason::ReportedUnknown),
    ] {
        let out = run(row("FERRITIN", s, ""));
        assert_eq!(out.status, Status::Eligible);
        assert_eq!(out.reasons[0].code, "EXPLICIT_MISSING_REQUIRES_ADOPTION");
        let c = &out.candidates[0].choice;
        assert_eq!(
            c.typed_value.as_ref().unwrap().value,
            ClinicalValue::Missing { reason }
        );
        assert!(c.conversion.is_none() && c.candidate_codes.is_empty());
    }
    refused(
        row("FERRITIN", "", "ng/mL"),
        Status::NeedsContext,
        "VALUE_BLANK",
    );
    refused(
        row("FERRITIN", "不可读", "ng/mL"),
        Status::NeedsContext,
        "VALUE_UNREADABLE",
    );
    refused(
        row("FERRITIN", "NaN", "ng/mL"),
        Status::Unsupported,
        "INVALID_DECIMAL",
    );
    refused(
        row("FERRITIN", "未测", "IU/mL"),
        Status::Unsupported,
        "UNIT_UNSUPPORTED",
    );
}
#[test]
fn missing_sources_do_not_join_two_equal_rows() {
    let mut req = common::request();
    let mut a = row("PLT", "1", "10^9/L");
    a.conditions.specimen.as_mut().unwrap().source_ref.clear();
    let mut b = a.clone();
    b.row_key = "second".into();
    req.rows = vec![a, b];
    let out = preview(&req, &common::resources()).unwrap();
    assert_eq!(out.rows.len(), 2);
    for r in out.rows {
        assert_eq!(r.status, Status::NeedsContext);
        assert!(r.candidates.is_empty());
        assert!(
            r.reasons[0]
                .fields
                .contains(&"conditions.specimen.source_ref".into())
        );
    }
}
#[test]
fn compiled_tables_have_the_independently_hashed_fixture_identity() {
    assert_eq!(resource_set().unwrap(), common::resources());
}
#[test]
fn converted_magnitude_is_checked_after_scaling_and_decimal_display_never_changes_it() {
    refused(
        row("FIB", "999999999999.999999", "g/L"),
        Status::Unsupported,
        "PRECISION_LIMIT",
    );
    refused(
        row("TG", "999999999999.999999", "mmol/L"),
        Status::Unsupported,
        "PRECISION_LIMIT",
    );
    let c = exact(row("TG", "0.000001", "mmol/L"), 8857, 100_000_000);
    let t = c.conversion.unwrap();
    assert_eq!(t.display, "0.000089");
    assert!(t.display_rounded);
    let c = exact(
        row("FIB", "9999999999.999999", "g/L"),
        9_999_999_999_999_999,
        10_000,
    );
    assert!(!c.conversion.unwrap().display_rounded);
}
#[test]
fn review_disposition_and_manual_adoption_are_independent() {
    for status in ["CHECK", "UNREVIEWED", "READ", ""] {
        let mut r = row("FERRITIN", "5", "ng/mL");
        r.review_status = status.into();
        refused(r, Status::NeedsContext, "REVIEW_REQUIRED");
    }
}
#[test]
fn six_place_rounding_preserves_both_sides_and_even_ties() {
    for (literal, n, display) in [
        ("0.000049", 433993, "0.00434"),
        ("0.000050", 442850, "0.004428"),
        ("0.000051", 451707, "0.004517"),
        ("0.000150", 1328550, "0.013286"),
    ] {
        let c = exact(row("TG", literal, "mmol/L"), n, 100_000_000);
        let t = c.conversion.unwrap();
        assert_eq!(t.display, display);
        assert!(t.display_rounded);
    }
}
