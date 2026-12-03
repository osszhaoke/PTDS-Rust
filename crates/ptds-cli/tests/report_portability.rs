#![cfg(feature = "live-oura")]
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use ptds_app::{
    Result, canonical,
    commands::Session,
    connect_contract::{Release, RuntimeAdmission, SignedRelease, hex},
    ports::{Clock, Ids, Review, ReviewKind},
    report,
};
use ptds_sqlite::{HostStorageScope, Store, catalog::reports::payload, encryption::DataKey};
use serde_json::{Value, json};
use std::{cell::Cell, fs, path::PathBuf};

struct TestHost(Cell<u64>);
impl Ids for TestHost {
    fn next(&self) -> Result<String> {
        let value = self.0.get() + 1;
        self.0.set(value);
        Ok(format!("{value:032x}"))
    }
}
impl Clock for TestHost {
    fn millis(&self) -> u64 {
        100
    }
    fn utc(&self) -> String {
        "2026-11-13T00:00:00Z".into()
    }
}
struct Confirm;
impl Review for Confirm {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Ok(ReviewKind::Engineering)
    }
}
fn admission() -> RuntimeAdmission {
    let pkcs = Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(pkcs.as_ref()).unwrap();
    let release = Release {
        format: "PTDS-CONNECT-RELEASE/1".into(),
        build_id: "CONNECT-0.1.0-SYNTHETIC".into(),
        environment: "SYNTHETIC_TEST".into(),
        app_policy: serde_json::from_str(include_str!(
            "../../../tests/fixtures/connect/provider-apps.json"
        ))
        .unwrap(),
        issued_unix: "1794480000".into(),
        expires_unix: "1825929600".into(),
        new_access_enabled: true,
        auth_origin: "http://127.0.0.1:18471".into(),
        vendor_origin: "http://127.0.0.1:18472".into(),
    };
    let signature = hex(key
        .sign(&canonical::bytes(&canonical::value(&release).unwrap()).unwrap())
        .as_ref());
    RuntimeAdmission::engineering(
        &serde_json::to_vec(&SignedRelease { release, signature }).unwrap(),
        key.public_key().as_ref(),
        &"b".repeat(32),
        1794528000,
    )
    .unwrap()
}
fn selection(doc: &Value) -> Value {
    let mut texts = serde_json::Map::new();
    for p in doc["pages"].as_array().unwrap() {
        for (kind, prop) in [("dates", "raw"), ("notes", "text")] {
            for (i, t) in p[kind].as_array().unwrap().iter().enumerate() {
                texts.insert(
                    format!("{}.{kind}.{i}", p["number"].as_str().unwrap()),
                    t[prop].clone(),
                );
            }
        }
    }
    let rows=doc["rows"].as_array().unwrap().iter().enumerate().map(|(i,r)|json!({"key":r["key"],"included":i!=2,"fields":r["fields"],"exam_date":"2026-11-18"})).collect::<Vec<_>>();
    json!({"texts":texts,"rows":rows})
}
#[test]
fn portable_source_revision_and_independent_restore_recheck_authority() {
    let root = std::env::var_os("PTDS_REPORT_TEST_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::temp_dir().join(format!("ptds-reviewed-report-{}", std::process::id()))
        });
    assert!(!root.exists());
    fs::create_dir(&root).unwrap();
    let root = root.canonicalize().unwrap();
    for name in ["fixtures", "spaces", "exports", "backups"] {
        fs::create_dir(root.join(name)).unwrap();
    }
    let h = TestHost(Cell::new(10));
    let a = admission();
    let scope = HostStorageScope::connect_synthetic(&root)
        .unwrap()
        .with_runtime(&a, &h)
        .unwrap();
    let path = scope.target("spaces", "source").unwrap();
    let se = Session::new_in_branch(
        h.next().unwrap(),
        h.next().unwrap(),
        h.next().unwrap(),
        1,
        &h,
    )
    .unwrap();
    let mut create = se
        .prepare_profile_action(
            "CREATE_SPACE",
            json!({"target":path}),
            &a.profile(),
            &mut Confirm,
            &h,
            &h,
        )
        .unwrap();
    let local = DataKey::local(vec![31; 32]).unwrap();
    let mut store =
        Store::create_admitted(scope.clone(), &path, &h, &local, &se, &mut create, &h).unwrap();
    let session = store.local_host_ui_session(&h).unwrap();
    let raw = include_bytes!("../../../tests/fixtures/report/artificial.pdf");
    let doc: Value = serde_json::from_slice(include_bytes!(
        "../../../tests/fixtures/report/artificial.json"
    ))
    .unwrap();
    let selected = selection(&doc);
    let p = payload(&doc, "paper.pdf", &selected, None, None).unwrap();
    let mut save = session
        .prepare_action(report::IMPORT, p, &mut Confirm, &h, &h)
        .unwrap();
    assert_eq!(
        store
            .commit_report(&session, &mut save, Some((raw, &doc)), &h, &|| true)
            .unwrap_err()
            .code,
        "CANCELLED_NOT_COMMITTED"
    );
    let receipt = store
        .commit_report(&session, &mut save, Some((raw, &doc)), &h, &|| false)
        .unwrap();
    let id = &receipt.source_id;
    assert_eq!(id, &receipt.request_id);
    assert_eq!(
        store
            .commit_report(&session, &mut save, Some((raw, &doc)), &h, &|| false)
            .unwrap(),
        receipt
    );
    let mut changed = selected.clone();
    changed["rows"][0]["fields"]["result"] = json!("42.10");
    changed["marks"] = json!([{"page":"1","box":["7400","7200","9120","7670"]}]);
    let mut outside = changed.clone();
    outside["marks"][0]["page"] = json!("99");
    assert!(payload(&doc,"paper.pdf",&outside,Some(id),Some(id)).is_err());
    let p = payload(&doc, "paper.pdf", &changed, Some(id), Some(id)).unwrap();
    let mut amend = session
        .prepare_action(report::AMEND, p.clone(), &mut Confirm, &h, &h)
        .unwrap();
    let mut stale = session
        .prepare_action(report::AMEND, p, &mut Confirm, &h, &h)
        .unwrap();
    let update = store
        .commit_report(&session, &mut amend, None, &h, &|| false)
        .unwrap();
    assert_eq!(&update.source_id, id);
    assert_eq!(
        store
            .commit_report(&session, &mut stale, None, &h, &|| false)
            .unwrap_err()
            .code,
        "VERSION_CONFLICT"
    );
    let inspect = |s: &mut Store, se: &Session| {
        let detail = s.catalog_detail(se, id, 0, &h.utc()).unwrap();
        assert_eq!(detail["report"]["document"], doc);
        assert_eq!(detail["report"]["history"][0]["review"], changed);
        assert_eq!(detail["report"]["history"][1]["review"], selected);
        assert_eq!(s.report_media(se, id, &h.utc()).unwrap(), raw);
    };
    inspect(&mut store, &session);
    let package = scope.target("exports", "portable").unwrap();
    let backup = scope.target("backups", "encrypted").unwrap();
    let portable_key =
        DataKey::recovery_phrase(b"public-artificial-phrase-for-portable-report-proof".to_vec())
            .unwrap();
    let restored_key = DataKey::local(vec![34; 32]).unwrap();
    for (kind, place, key) in [
        ("EXPORT_JSON", &package, None),
        ("BACKUP", &backup, Some(&portable_key)),
    ] {
        ptds_cli::oura_assets::deliver(
            &mut store,
            &session,
            kind,
            place,
            key,
            &mut Confirm,
            &h,
            &h,
            &|| false,
        )
        .unwrap();
    }
    assert_eq!(
        fs::read(package.join(format!("originals/{id}.bin"))).unwrap(),
        raw
    );
    let exported: Value =
        serde_json::from_slice(&fs::read(package.join("data.json")).unwrap()).unwrap();
    assert_eq!(exported["sources"][0]["report"], doc);
    for expected in [&changed, &selected] {
        assert!(
            exported["confirmations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["payload"]["review"] == *expected)
        );
    }
    let restore = scope.target("spaces", "restored").unwrap();
    let manifest = ptds_cli::oura_assets::read_manifest(&scope, &backup, &|| false).unwrap();
    let mut action=session.prepare_action("RESTORE",json!({"target":restore,"manifest_sha256":canonical::sha256(&manifest),"scope":"COMPLETE_SPACE",
        "isolated_branch":true}),&mut Confirm,&h,&h).unwrap();
    assert!(
        Store::restore_encrypted(
            scope.clone(),
            &backup,
            &restore,
            &session,
            &mut action,
            &h,
            &|| false,
            &local,
            &restored_key
        )
        .is_err()
    );
    assert!(!restore.exists());
    Store::restore_encrypted(
        scope.clone(),
        &backup,
        &restore,
        &session,
        &mut action,
        &h,
        &|| false,
        &portable_key,
        &restored_key,
    )
    .unwrap();
    let mut restored = Store::open_encrypted(scope.clone(), &restore, &restored_key).unwrap();
    assert!(restored.report_media(&session, id, &h.utc()).is_err());
    let mut current = restored.local_host_ui_session(&h).unwrap();
    assert_ne!(
        current.context().unwrap().branch,
        session.context().unwrap().branch
    );
    inspect(&mut restored, &current);
    current.revoke();
    assert!(restored.report_media(&current, id, &h.utc()).is_err());
    restored.close().unwrap();
    store.close().unwrap();
    println!(
        "Confirmed report, selected/excluded fields, corrected revision, replay, export with original, encrypted independent restore, old/revoked session refusal: {id}"
    );
}
