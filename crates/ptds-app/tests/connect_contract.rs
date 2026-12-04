use aws_lc_rs::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use ptds_app::{canonical, connect_contract::*};
fn fixture() -> (SignedRelease, Vec<u8>) {
    let k = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let k = Ed25519KeyPair::from_pkcs8(k.as_ref()).unwrap();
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
    let bytes = canonical::bytes(&canonical::value(&release).unwrap()).unwrap();
    (
        SignedRelease {
            release,
            signature: hex(k.sign(&bytes).as_ref()),
        },
        k.public_key().as_ref().to_vec(),
    )
}

#[test]
fn health7_check_basis_and_base_profile_refusals() {
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/connect/oura-health-7d-v1.json"
    )).unwrap();
    let signed = &data["signed"];
    let historical: SignedHealth7Grant = serde_json::from_str(signed["grant_file"].as_str().unwrap()).unwrap();
    let mut grant = historical.grant;
    let now = 1_794_528_000;
    let key = Ed25519KeyPair::from_seed_unchecked(&[37; 32]).unwrap();
    let moi = RuntimeAdmission::engineering(
        signed["base_file"].as_str().unwrap().as_bytes(), key.public_key().as_ref(), &grant.installation, now,
    ).unwrap();
    let (release, public) = fixture();
    let non_moi = RuntimeAdmission::engineering(
        &serde_json::to_vec(&release).unwrap(), &public, &grant.installation, now,
    ).unwrap();
    let verify = |g: &Health7Grant| {
        let bytes = canonical::bytes(&canonical::value(g).unwrap()).unwrap();
        let signed = SignedHealth7Grant { grant: g.clone(), signature: hex(key.sign(&bytes).as_ref()) };
        VerifiedHealth7Grant::verify(&serde_json::to_vec(&signed).unwrap(), &moi).unwrap()
    };

    let historical_rights = grant.rights.clone();
    // Remove the SAVE bases alone. The legacy CHECK reference is still inadmissible.
    grant.rights = Health7Rights {
        check_basis: historical_rights.check_basis.clone(),
        values_basis: None, raw_pages_basis: None, revisions_basis: None,
        deletion_basis: None, date_boundary_basis: None,
    };
    assert_eq!(grant.check_only().unwrap_err().code, "HEALTH7_BASIS");

    grant.rights.check_basis = format!("PTDS/HEALTH7-CHECK/1:{}:{}", "1".repeat(32),
                                       canonical::sha256(b"synthetic CHECK decision"));
    verify(&grant).current(&moi, now).unwrap();

    // Reintroduce the historical SAVE bases while keeping the valid CHECK reference.
    grant.rights = Health7Rights { check_basis: grant.rights.check_basis, ..historical_rights };
    let mixed = verify(&grant);
    assert_eq!(mixed.current(&moi, now).unwrap_err().code, "HEALTH7_BASIS");
    // At revalidation the base profile is checked before the grant's scope.
    assert_eq!(mixed.current(&non_moi, now).unwrap_err().code, "HEALTH7_BASE_NOT_ADMITTED");
}

#[test]
fn health7_signed_domain_and_base_identities_are_separate() {
    // Disposable, explicitly public engineering seed, never a production root.
    let key=Ed25519KeyPair::from_seed_unchecked(&[37u8;32]).unwrap();
    let mut release:SignedRelease=serde_json::from_str(include_str!("../../../resources/connect/production-profile-template-v4.json")).unwrap();
    let r=&mut release.release;
    r.format=OURA_MOI_PROFILE.into();r.environment="SYNTHETIC_TEST".into();r.build_id="CONNECT-0.1.0-SYNTHETIC".into();
    r.app_policy.app.version="1".into();r.app_policy.app.app_id="ptds.connect.synthetic".into();
    r.app_policy.app.providers[0].client_id="SYNTHETIC-OURA".into();r.app_policy.app.providers[0].status="SYNTHETIC_AVAILABLE".into();
    r.app_policy.app.providers[1].client_id.clear();r.app_policy.app.providers[1].status="UNCONFIGURED".into();
    r.auth_origin="http://127.0.0.1:18781".into();r.vendor_origin="http://127.0.0.1:18782".into();
    r.app_policy.policy.connection_scope.as_mut().unwrap().service_origin=r.auth_origin.clone();
    r.app_policy.policy.connection_scope.as_mut().unwrap().basis_sha256=canonical::sha256(b"HEALTH7-SYNTHETIC-CONNECTION");
    r.new_access_enabled=true;r.issued_unix="1794480000".into();r.expires_unix="1825929600".into();
    release.signature=hex(key.sign(&canonical::bytes(&canonical::value(&release.release).unwrap()).unwrap()).as_ref());
    let raw=serde_json::to_vec(&release).unwrap();
    let a=RuntimeAdmission::engineering(&raw,key.public_key().as_ref(),&"d".repeat(32),1794528000).unwrap();
    let grant=Health7Grant{format:HEALTH7_FORMAT.into(),standing:None,revision:"1".into(),previous:None,
        base_file_sha256:canonical::sha256(&raw),base_release_digest:a.digest().into(),asset_profile_digest:a.profile().digest().unwrap(),
        issuer_key_sha256:canonical::sha256(key.public_key().as_ref()),environment:"SYNTHETIC_TEST".into(),installation:"d".repeat(32),
        space:"1".repeat(32),principal:"2".repeat(32),branch:"3".repeat(32),epoch:"1".into(),provider:"OURA".into(),client_id:"SYNTHETIC-OURA".into(),
        projection:HEALTH7_PROJECTION.into(),resource_origin:"https://api.ouraring.com".into(),collections:vec!["daily_activity".into(),"sleep".into()],
        window_policy:"EXPLICIT_CLOSED_VENDOR_D_MINUS_6_D/1".into(),rights:Health7Rights{check_basis:"SELF_AUTHORED_TRANSIENT/1".into(),
            values_basis:Some("SELF_AUTHORED_VALUES/1".into()),raw_pages_basis:Some("SELF_AUTHORED_RAW/1".into()),revisions_basis:Some("SELF_AUTHORED_HISTORY/1".into()),
            deletion_basis:Some("SYNTHETIC_ONLY_NOT_PRODUCTION_DELETE/1".into()),date_boundary_basis:Some("SELF_AUTHORED_CLOSED_DATES/1".into())},
        issued_unix:"1794480000".into(),expires_unix:"1825929600".into(),foreground_only:true,export:false,backup:false,restore:false,ai:false};
    let sign=|g:&Health7Grant|SignedHealth7Grant{grant:g.clone(),signature:hex(key.sign(&canonical::bytes(&canonical::value(g).unwrap()).unwrap()).as_ref())};
    let envelope=sign(&grant);let body=serde_json::to_vec(&envelope).unwrap();
    let good=VerifiedHealth7Grant::verify(&body,&a).unwrap();good.current(&a,1794528000).unwrap();
    assert_ne!(a.file_digest(),a.digest());assert_ne!(a.digest(),a.profile().digest().unwrap());assert_ne!(good.file_digest(),grant.digest().unwrap());
    assert_eq!(good.current(&a,1825929600).unwrap_err().code,"RUNTIME_ACCESS_DISABLED");
    assert_eq!(a.profile().require_health_access().unwrap_err().code,"HEALTH_CAPABILITY_NOT_ADMITTED");
    let mut wrong=grant.clone();wrong.base_release_digest=grant.base_file_sha256.clone();
    assert_eq!(VerifiedHealth7Grant::verify(&serde_json::to_vec(&sign(&wrong)).unwrap(),&a).err().unwrap().code,"HEALTH7_BINDING");
    for field in ["export","backup","restore","ai"] {
        let mut value=serde_json::to_value(&envelope).unwrap();value["grant"][field]=true.into();
        assert!(VerifiedHealth7Grant::verify(&serde_json::to_vec(&value).unwrap(),&a).is_err());
    }
    let mut tampered=envelope.clone();tampered.signature="00".repeat(64);
    assert_eq!(VerifiedHealth7Grant::verify(&serde_json::to_vec(&tampered).unwrap(),&a).err().unwrap().code,"HEALTH7_SIGNATURE");
    let mut second=grant.clone();second.previous=Some(grant.digest().unwrap());second.revision="2".into();
    let out=std::path::PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap()).join("fixtures");std::fs::create_dir_all(&out).unwrap();
    let public=serde_json::json!({"public_key":hex(key.public_key().as_ref()),"base_file":String::from_utf8(raw).unwrap(),
        "grant_file":String::from_utf8(body).unwrap(),"grant2_file":serde_json::to_string(&sign(&second)).unwrap()});
    std::fs::write(out.join("health7-signed.json"),serde_json::to_vec(&public).unwrap()).unwrap();
}
#[test]
fn trusted_check_actual_public_base_and_unsigned_synthetic_device_decision() {
    let key_file=std::fs::read(std::env::var_os("PTDS_CHECK_PUBLIC_FILE").expect("bound public key file")).unwrap();
    let base_file=std::fs::read(std::env::var_os("PTDS_CHECK_MOI_FILE").expect("bound signed public MOI file")).unwrap();
    assert_eq!(canonical::sha256(&key_file),"101ae9c6adf9bcb3fcc210ed5d7904b780711c21fbcf7a784a9ba2a50bb13c54");
    let key=unhex(std::str::from_utf8(&key_file).unwrap().trim()).unwrap();
    let env:SignedRelease=serde_json::from_slice(&base_file).unwrap();let now=env.release.issued_unix.parse::<u64>().unwrap()+60;
    let a=RuntimeAdmission::production(&base_file,&key,&"d".repeat(32),now).unwrap();
    a.check_health_base(&base_file,now).unwrap();
    let mut other=base_file.clone();other.push(b' ');
    assert_eq!(a.check_health_base(&other,now).unwrap_err().code,"CONFIGURATION_CHANGED");
    assert_eq!(RuntimeAdmission::production(&base_file,&[0;32],a.installation(),now).err().unwrap().code,"RELEASE_SIGNATURE");
    assert_eq!(a.check_health_base(&base_file,a.release().expires_unix.parse().unwrap()).unwrap_err().code,"RUNTIME_ACCESS_DISABLED");
    let b=Health7DeviceBinding{schema:8,base_file_sha256:a.file_digest().into(),base_release_digest:a.digest().into(),
        asset_profile_digest:a.profile().digest().unwrap(),issuer_key_sha256:a.issuer_key_digest(),installation:a.installation().into(),
        space:"1".repeat(32),principal:"2".repeat(32),branch:"3".repeat(32),epoch:"1".into(),revision:"1".into(),previous:None};
    let mut d=Health7CheckDecision{decision_id:"e".repeat(32),subject:"E-OS".into(),application:"E-OS Local Node".into(),
        purpose:"OWNER_LOCAL_SINGLE_SEVEN_DAY_CONFORMITY_CHECK".into(),applicability_record:"Local component scenario 01".into(),basis_source_sha256:canonical::sha256(b"fictional component record"),terms_version:"Agreement version 2026-06-08".into(),
        body_handling:"MEMORY_ONLY_NO_CONTENT_IDENTIFIERS_OR_COUNTS".into(),control_handling:"WINDOW_BINDINGS_REQUEST_TIME_RESULT_CONFIRMATION_AUDIT".into(),
        control_exit:"STOP_ACCESS_RETAIN_CONTROL_UNTIL_EXPLICIT_SPACE_RETIREMENT".into(),decision:"APPROVED_FOR_STATED_PURPOSE_AND_CONTROL_RETENTION".into(),
        issued_unix:now.to_string(),expires_unix:(now+600).to_string()};
    let g=Health7Grant::from_device_check(&b,&d,&a,now).unwrap();g.check_only().unwrap();assert!(!g.save_basis_complete());
    d.applicability_record="FICTIONAL applicability".into();assert_eq!(Health7Grant::from_device_check(&b,&d,&a,now).unwrap_err().code,"HEALTH7_BASIS");
    let check=ptds_app::provider_admission::Operation::ConformityCheck;let save=ptds_app::provider_admission::Operation::Save;
    ptds_app::provider_admission::health7_admit(&g,check).unwrap();assert!(ptds_app::provider_admission::health7_admit(&g,save).is_err());
    let fake=Ed25519KeyPair::from_seed_unchecked(&[37;32]).unwrap();
    let envelope=SignedHealth7Grant{grant:g.clone(),signature:hex(fake.sign(&canonical::bytes(&canonical::value(&g).unwrap()).unwrap()).as_ref())};
    assert_eq!(VerifiedHealth7Grant::verify(&serde_json::to_vec(&envelope).unwrap(),&a).err().unwrap().code,"HEALTH7_SIGNATURE");
    let mut altered=g.clone();altered.rights.raw_pages_basis=Some("Unapproved extra purpose".into());
    assert_eq!(ptds_app::provider_admission::health7_admit(&altered,check).unwrap_err().code,"HEALTH7_BASIS");
    d.applicability_record="PENDING".into();assert_eq!(d.basis().unwrap_err().code,"HEALTH7_BASIS");
    d.applicability_record="Synthetic shape reference".into();d.control_exit="not decided".into();assert_eq!(d.basis().unwrap_err().code,"HEALTH7_BASIS");
}

#[test]
fn signed_release_scope_expiry_and_no_caller_boolean() {
    let (release, pk) = fixture();
    let raw = serde_json::to_vec(&release).unwrap();
    let now = 1794566400;
    let a = RuntimeAdmission::engineering(&raw, &pk, &"a".repeat(32), now).unwrap();
    assert!(a.profile().validate().is_ok());
    assert!(a.provider("GARMIN", now).is_err());
    assert!(a.current(1825929600).is_err());
    assert!(RuntimeAdmission::engineering(&raw, &[0; 32], &"a".repeat(32), now).is_err());
    let mut tampered = serde_json::to_value(&release).unwrap();
    tampered["release"]["new_access_enabled"] = false.into();
    assert!(
        RuntimeAdmission::engineering(
            &serde_json::to_vec(&tampered).unwrap(),
            &pk,
            &"a".repeat(32),
            now
        )
        .is_err()
    );
    tampered = serde_json::to_value(&release).unwrap();
    tampered["confirmed"] = true.into();
    assert!(
        RuntimeAdmission::engineering(
            &serde_json::to_vec(&tampered).unwrap(),
            &pk,
            &"a".repeat(32),
            now
        )
        .is_err()
    );
    assert!(RuntimeAdmission::engineering(&raw, &pk, "bad", now).is_err());
    // Public signed fixture only. Signing secret remains in this test and is dropped.
    let root = std::path::PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
    assert!(root.is_absolute());
    assert_eq!(root.canonicalize().unwrap(), root);
    std::fs::create_dir_all(root.join("fixtures")).unwrap();
    for (name, bytes) in [
        ("release.json", raw),
        ("public-key.txt", hex(&pk).into_bytes()),
    ] {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join("fixtures").join(name))
            .unwrap()
            .write_all(&bytes)
            .unwrap();
    }
}
#[test]
fn history_policy_is_not_runtime_permission() {
    let (release, _) = fixture();
    let mut p = release.release.app_policy;
    p.policy.retention_deadline = Some("2026-11-20".into());
    assert!(p.validate().is_err());
    p.policy.retention_deadline = None;
    p.app.providers[0].scopes.push("heartrate".into());
    assert!(p.validate().is_err());
}

#[test]
fn foreground_dates_are_confirmed_bounded_and_not_fixed_fixtures() {
    let first = foreground_window("2028-03-02", None).unwrap();
    assert_eq!(first.start_day, "2028-02-25");
    assert_eq!(first.end_day, "2028-03-02");
    let next = foreground_window("2028-03-20", Some("2028-03-02")).unwrap();
    assert_eq!(next.start_day, "2028-03-02");
    assert_eq!(next.end_day, "2028-03-08");
    assert_eq!(next.last_completed_vendor_day, "2028-03-20");
    assert_eq!(
        foreground_window("2027-01-03", None).unwrap().start_day,
        "2026-12-28"
    );
    assert_eq!(
        foreground_window("2028-03-02", Some("2028-03-02"))
            .unwrap()
            .start_day,
        "2028-03-02"
    );
    for value in ["2027-02-29", "2028-3-02", "", "2028-03-02T00:00:00Z"] {
        assert!(foreground_window(value, None).is_err());
    }
    assert!(foreground_window("2028-03-01", Some("2028-03-02")).is_err());
}

#[test]
fn production_release_has_separate_scope_and_no_data_ttl() {
    let (mut signed, _) = fixture();
    let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
    let r = &mut signed.release;
    r.format = "PTDS-CONNECT-RELEASE/2".into();
    r.environment = "PRODUCTION".into();
    r.build_id = "CONNECT-0.2.0-PRODUCTION".into();
    r.auth_origin = "https://auth.example.com".into();
    r.vendor_origin = "https://api.ouraring.com".into();
    r.app_policy.app.version = "2".into();
    r.app_policy.app.app_id = "ptds.official-shape.test".into();
    r.app_policy.app.providers.truncate(1);
    r.app_policy.app.providers[0].status = "AVAILABLE".into();
    r.app_policy.app.providers[0].client_id = "fictional-client-for-test-only".into();
    r.app_policy.policy.version = "2".into();
    r.app_policy.policy.rights_basis = "a".repeat(64);
    let encode = |release: &Release| {
        let b = canonical::bytes(&canonical::value(release).unwrap()).unwrap();
        serde_json::to_vec(&SignedRelease {
            release: release.clone(),
            signature: hex(key.sign(&b).as_ref()),
        })
        .unwrap()
    };
    let raw = encode(r);
    // Explicit registered synthetic output only; never a production trust root.
    if let Ok(root) = std::env::var("PTDS_PRODUCTION_SHAPE_FIXTURE") {
        let root = std::path::PathBuf::from(root);
        assert!(root.is_absolute() && root.is_dir());
        std::fs::write(root.join("release.json"), &raw).unwrap();
        std::fs::write(root.join("public-key.txt"), hex(key.public_key().as_ref())).unwrap();
    }
    let now = 1794566400;
    let a = RuntimeAdmission::production(&raw, key.public_key().as_ref(), &"b".repeat(32), now)
        .unwrap();
    assert!(a.is_production());
    assert_eq!(a.profile().format, "PTDS-ASSET-PROFILE/4");
    assert_eq!(a.profile().nature, "REAL");
    assert!(a.profile().validate().is_ok());
    assert!(a.profile().default_retention_deadline.is_none());
    assert!(a.provider("OURA", now).is_ok());
    assert!(a.provider("WHOOP", now).is_err());
    assert!(
        RuntimeAdmission::engineering(&raw, key.public_key().as_ref(), &"b".repeat(32), now)
            .is_err()
    );
    assert!(RuntimeAdmission::production(&raw, &[0; 32], &"b".repeat(32), now).is_err());
    for bad in [
        "http://auth.example.com",
        "https://127.0.0.1",
        "https://auth.example.com/path",
        "https://user@auth.example.com",
        "https://auth.example.com?x=1",
        "https://auth.example.com:443",
    ] {
        let mut r = r.clone();
        r.auth_origin = bad.into();
        assert!(
            RuntimeAdmission::production(
                &encode(&r),
                key.public_key().as_ref(),
                &"b".repeat(32),
                now
            )
            .is_err()
        );
    }
    r.new_access_enabled = false;
    let raw = encode(r);
    assert!(
        RuntimeAdmission::production(&raw, key.public_key().as_ref(), &"b".repeat(32), now)
            .is_err()
    );
    assert!(
        RuntimeAdmission::historical_configuration(
            &raw,
            key.public_key().as_ref(),
            &"b".repeat(32)
        )
        .unwrap()
        .profile()
        .validate()
        .is_ok()
    );
}

#[test]
fn release_v3_connection_only_is_signed_explicit_and_current() {
    let (mut signed, _) = fixture();
    let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
    let r = &mut signed.release;
    r.format = "PTDS-CONNECT-RELEASE/3".into();
    r.environment = "PRODUCTION".into();
    r.build_id = "CONNECT-0.2.0-PRODUCTION".into();
    r.auth_origin = "https://auth.example.com".into();
    r.vendor_origin = "https://api.ouraring.com".into();
    r.app_policy.app.version = "2".into();
    r.app_policy.app.app_id = "ptds.official-shape.test".into();
    r.app_policy.app.providers.truncate(1);
    r.app_policy.app.providers[0].status = "AVAILABLE".into();
    r.app_policy.app.providers[0].client_id = "fictional-client-for-test-only".into();
    r.app_policy.policy.version = "3".into();
    r.app_policy.policy.rights_basis = "CONNECTION_ONLY/1".into();
    r.app_policy.policy.connection_scope = Some(ConnectionScope {
        service_origin: r.auth_origin.clone(),
        basis_sha256: canonical::sha256(b"fictional operator connection basis"),
    });
    r.app_policy.policy.export = false;
    r.app_policy.policy.encrypted_backup = false;
    r.app_policy.policy.isolated_restore = false;
    let encode = |release: &Release| {
        let b = canonical::bytes(&canonical::value(release).unwrap()).unwrap();
        serde_json::to_vec(&SignedRelease { release: release.clone(), signature: hex(key.sign(&b).as_ref()) }).unwrap()
    };
    let now = 1794566400;
    let raw = encode(r);
    let a = RuntimeAdmission::production(&raw, key.public_key().as_ref(), &"b".repeat(32), now).unwrap();
    assert!(a.profile().validate().is_ok());
    assert_eq!(a.profile().purpose, "PERSONAL_PROVIDER_CONNECTION_ONLY");
    assert!(!a.profile().preserve_projected_response);
    assert!(a.provider("OURA", now).is_ok());
    let mut changed = r.clone();
    changed.auth_origin = "https://replacement.example.com".into();
    let rejection = |release: &Release| RuntimeAdmission::production(
        &encode(release), key.public_key().as_ref(), &"b".repeat(32), now).err().unwrap().code;
    assert_eq!(rejection(&changed), "RELEASE_SCOPE");
    changed = r.clone();
    changed.app_policy.policy.connection_scope = None;
    assert_eq!(rejection(&changed), "CONNECTION_BASIS_REQUIRED");
    changed = r.clone();
    changed.app_policy.policy.connection_scope.as_mut().unwrap().basis_sha256 = "0".repeat(64);
    assert_eq!(rejection(&changed), "CONNECT_POLICY_INVALID");
    assert!(RuntimeAdmission::production(&raw, &[0; 32], &"b".repeat(32), now).is_err());
    assert!(RuntimeAdmission::production(&raw, key.public_key().as_ref(), &"b".repeat(32), 1825929600).is_err());
    let mut bad = r.clone();
    bad.format = "PTDS-CONNECT-RELEASE/2".into();
    assert!(RuntimeAdmission::production(&encode(&bad), key.public_key().as_ref(), &"b".repeat(32), now).is_err());
    bad = r.clone();
    bad.app_policy.policy.export = true;
    assert!(RuntimeAdmission::production(&encode(&bad), key.public_key().as_ref(), &"b".repeat(32), now).is_err());
    let mut missing: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    missing["release"]["app_policy"]["policy"].as_object_mut().unwrap().remove("rights_basis");
    assert!(RuntimeAdmission::production(&serde_json::to_vec(&missing).unwrap(), key.public_key().as_ref(), &"b".repeat(32), now).is_err());
}

#[test]
fn signed_loopback_connection_fixture_is_engineering_only() {
    let old: SignedRelease = serde_json::from_slice(include_bytes!(
        "../../../resources/connect/release-profile-v1.json"
    )).unwrap();
    let mut release = old.release;
    release.format = "PTDS-CONNECT-RELEASE/3".into();
    release.app_policy.app.providers.retain(|p| p.id == "OURA");
    let policy = &mut release.app_policy.policy;
    policy.policy_id = "ptds.synthetic.connection".into();
    policy.version = "3".into();
    policy.rights_basis = "CONNECTION_ONLY/1".into();
    policy.export = false;
    policy.encrypted_backup = false;
    policy.isolated_restore = false;
    policy.connection_scope = Some(ConnectionScope {
        service_origin: release.auth_origin.clone(),
        basis_sha256: canonical::sha256(b"PTDS self-authored loopback OAuth and synthetic credential fixture v1"),
    });
    let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
    let signature = hex(key.sign(&canonical::bytes(&canonical::value(&release).unwrap()).unwrap()).as_ref());
    let signed = SignedRelease { release, signature };
    let raw = serde_json::to_vec(&signed).unwrap();
    let install = "1".repeat(32);
    let now = signed.release.issued_unix.parse::<u64>().unwrap() + 1;
    let admission = RuntimeAdmission::engineering(&raw, key.public_key().as_ref(), &install, now).unwrap();
    admission.profile().validate().unwrap();
    assert!(admission.profile().is_connection_only());
    assert_eq!(admission.profile().nature, "SYNTHETIC");
    assert_eq!(admission.profile().require_health_access().unwrap_err().code, "HEALTH_CAPABILITY_NOT_ADMITTED");
    assert_eq!(RuntimeAdmission::production(&raw, key.public_key().as_ref(), &install, now).err().unwrap().code, "PRODUCTION_RELEASE_REQUIRED");
    if let Some(dir) = std::env::var_os("PTDS_CONNECT_TEST_ROOT") {
        let path = std::path::Path::new(&dir).join("release3-public-fixture.json");
        let public = serde_json::json!({"public_key":hex(key.public_key().as_ref()),"envelope":signed});
        std::fs::write(path, serde_json::to_vec_pretty(&public).unwrap()).unwrap();
    }
}

#[test]
fn official_nullable_sleep_projection_preserves_absence_and_rejects_extras() {
    use ptds_app::{
        oura::parse_page,
        provider_api::{Collection, Window},
    };
    let window = Window {
        start_day: "2026-11-01".into(),
        end_day: "2026-11-07".into(),
        last_completed_vendor_day: "2026-11-07".into(),
    };
    let mut page = serde_json::json!({"data":[{"id":"fictional-null","day":"2026-11-02","total_sleep_duration":null,"bedtime_start":"2026-11-01T22:00:00+08:00","bedtime_end":"2026-11-02T06:00:00+08:00","type":null}],"next_token":null});
    let (records, cursor) = parse_page(
        Collection::Sleep,
        &serde_json::to_vec(&page).unwrap(),
        &window,
    )
    .unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].value, None);
    assert_eq!(records[0].sleep_type, None);
    assert_eq!(cursor, None);
    let mut missing = page.clone();
    missing["data"][0].as_object_mut().unwrap().remove("type");
    assert!(
        parse_page(
            Collection::Sleep,
            &serde_json::to_vec(&missing).unwrap(),
            &window
        )
        .is_err()
    );
    missing = page.clone();
    missing["data"][0]
        .as_object_mut()
        .unwrap()
        .remove("total_sleep_duration");
    assert!(
        parse_page(
            Collection::Sleep,
            &serde_json::to_vec(&missing).unwrap(),
            &window
        )
        .is_err()
    );
    page["data"][0]["type"] = serde_json::json!(42);
    assert!(
        parse_page(
            Collection::Sleep,
            &serde_json::to_vec(&page).unwrap(),
            &window
        )
        .is_err()
    );
    page["data"][0]["type"] = serde_json::Value::Null;
    page["data"][0]["unrequested"] = serde_json::json!(1);
    assert!(
        parse_page(
            Collection::Sleep,
            &serde_json::to_vec(&page).unwrap(),
            &window
        )
        .is_err()
    );
}

#[test]
fn local_release_four_binds_vendor_capability_and_only_exports_public_fixture() {
    use std::io::Write;
    let mut envelope: SignedRelease = serde_json::from_str(include_str!(
        "../../../resources/connect/production-profile-template-v4.json")).unwrap();
    let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
    let fixture_key = key.public_key().as_ref();
    let r = &mut envelope.release;
    r.new_access_enabled=true;
    r.issued_unix="1794480000".into();r.expires_unix="1825929600".into();
    r.app_policy.app.app_id="fixture.personal".into();
    r.app_policy.app.providers[0].client_id="fixture-oura".into();
    r.app_policy.app.providers[1].client_id="fixture-whoop".into();
    r.app_policy.policy.connection_scope.as_mut().unwrap().basis_sha256=canonical::sha256(b"fictional two-provider connection-only evidence");
    let signed=|release:&Release| {
        let bytes=canonical::bytes(&canonical::value(release).unwrap()).unwrap();
        serde_json::to_vec(&SignedRelease{release:release.clone(),signature:hex(key.sign(&bytes).as_ref())}).unwrap()
    };
    let verify=|raw:&[u8]| RuntimeAdmission::production(raw,fixture_key,&"b".repeat(32),1794528000);
    let raw=signed(r);let valid=verify(&raw).unwrap();
    assert!(valid.profile().is_connection_only());
    assert_eq!(valid.profile().require_health_access().unwrap_err().code,"HEALTH_CAPABILITY_NOT_ADMITTED");
    let mut changed=r.clone();changed.format="PTDS-CONNECT-RELEASE/3".into();
    assert_eq!(verify(&signed(&changed)).err().unwrap().code,"RELEASE_SCOPE");
    let mut changed=r.clone();changed.app_policy.app.providers[1].scopes.push("read:profile".into());
    assert_eq!(verify(&signed(&changed)).err().unwrap().code,"CONNECT_PROVIDER_INVALID");
    let mut changed=r.clone();changed.app_policy.app.providers[1].id="OURA".into();
    assert_eq!(verify(&signed(&changed)).err().unwrap().code,"CONNECT_PROVIDER_INVALID");
    let mut changed=r.clone();changed.auth_origin="http://127.0.0.1:8910".into();
    assert_eq!(verify(&signed(&changed)).err().unwrap().code,"RELEASE_SCOPE");
    let mut tampered:SignedRelease=serde_json::from_slice(&raw).unwrap();
    tampered.release.app_policy.app.providers[1].client_id="changed".into();
    assert_eq!(verify(&serde_json::to_vec(&tampered).unwrap()).err().unwrap().code,"RELEASE_SIGNATURE");
    let base=std::path::PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap()).join("fixtures");
    let mut owner=r.clone();owner.auth_origin="http://localhost:8780".into();
    owner.app_policy.policy.connection_scope.as_mut().unwrap().service_origin=owner.auth_origin.clone();
    owner.app_policy.app.providers[1].status="UNCONFIGURED".into();owner.app_policy.app.providers[1].client_id.clear();
    let approved=verify(&signed(&owner)).unwrap();assert!(approved.provider("OURA",1794528000).is_ok());
    assert_eq!(approved.provider("WHOOP",1794528000).unwrap_err().code,"PROVIDER_NOT_AVAILABLE");
    for wrong in ["http://localhost:08780","http://LOCALHOST:8780","http://localhost.example.org:8780","http://localhost:8780/",
        "http://user@localhost:8780","http://0.0.0.0:8780","http://localhost:80","http://127.1:8780","https://localhost:8780"] {
        let mut invalid=owner.clone();invalid.auth_origin=wrong.into();invalid.app_policy.policy.connection_scope.as_mut().unwrap().service_origin=wrong.into();
        assert_eq!(verify(&signed(&invalid)).err().unwrap().code,"CONNECT_POLICY_INVALID");
    }
    for (name,bytes) in [("direct-release.json",raw),("direct-public.hex",hex(fixture_key).into_bytes())] {
        std::fs::OpenOptions::new().create_new(true).write(true).open(base.join(name)).unwrap().write_all(&bytes).unwrap();
    }
}
