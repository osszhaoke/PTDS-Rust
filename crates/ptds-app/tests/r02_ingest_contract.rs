use ptds_app::{
    Result,
    commands::Session,
    csv_input,
    ports::{Clock, Ids, ReviewKind},
    source::{Locator, inverse_rect},
};
use std::cell::Cell;
struct TestClock(Cell<u64>);
impl Clock for TestClock {
    fn millis(&self) -> u64 {
        self.0.get()
    }
    fn utc(&self) -> String {
        "2026-11-11T00:00:00Z".into()
    }
}
struct Seq(Cell<u64>);
impl Ids for Seq {
    fn next(&self) -> Result<String> {
        let n = self.0.get() + 1;
        self.0.set(n);
        Ok(format!("{n:032x}"))
    }
}
fn csv() -> Vec<u8> {
    format!(
        "{}\nEXAMPLE.DURATION,EXACT,1500,ms,UNKNOWN,,,,SYNTHETIC,UNASSESSED,,\n",
        csv_input::HEADER.join(",")
    )
    .into_bytes()
}
fn setup() -> (Session, Seq, TestClock) {
    let ids = Seq(Cell::new(0));
    let c = TestClock(Cell::new(10));
    let s = Session::new("a".repeat(32), "b".repeat(32), 1, &ids).unwrap();
    (s, ids, c)
}
#[test]
fn structured_review_single_use_and_edit_invalidation() {
    let (mut s, ids, c) = setup();
    let id = s.preview(csv(), &ids, &c, &|| false).unwrap();
    let dto = s.begin_review(&id, &ids, &c).unwrap();
    s.edit(&id, 1, "value", "1600", "synthetic correction", &c)
        .unwrap();
    assert_eq!(
        s.respond_review(dto.response, ReviewKind::Engineering, &c)
            .err()
            .unwrap()
            .code,
        "REVIEW_STALE"
    );
    let dto = s.begin_review(&id, &ids, &c).unwrap();
    let mut save = s
        .respond_review(dto.response.clone(), ReviewKind::Engineering, &c)
        .unwrap();
    assert_eq!(
        s.respond_review(dto.response, ReviewKind::Engineering, &c)
            .err()
            .unwrap()
            .code,
        "REVIEW_UNKNOWN"
    );
    assert_eq!(save.candidate().edits.len(), 1);
    assert_eq!(save.candidate().rows[0].value, "1600");
    save.consume(&s, &c).unwrap();
    assert!(save.consume(&s, &c).is_err());
}
#[test]
fn strict_csv_retains_original_and_rejects_semantic_coercion() {
    let defs = ptds_app::definitions().unwrap();
    let raw = csv();
    let p = csv_input::parse(raw.clone(), &defs, &|| false).unwrap();
    let c = p.into_candidate();
    c.validate().unwrap();
    assert_eq!(c.bytes, raw);
    assert!(matches!(c.rows[0].location, Locator::CsvRecord { .. }));
    for bad in ["<1500", "1-2", "15OO", "1.0000001"] {
        let raw = String::from_utf8(csv()).unwrap().replace("1500", bad);
        assert!(csv_input::parse(raw.into_bytes(), &defs, &|| false).is_err());
    }
}
#[test]
fn rotation_edges_and_dimension_authority() {
    let r = [10, 20, 30, 40];
    assert_eq!(inverse_rect([60, 10, 80, 30], 100, 100, 90).unwrap(), r);
    assert_eq!(inverse_rect([70, 60, 90, 80], 100, 100, 180).unwrap(), r);
    assert_eq!(inverse_rect([20, 70, 40, 90], 100, 100, 270).unwrap(), r);
    let l = Locator::ImageRegion {
        page: 0,
        width: 100,
        height: 100,
        rect: r,
        rotation: 90,
        engine_rect: [60, 10, 80, 30],
        engine_coordinates: "TOP_LEFT_HALF_OPEN_PIXELS".into(),
    };
    l.validate(1000, Some([100, 100])).unwrap();
    assert!(l.validate(1000, Some([101, 100])).is_err());
    assert!(inverse_rect([0, 0, 101, 20], 100, 100, 0).is_err());
}
#[test]
fn cross_session_expiry_selection_and_forged_boolean_are_rejected() {
    let (mut s, ids, c) = setup();
    let id = s.preview(csv(), &ids, &c, &|| false).unwrap();
    let dto = s.begin_review(&id, &ids, &c).unwrap();
    let mut other = Session::new("a".repeat(32), "b".repeat(32), 1, &ids).unwrap();
    assert!(
        other
            .respond_review(dto.response.clone(), ReviewKind::Engineering, &c)
            .is_err()
    );
    c.0.set(60010);
    assert_eq!(
        s.respond_review(dto.response, ReviewKind::Engineering, &c)
            .err()
            .unwrap()
            .code,
        "CONFIRMATION_EXPIRED"
    );
    let dto = s.begin_review(&id, &ids, &c).unwrap();
    s.select(&id, vec![1], &c).unwrap();
    assert!(
        s.respond_review(dto.response, ReviewKind::Engineering, &c)
            .is_err()
    );
    assert!(
        serde_json::from_str::<ptds_app::host_contract::ReviewResponse>(r#"{"confirmed":true}"#)
            .is_err()
    );
}
#[test]
fn same_content_independent_occurrences() {
    let (mut s, ids, c) = setup();
    let a = s.preview(csv(), &ids, &c, &|| false).unwrap();
    let b = s.preview(csv(), &ids, &c, &|| false).unwrap();
    let x = s.get(&a, &c).unwrap();
    let y = s.get(&b, &c).unwrap();
    assert_ne!(x.source, y.source);
    assert_ne!(x.request, y.request);
    assert_eq!(x.candidate.original.sha256, y.candidate.original.sha256);
}
