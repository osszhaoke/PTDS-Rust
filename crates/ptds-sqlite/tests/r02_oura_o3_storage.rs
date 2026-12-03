use super::*;
#[test]
fn retirement_cancel_resume_keeps_minimal_audited_receipt() {
    let (mut s, se, ids, c, path, key) = setup("retirement");
    let scope = s.scope().clone();
    let p = plan(&mut s, &se, &ids, &c);
    commit(&mut s, &se, &p, &ids, &c, 1000);
    let inventory = s.retirement_preview(&se, &[], &c.utc()).unwrap();
    let mut action = se
        .prepare_profile_action(
            "RETIRE_ASSETS",
            inventory,
            &ptds_app::provider_admission::AssetProfile::synthetic(),
            &mut R,
            &ids,
            &c,
        )
        .unwrap();
    let request = action.request().to_owned();
    let recovery = DataKey::local(vec![72; 32]).unwrap();
    let mut retiring = s.begin_retirement(&se, &mut action, &recovery, &c).unwrap();
    let mut calls = 0;
    assert_eq!(
        retiring
            .execute(
                &mut |_| {
                    calls += 1;
                    Ok(())
                },
                &c,
                &|| true
            )
            .unwrap_err()
            .code,
        "CANCELLED"
    );
    assert_eq!(calls, 0);
    assert!(path.join("space.sqlite3").exists());
    assert_eq!(retiring.status(&c.utc()).unwrap()["state"], "INTERRUPTED");
    retiring.close().unwrap();
    assert_eq!(
        Store::open_encrypted(scope.clone(), &path, &key)
            .err()
            .unwrap()
            .code,
        "ASSET_RETIREMENT_PENDING"
    );
    assert!(ptds_sqlite::Retirement::resume(scope.clone(), &path, &request, &key, None).is_err());
    let mut resumed =
        ptds_sqlite::Retirement::resume(scope.clone(), &path, &request, &recovery, None).unwrap();
    let result = resumed
        .execute(
            &mut |v| {
                assert_eq!(v["root"], path.to_str().unwrap());
                calls += 1;
                Ok(())
            },
            &c,
            &|| false,
        )
        .unwrap();
    assert_eq!(result["state"], "COMMITTED");
    assert_eq!(calls, 1);
    assert!(!path.join("space.sqlite3").exists());
    assert_eq!(
        resumed
            .execute(
                &mut |_| panic!("must not repeat erased credentials"),
                &c,
                &|| false
            )
            .unwrap(),
        result
    );
    resumed.close().unwrap();
    let mut reopened =
        ptds_sqlite::Retirement::resume(scope, &path, &request, &recovery, None).unwrap();
    assert_eq!(reopened.status(&c.utc()).unwrap(), result);
    reopened.close().unwrap();
}
#[test]
fn retirement_rejects_stale_scope_before_intent_and_does_not_erase() {
    let (mut s, se, ids, c, path, key) = setup("retirement-stale");
    let scope = s.scope().clone();
    let inventory = s.retirement_preview(&se, &[], &c.utc()).unwrap();
    let mut action = se
        .prepare_profile_action(
            "RETIRE_ASSETS",
            inventory,
            &ptds_app::provider_admission::AssetProfile::synthetic(),
            &mut R,
            &ids,
            &c,
        )
        .unwrap();
    let p = plan(&mut s, &se, &ids, &c);
    commit(&mut s, &se, &p, &ids, &c, 1000);
    assert_eq!(
        s.begin_retirement(&se, &mut action, &key, &c)
            .err()
            .unwrap()
            .code,
        "STALE"
    );
    let mut s = Store::open_encrypted(scope, &path, &key).unwrap();
    let se = s.session(&ids).unwrap();
    assert_eq!(s.page(&se, 0, &c.utc()).unwrap().len(), 2);
    s.close().unwrap();
}
#[test]
fn admission_is_durable_and_reopen_preserves_history_without_ttl() {
    let (mut store, session, ids, c, p, key) = setup("admission");
    let profile = store.asset_profile(&session, &c.utc()).unwrap();
    assert_eq!(
        profile["profile"]["default_retention_deadline"],
        Value::Null
    );
    assert_eq!(
        profile["profile_digest"],
        ptds_app::provider_admission::AssetProfile::synthetic()
            .digest()
            .unwrap()
    );
    let identity = (store.identity().0.to_owned(), store.identity().1.to_owned());
    let scope = store.scope().clone();
    store.close().unwrap();
    let mut store = Store::open_encrypted(scope, &p, &key).unwrap();
    let next = store.session(&ids).unwrap();
    assert_eq!(
        identity,
        (store.identity().0.to_owned(), store.identity().1.to_owned())
    );
    assert_eq!(
        store.asset_profile(&next, "2036-11-12T00:00:00Z").unwrap(),
        profile
    );
    store.close().unwrap();
}
#[test]
fn creation_requires_review_and_unconfirmed_target_is_absent() {
    let (store, _, ids, _, _, key) = setup("create-rejection");
    let scope = store.scope().clone();
    let p = scope
        .target("spaces", &format!("no-confirm-{}", std::process::id()))
        .unwrap();
    assert!(Store::create_encrypted(scope, &p, &ids, &key).is_err());
    assert!(!p.exists());
    store.close().unwrap();
}
#[test]
fn history_snapshot_excludes_later_versions_at_page_boundary() {
    let (mut s, se, ids, c, _, _) = setup("history-snapshot");
    let mut p = plan(&mut s, &se, &ids, &c);
    for value in 1..=100 {
        p.request_id = ids.next().unwrap();
        commit(&mut s, &se, &p, &ids, &c, value);
    }
    let mut cursor = s.begin_history(&se, &c.utc()).unwrap();
    let first = s.history_page(&se, &mut cursor, &c.utc()).unwrap();
    assert_eq!(first["rows"].as_array().unwrap().len(), 200);
    assert_eq!(first["end"], false);
    p.request_id = ids.next().unwrap();
    commit(&mut s, &se, &p, &ids, &c, 101);
    let last = s.history_page(&se, &mut cursor, &c.utc()).unwrap();
    assert_eq!(last["rows"], json!([]));
    assert_eq!(last["end"], true);
    assert_eq!(last["snapshot"], first["snapshot"]);
    let mut fresh = s.begin_history(&se, &c.utc()).unwrap();
    let a = s.history_page(&se, &mut fresh, &c.utc()).unwrap();
    let b = s.history_page(&se, &mut fresh, &c.utc()).unwrap();
    assert_eq!(
        a["rows"].as_array().unwrap().len() + b["rows"].as_array().unwrap().len(),
        202
    );
    s.close().unwrap();
}
#[test]
fn original_lookup_uses_shared_index_for_provider_misses() {
    let (s, _, _, _, path, _) = setup("lookup-index");
    s.close().unwrap();
    let c = rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
    c.key(None::<&str>, [51u8; 32], false).unwrap();
    let mut q=c.prepare("EXPLAIN QUERY PLAN SELECT json_extract(body,'$.candidate.original.original_id') FROM confirmation WHERE json_extract(body,'$.source')=?1").unwrap();
    let details = q
        .query_map(["00000000000000000000000000000000"], |r| {
            r.get::<_, String>(3)
        })
        .unwrap()
        .collect::<std::result::Result<Vec<_>, _>>()
        .unwrap();
    assert!(
        details.iter().any(|s| s.contains("confirmation_source")),
        "{details:?}"
    );
}
#[test]
fn only_committed_windows_advance_reported_progress() {
    let (mut s, se, ids, c, _, _) = setup("window-progress");
    let mut p = plan(&mut s, &se, &ids, &c);
    s.provider_admit(&se, &p, &c).unwrap();
    let pending = s.sync_progress(&se, &p.connection_id, 0, &c.utc()).unwrap();
    assert_eq!(pending["windows"][0]["complete"], false);
    s.provider_commit(&se, &fetched(p.clone(), 1000, false), &ids, &c, &|| false)
        .unwrap();
    let committed = s.sync_progress(&se, &p.connection_id, 0, &c.utc()).unwrap();
    assert_eq!(committed["windows"][0]["complete"], true);
    assert_eq!(committed["windows"][0]["request_id"], p.request_id);
    p.request_id = ids.next().unwrap();
    s.provider_admit(&se, &p, &c).unwrap();
    s.provider_end(&se, &p.request_id, "FAILED", &c).unwrap();
    let both = s.sync_progress(&se, &p.connection_id, 0, &c.utc()).unwrap();
    assert_eq!(both["windows"].as_array().unwrap().len(), 2);
    assert_eq!(both["windows"][1]["complete"], false);
    assert_eq!(both["windows"][1]["state"], "FAILED");
    s.close().unwrap();
}

#[test]
fn business_capacity_rejects_new_window_but_complete_export_remains_audited() {
    use ptds_app::ports::PackageSink;
    struct Sink {
        current: String,
        files: std::collections::BTreeMap<String, Vec<u8>>,
    }
    impl PackageSink for Sink {
        fn start(&mut self, n: &str) -> Result<()> {
            self.current = n.into();
            self.files.insert(n.into(), Vec::new());
            Ok(())
        }
        fn write(&mut self, b: &[u8]) -> Result<()> {
            self.files
                .get_mut(&self.current)
                .unwrap()
                .extend_from_slice(b);
            Ok(())
        }
        fn finish(&mut self) -> Result<()> {
            Ok(())
        }
    }
    let (mut s, se, ids, c, path, _) = setup("capacity-export");
    let p = plan(&mut s, &se, &ids, &c);
    let committed = commit(&mut s, &se, &p, &ids, &c, 123);
    let before = s.page(&se, 0, &c.utc()).unwrap();
    assert_eq!(before.len(), 2);
    let mut next = p.clone();
    next.request_id = ids.next().unwrap();
    inject(&path, "UPDATE space SET business_events=999904;");
    assert!(s.provider_admit(&se, &next, &c).is_err());
    assert_eq!(
        s.request_status(&se, &p.request_id, &c.utc()).unwrap(),
        committed
    );
    let target = s
        .scope()
        .target("exports", path.file_name().unwrap().to_str().unwrap())
        .unwrap();
    let mut a=se.prepare_action("EXPORT_JSON",json!({"scope":"COMPLETE_SPACE","target":target,"data_revision":s.revision_for_confirmation().unwrap(),"history_revision":s.history_for_confirmation().unwrap()}),&mut R,&ids,&c).unwrap();
    let m = s.begin_maintenance(&se, &mut a, &c).unwrap();
    let mut sink = Sink {
        current: String::new(),
        files: Default::default(),
    };
    let manifest = ptds_app::export::package(
        &mut ptds_sqlite::export::ExportRead {
            store: &s,
            maintenance: &m,
        },
        &mut sink,
        m.id(),
        "EXPORT_JSON",
        None,
        &|| false,
    )
    .unwrap();
    let data = canonical::parse(&sink.files["data.json"]).unwrap();
    assert_eq!(data["observations"].as_array().unwrap().len(), before.len());
    assert_eq!(
        data["provider_receipts"][0]["observations"],
        committed["receipt"]["observations"]
    );
    assert!(!data["access_events"].as_array().unwrap().is_empty());
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../../../resources/schema/json-package-v8.json"
    ))
    .unwrap();
    let format = schema["properties"]["format"]["const"].as_str().unwrap();
    assert_eq!(manifest["format"].as_str(), Some(format));
    // The sink is an isolated memory consumer, not an on-disk publication.
    s.finish_maintenance(m, "INTERRUPTED", None).unwrap();
    s.close().unwrap();
}

// Injection uses only new test-owned journals; no source mutation.
struct FaultClock {
    journal: PathBuf,
    sql: &'static str,
    injected: Cell<bool>,
}
impl Clock for FaultClock {
    fn millis(&self) -> u64 {
        1
    }
    fn utc(&self) -> String {
        if !self.injected.get() && self.journal.exists() {
            let db = rusqlite::Connection::open(&self.journal).unwrap();
            db.key(None::<&str>, [91u8; 32], false).unwrap();
            db.execute_batch(self.sql).unwrap();
            db.close().unwrap();
            self.injected.set(true);
        }
        "2026-11-13T00:00:00Z".into()
    }
}
#[test]
fn audit_retirement_early_failure_preserves_resumable_steps() {
    let mut outcomes = Vec::new();
    for (label, sql) in [
        (
            "arm",
            "CREATE TRIGGER ir_fault BEFORE INSERT ON event WHEN NEW.operation='ARMED' BEGIN SELECT RAISE(ABORT,'SYNTHETIC_ARM_FAULT'); END;",
        ),
        (
            "partial",
            "CREATE TRIGGER ir_fault BEFORE INSERT ON step WHEN NEW.kind='FILE' AND EXISTS(SELECT 1 FROM step) BEGIN SELECT RAISE(ABORT,'SYNTHETIC_PARTIAL_STEP_FAULT'); END;",
        ),
        (
            "side",
            "CREATE TRIGGER ir_fault BEFORE INSERT ON step WHEN NEW.kind='FILE' BEGIN SELECT RAISE(ABORT,'SYNTHETIC_STEP_FAULT'); END;",
        ),
    ] {
        let (mut s, se, ids, c, path, key) = setup(label);
        let scope = s.scope().clone();
        let p = plan(&mut s, &se, &ids, &c);
        commit(&mut s, &se, &p, &ids, &c, 777);
        let inv = s.retirement_preview(&se, &[], &c.utc()).unwrap();
        let mut a = se
            .prepare_profile_action(
                "RETIRE_ASSETS",
                inv,
                &ptds_app::provider_admission::AssetProfile::synthetic(),
                &mut R,
                &ids,
                &c,
            )
            .unwrap();
        let req = a.request().to_string();
        let recovery = DataKey::local(vec![91; 32]).unwrap();
        let journal = path.join(format!("retirement-{req}.sqlite3"));
        let fault = FaultClock {
            journal: journal.clone(),
            sql,
            injected: Cell::new(false),
        };
        let first = s.begin_retirement(&se, &mut a, &recovery, &fault);
        assert!(fault.injected.get());
        let err = first.err().expect("fault must interrupt initial admission");
        let db = rusqlite::Connection::open(&journal).unwrap();
        db.key(None::<&str>, [91u8; 32], false).unwrap();
        let state: String = db
            .query_row("SELECT state FROM terminal", [], |r| r.get(0))
            .unwrap();
        let steps: i64 = db
            .query_row("SELECT count(*) FROM step", [], |r| r.get(0))
            .unwrap();
        let raw: String = db
            .query_row("SELECT inventory FROM terminal", [], |r| r.get(0))
            .unwrap();
        let inventory: Value = serde_json::from_str(&raw).unwrap();
        let missing: Vec<_> = inventory["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| !std::path::Path::new(v["path"].as_str().unwrap()).exists())
            .map(|v| v["path"].clone())
            .collect();
        let original = rusqlite::Connection::open_with_flags(
            format!("file:{}?immutable=1", path.join("space.sqlite3").display()),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
        )
        .unwrap();
        original.key(None::<&str>, [51u8; 32], false).unwrap();
        let original_intent: String = original
            .query_row(
                "SELECT state FROM job WHERE job_id=?1 AND kind='RETIREMENT'",
                [&req],
                |r| r.get(0),
            )
            .unwrap();
        let observations: i64 = original
            .query_row("SELECT count(*) FROM observation", [], |r| r.get(0))
            .unwrap();
        original.close().unwrap();
        assert_eq!(observations, 2);
        assert_eq!(original_intent, "PENDING");
        db.execute_batch("DROP TRIGGER ir_fault").unwrap();
        db.close().unwrap();
        if label == "arm" {
            // Re-inject a failure during resume's own verification/close lifecycle.
            let d = rusqlite::Connection::open(&journal).unwrap();
            d.key(None::<&str>, [91u8; 32], false).unwrap();
            d.execute_batch(sql).unwrap();
            d.close().unwrap();
            assert_eq!(
                ptds_sqlite::Retirement::resume(scope.clone(), &path, &req, &recovery, Some(&key))
                    .err()
                    .unwrap()
                    .code,
                "AUDIT_UNAVAILABLE"
            );
            let d = rusqlite::Connection::open(&journal).unwrap();
            d.key(None::<&str>, [91u8; 32], false).unwrap();
            d.execute_batch("DROP TRIGGER ir_fault").unwrap();
            d.close().unwrap();
        }
        let mut resumed =
            ptds_sqlite::Retirement::resume(scope.clone(), &path, &req, &recovery, Some(&key))
                .unwrap();
        let mut calls = 0;
        let next = resumed.execute(
            &mut |_| {
                calls += 1;
                Ok(())
            },
            &c,
            &|| false,
        );
        let after = resumed.status(&c.utc()).unwrap();
        resumed.close().unwrap();
        let normal_open_error = match Store::open_encrypted(scope.clone(), &path, &key) {
            Ok(s) => {
                s.close().unwrap();
                None
            }
            Err(e) => Some(e.code),
        };
        outcomes.push(json!({"boundary":label,"first_error":err.code,"before_state":state,"recorded_steps":steps,"missing_before_retry":missing,"retry_error":next.as_ref().err().map(|e|e.code),"retry_state":after["state"],"erases":calls,"database_exists":path.join("space.sqlite3").exists(),"request_unchanged":after["request_id"]==req,"original_intent":original_intent,"original_observation_count":observations,"normal_open_error":normal_open_error}));
    }
    println!("AUDIT_EARLY_RETIREMENT {}", json!(outcomes));
    assert!(
        outcomes.iter().all(|v| v["retry_state"] == "COMMITTED"
            && v["request_unchanged"] == true
            && v["erases"] == 1
            && v["database_exists"] == false),
        "committed retirement intent must recover after an early journal write failure, not only after final COMMITTED failure"
    );
}
