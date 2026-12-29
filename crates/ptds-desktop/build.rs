fn build_mac_file_panel(manifest: &std::path::Path) {
    use std::{env, path::PathBuf, process::Command};
    let source = manifest.join("src/commands/catalog_panel.m");
    println!("cargo:rerun-if-changed={}", source.display());
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos")
        { return; }
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64", Ok("x86_64") => "x86_64", _ => panic!("unsupported Mac architecture"),
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut objects = Vec::new();
    for input in [source, manifest.join("src/commands/report_page.m")] {
        println!("cargo:rerun-if-changed={}", input.display());
        let object = out.join(input.file_stem().unwrap()).with_extension("o");
        assert!(Command::new("/usr/bin/clang").args(["-arch",arch,"-mmacosx-version-min=12.0",
            "-fobjc-arc","-fblocks","-c"]).arg(&input).arg("-o").arg(&object).status().unwrap().success());
        objects.push(object);
    }
    assert!(Command::new("/usr/bin/ar").arg("rcs").arg(out.join("libptds_catalog_panel.a"))
        .args(objects).status().unwrap().success());
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=ptds_catalog_panel");
    println!("cargo:rustc-link-lib=framework=UniformTypeIdentifiers");
    println!("cargo:rustc-link-lib=framework=CoreGraphics");
    println!("cargo:rustc-link-lib=framework=ImageIO");
    println!("cargo:rustc-link-lib=framework=Vision");
}

mod rehearsal_build;

fn main() {
    let rehearsal = rehearsal_build::admit();
    println!("cargo:rerun-if-env-changed=PTDS_PRODUCTION_VERIFY_KEY");
    let key = std::env::var("PTDS_PRODUCTION_VERIFY_KEY").unwrap_or_default();
    if !key.is_empty() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/connect/release-v3.json"
        )).expect("packaged engineering fixture");
        let direct_fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/connect/release-v4.json"
        )).expect("packaged direct engineering fixture");
        assert!(
            key.len() == 64
                && key
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        assert!(
            key != "363be23ecaed2cada6b2b6ea66656ed83af34fe6095e5a15815c44ffaa7494d0"
                && Some(key.as_str()) != fixture["public_key"].as_str()
                && Some(key.as_str()) != direct_fixture["public_key"].as_str(),
            "engineering key cannot sign production"
        );
    }
    std::fs::write(
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("production_trust.rs"),
        format!("const PRODUCTION_VERIFY_KEY: &str = {:?};", key),
    )
    .unwrap();

    let manifest = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    build_mac_file_panel(&manifest);
    let staging =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("tauri-input");
    std::fs::create_dir_all(staging.join("capabilities")).unwrap();
    let mut config: serde_json::Value =
        serde_json::from_slice(&std::fs::read(manifest.join("tauri.conf.json")).unwrap()).unwrap();
    if std::env::var_os("CARGO_FEATURE_ENGINEERING").is_none() {
        let overlay: serde_json::Value = serde_json::from_slice(
            &std::fs::read(manifest.join("tauri.production.conf.json")).unwrap(),
        )
        .unwrap();
        for (key, value) in overlay.as_object().unwrap() {
            config[key] = value.clone();
        }
    }
    if std::env::var_os("CARGO_FEATURE_OWNER_ACCEPTANCE").is_some() {
        config["identifier"] = serde_json::json!(if std::env::var_os("CARGO_FEATURE_ENGINEERING").is_some() {
            "local.ptds.jointsample.v272"
        } else { "org.ptds.connect" });
    }
    println!("cargo:rerun-if-env-changed=PTDS_STANDING_SYNC");
    if std::env::var("PTDS_STANDING_SYNC").as_deref()==Ok("1") {
        config["version"]=serde_json::json!("0.2.13");
    }
    println!("cargo:rerun-if-env-changed=PTDS_DESKTOP_BUILD_VERSION");
    if let Ok(version) = std::env::var("PTDS_DESKTOP_BUILD_VERSION") {
        let parts: Vec<_> = version.split('.').collect();
        assert!(parts.len() == 3 && parts.iter().all(|part|
            !part.is_empty() && part.len() <= 4 && part.bytes().all(|b| b.is_ascii_digit())
            && (*part == "0" || !part.starts_with('0'))), "expected three numeric version components");
        config["version"] = serde_json::Value::String(version);
    }
    println!(
        "cargo:rerun-if-changed={}",
        manifest.join("tauri.production.conf.json").display()
    );
    // Candidate build may bind an isolated generated frontend without overwriting
    // a prior accepted dist. This changes build input selection, never runtime paths.
    println!("cargo:rerun-if-env-changed=PTDS_FRONTEND_DIST");
    let frontend = std::env::var_os("PTDS_FRONTEND_DIST").map(std::path::PathBuf::from)
        .unwrap_or_else(|| manifest.join(config["build"]["frontendDist"].as_str().unwrap()))
        .canonicalize().unwrap();
    println!("cargo:rerun-if-changed={}", frontend.display());
    config["app"]["windows"][0]["title"] = serde_json::json!("PTDS");
    if rehearsal {
        rehearsal_build::bind(&frontend, &mut config);
    }
    config["build"]["frontendDist"] = serde_json::json!(frontend);
    for icon in config["bundle"]["icon"].as_array_mut().unwrap() {
        *icon = serde_json::json!(
            manifest
                .join(icon.as_str().unwrap())
                .canonicalize()
                .unwrap()
        );
    }
    // Tauri codegen resolves the default filename in a directory, not a custom
    // basename. Supply this same merged object to rustc's macro environment.
    println!(
        "cargo:rustc-env=TAURI_CONFIG={}",
        serde_json::to_string(&config).unwrap()
    );
    std::fs::write(
        staging.join("tauri.conf.json"),
        serde_json::to_vec(&config).unwrap(),
    )
    .unwrap();
    std::fs::copy(
        manifest.join("capabilities/main.json"),
        staging.join("capabilities/main.json"),
    )
    .unwrap();
    // The Tauri staging directory can be outside the Cargo workspace. Resolve
    // inherited package metadata at its original location before staging it.
    let effective_manifest = cargo_toml::Manifest::from_path(manifest.join("Cargo.toml"))
        .expect("resolve desktop workspace manifest");
    let resolved_toml = toml::to_string(&effective_manifest).expect("serialize desktop manifest");
    std::fs::write(staging.join("Cargo.toml"), resolved_toml).expect("stage desktop manifest");
    println!("cargo:rerun-if-changed={}", manifest.join("../../Cargo.toml").display());
    println!("cargo:rerun-if-changed={}", manifest.join("Cargo.toml").display());
    std::fs::create_dir_all(staging.join("src")).unwrap();
    std::fs::copy(manifest.join("src/main.rs"), staging.join("src/main.rs")).unwrap();
    std::env::set_current_dir(&staging).unwrap();
    tauri_build::build();
    println!(
        "cargo:rerun-if-changed={}",
        manifest.join("tauri.conf.json").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        manifest.join("capabilities/main.json").display()
    );
}
