use ptds_medical_contract::*;
use serde_json::{Value, json};
#[test]
fn frozen_shape_and_semantic_examples() {
    let schema: Value =
        serde_json::from_str(include_str!("fixtures/P0_VALUE.schema.json")).unwrap();
    for example in schema["x-vectors"].as_array().unwrap() {
        let bytes = serde_json::to_vec(&example["instance"]).unwrap();
        let outcome = decode::<TypedValue>(&bytes).and_then(|v| v.validate());
        assert_eq!(
            outcome.is_ok(),
            example["valid"].as_bool().unwrap(),
            "{}",
            example["id"]
        );
    }
}
#[test]
fn flags_require_an_explicit_state_and_never_infer_an_unknown() {
    for value in [
        json!({"kind":"FLAG","reason":"NOT_ASSESSED"}),
        json!({"kind":"FLAG","state":false,"reason":null}),
        json!({"kind":"FLAG","state":false,"reason":"NOT_ASSESSED"}),
    ] {
        let packet = json!({"schema":VALUE_SCHEMA,"metric_id":"FEVER","value":value});
        assert!(
            decode::<TypedValue>(&serde_json::to_vec(&packet).unwrap())
                .and_then(|v| v.validate())
                .is_err()
        );
    }
}
#[test]
fn checked_magnitude_without_cross_multiplication_overflow() {
    assert!(Rational::reduced(999_999_999_999_999_999, 1_000_000).is_ok());
    assert!(Rational::reduced(-999_999_999_999_999_999, 1_000_000).is_ok());
    assert!(Rational::reduced(9_999_999_999_999_999_991, 10_000_000).is_err());
    assert!(Rational::reduced(1, 10_i128.pow(37)).is_ok());
    assert!(Rational::reduced(1, 10_i128.pow(38)).is_err());
}
#[test]
fn bound_zero_and_affine_examples_carry_source_literal_separately() {
    let examples: Value =
        serde_json::from_str(include_str!("fixtures/BOUNDARY_CASES.json")).unwrap();
    for e in examples.as_array().unwrap() {
        let v: TypedValue = decode(&serde_json::to_vec(&e["expected"]).unwrap()).unwrap();
        v.validate().unwrap();
        assert_ne!(e["original"]["result"], Value::Null);
    }
}
