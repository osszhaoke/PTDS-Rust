use ptds_app::{
    Error, Result,
    commands::Session,
    ports::{Clock, Ids, Review, ReviewKind},
    provider_admission::AssetProfile,
};
use serde_json::json;
use std::cell::Cell;
struct Host(Cell<u64>);
impl Ids for Host {
    fn next(&self) -> Result<String> {
        self.0.set(self.0.get() + 1);
        Ok(format!("{:032x}", self.0.get()))
    }
}
struct Time(Cell<u64>);
impl Clock for Time {
    fn millis(&self) -> u64 {
        self.0.get()
    }
    fn utc(&self) -> String {
        "2026-11-12T00:00:00Z".into()
    }
}
struct Yes;
impl Review for Yes {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Ok(ReviewKind::Engineering)
    }
}
struct No;
impl Review for No {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Err(Error::new("CONFIRMATION_DECLINED"))
    }
}
fn session(ids: &Host) -> Session {
    Session::new_in_branch("a".repeat(32), "b".repeat(32), "c".repeat(32), 1, ids).unwrap()
}
#[test]
fn shared_confirmation_consumes_only_once_and_rejects_old_session() {
    let ids = Host(Cell::new(0));
    let clock = Time(Cell::new(0));
    let s = session(&ids);
    let other = session(&ids);
    let p = AssetProfile::synthetic();
    for op in ["CREATE_SPACE", "RETIRE_ASSETS"] {
        let mut a = s
            .prepare_profile_action(op, json!({"target":"fixture"}), &p, &mut Yes, &ids, &clock)
            .unwrap();
        a.verify_profile(&p).unwrap();
        assert!(a.consume(&other, &clock).is_err());
        a.consume(&s, &clock).unwrap();
        assert!(a.consume(&s, &clock).is_err());
        assert_eq!(a.history()["policy"], p.policy().unwrap());
    }
}
#[test]
fn decline_expiration_and_profile_mutation_fail_closed() {
    let ids = Host(Cell::new(0));
    let clock = Time(Cell::new(0));
    let s = session(&ids);
    let p = AssetProfile::synthetic();
    assert!(
        s.prepare_profile_action("CREATE_SPACE", json!({}), &p, &mut No, &ids, &clock)
            .is_err()
    );
    let mut a = s
        .prepare_profile_action("RETIRE_ASSETS", json!({}), &p, &mut Yes, &ids, &clock)
        .unwrap();
    let mut altered = p.clone();
    altered.nature = "REAL".into();
    assert!(a.verify_profile(&altered).is_err());
    assert!(
        s.prepare_profile_action("CREATE_SPACE", json!({}), &altered, &mut Yes, &ids, &clock)
            .is_err()
    );
    clock.0.set(60_001);
    assert!(a.consume(&s, &clock).is_err());
}
#[test]
fn old_interface_is_unchanged_and_cannot_issue_new_operations() {
    let ids = Host(Cell::new(0));
    let clock = Time(Cell::new(0));
    let s = session(&ids);
    let mut a = s
        .prepare_action(
            "BACKUP",
            json!({"target":"fixture"}),
            &mut Yes,
            &ids,
            &clock,
        )
        .unwrap();
    assert_eq!(a.history()["policy"], "R02-SYNTHETIC/1");
    a.consume(&s, &clock).unwrap();
    assert!(
        s.prepare_action("CREATE_SPACE", json!({}), &mut Yes, &ids, &clock)
            .is_err()
    );
    assert!(
        s.prepare_profile_action(
            "BACKUP",
            json!({}),
            &AssetProfile::synthetic(),
            &mut Yes,
            &ids,
            &clock
        )
        .is_err()
    );
}
#[test]
fn profile_has_no_implicit_ttl_or_weakening() {
    let p = AssetProfile::synthetic();
    assert_eq!(p.default_retention_deadline, None);
    let mut p = p;
    p.default_retention_deadline = Some("2026-11-19".into());
    assert!(p.validate().is_err());
    p = AssetProfile::synthetic();
    p.portable_export = false;
    assert!(p.validate().is_err());
}
