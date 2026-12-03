mod common;
use ptds_medical_contract::{Status, TypedValue, decode};
use ptds_medical_normalization::preview;
use serde::Deserialize;

#[derive(Deserialize)]
struct Expected {
    expected: TypedValue,
}

fn check(index: usize, operator: &str, display: &str, rounded: bool) {
    let request = common::request();
    let resources = common::resources();
    let response = preview(&request, &resources).unwrap();
    response.validate(&request, &resources).unwrap();
    let expected: Vec<Expected> =
        decode(include_bytes!("fixtures/manual-expectations.json")).unwrap();
    let row = &response.rows[index];
    assert_eq!(row.status, Status::Eligible);
    let choice = &row.candidates[0].choice;
    assert_eq!(choice.typed_value.as_ref(), Some(&expected[index].expected));
    assert!(choice.approved_coding.is_empty());
    assert!(!choice.candidate_codes.is_empty());
    let trail = choice.conversion.as_ref().unwrap();
    assert_eq!(trail.original_operator, operator);
    assert_eq!(
        trail.original_unit,
        request.rows[index].reviewed_fields.unit
    );
    assert_eq!(
        trail.original_literal,
        request.rows[index].reviewed_fields.result
    );
    assert_eq!(trail.display, display);
    assert_eq!(trail.display_rounded, rounded);
}
#[test]
fn ferritin_strict_upper_endpoint() {
    check(0, "<", "5", false)
}
#[test]
fn platelet_is_exact_zero() {
    check(1, "", "0", false)
}
#[test]
fn fahrenheit_keeps_five_ninths() {
    check(2, "", "0.5556", true)
}

#[test]
fn frozen_example_response_matches_its_request_and_resource_set() {
    let req = common::request();
    let rs = common::resources();
    let actual = preview(&req, &rs).unwrap();
    actual.validate(&req, &rs).unwrap();
    // An author may retain this fixed synthetic example as a separate evidence file.
    // Normal tests and production preview do not emit any report content.
    if let Some(path) = std::env::var_os("PTDS_M1_SYNTHETIC_EXAMPLE_OUTPUT") {
        let file = std::fs::File::create_new(path).unwrap();
        serde_json::to_writer_pretty(file, &actual).unwrap();
    }
}
