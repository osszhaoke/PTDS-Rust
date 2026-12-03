//! Fictional configuration only. No network or provider credentials.
use ptds_auth_service::config::Config;
fn config() -> Config {
    serde_json::from_value(serde_json::json!({
        "format":"PTDS-AUTH-PRODUCTION/2","listen":"127.0.0.1:18471",
        "origin":"https://auth.example.com","vendor_origin":"https://api.ouraring.com",
        "app_id":"ptds.fixture","app_version":"2","oura_client_id":"fictional-client",
        "oura_client_secret":"fictional-secret-not-an-account","whoop_client_secret":""
    }))
    .unwrap()
}
#[test]
fn production_configuration_has_fixed_endpoints_and_build_separation() {
    let c = config();
    assert_eq!(c.validate().is_ok(), !cfg!(feature = "synthetic"));
    assert_eq!(
        c.authorize_endpoint("OURA").unwrap(),
        "https://cloud.ouraring.com/oauth/authorize"
    );
    assert_eq!(
        c.token_endpoint("OURA").unwrap(),
        "https://api.ouraring.com/oauth/token"
    );
    assert_eq!(
        c.redirect("OURA").unwrap(),
        "https://auth.example.com/callback/OURA"
    );
    assert_eq!(c.client("OURA").unwrap().2, "daily");
    assert!(c.client("WHOOP").is_err());
    assert!(!c.credential("SYNTHETIC-ACCESS"));
    assert!(!c.credential("with\nnewline"));
    for url in [
        "http://127.0.0.1:18472",
        "https://attacker.example",
        "https://api.ouraring.com/other",
    ] {
        let mut c = config();
        c.vendor_origin = url.into();
        assert!(c.validate().is_err());
    }
    let mut c = config();
    c.listen = "0.0.0.0:18471".into();
    assert!(c.validate().is_err());
    let mut c = config();
    c.origin = "https://user@auth.example.com".into();
    assert!(c.validate().is_err());
}

#[test]
fn registered_whoop_broker_is_sleep_only_and_never_uses_the_oura_application() {
    let mut c = config();
    c.format = "PTDS-AUTH-PRODUCTION/3-WHOOP-SLEEP".into();
    c.app_id = "ptds.connect.whoop.sleep".into();
    c.vendor_origin = "https://api.prod.whoop.com".into();
    c.whoop_client_id = "fictional-whoop-id".into();
    c.whoop_client_secret = "fixture-only-secret".into();
    assert!(c.validate().is_err());
    c.oura_client_id.clear();
    c.oura_client_secret.clear();
    assert_eq!(c.validate().is_ok(), !cfg!(feature="synthetic"));
    assert!(c.client("OURA").is_err());
    assert_eq!(c.authorize_endpoint("WHOOP").unwrap(),"https://api.prod.whoop.com/oauth/oauth2/auth");
    assert_eq!(c.token_endpoint("WHOOP").unwrap(),"https://api.prod.whoop.com/oauth/oauth2/token");
    assert_eq!(c.redirect("WHOOP").unwrap(),"https://auth.example.com/callback/WHOOP");
    assert!(c.scope_matches("WHOOP","read:sleep offline").unwrap());
    for scope in ["", "read:sleep","offline read:cycles","offline read:sleep read:profile","offline offline"] {
        assert!(!c.scope_matches("WHOOP",scope).unwrap());
    }
    c.whoop_client_id.clear();
    assert!(c.validate().is_err());
}

#[test]
#[cfg(unix)]
fn administrator_input_owner_permissions_and_links() {
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };
    let base = std::path::PathBuf::from(
        std::env::var_os("PTDS_TEST_ROOT").expect("registered isolated test root"),
    );
    fs::create_dir_all(&base).unwrap();
    let p = base.join("admin-input");
    let f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&p)
        .unwrap();
    drop(f);
    fs::set_permissions(&p, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(ptds_auth_service::config::protected_input(&p).is_ok());
    fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        ptds_auth_service::config::protected_input(&p)
            .unwrap_err()
            .code,
        "ADMIN_INPUT_PROTECTION"
    );
    fs::set_permissions(&p, fs::Permissions::from_mode(0o600)).unwrap();
    let link = base.join("link");
    symlink(&p, &link).unwrap();
    assert!(ptds_auth_service::config::protected_input(&link).is_err());
    let hard = base.join("hard");
    fs::hard_link(&p, &hard).unwrap();
    assert!(ptds_auth_service::config::protected_input(&p).is_err());
    assert!(ptds_auth_service::config::protected_input(&base.join("missing")).is_err());
    // Objects remain as test evidence; no unrelated credential access.
}

#[test]
#[cfg(unix)]
fn missing_journal_key_is_rejected_before_listener_without_secret_output() {
    use std::{fs,os::unix::fs::PermissionsExt,process::Command};
    if cfg!(feature="synthetic") {return;}
    let root=std::path::PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").expect("isolated root"));fs::create_dir_all(&root).unwrap();
    let input=root.join("fictional-config.json");fs::write(&input,serde_json::to_vec(&config()).unwrap()).unwrap();fs::set_permissions(&input,fs::Permissions::from_mode(0o600)).unwrap();
    let journal=root.join("must-not-create-journal");let absent=root.join("missing-journal-key");
    let output=Command::new(env!("CARGO_BIN_EXE_ptds-auth-service")).args([&input,&journal,&absent]).output().unwrap();
    assert!(!output.status.success());assert!(!journal.exists());
    assert!(!String::from_utf8_lossy(&output.stdout).contains("AUTH_SERVICE_READY"));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("fictional-secret"));
}

#[test]
fn standing_broker_admits_only_cycle_sleep_and_offline() {
    let mut c=config();
    c.format="PTDS-AUTH-PRODUCTION/4-WHOOP-STANDING".into();
    c.app_id="ptds.connect.whoop.standing".into();
    c.vendor_origin="https://api.prod.whoop.com".into();
    c.oura_client_id.clear(); c.oura_client_secret.clear();
    c.whoop_client_id="fictional-whoop-id".into(); c.whoop_client_secret="fixture-only-secret".into();
    assert_eq!(c.validate().is_ok(),!cfg!(feature="synthetic"));
    assert!(c.client("OURA").is_err());assert_eq!(c.redirect("WHOOP").unwrap(),"https://auth.example.com/callback/WHOOP");
    assert!(c.scope_matches("WHOOP","read:sleep offline read:cycles").unwrap());
    for bad in ["","read:sleep offline","offline read:sleep read:profile","offline offline read:sleep read:cycles"] {
        assert!(!c.scope_matches("WHOOP",bad).unwrap());
    }
}
