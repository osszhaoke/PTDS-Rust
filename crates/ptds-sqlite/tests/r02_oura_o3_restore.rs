use super::*;
use ptds_app::{canonical, commands::Session};
use serde_json::json;
#[test]
fn retirement_removes_only_proven_backup_and_status_requires_audit() {
    let (scope, path, ids) = setup("retire-backup");
    let key = DataKey::local(vec![32; 32]).unwrap();
    let recovery = DataKey::local(vec![87; 32]).unwrap();
    let mut s = create(scope.clone(), &path, &ids, &key).unwrap();
    let se = s.session(&ids).unwrap();
    let target = scope
        .target("backups", path.file_name().unwrap().to_str().unwrap())
        .unwrap();
    let mut a=se.prepare_action("BACKUP",json!({"scope":"COMPLETE_SPACE","target":target,"data_revision":s.revision_for_confirmation().unwrap(),"history_revision":s.history_for_confirmation().unwrap()}),&mut R,&ids,&C).unwrap();
    let m = s.begin_maintenance(&se, &mut a, &C).unwrap();
    let staging = scope
        .root()
        .join("backups")
        .join(format!(".partial-{}", m.id()));
    std::fs::create_dir(&staging).unwrap();
    let manifest = s
        .backup_encrypted(&m, &staging, &|| false, &recovery)
        .unwrap();
    std::fs::write(
        staging.join("manifest.json"),
        canonical::bytes(&manifest).unwrap(),
    )
    .unwrap();
    std::fs::rename(&staging, &target).unwrap();
    s.finish_maintenance(
        m,
        "PUBLISHED",
        Some(&canonical::digest("export/1", &manifest).unwrap()),
    )
    .unwrap();
    let preview = s
        .retirement_preview(&se, std::slice::from_ref(&target), &C.utc())
        .unwrap();
    let mut a = se
        .prepare_profile_action(
            "RETIRE_ASSETS",
            preview,
            &fixture_profile(),
            &mut R,
            &ids,
            &C,
        )
        .unwrap();
    let request = a.request().to_owned();
    let mut r = s.begin_retirement(&se, &mut a, &recovery, &C).unwrap();
    let done = r.execute(&mut |_| Ok(()), &C, &|| false).unwrap();
    assert_eq!(done["state"], "COMMITTED");
    assert!(!target.exists());
    assert!(!path.join("space.sqlite3").exists());
    r.close().unwrap();
    let journal = path.join(format!("retirement-{request}.sqlite3"));
    let fault = rusqlite::Connection::open(&journal).unwrap();
    fault.key(None::<&str>, [87u8; 32], false).unwrap();
    fault.execute_batch("CREATE TRIGGER injected_read_audit BEFORE INSERT ON event BEGIN SELECT RAISE(ABORT,'INJECT_AUDIT'); END;").unwrap();
    fault.close().unwrap();
    let mut r = ptds_sqlite::Retirement::resume(scope, &path, &request, &recovery, None).unwrap();
    assert_eq!(r.status(&C.utc()).unwrap_err().code, "AUDIT_UNAVAILABLE");
    r.close().unwrap();
}
#[test]
fn manifest_admission_is_checked_against_independent_database_before_creation() {
    let (scope, path, ids) = setup("admission-backup");
    let key = DataKey::local(vec![32; 32]).unwrap();
    let portable =
        DataKey::recovery_phrase(b"SYNTHETIC O3 isolated recovery phrase".to_vec()).unwrap();
    let targetkey = DataKey::local(vec![33; 32]).unwrap();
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
    std::fs::write(
        staging.join("manifest.json"),
        canonical::bytes(&manifest).unwrap(),
    )
    .unwrap();
    std::fs::rename(&staging, &target).unwrap();
    s.finish_maintenance(
        m,
        "PUBLISHED",
        Some(&canonical::digest("export/1", &manifest).unwrap()),
    )
    .unwrap();
    for field in [
        "admission",
        "admission_digest",
        "space_id",
        "principal_id",
        "data_revision",
        "history_revision",
        "branch_id",
        "schema",
        "contract",
    ] {
        let mut bad = manifest.clone();
        bad[field] = if field == "admission" {
            let mut x = bad[field].clone();
            x["default_retention_deadline"] = json!("2026-11-19");
            x
        } else {
            json!("invalid")
        };
        let bytes = canonical::bytes(&bad).unwrap();
        std::fs::write(target.join("manifest.json"), &bytes).unwrap();
        let dest = scope
            .target("spaces", &format!("reject-{field}-{}", std::process::id()))
            .unwrap();
        let mut a=se.prepare_action("RESTORE",json!({"target":dest.to_str().unwrap(),"manifest_sha256":canonical::sha256(&bytes)}),&mut R,&ids,&C).unwrap();
        assert!(
            Store::restore_encrypted(
                scope.clone(),
                &target,
                &dest,
                &se,
                &mut a,
                &C,
                &|| false,
                &portable,
                &targetkey
            )
            .is_err()
        );
        assert!(!dest.exists());
    }
    std::fs::write(
        target.join("manifest.json"),
        canonical::bytes(&manifest).unwrap(),
    )
    .unwrap();
    s.close().unwrap();
}
#[test]
fn foreign_session_cannot_consume_creation_confirmation() {
    let (scope, p, ids) = setup("session");
    let key = DataKey::local(vec![14; 32]).unwrap();
    let one = Session::new_in_branch(
        ids.next().unwrap(),
        ids.next().unwrap(),
        ids.next().unwrap(),
        1,
        &ids,
    )
    .unwrap();
    let other = Session::new_in_branch(
        one.context().unwrap().space.clone(),
        one.context().unwrap().principal.clone(),
        one.context().unwrap().branch.clone(),
        1,
        &ids,
    )
    .unwrap();
    let mut a = one
        .prepare_profile_action(
            "CREATE_SPACE",
            json!({"target":p.to_str().unwrap()}),
            &fixture_profile(),
            &mut R,
            &ids,
            &C,
        )
        .unwrap();
    assert!(Store::create_admitted(scope, &p, &ids, &key, &other, &mut a, &C).is_err());
    assert!(!p.exists());
}

fn fix_backup(
    label: &str,
) -> (
    Store,
    Session,
    HostStorageScope,
    PathBuf,
    PathBuf,
    I,
    DataKey,
    serde_json::Value,
) {
    let (scope, path, ids) = setup(label);
    let key = DataKey::local(vec![66; 32]).unwrap();
    let recovery = DataKey::local(vec![88; 32]).unwrap();
    let mut s = create(scope.clone(), &path, &ids, &key).unwrap();
    let se = s.session(&ids).unwrap();
    let target = scope
        .target("backups", path.file_name().unwrap().to_str().unwrap())
        .unwrap();
    let mut a=se.prepare_action("BACKUP",json!({"scope":"COMPLETE_SPACE","target":target,"data_revision":s.revision_for_confirmation().unwrap(),"history_revision":s.history_for_confirmation().unwrap()}),&mut R,&ids,&C).unwrap();
    let m = s.begin_maintenance(&se, &mut a, &C).unwrap();
    let stage = scope
        .root()
        .join("backups")
        .join(format!(".partial-{}", m.id()));
    std::fs::create_dir(&stage).unwrap();
    let manifest = s
        .backup_encrypted(&m, &stage, &|| false, &recovery)
        .unwrap();
    std::fs::write(
        stage.join("manifest.json"),
        canonical::bytes(&manifest).unwrap(),
    )
    .unwrap();
    std::fs::rename(stage, &target).unwrap();
    s.finish_maintenance(
        m,
        "PUBLISHED",
        Some(&canonical::digest("export/1", &manifest).unwrap()),
    )
    .unwrap();
    (s, se, scope, path, target, ids, recovery, manifest)
}
#[test]
fn fix_retirement_durable_step_faults_resume_original_request() {
    for (idx,sql) in [
  "CREATE TRIGGER fault BEFORE INSERT ON event WHEN NEW.operation='COMMITTED' BEGIN SELECT RAISE(ABORT,'FAULT');END;",
  "CREATE TRIGGER fault BEFORE UPDATE ON step WHEN NEW.kind='FILE' AND NEW.state='DONE' BEGIN SELECT RAISE(ABORT,'FAULT');END;",
  "CREATE TRIGGER fault BEFORE UPDATE ON step WHEN NEW.kind='DIRECTORY' AND NEW.state='DONE' BEGIN SELECT RAISE(ABORT,'FAULT');END;",
  "CREATE TRIGGER fault BEFORE INSERT ON step WHEN NEW.kind='DIRECTORY' BEGIN SELECT RAISE(ABORT,'FAULT');END;"
 ].iter().enumerate() {
  let (mut s,se,scope,path,target,ids,recovery,_)=fix_backup(&format!("step-{idx}"));
  let preview=s.retirement_preview(&se,std::slice::from_ref(&target),&C.utc()).unwrap();
  let mut a=se.prepare_profile_action("RETIRE_ASSETS",preview,&fixture_profile(),&mut R,&ids,&C).unwrap();let req=a.request().to_owned();
  let mut retirement=s.begin_retirement(&se,&mut a,&recovery,&C).unwrap();
  let fault=rusqlite::Connection::open(path.join(format!("retirement-{req}.sqlite3"))).unwrap();fault.key(None::<&str>,[88u8;32],false).unwrap();fault.execute_batch(sql).unwrap();
  let mut erases=0;assert!(retirement.execute(&mut |_|{erases+=1;Ok(())},&C,&||false).is_err());
  fault.execute_batch("DROP TRIGGER fault").unwrap();fault.close().unwrap();retirement.close().unwrap();
  let mut resumed=ptds_sqlite::Retirement::resume(scope,&path,&req,&recovery,None).unwrap();
  assert_eq!(resumed.execute(&mut |_|{erases+=1;Ok(())},&C,&||false).unwrap()["state"],"COMMITTED");
  assert_eq!(erases,1);assert!(!target.exists());assert!(!path.join("space.sqlite3").exists());
  std::fs::create_dir(&target).unwrap();std::fs::write(target.join("new-object"),b"SYNTHETIC UNSELECTED").unwrap();
  assert_eq!(resumed.execute(&mut |_|panic!("committed must not erase"),&C,&||false).unwrap()["request_id"],req);
  assert!(target.join("new-object").exists());resumed.close().unwrap();
 }
}
#[test]
fn fix_retirement_replacements_missing_unselected_and_legacy_refused() {
    for mode in [
        "new-dir",
        "symlink",
        "unselected",
        "missing",
        "legacy",
        "legacy2",
        "missing-close-proof",
    ] {
        let (mut s, se, scope, path, target, ids, recovery, _) = fix_backup(mode);
        let inv = s
            .retirement_preview(&se, std::slice::from_ref(&target), &C.utc())
            .unwrap();
        let mut a = se
            .prepare_profile_action("RETIRE_ASSETS", inv, &fixture_profile(), &mut R, &ids, &C)
            .unwrap();
        let req = a.request().to_owned();
        let mut retirement = s.begin_retirement(&se, &mut a, &recovery, &C).unwrap();
        let fault =
            rusqlite::Connection::open(path.join(format!("retirement-{req}.sqlite3"))).unwrap();
        fault.key(None::<&str>, [88u8; 32], false).unwrap();
        if ["new-dir", "symlink"].contains(&mode) {
            fault.execute_batch("CREATE TRIGGER fault BEFORE INSERT ON event WHEN NEW.operation='COMMITTED' BEGIN SELECT RAISE(ABORT,'FAULT');END;").unwrap();
            assert!(retirement.execute(&mut |_| Ok(()), &C, &|| false).is_err());
            assert!(!target.exists());
            fault.execute_batch("DROP TRIGGER fault").unwrap();
            if mode == "new-dir" {
                std::fs::create_dir(&target).unwrap();
            } else {
                std::os::unix::fs::symlink(&path, &target).unwrap();
            }
        } else if mode == "unselected" {
            std::fs::write(target.join("keep"), b"SYNTHETIC KEEP").unwrap();
        } else if mode == "missing" {
            std::fs::remove_file(target.join("manifest.json")).unwrap();
        } else if mode == "missing-close-proof" {
            fault
                .execute_batch("DELETE FROM close_intent; DELETE FROM step;")
                .unwrap();
        } else {
            fault
                .pragma_update(None, "user_version", if mode == "legacy" { 1 } else { 2 })
                .unwrap();
        }
        fault.close().unwrap();
        retirement.close().unwrap();
        if mode == "legacy" || mode == "legacy2" {
            assert_eq!(
                ptds_sqlite::Retirement::resume(scope, &path, &req, &recovery, None)
                    .err()
                    .unwrap()
                    .code,
                "RETIREMENT_LEGACY_RECOVERY_REQUIRED"
            );
            assert!(path.join("space.sqlite3").exists());
            continue;
        }
        let mut resumed =
            ptds_sqlite::Retirement::resume(scope, &path, &req, &recovery, None).unwrap();
        assert!(
            resumed.execute(&mut |_| Ok(()), &C, &|| false).is_err(),
            "{mode}"
        );
        if mode == "unselected" {
            assert_eq!(
                std::fs::read(target.join("keep")).unwrap(),
                b"SYNTHETIC KEEP"
            );
        }
        if mode == "missing" || mode == "legacy" {
            assert!(path.join("space.sqlite3").exists());
        }
        resumed.close().unwrap();
        if mode == "symlink" {
            std::fs::remove_file(&target).unwrap();
        }
    }
}
#[test]
fn fix_restore_supplier_preflight_and_compatibility() {
    let (s, se, scope, path, backup, ids, recovery, manifest) = fix_backup("supply");
    let original = std::fs::read(backup.join("space.sqlite3")).unwrap();
    for (idx, mode) in [
        "wrong-key",
        "identity",
        "expired",
        "cancel",
        "existing",
        "foreign",
        "valid",
        "supplier-error",
        "post-cancel",
        "post-target",
        "reuse",
    ]
    .iter()
    .enumerate()
    {
        let target = scope
            .target("spaces", &format!("supplier-{}-{idx}", std::process::id()))
            .unwrap();
        let mut current = manifest.clone();
        if *mode == "identity" {
            current["principal_id"] = json!("wrong");
        }
        let raw = canonical::bytes(&current).unwrap();
        std::fs::write(backup.join("manifest.json"), &raw).unwrap();
        let mut a = se
            .prepare_action(
                "RESTORE",
                json!({"target":target,"manifest_sha256":canonical::sha256(&raw)}),
                &mut R,
                &ids,
                &C,
            )
            .unwrap();
        struct Late;
        impl Clock for Late {
            fn millis(&self) -> u64 {
                999999999
            }
            fn utc(&self) -> String {
                C.utc()
            }
        }
        let clock: &dyn Clock = if *mode == "expired" { &Late } else { &C };
        let calls = std::cell::Cell::new(0);
        let cancel = std::cell::Cell::new(*mode == "cancel");
        if *mode == "existing" {
            std::fs::create_dir(&target).unwrap();
        }
        let wrong = DataKey::local(vec![1; 32]).unwrap();
        let other = Session::new_in_branch(
            ids.next().unwrap(),
            ids.next().unwrap(),
            ids.next().unwrap(),
            1,
            &ids,
        )
        .unwrap();
        if *mode == "reuse" {
            a.consume(&se, &C).unwrap();
        }
        let result = Store::restore_encrypted_with_key(
            scope.clone(),
            &backup,
            &target,
            if *mode == "foreign" { &other } else { &se },
            &mut a,
            clock,
            &|| cancel.get(),
            if *mode == "wrong-key" {
                &wrong
            } else {
                &recovery
            },
            || {
                calls.set(calls.get() + 1);
                assert!(!target.exists());
                if *mode == "supplier-error" {
                    return Err(ptds_app::Error::new("CREDENTIAL_SAVE_UNKNOWN"));
                }
                if *mode == "post-cancel" {
                    cancel.set(true);
                }
                if *mode == "post-target" {
                    std::fs::create_dir(&target).unwrap();
                    std::fs::write(target.join("keep"), b"SYNTHETIC").unwrap();
                }
                DataKey::local(vec![77; 32])
            },
        );
        if *mode == "valid" {
            result.unwrap();
            assert_eq!(calls.get(), 1);
            let restored = Store::open_encrypted(
                scope.clone(),
                &target,
                &DataKey::local(vec![77; 32]).unwrap(),
            )
            .unwrap();
            restored.close().unwrap();
        } else {
            assert!(result.is_err(), "{mode}");
            assert_eq!(
                calls.get(),
                if ["supplier-error", "post-cancel", "post-target"].contains(mode) {
                    1
                } else {
                    0
                },
                "{mode}"
            );
            if !["existing", "post-target"].contains(mode) {
                assert!(!target.exists());
            }
        }
    }
    std::fs::write(
        backup.join("manifest.json"),
        canonical::bytes(&manifest).unwrap(),
    )
    .unwrap();
    let target = scope
        .target("spaces", &format!("old-entry-{}", std::process::id()))
        .unwrap();
    let mut a=se.prepare_action("RESTORE",json!({"target":target,"manifest_sha256":canonical::sha256(&canonical::bytes(&manifest).unwrap())}),&mut R,&ids,&C).unwrap();
    Store::restore_encrypted(
        scope.clone(),
        &backup,
        &target,
        &se,
        &mut a,
        &C,
        &|| false,
        &recovery,
        &DataKey::local(vec![78; 32]).unwrap(),
    )
    .unwrap();
    Store::open_encrypted(scope, &target, &DataKey::local(vec![78; 32]).unwrap())
        .unwrap()
        .close()
        .unwrap();
    assert_eq!(
        std::fs::read(backup.join("space.sqlite3")).unwrap(),
        original
    );
    assert!(path.join("space.sqlite3").exists());
    s.close().unwrap();
}

fn fixture_profile() -> ptds_app::provider_admission::AssetProfile {
    if std::env::var("PTDS_CONNECT_RESTORE_TEST").as_deref() == Ok("1") {
        let root = std::path::PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
        ptds_app::connect_contract::RuntimeAdmission::engineering(
            &std::fs::read(root.join("fixtures/release.json")).unwrap(),
            &ptds_app::connect_contract::unhex(
                &std::fs::read_to_string(root.join("fixtures/public-key.txt")).unwrap(),
            )
            .unwrap(),
            &"d".repeat(32),
            1794528000,
        )
        .unwrap()
        .profile()
    } else {
        ptds_app::provider_admission::AssetProfile::synthetic()
    }
}
