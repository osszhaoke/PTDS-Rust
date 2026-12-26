//! Build gate for the explicit offline engineering exercise. The Linux standing
//! fixture remains a separate, legacy route. Neither mode is a production option.
use std::{env, fs, io::Write, path::Path, process::{Command, Stdio}};

const SAMPLE: &str = "fba62b632db8ef9b2ff4af96359c4b698117cdae2a203279799712d1d790848c";
const ASSETS: &str = "0b4bbe040e5df6502eebcc2233f4148fbf7e44196ea87a7e4f3861508c95a3ae";
const CONFIG: &[&str] = &[
    "PTDS_REGULAR_SYNTHETIC_ROOT", "PTDS_OFFLINE_SLEEP_SAMPLE", "PTDS_OFFLINE_SCOPE_SHA256",
    "PTDS_OFFLINE_MISSING_BINDING", "PTDS_FRONTEND_DIST",
];

fn digest(bytes: &[u8]) -> String {
    let mut cmd = if cfg!(target_os="macos") {
        let mut c = Command::new("/usr/bin/shasum");
        c.args(["-a", "256"]); c
    } else { Command::new("/usr/bin/sha256sum") };
    let mut child = cmd.env_clear().stdin(Stdio::piped()).stdout(Stdio::piped())
        .spawn().expect("local SHA-256 tool required");
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    String::from_utf8(result.stdout).unwrap().split_whitespace().next().unwrap().to_owned()
}

pub fn admit() -> bool {
    println!("cargo:rerun-if-changed=rehearsal_build.rs");
    for name in CONFIG.iter().chain(&["PTDS_STANDING_SYNC", "PTDS_SYNTHETIC_DUAL_STANDING",
        "PTDS_SYNTHETIC_SLEEP_PAIR", "PTDS_PRODUCTION_VERIFY_KEY", "PTDS_DESKTOP_BUILD_VERSION",
        "PTDS_WHOOP5_DEMO", "PTDS_UNIFIED_OWNER_ROOT", "PTDS_UNIFIED_AUDITOR_ROOT",
        "PTDS_WHOOP_STANDING_FIXTURE_KEY", "PTDS_WHOOP_STANDING_FIXTURE_SHA256",
        "PTDS_ENGINEERING_CONNECTION_ONLY", "PTDS_HEALTH7_NATIVE_REVIEW_ROOT", "PTDS_CATALOG_SAMPLE",
        "PTDS_CONNECT_RUNTIME_ROOT", "PTDS_DEVICE_EXERCISE", "PTDS_REGULAR_OCR_DIR",
        "PTDS_CATALOG_LOSS_PROBE", "PTDS_REPORT_FIXTURES", "PTDS_ENGINEERING_SELECTED_CSV",
        "PTDS_EIGHT_SLEEP_CALLBACK_PORT", "PTDS_EIGHT_SLEEP_PUBLIC_CLIENT_ID", "PTDS_EIGHT_SLEEP_REDIRECT_URI",
        "PTDS_EXAM_PNGS", "PTDS_ISOLATED_WHOOP_CALLBACK", "PTDS_JOINT_AUDIT_ROOT", "PTDS_JOINT_QA_ROOT",
        "PTDS_LOCAL_WHOOP_REHEARSAL", "PTDS_R02_SYNTHETIC_PARENT", "PTDS_REGULAR_CSV", "PTDS_REGULAR_MODELS",
        "PTDS_REGULAR_PADDLE_WORKER", "PTDS_REGULAR_PNG", "PTDS_REGULAR_PYTHON", "PTDS_REGULAR_SCREEN_WORKER",
        "PTDS_REPORT_UPGRADE_AUDITOR_ROOT", "PTDS_REPORT_UPGRADE_AUTHOR_ROOT", "PTDS_SYNTHETIC_COMPARISON",
        "TAURI_CONFIG", "TAURI_DEV_HOST"]) {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let has = |name| env::var_os(name).is_some();
    let profile = has("CARGO_FEATURE_OFFLINE_SLEEP_REHEARSAL");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    if !profile {
        assert!(!has("PTDS_OFFLINE_SCOPE_SHA256"), "scope requires offline-sleep-rehearsal");
        if has("PTDS_OFFLINE_SLEEP_SAMPLE") || has("PTDS_OFFLINE_MISSING_BINDING") {
            assert!(os=="linux" && has("CARGO_FEATURE_ENGINEERING") && !has("CARGO_FEATURE_OWNER_ACCEPTANCE")
                && has("PTDS_OFFLINE_SLEEP_SAMPLE")
                && env::var("PTDS_SYNTHETIC_DUAL_STANDING").as_deref()==Ok("1")
                && env::var("PTDS_STANDING_SYNC").as_deref()==Ok("1"), "invalid legacy sleep fixture");
        }
        return false;
    }
    assert!(has("CARGO_FEATURE_ENGINEERING") && !has("CARGO_FEATURE_OWNER_ACCEPTANCE")
        && matches!(os.as_str(), "linux"|"macos"), "engineering-only offline rehearsal");
    for key in env::vars_os().map(|p| p.0) {
        let name=key.to_string_lossy();
        assert!(!name.starts_with("PTDS_") || CONFIG.contains(&name.as_ref()), "conflicting PTDS build input");
    }
    assert!(!has("TAURI_CONFIG") && !has("TAURI_DEV_HOST"), "conflicting Tauri overlay");
    if has("PTDS_OFFLINE_MISSING_BINDING") {
        assert_eq!(env::var("PTDS_OFFLINE_MISSING_BINDING").as_deref(), Ok("1"));
    }
    let pin=env::var("PTDS_OFFLINE_SCOPE_SHA256").expect("new synthetic scope required");
    assert!(pin.len()==64 && pin.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    let root=env::var("PTDS_REGULAR_SYNTHETIC_ROOT").unwrap();
    assert!(Path::new(&root).is_absolute() && fs::canonicalize(&root).unwrap().as_os_str()==root.as_str());
    assert!(has("PTDS_FRONTEND_DIST"), "explicit frontend required");
    let raw=env::var("PTDS_OFFLINE_SLEEP_SAMPLE").expect("offline sample required");
    assert!(raw.len()==13_077 && digest(raw.as_bytes())==SAMPLE, "unreviewed sleep sample");
    true
}

pub fn bind(frontend: &Path, config: &mut serde_json::Value) {
    assert_eq!(env::var_os("PTDS_FRONTEND_DIST").unwrap(), frontend.as_os_str());
    let mut files=fs::read_dir(frontend).unwrap().map(|p| p.unwrap().path()).collect::<Vec<_>>();
    files.sort();
    let mut joined=Vec::new();
    for path in &files {
        let meta=fs::symlink_metadata(path).unwrap();
        assert!(meta.is_file() && meta.len()<=2_000_000, "expected flat generated assets");
        let name=path.file_name().unwrap().to_str().unwrap();
        joined.extend_from_slice(format!("{name}\0{}\0",meta.len()).as_bytes());
        joined.extend(fs::read(path).unwrap());
    }
    assert!(files.len()==62 && digest(&joined)==ASSETS, "stale or unrelated offline frontend");
    assert!(config["version"]=="0.3.0-preview.2" && config["version"]==env!("CARGO_PKG_VERSION")
        && config["identifier"]=="local.ptds.connect.synthetic"
        && config["app"]["windows"][0]["incognito"]==true && config["bundle"]["active"]==false);
    config["productName"]=serde_json::json!("PTDS Offline Sleep Rehearsal");
    config["app"]["windows"][0]["title"]=serde_json::json!("PTDS · 离线合成演练");
    println!("cargo:rustc-env=PTDS_BOUND_ASSETS_SHA256={ASSETS}");
}
