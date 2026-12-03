#![cfg(feature = "live-oura")]
use ptds_app::{
    Error, Result,
    ports::{Clock, Ids, Review, ReviewKind},
    provider_admission::AssetProfile,
    provider_api::{Collection, PageRequest, Transport, Window},
};
use ptds_cli::oura_flow::Flow;
use ptds_sqlite::{HostStorageScope, encryption::DataKey};
use std::{cell::Cell, path::Path};
struct H(Cell<u64>);
impl Ids for H {
    fn next(&self) -> Result<String> {
        self.0.set(self.0.get() + 1);
        Ok(format!("{:032x}", self.0.get()))
    }
}
impl Clock for H {
    fn millis(&self) -> u64 {
        10
    }
    fn utc(&self) -> String {
        "2026-11-13T00:00:00Z".into()
    }
}
struct Yes;
impl Review for Yes {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Ok(ReviewKind::Engineering)
    }
}
struct Fixture;
impl Transport for Fixture {
    fn page(&mut self, r: PageRequest<'_>, _: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        Ok(match r.collection {Collection::DailyActivity=>br#"{"data":[{"id":"self-authored-activity","day":"2026-11-12","steps":1234,"timestamp":"2026-11-12T12:00:00+00:00"}],"next_token":null}"#.to_vec(),Collection::Sleep=>br#"{"data":[{"id":"self-authored-sleep","day":"2026-11-12","total_sleep_duration":3600,"bedtime_start":"2026-11-12T00:00:00+00:00","bedtime_end":"2026-11-12T01:00:00+00:00","type":"long_sleep"}],"next_token":null}"#.to_vec()})
    }
}
fn window() -> Window {
    Window {
        start_day: "2026-11-06".into(),
        end_day: "2026-11-12".into(),
        last_completed_vendor_day: "2026-11-12".into(),
    }
}
#[test]
fn real_type_requires_check_then_separate_save_and_reopens() {
    let h = H(Cell::new(1));
    let root = Path::new(
        "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/real-check-fix-20261113-r01",
    );
    let scope = HostStorageScope::o3_synthetic(root).unwrap();
    let path = scope
        .target("spaces", &format!("real-flow-{}", std::process::id()))
        .unwrap();
    let key = DataKey::local(vec![63; 32]).unwrap();
    let mut f = Flow::create_profile(
        scope.clone(),
        &path,
        &key,
        &AssetProfile::synthetic_real(),
        &mut Yes,
        &h,
        &h,
    )
    .unwrap();
    let conn = h.next().unwrap();
    assert_eq!(
        f.allow(&conn, "1", window(), &mut Yes, &h, &h)
            .unwrap_err()
            .code,
        "CHECK_REQUIRED"
    );
    let checked = f
        .check(
            &conn,
            "1",
            window(),
            &mut Fixture,
            &mut Yes,
            &h,
            &h,
            &|| false,
        )
        .unwrap();
    assert_eq!(checked["state"], "COMMITTED");
    let mut cursor = f.store.begin_history(&f.session, &h.utc()).unwrap();
    assert_eq!(
        f.store
            .history_page(&f.session, &mut cursor, &h.utc())
            .unwrap()["rows"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let check_package = scope
        .target("exports", &format!("check-only-{}", std::process::id()))
        .unwrap();
    ptds_cli::oura_assets::deliver(
        &mut f.store,
        &f.session,
        "EXPORT_JSON",
        &check_package,
        None,
        &mut Yes,
        &h,
        &h,
        &|| false,
    )
    .unwrap();
    let raw = std::fs::read(check_package.join("data.json")).unwrap();
    let metadata: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    for table in [
        "sources",
        "observations",
        "provider_pages",
        "provider_versions",
    ] {
        assert_eq!(metadata[table].as_array().unwrap().len(), 0);
    }
    assert!(
        !String::from_utf8(raw)
            .unwrap()
            .contains("self-authored-activity")
    );
    assert_eq!(
        f.sync(&mut Fixture, &h, &h, &|| false).unwrap_err().code,
        "PROVIDER_PERMISSION_INACTIVE"
    );
    f.allow(&conn, "1", window(), &mut Yes, &h, &h).unwrap();
    let receipt = f.sync(&mut Fixture, &h, &h, &|| false).unwrap();
    assert_eq!(receipt["state"], "COMMITTED");

    f.cancel_check(&h).unwrap();
    assert_eq!(
        f.allow(&conn, "1", window(), &mut Yes, &h, &h)
            .unwrap_err()
            .code,
        "CHECK_REQUIRED"
    );
    // Explicit manual correction keeps original REAL nature and original provider version.
    let rows = f.store.page(&f.session, 0, &h.utc()).unwrap();
    let selected = rows
        .iter()
        .find(|r| r.row.metric_id == "ACTIVITY.STEPS")
        .unwrap();
    let csv = "metric_id,value_state,value,unit,time_kind,observed_at,observed_date,utc_offset,nature,trust_tier,trust_basis,note\nACTIVITY.STEPS,EXACT,1500,count,UNKNOWN,,,,REAL,UNASSESSED,,self authored correction\n";
    assert!(
        ptds_app::csv_input::parse(
            csv.as_bytes().to_vec(),
            &ptds_app::definitions().unwrap(),
            &|| false
        )
        .is_err()
    );
    let mut a=f.session.prepare_action("CORRECT",serde_json::json!({"observation_id":selected.observation_id,"expected_revision":"1","replacement_csv":csv,"reason":"self authored correction"}),&mut Yes,&h,&h).unwrap();
    let corrected = f.store.amend(&f.session, &mut a, &h, &|| false).unwrap();
    assert_eq!(corrected.status, "COMMITTED");
    let snapshot = f.store.capture(&f.session, None, &h, &h).unwrap();
    let run = ptds_app::compute::calculate(&snapshot, &|| false).unwrap();
    assert!(run.results.iter().all(|r| r["nature"] == "REAL"));
    f.store
        .publish(&f.session, &snapshot, run, &|| false)
        .unwrap();
    let package = scope
        .target("exports", &format!("real-package-{}", std::process::id()))
        .unwrap();
    let publication = ptds_cli::oura_assets::deliver(
        &mut f.store,
        &f.session,
        "EXPORT_JSON",
        &package,
        None,
        &mut Yes,
        &h,
        &h,
        &|| false,
    )
    .unwrap();
    assert_eq!(publication["state"], "PUBLISHED");
    let csv_target = scope
        .target("exports", &format!("real-csv-{}", std::process::id()))
        .unwrap();
    ptds_cli::oura_assets::deliver_csv(
        &mut f.store,
        &f.session,
        &csv_target,
        &package,
        &mut Yes,
        &h,
        &h,
        &|| false,
    )
    .unwrap();
    let backup = scope
        .target("backups", &format!("real-backup-{}", std::process::id()))
        .unwrap();
    let portable = DataKey::local(vec![62; 32]).unwrap();
    ptds_cli::oura_assets::deliver(
        &mut f.store,
        &f.session,
        "BACKUP",
        &backup,
        Some(&portable),
        &mut Yes,
        &h,
        &h,
        &|| false,
    )
    .unwrap();
    let manifest = ptds_cli::oura_assets::read_manifest(&scope, &backup, &|| false).unwrap();
    let restored_path = scope
        .target("spaces", &format!("real-restored-{}", std::process::id()))
        .unwrap();
    let mut restore=f.session.prepare_action("RESTORE",serde_json::json!({"target":restored_path,"manifest_sha256":ptds_app::canonical::sha256(&manifest)}),&mut Yes,&h,&h).unwrap();
    let restored_key = DataKey::local(vec![61; 32]).unwrap();
    ptds_sqlite::Store::restore_encrypted(
        scope.clone(),
        &backup,
        &restored_path,
        &f.session,
        &mut restore,
        &h,
        &|| false,
        &portable,
        &restored_key,
    )
    .unwrap();
    let mut restored = Flow::open(scope.clone(), &restored_path, &restored_key, &h).unwrap();
    assert!(
        restored
            .store
            .provider_connection(&restored.session, &h.utc())
            .unwrap()
            .is_none()
    );
    assert_ne!(
        restored.session.context().unwrap().branch,
        f.session.context().unwrap().branch
    );
    assert!(
        restored
            .store
            .page(&restored.session, 0, &h.utc())
            .unwrap()
            .iter()
            .all(|r| r.row.nature == "REAL")
    );
    assert_eq!(
        restored
            .allow(&conn, "1", window(), &mut Yes, &h, &h)
            .unwrap_err()
            .code,
        "CHECK_REQUIRED"
    );
    restored.close().unwrap();
    // This is only a task-owned synthetic artifact locator, no actual owner data.
    std::fs::write(
        root.join("fixtures")
            .join(format!("package-{}.json", std::process::id())),
        serde_json::to_vec(&serde_json::json!({"package":package,"publication":publication}))
            .unwrap(),
    )
    .unwrap();
    f.close().unwrap();
    let mut reopened = Flow::open(scope, &path, &key, &h).unwrap();
    let mut c = reopened
        .store
        .begin_history(&reopened.session, &h.utc())
        .unwrap();
    let rows = reopened
        .store
        .history_page(&reopened.session, &mut c, &h.utc())
        .unwrap();
    assert_eq!(rows["rows"].as_array().unwrap().len(), 3);
    assert!(
        rows["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["row"]["nature"] == "REAL")
    );
    assert_eq!(
        reopened
            .allow(&conn, "1", window(), &mut Yes, &h, &h)
            .unwrap_err()
            .code,
        "CHECK_REQUIRED"
    );
    reopened.close().unwrap();
}
#[test]
fn forged_profile_does_not_enable_production() {
    let h = H(Cell::new(500));
    let scope=HostStorageScope::o3_synthetic(Path::new("/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/real-check-fix-20261113-r01")).unwrap();
    let path = scope
        .target("spaces", &format!("denied-{}", std::process::id()))
        .unwrap();
    let key = DataKey::local(vec![64; 32]).unwrap();
    let result = Flow::create_profile(
        scope,
        &path,
        &key,
        &AssetProfile::production("a".repeat(64)),
        &mut Yes,
        &h,
        &h,
    );
    assert!(matches!(
        result,
        Err(Error {
            code: "PRODUCTION_ADMISSION_REQUIRED",
            ..
        })
    ));
    assert!(!path.exists());
}

#[test]
fn failed_recheck_invalidates_old_check_and_cannot_save_partial_pages() {
    struct Partial;
    impl Transport for Partial {
        fn page(&mut self, r: PageRequest<'_>, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
            if r.collection == Collection::Sleep {
                Err(Error::new("INJECTED_LAST_PAGE_FAILURE"))
            } else {
                Fixture.page(r, cancel)
            }
        }
    }
    let h = H(Cell::new(800));
    let scope=HostStorageScope::o3_synthetic(Path::new("/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/real-check-fix-20261113-r01")).unwrap();
    let path = scope
        .target("spaces", &format!("partial-{}", std::process::id()))
        .unwrap();
    let key = DataKey::local(vec![60; 32]).unwrap();
    let mut f = Flow::create_profile(
        scope.clone(),
        &path,
        &key,
        &AssetProfile::synthetic_real(),
        &mut Yes,
        &h,
        &h,
    )
    .unwrap();
    let conn = h.next().unwrap();
    let old = f
        .check(
            &conn,
            "1",
            window(),
            &mut Fixture,
            &mut Yes,
            &h,
            &h,
            &|| false,
        )
        .unwrap();
    assert_eq!(
        f.check(
            &conn,
            "1",
            window(),
            &mut Partial,
            &mut Yes,
            &h,
            &h,
            &|| false
        )
        .unwrap_err()
        .code,
        "INJECTED_LAST_PAGE_FAILURE"
    );
    assert_eq!(
        f.store
            .request_status(&f.session, old["request_id"].as_str().unwrap(), &h.utc())
            .unwrap()["state"],
        "CANCELLED"
    );
    assert_eq!(
        f.allow(&conn, "1", window(), &mut Yes, &h, &h)
            .unwrap_err()
            .code,
        "CHECK_REQUIRED"
    );
    assert!(f.store.page(&f.session, 0, &h.utc()).unwrap().is_empty());
    f.close().unwrap();
    let mut f = Flow::open(scope, &path, &key, &h).unwrap();
    assert!(f.store.page(&f.session, 0, &h.utc()).unwrap().is_empty());
    f.close().unwrap();
}
#[test]
fn check_scope_expiry_and_generation_cannot_be_transplanted() {
    struct Time(Cell<u64>);
    impl Clock for Time {
        fn millis(&self) -> u64 {
            self.0.get()
        }
        fn utc(&self) -> String {
            "2026-11-13T00:00:00Z".into()
        }
    }
    let h = H(Cell::new(900));
    let clock = Time(Cell::new(1));
    let scope=HostStorageScope::o3_synthetic(Path::new("/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/real-check-fix-20261113-r01")).unwrap();
    let path = scope
        .target("spaces", &format!("check-expiry-{}", std::process::id()))
        .unwrap();
    let key = DataKey::local(vec![59; 32]).unwrap();
    let mut f = Flow::create_profile(
        scope,
        &path,
        &key,
        &AssetProfile::synthetic_real(),
        &mut Yes,
        &h,
        &clock,
    )
    .unwrap();
    let conn = h.next().unwrap();
    f.check(
        &conn,
        "1",
        window(),
        &mut Fixture,
        &mut Yes,
        &h,
        &clock,
        &|| false,
    )
    .unwrap();
    assert!(f.allow(&conn, "2", window(), &mut Yes, &h, &clock).is_err());
    clock.0.set(600001);
    assert!(f.allow(&conn, "1", window(), &mut Yes, &h, &clock).is_err());
    assert!(
        f.store
            .page(&f.session, 0, &clock.utc())
            .unwrap()
            .is_empty()
    );
    f.close().unwrap();
}

#[test]
fn discarded_post_commit_reply_recovers_original_request_after_reopen() {
    let h = H(Cell::new(1));
    let root = Path::new(
        "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/real-check-fix-20261113-r01",
    );
    let scope = HostStorageScope::o3_synthetic(root).unwrap();
    let path = scope
        .target("spaces", &format!("lost-reply-{}", std::process::id()))
        .unwrap();
    let key = DataKey::local(vec![59; 32]).unwrap();
    let mut f = Flow::create_profile(
        scope.clone(),
        &path,
        &key,
        &AssetProfile::synthetic_real(),
        &mut Yes,
        &h,
        &h,
    )
    .unwrap();
    let connection = h.next().unwrap();
    f.check(
        &connection,
        "1",
        window(),
        &mut Fixture,
        &mut Yes,
        &h,
        &h,
        &|| false,
    )
    .unwrap();
    f.allow(&connection, "1", window(), &mut Yes, &h, &h)
        .unwrap();
    // Delivery-boundary injection: the caller receives no sync result. It must query,
    // not call sync again or allocate a replacement request.
    drop(f.sync(&mut Fixture, &h, &h, &|| false).unwrap());
    let recovered = f.query(&h).unwrap();
    assert_eq!(recovered["state"], "COMMITTED");
    let request = recovered["request_id"].as_str().unwrap().to_owned();
    assert_eq!(f.store.page(&f.session, 0, &h.utc()).unwrap().len(), 2);
    f.close().unwrap();
    let mut reopened = Flow::open(scope, &path, &key, &h).unwrap();
    assert_eq!(
        reopened
            .store
            .request_status(&reopened.session, &request, &h.utc())
            .unwrap(),
        recovered
    );
    assert_eq!(
        reopened
            .store
            .page(&reopened.session, 0, &h.utc())
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        reopened
            .sync(&mut Fixture, &h, &h, &|| false)
            .unwrap_err()
            .code,
        "PROVIDER_PERMISSION_INACTIVE"
    );
    reopened.close().unwrap();
}

#[test]
fn admitted_host_precheck_failure_clears_shared_capability_and_recovers() {
    let h = H(Cell::new(90000));
    let root = Path::new(
        "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/real-check-fix-20261113-r01",
    );
    let scope = HostStorageScope::o3_synthetic(root).unwrap();
    let path = scope
        .target("spaces", &format!("host-precheck-{}", std::process::id()))
        .unwrap();
    let key = DataKey::local(vec![58; 32]).unwrap();
    let mut f = Flow::create_profile(
        scope,
        &path,
        &key,
        &AssetProfile::synthetic_real(),
        &mut Yes,
        &h,
        &h,
    )
    .unwrap();
    let connection = h.next().unwrap();
    let first = f
        .check(
            &connection,
            "1",
            window(),
            &mut Fixture,
            &mut Yes,
            &h,
            &h,
            &|| false,
        )
        .unwrap();
    // The trusted host uses this exact common prelude before Owner/credential lookup.
    f.cancel_check(&h).unwrap();
    f.cancel_check(&h).unwrap();
    assert_eq!(
        f.allow(&connection, "1", window(), &mut Yes, &h, &h)
            .unwrap_err()
            .code,
        "CHECK_REQUIRED"
    );
    let next = f
        .check(
            &connection,
            "1",
            window(),
            &mut Fixture,
            &mut Yes,
            &h,
            &h,
            &|| false,
        )
        .unwrap();
    assert_ne!(first["request_id"], next["request_id"]);
    f.allow(&connection, "1", window(), &mut Yes, &h, &h)
        .unwrap();
    assert_eq!(
        f.sync(&mut Fixture, &h, &h, &|| false).unwrap()["state"],
        "COMMITTED"
    );
    f.close().unwrap();
}
