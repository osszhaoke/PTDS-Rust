#[path = "../src/config_install.rs"]
mod config_install;
use ptds_app::connect_contract::unhex;
use std::{fs, path::PathBuf};
#[test]
fn install_confirmation_boundary_atomicity_and_original_preservation() {
    let root = PathBuf::from(std::env::var_os("PTDS_INSTALL_TEST_ROOT").expect("isolated root"));
    let fixtures =
        PathBuf::from(std::env::var_os("PTDS_RELEASE_FIXTURES").expect("fictional signed inputs"));
    fs::create_dir_all(&root).unwrap();
    let signed = fixtures.join("signed.json");
    let key = unhex(&fs::read_to_string(fixtures.join("test-public.hex")).unwrap()).unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let target = root.join("install");
    let pending = config_install::prepare(&signed, &target, &key, now).unwrap();
    assert!(!target.exists());
    assert_eq!(
        pending
            .install(&target, &key, now, &|| true)
            .unwrap_err()
            .code,
        "CANCELLED"
    );
    assert!(!target.exists());
    let pending = config_install::prepare(&signed, &target, &key, now).unwrap();
    assert!(pending.summary()["release"].is_object());
    pending.install(&target, &key, now, &|| false).unwrap();
    let old = fs::read(target.join("release.json")).unwrap();
    assert_eq!(old, fs::read(&signed).unwrap());
    assert!(!target.join("spaces").exists());
    assert!(config_install::prepare(&signed, &target, &[0; 32], now).is_err());
    assert!(config_install::prepare(&signed, &target, &key, now + 7200).is_err());
    let pending = config_install::prepare(&signed, &target, &key, now).unwrap();
    let calls = std::cell::Cell::new(0);
    assert_eq!(
        pending
            .install(&target, &key, now, &|| {
                let n = calls.get() + 1;
                calls.set(n);
                n >= 2
            })
            .unwrap_err()
            .code,
        "CANCELLED"
    );
    assert_eq!(fs::read(target.join("release.json")).unwrap(), old);
    let disabled=fixtures.join("disabled-signed.json");
    let pending=config_install::prepare(&disabled,&target,&key,now).unwrap();
    fs::write(target.join("unrelated-synthetic-sentinel"),b"preserve-me").unwrap();
    pending.install(&target,&key,now,&||false).unwrap();
    assert_eq!(fs::read(target.join("unrelated-synthetic-sentinel")).unwrap(),b"preserve-me");
    let stored=ptds_app::connect_contract::RuntimeAdmission::historical_configuration(&fs::read(target.join("release.json")).unwrap(),&key,&"1".repeat(32)).unwrap();
    assert_eq!(stored.current(now).unwrap_err().code,"RUNTIME_ACCESS_DISABLED");
    let pending = config_install::prepare(&signed, &target, &key, now).unwrap();
    fs::write(target.join("release.json"), b"changed-after-review").unwrap();
    assert_eq!(
        pending
            .install(&target, &key, now, &|| false)
            .unwrap_err()
            .code,
        "CONFIGURATION_CHANGED"
    );
    assert_eq!(
        fs::read(target.join("release.json")).unwrap(),
        b"changed-after-review"
    );
    #[cfg(unix)]
    {
        let link = root.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(config_install::prepare(&signed, &link, &key, now).is_err());
        std::fs::remove_file(&link).unwrap(); // Release only our transient rejection fixture.
    }
    assert!(config_install::prepare(&signed, &root.join("../escape"), &key, now).is_err());
    assert!(
        config_install::prepare(
            &signed,
            &root,
            &unhex("363be23ecaed2cada6b2b6ea66656ed83af34fe6095e5a15815c44ffaa7494d0").unwrap(),
            now
        )
        .is_err()
    );
}


#[test]
fn connection_policy_installs_without_creating_assets_or_replacing_an_asset_policy() {
    let root = PathBuf::from(std::env::var_os("PTDS_INSTALL_TEST_ROOT").expect("isolated root")).join("v3");
    let fixtures = PathBuf::from(std::env::var_os("PTDS_RELEASE_FIXTURES").expect("fictional signed inputs"));
    let key = unhex(&fs::read_to_string(fixtures.join("test-public.hex")).unwrap()).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let signed = fixtures.join("signed.json");
    let target = root.join("asset-config");
    config_install::prepare(&signed, &target, &key, now).unwrap().install(&target, &key, now, &|| false).unwrap();
    let connection_config = fixtures.join("signed-v3.json");
    let isolated = root.join("connection-config");
    let install = config_install::prepare(&connection_config, &isolated, &key, now).unwrap();
    assert!(install.admission.profile().is_connection_only());
    install.install(&isolated, &key, now, &|| false).unwrap();
    assert!(!isolated.join("spaces").exists());
    assert_eq!(config_install::prepare(&signed, &isolated, &key, now).err().unwrap().code,
        "CONFIGURATION_MIGRATION_REQUIRED");
    assert_eq!(config_install::prepare(&connection_config, &target, &key, now).err().unwrap().code,
        "CONFIGURATION_MIGRATION_REQUIRED");
    assert_eq!(fs::read(isolated.join("release.json")).unwrap(), fs::read(&connection_config).unwrap());
}

#[test]
fn direct_release_install_respects_confirmation_and_connection_only_scope() {
    let target=PathBuf::from(std::env::var_os("PTDS_INSTALL_TEST_ROOT").unwrap()).join("direct");
    let fixtures=PathBuf::from(std::env::var_os("PTDS_RELEASE_FIXTURES").unwrap());
    let key=unhex(&fs::read_to_string(fixtures.join("direct-public.hex")).unwrap()).unwrap();
    let source=fixtures.join("direct-release.json");
    let now=1794528000;
    assert_eq!(config_install::prepare(&source,&target,&[0;32],now).err().unwrap().code,"RELEASE_SIGNATURE");
    let preview=config_install::prepare(&source,&target,&key,now).unwrap();
    assert!(preview.admission.profile().is_connection_only());
    let summary = preview.summary();
    assert_eq!(summary["local_callbacks"], serde_json::json!({
        "OURA": "http://127.0.0.1:8765/oauth/oura/callback",
        "WHOOP": "http://127.0.0.1:8765/oauth/whoop/callback"
    }));
    assert_eq!(summary["release"], serde_json::from_slice::<serde_json::Value>(&fs::read(&source).unwrap()).unwrap()["release"]);
    assert_eq!(preview.install(&target,&key,now,&||true).unwrap_err().code,"CANCELLED");
    assert!(!target.exists());
    config_install::prepare(&source,&target,&key,now).unwrap().install(&target,&key,now,&||false).unwrap();
    assert_eq!(fs::read(target.join("release.json")).unwrap(),fs::read(source).unwrap());
    assert!(!target.join("spaces").exists());
}

#[test]
fn owner_install_api_v2_replaces_only_after_confirmation() {
    install_pinned_oura_configuration(false);
}

#[test]
fn owner_install_moi_profile_replaces_api_v2_only_on_confirmation() {
    install_pinned_oura_configuration(true);
}

fn install_pinned_oura_configuration(moi: bool) {
    let target = PathBuf::from(std::env::var_os("PTDS_INSTALL_TEST_ROOT").unwrap()).join("isolated-upgrade");
    let source = PathBuf::from(std::env::var_os("PTDS_OWNER_CONFIG").unwrap());
    let old = PathBuf::from(std::env::var_os("PTDS_PREVIOUS_CONFIG").unwrap());
    let key = unhex(fs::read_to_string(std::env::var_os("PTDS_OWNER_PUBLIC").unwrap()).unwrap().trim()).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let installed = target.join("release.json");
    let initial = config_install::prepare(&old,&target,&key,now).unwrap();
    if moi {
        assert_eq!(initial.summary()["oura_api_profile"]["issuer"],"https://api.ouraring.com");
    } else {
        assert!(initial.summary()["oura_api_profile"].is_null());
    }
    initial.install(&target,&key,now,&||false).unwrap();
    assert_eq!(config_install::prepare(&source,&target,&[0;32],now).err().unwrap().code,"RELEASE_SIGNATURE");
    let preview = config_install::prepare(&source,&target,&key,now).unwrap();
    let summary = preview.summary();
    let expected = if moi { serde_json::json!({
        "issuer":"https://moi.ouraring.com/oauth/v2/ext/oauth-anonymous",
        "authorize":"https://moi.ouraring.com/oauth/v2/ext/oauth-authorize",
        "token":"https://moi.ouraring.com/oauth/v2/ext/oauth-token","scope":"extapi:daily"})
    } else { serde_json::json!({
        "issuer":"https://api.ouraring.com","authorize":"https://api.ouraring.com/v2/oauth/authorize",
        "token":"https://api.ouraring.com/v2/oauth/token","scope":"extapi:daily"}) };
    assert_eq!(summary["oura_api_profile"],expected);
    assert_eq!(summary["local_callbacks"],serde_json::json!({"OURA":"http://localhost:8780/oauth/oura/callback"}));
    assert_eq!(preview.install(&target,&key,now,&||true).unwrap_err().code,"CANCELLED");
    assert_eq!(fs::read(&installed).unwrap(),fs::read(&old).unwrap());
    config_install::prepare(&source,&target,&key,now).unwrap().install(&target,&key,now,&||false).unwrap();
    assert_eq!(fs::read(&installed).unwrap(),fs::read(&source).unwrap());
    let reopened=config_install::prepare(&installed,&target,&key,now).unwrap();
    assert_eq!(reopened.summary(),summary);
    assert!(reopened.admission.profile().require_health_access().is_err());
    assert!(reopened.admission.provider("WHOOP",now).is_err());
    assert!(reopened.admission.release().oauth_targets("WHOOP").is_err());
}

#[test]
fn owner_install_verified_oura_only_cancel_confirm_reopen() {
    let target=PathBuf::from(std::env::var_os("PTDS_INSTALL_TEST_ROOT").unwrap()).join("owner");
    let key=unhex(fs::read_to_string(std::env::var_os("PTDS_OWNER_PUBLIC").unwrap()).unwrap().trim()).unwrap();
    let source=PathBuf::from(std::env::var_os("PTDS_OWNER_CONFIG").unwrap());
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    assert_eq!(config_install::prepare(&source,&target,&[0;32],now).err().unwrap().code,"RELEASE_SIGNATURE");
    let preview=config_install::prepare(&source,&target,&key,now).unwrap();
    let view=preview.summary();
    assert_eq!(view["local_callbacks"],serde_json::json!({"OURA":"http://localhost:8780/oauth/oura/callback"}));
    let p=&view["release"]["app_policy"];
    assert_eq!(p["app"]["providers"][0]["scopes"],serde_json::json!(["daily"]));
    assert_eq!(p["app"]["providers"][1]["status"],"UNCONFIGURED");
    assert!(preview.admission.profile().require_health_access().is_err());
    for scope in ["export","encrypted_backup","isolated_restore"] {assert_eq!(p["policy"][scope],false);}
    assert_eq!(preview.install(&target,&key,now,&||true).unwrap_err().code,"CANCELLED");assert!(!target.exists());
    config_install::prepare(&source,&target,&key,now).unwrap().install(&target,&key,now,&||false).unwrap();
    let installed=target.join("release.json");assert_eq!(fs::read(&installed).unwrap(),fs::read(&source).unwrap());
    let reopened=config_install::prepare(&installed,&target,&key,now).unwrap();assert_eq!(reopened.summary(),view);
    assert!(reopened.admission.provider("OURA",now).is_ok());assert!(reopened.admission.provider("WHOOP",now).is_err());assert!(!target.join("spaces").exists());
}

#[test]
#[ignore = "requires isolated offline WHOOP standing and MOI configurations signed by the same fictional issuer"]
fn whoop_standing_installs_on_clean_space_and_preserves_an_existing_moi_installation() {
    let root=PathBuf::from(std::env::var_os("PTDS_INSTALL_TEST_ROOT").expect("isolated fixture directory"));
    let configs=PathBuf::from(std::env::var_os("PTDS_RELEASE_FIXTURES").expect("public fictional inputs"));
    let whoop=configs.join("signed.json");
    let old=configs.join("old-signed.json");
    let key=unhex(fs::read_to_string(configs.join("fictional-public.hex")).unwrap().trim()).unwrap();
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let clean=root.join("fresh");
    let prepared=config_install::prepare(&whoop,&clean,&key,now).unwrap();
    assert!(prepared.admission.release().app_policy.whoop_standing());
    assert_eq!(prepared.summary()["local_callbacks"]["WHOOP"],"https://broker-qualification.operator-lab.org/callback/WHOOP");
    assert!(prepared.install(&clean,&key,now,&||true).is_err());
    assert!(!clean.join("release.json").exists());
    config_install::prepare(&whoop,&clean,&key,now).unwrap().install(&clean,&key,now,&||false).unwrap();
    assert_eq!(fs::read(clean.join("release.json")).unwrap(),fs::read(&whoop).unwrap());
    let existing=root.join("original-config");
    config_install::prepare(&old,&existing,&key,now).unwrap().install(&existing,&key,now,&||false).unwrap();
    let old_bytes=fs::read(existing.join("release.json")).unwrap();
    assert_eq!(config_install::prepare(&whoop,&existing,&key,now).err().unwrap().code,"CONFIGURATION_MIGRATION_REQUIRED");
    assert_eq!(fs::read(existing.join("release.json")).unwrap(),old_bytes);
}
