use ptds_medical_contract::{
    ClinicalValue as V, Metric as M, Operator, Rational as Q, TypedValue, VALUE_SCHEMA,
};
use ptds_medical_rules::{Fact, evaluate};
use serde_json::Value;

const DAY: &str = "2026-06-12";
fn number(n: i128, d: i128) -> V {
    V::Exact {
        amount: Q::reduced(n, d).unwrap(),
    }
}
fn flag(state: bool) -> V {
    V::Flag {
        state: Some(state),
        reason: None,
    }
}
fn panel() -> Vec<Fact> {
    let numeric = [
        (M::Ferritin, 700, 1, "ng/mL"),
        (M::Plt, 100, 1, "×10^9/L"),
        (M::Ast, 49, 1, "U/L"),
        (M::Ldh, 300, 1, "U/L"),
        (M::Fib, 350, 1, "mg/dL"),
        (M::Tg, 160, 1, "mg/dL"),
        (M::Hb, 89, 1, "g/L"),
        (M::Anc, 8, 10, "×10^9/L"),
        (M::Scd25, 2400, 1, "U/mL"),
        (M::Temp, 39, 1, "°C"),
    ];
    let manual = [
        (M::SjiaKnownOrSuspected, true),
        (M::LabNotOtherwiseExplained, true),
        (M::Fever, true),
        (M::Arthritis, false),
        (M::CnsInvolvement, false),
        (M::Hemorrhage, false),
        (M::Splenomegaly, true),
        (M::NkLow, false),
        (M::Hemophagocytosis, false),
    ];
    numeric
        .into_iter()
        .map(|(m, n, d, u)| (m, number(n, d), Some(u.into())))
        .chain(manual.into_iter().map(|(m, b)| (m, flag(b), None)))
        .enumerate()
        .map(|(i, (m, value, unit))| Fact {
            id: i.to_string(),
            revision: "1".into(),
            key: format!("key-{i}"),
            original: m.is_numeric().then(|| "paper".into()),
            transcription: m.is_numeric().then(|| "transcript".into()),
            confirmation: "confirm".into(),
            typed: TypedValue {
                schema: VALUE_SCHEMA.into(),
                metric_id: m,
                value,
            },
            unit,
            time: Some(format!("{DAY} 09:30")),
            precision: "MINUTE".into(),
            timezone: "UTC".into(),
            active: true,
        })
        .collect()
}
fn run(f: &[Fact]) -> Value {
    evaluate(f, DAY, "UTC").unwrap()
}
#[test]
fn matches_independent_rational_oracle_and_material_refs() {
    let p = panel();
    let r = run(&p);
    for rule in ["R1", "R2", "R3"] {
        assert_eq!(r["results"][rule]["status"], "MET");
        assert_eq!(r["results"][rule]["expert_review"], "PENDING");
        let e = r["results"][rule]["evidence"].as_array().unwrap();
        assert!(
            e.iter()
                .any(|v| v["metric"] == "FERRITIN" && v["refs"][0]["original"] == "paper")
        );
        assert!(e.iter().any(|v| v["metric"] == "FEVER"
            && v["refs"][0]["original"].is_null()
            && v["refs"][0]["confirmation"] == "confirm"));
    }
    assert_eq!(
        r["results"]["R3"]["score"],
        serde_json::json!({"numerator":"-133","denominator":"100"})
    );
    assert_eq!(r["inputs"].as_array().unwrap().len(), 19);
}
#[test]
fn strict_threshold_intervals_and_gate() {
    let mut p = panel();
    p[0].typed.value = number(684, 1);
    assert_eq!(run(&p)["results"]["R1"]["status"], "NOT_MET");
    p[0].typed.value = V::Bound {
        operator: Operator::Lt,
        amount: Q::reduced(701, 1).unwrap(),
    };
    assert_eq!(run(&p)["results"]["R3"]["status"], "INDETERMINATE");
    p[10].typed.value = flag(false);
    let r = run(&p);
    for rule in ["R1", "R3"] {
        assert_eq!(r["results"][rule]["status"], "NOT_APPLICABLE");
    }
    p[0].typed.value = number(0, 1);
    p[10].typed.value = flag(true);
    assert_eq!(run(&p)["results"]["R1"]["status"], "NOT_MET");
}
#[test]
fn missing_time_old_day_and_equal_times_are_visible_exclusions() {
    let mut p = panel();
    p[0].time = None;
    let r = run(&p);
    assert_eq!(r["results"]["R1"]["status"], "INDETERMINATE");
    assert!(
        r["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["id"] == "0" && x["reason"] == "CLINICAL_DAY_UNKNOWN")
    );
    p[0].time = Some("2026-05-12".into());
    assert!(
        run(&p)["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["reason"] == "OTHER_CLINICAL_DAY")
    );
    let mut p = panel();
    let mut other = p[0].clone();
    other.id = "second-report".into();
    p.push(other);
    let r = run(&p);
    assert_eq!(r["results"]["R1"]["status"], "INDETERMINATE");
    assert!(
        r["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["reason"] == "LATEST_TIE")
    );
    p.last_mut().unwrap().time = Some("2026-06-12 12:30".into());
    assert_eq!(run(&p)["results"]["R1"]["status"], "MET");
}
#[test]
fn maximum_and_duplicate_identity_do_not_invent_observations() {
    let mut p = panel();
    p.push(p[9].clone());
    assert_eq!(run(&p)["inputs"].as_array().unwrap().len(), 19);
    p[19].id = "second-temp".into();
    let r = run(&p);
    let t = r["results"]["R2"]["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["metric"] == "TEMP")
        .unwrap();
    assert_eq!(t["refs"].as_array().unwrap().len(), 2);
    p[19].typed.value = V::Bound {
        operator: Operator::Lt,
        amount: Q::reduced(40, 1).unwrap(),
    };
    assert!(
        run(&p)["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["reason"] == "BOUNDED_MAX_CONFLICT")
    );
    p[19].id = p[9].id.clone();
    assert_eq!(
        evaluate(&p, DAY, "UTC").unwrap_err().code,
        "CONFLICTING_OBSERVATION_REVISION"
    );
}
#[test]
fn one_lab_result_cannot_establish_a_complete_rule() {
    let p = panel();
    let r = run(&p[..1]);
    for id in ["R1", "R2", "R3"] {
        assert_eq!(r["results"][id]["status"], "INDETERMINATE");
    }
}

#[test]
fn source_seconds_order_independently_of_the_printed_date_separator() {
    use ptds_medical_rules::{DailySelection, replay};
    for (early_sep, late_sep) in [('T', ' '), (' ', 'T')] {
        let mut facts = panel();
        facts[0].time = Some(format!("{DAY}{early_sep}09:30:01"));
        facts[0].precision = "SECOND".into();
        let mut later = facts[0].clone();
        later.id = "other-report-ferritin".into();
        later.original = Some("other-report".into());
        later.typed.value = number(684, 1);
        later.time = Some(format!("{DAY}{late_sep}09:30:58"));
        facts.push(later);
        let result = run(&facts);
        let evidence = result["results"]["R1"]["evidence"].as_array().unwrap()
            .iter().find(|r| r["metric"] == "FERRITIN").unwrap();
        assert_eq!(result["results"]["R1"]["status"], "NOT_MET");
        assert_eq!(evidence["refs"][0]["original"], "other-report");
        facts.reverse();
        assert_eq!(run(&facts)["results"]["R1"], result["results"]["R1"]);
        facts[0].time = Some(format!("{DAY}{late_sep}09:30:01"));
        let result = run(&facts);
        assert_eq!(result["results"]["R1"]["status"], "INDETERMINATE");
        let old = replay(&facts, DAY, "UTC", DailySelection::Candidate01).unwrap();
        assert_ne!(old["results"]["R1"]["status"], "INDETERMINATE");
    }
}
