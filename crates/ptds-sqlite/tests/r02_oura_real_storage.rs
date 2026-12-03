//! Schema6 consumers reuse bounded restore/retirement assertions with this task's fixtures.
mod storage {
    use ptds_app::{
        Error, Result, canonical,
        commands::Session,
        ports::{Clock, Ids, Review, ReviewKind},
        provider_api::*,
    };
    use ptds_sqlite::{HostStorageScope, Store, encryption::DataKey};
    use serde_json::{Value, json};
    use std::{
        cell::Cell,
        collections::VecDeque,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };
    pub(super) struct I(AtomicU64);
    impl Ids for I {
        fn next(&self) -> Result<String> {
            Ok(format!("{:032x}", self.0.fetch_add(1, Ordering::SeqCst)))
        }
    }
    struct C(Cell<u64>);
    impl Clock for C {
        fn millis(&self) -> u64 {
            self.0.get()
        }
        fn utc(&self) -> String {
            "2026-11-12T00:00:00Z".into()
        }
    }
    struct R;
    impl Review for R {
        fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
            Ok(ReviewKind::Engineering)
        }
    }
    fn test_scope() -> HostStorageScope {
        HostStorageScope::o3_synthetic(std::path::Path::new(
        "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/real-implement-20261113-r01",
    ))
    .unwrap()
    }
    fn setup(label: &str) -> (Store, Session, I, C, PathBuf, DataKey) {
        let root = PathBuf::from(
            "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/real-implement-20261113-r01",
        );
        for c in ["spaces", "backups", "exports"] {
            std::fs::create_dir_all(root.join(c)).unwrap();
        }
        let scope = test_scope();
        let p = scope
            .target(
                "spaces",
                &format!(
                    "provider-{label}-{}-{}",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_nanos()
                ),
            )
            .unwrap();
        let ids = I(AtomicU64::new(1));
        let key = DataKey::local(vec![51; 32]).unwrap();
        let c = C(Cell::new(1));
        let creation = Session::new_in_branch(
            ids.next().unwrap(),
            ids.next().unwrap(),
            ids.next().unwrap(),
            1,
            &ids,
        )
        .unwrap();
        let profile = ptds_app::provider_admission::AssetProfile::synthetic();
        let mut action = creation
            .prepare_profile_action(
                "CREATE_SPACE",
                json!({"target":p.to_str().unwrap()}),
                &profile,
                &mut R,
                &ids,
                &c,
            )
            .unwrap();
        let mut s =
            Store::create_admitted(scope, &p, &ids, &key, &creation, &mut action, &c).unwrap();
        let session = s.session(&ids).unwrap();
        (s, session, ids, C(Cell::new(1)), p, key)
    }
    fn plan(s: &mut Store, session: &Session, ids: &I, c: &C) -> FetchPlan {
        let window = Window {
            start_day: "2026-11-05".into(),
            end_day: "2026-11-11".into(),
            last_completed_vendor_day: "2026-11-11".into(),
        };
        let scope = PermissionScope {
            context: session.context().unwrap().clone(),
            connection_id: ids.next().unwrap(),
            connection_generation: "1".into(),
            window: window.clone(),
            duration_ms: "600000".into(),
            max_records: "2000".into(),
            max_raw_bytes: MAX_TOTAL_BYTES.to_string(),
            nature: "SYNTHETIC".into(),
            admission_digest: Some(
                ptds_app::provider_admission::AssetProfile::synthetic()
                    .digest()
                    .unwrap(),
            ),
            preserve_projected_response: true,
            purpose: "LOCAL_SYNTHETIC_PROVIDER_INGEST".into(),
        };
        let mut a = session
            .prepare_action(
                "GRANT_START",
                canonical::value(&scope).unwrap(),
                &mut R,
                ids,
                c,
            )
            .unwrap();
        let p = a.request().to_owned();
        assert_eq!(
            s.provider_start(session, &mut a, c).unwrap()["state"],
            "COMMITTED"
        );
        FetchPlan {
            context: scope.context,
            connection_id: scope.connection_id,
            connection_generation: "1".into(),
            request_id: ids.next().unwrap(),
            permission_id: p,
            permission_revision: "1".into(),
            window,
            nature: "SYNTHETIC".into(),
            admission_digest: Some(
                ptds_app::provider_admission::AssetProfile::synthetic()
                    .digest()
                    .unwrap(),
            ),
        }
    }
    struct T(VecDeque<Vec<u8>>);
    impl Transport for T {
        fn page(&mut self, _: PageRequest<'_>, _: &dyn Fn() -> bool) -> Result<Vec<u8>> {
            self.0
                .pop_front()
                .ok_or_else(|| Error::new("NETWORK_FAILURE"))
        }
    }
    fn fetched(p: FetchPlan, value: u64, empty: bool) -> CompleteWindow {
        let a = if empty {
            vec![]
        } else {
            vec![
                json!({"id":"a","day":"2026-11-10","steps":value,"timestamp":"2026-11-10T00:00:00+08:00"}),
                json!({"id":"b","day":"2026-11-10","steps":value,"timestamp":"2026-11-10T00:00:00+08:00"}),
            ]
        };
        let t = vec![
            serde_json::to_vec(&json!({"data":a,"next_token":null})).unwrap(),
            br#"{"data":[],"next_token":null}"#.to_vec(),
        ];
        FetchService::default()
            .fetch(p, &mut T(t.into()), &|| false)
            .unwrap()
    }
    fn commit(
        s: &mut Store,
        session: &Session,
        p: &FetchPlan,
        ids: &I,
        c: &C,
        value: u64,
    ) -> Value {
        s.provider_admit(session, p, c).unwrap();
        s.provider_commit(session, &fetched(p.clone(), value, false), ids, c, &|| {
            false
        })
        .unwrap()
    }
    fn inject(path: &std::path::Path, sql: &str) {
        let c = rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
        c.key(None::<&str>, [51u8; 32], false).unwrap();
        c.execute_batch(sql).unwrap();
        c.close().unwrap();
    }

    #[test]
    fn same_request_and_vendor_version_idempotence_new_version_append() {
        let (mut s, se, ids, c, path, key) = setup("versions");
        let mut p = plan(&mut s, &se, &ids, &c);
        let first = commit(&mut s, &se, &p, &ids, &c, 1025);
        assert_eq!(first["state"], "COMMITTED");
        assert_eq!(s.provider_admit(&se, &p, &c).unwrap(), first);
        assert_eq!(
            s.provider_commit(&se, &fetched(p.clone(), 999, false), &ids, &c, &|| false)
                .unwrap_err()
                .code,
            "REQUEST_CONFLICT"
        );
        assert_eq!(
            s.provider_commit(&se, &fetched(p.clone(), 1025, false), &ids, &c, &|| false)
                .unwrap(),
            first
        );
        p.request_id = ids.next().unwrap();
        let same = commit(&mut s, &se, &p, &ids, &c, 1025);
        assert_eq!(same["receipt"]["observations"], json!([]));
        assert_eq!(s.page(&se, 0, &c.utc()).unwrap().len(), 2);
        p.request_id = ids.next().unwrap();
        let changed = commit(&mut s, &se, &p, &ids, &c, 1500);
        assert_eq!(
            changed["receipt"]["observations"].as_array().unwrap().len(),
            2
        );
        let page = s.page(&se, 0, &c.utc()).unwrap();
        assert_eq!(page.len(), 4);
        assert_eq!(
            page.iter()
                .filter(|r| r.revision == "1" && r.row.value == "1025")
                .count(),
            2
        );
        assert_eq!(
            page.iter()
                .filter(|r| r.revision == "2" && r.row.value == "1500")
                .count(),
            2
        );
        let source = s
            .source(
                &se,
                &page.iter().find(|r| r.revision == "2").unwrap().source_id,
                &c.utc(),
            )
            .unwrap();
        assert!(source.original.unwrap().windows(4).any(|x| x == b"1500"));
        assert!(source.metadata["provider_ingest"].is_object());
        s.close().unwrap();
        let mut s = Store::open_encrypted(test_scope(), &path, &key).unwrap();
        let se = s.session(&ids).unwrap();
        assert_eq!(
            s.request_status(&se, first["request_id"].as_str().unwrap(), &c.utc())
                .unwrap(),
            first
        );
        assert!(s.provider_admit(&se, &p, &c).is_ok());
        let mut next = p;
        next.request_id = ids.next().unwrap();
        next.context = se.context().unwrap().clone();
        assert_eq!(
            s.provider_admit(&se, &next, &c).unwrap_err().code,
            "PROVIDER_PERMISSION_INACTIVE"
        );
        s.close().unwrap();
    }
    #[test]
    fn pause_rejects_late_window_and_reopen_never_resumes() {
        let (mut s, se, ids, c, path, key) = setup("pause");
        let p = plan(&mut s, &se, &ids, &c);
        s.provider_admit(&se, &p, &c).unwrap();
        let done = fetched(p.clone(), 1, false);
        let mut a = se
            .prepare_action(
                "GRANT_PAUSE",
                json!({"permission_id":p.permission_id,"expected_revision":"1"}),
                &mut R,
                &ids,
                &c,
            )
            .unwrap();
        s.provider_control(&se, &mut a, &c).unwrap();
        assert_eq!(
            s.provider_commit(&se, &done, &ids, &c, &|| false).unwrap()["state"],
            "INTERRUPTED"
        );
        assert!(s.page(&se, 0, &c.utc()).unwrap().is_empty());
        s.close().unwrap();
        let mut s = Store::open_encrypted(test_scope(), &path, &key).unwrap();
        let se = s.session(&ids).unwrap();
        assert_eq!(
            s.request_status(&se, &p.request_id, &c.utc()).unwrap()["state"],
            "INTERRUPTED"
        );
        s.close().unwrap();
    }
    #[test]
    fn mid_commit_cancellation_rolls_back_pages_and_facts() {
        let (mut s, se, ids, c, path, key) = setup("cancel");
        let p = plan(&mut s, &se, &ids, &c);
        s.provider_admit(&se, &p, &c).unwrap();
        let n = Cell::new(0);
        assert!(
            s.provider_commit(&se, &fetched(p.clone(), 1, false), &ids, &c, &|| {
                let x = n.get();
                n.set(x + 1);
                x >= 3
            })
            .is_err()
        );
        assert_eq!(
            s.request_status(&se, &p.request_id, &c.utc()).unwrap()["state"],
            "CANCELLED"
        );
        assert!(s.page(&se, 0, &c.utc()).unwrap().is_empty());
        s.close().unwrap();
        Store::open_encrypted(test_scope(), &path, &key)
            .unwrap()
            .close()
            .unwrap();
    }
    #[test]
    fn expiry_and_changed_generation_rejected() {
        let (mut s, se, ids, c, _, _) = setup("expiry");
        let mut p = plan(&mut s, &se, &ids, &c);
        p.connection_generation = "2".into();
        assert_eq!(
            s.provider_admit(&se, &p, &c).unwrap_err().code,
            "PROVIDER_BINDING_MISMATCH"
        );
        p.connection_generation = "1".into();
        c.0.set(600001);
        assert_eq!(
            s.provider_admit(&se, &p, &c).unwrap_err().code,
            "PROVIDER_PERMISSION_INACTIVE"
        );
        s.close().unwrap();
    }
    #[test]
    fn audit_failure_releases_no_provider_receipt() {
        let (mut s, se, ids, c, path, _) = setup("audit-fail");
        let p = plan(&mut s, &se, &ids, &c);
        commit(&mut s, &se, &p, &ids, &c, 10);
        inject(
            &path,
            "CREATE TRIGGER fixture_audit BEFORE INSERT ON access_event BEGIN SELECT RAISE(ABORT,'SYNTHETIC_AUDIT_FAILURE'); END;",
        );
        assert_eq!(
            s.request_status(&se, &p.request_id, &c.utc())
                .unwrap_err()
                .code,
            "AUDIT_UNAVAILABLE"
        );
        inject(&path, "DROP TRIGGER fixture_audit;");
        assert_eq!(
            s.request_status(&se, &p.request_id, &c.utc()).unwrap()["state"],
            "COMMITTED"
        );
        s.close().unwrap();
    }
    #[test]
    fn original_and_metadata_failure_roll_back_entire_window() {
        let (mut s, se, ids, c, path, key) = setup("rollback");
        let p = plan(&mut s, &se, &ids, &c);
        s.provider_admit(&se, &p, &c).unwrap();
        inject(
            &path,
            "CREATE TRIGGER fixture_full BEFORE INSERT ON provider_page BEGIN SELECT RAISE(ABORT,'SYNTHETIC_STORAGE_FAILURE'); END;",
        );
        assert!(
            s.provider_commit(&se, &fetched(p.clone(), 1, false), &ids, &c, &|| false)
                .is_err()
        );
        assert_eq!(
            s.request_status(&se, &p.request_id, &c.utc()).unwrap()["state"],
            "FAILED"
        );
        assert!(s.page(&se, 0, &c.utc()).unwrap().is_empty());
        inject(&path, "DROP TRIGGER fixture_full;");
        s.close().unwrap();
        Store::open_encrypted(test_scope(), &path, &key)
            .unwrap()
            .close()
            .unwrap();
    }
    mod cases {
        include!("r02_oura_o3_storage.rs");
    }
}
mod recovery {
    use ptds_app::{
        Result,
        ports::{Clock, Ids, Review, ReviewKind},
    };
    use ptds_sqlite::{HostStorageScope, Store, encryption::DataKey};
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };
    pub(super) struct I(AtomicU64);
    impl Ids for I {
        fn next(&self) -> Result<String> {
            Ok(format!("{:032x}", self.0.fetch_add(1, Ordering::SeqCst)))
        }
    }
    struct C;
    impl Clock for C {
        fn millis(&self) -> u64 {
            1
        }
        fn utc(&self) -> String {
            "2026-11-12T00:00:00Z".into()
        }
    }
    struct R;
    impl Review for R {
        fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
            Ok(ReviewKind::Engineering)
        }
    }
    fn setup(label: &str) -> (HostStorageScope, PathBuf, I) {
        let root = PathBuf::from(
            "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/real-implement-20261113-r01",
        );
        for category in ["spaces", "exports", "backups", "fixtures"] {
            std::fs::create_dir_all(root.join(category)).unwrap();
        }
        let scope = HostStorageScope::o3_synthetic(&root).unwrap();
        let run = format!("{}", std::process::id());
        let p = scope
            .target("spaces", &format!("ofx25-{run}-{label}"))
            .unwrap();
        (scope, p, I(AtomicU64::new(100)))
    }
    fn create(
        scope: HostStorageScope,
        path: &std::path::Path,
        ids: &I,
        key: &DataKey,
    ) -> Result<Store> {
        let se = ptds_app::commands::Session::new_in_branch(
            ids.next()?,
            ids.next()?,
            ids.next()?,
            1,
            ids,
        )?;
        let mut a = se.prepare_profile_action(
            "CREATE_SPACE",
            serde_json::json!({"target":path.to_str().unwrap()}),
            &ptds_app::provider_admission::AssetProfile::synthetic(),
            &mut R,
            ids,
            &C,
        )?;
        Store::create_admitted(scope, path, ids, key, &se, &mut a, &C)
    }

    pub(super) fn schema_fixture() -> (HostStorageScope, PathBuf, I) {
        setup("old-schema")
    }
    pub(super) fn fixture_create(
        scope: HostStorageScope,
        path: &std::path::Path,
        ids: &I,
        key: &DataKey,
    ) -> Result<Store> {
        create(scope, path, ids, key)
    }
    mod cases {
        include!("r02_oura_o3_restore.rs");
    }
}

#[test]
fn old_schema_refused_before_writable_open() {
    use ptds_app::ports::Ids;
    let (scope, path, ids) = recovery::schema_fixture();
    let key = ptds_sqlite::encryption::DataKey::local(vec![17; 32]).unwrap();
    let store = recovery::fixture_create(scope.clone(), &path, &ids, &key).unwrap();
    store.close().unwrap();
    let c = rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
    c.key(None::<&str>, [17; 32], false).unwrap();
    c.execute_batch("PRAGMA user_version=5;").unwrap();
    c.close().unwrap();
    let before = std::fs::read(path.join("space.sqlite3")).unwrap();
    assert!(ptds_sqlite::Store::open_encrypted(scope, &path, &key).is_err());
    assert_eq!(before, std::fs::read(path.join("space.sqlite3")).unwrap());
    let _ = ids.next().unwrap();
}
