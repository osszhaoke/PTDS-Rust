#![cfg(feature = "storage")]
#[path = "../src/files.rs"]
pub mod files;
#[path = "../src/oura.rs"]
pub mod oura;
#[path = "../src/oura_credentials.rs"]
pub mod oura_credentials;
#[path = "../src/oura_http.rs"]
pub mod oura_http;
#[path = "../src/terminal.rs"]
pub mod terminal;
use ptds_app::{
    Result, canonical,
    ports::{Clock, Ids, PackageSink, Review, ReviewKind},
    provider_api::Window,
};
use ptds_sqlite::{HostStorageScope, Store, encryption::DataKey, export::ExportRead};
use serde_json::json;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
struct I(AtomicU64);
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
fn test_scope() -> HostStorageScope {
    let root = std::path::Path::new(
        "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/completion-20261112-r01",
    );
    for category in ["spaces", "backups", "exports", "fixtures"] {
        std::fs::create_dir_all(root.join(category)).unwrap();
    }
    HostStorageScope::o3_synthetic(root).unwrap()
}
fn create(
    scope: HostStorageScope,
    target: &std::path::Path,
    ids: &I,
    key: &DataKey,
) -> Result<Store> {
    let se =
        ptds_app::commands::Session::new_in_branch(ids.next()?, ids.next()?, ids.next()?, 1, ids)?;
    let mut a = se.prepare_profile_action(
        "CREATE_SPACE",
        json!({"target":target.to_str().unwrap()}),
        &ptds_app::provider_admission::AssetProfile::synthetic(),
        &mut R,
        ids,
        &C,
    )?;
    Store::create_admitted(scope, target, ids, key, &se, &mut a, &C)
}
#[test]
fn non_cli_full_synthetic_journey_export_backup_restore_reopen() {
    let scope = test_scope();
    let label = format!("ofx25-{}-journey", std::process::id().to_string());
    let path = scope.target("spaces", &label).unwrap();
    let ids = I(AtomicU64::new(1000));
    let key = DataKey::local(vec![31; 32]).unwrap();
    let mut s = create(scope.clone(), &path, &ids, &key).unwrap();
    let se = s.session(&ids).unwrap();
    let mut service = oura::Ingest::default();
    let window = Window {
        start_day: "2026-11-05".into(),
        end_day: "2026-11-11".into(),
        last_completed_vendor_day: "2026-11-11".into(),
    };
    assert_eq!(
        service
            .start(&mut s, &se, window, &mut R, &ids, &C)
            .unwrap()["state"],
        "COMMITTED"
    );
    let bytes = include_bytes!("../../../tests/fixtures/r02/oura-provider.json");
    let receipt = service
        .sync(
            &mut s,
            &se,
            &mut oura::Fixture::parse(bytes).unwrap(),
            &ids,
            &C,
            &|| false,
        )
        .unwrap();
    assert_eq!(receipt["state"], "COMMITTED");
    assert_eq!(receipt["receipt"]["record_count"], "4");
    assert_eq!(service.query(&mut s, &se, &C).unwrap(), receipt);
    let rows = s.page(&se, 0, &C.utc()).unwrap();
    assert_eq!(rows.len(), 4);
    for row in &rows {
        let source = s.source(&se, &row.source_id, &C.utc()).unwrap();
        assert_eq!(source.metadata["source_kind"], "PROVIDER_API");
        assert!(source.original.is_some());
    }
    let snapshot = s.capture(&se, None, &ids, &C).unwrap();
    let run = ptds_app::compute::calculate(&snapshot, &|| false).unwrap();
    s.publish(&se, &snapshot, run, &|| false).unwrap();
    let target = scope.target("exports", &label).unwrap();
    let mut action=se.prepare_action("EXPORT_JSON",json!({"scope":"COMPLETE_SPACE","target":target.to_str().unwrap(),"data_revision":s.revision_for_confirmation().unwrap(),"history_revision":s.history_for_confirmation().unwrap()}),&mut R,&ids,&C).unwrap();
    let m = s.begin_maintenance(&se, &mut action, &C).unwrap();
    let mut sink = files::Staging::new(scope.clone(), &target, m.id()).unwrap();
    let manifest = ptds_app::export::package(
        &mut ExportRead {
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
    let md = canonical::digest("export/1", &manifest).unwrap();
    sink.publish(&manifest, &|| false, &mut |publish| {
        s.maintenance_metadata(&m)?;
        publish()
    })
    .unwrap();
    s.finish_maintenance(m, "PUBLISHED", Some(&md)).unwrap();
    let backup = scope.target("backups", &label).unwrap();
    let portable = oura_credentials::synthetic_recovery_key().unwrap();
    let mut action=se.prepare_action("BACKUP",json!({"scope":"COMPLETE_SPACE","target":backup.to_str().unwrap(),"data_revision":s.revision_for_confirmation().unwrap(),"history_revision":s.history_for_confirmation().unwrap()}),&mut R,&ids,&C).unwrap();
    let m = s.begin_maintenance(&se, &mut action, &C).unwrap();
    let mut sink = files::Staging::new(scope.clone(), &backup, m.id()).unwrap();
    let b = s
        .backup_encrypted(&m, &sink.directory, &|| false, &portable)
        .unwrap();
    let bbytes = canonical::bytes(&b).unwrap();
    sink.start("manifest.json").unwrap();
    sink.write(&bbytes).unwrap();
    sink.finish().unwrap();
    sink.publish(&b, &|| false, &mut |publish| {
        s.maintenance_metadata(&m)?;
        publish()
    })
    .unwrap();
    s.finish_maintenance(
        m,
        "PUBLISHED",
        Some(&canonical::digest("export/1", &b).unwrap()),
    )
    .unwrap();
    let restore = scope.target("spaces", &format!("r-{label}")).unwrap();
    let newkey = DataKey::local(vec![32; 32]).unwrap();
    let mut action=se.prepare_action("RESTORE",json!({"target":restore.to_str().unwrap(),"manifest_sha256":canonical::sha256(&bbytes)}),&mut R,&ids,&C).unwrap();
    Store::restore_encrypted(
        scope.clone(),
        &backup,
        &restore,
        &se,
        &mut action,
        &C,
        &|| false,
        &portable,
        &newkey,
    )
    .unwrap();
    let mut restored = Store::open_encrypted(scope.clone(), &restore, &newkey).unwrap();
    let rs = restored.session(&ids).unwrap();
    assert_eq!(restored.page(&rs, 0, &C.utc()).unwrap().len(), 4);
    assert_ne!(rs.context().unwrap().branch, se.context().unwrap().branch);
    assert_eq!(
        restored
            .request_status(&rs, receipt["request_id"].as_str().unwrap(), &C.utc())
            .unwrap(),
        receipt
    );
    restored.close().unwrap();
    service
        .change(&mut s, &se, "GRANT_PAUSE", &mut R, &ids, &C)
        .unwrap();
    assert!(
        service
            .sync(
                &mut s,
                &se,
                &mut oura::Fixture::parse(bytes).unwrap(),
                &ids,
                &C,
                &|| false
            )
            .is_err()
    );
    service
        .change(&mut s, &se, "GRANT_REVOKE", &mut R, &ids, &C)
        .unwrap();
    s.close().unwrap();
    let mut reopened = Store::open_encrypted(scope, &path, &key).unwrap();
    let rs = reopened.session(&ids).unwrap();
    assert_eq!(reopened.page(&rs, 0, &C.utc()).unwrap().len(), 4);
    assert_eq!(
        reopened
            .request_status(&rs, receipt["request_id"].as_str().unwrap(), &C.utc())
            .unwrap(),
        receipt
    );
    assert_eq!(
        oura::Ingest::default().status()["state"],
        "NO_LOCAL_PERMISSION"
    );
    reopened.close().unwrap();
    let out =
        PathBuf::from("/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/completion-20261112-r01/fixtures")
            .join(format!("{label}-result.json"));
    std::fs::write(out,serde_json::to_vec(&json!({"status":"ENGINEERING_PASS","export":target,"backup":backup,"restore":restore,"space":path,"trusted_publication_digest":md,"receipt":receipt,"process_exit":"NOT_ASSERTED_BY_STORE_OBJECT_TEST"})).unwrap()).unwrap();
}
#[test]
fn bounded_n_10n_provider_latency_and_cancellation() {
    let mut samples = Vec::new();
    for n in [200usize, 2000usize] {
        let scope = test_scope();
        let label = format!(
            "scale-{n}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let path = scope.target("spaces", &label).unwrap();
        let ids = I(AtomicU64::new(100));
        let mut store = create(
            scope.clone(),
            &path,
            &ids,
            &DataKey::local(vec![75; 32]).unwrap(),
        )
        .unwrap();
        let se = store.session(&ids).unwrap();
        let mut ingest = oura::Ingest::default();
        ingest
            .start(
                &mut store,
                &se,
                Window {
                    start_day: "2026-11-05".into(),
                    end_day: "2026-11-11".into(),
                    last_completed_vendor_day: "2026-11-11".into(),
                },
                &mut R,
                &ids,
                &C,
            )
            .unwrap();
        let activity=(0..n).map(|i|json!({"id":format!("SYN-{i}"),"day":"2026-11-10","steps":1025,"timestamp":"2026-11-10T00:00:00+08:00"})).collect::<Vec<_>>();
        let raw = serde_json::to_string(&json!({"data":activity,"next_token":null})).unwrap();
        let length = raw.len();
        let fixture=canonical::bytes(&json!({"format":"PTDS-OURA-SYNTHETIC-FIXTURE/1","nature":"SYNTHETIC","pages":[{"collection":"daily_activity","requested_cursor":null,"raw":raw},{"collection":"sleep","requested_cursor":null,"raw":"{\"data\":[],\"next_token\":null}"}]})).unwrap();
        let start = std::time::Instant::now();
        let result = ingest
            .sync(
                &mut store,
                &se,
                &mut oura::Fixture::parse(&fixture).unwrap(),
                &ids,
                &C,
                &|| false,
            )
            .unwrap();
        let elapsed = start.elapsed().as_micros();
        assert_eq!(result["receipt"]["record_count"], n.to_string());
        let cancel = std::time::Instant::now();
        assert!(
            ingest
                .sync(
                    &mut store,
                    &se,
                    &mut oura::Fixture::parse(&fixture).unwrap(),
                    &ids,
                    &C,
                    &|| true
                )
                .is_err()
        );
        let cancel_us = cancel.elapsed().as_micros();
        assert_eq!(
            ingest.query(&mut store, &se, &C).unwrap()["state"],
            "CANCELLED"
        );
        let size = std::fs::read_dir(&path)
            .unwrap()
            .map(|p| p.unwrap().metadata().unwrap().len())
            .sum::<u64>();
        store.close().unwrap();
        samples.push(json!({"records":n.to_string(),"projected_bytes":length.to_string(),"fetch_and_commit_us":elapsed.to_string(),"cancel_us":cancel_us.to_string(),"space_file_bytes_before_close":size.to_string(),"build":"debug","scope":"synthetic_single_foreground_owner"}));
    }
    let root = PathBuf::from(
        "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/completion-20261112-r01/fixtures",
    );
    let output = root.join(format!(
        "scale-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(output,serde_json::to_vec(&json!({"samples":samples,"memory":"external_process_measurement_required","target_pass":"NO_UNMEASURED_TARGET_CLAIM"})).unwrap()).unwrap();
}

fn daily_fixture(day: &str, value: u32) -> oura::Fixture {
    let activity=serde_json::to_string(&json!({"data":[{"id":format!("SYN-A-{day}"),"day":day,"steps":value,"timestamp":format!("{day}T12:00:00+08:00")}],"next_token":null})).unwrap();
    let sleep=serde_json::to_string(&json!({"data":[{"id":format!("SYN-S-{day}"),"day":day,"total_sleep_duration":3600,"bedtime_start":format!("{day}T01:00:00+08:00"),"bedtime_end":format!("{day}T02:00:00+08:00"),"type":"long_sleep"}],"next_token":null})).unwrap();
    oura::Fixture::parse(&canonical::bytes(&json!({"format":"PTDS-OURA-SYNTHETIC-FIXTURE/1","nature":"SYNTHETIC","pages":[{"collection":"daily_activity","requested_cursor":null,"raw":activity},{"collection":"sleep","requested_cursor":null,"raw":sleep}]})).unwrap()).unwrap()
}
fn history(flow: &mut ptds_cli::oura_flow::Flow) -> Vec<serde_json::Value> {
    let mut cursor = flow.store.begin_history(&flow.session, &C.utc()).unwrap();
    let mut rows = Vec::new();
    loop {
        let page = flow
            .store
            .history_page(&flow.session, &mut cursor, &C.utc())
            .unwrap();
        rows.extend(page["rows"].as_array().unwrap().iter().cloned());
        if page["end"] == true {
            break;
        }
    }
    rows
}
#[test]
fn o3_long_term_365_and_3650_daily_windows() {
    use ptds_cli::{oura_assets::deliver, oura_flow::Flow};
    for n in [365, 3650] {
        let scope = test_scope();
        let label = format!("o3-days-{n}-{}", std::process::id());
        let path = scope.target("spaces", &label).unwrap();
        let ids = I(AtomicU64::new(
            (u64::from(std::process::id()) << 32) | ((n as u64) << 16),
        ));
        let key = DataKey::local(vec![65; 32]).unwrap();
        let mut flow = Flow::create(scope.clone(), &path, &key, &mut R, &ids, &C).unwrap();
        let connection = ids.next().unwrap();
        let mut day = ptds_app::provider_api::date("2010-01-01").unwrap();
        let start = std::time::Instant::now();
        let mut first = None;
        let mut duplicate_windows = 0;
        let mut revision_windows = 0;
        for i in 0..n {
            let d = day.to_string();
            let w = Window {
                start_day: d.clone(),
                end_day: d.clone(),
                last_completed_vendor_day: d.clone(),
            };
            flow.allow(&connection, "1", w, &mut R, &ids, &C).unwrap();
            let receipt = flow
                .sync(&mut daily_fixture(&d, 1000), &ids, &C, &|| false)
                .unwrap();
            assert_eq!(
                receipt["receipt"]["observations"].as_array().unwrap().len(),
                2
            );
            if first.is_none() {
                first = Some(receipt);
            }
            if i % 30 == 0 {
                let duplicate = flow
                    .sync(&mut daily_fixture(&d, 1000), &ids, &C, &|| false)
                    .unwrap();
                assert_eq!(duplicate["receipt"]["observations"], json!([]));
                duplicate_windows += 1;
                for value in [1500, 1000] {
                    let revised = flow
                        .sync(&mut daily_fixture(&d, value), &ids, &C, &|| false)
                        .unwrap();
                    assert_eq!(
                        revised["receipt"]["observations"].as_array().unwrap().len(),
                        1
                    );
                    revision_windows += 1;
                }
            }
            flow.control("GRANT_REVOKE", &mut R, &ids, &C).unwrap();
            day = day.next_day().unwrap();
        }
        let sync_ms = start.elapsed().as_millis();
        let query_start = std::time::Instant::now();
        let rows = history(&mut flow);
        let query_ms = query_start.elapsed().as_millis();
        assert_eq!(rows.len(), n * 2 + revision_windows);
        let unique = rows
            .iter()
            .map(|r| {
                (
                    r["observation_id"].as_str().unwrap(),
                    r["revision"].as_str().unwrap(),
                )
            })
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(unique.len(), rows.len());
        let target = scope.target("exports", &label).unwrap();
        let export_start = std::time::Instant::now();
        let exported = deliver(
            &mut flow.store,
            &flow.session,
            "EXPORT_JSON",
            &target,
            None,
            &mut R,
            &ids,
            &C,
            &|| false,
        )
        .unwrap();
        let export_ms = export_start.elapsed().as_millis();
        let data = canonical::parse(&std::fs::read(target.join("data.json")).unwrap()).unwrap();
        assert_eq!(data["observations"], json!(rows));
        let original_bytes = data["sources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["byte_length"].as_str().unwrap().parse::<u64>().unwrap())
            .sum::<u64>();
        let manifest =
            canonical::parse(&std::fs::read(target.join("manifest.json")).unwrap()).unwrap();
        let package_bytes = manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["bytes"].as_str().unwrap().parse::<u64>().unwrap())
            .sum::<u64>();
        assert!(package_bytes < ptds_app::export::MAX_PACKAGE);
        let backup = scope.target("backups", &label).unwrap();
        let portable =
            DataKey::recovery_phrase(b"SYNTHETIC O3 long history recovery phrase".to_vec())
                .unwrap();
        let backup_start = std::time::Instant::now();
        deliver(
            &mut flow.store,
            &flow.session,
            "BACKUP",
            &backup,
            Some(&portable),
            &mut R,
            &ids,
            &C,
            &|| false,
        )
        .unwrap();
        let backup_ms = backup_start.elapsed().as_millis();
        let restore = scope.target("spaces", &format!("r-{label}")).unwrap();
        let newkey = DataKey::local(vec![66; 32]).unwrap();
        let bytes = std::fs::read(backup.join("manifest.json")).unwrap();
        let mut a=flow.session.prepare_action("RESTORE",json!({"target":restore.to_str().unwrap(),"manifest_sha256":canonical::sha256(&bytes)}),&mut R,&ids,&C).unwrap();
        let restore_start = std::time::Instant::now();
        Store::restore_encrypted(
            scope.clone(),
            &backup,
            &restore,
            &flow.session,
            &mut a,
            &C,
            &|| false,
            &portable,
            &newkey,
        )
        .unwrap();
        let mut restored = Flow::open(scope.clone(), &restore, &newkey, &ids).unwrap();
        assert_eq!(history(&mut restored), rows);
        assert_eq!(restored.status()["state"], "NO_LOCAL_PERMISSION");
        let restore_ms = restore_start.elapsed().as_millis();
        restored.close().unwrap();
        flow.close().unwrap();
        let mut reopened = Flow::open(scope.clone(), &path, &key, &ids).unwrap();
        assert_eq!(history(&mut reopened), rows);
        let first = first.unwrap();
        assert_eq!(
            reopened
                .store
                .request_status(
                    &reopened.session,
                    first["request_id"].as_str().unwrap(),
                    &C.utc()
                )
                .unwrap(),
            first
        );
        assert!(
            reopened
                .sync(&mut daily_fixture("2010-01-01", 1000), &ids, &C, &|| false)
                .is_err()
        );
        reopened.close().unwrap();
        let stats = json!({"nature":"SYNTHETIC","human":"NOT_RUN","daily_windows":n.to_string(),"duplicate_windows":duplicate_windows.to_string(),"revision_windows":revision_windows.to_string(),"observations":rows.len().to_string(),"provider_pages":data["provider_pages"].as_array().unwrap().len().to_string(),"provider_versions":data["provider_versions"].as_array().unwrap().len().to_string(),"audit_events":data["access_events"].as_array().unwrap().len().to_string(),"raw_bytes":original_bytes.to_string(),"package_bytes":package_bytes.to_string(),"sync_ms":sync_ms.to_string(),"query_ms":query_ms.to_string(),"export_ms":export_ms.to_string(),"backup_ms":backup_ms.to_string(),"restore_ms":restore_ms.to_string(),"export":target,"trusted_publication_digest":exported["manifest_digest"],"backup":backup,"restored":restore,"space":path,"status":"ENGINEERING_PASS","process_exit":"NOT_ASSERTED_BY_STORE_OBJECT_TEST"});
        std::fs::write(
            scope.root().join("fixtures").join(format!("{label}.json")),
            canonical::bytes(&stats).unwrap(),
        )
        .unwrap();
    }
}

// D070: actual service consumers in a newly registered, synthetic-only space.
#[cfg(feature = "live-oura")]
mod m1 {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
    use ptds_app::{Error, Result, canonical, connect_contract::{RuntimeAdmission, Release, SignedRelease, hex}, ports::{Clock, Ids, Review, ReviewKind}, provider_api::{PageRequest, Transport, Window}};
    use ptds_cli::{connect_service::{Authenticator, ConnectService}, oura::Binding, oura_credentials::{Secret, Vault}};
    use ptds_sqlite::HostStorageScope;
    use serde_json::{Value, json};
    use std::{cell::{Cell, RefCell}, collections::BTreeMap, path::PathBuf, rc::Rc};
    struct H(Cell<u64>);
    impl Ids for H { fn next(&self)->Result<String>{let n=self.0.get()+1;self.0.set(n);Ok(format!("{n:032x}"))} }
    impl Clock for H { fn millis(&self)->u64{100} fn utc(&self)->String{"2026-11-13T00:00:00Z".into()} }
    struct Yes;
    impl Review for Yes { fn confirm(&mut self,_:&str,_:&str,_:&str)->Result<ReviewKind>{Ok(ReviewKind::Engineering)} }
    struct No;
    impl Review for No { fn confirm(&mut self,_:&str,_:&str,_:&str)->Result<ReviewKind>{Err(Error::new("CANCELLED"))} }
    #[derive(Default)]
    struct V(Rc<RefCell<BTreeMap<String,Vec<u8>>>>, Cell<bool>);
    impl Vault for V {
        fn load(&self,k:&str)->Result<Secret>{Secret::new(self.0.borrow().get(k).ok_or_else(||Error::new("CREDENTIAL_MISSING"))?.clone())}
        fn save(&mut self,k:&str,v:&Secret)->Result<()>{self.0.borrow_mut().insert(k.into(),v.0.to_vec());Ok(())}
        fn erase(&mut self,k:&str)->Result<()>{
            if self.1.replace(false) { return Err(Error::new("CREDENTIAL_ERASE_UNKNOWN")); }
            self.0.borrow_mut().remove(k);Ok(())
        }
    }
    struct Auth;
    impl Authenticator for Auth {
        fn exchange(&mut self,_:&RuntimeAdmission,_:&Binding,_:&str,_:&dyn Fn()->bool)->Result<oauth2::basic::BasicTokenResponse>{serde_json::from_str(r#"{"access_token":"SYNTHETIC-ACCESS","refresh_token":"SYNTHETIC-REFRESH","token_type":"Bearer","scope":"daily"}"#).map_err(|_|Error::new("FIXTURE"))}
        fn acknowledge(&mut self,_:&str,_:&dyn Fn()->bool)->Result<()>{Ok(())}
    }
    struct Pages { later: bool }
    impl Transport for Pages {
        fn page(&mut self,r:PageRequest<'_>,_:&dyn Fn()->bool)->Result<Vec<u8>>{
            let mut f:Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura.json")).unwrap();
            if self.later {
                for k in ["daily_activity","sleep"] {let row=f[k]["data"][0].clone();f[k]["data"].as_array_mut().unwrap().push(row);f[k]["data"][1]["id"]=json!(format!("later-{k}"));f[k]["data"][1]["day"]=json!("2026-11-13");}
                f["daily_activity"]["data"][1]["timestamp"]=json!("2026-11-13T12:00:00+00:00");
                f["sleep"]["data"][1]["bedtime_start"]=json!("2026-11-13T00:00:00+00:00");
                f["sleep"]["data"][1]["bedtime_end"]=json!("2026-11-13T01:00:00+00:00");
            }
            Ok(serde_json::to_vec(&f[r.collection.label()]).unwrap())
        }
    }
    fn window()->Window {Window{start_day:"2026-11-06".into(),end_day:"2026-11-12".into(),last_completed_vendor_day:"2026-11-12".into()}}
    fn fixture(root:&std::path::Path)->RuntimeAdmission {
        for name in ["spaces","exports","backups","fixtures"] {std::fs::create_dir_all(root.join(name)).unwrap();}
        // Ephemeral test signing key, generated in memory; no production or old private key access.
        let key=Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new()).unwrap();
        let key=Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
        let release=Release{format:"PTDS-CONNECT-RELEASE/1".into(),build_id:"CONNECT-0.1.0-SYNTHETIC".into(),environment:"SYNTHETIC_TEST".into(),app_policy:serde_json::from_str(include_str!("../../../tests/fixtures/connect/provider-apps.json")).unwrap(),issued_unix:"1794480000".into(),expires_unix:"1825929600".into(),new_access_enabled:true,auth_origin:"http://127.0.0.1:18471".into(),vendor_origin:"http://127.0.0.1:18472".into()};
        let signature=hex(key.sign(&canonical::bytes(&canonical::value(&release).unwrap()).unwrap()).as_ref());
        let raw=serde_json::to_vec(&SignedRelease{release,signature}).unwrap();
        std::fs::write(root.join("fixtures/release.json"),&raw).unwrap();
        std::fs::write(root.join("fixtures/public-key.txt"),hex(key.public_key().as_ref())).unwrap();
        RuntimeAdmission::engineering(&raw,key.public_key().as_ref(),&"b".repeat(32),1794528000).unwrap()
    }
    #[test]
    fn dual_callback_browser_explains_decline_and_rejects_invalid_state() {
        use ptds_cli::oura_callback::Callback;
        use std::{io::{Read,Write},net::TcpStream,time::Duration};
        for provider in ["OURA","WHOOP"] {
            for (query, outcome, status, message) in [
                ("state=expected&error=access_denied",Some("CALLBACK_DECLINED"),200,"本次授权已取消"),
                ("state=other&error=access_denied",Some("STATE_BINDING_REJECTED"),400,"无法核对这次授权返回"),
                ("state=expected&code=fiction&error=access_denied",Some("CALLBACK_FORMAT"),400,"无法核对这次授权返回"),
                ("state=expected&code=fiction",None,200,"返回 PTDS 查看连接结果"),
            ] {
                let callback=Callback::bind_provider(0,provider).unwrap();
                let url=oauth2::url::Url::parse(&callback.redirect()).unwrap();
                let handle=std::thread::spawn(move|| {
                    let mut browser=TcpStream::connect(("127.0.0.1",url.port().unwrap())).unwrap();
                    browser.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                    write!(browser,"GET {}?{} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",url.path(),query,url.port().unwrap()).unwrap();
                    let mut response=String::new();
                    browser.take(4096).read_to_string(&mut response).unwrap();
                    response
                });
                let result=callback.receive_oauth(Duration::from_secs(3),&||false,b"expected");
                assert_eq!(result.err().map(|e|e.code),outcome);
                let response=handle.join().unwrap();
                let (headers,body)=response.split_once("\r\n\r\n").unwrap();
                assert!(headers.starts_with(&format!("HTTP/1.1 {status} ")), "browser status for {provider} {outcome:?}");
                assert!(body.contains(message));
                assert!(headers.contains("Content-Type: text/plain; charset=utf-8") && headers.contains("Cache-Control: no-store"));
                assert!(headers.contains(&format!("Content-Length: {}",body.len())));
                assert!(!body.contains("expected") && !body.contains("fiction"));
            }
        }
    }

    #[test]
    fn dual_callback_diagnostic_browser_reports_only_bound_categories() {
        use ptds_cli::oura_callback::Callback;
        use std::{io::{Read, Write}, net::TcpStream, time::Duration};
        let cases = [
            ("state=fixture&code=private-sample&scope=unconfigured", "CALLBACK_SCOPE_NOT_APPROVED", "权限范围"),
            ("state=fixture&error=fixture-vendor-error&error_description=private-sample", "CALLBACK_PROVIDER_ERROR", "授权服务返回错误"),
            ("code=private-sample&iss=fixture-issuer&state=fixture", "CALLBACK_ISSUER_PARAMETER", "签发方字段"),
            ("session_state=private-sample&state=fixture&code=fake", "CALLBACK_SESSION_PARAMETER", "会话字段"),
            ("state=fixture&code=private-sample&fixture_extension=private-value", "CALLBACK_UNEXPECTED_PARAMETER", "附加字段"),
            ("state=other&error=fixture-vendor-error", "STATE_BINDING_REJECTED", "无法核对"),
        ];
        for (query, code, message) in cases {
            let callback = Callback::bind_provider(0, "OURA").unwrap();
            let url = oauth2::url::Url::parse(&callback.redirect()).unwrap();
            let browser = std::thread::spawn(move || {
                let address = format!("127.0.0.1:{}", url.port().unwrap());
                let mut stream = TcpStream::connect(&address).unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                write!(stream, "GET {}?{query} HTTP/1.1\r\nHost: {address}\r\n\r\n", url.path()).unwrap();
                let mut reply = String::new();
                stream.take(8192).read_to_string(&mut reply).unwrap();
                reply
            });
            let outcome = callback.receive_oauth(Duration::from_secs(3), &|| false, b"fixture");
            let reply = browser.join().unwrap();
            let (headers, body) = reply.split_once("\r\n\r\n").unwrap();
            assert!(headers.starts_with("HTTP/1.1 400 "));
            assert!(headers.contains(&format!("Content-Length: {}", body.len())));
            assert!(!body.contains("private-") && !body.contains("fixture"));
            assert_eq!(outcome.err().map(|e| e.code), Some(code));
            assert!(body.contains(message));
        }
    }

    #[test]
    fn dual_native_oauth_uses_sdk_and_vendor_specific_direct_exchange() {
        use ptds_cli::{connect_auth_transport::Browser, connect_local::LocalOAuth};
        use std::{io::{BufRead,BufReader,Read,Write},net::{TcpListener,TcpStream},time::{Duration,Instant}};

        use ptds_app::connect_contract::{OURA_API_PROFILE, OURA_MOI_PROFILE};
        const API: &str = "https://api.ouraring.com";
        const MOI: &str = "https://moi.ouraring.com/oauth/v2/ext/oauth-anonymous";
        struct Consent { provider: &'static str, port: u16, scenario: &'static str, issuer: Option<&'static str> }
        impl Browser for Consent {
            fn open(&mut self, value: &str, _: &dyn Fn()->bool)->Result<()> {
                let url=oauth2::url::Url::parse(value).unwrap();
                assert_eq!(url.host_str(),Some("127.0.0.1"));
                assert_eq!(url.path(),format!("/oauth/{}/authorize",self.provider));
                let q=url.query_pairs().into_owned().collect::<BTreeMap<_,_>>();
                assert_eq!(q["client_id"],format!("SYNTHETIC-{}",self.provider));
                assert_eq!(q["scope"],if self.issuer.is_some() {"extapi:daily"} else if self.provider=="OURA"{"daily"}else{"offline read:sleep"});
                assert_eq!(q["code_challenge_method"],"S256");
                let path=format!("/oauth/{}/callback",self.provider.to_lowercase());
                let address=format!("{}:{}",if self.provider=="OURA"{"localhost"}else{"127.0.0.1"},self.port);
                assert_eq!(q["redirect_uri"],format!("http://{address}{path}"));
                let extra = match self.scenario {
                    "deny" => "error=access_denied",
                    "different-scope" => "code=fiction&scope=other",
                    "provider-error" => "error=server_error",
                    "additional-field" => "code=fiction&sample_detail=fiction",
                    "different-issuer" => "code=fiction&iss=https://other.ptds.invalid/issuer",
                    "trailing-slash" => "code=fiction&iss=https://oura.ptds.invalid/issuer/",
                    "encoded-twice" => "code=fiction&iss=https%253A%252F%252Foura.ptds.invalid%252Fissuer",
                    "two-issuers" => "code=fiction&iss=https://oura.ptds.invalid/issuer&iss=https://oura.ptds.invalid/issuer",
                    "unbound-denial" => "error=access_denied&iss=https://other.ptds.invalid/issuer",
                    "issuer-and-extra" => "code=fiction&iss=https://oura.ptds.invalid/issuer&session_state=fiction",
                    "wrong-state-with-issuer" | "oura-issuer-on-whoop" => "code=fiction&iss=https://oura.ptds.invalid/issuer",
                    "wrong-secret" => "code=fresh-bad-client&scope=daily",
                    "lost-code" => "code=fresh-lost&scope=daily",
                    "allow" if self.provider == "OURA" =>
                        "code=fiction&scope=daily&iss=https%3A%2F%2Foura.ptds.invalid%2Fissuer",
                    _ if self.provider == "OURA" => "code=fiction&scope=daily",
                    _ => "code=fiction",
                };
                let extra = if let Some(issuer) = self.issuer {
                    let other = if issuer == MOI { API } else { MOI };
                    let mut query = extra.replace("scope=daily","scope=extapi%3Adaily")
                        .replace("https%3A%2F%2Foura.ptds.invalid%2Fissuer",issuer)
                        .replace("https://oura.ptds.invalid/issuer",issuer);
                    if !query.contains("iss=") { query.push_str(&format!("&iss={issuer}")); }
                    match self.scenario {
                        "missing-issuer" => "code=fiction".into(),
                        "alternate-issuer" => format!("code=fiction&iss={other}"),
                        "legacy-scope" => format!("code=fiction&scope=daily&iss={issuer}"),
                        "extra-scope" => format!("code=fiction&scope=extapi:daily+email&iss={issuer}"),
                        "allow" if issuer == MOI => format!("code=fiction&iss={issuer}"),
                        _ => query
                    }
                } else { extra.to_string() };
                let actual_state=if matches!(self.scenario,"wrong-state"|"wrong-state-with-issuer") { "SYNTHETIC-wrong-attempt" } else { q["state"].as_str() };
                let path=if self.scenario=="other-provider" {
                    format!("/oauth/{}/callback",if self.provider=="OURA"{"whoop"}else{"oura"})
                } else { path };
                let mut stream=TcpStream::connect(if self.provider=="OURA" && self.scenario=="allow"{format!("[::1]:{}",self.port)}else{format!("127.0.0.1:{}",self.port)}).unwrap();
                let host=if self.scenario=="wrong-host" {format!("localhost.invalid:{}",self.port)}else{address};
                write!(stream,"GET {path}?{extra}&state={} HTTP/1.1\r\nHost: {host}\r\n\r\n",actual_state).unwrap();
                Ok(())
            }
        }
        for (provider,issuer) in [("OURA",None),("WHOOP",None),("OURA",Some(API)),("OURA",Some(MOI))] {
            let fixed = issuer.is_some();
            let moi = issuer == Some(MOI);
            let profile_format = if moi { OURA_MOI_PROFILE } else { OURA_API_PROFILE };
            let expected_class = if moi { "OuraMoi" } else { "OuraApi" };
            let other_class = if moi { "OuraApi" } else { "OuraMoi" };
            let vendor=TcpListener::bind(("127.0.0.1",0)).unwrap();
            let origin=format!("http://{}",vendor.local_addr().unwrap());
            let port=TcpListener::bind(("127.0.0.1",0)).unwrap().local_addr().unwrap().port();
            let mut env:SignedRelease=serde_json::from_str(include_str!("../../../resources/connect/production-profile-template-v4.json")).unwrap();
            let r=&mut env.release;
            r.environment="SYNTHETIC_TEST".into();r.build_id="CONNECT-0.1.0-SYNTHETIC".into();
            r.app_policy.app.version="1".into();r.app_policy.app.app_id="ptds.connect.synthetic".into();
            for p in &mut r.app_policy.app.providers {p.client_id=format!("SYNTHETIC-{}",p.id);p.status="SYNTHETIC_AVAILABLE".into();}
            if fixed {
                r.format=profile_format.into();
                let whoop=r.app_policy.app.providers.iter_mut().find(|p|p.id=="WHOOP").unwrap();
                whoop.status="UNCONFIGURED".into(); whoop.client_id.clear();
            }
            r.auth_origin=format!("http://{}:{port}",if provider=="OURA"{"localhost"}else{"127.0.0.1"});r.vendor_origin=origin;
            let scope=r.app_policy.policy.connection_scope.as_mut().unwrap();scope.service_origin=r.auth_origin.clone();scope.basis_sha256=canonical::sha256(b"synthetic-only");
            r.new_access_enabled=true;r.issued_unix="1794480000".into();r.expires_unix="1825929600".into();
            let key=Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new()).unwrap();
            let key=Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
            env.signature=hex(key.sign(&canonical::bytes(&canonical::value(&env.release).unwrap()).unwrap()).as_ref());
            let admission=RuntimeAdmission::engineering(&serde_json::to_vec(&env).unwrap(),key.public_key().as_ref(),&"b".repeat(32),1794528000).unwrap();
            if fixed {
                let endpoints = admission.release().oauth_targets("OURA").unwrap();
                let expected = if moi {
                    ("https://moi.ouraring.com/oauth/v2/ext/oauth-authorize", "https://moi.ouraring.com/oauth/v2/ext/oauth-token")
                } else {
                    ("https://api.ouraring.com/v2/oauth/authorize", "https://api.ouraring.com/v2/oauth/token")
                };
                assert_eq!(endpoints, expected);
            }
            let root=PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap()).join(format!("local-{provider}-{fixed}-{moi}"));
            for n in ["spaces","exports","backups","fixtures"] {std::fs::create_dir_all(root.join(n)).unwrap();}
            let scope=HostStorageScope::connect_synthetic(&root).unwrap();let target=scope.target("spaces","local").unwrap();
            let h=H(Cell::new(7000));let mut vault=V::default();
            let mut service=ConnectService::create(scope.clone(),&target,admission.clone(),&mut vault,&mut Yes,&h,&h).unwrap();
            service.select_connection(provider).unwrap();
            let client=|scenario|LocalOAuth::new(admission.clone(),provider,Secret::new(b"SYNTHETIC-APP".to_vec()).unwrap(),Box::new(Consent{provider,port,issuer,scenario})).unwrap();
            for (scenario,reason) in [("deny","CALLBACK_DECLINED"),("wrong-state","STATE_BINDING_REJECTED"),("other-provider","CALLBACK_FORMAT"),("wrong-host","CALLBACK_HOST")] {
                assert_eq!(service.authorize(&mut client(scenario),&mut vault,&h,&h,&||false).unwrap_err().code,reason);
                assert_eq!(service.query(&h).unwrap()["result"]["state"],"FAILED");
            }
            if provider == "OURA" {
                for (scenario, reason) in [
                    ("different-scope", "CALLBACK_SCOPE_NOT_APPROVED"),
                    ("provider-error", "CALLBACK_PROVIDER_ERROR"),
                    ("additional-field", "CALLBACK_UNEXPECTED_PARAMETER"),
                    ("different-issuer", "CALLBACK_ISSUER_BINDING"),
                    ("trailing-slash", "CALLBACK_ISSUER_BINDING"),
                    ("encoded-twice", "CALLBACK_ISSUER_BINDING"),
                    ("unbound-denial", "CALLBACK_ISSUER_BINDING"),
                    ("issuer-and-extra", "CALLBACK_SESSION_PARAMETER"),
                ] {
                    let mut oauth = client(scenario);
                    assert_eq!(service.authorize(&mut oauth, &mut vault, &h, &h, &|| false).unwrap_err().code, reason);
                    assert!(oauth.exchange_unsubmitted());
                    let q = service.query_direct(&vault, &h).unwrap();
                    assert_eq!(q["result"]["state"], "FAILED");
                    assert_eq!(q["callback_diagnostic"], json!({"provider":"OURA","request_id":q["result"]["request_id"],"code":reason}));
                    assert_eq!(q["local_assets"], json!({"observations_present":false,"originals_present":false}));
                }
            }
            let invalid = if provider == "OURA" {
                vec![("two-issuers", "CALLBACK_DUPLICATE"), ("wrong-state-with-issuer", "STATE_BINDING_REJECTED")]
            } else {
                vec![("oura-issuer-on-whoop", "CALLBACK_DENIED")]
            };
            for (scenario, reason) in invalid {
                let mut oauth = client(scenario);
                assert_eq!(service.authorize(&mut oauth,&mut vault,&h,&h,&||false).unwrap_err().code,reason);
                assert!(oauth.exchange_unsubmitted());
                let q = service.query_direct(&vault,&h).unwrap();
                assert_eq!(q["result"]["state"],"FAILED");
                assert!(q.get("callback_diagnostic").is_none_or(Value::is_null));
                assert_eq!(q["local_assets"],json!({"observations_present":false,"originals_present":false}));
            }
            assert_eq!(service.query(&h).unwrap()["result"]["state"],"FAILED");
            if fixed {
                for (case, error, issuer, scope) in [
                    ("missing-issuer","CALLBACK_ISSUER_BINDING","Missing","Missing"),
                    ("alternate-issuer","CALLBACK_ISSUER_BINDING",other_class,"Missing"),
                    ("legacy-scope","CALLBACK_SCOPE_NOT_APPROVED",expected_class,"LegacyDaily"),
                    ("extra-scope","CALLBACK_SCOPE_NOT_APPROVED",expected_class,"Multiple"),
                ] {
                    assert_eq!(service.authorize(&mut client(case),&mut vault,&h,&h,&||false).unwrap_err().code,error);
                    let q=service.query_direct(&vault,&h).unwrap();
                    let d=&q["result"]["oauth_diagnostic"];
                    assert_eq!(d["issuer"],issuer);assert_eq!(d["callback_scope"],scope);
                    assert_eq!(d["token_request_started"],false);
                    assert_eq!(q["result"]["state"],"FAILED");
                }
            }
            vendor.set_nonblocking(true).unwrap();
            assert_eq!(vendor.accept().unwrap_err().kind(),std::io::ErrorKind::WouldBlock);
            let worker=std::thread::spawn(move||{
                let cases=if fixed {vec!["wrong","lost-code","legacy-token","missing-token-scope","broad-token","authorization_code","refresh_token","lost-refresh"]} else if provider=="OURA" {vec!["wrong","lost-code","authorization_code","refresh_token","lost-refresh"]} else {vec!["authorization_code","refresh_token"]};
                for case in cases {
                let grant=match case{"wrong"|"lost-code"|"legacy-token"|"missing-token-scope"|"broad-token"=>"authorization_code","lost-refresh"=>"refresh_token",s=>s};
                let deadline=Instant::now()+Duration::from_secs(8);
                let socket=loop {match vendor.accept() {
                    Ok((s,_))=>break s,
                    Err(e) if e.kind()==std::io::ErrorKind::WouldBlock && Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(10)),
                    Err(e)=>panic!("fixture receive: {}",e.kind()),
                }};
                socket.set_nonblocking(false).unwrap();socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut input=BufReader::new(socket);
                let mut line=String::new();input.read_line(&mut line).unwrap();
                assert_eq!(line,format!("POST /oauth/{provider}/token HTTP/1.1\r\n"));
                let mut size=0;
                loop {line.clear();assert!(input.read_line(&mut line).unwrap()>0);if line=="\r\n"{break;}
                    if let Some((k,v))=line.split_once(':') && k.eq_ignore_ascii_case("content-length"){size=v.trim().parse::<usize>().unwrap();}}
                assert!((1..4096).contains(&size));let mut bytes=vec![0;size];input.read_exact(&mut bytes).unwrap();
                let form=oauth2::url::form_urlencoded::parse(&bytes).into_owned().collect::<BTreeMap<_,_>>();
                assert_eq!(form["client_id"],format!("SYNTHETIC-{provider}"));
                assert_eq!(form["grant_type"],grant);
                if grant=="authorization_code" { assert_eq!(form["code"],match case{"wrong"=>"fresh-bad-client","lost-code"=>"fresh-lost",_=>"fiction"}); assert!(form["code_verifier"].len()>=43);
                    assert_eq!(form["redirect_uri"],format!("http://{}:{port}/oauth/{}/callback",if provider=="OURA"{"localhost"}else{"127.0.0.1"},provider.to_lowercase())); }
                else { assert_eq!(form["refresh_token"],"SYNTHETIC-R"); assert_eq!(form["scope"],if provider=="WHOOP"{"offline"}else if fixed{"extapi:daily"}else{"daily"}); }
                if case=="wrong" {
                    assert_eq!(form["client_secret"],"SYNTHETIC-WRONG");
                    let body=r#"{"error":"invalid_client"}"#;
                    write!(input.get_mut(),"HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();continue;
                }
                assert_eq!(form["client_secret"],"SYNTHETIC-APP");
                if matches!(case,"lost-code"|"lost-refresh"){continue;} // consumed; no response
                let mut body=json!({"access_token":"SYNTHETIC-A","refresh_token":"SYNTHETIC-R","token_type":"bearer",
                    "scope":if fixed{"extapi:daily"}else if provider=="OURA"{"daily"}else{"offline read:sleep"}});
                match case {
                    "missing-token-scope"=>{body.as_object_mut().unwrap().remove("scope");}
                    "legacy-token"=>body["scope"]=json!("daily"),
                    "broad-token"=>body["scope"]=json!("extapi:daily email"),
                    _=>()
                }
                let body=body.to_string();
                write!(input.get_mut(),"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
                }
            });
            let slot=LocalOAuth::secret_slot(&admission,provider,&format!("SYNTHETIC-{provider}"));
            if provider=="OURA" {
                vault.save(&slot,&Secret::new(b"SYNTHETIC-WRONG".to_vec()).unwrap()).unwrap();
                let existing=LocalOAuth::application_secret(&admission,provider,true,&mut vault,&h,&||false,||panic!("must not implicitly replace")).unwrap();
                let mut bad=LocalOAuth::new(admission.clone(),provider,existing,Box::new(Consent{provider,port,issuer,scenario:"wrong-secret"})).unwrap();
                assert_eq!(service.authorize(&mut bad,&mut vault,&h,&h,&||false).unwrap_err().code,"OAUTH_CLIENT_REJECTED");
                let q=service.query_direct(&vault,&h).unwrap();assert_eq!(q["result"]["state"],"FAILED");assert_eq!(q["connected"],false);
                service.replace_local_secret(&mut vault,&mut Yes,&h,&h,&||false,||Secret::new(b"SYNTHETIC-APP".to_vec())).unwrap();
                let mut lost=LocalOAuth::new(admission.clone(),provider,vault.load(&slot).unwrap(),Box::new(Consent{provider,port,issuer,scenario:"lost-code"})).unwrap();
                assert_eq!(service.authorize(&mut lost,&mut vault,&h,&h,&||false).unwrap_err().code,"DELIVERY_UNKNOWN");
                assert_eq!(service.query_direct(&vault,&h).unwrap()["result"]["state"],"DELIVERY_UNKNOWN");
                service.end_direct(&mut Yes,&h,&||false).unwrap();
            }
            if fixed {
                for expected in ["LegacyDaily","Missing","Multiple"] {
                    let mut attempt=client("allow");
                    assert_eq!(service.authorize(&mut attempt,&mut vault,&h,&h,&||false).unwrap_err().code,"TOKEN_SCOPE_OR_CANCEL");
                    let q=service.query_direct(&vault,&h).unwrap();
                    assert_eq!(q["result"]["state"],"DELIVERY_UNKNOWN");
                    assert_eq!(q["result"]["oauth_diagnostic"]["token_scope"],expected);
                    assert_eq!(q["result"]["oauth_diagnostic"]["token_request_started"],true);
                    service.end_direct(&mut Yes,&h,&||false).unwrap();
                }
            }
            let mut auth=if provider=="OURA" {LocalOAuth::new(admission.clone(),provider,LocalOAuth::application_secret(&admission,provider,true,&mut vault,&h,&||false,||panic!("unexpected secret prompt")).unwrap(),Box::new(Consent{provider,port,issuer,scenario:"allow"})).unwrap()}else{client("allow")};
            let initial = service.authorize(&mut auth,&mut vault,&h,&h,&||false).unwrap();
            let original = initial["result"]["request_id"].as_str().unwrap().to_owned();
            assert!(!original.is_empty());
            let check_original = |snapshot: Value| {
                if fixed {
                    assert_eq!(snapshot["result"]["oauth_profile"],profile_format);
                    assert_eq!(snapshot["result"]["oauth_diagnostic"],json!({"stage":"TokenResponse","issuer":expected_class,"callback_scope": if moi { "Missing" } else { "ExtapiDaily" },"token_scope":"ExtapiDaily","token_request_started":true}));
                    assert_eq!(snapshot["result"]["scope_evidence"],"EXPLICIT_EXTAPI_DAILY");
                }
                assert_eq!(snapshot["result"]["request_id"],original);
                assert_eq!(snapshot["result"]["operation"],"EXCHANGE");
                assert_eq!(snapshot["result"]["state"],"PUBLISHED");
                assert_eq!(snapshot["providers"][provider]["connected"],true);
                assert_eq!(snapshot["health_capability"],"NOT_ENABLED");
                assert_eq!(snapshot["local_assets"],json!({"observations_present":false,"originals_present":false}));
            };
            check_original(service.query_direct(&vault,&h).unwrap());
            service.close().unwrap();
            if fixed {
              for swapped in ["PTDS-CONNECT-RELEASE/4", if moi { OURA_API_PROFILE } else { OURA_MOI_PROFILE }] {
                let mut legacy=env.clone();
                legacy.release.format=swapped.into();
                legacy.signature=hex(key.sign(&canonical::bytes(&canonical::value(&legacy.release).unwrap()).unwrap()).as_ref());
                let older=RuntimeAdmission::engineering(&serde_json::to_vec(&legacy).unwrap(),key.public_key().as_ref(),&"b".repeat(32),1794528000).unwrap();
                let mut switched=ConnectService::open(scope.clone(),&target,older,&mut vault,&h,&h).unwrap();
                let historical=switched.query_direct(&vault,&h).unwrap();
                assert_eq!(historical["connected"],false);
                assert_eq!(historical["result"]["request_id"],original);
                assert_eq!(historical["result"]["state"],"PUBLISHED");
                assert_eq!(switched.refresh(&mut auth,&mut vault,&h,&h,&||false).unwrap_err().code,"REAUTH_REQUIRED");
                switched.close().unwrap();
              }
            }
            let mut service=ConnectService::open(scope,&target,admission.clone(),&mut vault,&h,&h).unwrap();
            service.select_connection(provider).unwrap();
            check_original(service.query_direct(&vault,&h).unwrap());
            service.refresh(&mut auth,&mut vault,&h,&h,&||false).unwrap();
            let state=service.query(&h).unwrap();assert_eq!(state["result"]["state"],"PUBLISHED");
            assert_eq!(state["local_assets"],json!({"observations_present":false,"originals_present":false}));
            if provider=="OURA" {
                assert_eq!(service.refresh(&mut auth,&mut vault,&h,&h,&||false).unwrap_err().code,"DELIVERY_UNKNOWN");
                let old=service.query_direct(&vault,&h).unwrap();assert_eq!(old["result"]["operation"],"REFRESH");
                assert_eq!(old["result"]["state"],"DELIVERY_UNKNOWN");assert_eq!(old["connected"],false);
                assert_eq!(service.refresh(&mut auth,&mut vault,&h,&h,&||false).unwrap_err().code,"QUERY_ORIGINAL_AUTH_FIRST");
                service.end_direct(&mut Yes,&h,&||false).unwrap();
                assert_eq!(service.refresh(&mut auth,&mut vault,&h,&h,&||false).unwrap_err().code,"REAUTH_REQUIRED");
            }
            worker.join().unwrap();
            service.close().unwrap();
        }
    }

    #[test]
    fn dual_signed_fixture_and_single_configured_provider() {
        let mut envelope:SignedRelease=serde_json::from_str(include_str!("../../../resources/connect/production-profile-template-v4.json")).unwrap();
        let r=&mut envelope.release;r.auth_origin="http://127.0.0.1:18764".into();
        r.new_access_enabled=true;r.issued_unix="1794480000".into();r.expires_unix="1825929600".into();
        let basis=r.app_policy.policy.connection_scope.as_mut().unwrap();basis.service_origin=r.auth_origin.clone();basis.basis_sha256=canonical::sha256(b"only fictional application evidence");
        r.app_policy.app.app_id="ptds.direct.fixture".into();
        r.app_policy.app.providers[0].client_id="fiction-oura".into();r.app_policy.app.providers[1].client_id.clear();r.app_policy.app.providers[1].status="UNCONFIGURED".into();
        let generate_key=||{let doc=Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new()).unwrap();Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap()};
        let sign=|e:&mut SignedRelease,key:&Ed25519KeyPair|{e.signature=hex(key.sign(&canonical::bytes(&canonical::value(&e.release).unwrap()).unwrap()).as_ref());};
        let key=generate_key();sign(&mut envelope,&key);
        let a=RuntimeAdmission::production(&serde_json::to_vec(&envelope).unwrap(),key.public_key().as_ref(),&"b".repeat(32),1794528000).unwrap();
        assert!(a.provider("OURA",1794528000).is_ok());assert_eq!(a.provider("WHOOP",1794528000).unwrap_err().code,"PROVIDER_NOT_AVAILABLE");
        let r=&mut envelope.release;r.app_policy.app.version="1".into();r.app_policy.app.app_id="ptds.connect.synthetic".into();
        r.build_id="CONNECT-0.1.0-SYNTHETIC".into();r.environment="SYNTHETIC_TEST".into();r.vendor_origin="http://127.0.0.1:18765".into();
        for p in &mut r.app_policy.app.providers {p.status="SYNTHETIC_AVAILABLE".into();p.client_id=format!("SYNTHETIC-{}",p.id);}
        let fixture_key=generate_key();sign(&mut envelope,&fixture_key);
        let a=RuntimeAdmission::engineering(&serde_json::to_vec(&envelope).unwrap(),fixture_key.public_key().as_ref(),&"b".repeat(32),1794528000).unwrap();
        for id in ["WHOOP","OURA"] {assert!(a.provider(id,1794528000).is_ok());}
        let out=PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());std::fs::create_dir_all(&out).unwrap();
        let bytes=serde_json::to_vec_pretty(&json!({"public_key":hex(fixture_key.public_key().as_ref()),"envelope":envelope})).unwrap();
        use std::io::Write;
        std::fs::OpenOptions::new().write(true).create_new(true).open(out.join("dual-public-fixture.json")).unwrap().write_all(&bytes).unwrap();
    }

    fn owner_fixture(name:&str) -> (HostStorageScope,PathBuf,RuntimeAdmission) {
        let root=PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap()).join(name);
        for n in ["spaces","exports","backups","fixtures"] {std::fs::create_dir_all(root.join(n)).unwrap();}
        let mut e:SignedRelease=serde_json::from_str(include_str!("../../../resources/connect/production-profile-template-v4.json")).unwrap();
        let r=&mut e.release; r.environment="SYNTHETIC_TEST".into();r.build_id="CONNECT-0.1.0-SYNTHETIC".into();
        r.app_policy.app.version="1".into();r.app_policy.app.app_id="ptds.connect.synthetic".into();
        for p in &mut r.app_policy.app.providers{p.client_id=format!("SYNTHETIC-{}",p.id);p.status="SYNTHETIC_AVAILABLE".into();}
        r.auth_origin="http://127.0.0.1:18780".into();r.vendor_origin="http://127.0.0.1:18781".into();
        let scope=r.app_policy.policy.connection_scope.as_mut().unwrap();scope.service_origin=r.auth_origin.clone();scope.basis_sha256=canonical::sha256(b"fictional owner test");
        r.new_access_enabled=true;r.issued_unix="1794480000".into();r.expires_unix="1825929600".into();
        let k=Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new()).unwrap();
        let k=Ed25519KeyPair::from_pkcs8(k.as_ref()).unwrap();
        e.signature=hex(k.sign(&canonical::bytes(&canonical::value(&e.release).unwrap()).unwrap()).as_ref());
        let a=RuntimeAdmission::engineering(&serde_json::to_vec(&e).unwrap(),k.public_key().as_ref(),&"b".repeat(32),1794528000).unwrap();
        let scope=HostStorageScope::connect_synthetic(&root).unwrap();let target=scope.target("spaces","owner").unwrap();
        (scope,target,a)
    }
    #[test]
    fn dual_callback_diagnostic_follows_only_the_audited_failed_request() {
        struct Rejected;
        impl Authenticator for Rejected {
            fn exchange_unsubmitted(&self) -> bool { true }
            fn exchange(&mut self, _: &RuntimeAdmission, _: &Binding, _: &str, _: &dyn Fn() -> bool) -> Result<oauth2::basic::BasicTokenResponse> {
                Err(Error::new("CALLBACK_SCOPE_NOT_APPROVED"))
            }
            fn acknowledge(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<()> { panic!("no token to acknowledge") }
        }
        let (scope, path, admission) = owner_fixture("callback-receipt");
        let h = H(Cell::new(9600));
        let mut vault = V::default();
        let mut service = ConnectService::create(scope.clone(), &path, admission.clone(), &mut vault, &mut Yes, &h, &h).unwrap();
        assert_eq!(service.authorize(&mut Rejected, &mut vault, &h, &h, &|| false).unwrap_err().code, "CALLBACK_SCOPE_NOT_APPROVED");
        let initial = service.state();
        let id = initial["result"]["request_id"].clone();
        assert!(id.is_string());
        let diagnostic = json!({"provider":"OURA","request_id":id,"code":"CALLBACK_SCOPE_NOT_APPROVED"});
        assert_eq!(initial["callback_diagnostic"], diagnostic);
        service.select_connection("WHOOP").unwrap();
        assert!(service.query_direct(&vault, &h).unwrap()["callback_diagnostic"].is_null());
        service.select_connection("OURA").unwrap();
        for _ in 0..2 {
            let query = service.query_direct(&vault, &h).unwrap();
            assert_eq!(query["result"]["request_id"], id);
            assert_eq!(query["result"]["state"], "FAILED");
            assert_eq!(query["callback_diagnostic"], diagnostic);
            assert_eq!(query["local_assets"], json!({"observations_present":false,"originals_present":false}));
        }
        service.close().unwrap();
        let mut service = ConnectService::open(scope, &path, admission, &mut vault, &h, &h).unwrap();
        let prior = service.query_direct(&vault, &h).unwrap();
        assert_eq!(prior["result"]["request_id"], id);
        assert_eq!(prior["result"]["state"], "FAILED");
        assert!(prior["callback_diagnostic"].is_null());
        service.authorize(&mut Auth, &mut vault, &h, &h, &|| false).unwrap();
        let success = service.query_direct(&vault, &h).unwrap();
        assert_ne!(success["result"]["request_id"], id);
        assert_eq!(success["result"]["state"], "PUBLISHED");
        assert!(success["callback_diagnostic"].is_null());
        service.close().unwrap();
    }

    struct Lost(usize);
    impl Authenticator for Lost {
        fn exchange(&mut self,_:&RuntimeAdmission,_:&Binding,_:&str,_:&dyn Fn()->bool)->Result<oauth2::basic::BasicTokenResponse>{self.0+=1;Err(Error::new("DELIVERY_UNKNOWN"))}
        fn refresh(&mut self,a:&RuntimeAdmission,b:&Binding,r:&str,_:&Secret,c:&dyn Fn()->bool)->Result<oauth2::basic::BasicTokenResponse>{self.exchange(a,b,r,c)}
        fn acknowledge(&mut self,_:&str,_:&dyn Fn()->bool)->Result<()>{Ok(())}
    }
    #[test]
    fn dual_recovery_submitted_failure_is_durable_and_recoverable() {
        let (scope,path,a)=owner_fixture("lost");let mut v=V::default();let h=H(Cell::new(8000));
        let mut s=ConnectService::create(scope.clone(),&path,a.clone(),&mut v,&mut Yes,&h,&h).unwrap();
        let mut transport=Lost(0);assert_eq!(s.authorize(&mut transport,&mut v,&h,&h,&||false).unwrap_err().code,"DELIVERY_UNKNOWN");
        let q=s.query(&h).unwrap();assert_eq!(q["result"]["state"],"DELIVERY_UNKNOWN","a dispatched exchange is no longer merely pending");
        let id=q["result"]["request_id"].clone();assert_eq!(q["local_assets"],json!({"observations_present":false,"originals_present":false}));
        s.close().unwrap();let mut s=ConnectService::open(scope.clone(),&path,a.clone(),&mut v,&h,&h).unwrap();
        let q=s.query_direct(&v,&h).unwrap();assert_eq!(q["result"]["request_id"],id);
        assert!(q["allowed_actions"].as_array().unwrap().contains(&json!("END_OURA")));
        assert_eq!(s.end_direct(&mut No,&h,&||false).unwrap_err().code,"CANCELLED");
        assert_eq!(s.end_direct(&mut Yes,&h,&||true).unwrap_err().code,"CANCELLED");
        assert_eq!(s.authorize(&mut transport,&mut v,&h,&h,&||false).unwrap_err().code,"QUERY_ORIGINAL_AUTH_FIRST");
        let ended=s.end_direct(&mut Yes,&h,&||false).unwrap();
        assert_eq!(ended["result"]["state"],"DELIVERY_UNKNOWN");assert_eq!(ended["result"]["local_handling"],"ENDED");
        let end_audit=ended["result"]["local_end_audit_seq"].clone();assert!(end_audit.as_str().is_some());
        s.close().unwrap();let mut s=ConnectService::open(scope,&path,a,&mut v,&h,&h).unwrap();
        let old=s.query_direct(&v,&h).unwrap();assert_eq!(old["result"]["request_id"],id);assert_eq!(old["result"]["local_end_audit_seq"],end_audit);
        assert!(old["allowed_actions"].as_array().unwrap().contains(&json!("CONNECT_OURA")));
        s.authorize(&mut Auth,&mut v,&h,&h,&||false).unwrap();
        let new=s.query_direct(&v,&h).unwrap();assert_eq!(new["result"]["state"],"PUBLISHED");assert_ne!(new["result"]["request_id"],id);
        assert_eq!(new["health_capability"],"NOT_ENABLED");assert_eq!(transport.0,1);s.close().unwrap();
    }
    #[test]
    fn dual_recovery_existing_app_secret_has_targeted_replacement() {
        use ptds_cli::connect_local::LocalOAuth;
        let (scope,path,a)=owner_fixture("wrong-app-secret");let mut v=V::default();let h=H(Cell::new(8400));
        let slot=LocalOAuth::secret_slot(&a,"OURA","SYNTHETIC-OURA");v.save(&slot,&Secret::new(b"SYNTHETIC-wrong".to_vec()).unwrap()).unwrap();
        let mut s=ConnectService::create(scope,&path,a.clone(),&mut v,&mut Yes,&h,&h).unwrap();
        assert!(s.state()["allowed_actions"].as_array().unwrap().contains(&json!("CREDENTIAL_OURA")),"already present application credential must be correctable");
        let other=LocalOAuth::secret_slot(&a,"WHOOP","SYNTHETIC-WHOOP");v.save(&other,&Secret::new(b"SYNTHETIC-other".to_vec()).unwrap()).unwrap();
        let initial=v.0.borrow().clone();let new=||Secret::new(b"SYNTHETIC-corrected".to_vec());
        assert_eq!(s.replace_local_secret(&mut v,&mut No,&h,&h,&||false,||panic!("must not prompt")).unwrap_err().code,"CANCELLED");
        assert_eq!(s.replace_local_secret(&mut v,&mut Yes,&h,&h,&||false,||Err(Error::new("CANCELLED"))).unwrap_err().code,"CANCELLED");
        assert_eq!(*v.0.borrow(),initial);
        let out=s.replace_local_secret(&mut v,&mut Yes,&h,&h,&||false,new).unwrap();
        assert_eq!(out["credential_update"],json!({"provider":"OURA","status":"VERIFIED"}));
        let mut expected=initial;expected.insert(slot,b"SYNTHETIC-corrected".to_vec());
        assert_eq!(*v.0.borrow(),expected);assert_eq!(out["connected"],false);
        s.close().unwrap();
    }
    #[test]
    fn dual_recovery_vault_ambiguity_cancel_and_original_publication() {
        // Arm only after creating the space. All slots, values and connections here are fictional.
        struct Fault(V,Cell<u8>);
        impl Vault for Fault {
            fn load(&self,k:&str)->Result<Secret>{if self.1.get()==2{self.1.set(0);return Err(Error::new("CREDENTIAL_READ_UNKNOWN"));}self.0.load(k)}
            fn save(&mut self,k:&str,v:&Secret)->Result<()>{self.0.save(k,v)?;if self.1.get()==1{self.1.set(0);return Err(Error::new("CREDENTIAL_SAVE_UNKNOWN"));}Ok(())}
            fn erase(&mut self,k:&str)->Result<()>{self.0.erase(k)}
        }
        struct Published(&'static str,usize,bool);
        impl Authenticator for Published {
            fn provider(&self)->&str {self.0}
            fn exchange(&mut self,_:&RuntimeAdmission,_:&Binding,_:&str,_:&dyn Fn()->bool)->Result<oauth2::basic::BasicTokenResponse>{
                self.1+=1;serde_json::from_value(json!({"access_token":"SYNTHETIC-A","refresh_token":"SYNTHETIC-R","token_type":"bearer","scope":if self.0=="WHOOP"{"offline read:sleep"}else{"daily"}})).map_err(|_|Error::new("FIXTURE"))}
            fn acknowledge(&mut self,_:&str,_:&dyn Fn()->bool)->Result<()>{if self.2{Err(Error::new("ACK_LOST"))}else{Ok(())}}
        }
        let (scope,path,a)=owner_fixture("vault-fault");let h=H(Cell::new(9000));let mut v=Fault(V::default(),Cell::new(0));
        let mut s=ConnectService::create(scope.clone(),&path,a.clone(),&mut v,&mut Yes,&h,&h).unwrap();
        let mut other=Published("WHOOP",0,false);s.select_connection("WHOOP").unwrap();
        s.authorize(&mut other,&mut v,&h,&h,&||false).unwrap();let receipt=s.query_direct(&v,&h).unwrap()["result"].clone();
        s.select_connection("OURA").unwrap();let mut auth=Published("OURA",0,true);
        let new=||Secret::new(b"SYNTHETIC-CHANGED".to_vec());
        for mode in [1,2] {
            v.1.set(mode);assert_eq!(s.replace_local_secret(&mut v,&mut Yes,&h,&h,&||false,new).unwrap_err().code,"CREDENTIAL_SAVE_UNKNOWN");
            v.1.set(mode);assert!(s.authorize(&mut auth,&mut v,&h,&h,&||false).is_err());
            let q=s.query_direct(&v,&h).unwrap();assert_eq!(q["result"]["state"],"DELIVERY_UNKNOWN");
            let id=q["result"]["request_id"].as_str().unwrap().to_owned();assert_eq!(q["connected"],false);
            assert_eq!(s.flow.store.end_direct_attempt(&s.flow.session,"WHOOP",&id,&mut Yes,&h,&||false).unwrap_err().code,"REQUEST_CONFLICT");
            s.end_direct(&mut Yes,&h,&||false).unwrap();s.select_connection("WHOOP").unwrap();assert_eq!(s.query_direct(&v,&h).unwrap()["result"],receipt);s.select_connection("OURA").unwrap();
        }
        let q=s.authorize(&mut auth,&mut v,&h,&h,&||false).unwrap();assert_eq!(q["state"],"ACK_PENDING");
        let original=q["result"].clone();v.1.set(2);assert_eq!(s.query_direct(&v,&h).unwrap_err().code,"CREDENTIAL_READ_UNKNOWN");
        assert_eq!(s.state()["connected"],false);
        assert_eq!(s.authorize(&mut auth,&mut v,&h,&h,&||false).unwrap_err().code,"QUERY_ORIGINAL_AUTH_FIRST");
        let q=s.query_direct(&v,&h).unwrap();
        assert_eq!(q["result"],original);assert_eq!(q["connected"],true);assert_eq!(auth.1,3);assert_eq!(other.1,1);
        s.close().unwrap();let mut s=ConnectService::open(scope,&path,a,&mut v,&h,&h).unwrap();
        assert_eq!(s.query_direct(&v,&h).unwrap()["result"],original);s.select_connection("WHOOP").unwrap();
        let q=s.query_direct(&v,&h).unwrap();assert_eq!(q["result"],receipt);
        assert_eq!(q["local_assets"],json!({"observations_present":false,"originals_present":false}));
        s.close().unwrap();
    }
    struct ProviderAuth(&'static str);
    impl Authenticator for ProviderAuth {
        fn provider(&self)->&str { self.0 }
        fn exchange(&mut self,_:&RuntimeAdmission,_:&Binding,_:&str,_:&dyn Fn()->bool)->Result<oauth2::basic::BasicTokenResponse>{
            serde_json::from_value(json!({"access_token":"SYNTHETIC-SAME","refresh_token":"SYNTHETIC-SAME-R",
                "token_type":"Bearer","scope":if self.0=="OURA" {"daily"} else {"offline read:sleep"}})).map_err(|_|Error::new("FIXTURE"))
        }
        fn refresh(&mut self,a:&RuntimeAdmission,b:&Binding,r:&str,_:&Secret,c:&dyn Fn()->bool)->Result<oauth2::basic::BasicTokenResponse>{self.exchange(a,b,r,c)}
        fn acknowledge(&mut self,_:&str,_:&dyn Fn()->bool)->Result<()>{Ok(())}
    }

    #[test]
    fn dual_user_disconnect_rejects_old_binding_and_preserves_other_receipts() {
        let (scope_a, path_a, a) = owner_fixture("two-users-a");
        let (scope_b, path_b, b) = owner_fixture("two-users-b");
        let ha = H(Cell::new(12000));
        let hb = H(Cell::new(16000));
        let (mut va, mut vb) = (V::default(), V::default());
        let mut sa = ConnectService::create(scope_a.clone(), &path_a, a.clone(), &mut va, &mut Yes, &ha, &ha).unwrap();
        let mut sb = ConnectService::create(scope_b.clone(), &path_b, b.clone(), &mut vb, &mut Yes, &hb, &hb).unwrap();
        let mut original = Vec::new();
        for (service, vault, clock, provider) in [
            (&mut sa, &mut va, &ha, "OURA"),
            (&mut sb, &mut vb, &hb, "WHOOP"),
        ] {
            service.select_connection(provider).unwrap();
            service.authorize(&mut ProviderAuth(provider), vault, clock, clock, &||false).unwrap();
            let saved = service.query(clock).unwrap()["result"].clone();
            assert_eq!(saved["state"], "PUBLISHED");
            original.push(saved);
        }
        sa.select_connection("WHOOP").unwrap();
        sa.authorize(&mut ProviderAuth("WHOOP"), &mut va, &ha, &ha, &||false).unwrap();
        let old = sa.flow.store.connection_attempt_for(&sa.flow.session, Some("WHOOP"), true, &ha.utc()).unwrap().unwrap();
        let connection = old["connection_id"].as_str().unwrap();
        let generation = old["connection_generation"].as_str().unwrap();
        sa.flow.store.require_connect_binding(&sa.flow.session, connection, generation, &ha).unwrap();
        assert!(sb.flow.store.require_connect_binding(&sb.flow.session, connection, generation, &hb).is_err());
        sa.disconnect(&mut ProviderAuth("WHOOP"), &mut va, &mut Yes, &ha, &ha, &||false).unwrap();
        assert!(sa.flow.store.require_connect_binding(&sa.flow.session, connection, generation, &ha).is_err());
        sb.select_connection("WHOOP").unwrap();
        assert_eq!(sb.query(&hb).unwrap()["result"],original[1]);
        sa.close().unwrap();
        sb.close().unwrap();
        let mut sa = ConnectService::open(scope_a, &path_a, a, &mut va, &ha, &ha).unwrap();
        let mut sb = ConnectService::open(scope_b, &path_b, b, &mut vb, &hb, &hb).unwrap();
        assert_eq!(sa.state()["providers"]["WHOOP"]["connected"],false);
        sa.select_connection("OURA").unwrap();
        sb.select_connection("WHOOP").unwrap();
        assert_eq!(sa.query(&ha).unwrap()["result"],original[0]);
        assert_eq!(sb.query(&hb).unwrap()["result"],original[1]);
        sb.refresh(&mut ProviderAuth("WHOOP"), &mut vb, &hb, &hb, &||false).unwrap();
        assert_ne!(sb.query(&hb).unwrap()["result"]["request_id"],original[1]["request_id"]);
        assert_eq!(sa.query(&ha).unwrap()["result"],original[0]);
        sa.close().unwrap();
        sb.close().unwrap();
    }

    #[test]
    fn dual_provider_same_store_orders_and_reopen() {
        let base=PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
        for order in [["OURA","WHOOP"],["WHOOP","OURA"]] {
            let root=base.join(order[0]); for n in ["spaces","exports","backups","fixtures"] {std::fs::create_dir_all(root.join(n)).unwrap();}
            let key=Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new()).unwrap();
            let key=Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
            let mut env:SignedRelease=serde_json::from_str(include_str!("../../../resources/connect/production-profile-template-v4.json")).unwrap();
            let r=&mut env.release;r.new_access_enabled=true;r.app_policy.policy.connection_scope.as_mut().unwrap().basis_sha256=canonical::sha256(b"two fictional provider basis records");
            for p in &mut r.app_policy.app.providers { p.client_id=format!("fictional-app-{}",p.id); }
            r.issued_unix="1794480000".into();r.expires_unix="1825929600".into();
            env.signature=hex(key.sign(&canonical::bytes(&canonical::value(&env.release).unwrap()).unwrap()).as_ref());
            let a=RuntimeAdmission::production(&serde_json::to_vec(&env).unwrap(),key.public_key().as_ref(),&"b".repeat(32),1794528000).unwrap();
            let scope=HostStorageScope::connect_production(&root).unwrap();let path=scope.target("spaces","dual").unwrap();
            let h=H(Cell::new(1000));let mut vault=V::default();
            let mut c=ConnectService::create(scope.clone(),&path,a.clone(),&mut vault,&mut Yes,&h,&h).unwrap();
            let mut original=BTreeMap::new();
            for name in order {
                c.select_connection(name).unwrap();
                let other=if name=="OURA" {"WHOOP"} else {"OURA"};
                assert_eq!(c.authorize(&mut ProviderAuth(other),&mut vault,&h,&h,&||false).unwrap_err().code,"PROVIDER_BINDING");
                c.authorize(&mut ProviderAuth(name),&mut vault,&h,&h,&||false).unwrap();
                let q=c.query(&h).unwrap();assert_eq!(q["result"]["state"],"PUBLISHED");assert_eq!(q["local_assets"],json!({"observations_present":false,"originals_present":false}));
                original.insert(name,q["result"]["request_id"].clone());
            }
            assert_ne!(original["WHOOP"],original["OURA"]);c.close().unwrap();
            let mut c=ConnectService::open(scope,&path,a,&mut vault,&h,&h).unwrap();
            assert_eq!(c.state()["providers"]["OURA"]["connected"],true);assert_eq!(c.state()["providers"]["WHOOP"]["connected"],true);
            for name in order {c.select_connection(name).unwrap();assert_eq!(c.query(&h).unwrap()["result"]["request_id"],original[name]);}
            c.select_connection(order[0]).unwrap();
            c.refresh(&mut ProviderAuth(order[0]),&mut vault,&h,&h,&||false).unwrap();
            assert_ne!(c.query(&h).unwrap()["result"]["request_id"],original[order[0]]);
            assert_eq!(c.disconnect(&mut ProviderAuth(order[1]),&mut vault,&mut Yes,&h,&h,&||false).unwrap_err().code,"PROVIDER_BINDING");
            c.disconnect(&mut ProviderAuth(order[0]),&mut vault,&mut Yes,&h,&h,&||false).unwrap();
            c.select_connection(order[1]).unwrap();
            let q=c.query(&h).unwrap();assert_eq!(q["connected"],true);assert_eq!(q["result"]["request_id"],original[order[1]]);
            assert_eq!(q["providers"][order[0]]["connected"],false);c.close().unwrap();
        }
    }

    #[test]
    fn connection_only_lifecycle_denies_health_without_calling_transport() {
        let root=PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap()).join("connection-only");
        for name in ["spaces","exports","backups","fixtures"] {std::fs::create_dir_all(root.join(name)).unwrap();}
        let key=Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new()).unwrap();
        let key=Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
        let mut envelope:SignedRelease=serde_json::from_str(include_str!("../../../resources/connect/production-profile-template-v2.json")).unwrap();
        let r=&mut envelope.release;
        r.format="PTDS-CONNECT-RELEASE/3".into();
        r.app_policy.app.app_id="ptds.fixture-only".into();
        r.app_policy.app.providers[0].client_id="fictional-client".into();
        r.app_policy.policy.policy_id="ptds.fixture-only".into();
        r.app_policy.policy.version="3".into();
        r.app_policy.policy.rights_basis="CONNECTION_ONLY/1".into();
        r.app_policy.policy.export=false;r.app_policy.policy.encrypted_backup=false;r.app_policy.policy.isolated_restore=false;
        r.new_access_enabled=true;r.auth_origin="https://auth.example.com".into();
        r.app_policy.policy.connection_scope=Some(ptds_app::connect_contract::ConnectionScope {
            service_origin:r.auth_origin.clone(),
            basis_sha256:canonical::sha256(b"fictional operator connection basis"),
        });
        r.issued_unix="1794480000".into();r.expires_unix="1825929600".into();
        envelope.signature=hex(key.sign(&canonical::bytes(&canonical::value(&envelope.release).unwrap()).unwrap()).as_ref());
        let raw=serde_json::to_vec(&envelope).unwrap();
        let admission=RuntimeAdmission::production(&raw,key.public_key().as_ref(),&"b".repeat(32),1794528000).unwrap();
        let h=H(Cell::new(1000));let mut vault=V::default();
        // A policy-v3 profile declaration alone cannot create a space; the
        // Store scope must be bound to the separately verified signed release.
        let detached=HostStorageScope::connect_production(&root).unwrap();
        assert_eq!(detached.validate_profile_creation(&admission.profile(),&h).unwrap_err().code,"RUNTIME_ADMISSION_REQUIRED");
        let scope=HostStorageScope::connect_production(&root).unwrap();let path=scope.target("spaces","connection-only").unwrap();
        let mut c=ConnectService::create(scope.clone(),&path,admission.clone(),&mut vault,&mut Yes,&h,&h).unwrap();
        assert_eq!(c.authorize(&mut Auth,&mut vault,&h,&h,&||true).unwrap_err().code, "CANCELLED");
        assert_eq!(c.query(&h).unwrap()["state"], "NO_REQUEST");
        let authorized=c.authorize(&mut Auth,&mut vault,&h,&h,&||false).unwrap();
        assert_eq!(authorized["connected"],true);assert_eq!(authorized["health_capability"],"NOT_ENABLED");
        // Health denial must precede any attempt to read even a fictional account credential.
        struct NoAccountRead(Cell<usize>);
        impl Vault for NoAccountRead {
            fn load(&self, _: &str) -> Result<Secret> {
                self.0.set(self.0.get() + 1);
                Err(Error::new("TEST_VAULT_READ"))
            }
            fn save(&mut self, _: &str, _: &Secret) -> Result<()> { unreachable!() }
            fn erase(&mut self, _: &str) -> Result<()> { unreachable!() }
        }
        let sentinel = NoAccountRead(Cell::new(0));
        let published = c.flow.store.provider_connection(&c.flow.session, &h.utc()).unwrap().unwrap();
        let checked = c.query(&h).unwrap();
        assert_eq!(checked["result"], published);
        assert_eq!(checked["local_assets"], json!({"observations_present":false,"originals_present":false}));
        assert_eq!(published["state"], "PUBLISHED");
        let binding = Binding {
            context: c.flow.session.context().unwrap().clone(),
            connection_id: published["connection_id"].as_str().unwrap().into(),
            generation: published["connection_generation"].as_str().unwrap().into(),
        };
        assert_eq!(ptds_cli::oura::access_token(&binding, &sentinel, &mut c.flow.store,
            &c.flow.session, &h).unwrap_err().code, "HEALTH_CAPABILITY_NOT_ADMITTED");
        assert_eq!(c.direct_pages(&sentinel, &h).err().unwrap().code, "HEALTH_CAPABILITY_NOT_ADMITTED");
        assert_eq!(sentinel.0.get(), 0);
        struct CountPages(usize);
        impl Transport for CountPages { fn page(&mut self,_:PageRequest<'_>,_:&dyn Fn()->bool)->Result<Vec<u8>>{self.0+=1;Err(Error::new("UNEXPECTED_HEALTH_REQUEST"))} }
        let mut pages=CountPages(0);
        assert_eq!(c.flow.store.require_owner(&c.flow.session,ptds_app::provider_admission::Operation::ConformityCheck,Some(&window()),&h).unwrap_err().code,"HEALTH_CAPABILITY_NOT_ADMITTED");
        assert_eq!(c.flow.store.require_owner(&c.flow.session,ptds_app::provider_admission::Operation::Save,Some(&window()),&h).unwrap_err().code,"HEALTH_CAPABILITY_NOT_ADMITTED");
        assert_eq!(c.check(window(),&mut pages,&mut Yes,&h,&h,&||false).unwrap_err().code,"HEALTH_CAPABILITY_NOT_ADMITTED");
        assert_eq!(c.save(window(),&mut pages,&mut Yes,&h,&h,&||false).unwrap_err().code,"HEALTH_CAPABILITY_NOT_ADMITTED");
        assert_eq!(pages.0,0);
        assert_eq!(c.history(&h).unwrap()["total"],"0");
        let export = scope.target("exports", "connection-only").unwrap();
        assert_eq!(ptds_cli::oura_assets::deliver(&mut c.flow.store, &c.flow.session,
            "EXPORT_JSON", &export, None, &mut Yes, &h, &h, &|| false).unwrap_err().code,
            "ASSET_CAPABILITY_NOT_ADMITTED");
        assert!(!export.exists());
        let restore_target = scope.target("spaces", "unused-restore").unwrap();
        let backup = scope.target("backups", "unused-backup").unwrap();
        assert_eq!(c.restore(&backup,&restore_target,&mut vault,&mut Yes,&h,&h,&||false).unwrap_err().code,
            "ASSET_CAPABILITY_NOT_ADMITTED");
        assert!(!restore_target.exists());
        let mut replacement = envelope.clone();
        replacement.release.auth_origin = "https://alternative.example.com".into();
        replacement.release.app_policy.policy.connection_scope.as_mut().unwrap().service_origin =
            replacement.release.auth_origin.clone();
        replacement.signature = hex(key.sign(&canonical::bytes(&canonical::value(&replacement.release).unwrap()).unwrap()).as_ref());
        let replacement = RuntimeAdmission::production(&serde_json::to_vec(&replacement).unwrap(),
            key.public_key().as_ref(), &"b".repeat(32), 1794528000).unwrap();
        assert_eq!(c.flow.store.activate_connect(&c.flow.session, &replacement, &h).unwrap_err().code,
            "RUNTIME_PROFILE_MISMATCH");
        assert_eq!(c.flow.store.require_owner_access(&c.flow.session, &h).unwrap_err().code,
            "RUNTIME_ADMISSION_REQUIRED");
        let after_change = c.query(&h).unwrap();
        assert_eq!(after_change["result"]["request_id"], published["request_id"]);
        assert_eq!(after_change["connected"], false);
        assert_eq!(after_change["state"], "REAUTH_REQUIRED");
        c.close().unwrap();
        let mut c=ConnectService::open(scope.clone(),&path,admission.clone(),&mut vault,&h,&h).unwrap();
        assert_eq!(c.state()["connected"],true);
        assert_eq!(c.state()["health_capability"],"NOT_ENABLED");
        assert_eq!(c.history(&h).unwrap()["total"],"0");
        c.disconnect(&mut Auth,&mut vault,&mut Yes,&h,&h,&||false).unwrap();
        assert_eq!(c.state()["connected"],false);
        let disconnected = c.query(&h).unwrap();
        assert_eq!(disconnected["result"]["state"], "PUBLISHED");
        assert_eq!(disconnected["result"]["connection_state"], "DISCONNECTED");
        assert_eq!(disconnected["result"]["request_id"], published["request_id"]);
        assert_eq!(c.flow.store.connect_token_intent(&c.flow.session, &h.next().unwrap(),
            &binding.connection_id,"2","REFRESH","OURA",&h).unwrap_err().code, "CONNECT_TOKEN_REQUIRED");
        c.close().unwrap();
        let mut c = ConnectService::open(scope.clone(), &path, admission.clone(), &mut vault, &h, &h).unwrap();
        assert_eq!(c.state()["connected"], false);
        assert_eq!(c.query(&h).unwrap()["result"], disconnected["result"]);
        c.authorize(&mut Auth,&mut vault,&h,&h,&||false).unwrap();
        let second = c.query(&h).unwrap()["result"].clone();
        vault.1.set(true);
        assert_eq!(c.disconnect(&mut Auth,&mut vault,&mut Yes,&h,&h,&||false).unwrap_err().code,
            "CREDENTIAL_ERASE_UNKNOWN");
        assert_eq!(c.state()["result"]["credential_cleanup"], "UNKNOWN");
        let after_unknown = c.query(&h).unwrap();
        assert_eq!(after_unknown["state"], "DISCONNECTED");
        assert_eq!(after_unknown["result"]["request_id"], second["request_id"]);
        c.close().unwrap();
        let mut c = ConnectService::open(scope, &path, admission, &mut vault, &h, &h).unwrap();
        assert_eq!(c.state()["connected"], false);
        assert_eq!(c.query(&h).unwrap()["result"], after_unknown["result"]);
        c.authorize(&mut Auth,&mut vault,&h,&h,&||false).unwrap();
        let third = c.query(&h).unwrap()["result"]["request_id"].clone();
        struct Expired;
        impl Clock for Expired {
            fn millis(&self) -> u64 { 101 }
            fn utc(&self) -> String { "2028-01-01T00:00:00Z".into() }
        }
        let past = c.query(&Expired).unwrap();
        assert_eq!(past["connected"], false);
        assert_eq!(past["result"]["request_id"], third);
        let local = c.disconnect_with(|_| panic!("expired admission contacted remote"),
            &mut vault,&mut Yes,&h,&Expired,&||false).unwrap();
        assert_eq!(local["result"]["local"], "DISCONNECTED");
        assert_eq!(local["result"]["service"], "UNKNOWN");
        assert_eq!(c.history(&Expired).unwrap()["total"], "0");
        c.close().unwrap();
    }
    #[test]
    #[ignore = "requires the task-owned synthetic vendor and auth service on the two admitted loopback ports"]
    fn connection_release_through_loopback_auth_service() {
        use ptds_cli::connect_auth_transport::SyntheticBrowser;
        connection_http_journey(|a| Box::new(SyntheticBrowser { admission: a.clone() }), || {});
    }

    #[test]
    #[ignore = "requires the synthetic vendor to signal and delay its one token response"]
    fn connection_status_waits_for_an_in_flight_callback() {
        use ptds_cli::connect_auth_transport::{Browser, SyntheticBrowser};
        use std::{sync::mpsc, thread, time::{Duration, Instant}};

        struct ForegroundBrowser {
            admission: RuntimeAdmission,
            exchange_started: PathBuf,
            worker: mpsc::Sender<thread::JoinHandle<Result<()>>>,
        }
        impl Browser for ForegroundBrowser {
            fn open(&mut self, url: &str, cancel: &dyn Fn() -> bool) -> Result<()> {
                let mut browser = SyntheticBrowser { admission: self.admission.clone() };
                let address = zeroize::Zeroizing::new(url.to_owned());
                let callback = thread::spawn(move || browser.open(&address, &|| false));
                self.worker.send(callback).map_err(|_| Error::new("TEST_BROWSER_OWNER"))?;
                let deadline = Instant::now() + Duration::from_secs(6);
                while !self.exchange_started.is_file() {
                    if cancel() || Instant::now() >= deadline {
                        return Err(Error::new("TEST_CALLBACK_NOT_IN_FLIGHT"));
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                Ok(())
            }
        }
        let marker = PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap()).join("token-exchange-in-flight");
        assert!(!marker.exists());
        let (worker, receiver) = mpsc::channel();
        connection_http_journey(
            |admission| Box::new(ForegroundBrowser { admission: admission.clone(), exchange_started: marker, worker }),
            || receiver.recv_timeout(Duration::from_secs(8)).expect("browser called")
                .join().expect("browser joined").expect("callback completed once"),
        );
    }

    fn connection_http_journey(
        browser: impl FnOnce(&RuntimeAdmission) -> Box<dyn ptds_cli::connect_auth_transport::Browser>,
        settle_browser: impl FnOnce(),
    ) {
        use ptds_cli::connect_auth_transport::AuthClient;
        let root = PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
        for dir in ["spaces","exports","backups","fixtures"] { std::fs::create_dir_all(root.join(dir)).unwrap(); }
        let fixture: Value = serde_json::from_slice(include_bytes!("../../../tests/fixtures/connect/release-v3.json")).unwrap();
        let public = ptds_app::connect_contract::unhex(fixture["public_key"].as_str().unwrap()).unwrap();
        let h = H(Cell::new(2000));
        let a = RuntimeAdmission::engineering(&serde_json::to_vec(&fixture["envelope"]).unwrap(), &public,
            &"2".repeat(32), ptds_app::connect_contract::unix(&h).unwrap()).unwrap();
        assert!(a.profile().is_connection_only() && !a.is_production());
        let scope = HostStorageScope::connect_synthetic(&root).unwrap();
        let path = scope.target("spaces","connection-over-http").unwrap();
        let mut vault = V::default();
        let mut service = ConnectService::create(scope.clone(),&path,a.clone(),&mut vault,&mut Yes,&h,&h).unwrap();
        let mut auth = AuthClient::new(a.clone(),Box::new(V::default()),browser(&a)).unwrap();
        let first = service.authorize(&mut auth,&mut vault,&h,&h,&||false);
        settle_browser();
        let first = first.expect("original connection must settle");
        assert_eq!(first["state"], "AUTHORIZED_NOT_SAVED");
        let original = service.query(&h).unwrap();
        let id = original["result"]["request_id"].as_str().unwrap();
        assert_eq!(original["result"]["state"], "PUBLISHED");
        assert_eq!(auth.status(id,&||false).unwrap()["state"], "ACKED");
        let empty = json!({"originals_present":false,"observations_present":false});
        assert_eq!(original["local_assets"], empty);
        assert_eq!(service.direct_pages(&vault,&h).err().unwrap().code, "HEALTH_CAPABILITY_NOT_ADMITTED");
        service.close().unwrap();
        let mut service = ConnectService::open(scope.clone(),&path,a.clone(),&mut vault,&h,&h).unwrap();
        assert_eq!(service.query(&h).unwrap()["result"],original["result"]);
        service.refresh(&mut auth,&mut vault,&h,&h,&||false).unwrap();
        let refreshed = service.query(&h).unwrap();
        assert_ne!(refreshed["result"]["request_id"], original["result"]["request_id"]);
        assert_eq!(refreshed["result"]["connection_id"],original["result"]["connection_id"]);
        assert_eq!(refreshed["result"]["connection_generation"],"2");
        assert_eq!(refreshed["local_assets"],empty);
        let disconnect = service.disconnect(&mut auth,&mut vault,&mut Yes,&h,&h,&||false).unwrap();
        assert_eq!(disconnect["result"]["local"], "DISCONNECTED");
        assert_eq!(disconnect["result"]["service"], "REVOKED");
        service.close().unwrap();
        let mut service = ConnectService::open(scope,&path,a,&mut vault,&h,&h).unwrap();
        let end = service.query(&h).unwrap();
        assert_eq!(end["connected"],false);
        assert_eq!(end["result"]["request_id"],refreshed["result"]["request_id"]);
        assert_eq!(end["result"]["state"],"PUBLISHED");
        assert_eq!(end["result"]["connection_state"],"DISCONNECTED");
        assert_eq!(end["local_assets"],empty);
        assert_eq!(service.history(&h).unwrap()["total"],"0");
        service.close().unwrap();
        std::fs::write(root.join("connection-http-result.json"),serde_json::to_vec_pretty(&json!({
            "first_request":id,"first_state":"PUBLISHED","reopen_same_receipt":true,"service_ack":"ACKED",
            "refresh_request":refreshed["result"]["request_id"],"generation":"2","disconnected":true,
            "local_assets":empty,"classification":"AUTHOR_SYNTHETIC_LOOPBACK_WITH_MEMORY_VAULT"
        })).unwrap()).unwrap();
    }
    #[test]
    fn saved_inputs_query_cancel_duplicate_export_restore_reopen_and_next_window() {
        let root=PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
        let admission=fixture(&root);let h=H(Cell::new(1000));let mut vault=V::default();
        let scope=HostStorageScope::connect_synthetic(&root).unwrap();let path=scope.target("spaces","m1-service").unwrap();
        let mut c=ConnectService::create(scope.clone(),&path,admission.clone(),&mut vault,&mut Yes,&h,&h).unwrap();
        let mut pages=Pages{later:false};
        assert!(c.save(window(),&mut pages,&mut Yes,&h,&h,&||false).is_err());
        assert_eq!(c.authorize(&mut Auth,&mut vault,&h,&h,&||false).unwrap()["state"],"AUTHORIZED_NOT_SAVED");
        assert_eq!(c.check(window(),&mut pages,&mut Yes,&h,&h,&||false).unwrap()["state"],"CHECKED_NOT_SAVED");
        assert_eq!(c.history(&h).unwrap()["total"],"0");
        assert!(c.save(window(),&mut pages,&mut No,&h,&h,&||false).is_err());
        assert_eq!(c.history(&h).unwrap()["total"],"0");
        c.check(window(),&mut pages,&mut Yes,&h,&h,&||false).unwrap();
        let saved=c.save(window(),&mut pages,&mut Yes,&h,&h,&||false).unwrap();
        assert_eq!(saved["state"],"COMMITTED");assert_eq!(saved["result"]["receipt"]["observations"].as_array().unwrap().len(),2);
        assert_eq!(c.query(&h).unwrap()["result"],saved["result"]);
        let history=c.history(&h).unwrap();assert_eq!(history["total"],"2");
        std::fs::write(root.join("fixtures/observation-template.json"),serde_json::to_vec(&history["rows"].as_array().unwrap().iter().find(|r|r["row"]["metric_id"]=="ACTIVITY.STEPS").unwrap()["row"]).unwrap()).unwrap();
        let inputs=c.observations(None,&h).unwrap();
        for metric in ["ACTIVITY.STEPS","SLEEP.PERIOD_DURATION"] {assert_eq!(inputs[metric]["total"],"1");assert_eq!(inputs[metric]["rows"][0]["is_effective"],true);}
        assert_eq!(c.history_filtered(json!({"metric":"ACTIVITY.STEPS","date":"2026-11-12"}),&h).unwrap()["total"],"1");
        assert_eq!(c.history_next(&h).unwrap()["offset"],"0");
        assert_eq!(c.observations(None,&h).unwrap(),inputs);
        assert!(c.history_filtered(json!({"bogus":true}),&h).is_err());
        assert_eq!(c.history_page(&h).unwrap()["filters"],json!({"metric":"ACTIVITY.STEPS","date":"2026-11-12"}));
        c.check(window(),&mut pages,&mut Yes,&h,&h,&||false).unwrap();
        let duplicate=c.save(window(),&mut pages,&mut Yes,&h,&h,&||false).unwrap();
        assert!(duplicate["result"]["receipt"]["observations"].as_array().unwrap().is_empty());
        assert_eq!(c.history_filtered(json!({}),&h).unwrap()["total"],"2");
        let export=scope.target("exports","m1-readable").unwrap();let backup=scope.target("backups","m1-encrypted").unwrap();
        let key=ptds_cli::oura_credentials::synthetic_recovery_key().unwrap();
        for (kind,target,key) in [("EXPORT_JSON",&export,None),("BACKUP",&backup,Some(&key))] {
            assert_eq!(ptds_cli::oura_assets::deliver(&mut c.flow.store,&c.flow.session,kind,target,key,&mut Yes,&h,&h,&||false).unwrap()["state"],"PUBLISHED");
        }
        // A valid backup and password do not promote a different, connection-only session.
        let wire:Value=serde_json::from_slice(include_bytes!("../../../tests/fixtures/connect/release-v3.json")).unwrap();
        let pk=ptds_app::connect_contract::unhex(wire["public_key"].as_str().unwrap()).unwrap();
        let connection_release=RuntimeAdmission::engineering(&serde_json::to_vec(&wire["envelope"]).unwrap(),
            &pk,&"b".repeat(32),ptds_app::connect_contract::unix(&h).unwrap()).unwrap();
        let limited_path=scope.target("spaces","connection-only-restore-caller").unwrap();
        let mut limited=ConnectService::create(scope.clone(),&limited_path,connection_release,&mut vault,&mut Yes,&h,&h).unwrap();
        let target=scope.target("spaces","must-not-restore-asset").unwrap();
        let manifest_before=std::fs::read(backup.join("manifest.json")).unwrap();
        let mut action=limited.flow.session.prepare_action("RESTORE",
            json!({"target":target,"manifest_sha256":canonical::sha256(&manifest_before)}),&mut Yes,&h,&h).unwrap();
        let supplied=Cell::new(0);
        let denied=ptds_sqlite::Store::restore_encrypted_with_key(scope.clone(),&backup,&target,
            &limited.flow.session,&mut action,&h,&||false,&key,|| {
                supplied.set(supplied.get()+1);
                ptds_sqlite::encryption::DataKey::local(vec![115;32])
            });
        assert_eq!(denied.unwrap_err().code,"RESTORE_POLICY_MISMATCH");
        assert_eq!(supplied.get(),0);
        assert!(!target.exists());
        assert_eq!(std::fs::read(backup.join("manifest.json")).unwrap(),manifest_before);
        assert_eq!(limited.query(&h).unwrap()["local_assets"],json!({"observations_present":false,"originals_present":false}));
        limited.close().unwrap();
        c.close().unwrap();
        let mut c=ConnectService::open(scope.clone(),&path,admission,&mut vault,&h,&h).unwrap();
        assert_eq!(c.history(&h).unwrap()["total"],"2");assert_eq!(c.query(&h).unwrap()["result"],duplicate["result"]);
        let reopened=c.observations(None,&h).unwrap();
        for metric in ["ACTIVITY.STEPS","SLEEP.PERIOD_DURATION"] {
            assert_eq!(reopened[metric]["rows"],inputs[metric]["rows"]);
            assert_eq!(reopened[metric]["total"],"1");
            assert_eq!(reopened[metric]["data_revision"],"2"); // duplicate commit advances data version, not facts
        }
        let frontend_snapshot=json!({
            "state": {
                "state":"COMMITTED",
                "connected":true,
                "result":duplicate["result"],
                "allowed_actions":["QUERY","HISTORY","HISTORY_NEXT","HISTORY_PREVIOUS","OBSERVATIONS","OBSERVATIONS_NEXT","OBSERVATIONS_PREVIOUS"],
                "data":c.history(&h).unwrap(),
                "observations":reopened
            },
            "review":null,
            "error":null
        });
        std::fs::write(root.join("m1-frontend-input.json"),serde_json::to_vec_pretty(&frontend_snapshot).unwrap()).unwrap();
        assert!(c.save(window(),&mut pages,&mut Yes,&h,&h,&||false).is_err());
        let restored=c.restore_with_key(&backup,&scope.target("spaces","m1-isolated").unwrap(),&key,&mut vault,&mut Yes,&h,&h,&||false).unwrap();
        assert_eq!(restored["account_capability_restored"],false);assert_eq!(restored["data"]["rows"].as_array().unwrap().len(),2);
        let next=c.next_window("2026-11-13",&h).unwrap();assert_eq!(next.start_day,"2026-11-12");assert_eq!(next.end_day,"2026-11-13"); // accepted overlap rechecks the previous vendor day
        pages.later=true;c.check(next.clone(),&mut pages,&mut Yes,&h,&h,&||false).unwrap();
        assert_eq!(c.save(next,&mut pages,&mut Yes,&h,&h,&||false).unwrap()["state"],"COMMITTED");
        assert_eq!(c.history(&h).unwrap()["total"],"4");
        c.close().unwrap();
        std::fs::write(root.join("m1-service-result.json"),serde_json::to_vec_pretty(&json!({"state":"AUTHOR_SYNTHETIC_RUN","check_zero":true,"save":saved,"duplicate":duplicate,"reopen":"SERVICE_CLOSE_OPEN_NOT_NATIVE_GUI","isolated_restore":restored,"subsequent_total":4})).unwrap()).unwrap();
    }
    #[test]
    fn production_configuration_fixture_not_runtime_access() {
        let root=PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap()).join("production-shaped-test-fixtures");
        std::fs::create_dir_all(&root).unwrap();
        let key=Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new()).unwrap();
        let key=Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
        let mut envelope:SignedRelease=serde_json::from_str(include_str!("../../../resources/connect/production-profile-template-v2.json")).unwrap();
        let r=&mut envelope.release;
        r.app_policy.app.app_id="ptds.d070.fixture-only".into();
        r.app_policy.app.providers[0].client_id="D070-FICTIONAL-NOT-REGISTERED".into();
        r.app_policy.policy.policy_id="ptds.d070.fixture-only".into();
        r.app_policy.policy.rights_basis="0".repeat(64); // synthetic test value, not a rights assertion
        let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        r.issued_unix=(now-60).to_string();r.expires_unix=(now+3600).to_string();
        r.new_access_enabled=true; r.auth_origin="https://auth.ptds.example.com".into(); // reserved example domain, never contacted
        for (name,enabled) in [("signed.json",true),("disabled-signed.json",false)] {
            envelope.release.new_access_enabled=enabled;
            envelope.signature=hex(key.sign(&canonical::bytes(&canonical::value(&envelope.release).unwrap()).unwrap()).as_ref());
            let raw=serde_json::to_vec(&envelope).unwrap();
            if enabled {RuntimeAdmission::production(&raw,key.public_key().as_ref(),&"b".repeat(32),now).unwrap();}
            std::fs::write(root.join(name),raw).unwrap();
        }
        std::fs::write(root.join("test-public.hex"),hex(key.public_key().as_ref())).unwrap();
        std::fs::write(root.join("FIXTURE_ONLY.txt"),"SYNTHETIC TEST ONLY. No application registration, legal approval, production key or real runtime authority. Ephemeral private key was memory-only.\n").unwrap();
    }

}
