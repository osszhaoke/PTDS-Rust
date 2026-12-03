use ptds_medical_contract::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn fixture() -> (PreviewRequest, ResourceSet) {
    let resources = ResourceSet {
        versions: BTreeMap::from([("test".into(), "1".into())]),
        sha256: BTreeMap::from([("test".into(), "1".repeat(64))]),
    };
    let obj: Value = serde_json::from_str(include_str!("fixtures/PREVIEW_REQUEST.json")).unwrap();
    assert_eq!(obj["resource_set_digest"], resources.fingerprint().unwrap());
    (
        decode(&serde_json::to_vec(&obj).unwrap()).unwrap(),
        resources,
    )
}
#[test]
fn order_replay_transcription_and_resource_change() {
    let (mut r, mut resources) = fixture();
    r.validate(&resources).unwrap();
    let before = r.row_digest(&r.rows[0]).unwrap();
    r.rows.reverse();
    assert_eq!(r.row_digest(r.rows.last().unwrap()).unwrap(), before);
    r.rows.last_mut().unwrap().reviewed_fields.result = "changed".into();
    assert_ne!(r.row_digest(r.rows.last().unwrap()).unwrap(), before);
    resources.versions.insert("test".into(), "2".into());
    assert!(r.validate(&resources).is_err());
    r.resource_set_digest = resources.fingerprint().unwrap();
    assert_ne!(r.row_digest(r.rows.last().unwrap()).unwrap(), before);
}
#[test]
fn trust_boundary_rejects_stale_or_partial_responses_and_non_synthetic_sources() {
    let (mut r, rs) = fixture();
    let response = PreviewResponse {
        schema: PREVIEW_SCHEMA.into(),
        resource_set_digest: r.resource_set_digest.clone(),
        rows: vec![],
    };
    assert!(response.validate(&r, &rs).is_err());
    r.nature = "OBSERVED".into();
    assert_eq!(r.validate(&rs).unwrap_err().code, "NATURE_NOT_ADMITTED");
}
#[test]
fn duplicate_fields_and_coordinates_fail_closed() {
    let (mut r, rs) = fixture();
    r.rows[0].location.bounds[0] = "-1".into();
    assert!(r.validate(&rs).is_err());
    assert!(decode::<Value>(br#"{"x":"1","x":"2"}"#).is_err());
    assert!(decode::<Value>(&serde_json::to_vec(&json!({"page":1})).unwrap()).is_err());
}
