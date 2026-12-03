use ptds_app::{
    Error, Result,
    commands::Session,
    grants::GrantScope,
    ports::{Clock, Ids, Review, ReviewKind},
};
use ptds_sqlite::{HostStorageScope, Store, SyntheticSlice};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(1);
struct Seq(Cell<u64>);
impl Ids for Seq {
    fn next(&self) -> Result<String> {
        let n = self.0.get() + 1;
        self.0.set(n);
        Ok(format!("{n:032x}"))
    }
}
struct C(Cell<u64>);
impl Clock for C {
    fn millis(&self) -> u64 {
        self.0.get()
    }
    fn utc(&self) -> String {
        "2026-11-11T00:00:00Z".into()
    }
}
struct R;
impl Review for R {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Ok(ReviewKind::Engineering)
    }
}
fn fixture() -> (Store, Session, Seq, C, PathBuf) {
    let scope = HostStorageScope::synthetic(SyntheticSlice::C).unwrap();
    let p = scope
        .target(
            "spaces",
            &format!(
                "c-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::SeqCst)
            ),
        )
        .unwrap();
    let ids = Seq(Cell::new(0));
    let mut st = Store::create(scope, &p, &ids).unwrap();
    let s = st.session(&ids).unwrap();
    (st, s, ids, C(Cell::new(1)), p)
}
fn spec(s: &Session) -> GrantScope {
    GrantScope {
        context: s.context().unwrap().clone(),
        stream_id: format!("{:032x}", 8000),
        adapter: "PTDS_SYNTHETIC_REPLAY".into(),
        format: "PTDS-SYNTHETIC-EVENT/1".into(),
        metric_ids: vec!["EXAMPLE.DURATION".into(), "EXAMPLE.LENGTH".into()],
        purpose: "LOCAL_SYNTHETIC_INGEST".into(),
        nature: "SYNTHETIC".into(),
        operation: "INGEST_BATCH".into(),
        preserve_original: true,
        duration_ms: "1000".into(),
        max_events: "64".into(),
        max_raw_bytes: "100000".into(),
    }
}
fn control(
    st: &mut Store,
    s: &Session,
    ids: &Seq,
    c: &C,
    grant: &str,
    revision: &str,
    op: &str,
) -> Result<Value> {
    let mut a = s.prepare_action(
        op,
        json!({"grant_id":grant,"expected_revision":revision}),
        &mut R,
        ids,
        c,
    )?;
    st.control_grant(s, &mut a, c)
}
fn scalar(p: &std::path::Path, sql: &str) -> i64 {
    let conn = rusqlite::Connection::open(p.join("space.sqlite3")).unwrap();
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}
#[test]
fn grant_controls_receipts_and_reopen_no_capability() {
    let (mut st, s, ids, c, p) = fixture();
    let mut prepared = s.prepare_grant(spec(&s), &mut R, &ids, &c).unwrap();
    let request = prepared.request().to_owned();
    let receipt = st.start_grant(&s, &mut prepared, &c).unwrap();
    assert_eq!(receipt["state"], "COMMITTED");
    assert_eq!(st.start_grant(&s, &mut prepared, &c).unwrap(), receipt);
    assert_eq!(
        st.request_status(&s, &request, &c.utc()).unwrap()["receipt"],
        receipt
    );
    assert_eq!(
        control(&mut st, &s, &ids, &c, &request, "1", "GRANT_PAUSE").unwrap()["grant_state"],
        "PAUSED"
    );
    assert_eq!(
        control(&mut st, &s, &ids, &c, &request, "1", "GRANT_RESUME")
            .unwrap_err()
            .code,
        "GRANT_BINDING_MISMATCH"
    );
    assert_eq!(
        control(&mut st, &s, &ids, &c, &request, "2", "GRANT_RESUME").unwrap()["grant_state"],
        "ACTIVE"
    );
    assert_eq!(scalar(&p, "SELECT count(*) FROM grant_control"), 3);
    st.close().unwrap();
    let mut st = Store::open(HostStorageScope::synthetic(SyntheticSlice::C).unwrap(), &p).unwrap();
    let session = st.session(&ids).unwrap();
    assert_eq!(
        st.request_status(&session, &request, &c.utc()).unwrap()["receipt"],
        receipt
    );
    assert_eq!(
        st.grant_status(&session, &request, &c).unwrap()["state"],
        "INTERRUPTED"
    );
    assert_eq!(
        control(&mut st, &session, &ids, &c, &request, "4", "GRANT_RESUME")
            .unwrap_err()
            .code,
        "GRANT_NOT_ACTIVE"
    );
    st.close().unwrap();
}
#[test]
fn grant_start_audit_failure_rolls_back_and_old_confirmation_stays_consumed() {
    let (mut st, s, ids, c, p) = fixture();
    let mut prepared = s.prepare_grant(spec(&s), &mut R, &ids, &c).unwrap();
    let conn = rusqlite::Connection::open(p.join("space.sqlite3")).unwrap();
    conn.execute_batch("CREATE TRIGGER fault_audit BEFORE INSERT ON access_event BEGIN SELECT RAISE(ABORT,'FAULT'); END;").unwrap();
    assert_eq!(
        st.start_grant(&s, &mut prepared, &c).unwrap_err().code,
        "AUDIT_UNAVAILABLE"
    );
    assert_eq!(scalar(&p, "SELECT count(*) FROM grant_history"), 0);
    assert_eq!(scalar(&p, "SELECT count(*) FROM confirmation"), 0);
    conn.execute_batch("DROP TRIGGER fault_audit").unwrap();
    assert_eq!(
        st.start_grant(&s, &mut prepared, &c).unwrap_err().code,
        "CONFIRMATION_EXPIRED"
    );
    drop(conn);
    st.close().unwrap();
}
#[test]
fn revoke_audit_failure_blocks_and_never_returns_false_receipt() {
    let (mut st, s, ids, c, p) = fixture();
    let mut a = s.prepare_grant(spec(&s), &mut R, &ids, &c).unwrap();
    let grant = a.request().to_owned();
    st.start_grant(&s, &mut a, &c).unwrap();
    let conn = rusqlite::Connection::open(p.join("space.sqlite3")).unwrap();
    conn.execute_batch("CREATE TRIGGER fault_audit BEFORE INSERT ON access_event BEGIN SELECT RAISE(ABORT,'FAULT'); END;").unwrap();
    assert_eq!(
        control(&mut st, &s, &ids, &c, &grant, "1", "GRANT_REVOKE")
            .unwrap_err()
            .code,
        "AUDIT_UNAVAILABLE"
    );
    assert_eq!(
        st.request_status(&s, &grant, &c.utc()).unwrap_err().code,
        "UNKNOWN"
    );
    assert_eq!(scalar(&p, "SELECT count(*) FROM grant_control"), 1);
    conn.execute_batch("DROP TRIGGER fault_audit").unwrap();
    drop(conn);
    assert_eq!(st.close().unwrap_err().code, "UNKNOWN");
    let mut st = Store::open(HostStorageScope::synthetic(SyntheticSlice::C).unwrap(), &p).unwrap();
    let s = st.session(&ids).unwrap();
    assert_eq!(
        st.grant_status(&s, &grant, &c).unwrap()["state"],
        "INTERRUPTED"
    );
    st.close().unwrap();
}
#[test]
fn expiry_and_second_active_scope_are_rejected() {
    let (mut st, s, ids, c, _) = fixture();
    let mut a = s.prepare_grant(spec(&s), &mut R, &ids, &c).unwrap();
    let grant = a.request().to_owned();
    st.start_grant(&s, &mut a, &c).unwrap();
    let mut b = s.prepare_grant(spec(&s), &mut R, &ids, &c).unwrap();
    assert_eq!(
        st.start_grant(&s, &mut b, &c).unwrap_err().code,
        "GRANT_ALREADY_ACTIVE"
    );
    c.0.set(1001);
    assert_eq!(st.grant_status(&s, &grant, &c).unwrap()["state"], "EXPIRED");
    assert!(control(&mut st, &s, &ids, &c, &grant, "2", "GRANT_RESUME").is_err());
    st.close().unwrap();
}
#[test]
fn older_synthetic_roots_not_admitted_by_c_artifact() {
    assert!(HostStorageScope::synthetic(SyntheticSlice::B1).is_err());
    assert!(HostStorageScope::synthetic(SyntheticSlice::A).is_err());
    let err: Error = HostStorageScope::launch(std::path::Path::new(
        "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Synthetic-Run-01/B1/spaces/human-b1-20261111-01",
    ))
    .err()
    .unwrap();
    assert_eq!(err.code, "PATH_NOT_ADMITTED");
}

fn start(st: &mut Store, s: &Session, ids: &Seq, c: &C) -> String {
    let mut a = s.prepare_grant(spec(s), &mut R, ids, c).unwrap();
    let id = a.request().to_owned();
    st.start_grant(s, &mut a, c).unwrap();
    id
}
fn batch(
    s: &Session,
    ids: &Seq,
    c: &C,
    grant: &str,
    index: u64,
) -> ptds_app::synthetic_events::Batch {
    use ptds_app::synthetic_events::{Batch, Event};
    let raw=br#"{"format":"PTDS-SYNTHETIC-EVENT/1","metric_id":"EXAMPLE.DURATION","value":"1025","unit":"ms"}"#.to_vec();
    Batch {
        request_id: ids.next().unwrap(),
        grant_id: grant.into(),
        grant_revision: 1,
        connection_generation: 1,
        context: s.context().unwrap().clone(),
        events: vec![
            Event::receive(raw.clone(), &spec(s).stream_id, index, ids, c).unwrap(),
            Event::receive(raw, &spec(s).stream_id, index + 1, ids, c).unwrap(),
        ],
    }
}
#[test]
fn batch_atomic_save_equal_values_and_request_retry() {
    let (mut st, s, ids, c, p) = fixture();
    let grant = start(&mut st, &s, &ids, &c);
    let b = batch(&s, &ids, &c, &grant, 1);
    assert_eq!(st.admit_batch(&s, &b, &c).unwrap()["state"], "PENDING");
    let receipt = st.commit_batch(&s, &b, &c, &|| false).unwrap();
    assert_eq!(receipt["state"], "COMMITTED");
    assert_eq!(
        st.commit_batch(&s, &b, &c, &|| false).unwrap()["receipt"],
        receipt["receipt"]
    );
    assert_eq!(
        st.admit_batch(&s, &b, &c).unwrap()["receipt"],
        receipt["receipt"]
    );
    assert_eq!(
        st.request_status(&s, &b.request_id, &c.utc()).unwrap()["receipt"],
        receipt["receipt"]
    );
    assert_eq!(scalar(&p, "SELECT count(*) FROM observation"), 2);
    assert_eq!(scalar(&p, "SELECT count(*) FROM source"), 2);
    let mut replay = b.clone();
    replay.request_id = ids.next().unwrap();
    assert_eq!(
        st.admit_batch(&s, &replay, &c).unwrap()["receipt"],
        receipt["receipt"]
    );
    assert_eq!(scalar(&p, "SELECT count(*) FROM observation"), 2);
    let mut conflict = b.clone();
    conflict.connection_generation = 2;
    assert_eq!(
        st.admit_batch(&s, &conflict, &c).unwrap_err().code,
        "REQUEST_CONFLICT"
    );
    st.close().unwrap();
    let mut st = Store::open(HostStorageScope::synthetic(SyntheticSlice::C).unwrap(), &p).unwrap();
    let s = st.session(&ids).unwrap();
    assert_eq!(
        st.request_status(&s, &b.request_id, &c.utc()).unwrap()["receipt"],
        receipt["receipt"]
    );
    st.close().unwrap();
}
#[test]
fn pending_revoke_and_cancel_cannot_publish_facts() {
    let (mut st, s, ids, c, p) = fixture();
    let grant = start(&mut st, &s, &ids, &c);
    let b = batch(&s, &ids, &c, &grant, 1);
    st.admit_batch(&s, &b, &c).unwrap();
    let other = batch(&s, &ids, &c, &grant, 3);
    assert_eq!(
        st.admit_batch(&s, &other, &c).unwrap_err().code,
        "BATCH_PENDING"
    );
    control(&mut st, &s, &ids, &c, &grant, "1", "GRANT_REVOKE").unwrap();
    assert!(st.commit_batch(&s, &b, &c, &|| false).is_err());
    assert_eq!(
        st.request_status(&s, &b.request_id, &c.utc()).unwrap()["state"],
        "FAILED"
    );
    assert_eq!(scalar(&p, "SELECT count(*) FROM observation"), 0);
    st.close().unwrap();
}
#[test]
fn commit_mid_transaction_failure_has_no_half_batch_and_restart_interrupts_intent() {
    let (mut st, s, ids, c, p) = fixture();
    let grant = start(&mut st, &s, &ids, &c);
    let b = batch(&s, &ids, &c, &grant, 1);
    st.admit_batch(&s, &b, &c).unwrap();
    let conn = rusqlite::Connection::open(p.join("space.sqlite3")).unwrap();
    conn.execute_batch("CREATE TRIGGER fault_second BEFORE INSERT ON observation WHEN (SELECT count(*) FROM observation)=1 BEGIN SELECT RAISE(ABORT,'FAULT'); END;").unwrap();
    assert!(st.commit_batch(&s, &b, &c, &|| false).is_err());
    assert_eq!(scalar(&p, "SELECT count(*) FROM observation"), 0);
    assert_eq!(scalar(&p, "SELECT count(*) FROM source"), 0);
    assert_eq!(scalar(&p, "SELECT count(*) FROM batch_receipt"), 0);
    assert_eq!(
        st.request_status(&s, &b.request_id, &c.utc()).unwrap()["state"],
        "FAILED"
    );
    conn.execute_batch("DROP TRIGGER fault_second").unwrap();
    drop(conn);
    let pending = batch(&s, &ids, &c, &grant, 3);
    st.admit_batch(&s, &pending, &c).unwrap();
    st.close().unwrap();
    let mut st = Store::open(HostStorageScope::synthetic(SyntheticSlice::C).unwrap(), &p).unwrap();
    let s = st.session(&ids).unwrap();
    assert_eq!(
        st.request_status(&s, &pending.request_id, &c.utc())
            .unwrap()["state"],
        "INTERRUPTED"
    );
    assert_eq!(scalar(&p, "SELECT count(*) FROM observation"), 0);
    st.close().unwrap();
}
#[test]
fn limits_order_cancellation_and_late_redelivery_after_revoke() {
    let (mut st, s, ids, c, p) = fixture();
    let grant = start(&mut st, &s, &ids, &c);
    let b = batch(&s, &ids, &c, &grant, 1);
    st.admit_batch(&s, &b, &c).unwrap();
    let result = st.commit_batch(&s, &b, &c, &|| false).unwrap();
    let wrong = batch(&s, &ids, &c, &grant, 1);
    assert_eq!(
        st.admit_batch(&s, &wrong, &c).unwrap_err().code,
        "RECEIVE_ORDER"
    );
    assert_eq!(
        st.cancel_batch(&s, &b.request_id, &c).unwrap()["outcome"],
        "TOO_LATE_COMMITTED"
    );
    let pending = batch(&s, &ids, &c, &grant, 3);
    st.admit_batch(&s, &pending, &c).unwrap();
    assert_eq!(
        st.commit_batch(&s, &pending, &c, &|| true)
            .unwrap_err()
            .code,
        "CANCELLED_NOT_COMMITTED"
    );
    assert_eq!(
        st.request_status(&s, &pending.request_id, &c.utc())
            .unwrap()["state"],
        "CANCELLED"
    );
    control(&mut st, &s, &ids, &c, &grant, "1", "GRANT_REVOKE").unwrap();
    let mut duplicate = b.clone();
    duplicate.request_id = ids.next().unwrap();
    assert_eq!(
        st.admit_batch(&s, &duplicate, &c).unwrap()["receipt"],
        result["receipt"]
    );
    assert_eq!(
        st.grant_status(&s, &grant, &c).unwrap()["current_consumption"]["events"],
        "2"
    );
    assert_eq!(scalar(&p, "SELECT count(*) FROM observation"), 2);
    st.close().unwrap();
}
#[test]
fn exact_quota_and_expired_grant_allow_only_fresh_new_confirmation() {
    let (mut st, s, ids, c, _) = fixture();
    let mut scope = spec(&s);
    scope.max_events = "2".into();
    let mut a = s.prepare_grant(scope, &mut R, &ids, &c).unwrap();
    let grant = a.request().to_owned();
    st.start_grant(&s, &mut a, &c).unwrap();
    let b = batch(&s, &ids, &c, &grant, 1);
    st.admit_batch(&s, &b, &c).unwrap();
    st.commit_batch(&s, &b, &c, &|| false).unwrap();
    let h = st.grant_status(&s, &grant, &c).unwrap();
    assert_eq!(h["state"], "EXPIRED");
    assert_eq!(h["used_events"], "2");
    assert_eq!(st.start_grant(&s, &mut a, &c).unwrap()["grant_id"], grant); // retry does not restore ability
    let other = batch(&s, &ids, &c, &grant, 3);
    assert!(st.admit_batch(&s, &other, &c).is_err());
    let next = start(&mut st, &s, &ids, &c);
    assert_ne!(next, grant);
    st.close().unwrap();
}
#[test]
fn status_audit_failure_releases_no_receipt_and_no_false_absence() {
    let (mut st, s, ids, c, p) = fixture();
    let grant = start(&mut st, &s, &ids, &c);
    let b = batch(&s, &ids, &c, &grant, 1);
    st.admit_batch(&s, &b, &c).unwrap();
    let r = st.commit_batch(&s, &b, &c, &|| false).unwrap();
    let conn = rusqlite::Connection::open(p.join("space.sqlite3")).unwrap();
    conn.execute_batch("CREATE TRIGGER fault_read BEFORE INSERT ON access_event BEGIN SELECT RAISE(ABORT,'FAULT_READ'); END").unwrap();
    assert_eq!(
        st.request_status(&s, &b.request_id, &c.utc())
            .unwrap_err()
            .code,
        "AUDIT_UNAVAILABLE"
    );
    assert_eq!(
        st.grant_status(&s, &grant, &c).unwrap_err().code,
        "AUDIT_UNAVAILABLE"
    );
    conn.execute_batch("DROP TRIGGER fault_read").unwrap();
    drop(conn);
    assert_eq!(
        st.request_status(&s, &b.request_id, &c.utc()).unwrap()["receipt"],
        r["receipt"]
    );
    st.close().unwrap();
}
fn backup(st: &mut Store, s: &Session, ids: &Seq, c: &C, label: &str) -> (PathBuf, Value) {
    let target = st
        .scope()
        .target(
            "backups",
            &format!(
                "{label}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::SeqCst)
            ),
        )
        .unwrap();
    let mut a=s.prepare_action("BACKUP",json!({"scope":"COMPLETE_SPACE","data_revision":st.revision_for_confirmation().unwrap(),"history_revision":st.history_for_confirmation().unwrap(),"target":target.to_str().unwrap(),"disclosure":"FULL_SPACE_WITH_ORIGINALS"}),&mut R,ids,c).unwrap();
    let m = st.begin_maintenance(s, &mut a, c).unwrap();
    let partial = st
        .scope()
        .root()
        .join("backups")
        .join(format!(".partial-{}", m.id()));
    std::fs::create_dir(&partial).unwrap();
    let manifest = st.backup(&m, &partial, &|| false).unwrap();
    std::fs::write(
        partial.join("manifest.json"),
        ptds_app::canonical::bytes(&manifest).unwrap(),
    )
    .unwrap();
    std::fs::rename(partial, &target).unwrap();
    let digest = ptds_app::canonical::digest("export/1", &manifest).unwrap();
    st.finish_maintenance(m, "PUBLISHED", Some(&digest))
        .unwrap();
    (target, manifest)
}
fn restore(
    scope: HostStorageScope,
    path: &std::path::Path,
    target: &std::path::Path,
    s: &Session,
    ids: &Seq,
    c: &C,
) -> Result<()> {
    let bytes = std::fs::read(path.join("manifest.json")).unwrap();
    let mut a=s.prepare_action("RESTORE",json!({"target":target.to_str().unwrap(),"manifest_sha256":ptds_app::canonical::sha256(&bytes),"scope":"COMPLETE_SPACE","isolated_branch":true}),&mut R,ids,c)?;
    Store::restore(scope, path, target, s, &mut a, c, &|| false)
}
#[test]
fn backup_authoritative_identity_crosscheck_and_inactive_restore() {
    let (mut st, s, ids, c, p) = fixture();
    let grant = start(&mut st, &s, &ids, &c);
    let b = batch(&s, &ids, &c, &grant, 1);
    st.admit_batch(&s, &b, &c).unwrap();
    let r = st.commit_batch(&s, &b, &c, &|| false).unwrap();
    let pending = batch(&s, &ids, &c, &grant, 3);
    st.admit_batch(&s, &pending, &c).unwrap();
    let (path, manifest) = backup(&mut st, &s, &ids, &c, "identity");
    let scope = st.scope().clone();
    for key in [
        "space_id",
        "principal_id",
        "data_revision",
        "history_revision",
        "branch_id",
        "schema",
        "contract",
    ] {
        let mut bad = manifest.clone();
        bad[key] = if ["space_id", "principal_id", "branch_id"].contains(&key) {
            format!("{:032x}", 999999).into()
        } else {
            "999".into()
        };
        std::fs::write(
            path.join("manifest.json"),
            ptds_app::canonical::bytes(&bad).unwrap(),
        )
        .unwrap();
        let target = scope
            .target(
                "spaces",
                &format!("bad-{}-{key}", p.file_name().unwrap().to_str().unwrap()),
            )
            .unwrap();
        assert!(
            restore(scope.clone(), &path, &target, &s, &ids, &c).is_err(),
            "{key}"
        );
        assert!(!target.exists());
    }
    std::fs::write(
        path.join("manifest.json"),
        ptds_app::canonical::bytes(&manifest).unwrap(),
    )
    .unwrap();
    let target = scope
        .target(
            "spaces",
            &format!("restored-{}", p.file_name().unwrap().to_str().unwrap()),
        )
        .unwrap();
    restore(scope.clone(), &path, &target, &s, &ids, &c).unwrap();
    let mut restored = Store::open(scope, &target).unwrap();
    let rs = restored.session(&ids).unwrap();
    assert_eq!(
        restored
            .request_status(&rs, &b.request_id, &c.utc())
            .unwrap()["receipt"],
        r["receipt"]
    );
    assert_eq!(
        restored
            .request_status(&rs, &pending.request_id, &c.utc())
            .unwrap()["state"],
        "INTERRUPTED"
    );
    assert_eq!(
        restored.grant_status(&rs, &grant, &c).unwrap()["state"],
        "INTERRUPTED"
    );
    assert!(control(&mut restored, &rs, &ids, &c, &grant, "2", "GRANT_RESUME").is_err());
    assert_ne!(rs.context().unwrap().branch, s.context().unwrap().branch);
    restored.close().unwrap();
    st.close().unwrap();
}
#[test]
fn audit_admission_threshold_reserves_controls_and_backup() {
    for n in [999903, 999904, 1000000] {
        let (mut st, s, ids, c, p) = fixture();
        let grant = start(&mut st, &s, &ids, &c);
        let conn = rusqlite::Connection::open(p.join("space.sqlite3")).unwrap();
        let original = scalar(&p, "SELECT business_events FROM space");
        conn.execute("UPDATE space SET business_events=?1", [n])
            .unwrap();
        let b = batch(&s, &ids, &c, &grant, 1);
        let admitted = st.admit_batch(&s, &b, &c);
        if n == 999903 {
            assert_eq!(admitted.unwrap()["state"], "PENDING");
            st.commit_batch(&s, &b, &c, &|| false).unwrap();
        } else {
            assert_eq!(admitted.unwrap_err().code, "AUDIT_CAPACITY");
        }
        assert!(st.request_status(&s, &b.request_id, &c.utc()).is_ok());
        // Required control summary uses maintenance capacity, not an unavailable business read.
        assert_eq!(st.grant_status(&s, &grant, &c).unwrap()["state"], "ACTIVE");
        assert_eq!(
            control(&mut st, &s, &ids, &c, &grant, "1", "GRANT_REVOKE").unwrap()["grant_state"],
            "REVOKED"
        );
        backup(&mut st, &s, &ids, &c, "capacity");
        // Restore the injected counter to the exact actual audit set before close/open verification.
        conn.execute("UPDATE space SET business_events=(SELECT count(*) FROM access_event WHERE class='BUSINESS')",[]).unwrap();
        assert!(scalar(&p, "SELECT business_events FROM space") >= original);
        drop(conn);
        st.close().unwrap();
    }
}
#[test]
fn metadata_capacity_failure_has_no_half_batch_and_pending_can_cancel() {
    let (mut st, s, ids, c, p) = fixture();
    let grant = start(&mut st, &s, &ids, &c);
    let b = batch(&s, &ids, &c, &grant, 1);
    st.admit_batch(&s, &b, &c).unwrap();
    let conn = rusqlite::Connection::open(p.join("space.sqlite3")).unwrap();
    conn.execute_batch("CREATE TRIGGER fault_storage BEFORE INSERT ON source BEGIN SELECT RAISE(ABORT,'INJECT_STORAGE_EXHAUSTION'); END").unwrap();
    assert!(st.commit_batch(&s, &b, &c, &|| false).is_err());
    assert_eq!(scalar(&p, "SELECT count(*) FROM source"), 0);
    assert_eq!(scalar(&p, "SELECT count(*) FROM observation"), 0);
    assert_eq!(scalar(&p, "SELECT count(*) FROM batch_receipt"), 0);
    conn.execute_batch("DROP TRIGGER fault_storage").unwrap();
    drop(conn);
    assert_eq!(
        st.request_status(&s, &b.request_id, &c.utc()).unwrap()["state"],
        "FAILED"
    );
    st.close().unwrap();
}
#[test]
fn fault_process_worker() {
    let Ok(stage) = std::env::var("PTDS_C_FAULT_STAGE") else {
        return;
    };
    let path = PathBuf::from(std::env::var("PTDS_C_FAULT_PATH").unwrap());
    let scope = HostStorageScope::synthetic(SyntheticSlice::C).unwrap();
    scope.category(&path, "spaces", true).unwrap();
    let ids = Seq(Cell::new(0));
    let c = C(Cell::new(1));
    let mut st = Store::create(scope, &path, &ids).unwrap();
    let s = st.session(&ids).unwrap();
    let grant = start(&mut st, &s, &ids, &c);
    let b = batch(&s, &ids, &c, &grant, 1);
    if stage != "BEFORE_INTENT" {
        st.admit_batch(&s, &b, &c).unwrap();
    }
    if stage == "AFTER_COMMIT" {
        st.commit_batch(&s, &b, &c, &|| false).unwrap();
    }
    println!("FAULT_ID {}", b.request_id);
    use std::io::Write;
    std::io::stdout().flush().unwrap();
    // Explicit fault termination: bypass Rust destructors; never counted as normal quit.
    std::process::exit(86)
}
#[test]
fn abrupt_process_before_intent_after_intent_and_after_commit() {
    for stage in ["BEFORE_INTENT", "AFTER_INTENT", "AFTER_COMMIT"] {
        let scope = HostStorageScope::synthetic(SyntheticSlice::C).unwrap();
        let path = scope
            .target("spaces", &format!("fault-{}-{}", std::process::id(), stage))
            .unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "fault_process_worker",
                "--nocapture",
                "--test-threads=1",
            ])
            .env_clear()
            .env("PTDS_C_FAULT_STAGE", stage)
            .env("PTDS_C_FAULT_PATH", &path)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(86));
        let text = String::from_utf8(output.stdout).unwrap();
        let id = text
            .lines()
            .find_map(|l| l.split_once("FAULT_ID ").map(|(_, id)| id.to_owned()))
            .unwrap();
        let mut st = Store::open(scope, &path).unwrap();
        let ids = Seq(Cell::new(100));
        let s = st.session(&ids).unwrap();
        let status = st.request_status(&s, &id, "2026-11-11T00:00:00Z").unwrap();
        let expected = match stage {
            "BEFORE_INTENT" => "ABSENT_CONFIRMED",
            "AFTER_INTENT" => "INTERRUPTED",
            _ => "COMMITTED",
        };
        assert_eq!(status["state"], expected);
        assert_eq!(
            scalar(&path, "SELECT count(*) FROM observation"),
            if stage == "AFTER_COMMIT" { 2 } else { 0 }
        );
        assert_eq!(
            scalar(&path, "SELECT count(*) FROM source"),
            if stage == "AFTER_COMMIT" { 2 } else { 0 }
        );
        assert_eq!(
            status,
            st.request_status(&s, &id, "2026-11-11T00:00:00Z").unwrap()
        );
        st.close().unwrap();
    }
}
#[test]
fn csv_and_image_consumers_preserve_formal_receipt_and_original() {
    use ptds_app::{
        canonical, csv_input,
        ingest::{Candidate, ExtractionEvidence, ExtractionToken, FieldMapping},
        source::{Locator, Original, SourceKind},
    };
    let (mut st, mut s, ids, c, p) = fixture();
    let csv = format!(
        "{}\nEXAMPLE.DURATION,EXACT,1500,ms,UNKNOWN,,,,SYNTHETIC,UNASSESSED,,\n",
        csv_input::HEADER.join(",")
    )
    .into_bytes();
    let preview = s.preview(csv.clone(), &ids, &c, &|| false).unwrap();
    let mut save = s.prepare_save(&preview, &mut R, &c).unwrap();
    let receipt = st.save(&s, &mut save, &c, &|| false).unwrap();
    let source = st.source(&s, &receipt.source_id, &c.utc()).unwrap();
    assert_eq!(source.original.unwrap(), csv);
    assert_eq!(source.metadata["source_kind"], "CSV");
    let png: Vec<u8> = PNG_MOCK.to_vec();
    let loc = Locator::ImageRegion {
        page: 0,
        width: 2,
        height: 2,
        rect: [0, 0, 2, 2],
        rotation: 0,
        engine_rect: [0, 0, 2, 2],
        engine_coordinates: "TOP_LEFT_HALF_OPEN_PIXELS".into(),
    };
    let mut row = csv_input::parse(csv, &ptds_app::definitions().unwrap(), &|| false)
        .unwrap()
        .rows[0]
        .clone();
    row.location = loc.clone();
    row.locator_id = String::new();
    row.value_state = "UNRESOLVED".into();
    row.canonical_value = None;
    let tokens = [("m", "工序时长"), ("v", "1500"), ("u", "ms")]
        .into_iter()
        .map(|(id, text)| ExtractionToken {
            id: id.into(),
            text: text.into(),
            confidence: None,
            location: loc.clone(),
        })
        .collect();
    let candidate = Candidate {
        bytes: png.clone(),
        source_kind: SourceKind::ImageOcr,
        origin_kind: "GENERATED_DOCUMENT".into(),
        original: Original {
            original_id: String::new(),
            media_type: "image/png".into(),
            sha256: canonical::sha256(&png),
            byte_length: png.len().to_string(),
            dimensions: Some([2, 2]),
            availability: "AVAILABLE".into(),
        },
        rows: vec![row.clone()],
        base_rows: vec![row],
        locations: vec![loc],
        locator_ids: vec![],
        extraction: Some(ExtractionEvidence {
            extraction_id: String::new(),
            engine: "SYNTHETIC_MOCK_NO_OCR_EXECUTION".into(),
            engine_version: "1".into(),
            runtime_identity: "fixture".into(),
            model_identity: "none".into(),
            config_identity: "fixture".into(),
            mapping_version: "fixture/1".into(),
            raw_output: json!({"synthetic_mock":true}),
            tokens,
            mappings: vec![FieldMapping {
                ordinal: "1".into(),
                value_token: "v".into(),
                unit_token: "u".into(),
                metric_token: "m".into(),
            }],
        }),
        edits: vec![],
        csv_bom: None,
    };
    let image = s.ingest(candidate, &ids, &c).unwrap();
    assert_eq!(
        s.prepare_save(&image, &mut R, &c).err().unwrap().code,
        "UNRESOLVED_SELECTION"
    );
    s.edit(&image, 1, "value", "1500", "synthetic mock review", &c)
        .unwrap();
    let mut save = s.prepare_save(&image, &mut R, &c).unwrap();
    let ir = st.save(&s, &mut save, &c, &|| false).unwrap();
    assert_eq!(
        st.request_status(&s, &ir.request_id, &c.utc()).unwrap()["state"],
        "COMMITTED"
    );
    assert_eq!(
        st.request_status(&s, &receipt.request_id, &c.utc())
            .unwrap()["receipt"],
        canonical::value(&receipt).unwrap()
    );
    let source = st.source(&s, &ir.source_id, &c.utc()).unwrap();
    assert_eq!(source.original.unwrap(), png);
    assert_eq!(source.metadata["source_kind"], "IMAGE_OCR");
    assert_eq!(
        source.metadata["commits"][0]["confirmation"]["candidate"]["edits"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(scalar(&p, "SELECT count(*) FROM observation"), 2);
    st.close().unwrap();
    let st = Store::open(HostStorageScope::synthetic(SyntheticSlice::C).unwrap(), &p).unwrap();
    st.close().unwrap();
}

const PNG_MOCK: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 2, 0,
    0, 0, 253, 212, 154, 115, 0, 0, 0, 14, 73, 68, 65, 84, 120, 156, 99, 248, 15, 6, 12, 16, 0, 0,
    62, 207, 5, 251, 219, 122, 134, 237, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

#[test]
fn package_metadata_warning_is_before_atomic_batch_commit() {
    let (mut st, s, ids, c, p) = fixture();
    let grant = start(&mut st, &s, &ids, &c);
    let b = batch(&s, &ids, &c, &grant, 1);
    st.admit_batch(&s, &b, &c).unwrap();
    let conn = rusqlite::Connection::open(p.join("space.sqlite3")).unwrap();
    let before = scalar(&p, "SELECT metadata_bound FROM space");
    // Derived public accounting boundary; see AUDIT_CAPACITY_PROOF.md.
    let limit = 524573088;
    conn.execute("UPDATE space SET metadata_bound=?1", [limit])
        .unwrap();
    assert_eq!(
        st.commit_batch(&s, &b, &c, &|| false).unwrap_err().code,
        "SPACE_CAPACITY_RESERVED_FOR_EXPORT"
    );
    assert_eq!(scalar(&p, "SELECT count(*) FROM observation"), 0);
    assert_eq!(scalar(&p, "SELECT count(*) FROM source"), 0);
    let delta = scalar(&p, "SELECT metadata_bound FROM space") - limit;
    conn.execute("UPDATE space SET metadata_bound=?1", [before + delta])
        .unwrap();
    drop(conn);
    assert_eq!(
        st.request_status(&s, &b.request_id, &c.utc()).unwrap()["state"],
        "FAILED"
    );
    st.close().unwrap();
}

#[test]
fn event_received_before_grant_and_monotonic_regression_are_rejected() {
    let (mut st, s, ids, c, _) = fixture();
    let grant = start(&mut st, &s, &ids, &c);
    c.0.set(0);
    let old = batch(&s, &ids, &c, &grant, 1);
    c.0.set(2);
    assert_eq!(
        st.admit_batch(&s, &old, &c).unwrap_err().code,
        "RECEIVE_ORDER"
    );
    c.0.set(10);
    st.grant_status(&s, &grant, &c).unwrap();
    c.0.set(9);
    assert_eq!(
        st.grant_status(&s, &grant, &c).unwrap_err().code,
        "GRANT_CLOCK_REGRESSION"
    );
    c.0.set(11);
    assert_eq!(st.grant_status(&s, &grant, &c).unwrap_err().code, "UNKNOWN");
    st.close().unwrap();
}
struct CollisionIds {
    at: Cell<usize>,
    slot: usize,
    id: String,
    other: Seq,
}
impl Ids for CollisionIds {
    fn next(&self) -> Result<String> {
        let n = self.at.get() + 1;
        self.at.set(n);
        if n == self.slot {
            Ok(self.id.clone())
        } else {
            self.other.next()
        }
    }
}
#[test]
fn request_namespace_collision_rejects_all_legacy_producers() {
    let mut outcomes = Vec::new();
    for op in ["SAVE", "RETRACT", "COMPUTE", "EXPORT_JSON", "RESTORE"] {
        let (mut st, mut s, ids, c, p) = fixture();
        let grant = start(&mut st, &s, &ids, &c);
        let b = batch(&s, &ids, &c, &grant, 1);
        st.admit_batch(&s, &b, &c).unwrap();
        st.commit_batch(&s, &b, &c, &|| false).unwrap();
        let collide = CollisionIds {
            at: Cell::new(0),
            slot: if op == "SAVE" { 6 } else { 1 },
            id: b.request_id.clone(),
            other: Seq(Cell::new(50000)),
        };
        let result: Result<()> = match op {
            "SAVE" => {
                let raw = format!(
                    "{}\nEXAMPLE.DURATION,EXACT,1500,ms,UNKNOWN,,,,SYNTHETIC,UNASSESSED,,\n",
                    ptds_app::csv_input::HEADER.join(",")
                )
                .into_bytes();
                let preview = s.preview(raw, &collide, &c, &|| false).unwrap();
                let mut prepared = s.prepare_save(&preview, &mut R, &c).unwrap();
                assert_eq!(prepared.request(), b.request_id);
                st.save(&s, &mut prepared, &c, &|| false).map(|_| ())
            }
            "RETRACT" => {
                let mut a=s.prepare_action("RETRACT",json!({"observation_id":b.events[0].observation_id,"expected_revision":"1"}),&mut R,&collide,&c).unwrap();
                st.amend(&s, &mut a, &c, &|| false).map(|_| ())
            }
            "COMPUTE" => st.capture(&s, None, &collide, &c).map(|_| ()),
            "EXPORT_JSON" => {
                let target = st
                    .scope()
                    .target(
                        "exports",
                        &format!("collision-{}", p.file_name().unwrap().to_str().unwrap()),
                    )
                    .unwrap();
                let mut a=s.prepare_action(op,json!({"scope":"COMPLETE_SPACE","data_revision":st.revision_for_confirmation().unwrap(),"history_revision":st.history_for_confirmation().unwrap(),"target":target.to_str().unwrap()}),&mut R,&collide,&c).unwrap();
                st.begin_maintenance(&s, &mut a, &c).map(|_| ())
            }
            _ => {
                let (path, _) = backup(&mut st, &s, &ids, &c, "collision");
                let target = st
                    .scope()
                    .target(
                        "spaces",
                        &format!(
                            "collision-restore-{}",
                            p.file_name().unwrap().to_str().unwrap()
                        ),
                    )
                    .unwrap();
                let bytes = std::fs::read(path.join("manifest.json")).unwrap();
                let mut a=s.prepare_action("RESTORE",json!({"target":target.to_str().unwrap(),"manifest_sha256":ptds_app::canonical::sha256(&bytes),"scope":"COMPLETE_SPACE","isolated_branch":true}),&mut R,&collide,&c).unwrap();
                let r = Store::restore(st.scope().clone(), &path, &target, &s, &mut a, &c, &|| {
                    false
                });
                if r.is_err() {
                    assert!(!target.exists());
                }
                r
            }
        };
        let code = result.err().map(|e| e.code);
        println!("NAMESPACE {op} {code:?}");
        outcomes.push((op, code));
        drop(st);
    }
    assert!(
        outcomes
            .iter()
            .all(|(_, code)| *code == Some("REQUEST_CONFLICT")),
        "{outcomes:?}"
    );
}

#[test]
fn maintenance_single_owner_and_history_invalidation() {
    let (mut st, s, ids, c, p) = fixture();
    let grant = start(&mut st, &s, &ids, &c);
    let prepare = |st: &Store, label: &str| {
        let target = st
            .scope()
            .target(
                "exports",
                &format!("{label}-{}", p.file_name().unwrap().to_str().unwrap()),
            )
            .unwrap();
        s.prepare_action("EXPORT_JSON",json!({"scope":"COMPLETE_SPACE","data_revision":st.revision_for_confirmation().unwrap(),"history_revision":st.history_for_confirmation().unwrap(),"target":target.to_str().unwrap()}),&mut R,&ids,&c).unwrap()
    };
    let mut first = prepare(&st, "pending");
    let m = st.begin_maintenance(&s, &mut first, &c).unwrap();
    assert!(st.maintenance_metadata(&m).is_ok());
    let mut second = prepare(&st, "second");
    assert_eq!(
        st.begin_maintenance(&s, &mut second, &c)
            .err()
            .unwrap()
            .code,
        "BUSY"
    );
    // Read-only audit does not mutate the history snapshot; a grant control does.
    assert_eq!(
        st.request_status(&s, m.id(), &c.utc()).unwrap()["state"],
        "PENDING"
    );
    assert!(st.maintenance_metadata(&m).is_ok());
    let current = st.grant_status(&s, &grant, &c).unwrap();
    let mut a = s
        .prepare_action(
            "GRANT_PAUSE",
            json!({"grant_id":grant,"expected_revision":current["revision"]}),
            &mut R,
            &ids,
            &c,
        )
        .unwrap();
    st.control_grant(&s, &mut a, &c).unwrap();
    assert_eq!(
        st.maintenance_metadata(&m).unwrap_err().code,
        "MAINTENANCE_INVALIDATED"
    );
    let request = m.id().to_owned();
    st.finish_maintenance(m, "INTERRUPTED", None).unwrap();
    assert_eq!(
        st.request_status(&s, &request, &c.utc()).unwrap()["state"],
        "INTERRUPTED"
    );
    st.close().unwrap();
}
#[test]
fn namespace_corruption_releases_no_status() {
    let (mut st, s, ids, c, p) = fixture();
    let grant = start(&mut st, &s, &ids, &c);
    let b = batch(&s, &ids, &c, &grant, 1);
    st.admit_batch(&s, &b, &c).unwrap();
    st.commit_batch(&s, &b, &c, &|| false).unwrap();
    let conn = rusqlite::Connection::open(p.join("space.sqlite3")).unwrap();
    conn.execute(
        "INSERT INTO job VALUES(?1,'COMPUTE','PENDING','{}',0,'{}',1)",
        [&b.request_id],
    )
    .unwrap();
    drop(conn);
    assert_eq!(
        st.request_status(&s, &b.request_id, &c.utc())
            .unwrap_err()
            .code,
        "REQUEST_NAMESPACE_CORRUPT"
    );
    drop(st);
}

#[test]
fn duplicate_event_redelivery_rejects_other_request_owners() {
    let mut outcomes = Vec::new();
    for owner in [
        "GRANT_START",
        "GRANT_PAUSE",
        "SAVE",
        "COMPUTE",
        "EXPORT_JSON",
    ] {
        let (mut st, mut s, ids, c, p) = fixture();
        let grant = start(&mut st, &s, &ids, &c);
        let b = batch(&s, &ids, &c, &grant, 1);
        st.admit_batch(&s, &b, &c).unwrap();
        st.commit_batch(&s, &b, &c, &|| false).unwrap();
        let mut maintenance = None;
        let occupied = match owner {
            "GRANT_START" => grant.clone(),
            "GRANT_PAUSE" => {
                control(&mut st, &s, &ids, &c, &grant, "1", "GRANT_PAUSE").unwrap()["request_id"]
                    .as_str()
                    .unwrap()
                    .to_string()
            }
            "SAVE" => {
                let raw = format!(
                    "{}\nEXAMPLE.DURATION,EXACT,1500,ms,UNKNOWN,,,,SYNTHETIC,UNASSESSED,,\n",
                    ptds_app::csv_input::HEADER.join(",")
                )
                .into_bytes();
                let preview = s.preview(raw, &ids, &c, &|| false).unwrap();
                let mut prepared = s.prepare_save(&preview, &mut R, &c).unwrap();
                st.save(&s, &mut prepared, &c, &|| false)
                    .unwrap()
                    .request_id
            }
            "COMPUTE" => st.capture(&s, None, &ids, &c).unwrap().job_id,
            _ => {
                let target = st
                    .scope()
                    .target(
                        "exports",
                        &format!("audit-ns-{}", p.file_name().unwrap().to_str().unwrap()),
                    )
                    .unwrap();
                let mut a=s.prepare_action("EXPORT_JSON",json!({"scope":"COMPLETE_SPACE","data_revision":st.revision_for_confirmation().unwrap(),"history_revision":st.history_for_confirmation().unwrap(),"target":target.to_str().unwrap()}),&mut R,&ids,&c).unwrap();
                let m = st.begin_maintenance(&s, &mut a, &c).unwrap();
                let rid = m.id().to_owned();
                maintenance = Some(m);
                rid
            }
        };
        let before = scalar(&p, "SELECT count(*) FROM observation");
        let source_before = scalar(&p, "SELECT count(*) FROM source");
        let intent_before = scalar(&p, "SELECT count(*) FROM batch_intent");
        let owned_before = st.request_status(&s, &occupied, &c.utc()).unwrap();
        let original = st.request_status(&s, &b.request_id, &c.utc()).unwrap();
        let mut retry = b.clone();
        retry.request_id = occupied.clone();
        let got = st.admit_batch(&s, &retry, &c);
        let actual_request = st.request_status(&s, &occupied, &c.utc()).unwrap();
        assert_eq!(actual_request, owned_before);
        assert_eq!(
            st.request_status(&s, &b.request_id, &c.utc()).unwrap(),
            original
        );
        assert_eq!(scalar(&p, "SELECT count(*) FROM source"), source_before);
        assert_eq!(
            scalar(&p, "SELECT count(*) FROM batch_intent"),
            intent_before
        );
        let row = json!({"owner":owner,"supplied_request_id":occupied,"returned":match &got {Ok(v)=>v.clone(),Err(e)=>json!({"error":e.code})},"authoritative_query":actual_request,"observation_count_unchanged":before==scalar(&p,"SELECT count(*) FROM observation"),"expected":"REQUEST_CONFLICT","safe":got.as_ref().err().is_some_and(|e|e.code=="REQUEST_CONFLICT")});
        println!("NAMESPACE_MATRIX {}", row);
        outcomes.push(row);
        if let Some(m) = maintenance {
            st.finish_maintenance(m, "INTERRUPTED", None).unwrap();
        }
        st.close().unwrap();
    }
    assert!(
        outcomes.iter().all(|r| r["safe"] == true),
        "existing cross-kind requests must not be silently redirected to a different committed batch"
    );
}

#[test]
fn duplicate_event_redelivery_preserves_retry_conflict_and_audit_boundaries() {
    let (mut st, s, ids, c, p) = fixture();
    let grant = start(&mut st, &s, &ids, &c);
    let b = batch(&s, &ids, &c, &grant, 1);
    st.admit_batch(&s, &b, &c).unwrap();
    let original = st.commit_batch(&s, &b, &c, &|| false).unwrap()["receipt"].clone();
    // Equal values have different event/source identities and remain independent.
    let fresh = batch(&s, &ids, &c, &grant, 3);
    st.admit_batch(&s, &fresh, &c).unwrap();
    st.commit_batch(&s, &fresh, &c, &|| false).unwrap();
    assert_eq!(scalar(&p, "SELECT count(*) FROM observation"), 4);
    let mut duplicate = b.clone();
    duplicate.request_id = ids.next().unwrap();
    assert_eq!(
        st.admit_batch(&s, &duplicate, &c).unwrap()["receipt"],
        original
    );
    assert_eq!(
        st.request_status(&s, &duplicate.request_id, &c.utc())
            .unwrap()["state"],
        "ABSENT_CONFIRMED"
    );
    // An occupied batch request is also rejected when its digest is different.
    duplicate.request_id = fresh.request_id.clone();
    assert_eq!(
        st.admit_batch(&s, &duplicate, &c).unwrap_err().code,
        "REQUEST_CONFLICT"
    );
    duplicate.request_id = ids.next().unwrap();
    let mut mixed = duplicate.clone();
    mixed.events[1] = batch(&s, &ids, &c, &grant, 5).events[0].clone();
    assert_eq!(
        st.admit_batch(&s, &mixed, &c).unwrap_err().code,
        "DUPLICATE_EVENT_QUERY_ORIGINAL_BATCH"
    );
    let mut changed = duplicate.clone();
    changed.events[0].observation_id = ids.next().unwrap();
    assert_eq!(
        st.admit_batch(&s, &changed, &c).unwrap_err().code,
        "EVENT_CONFLICT"
    );
    control(&mut st, &s, &ids, &c, &grant, "1", "GRANT_REVOKE").unwrap();
    assert_eq!(st.admit_batch(&s, &b, &c).unwrap()["receipt"], original);
    assert_eq!(
        st.admit_batch(&s, &duplicate, &c).unwrap()["receipt"],
        original
    );
    // Both successful early-return paths still require a durable read audit.
    let conn = rusqlite::Connection::open(p.join("space.sqlite3")).unwrap();
    conn.execute_batch("CREATE TRIGGER fail_read BEFORE INSERT ON access_event BEGIN SELECT RAISE(ABORT,'FAULT_READ'); END;").unwrap();
    for retry in [&b, &duplicate] {
        assert_eq!(
            st.admit_batch(&s, retry, &c).unwrap_err().code,
            "AUDIT_UNAVAILABLE"
        );
    }
    conn.execute_batch("DROP TRIGGER fail_read").unwrap();
    drop(conn);
    assert_eq!(
        st.admit_batch(&s, &duplicate, &c).unwrap()["receipt"],
        original
    );
    assert_eq!(scalar(&p, "SELECT count(*) FROM observation"), 4);
    assert_eq!(scalar(&p, "SELECT count(*) FROM source"), 4);
    assert_eq!(scalar(&p, "SELECT count(*) FROM batch_intent"), 2);
    st.close().unwrap();
}
