use ptds_app::{
    Error, Result,
    commands::Session,
    ports::{Clock, Ids, Review, ReviewKind},
};
use std::cell::Cell;
struct Time(Cell<u64>);
impl Clock for Time {
    fn millis(&self) -> u64 {
        self.0.get()
    }
    fn utc(&self) -> String {
        "2026-11-11T00:00:00Z".into()
    }
}
struct Sequence(Cell<u64>);
impl Ids for Sequence {
    fn next(&self) -> Result<String> {
        self.0.set(self.0.get() + 1);
        Ok(format!("{:032x}", self.0.get()))
    }
}
struct Consent;
impl Review for Consent {
    fn confirm(&mut self, _: &str, _: &str, summary: &str) -> Result<ReviewKind> {
        assert!(!summary.is_empty());
        Ok(ReviewKind::Engineering)
    }
}
struct Deny;
impl Review for Deny {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Err(Error::new("CONFIRMATION_DECLINED"))
    }
}
fn bytes() -> Vec<u8> {
    include_bytes!("../../../tests/fixtures/r01/positions.csv").to_vec()
}
#[test]
fn frozen_input_and_exact_selection_invalidate_old_confirmation() {
    let ids = Sequence(Cell::new(0));
    let clock = Time(Cell::new(0));
    let mut s = Session::new("space".into(), "principal".into(), 1, &ids).unwrap();
    let mut raw = bytes();
    let id = s.preview(raw.clone(), &ids, &clock, &|| false).unwrap();
    raw.fill(b'x');
    assert_eq!(s.get(&id, &clock).unwrap().candidate.bytes, bytes());
    let mut old = s.prepare_save(&id, &mut Consent, &clock).unwrap();
    s.select(&id, vec![2], &clock).unwrap();
    assert_eq!(
        old.consume(&s, &clock).unwrap_err().code,
        "BINDING_MISMATCH"
    );
    let mut new = s.prepare_save(&id, &mut Consent, &clock).unwrap();
    assert_eq!(new.selected(), [2]);
    new.consume(&s, &clock).unwrap();
    assert!(new.consume(&s, &clock).is_err());
    assert!(s.select(&id, vec![], &clock).is_err());
    assert!(s.select(&id, vec![1, 1], &clock).is_err());
}
#[test]
fn no_yes_bypass_and_cancelled_or_restarted_session_cannot_authorize() {
    let ids = Sequence(Cell::new(0));
    let clock = Time(Cell::new(0));
    let mut s = Session::new("space".into(), "principal".into(), 1, &ids).unwrap();
    let id = s.preview(bytes(), &ids, &clock, &|| false).unwrap();
    assert!(s.prepare_save(&id, &mut Deny, &clock).is_err());
    let mut p = s.prepare_save(&id, &mut Consent, &clock).unwrap();
    let new = Session::new("space".into(), "principal".into(), 1, &ids).unwrap();
    assert!(p.consume(&new, &clock).is_err());
    s.cancel_preview(&id).unwrap();
    assert!(p.consume(&s, &clock).is_err());
}
#[test]
fn two_previews_ttl_and_revocation() {
    let ids = Sequence(Cell::new(0));
    let clock = Time(Cell::new(0));
    let mut s = Session::new("space".into(), "principal".into(), 1, &ids).unwrap();
    let id = s.preview(bytes(), &ids, &clock, &|| false).unwrap();
    s.preview(bytes(), &ids, &clock, &|| false).unwrap();
    assert_eq!(
        s.preview(bytes(), &ids, &clock, &|| false)
            .unwrap_err()
            .code,
        "PREVIEW_LIMIT"
    );
    clock.0.set(899_999);
    assert!(s.get(&id, &clock).is_ok());
    clock.0.set(900_000);
    assert!(s.get(&id, &clock).is_err());
    s.preview(bytes(), &ids, &clock, &|| false).unwrap();
    s.revoke();
    assert!(s.context().is_err());
}
#[test]
fn action_freezes_operation_scope_and_new_session_invalidates() {
    let ids = Sequence(Cell::new(0));
    let clock = Time(Cell::new(0));
    let s = Session::new("space".into(), "principal".into(), 1, &ids).unwrap();
    let mut payload = serde_json::json!({"scope":"COMPLETE_SPACE","target":"one"});
    let mut action = s
        .prepare_action("EXPORT_JSON", payload.clone(), &mut Consent, &ids, &clock)
        .unwrap();
    payload["target"] = "two".into();
    assert_eq!(action.payload()["target"], "one");
    let new = Session::new("space".into(), "principal".into(), 1, &ids).unwrap();
    assert!(action.consume(&new, &clock).is_err());
    assert_eq!(action.operation(), "EXPORT_JSON");
    action.consume(&s, &clock).unwrap();
    assert!(action.consume(&s, &clock).is_err());
    assert!(
        s.prepare_action("ERASE", payload, &mut Consent, &ids, &clock)
            .is_err()
    );
}
