use ptds_app::{
    Result,
    ports::{Clock, Ids, Review, ReviewKind},
};
use ptds_sqlite::{HostStorageScope, Store, SyntheticSlice, encryption::DataKey};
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
fn setup(label: &str) -> (HostStorageScope, PathBuf, I) {
    let root = PathBuf::from(
        "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/completion-20261112-r01",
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
    let se =
        ptds_app::commands::Session::new_in_branch(ids.next()?, ids.next()?, ids.next()?, 1, ids)?;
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
fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|w| w == needle)
}
#[test]
fn encrypted_store_original_wal_reopen_wrong_key_and_plaintext_fallback() {
    let (scope, path, ids) = setup("encrypted");
    let key = DataKey::local(vec![42; 32]).unwrap();
    let mut s = create(scope.clone(), &path, &ids, &key).unwrap();
    assert_eq!(s.runtime_identity().unwrap().0, "3.54.1");
    let mut session = s.session(&ids).unwrap();
    let canary = "SYNTHETIC_SECRET_CANARY_OURA_O2";
    let csv = format!(
        "metric_id,value_state,value,unit,time_kind,observed_at,observed_date,utc_offset,nature,trust_tier,trust_basis,note\nEXAMPLE.DURATION,EXACT,1025,ms,UNKNOWN,,,,SYNTHETIC,UNASSESSED,,{canary}\n"
    );
    let preview = session
        .preview(csv.into_bytes(), &ids, &C, &|| false)
        .unwrap();
    let mut save = session.prepare_save(&preview, &mut R, &C).unwrap();
    s.save(&session, &mut save, &C, &|| false).unwrap();
    for p in std::fs::read_dir(&path).unwrap() {
        let p = p.unwrap().path();
        if p.is_file() {
            let b = std::fs::read(p).unwrap();
            assert!(!contains(&b, canary.as_bytes()));
        }
    }
    s.close().unwrap();
    assert!(
        !std::fs::read(path.join("space.sqlite3"))
            .unwrap()
            .starts_with(b"SQLite format 3")
    );
    assert!(
        Store::open_encrypted(scope.clone(), &path, &DataKey::local(vec![43; 32]).unwrap())
            .is_err()
    );
    assert!(Store::open(scope.clone(), &path).is_err());
    let mut s = Store::open_encrypted(scope, &path, &key).unwrap();
    let session = s.session(&ids).unwrap();
    let page = s.page(&session, 0, &C.utc()).unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].row.note, canary);
    s.close().unwrap();
}
#[test]
fn ciphertext_tamper_rejected() {
    let (scope, path, ids) = setup("tamper");
    let key = DataKey::local(vec![77; 32]).unwrap();
    let s = create(scope.clone(), &path, &ids, &key).unwrap();
    s.close().unwrap();
    let p = path.join("space.sqlite3");
    let mut b = std::fs::read(&p).unwrap();
    b[100] ^= 1;
    std::fs::write(&p, b).unwrap();
    assert!(Store::open_encrypted(scope, &path, &key).is_err());
}
#[test]
fn key_material_has_no_debug_or_short_secret_fallback() {
    assert!(DataKey::local(vec![]).is_err());
    assert!(DataKey::recovery_phrase(b"password".to_vec()).is_err());
    let k = DataKey::local(vec![42; 32]).unwrap();
    assert_eq!(format!("{k:?}"), "DataKey([REDACTED])");
}
#[test]
fn accepted_c_roots_not_opened_by_new_host() {
    assert!(HostStorageScope::synthetic(SyntheticSlice::C).is_err());
    assert!(
        HostStorageScope::launch(std::path::Path::new(
            "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Synthetic-Run-01/C/spaces/human-c-20261112-01"
        ))
        .is_err()
    );
}
#[test]
fn portable_backup_different_key_identity_and_restore_isolation() {
    use ptds_app::canonical;
    use serde_json::json;
    let (scope, path, ids) = setup("portable");
    let key = DataKey::local(vec![22; 32]).unwrap();
    let portable =
        DataKey::recovery_phrase(b"SYNTHETIC portable recovery phrase 2026".to_vec()).unwrap();
    let target_key = DataKey::local(vec![23; 32]).unwrap();
    let mut s = create(scope.clone(), &path, &ids, &key).unwrap();
    let se = s.session(&ids).unwrap();
    let label = path.file_name().unwrap().to_str().unwrap();
    let target = scope.target("backups", label).unwrap();
    let mut a=se.prepare_action("BACKUP",json!({"scope":"COMPLETE_SPACE","target":target.to_str().unwrap(),"data_revision":s.revision_for_confirmation().unwrap(),"history_revision":s.history_for_confirmation().unwrap()}),&mut R,&ids,&C).unwrap();
    let m = s.begin_maintenance(&se, &mut a, &C).unwrap();
    let staging = scope
        .root()
        .join("backups")
        .join(format!(".partial-{}", m.id()));
    std::fs::create_dir(&staging).unwrap();
    let manifest = s
        .backup_encrypted(&m, &staging, &|| false, &portable)
        .unwrap();
    let bytes = canonical::bytes(&manifest).unwrap();
    std::fs::write(staging.join("manifest.json"), &bytes).unwrap();
    std::fs::rename(staging, &target).unwrap();
    s.finish_maintenance(
        m,
        "PUBLISHED",
        Some(&canonical::digest("export/1", &manifest).unwrap()),
    )
    .unwrap();
    assert!(
        !std::fs::read(target.join("space.sqlite3"))
            .unwrap()
            .starts_with(b"SQLite format 3")
    );
    let restore = scope.target("spaces", &format!("r-{label}")).unwrap();
    let mut a=se.prepare_action("RESTORE",json!({"target":restore.to_str().unwrap(),"manifest_sha256":canonical::sha256(&bytes),"scope":"COMPLETE_SPACE","isolated_branch":true}),&mut R,&ids,&C).unwrap();
    assert!(
        Store::restore_encrypted(
            scope.clone(),
            &target,
            &restore,
            &se,
            &mut a,
            &C,
            &|| false,
            &key,
            &target_key
        )
        .is_err()
    );
    assert!(!restore.exists());
    Store::restore_encrypted(
        scope.clone(),
        &target,
        &restore,
        &se,
        &mut a,
        &C,
        &|| false,
        &portable,
        &target_key,
    )
    .unwrap();
    let mut restored = Store::open_encrypted(scope.clone(), &restore, &target_key).unwrap();
    let rse = restored.session(&ids).unwrap();
    assert_ne!(rse.context().unwrap().branch, se.context().unwrap().branch);
    assert_ne!(rse.context().unwrap().epoch, se.context().unwrap().epoch);
    restored.close().unwrap();
    assert!(Store::open_encrypted(scope.clone(), &restore, &key).is_err());
    let mut bad = manifest.clone();
    bad["principal_id"] = json!("f".repeat(32));
    let badbytes = canonical::bytes(&bad).unwrap();
    std::fs::write(target.join("manifest.json"), &badbytes).unwrap();
    let badtarget = scope.target("spaces", &format!("{label}-bad")).unwrap();
    let mut a=se.prepare_action("RESTORE",json!({"target":badtarget.to_str().unwrap(),"manifest_sha256":canonical::sha256(&badbytes)}),&mut R,&ids,&C).unwrap();
    assert_eq!(
        Store::restore_encrypted(
            scope,
            &target,
            &badtarget,
            &se,
            &mut a,
            &C,
            &|| false,
            &portable,
            &target_key
        )
        .unwrap_err()
        .code,
        "BACKUP_IDENTITY_MISMATCH"
    );
    assert!(!badtarget.exists());
    s.close().unwrap();
}

#[path = "r02_oura_o3_restore.rs"]
mod o3_restore;
