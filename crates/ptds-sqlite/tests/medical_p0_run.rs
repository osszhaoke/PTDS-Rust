//! Reopen a *copy* of the named native synthetic fixture, restore it under an independent key,
//! and exercise publication controls through the same Store methods as the desktop.
use ptds_app::{
    Result, canonical,
    ports::{Clock, Ids, Review, ReviewKind},
};
use ptds_sqlite::{HostStorageScope, Store, encryption::DataKey};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
struct Sequence(AtomicU64);
impl Ids for Sequence {
    fn next(&self) -> Result<String> {
        Ok(format!(
            "cafe{:028x}",
            self.0.fetch_add(1, Ordering::Relaxed)
        ))
    }
}
struct TestClock;
impl Clock for TestClock {
    fn millis(&self) -> u64 {
        42
    }
    fn utc(&self) -> String {
        "2026-11-28T06:00:00Z".into()
    }
}
struct Accept;
impl Review for Accept {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Ok(ReviewKind::Engineering)
    }
}

#[test]
#[ignore = "requires a closed, build-bound P0 synthetic fixture supplied by tests runner"]
fn independent_key_restore_and_snapshot_transitions() {
    let root = PathBuf::from(std::env::var("PTDS_P0_RUN_COPY").expect("copy root required"));
    assert!(
        root.is_dir()
            && root
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("p0-fixture-copy-")
    );
    let source = HostStorageScope::connect_synthetic(&root).unwrap();
    let path = source.target("spaces", "local-assets").unwrap();
    let secret = DataKey::local(fs::read(root.join("fixtures/fixture-key")).unwrap()).unwrap();
    let ids = Sequence(AtomicU64::new(70000));
    let clock = TestClock;
    let day = "2026-06-12";
    let mut st = Store::open_encrypted(source.clone(), &path, &secret).unwrap();
    let mut session = st.local_host_ui_session(&ids).unwrap();
    let run = st.medical_results(&session, day, &clock.utc()).unwrap();
    let probe = rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
    probe.key(None::<&str>, fs::read(root.join("fixtures/fixture-key")).unwrap(), false).unwrap();
    let selection: String = probe.query_row(
        "SELECT json_extract(body,'$.selection') FROM clinical_resource_set WHERE resource_digest=(SELECT resource_digest FROM clinical_active_resources WHERE resource_slot='RULES')",
        [], |r| r.get(0)).unwrap();
    assert_eq!(run["state"], if selection == "P0-DAILY-SELECTION/1" { "STALE" } else { "PUBLISHED" });
    let original = run["view"]["results"]["R1"]["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["metric"] == "FERRITIN")
        .unwrap()["refs"][0]["original"]
        .as_str()
        .unwrap()
        .to_owned();
    let status = st.request_status(&session, &original, &clock.utc()).expect("recover committed report by original request");
    assert_eq!(status["state"], "COMMITTED");
    assert_eq!(status["receipt"]["request_id"], original);
    let mut delivery = st.catalog_delivery(&session, &clock.utc()).unwrap();
    if delivery.is_null() {
        let ticket = ids.next().unwrap();
        st.track_catalog_delivery(&session, Some(&ticket), "P0_IMPORT_AND_ADOPT", &original, &original).unwrap();
        delivery = st.catalog_delivery(&session, &clock.utc()).unwrap();
    }
    assert_eq!(delivery["state"], "COMMITTED");
    assert_eq!(delivery["request"], original);
    let ticket = delivery["ticket"].as_str().unwrap();
    assert!(st.acknowledge_catalog_delivery(&session, &original, &ids.next().unwrap(), &clock.utc()).is_err());
    st.acknowledge_catalog_delivery(&session, &original, ticket, &clock.utc()).unwrap();
    assert!(st.catalog_delivery(&session, &clock.utc()).unwrap().is_null());
    let snapshot = st
        .prepare_medical_run(&session, &ids.next().unwrap(), day, &clock.utc())
        .unwrap();
    assert_eq!(
        st.finish_medical_run(&session, snapshot, "2026-06-13", &|| false)
            .unwrap_err()
            .code,
        "STALE"
    );
    let snapshot = st
        .prepare_medical_run(&session, &ids.next().unwrap(), day, &clock.utc())
        .unwrap();
    assert_eq!(
        st.finish_medical_run(&session, snapshot, day, &|| true)
            .unwrap_err()
            .code,
        "CANCELLED"
    );
    let snapshot = st
        .prepare_medical_run(&session, &ids.next().unwrap(), day, &clock.utc())
        .unwrap();
    // An independent synthetic writer switches a resource pointer at unchanged data revision.
    let original_resource: String = probe
        .query_row(
            "SELECT resource_digest FROM clinical_active_resources WHERE resource_slot='RULES'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let tx = probe.unchecked_transaction().unwrap();
    tx.execute("UPDATE clinical_active_resources SET resource_digest=(SELECT resource_digest FROM clinical_active_resources WHERE resource_slot='NORMALIZATION') WHERE resource_slot='RULES'",[]).unwrap();
    tx.commit().unwrap();
    assert_eq!(
        st.finish_medical_run(&session, snapshot, day, &|| false)
            .unwrap_err()
            .code,
        "STALE"
    );
    probe
        .execute(
            "UPDATE clinical_active_resources SET resource_digest=?1 WHERE resource_slot='RULES'",
            [original_resource],
        )
        .unwrap();
    drop(probe);
    let snapshot = st
        .prepare_medical_run(&session, &ids.next().unwrap(), day, &clock.utc())
        .unwrap();
    st.revoke(&mut session, &clock.utc()).unwrap();
    session = st.local_host_ui_session(&ids).unwrap();
    assert_eq!(
        st.finish_medical_run(&session, snapshot, day, &|| false)
            .unwrap_err()
            .code,
        "CANCELLED"
    );
    assert_eq!(
        st.medical_results(&session, day, &clock.utc()).unwrap()["id"],
        run["id"]
    );
    let next_day = "2026-06-13";
    let snapshot = st
        .prepare_medical_run(&session, &ids.next().unwrap(), next_day, &clock.utc())
        .unwrap();
    let blank = st
        .finish_medical_run(&session, snapshot, next_day, &|| false)
        .unwrap();
    assert_eq!(blank["view"]["results"]["R1"]["status"], "INDETERMINATE");
    assert_eq!(
        st.medical_days(&session, &clock.utc()).unwrap(),
        [next_day, day]
    );

    let backup = source.target("backups", "p0").unwrap();
    let mut action=session.prepare_action("BACKUP",json!({"scope":"COMPLETE_SPACE","target":backup.to_str().unwrap(),
        "data_revision":st.revision_for_confirmation().unwrap(),"history_revision":st.history_for_confirmation().unwrap()}),&mut Accept,&ids,&clock).unwrap();
    let m = st.begin_maintenance(&session, &mut action, &clock).unwrap();
    assert_eq!(
        st.maintenance_page(&m, "clinical_observation_version", 0)
            .unwrap()
            .len(),
        19
    );
    assert_eq!(st.maintenance_page(&m, "clinical_run", 0).unwrap().len(), 2);
    let stage = root.join("backups").join(format!(".partial-{}", m.id()));
    fs::create_dir(&stage).unwrap();
    let key =
        DataKey::recovery_phrase(b"P0 SYNTHETIC test portable recovery phrase".to_vec()).unwrap();
    let manifest = st.backup_encrypted(&m, &stage, &|| false, &key).unwrap();
    assert_eq!(manifest["schema"], "13");
    let bytes = canonical::bytes(&manifest).unwrap();
    fs::write(stage.join("manifest.json"), &bytes).unwrap();
    fs::rename(&stage, &backup).unwrap();
    st.finish_maintenance(
        m,
        "PUBLISHED",
        Some(&canonical::digest("export/1", &manifest).unwrap()),
    )
    .unwrap();
    let target = source.target("spaces", "restored-p0").unwrap();
    let local = DataKey::local(vec![77; 32]).unwrap();
    let prepare = |se: &ptds_app::commands::Session, manifest: &Value| {
        se.prepare_action("RESTORE",
        json!({"target":target.to_str().unwrap(),"scope":"COMPLETE_SPACE","manifest_sha256":canonical::sha256(&canonical::bytes(manifest).unwrap())}),&mut Accept,&ids,&clock).unwrap()
    };
    let mut action = prepare(&session, &manifest);
    assert!(
        Store::restore_encrypted(
            source.clone(),
            &backup,
            &target,
            &session,
            &mut action,
            &clock,
            &|| false,
            &local,
            &local
        )
        .is_err()
    );
    assert!(!target.exists());
    Store::restore_encrypted(
        source.clone(),
        &backup,
        &target,
        &session,
        &mut action,
        &clock,
        &|| false,
        &key,
        &local,
    )
    .unwrap();
    let mut restored = Store::open_encrypted(source.clone(), &target, &local).unwrap();
    let se = restored.local_host_ui_session(&ids).unwrap();
    assert_ne!(
        session.context().unwrap().branch,
        se.context().unwrap().branch
    );
    let detail = restored
        .catalog_detail(&se, &original, 0, &clock.utc())
        .unwrap();
    assert_eq!(
        detail["report"]["observations"].as_array().unwrap().len(),
        19
    );
    let prior = restored.medical_results(&se, day, &clock.utc()).unwrap();
    assert_eq!(prior["state"], "HISTORICAL");
    assert_eq!(prior["id"], run["id"]);
    assert_eq!(prior["view"], run["view"]);
    let snapshot = restored
        .prepare_medical_run(&se, &ids.next().unwrap(), day, &clock.utc())
        .unwrap();
    let current = restored
        .finish_medical_run(&se, snapshot, day, &|| false)
        .unwrap();
    assert_ne!(current["id"], prior["id"]);
    assert_eq!(current["state"], "PUBLISHED");
    assert_eq!(current["view"], prior["view"]);
    println!(
        "Synthetic restore original={} prior={} new={} observations=19",
        original, prior["id"], current["id"]
    );
    let snapshot = restored
        .prepare_medical_run(&se, &ids.next().unwrap(), day, &clock.utc())
        .unwrap();
    let doc = &detail["report"]["document"];
    let mut review = detail["report"]["history"][0]["review"].clone();
    review["rows"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["key"] == "3.1")
        .unwrap()["fields"]["result"] = json!("450");
    let payload = ptds_sqlite::catalog::reports::payload(
        doc,
        detail["title"].as_str().unwrap(),
        &review,
        Some(&original),
        detail["latest"].as_str(),
    )
    .unwrap();
    let mut amend = se
        .prepare_action("AMEND_REPORT", payload, &mut Accept, &ids, &clock)
        .unwrap();
    restored
        .commit_report(&se, &mut amend, None, &clock, &|| false)
        .unwrap();
    assert_eq!(
        restored
            .finish_medical_run(&se, snapshot, day, &|| false)
            .unwrap_err()
            .code,
        "STALE"
    );
    let valid = restored
        .prepare_medical_run(&se, &ids.next().unwrap(), day, &clock.utc())
        .unwrap();
    let changed = restored
        .finish_medical_run(&se, valid, day, &|| false)
        .unwrap();
    assert_eq!(changed["view"]["results"]["R1"]["status"], "INDETERMINATE");
    let selected = changed["view"]["inputs"].as_array().unwrap();
    assert_eq!(
        selected
            .iter()
            .filter(|i| i["reason"] == "EVIDENCE_SUPERSEDED")
            .count(),
        1
    );
    restored.close().unwrap();
    let reopened = Store::open_encrypted(source, &target, &local).unwrap();
    reopened.close().unwrap();
    st.close().unwrap();
}
