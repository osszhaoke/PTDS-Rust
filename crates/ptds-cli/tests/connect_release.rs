//! Fictional keys/configuration only, no account or network.
use ptds_app::connect_contract::{RuntimeAdmission, unhex};
use std::{fs, path::PathBuf, process::Command};

#[cfg(unix)]
#[test]
fn whoop_local_commands_use_signed_application_settings() {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
    use ptds_app::{canonical, connect_contract::{OURA_MOI_PROFILE, WHOOP_STANDING_SCOPE, hex}};
    use serde_json::{Value, json};
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    let root = PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap()).join("whoop-release");
    fs::create_dir(&root).unwrap();
    let exe = env!("CARGO_BIN_EXE_connect-release");
    let private = root.join("fictional.pk8");
    let public = root.join("public.hex");
    assert!(Command::new(exe).arg("generate-test-key").arg(&private).arg(&public).status().unwrap().success());
    let key = Ed25519KeyPair::from_pkcs8(&fs::read(&private).unwrap()).unwrap();
    let signed = |field: &str, value: &Value| {
        let signature = hex(key.sign(&canonical::bytes(value).unwrap()).as_ref());
        json!({(field): value, "signature": signature})
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let template: Value = serde_json::from_str(include_str!(
        "../../../resources/connect/production-profile-template-v4.json"
    )).unwrap();
    let mut release = template["release"].clone();
    release["format"] = json!(OURA_MOI_PROFILE);
    release["auth_origin"] = json!("http://localhost:8780");
    release["vendor_origin"] = json!("https://moi.ouraring.com");
    release["issued_unix"] = json!((now - 600).to_string());
    release["expires_unix"] = json!((now + 7200).to_string());
    release["new_access_enabled"] = json!(true);
    let policy = &mut release["app_policy"];
    policy["app"]["app_id"] = json!("ptds.fictional.settings-test");
    policy["app"]["providers"][0]["client_id"] = json!("fictional-oura-settings-test");
    policy["app"]["providers"][1]["client_id"] = json!("");
    policy["app"]["providers"][1]["status"] = json!("UNCONFIGURED");
    policy["policy"]["connection_scope"]["service_origin"] = json!("http://localhost:8780");
    policy["policy"]["connection_scope"]["basis_sha256"] = json!(canonical::sha256(b"fictional basis"));
    let base = root.join("base.json");
    let bytes = serde_json::to_vec(&signed("release", &release)).unwrap();
    let digest = canonical::sha256(&bytes);
    fs::write(&base, bytes).unwrap();
    let binding = root.join("binding.json");
    fs::write(&binding, serde_json::to_vec(&json!({
        "installation": "d".repeat(32), "base_file_sha256": digest, "space": "1".repeat(32),
        "principal": "2".repeat(32), "branch": "3".repeat(32), "epoch": "1",
        "installation_public_key": hex(key.public_key().as_ref()),
    })).unwrap()).unwrap();

    let start = (now - 10).to_string();
    let end = (now + 600).to_string();
    let invoke = |mode: &str, until: &str, out: &Path| {
        let key_path = if mode == "sign-whoop-local" { &private } else { &public };
        Command::new(exe).arg(mode).arg(key_path).arg(&base).arg(&binding)
            .args([start.as_str(), until]).arg(out).output().unwrap()
    };
    let refused = |mode: &str, until: &str, code: &str| {
        let out = root.join("refused.json");
        let result = invoke(mode, until, &out);
        assert_eq!(result.status.code(), Some(2));
        assert_eq!(String::from_utf8(result.stderr).unwrap().trim(), code);
        assert!(!out.exists());
    };
    for mode in ["prepare-whoop-local", "sign-whoop-local"] {
        refused(mode, &end, "WHOOP_APP_NOT_CONFIGURED");
    }
    let app = json!({
        "format":"PTDS-WHOOP-APPLICATION/1", "environment":"PRODUCTION", "base_file_sha256":digest,
        "client_id":"cw08-offline-application", "redirect_uri":"http://127.0.0.1:18147/oauth/whoop/callback",
        "scope":WHOOP_STANDING_SCOPE, "issued_unix":(now - 60).to_string(), "expires_unix":(now + 3600).to_string(),
    });
    let settings = root.join("whoop-application.json");
    let envelope = signed("grant", &app);
    fs::write(&settings, serde_json::to_vec(&envelope).unwrap()).unwrap();
    let prepared = root.join("prepared.json");
    let node = root.join("node.json");
    for (mode, out) in [("prepare-whoop-local", &prepared), ("sign-whoop-local", &node)] {
        let result = invoke(mode, &end, out);
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    }
    let grant: Value = serde_json::from_slice(&fs::read(&prepared).unwrap()).unwrap();
    let node_grant: Value = serde_json::from_slice(&fs::read(&node).unwrap()).unwrap();
    assert_eq!(grant, node_grant["grant"]);
    assert_eq!(grant["client_id"], app["client_id"]);
    assert_eq!(grant["redirect_uri"], app["redirect_uri"]);
    assert_eq!(grant["format"], "PTDS-WHOOP-LOCAL-SUPPLEMENT/1");
    assert_eq!(grant["expires_unix"], end);
    refused("sign-whoop-local", &(now + 3601).to_string(), "WHOOP_SUPPLEMENT_BINDING");

    let mut altered = envelope;
    altered["grant"]["client_id"] = json!("different-offline-application");
    fs::write(&settings, serde_json::to_vec(&altered).unwrap()).unwrap();
    for mode in ["prepare-whoop-local", "sign-whoop-local"] {
        refused(mode, &end, "WHOOP_SUPPLEMENT_SIGNATURE");
    }
    fs::write(&settings, fs::read(&node).unwrap()).unwrap();
    refused("prepare-whoop-local", &end, "WHOOP_SUPPLEMENT_FORMAT");
    fs::remove_file(&settings).unwrap();
    assert!(Command::new(exe).arg("verify-whoop-local").arg(&public).arg(&base)
        .arg(&binding).arg(&node).status().unwrap().success());
}

#[test]
fn release_tool_matches_existing_verifier_and_rejects_tampering() {
    let root = PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").expect("isolated root required"));
    fs::create_dir_all(&root).unwrap();
    let exe = env!("CARGO_BIN_EXE_connect-release");
    let key = root.join("test-private.pk8");
    let public = root.join("test-public.hex");
    let run = |args: Vec<String>| {
        let o = Command::new(exe).args(args).output().unwrap();
        assert!(!String::from_utf8_lossy(&o.stdout).contains("PRIVATE KEY"));
        o
    };
    assert!(
        run(vec![
            "generate-test-key".into(),
            key.display().to_string(),
            public.display().to_string()
        ])
        .status
        .success()
    );
    let mut release: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../resources/connect/production-profile-template-v2.json"
    ))
    .unwrap();
    let r = &mut release["release"];
    r["app_policy"]["app"]["app_id"] = serde_json::json!("ptds.fictional.production");
    r["app_policy"]["app"]["providers"][0]["client_id"] = serde_json::json!("fictional-client");
    r["app_policy"]["policy"]["rights_basis"] = serde_json::json!("a".repeat(64));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    r["issued_unix"] = serde_json::json!((now - 60).to_string());
    r["expires_unix"] = serde_json::json!((now + 3600).to_string());
    r["auth_origin"] = serde_json::json!("https://auth.example.com");
    r["new_access_enabled"] = serde_json::json!(true);
    let input = root.join("release.json");
    let output = root.join("signed.json");
    fs::write(&input, serde_json::to_vec(r).unwrap()).unwrap();
    let sign = |p: &std::path::Path, out: &std::path::Path| {
        run(vec![
            "sign".into(),
            key.display().to_string(),
            p.display().to_string(),
            out.display().to_string(),
        ])
    };
    let result = sign(&input, &output);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let raw = fs::read(&output).unwrap();
    let pk = unhex(&fs::read_to_string(&public).unwrap()).unwrap();
    let a = RuntimeAdmission::production(&raw, &pk, &"1".repeat(32), now).unwrap();
    assert!(a.is_production());
    assert!(
        run(vec![
            "verify".into(),
            public.display().to_string(),
            output.display().to_string()
        ])
        .status
        .success()
    );
    assert!(RuntimeAdmission::production(&raw, &[0; 32], &"1".repeat(32), now).is_err());
    let mut changed: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    changed["release"]["auth_origin"] = serde_json::json!("https://other.example.com");
    assert_eq!(
        RuntimeAdmission::production(
            &serde_json::to_vec(&changed).unwrap(),
            &pk,
            &"1".repeat(32),
            now
        )
        .err()
        .unwrap()
        .code,
        "RELEASE_SIGNATURE"
    );
    changed = serde_json::from_slice(&raw).unwrap();
    changed["signature"] = serde_json::json!("00".repeat(64));
    assert!(
        RuntimeAdmission::production(
            &serde_json::to_vec(&changed).unwrap(),
            &pk,
            &"1".repeat(32),
            now
        )
        .is_err()
    );
    let mut disabled:serde_json::Value=serde_json::from_slice(&fs::read(&input).unwrap()).unwrap();
    disabled["new_access_enabled"]=serde_json::json!(false);
    let disabled_input=root.join("disabled-release.json");let disabled_output=root.join("disabled-signed.json");
    fs::write(&disabled_input,serde_json::to_vec(&disabled).unwrap()).unwrap();
    assert!(sign(&disabled_input,&disabled_output).status.success());
    let disabled_admission=RuntimeAdmission::historical_configuration(&fs::read(&disabled_output).unwrap(),&pk,&"1".repeat(32)).unwrap();
    assert_eq!(disabled_admission.current(now).unwrap_err().code,"RUNTIME_ACCESS_DISABLED");
    let template: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../resources/connect/production-profile-template-v3.json"
    )).unwrap();
    let mut v3 = r.clone();
    v3["format"] = template["release"]["format"].clone();
    v3["app_policy"]["policy"] = template["release"]["app_policy"]["policy"].clone();
    let input_v3 = root.join("connection-config.json");
    let signed_v3 = root.join("signed-v3.json");
    fs::write(&input_v3, serde_json::to_vec(&v3).unwrap()).unwrap();
    assert!(!sign(&input_v3, &signed_v3).status.success());
    assert!(!signed_v3.exists());
    v3["app_policy"]["policy"]["connection_scope"] = serde_json::json!({
        "service_origin":r["auth_origin"],
        "basis_sha256":ptds_app::canonical::sha256(b"self-authored operator test scope")
    });
    fs::write(&input_v3, serde_json::to_vec(&v3).unwrap()).unwrap();
    assert!(sign(&input_v3, &signed_v3).status.success());
    let verified = RuntimeAdmission::production(&fs::read(&signed_v3).unwrap(), &pk, &"1".repeat(32), now).unwrap();
    assert!(verified.profile().is_connection_only());
    assert_eq!(verified.profile().require_health_access().unwrap_err().code, "HEALTH_CAPABILITY_NOT_ADMITTED");
    r["vendor_origin"] = serde_json::json!("https://other.example.com");
    fs::write(root.join("wrong.json"), serde_json::to_vec(r).unwrap()).unwrap();
    let bad = root.join("must-not-exist.json");
    assert!(!sign(&root.join("wrong.json"), &bad).status.success());
    assert!(!bad.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();
        let result = sign(&input, &bad);
        assert!(String::from_utf8_lossy(&result.stderr).contains("PRIVATE_KEY_PROTECTION"));
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert!(!sign(&input, &output).status.success());
    assert_eq!(fs::read(&output).unwrap(), raw);
    // No Store is constructed, so this proves signature compatibility, never SAVE permission.
}
#[cfg(unix)]
#[test]
fn owner_tool_exclusive_directory_and_public_output_only() {
    use std::os::unix::fs::MetadataExt;
    let root=std::path::PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap());
    std::fs::create_dir_all(&root).unwrap();let target=root.join("fictional-offline-issuer");
    let run=||std::process::Command::new(env!("CARGO_BIN_EXE_connect-release")).arg("generate-owner-key").arg(&target).output().unwrap();
    let first=run();assert!(first.status.success());assert!(first.stderr.is_empty());
    let public=std::fs::read(target.join("release-public.hex")).unwrap();
    assert_eq!(public.len(),64);assert!(public.iter().all(u8::is_ascii_hexdigit));
    assert_eq!(std::fs::metadata(&target).unwrap().mode()&0o777,0o700);
    assert_eq!(std::fs::metadata(target.join("release-private.pk8")).unwrap().mode()&0o777,0o600);
    let second=run();assert!(!second.status.success());assert_eq!(String::from_utf8(second.stderr).unwrap().trim(),"OWNER_DIRECTORY_EXISTS_OR_UNAVAILABLE");
    assert_eq!(std::fs::read(target.join("release-public.hex")).unwrap(),public);
}

#[test]
fn health7_offline_tool_domain_binding_and_fail_closed_files() {
    use ptds_app::{canonical,connect_contract::{SignedRelease,SignedHealth7Grant,VerifiedHealth7Grant,hex}};
    use aws_lc_rs::signature::{Ed25519KeyPair,KeyPair};
    use std::os::unix::fs::PermissionsExt;
    let root=PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap());fs::create_dir_all(&root).unwrap();
    let f:serde_json::Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
    let pk8=Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new()).unwrap();let key=Ed25519KeyPair::from_pkcs8(pk8.as_ref()).unwrap();
    let private=root.join("fictional.pk8");fs::write(&private,pk8.as_ref()).unwrap();fs::set_permissions(&private,fs::Permissions::from_mode(0o600)).unwrap();
    let public=root.join("public.hex");fs::write(&public,hex(key.public_key().as_ref())).unwrap();
    let mut base:SignedRelease=serde_json::from_str(f["signed"]["base_file"].as_str().unwrap()).unwrap();
    base.signature=hex(key.sign(&canonical::bytes(&canonical::value(&base.release).unwrap()).unwrap()).as_ref());
    let bytes=canonical::bytes(&canonical::value(&base).unwrap()).unwrap();let basefile=root.join("base.json");fs::write(&basefile,&bytes).unwrap();
    let a=RuntimeAdmission::historical_configuration(&bytes,key.public_key().as_ref(),&"d".repeat(32)).unwrap();
    let mut g:SignedHealth7Grant=serde_json::from_str(f["signed"]["grant_file"].as_str().unwrap()).unwrap();g.grant.base_file_sha256=canonical::sha256(&bytes);g.grant.issuer_key_sha256=canonical::sha256(key.public_key().as_ref());
    let input=root.join("input.json");fs::write(&input,serde_json::to_vec(&g.grant).unwrap()).unwrap();let output=root.join("signed.json");
    let invoke=|args:Vec<String>|{let r=Command::new(env!("CARGO_BIN_EXE_connect-release")).args(args).output().unwrap();assert!(!r.stdout.windows(12).any(|b|b==b"PRIVATE KEY "));r};
    let sign=|out:&std::path::Path|invoke(vec!["sign-health7".into(),private.display().to_string(),basefile.display().to_string(),input.display().to_string(),out.display().to_string()]);
    let r=sign(&output);assert!(r.status.success(),"{}",String::from_utf8_lossy(&r.stderr));
    VerifiedHealth7Grant::verify(&fs::read(&output).unwrap(),&a).unwrap();
    let verify=||invoke(vec!["verify-health7".into(),public.display().to_string(),basefile.display().to_string(),output.display().to_string()]);assert!(verify().status.success());
    assert!(!sign(&output).status.success());
    let mut changed:serde_json::Value=serde_json::from_slice(&fs::read(&output).unwrap()).unwrap();changed["grant"]["space"]="a".repeat(32).into();fs::write(&output,serde_json::to_vec(&changed).unwrap()).unwrap();assert!(!verify().status.success());
    g.grant.export=true;fs::write(&input,serde_json::to_vec(&g.grant).unwrap()).unwrap();let forbidden=root.join("forbidden.json");assert!(!sign(&forbidden).status.success());assert!(!forbidden.exists());
    g.grant.export=false;g.grant.base_release_digest=g.grant.base_file_sha256.clone();fs::write(&input,serde_json::to_vec(&g.grant).unwrap()).unwrap();assert!(!sign(&forbidden).status.success());assert!(!forbidden.exists());
    use ptds_app::connect_contract::{Health7DeviceBinding,Health7CheckDecision};
    let binding=root.join("device.json");let decision=root.join("decision.json");let support=root.join("basis.txt");
    let b=Health7DeviceBinding{schema:8,base_file_sha256:a.file_digest().into(),base_release_digest:a.digest().into(),
        asset_profile_digest:a.profile().digest().unwrap(),issuer_key_sha256:a.issuer_key_digest(),installation:a.installation().into(),
        space:"1".repeat(32),principal:"2".repeat(32),branch:"3".repeat(32),epoch:"1".into(),revision:"1".into(),previous:None};
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    fs::write(&support,b"Fictional local processing agreement").unwrap();
    let mut d=Health7CheckDecision{decision_id:"f".repeat(32),subject:"E-OS".into(),application:"E-OS Local Node".into(),
        purpose:"OWNER_LOCAL_SINGLE_SEVEN_DAY_CONFORMITY_CHECK".into(),applicability_record:"Fictional local single-user agreement".into(),
        basis_source_sha256:canonical::sha256(&fs::read(&support).unwrap()),terms_version:"Fictional terms edition 1".into(),
        body_handling:"MEMORY_ONLY_NO_CONTENT_IDENTIFIERS_OR_COUNTS".into(),control_handling:"WINDOW_BINDINGS_REQUEST_TIME_RESULT_CONFIRMATION_AUDIT".into(),
        control_exit:"STOP_ACCESS_RETAIN_CONTROL_UNTIL_EXPLICIT_SPACE_RETIREMENT".into(),decision:"APPROVED_FOR_STATED_PURPOSE_AND_CONTROL_RETENTION".into(),
        issued_unix:(now-5).to_string(),expires_unix:(now+900).to_string()};
    fs::write(&binding,serde_json::to_vec(&b).unwrap()).unwrap();fs::write(&decision,serde_json::to_vec(&d).unwrap()).unwrap();
    let issue=|mode:&str,target:&str|invoke(vec![mode.into(),(if mode=="sign-check-only"{&private}else{&public}).display().to_string(),
        basefile.display().to_string(),binding.display().to_string(),decision.display().to_string(),support.display().to_string(),root.join(target).display().to_string()]);
    assert!(issue("prepare-check-only","unsigned.json").status.success());
    assert!(issue("sign-check-only","check-only.json").status.success());
    let file=root.join("check-only.json");let good=fs::read(&file).unwrap();
    let verified=ptds_app::connect_contract::VerifiedHealth7Grant::verify(&good,&a).unwrap();
    verified.current(&a,now).unwrap();assert_eq!(verified.grant().rights.check_basis,d.basis().unwrap());
    assert_eq!(canonical::bytes(&canonical::value(verified.grant()).unwrap()).unwrap(),fs::read(root.join("unsigned.json")).unwrap());
    assert!(issue("sign-check-only","check-only.json").stderr.starts_with(b"OUTPUT_EXISTS_OR_UNAVAILABLE"));
    fs::write(&support,b"Changed supporting record").unwrap();
    assert!(issue("sign-check-only","refused.json").stderr.starts_with(b"HEALTH7_BASIS_SOURCE"));
    d.decision="PENDING".into();fs::write(&decision,serde_json::to_vec(&d).unwrap()).unwrap();
    assert!(issue("prepare-check-only","refused.json").stderr.starts_with(b"HEALTH7_BASIS"));assert!(!root.join("refused.json").exists());
    assert_eq!(fs::read(file).unwrap(),good);
    fs::set_permissions(&private,fs::Permissions::from_mode(0o644)).unwrap();assert!(!sign(&forbidden).status.success());
}
