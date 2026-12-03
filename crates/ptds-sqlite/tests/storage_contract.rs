use super::*;
use ptds_app::{
    access::Action,
    commands::{PreparedSave, Session},
    ports::{Clock, Ids, Review, ReviewKind},
};
use std::{
    cell::Cell,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(1);
struct TestIds;
impl Ids for TestIds {
    fn next(&self) -> Result<String> {
        Ok(format!("{:032x}", NEXT.fetch_add(1, Ordering::SeqCst)))
    }
}
struct TestClock(Cell<u64>);
impl Clock for TestClock {
    fn millis(&self) -> u64 {
        self.0.get()
    }
    fn utc(&self) -> String {
        "2026-11-11T00:00:00Z".into()
    }
}
struct Engineering;
impl Review for Engineering {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Ok(ReviewKind::Engineering)
    }
}
fn root() -> PathBuf {
    PathBuf::from(recovery::RUN_ROOT)
        .join("spaces")
        .join(format!(
            "test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ))
}
fn setup() -> (Store, Session, TestClock) {
    let mut store = Store::create(&root(), &TestIds).unwrap();
    let session = store.session(&TestIds).unwrap();
    (store, session, TestClock(Cell::new(0)))
}
fn prepared(s: &mut Session, c: &TestClock) -> PreparedSave {
    let id = s
        .preview(
            include_bytes!("../../../tests/fixtures/r01/valid-duration.csv").to_vec(),
            &TestIds,
            c,
            &|| false,
        )
        .unwrap();
    s.prepare_save(&id, &mut Engineering, c).unwrap()
}
fn action(s: &Session, c: &TestClock, operation: &str, payload: serde_json::Value) -> Action {
    s.prepare_action(operation, payload, &mut Engineering, &TestIds, c)
        .unwrap()
}
#[test]
fn version_pragmas_and_round_trip() {
    let (mut db, mut s, c) = setup();
    assert_eq!(db.runtime_identity().unwrap().0, "3.54.1");
    let mut save = prepared(&mut s, &c);
    let receipt = db.save(&s, &mut save, &c, &|| false).unwrap();
    assert_eq!(receipt.status, "COMMITTED");
    let source = db.source(&s, &receipt.source_id, &c.utc()).unwrap();
    assert_eq!(
        source.original.unwrap(),
        include_bytes!("../../../tests/fixtures/r01/valid-duration.csv")
    );
    let root = db.root.clone();
    db.close().unwrap();
    let mut db = Store::open(&root).unwrap();
    let new = db.session(&TestIds).unwrap();
    assert_eq!(
        db.receipt(&new, &receipt.request_id, &c.utc()).unwrap(),
        Some(receipt)
    );
    assert_eq!(
        db.page(&s, 0, &c.utc()).unwrap_err().code,
        "SESSION_GENERATION"
    );
}
#[test]
fn same_request_and_same_content_are_different_dimensions() {
    let (mut db, mut s, c) = setup();
    let mut a = prepared(&mut s, &c);
    let ra = db.save(&s, &mut a, &c, &|| false).unwrap();
    c.0.set(61_000);
    assert_eq!(db.save(&s, &mut a, &c, &|| false).unwrap(), ra);
    let mut b = prepared(&mut s, &c);
    let rb = db.save(&s, &mut b, &c, &|| false).unwrap();
    assert_ne!(ra.source_id, rb.source_id);
    assert_ne!(ra.observations, rb.observations);
    let count: i64 = db
        .conn
        .query_row("SELECT count(*) FROM source", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 2);
}
#[test]
fn no_confirmation_no_fact_and_no_reuse_after_new_session() {
    let (mut db, mut s, c) = setup();
    let mut p = prepared(&mut s, &c);
    let (sid, pid) = db.identity();
    let new = Session::new(sid.into(), pid.into(), 1, &TestIds).unwrap();
    assert!(db.save(&new, &mut p, &c, &|| false).is_err());
    c.0.set(60_000);
    assert_eq!(
        db.save(&s, &mut p, &c, &|| false).unwrap_err().code,
        "CONFIRMATION_EXPIRED"
    );
    assert!(db.page(&s, 0, &c.utc()).unwrap().is_empty());
}
#[test]
fn rollback_has_no_half_package_when_insert_or_audit_fails() {
    for failing_table in ["observation", "access_event", "receipt"] {
        let (mut db, mut s, c) = setup();
        db.conn.execute_batch(&format!("CREATE TRIGGER test_fail BEFORE INSERT ON {failing_table} BEGIN SELECT RAISE(ABORT,'INJECTED'); END;")).unwrap();
        let mut p = prepared(&mut s, &c);
        assert!(db.save(&s, &mut p, &c, &|| false).is_err());
        for table in [
            "source",
            "observation",
            "confirmation",
            "receipt",
            "access_event",
        ] {
            let n: i64 = db
                .conn
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(
                n,
                if table == "access_event" && failing_table != "access_event" {
                    1
                } else {
                    0
                },
                "{table}"
            );
        }
        assert_eq!(revision(&db.conn).unwrap(), 0);
    }
}
#[test]
fn full_disk_transaction_is_not_committed() {
    let (mut db, mut s, c) = setup();
    db.conn
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    let pages: i64 = db
        .conn
        .pragma_query_value(None, "page_count", |r| r.get(0))
        .unwrap();
    db.conn
        .pragma_update(None, "max_page_count", pages)
        .unwrap();
    let header = ptds_app::csv_input::HEADER.join(",");
    let rows = (0..1000)
        .map(|_| "EXAMPLE.DURATION,EXACT,1500,ms,UNKNOWN,,,,SYNTHETIC,UNASSESSED,,\n")
        .collect::<String>();
    let id = s
        .preview(
            format!("{header}\n{rows}").into_bytes(),
            &TestIds,
            &c,
            &|| false,
        )
        .unwrap();
    let mut p = s.prepare_save(&id, &mut Engineering, &c).unwrap();
    assert!(matches!(
        db.save(&s, &mut p, &c, &|| false).unwrap_err().code,
        "STORAGE_FULL" | "UNKNOWN"
    ));
    assert_eq!(
        db.conn
            .query_row("SELECT count(*) FROM receipt", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        db.conn
            .query_row("SELECT count(*) FROM source", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
}
#[test]
fn audit_failure_releases_no_page_source_receipt_or_worker_input() {
    let (mut db, mut s, c) = setup();
    let mut p = prepared(&mut s, &c);
    let r = db.save(&s, &mut p, &c, &|| false).unwrap();
    db.conn.execute_batch("CREATE TRIGGER audit_fail BEFORE INSERT ON access_event BEGIN SELECT RAISE(ABORT,'INJECTED'); END;").unwrap();
    assert_eq!(
        db.page(&s, 0, &c.utc()).unwrap_err().code,
        "AUDIT_UNAVAILABLE"
    );
    assert_eq!(
        db.source(&s, &r.source_id, &c.utc()).unwrap_err().code,
        "AUDIT_UNAVAILABLE"
    );
    assert_eq!(
        db.receipt(&s, &r.request_id, &c.utc()).unwrap_err().code,
        "AUDIT_UNAVAILABLE"
    );
    assert_eq!(
        db.capture(&s, None, &TestIds, &c).unwrap_err().code,
        "AUDIT_UNAVAILABLE"
    );
}
#[test]
fn calculation_is_outside_transaction_and_new_source_invalidates_selection() {
    let (mut db, mut s, c) = setup();
    let mut a = prepared(&mut s, &c);
    db.save(&s, &mut a, &c, &|| false).unwrap();
    let snap = db.capture(&s, None, &TestIds, &c).unwrap();
    assert!(db.conn.is_autocommit());
    let run = ptds_app::compute::calculate(&snap, &|| false).unwrap();
    let mut b = prepared(&mut s, &c);
    db.save(&s, &mut b, &c, &|| false).unwrap();
    assert_eq!(
        db.publish(&s, &snap, run, &|| false).unwrap().status,
        "STALE"
    );
    assert!(db.current(&s, &c.utc()).unwrap().is_none());
    let snap = db.capture(&s, None, &TestIds, &c).unwrap();
    let run = ptds_app::compute::calculate(&snap, &|| false).unwrap();
    assert_eq!(run.results[0]["status"], "CONFLICT");
    assert_eq!(
        db.publish(&s, &snap, run, &|| false).unwrap().status,
        "PUBLISHED"
    );
}
#[test]
fn correction_retraction_history_and_epoch_revocation() {
    let (mut db, mut s, c) = setup();
    let mut a = prepared(&mut s, &c);
    let r = db.save(&s, &mut a, &c, &|| false).unwrap();
    let id = &r.observations[0].observation_id;
    let mut retract = action(
        &s,
        &c,
        "RETRACT",
        serde_json::json!({"observation_id":id,"expected_revision":"1"}),
    );
    let r2 = db.amend(&s, &mut retract, &c, &|| false).unwrap();
    assert_eq!(r2.observations[0].revision, "2");
    let rows = db.page(&s, 0, &c.utc()).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].row, rows[1].row);
    assert_eq!(rows[1].status, "RETRACTED");
    let mut old = action(
        &s,
        &c,
        "RETRACT",
        serde_json::json!({"observation_id":id,"expected_revision":"1"}),
    );
    assert_eq!(
        db.amend(&s, &mut old, &c, &|| false).unwrap_err().code,
        "VERSION_CONFLICT"
    );
    db.revoke(&mut s, &c.utc()).unwrap();
    assert_eq!(
        db.page(&s, 0, &c.utc()).unwrap_err().code,
        "SESSION_REVOKED"
    );
}
#[test]
fn warning_and_full_business_capacity_preserve_atomic_maintenance() {
    for used in [999_967, 999_968, 1_000_000] {
        let (mut db, mut s, c) = setup();
        db.conn
            .execute("UPDATE space SET business_events=?1", [used])
            .unwrap();
        let mut p = prepared(&mut s, &c);
        let result = db.save(&s, &mut p, &c, &|| false);
        assert_eq!(result.is_ok(), used == 999_967);
        let mut a = action(
            &s,
            &c,
            "EXPORT_JSON",
            serde_json::json!({"target":"opaque-test-target","scope":"COMPLETE_SPACE","data_revision":db.revision_for_confirmation().unwrap()}),
        );
        let m = db.begin_maintenance(&s, &mut a, &c).unwrap();
        assert!(db.maintenance_metadata(&m).is_ok());
        let mut b = action(
            &s,
            &c,
            "EXPORT_JSON",
            serde_json::json!({"target":"other-target","scope":"COMPLETE_SPACE","data_revision":db.revision_for_confirmation().unwrap()}),
        );
        assert!(matches!(db.begin_maintenance(&s,&mut b,&c),Err(e) if e.code=="BUSY"));
        assert_eq!(
            db.conn
                .query_row(
                    "SELECT count(*) FROM access_event WHERE class='MAINTENANCE'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            1
        );
        db.finish_maintenance(m, "FAILED").unwrap();
    }
}
#[test]
fn lease_is_real_and_unknown_schema_is_not_modified() {
    let (db, _, _) = setup();
    let root = db.root.clone();
    assert!(matches!(Store::open(&root),Err(e) if e.code=="SPACE_BUSY"));
    db.close().unwrap();
    let p = root.join("space.sqlite3");
    let c = Connection::open(&p).unwrap();
    c.pragma_update(None, "user_version", 999).unwrap();
    c.close().unwrap();
    let before = std::fs::read(&p).unwrap();
    assert!(matches!(Store::open(&root),Err(e) if e.code=="UNSUPPORTED_SCHEMA"));
    assert_eq!(std::fs::read(p).unwrap(), before);
}
#[test]
fn interrupted_job_never_automatically_computes() {
    let (mut db, mut s, c) = setup();
    let mut a = prepared(&mut s, &c);
    db.save(&s, &mut a, &c, &|| false).unwrap();
    let snap = db.capture(&s, None, &TestIds, &c).unwrap();
    let root = db.root.clone();
    drop(db);
    let db = Store::open(&root).unwrap();
    assert_eq!(
        db.conn
            .query_row(
                "SELECT state FROM job WHERE job_id=?1",
                [snap.job_id],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        "INTERRUPTED"
    );
    assert_eq!(
        db.conn
            .query_row("SELECT count(*) FROM calculation", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}
#[test]
fn process_child() {
    let Ok(scenario) = std::env::var("PTDS_TEST_SCENARIO") else {
        return;
    };
    let path = PathBuf::from(std::env::var("PTDS_TEST_ROOT").unwrap());
    assert!(path.starts_with(recovery::RUN_ROOT));
    let mut db = Store::create(&path, &TestIds).unwrap();
    let mut s = db.session(&TestIds).unwrap();
    let c = TestClock(Cell::new(0));
    let mut p = prepared(&mut s, &c);
    use std::io::Write;
    println!("REQUEST {}", p.request());
    std::io::stdout().flush().unwrap();
    let calls = Cell::new(0);
    db.save(&s, &mut p, &c, &|| {
        calls.set(calls.get() + 1);
        if scenario == "PRECOMMIT" && calls.get() == 2 {
            std::process::exit(70)
        }
        false
    })
    .unwrap();
    if scenario == "POSTCOMMIT" {
        std::process::exit(71)
    }
    panic!("invalid scenario");
}
#[test]
fn new_process_precommit_crash_and_postcommit_lost_response() {
    for (scenario, code, exists) in [("PRECOMMIT", 70, false), ("POSTCOMMIT", 71, true)] {
        let path = root();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "storage_contract::process_child", "--nocapture"])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("PTDS_TEST_SCENARIO", scenario)
            .env("PTDS_TEST_ROOT", &path)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code));
        let stdout = String::from_utf8(output.stdout).unwrap();
        let request = stdout
            .lines()
            .find_map(|l| l.strip_prefix("REQUEST "))
            .unwrap();
        let mut db = Store::open(&path).unwrap();
        let s = db.session(&TestIds).unwrap();
        let r = db.receipt(&s, request, "2026-11-11T00:00:00Z").unwrap();
        assert_eq!(r.is_some(), exists);
        let n: i64 = db
            .conn
            .query_row("SELECT count(*) FROM source", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, if exists { 1 } else { 0 });
        if let Some(ref r) = r {
            assert_eq!(r.status, "COMMITTED");
            assert_eq!(
                db.receipt(&s, request, "2026-11-11T00:00:00Z")
                    .unwrap()
                    .as_ref(),
                Some(r)
            );
        }
        println!("PROCESS_EVIDENCE scenario={scenario} exit={code} recovered_receipt={exists}");
        db.close().unwrap();
    }
}
#[test]
fn busy_is_bounded_and_rollback_keeps_receipt_absent() {
    let (mut db, mut s, c) = setup();
    let external = Connection::open(db.root.join("space.sqlite3")).unwrap();
    external.execute_batch("BEGIN IMMEDIATE").unwrap();
    let mut p = prepared(&mut s, &c);
    let started = std::time::Instant::now();
    assert_eq!(db.save(&s, &mut p, &c, &|| false).unwrap_err().code, "BUSY");
    assert!(started.elapsed() < std::time::Duration::from_millis(600));
    external.execute_batch("ROLLBACK").unwrap();
    assert!(db.receipt(&s, p.request(), &c.utc()).unwrap().is_none());
}
#[test]
fn correction_uses_new_source_and_same_observation_identity() {
    let (mut db, mut s, c) = setup();
    let mut p = prepared(&mut s, &c);
    let original = db.save(&s, &mut p, &c, &|| false).unwrap();
    let id = &original.observations[0].observation_id;
    let replacement = String::from_utf8(
        include_bytes!("../../../tests/fixtures/r01/valid-duration.csv").to_vec(),
    )
    .unwrap()
    .replace("1500", "2000");
    let mut a = action(
        &s,
        &c,
        "CORRECT",
        serde_json::json!({"observation_id":id,"expected_revision":"1","replacement_csv":replacement}),
    );
    let corrected = db.amend(&s, &mut a, &c, &|| false).unwrap();
    assert_eq!(corrected.observations[0].observation_id, *id);
    assert_ne!(corrected.source_id, original.source_id);
    let rows = db.page(&s, 0, &c.utc()).unwrap();
    assert_eq!(rows[0].row.value, "1500");
    assert_eq!(rows[1].row.value, "2000");
    assert_eq!(rows[1].previous_revision.as_deref(), Some("1"));
    assert_eq!(
        db.source(&s, &corrected.source_id, &c.utc())
            .unwrap()
            .metadata["source_kind"],
        "MANUAL_CORRECTION"
    );
}
#[test]
fn raw_corruption_is_distinct_from_declared_unavailability() {
    for corrupt in [false, true] {
        let (mut db, mut s, c) = setup();
        let mut p = prepared(&mut s, &c);
        let receipt = db.save(&s, &mut p, &c, &|| false).unwrap();
        db.conn
            .execute_batch("DROP TRIGGER immutable_source_UPDATE")
            .unwrap();
        if corrupt {
            db.conn
                .execute("UPDATE source SET original=zeroblob(byte_length)", [])
                .unwrap();
            assert_eq!(
                db.source(&s, &receipt.source_id, &c.utc())
                    .unwrap_err()
                    .code,
                "SOURCE_INTEGRITY_ERROR"
            );
        } else {
            db.conn
                .execute(
                    "UPDATE source SET original=NULL,availability='UNAVAILABLE'",
                    [],
                )
                .unwrap();
            assert!(
                db.source(&s, &receipt.source_id, &c.utc())
                    .unwrap()
                    .original
                    .is_none()
            );
        }
    }
}
#[test]
fn no_fact_layer_bypass_and_append_only_constraints() {
    let (mut db, mut s, c) = setup();
    let mut p = prepared(&mut s, &c);
    db.save(&s, &mut p, &c, &|| false).unwrap();
    assert!(
        db.conn
            .execute("UPDATE observation SET layer='EXPLANATION'", [])
            .is_err()
    );
    assert!(db.conn.execute("DELETE FROM source", []).is_err());
    assert!(db.conn.execute("INSERT INTO observation SELECT observation_id||'x',revision,source_id,record_ordinal,status,previous_revision,recorded_at,row_json,'CANDIDATE' FROM observation",[]).is_err());
}
#[test]
fn maintenance_interrupt_recovery_requires_fresh_confirmation_and_audit() {
    let (mut db, s, c) = setup();
    db.conn
        .execute("UPDATE space SET business_events=1000000", [])
        .unwrap();
    let mut a = action(
        &s,
        &c,
        "EXPORT_JSON",
        serde_json::json!({"target":"one","scope":"COMPLETE_SPACE","data_revision":db.revision_for_confirmation().unwrap()}),
    );
    let m = db.begin_maintenance(&s, &mut a, &c).unwrap();
    let path = db.root.clone();
    drop(db);
    let mut db = Store::open(&path).unwrap();
    assert!(db.check_maintenance(&m).is_err());
    let new = db.session(&TestIds).unwrap();
    assert!(db.begin_maintenance(&new, &mut a, &c).is_err());
    let mut fresh = action(
        &new,
        &c,
        "EXPORT_JSON",
        serde_json::json!({"target":"two","scope":"COMPLETE_SPACE","data_revision":db.revision_for_confirmation().unwrap()}),
    );
    let m = db.begin_maintenance(&new, &mut fresh, &c).unwrap();
    assert_eq!(
        db.conn
            .query_row("SELECT count(*) FROM access_event", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        2
    );
    db.finish_maintenance(m, "FAILED").unwrap();
}
#[test]
fn real_audit_storage_full_releases_nothing() {
    let (mut db, mut s, c) = setup();
    let mut p = prepared(&mut s, &c);
    db.save(&s, &mut p, &c, &|| false).unwrap();
    db.conn
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
        .unwrap();
    let pages: i64 = db
        .conn
        .pragma_query_value(None, "page_count", |r| r.get(0))
        .unwrap();
    db.conn
        .pragma_update(None, "max_page_count", pages + 1)
        .unwrap();
    let mut full = false;
    for _ in 0..500 {
        let r=db.conn.execute("INSERT INTO access_event(class,actor,session,operation,scope,channel,epoch,snapshot,decision,recorded_at) VALUES('MAINTENANCE','test','test','TEST',?1,'TEST',1,1,'DENIED','2026-11-11T00:00:00Z')",["X".repeat(2048)]);
        if let Err(e) = r {
            assert_eq!(e.sqlite_error_code(), Some(rusqlite::ErrorCode::DiskFull));
            full = true;
            break;
        }
    }
    assert!(full);
    let cxt = s.context().unwrap();
    let mut small_full = false;
    for _ in 0..500 {
        let r=db.conn.execute("INSERT INTO access_event(class,actor,session,operation,scope,channel,epoch,snapshot,decision,recorded_at) VALUES('BUSINESS',?1,?2,'PAGE','ALL_VERSIONS:0:200','LOCAL_TTY',1,1,'RELEASE_INTENT','2026-11-11T00:00:00Z')",params![cxt.principal,cxt.session]);
        if let Err(e) = r {
            assert_eq!(e.sqlite_error_code(), Some(rusqlite::ErrorCode::DiskFull));
            small_full = true;
            break;
        }
    }
    assert!(small_full);
    assert!(db.page(&s, 0, &c.utc()).is_err());
    let mut a = action(
        &s,
        &c,
        "EXPORT_JSON",
        serde_json::json!({"scope":"COMPLETE_SPACE","data_revision":db.revision_for_confirmation().unwrap(),"target":"test"}),
    );
    assert!(db.begin_maintenance(&s, &mut a, &c).is_err());
}
#[test]
fn maintenance_blocks_business_and_revocation_blocks_release() {
    let (mut db, mut s, c) = setup();
    let mut p = prepared(&mut s, &c);
    let mut a = action(
        &s,
        &c,
        "EXPORT_JSON",
        serde_json::json!({"scope":"COMPLETE_SPACE","data_revision":db.revision_for_confirmation().unwrap(),"target":"test"}),
    );
    let m = db.begin_maintenance(&s, &mut a, &c).unwrap();
    assert_eq!(db.save(&s, &mut p, &c, &|| false).unwrap_err().code, "BUSY");
    db.revoke(&mut s, &c.utc()).unwrap();
    assert!(db.maintenance_metadata(&m).is_err());
}
#[test]
fn physical_lock_replacement_and_database_hardlink_are_rejected() {
    let (mut db, mut s, c) = setup();
    let mut p = prepared(&mut s, &c);
    let lock = db.root.join("host.lock");
    std::fs::rename(&lock, db.root.join("test-old-lock")).unwrap();
    std::fs::File::create(&lock).unwrap();
    assert_eq!(
        db.save(&s, &mut p, &c, &|| false).unwrap_err().code,
        "SPACE_IDENTITY_CHANGED"
    );
    let (db, _, _) = setup();
    let root = db.root.clone();
    db.close().unwrap();
    std::fs::hard_link(root.join("space.sqlite3"), root.join("test-hardlink")).unwrap();
    assert!(matches!(Store::open(&root),Err(e) if e.code=="PATH_NOT_ADMITTED"));
}
#[test]
fn missing_open_and_symlink_alias_never_create_or_bypass() {
    let absent = root();
    assert!(Store::open(&absent).is_err());
    assert!(!absent.exists());
    let (db, _, _) = setup();
    let alias = root();
    std::os::unix::fs::symlink(&db.root, &alias).unwrap();
    assert!(matches!(Store::open(&alias),Err(e) if e.code=="PATH_NOT_ADMITTED"));
}
#[test]
fn full_bound_receipts_and_runs_are_paged_without_loss() {
    let (mut db, mut s, c) = setup();
    let mut csv = ptds_app::csv_input::HEADER.join(",") + "\n";
    for i in 0..10000 {
        csv.push_str(&format!("EXAMPLE.DURATION,EXACT,1500,ms,INSTANT,2026-01-01T{:02}:{:02}:{:02}Z,,,SYNTHETIC,UNASSESSED,,\n",i/3600,i/60%60,i%60));
    }
    let raw = csv.into_bytes();
    let id = s.preview(raw, &TestIds, &c, &|| false).unwrap();
    let mut p = s.prepare_save(&id, &mut Engineering, &c).unwrap();
    db.save(&s, &mut p, &c, &|| false).unwrap();
    let snap = db.capture(&s, None, &TestIds, &c).unwrap();
    let run = ptds_app::compute::calculate(&snap, &|| false).unwrap();
    db.publish(&s, &snap, run, &|| false).unwrap();
    let mut a = action(
        &s,
        &c,
        "EXPORT_JSON",
        serde_json::json!({"scope":"COMPLETE_SPACE","data_revision":db.revision_for_confirmation().unwrap(),"target":"test"}),
    );
    let m = db.begin_maintenance(&s, &mut a, &c).unwrap();
    let headers = db.maintenance_page(&m, "run_headers", 0).unwrap();
    assert_eq!(headers.len(), 1);
    let table = format!("run_results:{}", headers[0]["job_id"].as_str().unwrap());
    let mut count = 0;
    loop {
        let page = db.maintenance_page(&m, &table, count).unwrap();
        if page.is_empty() {
            break;
        }
        assert!(
            canonical::bytes(&serde_json::Value::Array(page.clone()))
                .unwrap()
                .len()
                <= 1_048_576
        );
        count += page.len() as u64;
    }
    assert_eq!(count, 10000);
    db.finish_maintenance(m, "FAILED").unwrap();
}
#[test]
fn unknown_schema_keeps_live_wal_bytes_unchanged() {
    let (db, _, _) = setup();
    let root = db.root.clone();
    db.close().unwrap();
    let c = Connection::open(root.join("space.sqlite3")).unwrap();
    c.execute_batch("PRAGMA journal_mode=WAL;PRAGMA wal_autocheckpoint=0;PRAGMA user_version=999;")
        .unwrap();
    let db_before = std::fs::read(root.join("space.sqlite3")).unwrap();
    let wal_before = std::fs::read(root.join("space.sqlite3-wal")).unwrap();
    assert!(matches!(Store::open(&root),Err(e)if e.code=="UNSUPPORTED_SCHEMA"));
    assert_eq!(
        std::fs::read(root.join("space.sqlite3")).unwrap(),
        db_before
    );
    assert_eq!(
        std::fs::read(root.join("space.sqlite3-wal")).unwrap(),
        wal_before
    );
}
#[test]
fn stale_confirmation_scope_and_sqlite_logs_have_no_sentinel() {
    let (mut db, mut s, c) = setup();
    let raw = String::from_utf8(
        include_bytes!("../../../tests/fixtures/r01/valid-duration.csv").to_vec(),
    )
    .unwrap()
    .replace("fixture", "TOKEN_SENTINEL_923827");
    let id = s
        .preview(raw.clone().into_bytes(), &TestIds, &c, &|| false)
        .unwrap();
    let mut p = s.prepare_save(&id, &mut Engineering, &c).unwrap();
    let mut old = action(
        &s,
        &c,
        "EXPORT_JSON",
        serde_json::json!({"target":"test","scope":"COMPLETE_SPACE","data_revision":"0"}),
    );
    db.save(&s, &mut p, &c, &|| false).unwrap();
    assert!(matches!(db.begin_maintenance(&s,&mut old,&c),Err(e)if e.code=="STALE"));
    let mut q = db
        .conn
        .prepare("SELECT actor||session||operation||scope||channel||decision FROM access_event")
        .unwrap();
    for r in q.query_map([], |r| r.get::<_, String>(0)).unwrap() {
        let text = r.unwrap();
        assert!(!text.contains("SENTINEL"));
        assert!(!text.contains(&canonical::sha256(raw.as_bytes())));
        assert!(!text.contains(recovery::RUN_ROOT));
    }
}
#[test]
fn complete_export_at_business_limit_and_unavailable_original_are_distinct() {
    struct View<'a>(&'a Store, &'a Maintenance);
    impl ptds_app::ports::PackageRead for View<'_> {
        fn metadata(&mut self) -> Result<serde_json::Value> {
            self.0.maintenance_metadata(self.1)
        }
        fn page(&mut self, t: &str, o: u64) -> Result<Vec<serde_json::Value>> {
            self.0.maintenance_page(self.1, t, o)
        }
        fn source(&mut self, id: &str) -> Result<(serde_json::Value, Option<Vec<u8>>)> {
            let s = self.0.maintenance_original(self.1, id)?;
            Ok((s.metadata, s.original))
        }
    }
    #[derive(Default)]
    struct Sink {
        files: std::collections::BTreeMap<String, Vec<u8>>,
        name: String,
        writes: usize,
        fail: bool,
    }
    impl ptds_app::ports::PackageSink for Sink {
        fn start(&mut self, n: &str) -> Result<()> {
            self.name = n.into();
            assert!(self.files.insert(n.into(), Vec::new()).is_none());
            Ok(())
        }
        fn write(&mut self, b: &[u8]) -> Result<()> {
            self.writes += 1;
            if self.fail {
                return Err(Error::new("EXPORT_IO"));
            }
            self.files.get_mut(&self.name).unwrap().extend(b);
            Ok(())
        }
        fn finish(&mut self) -> Result<()> {
            Ok(())
        }
    }
    for unavailable in [false, true] {
        let (mut db, mut s, c) = setup();
        let mut p = prepared(&mut s, &c);
        db.save(&s, &mut p, &c, &|| false).unwrap();
        db.conn
            .execute("UPDATE space SET business_events=1000000", [])
            .unwrap();
        if unavailable {
            db.conn.execute_batch("DROP TRIGGER immutable_source_UPDATE;UPDATE source SET original=NULL,availability='UNAVAILABLE'").unwrap()
        }
        let mut a = action(
            &s,
            &c,
            "EXPORT_JSON",
            serde_json::json!({"scope":"COMPLETE_SPACE","data_revision":db.revision_for_confirmation().unwrap(),"target":"test"}),
        );
        let m = db.begin_maintenance(&s, &mut a, &c).unwrap();
        let mut view = View(&db, &m);
        let mut sink = Sink::default();
        let manifest =
            ptds_app::export::package(&mut view, &mut sink, m.id(), "EXPORT_JSON", None, &|| false)
                .unwrap();
        assert_eq!(
            manifest["integrity"],
            if unavailable {
                "COMPLETE_METADATA_ORIGINALS_UNAVAILABLE"
            } else {
                "COMPLETE_WITH_ORIGINALS"
            }
        );
        assert_eq!(
            sink.files
                .keys()
                .filter(|k| k.starts_with("originals/"))
                .count(),
            if unavailable { 0 } else { 1 }
        );
        let mut failed = Sink {
            fail: true,
            ..Sink::default()
        };
        assert_eq!(
            ptds_app::export::package(&mut view, &mut failed, m.id(), "EXPORT_JSON", None, &|| {
                false
            })
            .unwrap_err()
            .code,
            "EXPORT_IO"
        );
        assert!(!failed.files.contains_key("manifest.json"));
        assert_eq!(
            db.conn
                .query_row(
                    "SELECT count(*) FROM access_event WHERE class='MAINTENANCE'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            1
        );
        db.finish_maintenance(m, "FAILED").unwrap();
    }
}

#[test]
fn audit_fix_request_status_maintenance_and_failed_final_update() {
    for format in ["EXPORT_JSON", "EXPORT_CSV", "BACKUP"] {
        let (mut db, s, c) = setup();
        let target = PathBuf::from(recovery::RUN_ROOT)
            .join(if format == "BACKUP" {
                "backups"
            } else {
                "exports"
            })
            .join(format!(
                "status-{}-{}",
                std::process::id(),
                TestIds.next().unwrap()
            ));
        let mut a = action(
            &s,
            &c,
            format,
            serde_json::json!({"scope":"COMPLETE_SPACE","data_revision":"0","target":target.to_str().unwrap()}),
        );
        let id = a.request().to_owned();
        let m = db.begin_maintenance(&s, &mut a, &c).unwrap();
        assert_eq!(
            db.request_status(&s, &id, &c.utc()).unwrap()["state"],
            "PENDING"
        );
        assert_eq!(
            db.receipt(&s, &id, &c.utc()).unwrap_err().code,
            "REQUEST_KIND_REQUIRES_STATUS"
        );
        // Simulate the exact post-rename/pre-state-write window with the target
        // manifest present and a real SQLite trigger rejecting the final UPDATE.
        std::fs::create_dir(&target).unwrap();
        let wire_format = match format {
            "EXPORT_JSON" => "JSON-PACKAGE/1",
            "EXPORT_CSV" => "CSV-PROJECTION/1",
            _ => "SQLITE-BACKUP/1",
        };
        std::fs::write(target.join("manifest.json"), text(&serde_json::json!({"format":wire_format,"package_id":id,"space_id":db.space,"principal_id":db.principal})).unwrap()).unwrap();
        db.conn.execute_batch("CREATE TRIGGER fail_final BEFORE UPDATE OF state ON job WHEN NEW.state='PUBLISHED' BEGIN SELECT RAISE(FAIL,'INJECTED'); END;").unwrap();
        assert!(db.finish_maintenance(m, "PUBLISHED").is_err());
        let status = db.request_status(&s, &id, &c.utc()).unwrap();
        assert_eq!(status["job_state"], "PENDING");
        assert_eq!(status["state"], "DELIVERY_UNKNOWN");
        assert_eq!(status["target_state"], "MATCHING_MANIFEST");
        let root = db.root.clone();
        drop(db); // Abrupt owner loss: bypass normal close cancellation for recovery test.
        let mut db = Store::open(&root).unwrap();
        let new = db.session(&TestIds).unwrap();
        let status = db.request_status(&new, &id, &c.utc()).unwrap();
        assert_eq!(status["job_state"], "INTERRUPTED");
        assert_eq!(status["state"], "DELIVERY_UNKNOWN");
        db.conn.execute_batch("CREATE TRIGGER no_status_audit BEFORE INSERT ON access_event BEGIN SELECT RAISE(FAIL,'INJECTED'); END;").unwrap();
        assert_eq!(
            db.request_status(&new, &id, &c.utc()).unwrap_err().code,
            "AUDIT_UNAVAILABLE"
        );
    }
}

#[test]
fn audit_fix_request_status_saved_absent_failed_and_interrupted() {
    let (mut db, mut s, c) = setup();
    let mut p = prepared(&mut s, &c);
    let r = db.save(&s, &mut p, &c, &|| false).unwrap();
    assert_eq!(
        db.request_status(&s, &r.request_id, &c.utc()).unwrap()["state"],
        "COMMITTED"
    );
    assert_eq!(
        db.request_status(&s, &"f".repeat(32), &c.utc()).unwrap()["state"],
        "ABSENT_CONFIRMED"
    );
    for state in ["FAILED", "INTERRUPTED", "PUBLISHED", "DELIVERY_UNKNOWN"] {
        let target = PathBuf::from(recovery::RUN_ROOT)
            .join("exports")
            .join(TestIds.next().unwrap());
        let mut a = action(
            &s,
            &c,
            "EXPORT_JSON",
            serde_json::json!({"scope":"COMPLETE_SPACE","data_revision":"1","target":target.to_str().unwrap()}),
        );
        let id = a.request().to_owned();
        let m = db.begin_maintenance(&s, &mut a, &c).unwrap();
        db.finish_maintenance(m, state).unwrap();
        assert_eq!(
            db.request_status(&s, &id, &c.utc()).unwrap()["state"],
            state
        );
    }
    let target = PathBuf::from(recovery::RUN_ROOT)
        .join("exports")
        .join(TestIds.next().unwrap());
    let mut a = action(
        &s,
        &c,
        "BACKUP",
        serde_json::json!({"scope":"COMPLETE_SPACE","data_revision":"1","target":target.to_str().unwrap()}),
    );
    // Invalid target must stay unknown, never absent; no target is followed.
    let id = a.request().to_owned();
    let _m = db.begin_maintenance(&s, &mut a, &c).unwrap();
    assert_eq!(
        db.request_status(&s, &id, &c.utc()).unwrap()["state"],
        "UNKNOWN"
    );
}
