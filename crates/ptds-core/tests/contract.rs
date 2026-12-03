use ptds_core::{Error, confirmation::*, model::*, numeric::*, selection::calculate};
fn binding() -> Binding {
    Binding {
        space: "space".into(),
        principal: "principal".into(),
        session: "session".into(),
        generation: "host".into(),
        preview: "preview".into(),
        preview_revision: 1,
        preview_digest: "digest".into(),
        selected: vec![1, 2],
        policy: "policy".into(),
        policy_epoch: 1,
        dictionary: "dict".into(),
        rules: "rules".into(),
        numeric: PROFILE.into(),
        time_profile: "TIME/1".into(),
        selection_profile: "REQUIRE_SINGLE/1".into(),
        operation: "SAVE".into(),
        request: "request".into(),
        source: "source".into(),
        expected_revision: None,
        compute: false,
    }
}
fn def() -> Definition {
    Definition {
        id: "conversion".into(),
        version: "1".into(),
        metric_id: "EXAMPLE.DURATION".into(),
        dimension: "duration".into(),
        from_unit: "ms".into(),
        to_unit: "s".into(),
        numerator: 1,
        denominator: 1000,
        nonnegative: true,
    }
}
fn obs(id: &str, value: Value) -> Observation {
    Observation {
        id: id.into(),
        revision: 1,
        metric_id: "EXAMPLE.DURATION".into(),
        value,
        unit: "ms".into(),
        nature: Nature::Synthetic,
        time_key: "UNKNOWN".into(),
        retracted: false,
    }
}
#[test]
fn lexical_support_domain() {
    for raw in [
        "", "+1", "01", " 1", "1 ", "1e2", "NaN", "Infinity", ".1", "1.", "--1", "1,2",
    ] {
        assert!(Decimal::parse(raw).is_err(), "{raw}")
    }
    assert_eq!(Decimal::parse("0.0000001"), Err(Error::Precision));
    assert_eq!(
        Decimal::parse("999999999999.999999").unwrap().coefficient(),
        MAX_COEFFICIENT
    );
    assert!(Decimal::parse("1000000000000").is_err());
    assert_eq!(Decimal::parse("-0.000000").unwrap().canonical(), "0");
    assert_eq!(Decimal::parse("12.340000").unwrap().canonical(), "12.34");
}
#[test]
fn one_rounding_exact_vectors() {
    for (x, p, q, want, rounded) in [
        ("1500", 1, 1000, "1.5", false),
        ("123.45", 1, 100, "1.2345", false),
        ("0.0005", 1, 1000, "0", true),
        ("0.0015", 1, 1000, "0.000002", true),
        ("-0.0015", 1, 1000, "-0.000002", true),
        ("0.0025", 1, 1000, "0.000002", true),
        ("-0.0005", 1, 1000, "0", true),
    ] {
        let out = Decimal::parse(x).unwrap().scale_ratio(p, q).unwrap();
        assert_eq!(out.value.canonical(), want);
        assert_eq!(out.rounded, rounded)
    }
}
#[test]
fn overflow_division_and_intervals() {
    let max = Decimal::from_coefficient(MAX_COEFFICIENT).unwrap();
    assert_eq!(max.scale_ratio(1_000_000, 1), Err(Error::Overflow));
    assert_eq!(max.scale_ratio(1, 0), Err(Error::DivisionByZero));
    assert_eq!(Decimal::parse("<5"), Err(Error::UnsupportedComparator));
    assert_eq!(Decimal::parse("[1,2]"), Err(Error::UnsupportedInterval));
    assert!(Decimal::from_coefficient(i128::MIN).is_err());
}
#[test]
fn bounded_integer_round_trip() {
    for c in -5000..=5000 {
        let d = Decimal::from_coefficient(c).unwrap();
        assert_eq!(Decimal::parse(&d.canonical()).unwrap(), d)
    }
}
#[test]
fn missing_unknown_and_zero_distinct() {
    for (v, want) in [
        (Value::Missing, ResultValue::Missing),
        (Value::Unknown, ResultValue::Unknown),
        (
            Value::Exact(Decimal::parse("0").unwrap()),
            ResultValue::Exact {
                value: Decimal::parse("0").unwrap(),
                rounded: false,
            },
        ),
    ] {
        assert_eq!(
            calculate(&def(), &[obs("one", v)], None, &|| false)
                .unwrap()
                .result,
            want
        )
    }
    assert_eq!(
        calculate(&def(), &[], None, &|| false).unwrap().result,
        ResultValue::Missing
    )
}
#[test]
fn duplicate_values_remain_conflict() {
    let value = Value::Exact(Decimal::parse("1500").unwrap());
    let inputs = vec![obs("one", value.clone()), obs("two", value)];
    let r = calculate(&def(), &inputs, None, &|| false).unwrap();
    assert_eq!(r.result, ResultValue::Conflict);
    assert_eq!(r.inputs.len(), 2);
    let r = calculate(&def(), &inputs, Some("two"), &|| false).unwrap();
    assert_eq!(r.inputs[0].id, "two");
    assert_eq!(r.excluded[0].id, "one");
}
#[test]
fn nature_time_and_unit_partitions() {
    let a = obs("a", Value::Missing);
    let mut b = obs("b", Value::Missing);
    b.nature = Nature::Real;
    assert_eq!(
        calculate(&def(), &[a.clone(), b], None, &|| false),
        Err(Error::NatureMismatch)
    );
    let mut b = a.clone();
    b.time_key = "other".into();
    assert!(calculate(&def(), &[a, b], None, &|| false).is_err());
    let mut a = obs("a", Value::Missing);
    a.unit = "cm".into();
    assert_eq!(
        calculate(&def(), &[a], None, &|| false),
        Err(Error::UnitMismatch)
    );
}
#[test]
fn same_core_for_length_and_duration() {
    let mut rule = def();
    rule.metric_id = "EXAMPLE.LENGTH".into();
    rule.dimension = "length".into();
    rule.from_unit = "cm".into();
    rule.to_unit = "m".into();
    rule.denominator = 100;
    let mut v = obs("x", Value::Exact(Decimal::parse("123.45").unwrap()));
    v.metric_id = rule.metric_id.clone();
    v.unit = "cm".into();
    let r = calculate(&rule, &[v], None, &|| false).unwrap();
    assert_eq!(
        r.result,
        ResultValue::Exact {
            value: Decimal::parse("1.2345").unwrap(),
            rounded: false
        }
    );
}
#[test]
fn cancel_and_group_bound() {
    assert_eq!(
        calculate(&def(), &[obs("x", Value::Missing)], None, &|| true),
        Err(Error::Cancelled)
    );
    let data = vec![obs("x", Value::Missing); 10_001];
    assert_eq!(
        calculate(&def(), &data, None, &|| false),
        Err(Error::LimitExceeded)
    );
}
#[test]
fn withdrawn_is_not_current() {
    let mut a = obs("one", Value::Missing);
    a.retracted = true;
    assert_eq!(
        calculate(&def(), &[a], None, &|| false).unwrap().result,
        ResultValue::Missing
    )
}
#[test]
fn confirmation_rejects_each_changed_binding() {
    let original = binding();
    let mut variants = Vec::new();
    macro_rules! alter {
        ($field:ident,$value:expr) => {{
            let mut b = original.clone();
            b.$field = $value;
            variants.push(b)
        }};
    }
    alter!(space, "x".into());
    alter!(principal, "x".into());
    alter!(session, "x".into());
    alter!(generation, "x".into());
    alter!(preview, "x".into());
    alter!(preview_revision, 2);
    alter!(preview_digest, "x".into());
    alter!(selected, vec![1]);
    alter!(policy, "x".into());
    alter!(policy_epoch, 2);
    alter!(dictionary, "x".into());
    alter!(rules, "x".into());
    alter!(numeric, "x".into());
    alter!(time_profile, "x".into());
    alter!(selection_profile, "x".into());
    alter!(operation, "EXPORT".into());
    alter!(request, "x".into());
    alter!(source, "x".into());
    alter!(expected_revision, Some(1));
    alter!(compute, true);
    for b in variants {
        let c = Confirmation::issue(original.clone(), 0, 1).unwrap();
        assert_eq!(c.check(&b, 2), Err(Error::BindingMismatch))
    }
}
#[test]
fn confirmation_ttl_single_use_and_clock_reversal() {
    let b = binding();
    let mut c = Confirmation::issue(b.clone(), 0, 10).unwrap();
    assert!(c.check(&b, 60_009).is_ok());
    assert_eq!(c.check(&b, 60_010), Err(Error::ConfirmationExpired));
    c.consume(&b, 11).unwrap();
    assert!(c.check(&b, 12).is_err());
    assert!(Confirmation::issue(b.clone(), 10, 9).is_err());
    assert!(Confirmation::issue(b.clone(), 0, 900_000).is_err());
    let c = Confirmation::issue(b.clone(), 0, 899_999).unwrap();
    assert!(c.check(&b, 900_000).is_err());
}
#[test]
fn confirmation_selection_is_nonempty_unique_sorted() {
    for selected in [vec![], vec![0], vec![2, 1], vec![1, 1]] {
        let mut b = binding();
        b.selected = selected;
        assert!(Confirmation::issue(b, 0, 1).is_err())
    }
}
#[test]
fn audit_capacity_threshold_derived_from_queued_work() {
    let b = AuditBudget {
        business_limit: 1_000_000,
        max_queued: 32,
    };
    assert_eq!(b.warning_threshold().unwrap(), 999_968);
    assert!(b.accept_new_business(999_967).unwrap());
    assert!(!b.accept_new_business(999_968).unwrap());
    assert!(b.commit_business(999_999));
    assert!(!b.commit_business(1_000_000));
    assert_eq!(b.maintenance_events_for_complete_operation(), 1);
    assert!(
        AuditBudget {
            business_limit: 1,
            max_queued: 2
        }
        .warning_threshold()
        .is_err()
    );
}
