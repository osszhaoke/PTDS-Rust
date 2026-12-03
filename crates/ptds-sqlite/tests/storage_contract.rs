use super::*;
use ptds_app::{
    access::Action,
    commands::{PreparedSave, Session},
    connect_contract::{RuntimeAdmission, unhex},
    ports::{Clock, Ids, Review, ReviewKind},
};
use std::{
    cell::Cell,
    collections::BTreeSet,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::OnceLock,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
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
        "2026-11-13T00:00:00Z".into()
    }
}
struct Engineering;
impl Review for Engineering {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Ok(ReviewKind::Engineering)
    }
}
fn fixture_root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let name = format!("ptds-storage-contract-{}-{nonce}", std::process::id());
        let root = std::env::temp_dir().canonicalize().unwrap().join(name);
        std::fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        for category in ["spaces", "exports", "backups", "fixtures"] {
            std::fs::create_dir(root.join(category)).unwrap();
        }
        root
    })
}
fn fixture_key() -> encryption::DataKey {
    encryption::DataKey::local(vec![37; 32]).unwrap()
}
fn scope() -> HostStorageScope {
    HostStorageScope::connect_synthetic(fixture_root()).unwrap()
}
fn root() -> PathBuf {
    scope().target("spaces", &TestIds.next().unwrap()).unwrap()
}
fn create_space(path: &Path, clock: &TestClock) -> Store {
    // Checked-in synthetic release and its public verification key.
    let release = RuntimeAdmission::engineering(
        include_bytes!("../../../resources/connect/release-profile-v1.json"),
        &unhex("363be23ecaed2cada6b2b6ea66656ed83af34fe6095e5a15815c44ffaa7494d0").unwrap(),
        &"d".repeat(32),
        ptds_app::connect_contract::unix(clock).unwrap(),
    )
    .unwrap();
    let host = Session::new_in_branch(
        TestIds.next().unwrap(),
        TestIds.next().unwrap(),
        TestIds.next().unwrap(),
        1,
        &TestIds,
    )
    .unwrap();
    let mut approval = host
        .prepare_profile_action(
            "CREATE_SPACE",
            serde_json::json!({"target": path}),
            &release.profile(),
            &mut Engineering,
            &TestIds,
            clock,
        )
        .unwrap();
    Store::create_admitted(
        scope().with_runtime(&release, clock).unwrap(),
        path,
        &TestIds,
        &fixture_key(),
        &host,
        &mut approval,
        clock,
    )
    .unwrap()
}
fn open_space(path: &Path) -> Result<Store> {
    Store::open_encrypted(scope(), path, &fixture_key())
}
fn fixture_connection(space: &Path) -> Connection {
    let scope = scope();
    scope.category(space, "spaces", false).unwrap();
    let file = space.join("space.sqlite3");
    scope.file(&file).unwrap();
    let conn =
        Connection::open_with_flags(file, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    fixture_key().apply(&conn).unwrap();
    conn
}
fn setup() -> (Store, Session, TestClock) {
    let clock = TestClock(Cell::new(0));
    let mut store = create_space(&root(), &clock);
    let session = store.session(&TestIds).unwrap();
    (store, session, clock)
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
fn maintenance_action(
    db: &Store, s: &Session, c: &TestClock, operation: &str, target: &Path,
) -> Action {
    action(
        s, c, operation,
        serde_json::json!({
            "scope": "COMPLETE_SPACE",
            "data_revision": db.revision_for_confirmation().unwrap(),
            "history_revision": db.history_for_confirmation().unwrap(),
            "target": target,
        }),
    )
}
fn export_action(db: &Store, s: &Session, c: &TestClock) -> Action {
    let target = db.scope().target("exports", &TestIds.next().unwrap()).unwrap();
    maintenance_action(db, s, c, "EXPORT_JSON", &target)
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
    let mut db = open_space(&root).unwrap();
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
    let counts = |db: &Store| {
        ["source", "observation", "confirmation", "receipt", "access_event"].map(|table| {
            let count: i64 = db.conn
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            (table, count)
        })
    };
    for failing_table in ["observation", "access_event", "receipt"] {
        let (mut db, mut s, c) = setup();
        let before = counts(&db);
        db.conn.execute_batch(&format!("CREATE TRIGGER test_fail BEFORE INSERT ON {failing_table} BEGIN SELECT RAISE(ABORT,'INJECTED'); END;")).unwrap();
        let mut p = prepared(&mut s, &c);
        assert!(db.save(&s, &mut p, &c, &|| false).is_err());
        let denials: i64 = db.conn
            .query_row(
                "SELECT count(*) FROM access_event WHERE decision='DENIED' AND scope=?1",
                [p.request()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(denials, i64::from(failing_table != "access_event"));
        for ((table, old), (_, new)) in before.into_iter().zip(counts(&db)) {
            let expected = if table == "access_event" { denials } else { 0 };
            assert_eq!(new - old, expected, "{table}");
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
    // Current Store admission reserves three audit entries for each of 32 queued requests.
    let warning = 1_000_000 - 3 * 32;
    for used in [warning - 1, warning, 1_000_000] {
        let (mut db, mut s, c) = setup();
        db.conn
            .execute("UPDATE space SET business_events=?1", [used])
            .unwrap();
        let mut p = prepared(&mut s, &c);
        let result = db.save(&s, &mut p, &c, &|| false);
        if used < warning {
            assert_eq!(result.unwrap().status, "COMMITTED");
        } else {
            assert_eq!(result.unwrap_err().code, "AUDIT_CAPACITY");
        }
        let mut a = export_action(&db, &s, &c);
        let m = db.begin_maintenance(&s, &mut a, &c).unwrap();
        assert!(db.maintenance_metadata(&m).is_ok());
        let mut b = export_action(&db, &s, &c);
        assert!(matches!(db.begin_maintenance(&s,&mut b,&c),Err(e) if e.code=="BUSY"));
        assert_eq!(
            db.conn
                .query_row(
                    "SELECT count(*) FROM access_event WHERE class='MAINTENANCE' AND operation='EXPORT_JSON'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            1
        );
        db.finish_maintenance(m, "FAILED", None).unwrap();
    }
}
#[test]
fn lease_is_real_and_unknown_schema_is_not_modified() {
    let (db, _, _) = setup();
    let root = db.root.clone();
    assert!(matches!(open_space(&root),Err(e) if e.code=="SPACE_BUSY"));
    db.close().unwrap();
    let p = root.join("space.sqlite3");
    let c = fixture_connection(&root);
    c.pragma_update(None, "user_version", 999).unwrap();
    c.close().unwrap();
    let before = std::fs::read(&p).unwrap();
    assert!(matches!(open_space(&root),Err(e) if e.code=="UNSUPPORTED_SCHEMA"));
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
    let db = open_space(&root).unwrap();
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
    let c = TestClock(Cell::new(0));
    let path = scope().target("spaces", "crash").unwrap();
    let mut db = create_space(&path, &c);
    let mut s = db.session(&TestIds).unwrap();
    let mut p = prepared(&mut s, &c);
    use std::io::Write;
    let label = fixture_root().file_name().unwrap().to_str().unwrap();
    println!("FIXTURE {label}");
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
        let child_tmp = fixture_root().join(scenario);
        std::fs::create_dir(&child_tmp).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "storage_contract::process_child", "--nocapture"])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("PTDS_TEST_SCENARIO", scenario)
            .env("TMPDIR", &child_tmp)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code));
        let stdout = String::from_utf8(output.stdout).unwrap();
        let label = stdout.lines().find_map(|l| l.strip_prefix("FIXTURE ")).unwrap();
        assert!(label.starts_with("ptds-storage-contract-"));
        assert_eq!(Path::new(label).file_name().and_then(|n| n.to_str()), Some(label));
        let child_scope = HostStorageScope::connect_synthetic(&child_tmp.join(label)).unwrap();
        let path = child_scope.target("spaces", "crash").unwrap();
        let request = stdout
            .lines()
            .find_map(|l| l.strip_prefix("REQUEST "))
            .unwrap();
        let mut db = Store::open_encrypted(child_scope, &path, &fixture_key()).unwrap();
        let s = db.session(&TestIds).unwrap();
        let now = TestClock(Cell::new(0)).utc();
        let r = db.receipt(&s, request, &now).unwrap();
        assert_eq!(r.is_some(), exists);
        let n: i64 = db
            .conn
            .query_row("SELECT count(*) FROM source", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, if exists { 1 } else { 0 });
        if let Some(ref r) = r {
            assert_eq!(r.status, "COMMITTED");
            assert_eq!(
                db.receipt(&s, request, &now)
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
    let external = fixture_connection(&db.root);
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
    let mut a = export_action(&db, &s, &c);
    let m = db.begin_maintenance(&s, &mut a, &c).unwrap();
    let path = db.root.clone();
    drop(db);
    let mut db = open_space(&path).unwrap();
    assert!(db.check_maintenance(&m).is_err());
    let new = db.session(&TestIds).unwrap();
    assert!(db.begin_maintenance(&new, &mut a, &c).is_err());
    let mut fresh = export_action(&db, &new, &c);
    let m = db.begin_maintenance(&new, &mut fresh, &c).unwrap();
    assert_eq!(
        db.conn
            .query_row("SELECT count(*) FROM access_event WHERE class='MAINTENANCE' AND operation='EXPORT_JSON'", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        2
    );
    db.finish_maintenance(m, "FAILED", None).unwrap();
}
#[test]
fn real_audit_storage_full_releases_nothing() {
    let (mut db, mut s, c) = setup();
    let mut p = prepared(&mut s, &c);
    db.save(&s, &mut p, &c, &|| false).unwrap();
    db.conn
        .execute("CREATE TABLE fixture_capacity_probe(payload BLOB)", [])
        .unwrap();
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
    let bytes: i64 = db.conn
        .query_row(
            "SELECT page_size*(freelist_count+4) FROM pragma_page_size,pragma_freelist_count",
            [], |r| r.get(0),
        )
        .unwrap();
    let error = db.conn
        .execute("INSERT INTO fixture_capacity_probe VALUES(zeroblob(?1))", [bytes])
        .unwrap_err();
    assert_eq!(error.sqlite_error_code(), Some(rusqlite::ErrorCode::DiskFull));
    let failure = (0..500).find_map(|_| db.page(&s, 0, &c.utc()).err())
        .expect("an audited read must exhaust physical storage");
    assert!(matches!(failure.code, "AUDIT_UNAVAILABLE" | "STORAGE_FULL" | "UNKNOWN"), "{failure:?}");
    assert!(db.page(&s, 0, &c.utc()).is_err());
    let mut a = export_action(&db, &s, &c);
    assert!(db.begin_maintenance(&s, &mut a, &c).is_err());
}
#[test]
fn maintenance_blocks_business_and_revocation_blocks_release() {
    let (mut db, mut s, c) = setup();
    let mut p = prepared(&mut s, &c);
    let mut a = export_action(&db, &s, &c);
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
    assert!(matches!(open_space(&root),Err(e) if e.code=="PATH_NOT_ADMITTED"));
}
#[test]
fn missing_open_and_symlink_alias_never_create_or_bypass() {
    let absent = root();
    assert!(open_space(&absent).is_err());
    assert!(!absent.exists());
    let (db, _, _) = setup();
    let alias = root();
    std::os::unix::fs::symlink(&db.root, &alias).unwrap();
    assert!(matches!(open_space(&alias),Err(e) if e.code=="PATH_NOT_ADMITTED"));
}
#[test]
fn full_bound_receipts_and_runs_are_paged_without_loss() {
    let (mut db, mut s, c) = setup();
    let mut expected_ids = BTreeSet::new();
    // Bound each confirmed candidate while keeping all 10,000 instants in one run.
    for first in (0..10_000).step_by(250) {
        let mut csv = ptds_app::csv_input::HEADER.join(",") + "\n";
        for i in first..first + 250 {
            let (h, m, sec) = (i / 3600, i / 60 % 60, i % 60);
            csv.push_str(&format!(
                "EXAMPLE.DURATION,EXACT,1500,ms,INSTANT,2026-01-01T{h:02}:{m:02}:{sec:02}Z,,,SYNTHETIC,UNASSESSED,,\n"
            ));
        }
        let id = s.preview(csv.into_bytes(), &TestIds, &c, &|| false).unwrap();
        let mut p = s.prepare_save(&id, &mut Engineering, &c).unwrap();
        let receipt = db.save(&s, &mut p, &c, &|| false).unwrap();
        let stored = db.receipt(&s, &receipt.request_id, &c.utc()).unwrap();
        assert_eq!(stored.as_ref(), Some(&receipt));
        assert_eq!(receipt.observations.len(), 250);
        expected_ids.extend(receipt.observations.into_iter().map(|r| r.observation_id));
        s.cancel_preview(&id).unwrap();
    }
    assert_eq!(expected_ids.len(), 10_000);
    let snap = db.capture(&s, None, &TestIds, &c).unwrap();
    let run = ptds_app::compute::calculate(&snap, &|| false).unwrap();
    db.publish(&s, &snap, run, &|| false).unwrap();
    let mut a = export_action(&db, &s, &c);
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
        assert!(page.len() <= 200);
        for result in &page {
            let inputs = result["inputs"].as_array().unwrap();
            assert_eq!(inputs.len(), 1);
            assert!(expected_ids.remove(inputs[0]["observation_id"].as_str().unwrap()));
        }
        assert!(
            canonical::bytes(&serde_json::Value::Array(page.clone()))
                .unwrap()
                .len()
                <= 1_048_576
        );
        count += page.len() as u64;
    }
    assert_eq!(count, 10_000);
    assert!(expected_ids.is_empty());
    db.finish_maintenance(m, "FAILED", None).unwrap();
}
#[test]
fn unknown_schema_keeps_live_wal_bytes_unchanged() {
    let (db, _, _) = setup();
    let root = db.root.clone();
    db.close().unwrap();
    let c = fixture_connection(&root);
    c.execute_batch("PRAGMA journal_mode=WAL;PRAGMA wal_autocheckpoint=0;PRAGMA user_version=999;")
        .unwrap();
    let db_before = std::fs::read(root.join("space.sqlite3")).unwrap();
    let wal_before = std::fs::read(root.join("space.sqlite3-wal")).unwrap();
    assert!(matches!(open_space(&root),Err(e)if e.code=="UNSUPPORTED_SCHEMA"));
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
    let mut old = export_action(&db, &s, &c);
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
        assert!(!text.contains(fixture_root().to_str().unwrap()));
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

#[test]
fn complete_export_at_business_limit_and_unavailable_original_are_distinct() {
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
        let mut a = export_action(&db, &s, &c);
        let m = db.begin_maintenance(&s, &mut a, &c).unwrap();
        let mut view = export::ExportRead { store: &db, maintenance: &m };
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
                    "SELECT count(*) FROM access_event WHERE class='MAINTENANCE' AND operation='EXPORT_JSON'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            1
        );
        db.finish_maintenance(m, "FAILED", None).unwrap();
    }
}

// Publish the real synthetic package before simulating failure of the final job update.
fn publish_fixture(db: &Store, m: &Maintenance) -> String {
    let target = Path::new(m.target());
    let operation = m.format();
    let directory = target.with_file_name(format!(".partial-{}", m.id()));
    let category = if operation == "BACKUP" { "backups" } else { "exports" };
    db.scope().category(target, category, true).unwrap();
    std::fs::create_dir(&directory).unwrap();
    let manifest = if operation == "BACKUP" {
        let recovery_key = encryption::DataKey::local(vec![83; 32]).unwrap();
        let manifest = db
            .backup_encrypted(m, &directory, &|| false, &recovery_key)
            .unwrap();
        std::fs::write(directory.join("manifest.json"), canonical::bytes(&manifest).unwrap())
            .unwrap();
        manifest
    } else {
        let mut output = Sink::default();
        let mut reader = export::ExportRead { store: db, maintenance: m };
        let manifest = ptds_app::export::package(
            &mut reader, &mut output, m.id(), operation, None, &|| false,
        )
        .unwrap();
        for (name, bytes) in output.files {
            let relative = Path::new(&name);
            assert!(relative.components().all(|c| matches!(c, std::path::Component::Normal(_))));
            let file = directory.join(relative);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, bytes).unwrap();
        }
        manifest
    };
    std::fs::rename(directory, target).unwrap();
    let published = canonical::parse(&std::fs::read(target.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(published, manifest);
    canonical::digest("export/1", &published).unwrap()
}

#[test]
fn audit_fix_request_status_maintenance_and_failed_final_update() {
    for format in ["EXPORT_JSON", "EXPORT_CSV", "BACKUP"] {
        let (mut db, s, c) = setup();
        let category = if format == "BACKUP" { "backups" } else { "exports" };
        let target = db.scope().target(category, &TestIds.next().unwrap()).unwrap();
        let mut a = maintenance_action(&db, &s, &c, format, &target);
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
        let digest = publish_fixture(&db, &m);
        db.conn.execute_batch("CREATE TRIGGER fail_final BEFORE UPDATE OF state ON job WHEN NEW.state='PUBLISHED' BEGIN SELECT RAISE(FAIL,'INJECTED'); END;").unwrap();
        assert_eq!(
            db.finish_maintenance(m, "PUBLISHED", Some(&digest)).unwrap_err().code,
            "DELIVERY_UNKNOWN"
        );
        let status = db.request_status(&s, &id, &c.utc()).unwrap();
        assert_eq!(status["job_state"], "PENDING");
        assert_eq!(status["state"], "DELIVERY_UNKNOWN");
        assert_eq!(status["target_state"], "MATCHING_MANIFEST");
        let root = db.root.clone();
        drop(db); // Abrupt owner loss: bypass normal close cancellation for recovery test.
        let mut db = open_space(&root).unwrap();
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
        let target = db.scope().target("exports", &TestIds.next().unwrap()).unwrap();
        let mut a = maintenance_action(&db, &s, &c, "EXPORT_JSON", &target);
        let id = a.request().to_owned();
        let m = db.begin_maintenance(&s, &mut a, &c).unwrap();
        let digest = (state == "PUBLISHED").then(|| publish_fixture(&db, &m));
        db.finish_maintenance(m, state, digest.as_deref()).unwrap();
        assert_eq!(
            db.request_status(&s, &id, &c.utc()).unwrap()["state"],
            state
        );
    }
    let target = db.scope().target("exports", &TestIds.next().unwrap()).unwrap();
    let mut a = maintenance_action(&db, &s, &c, "BACKUP", &target);
    // A backup outside its category is refused before a durable intent exists.
    let id = a.request().to_owned();
    assert!(matches!(db.begin_maintenance(&s, &mut a, &c), Err(e) if e.code == "PATH_NOT_ADMITTED"));
    assert!(!target.exists());
    assert_eq!(
        db.request_status(&s, &id, &c.utc()).unwrap()["state"],
        "ABSENT_CONFIRMED"
    );
}
