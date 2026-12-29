mod commands;
mod report_ocr;
mod joint;
#[cfg(any(not(feature="engineering"), test))]
mod personal_node;
mod regions;
#[cfg(target_os="macos")]
mod sync;
#[cfg(feature="engineering")]
mod imports;
#[cfg(not(feature = "engineering"))]
mod config_install;
mod platform;
mod review;
mod secure_input;
use tauri::Manager;
fn main() {
    #[cfg(feature="offline-sleep-rehearsal")]
    if let Err(e)=platform::rehearsal::entry() {
        eprintln!("{}",e.code);
        std::process::exit(2);
    }
    #[cfg(all(feature="owner-acceptance",feature="engineering"))]
    if let Err(e)=joint::prepare_sample() { eprintln!("{}",e.code);std::process::exit(2); }
    #[cfg(feature="engineering")]
    if let Some(arg)=std::env::args().nth(1).filter(|a|matches!(a.as_str(),"--rehearse-personal-account"|"--verify-personal-original")){
        if std::env::args().len()!=2{std::process::exit(2);}
        match commands::eight_sleep::rehearsal::run(arg=="--verify-personal-original"){
            Ok(id)=>{println!("PERSONAL_REHEARSAL_ORIGINAL {id}");return;},
            Err(e)=>{eprintln!("{}",e.code);std::process::exit(2);}
        }
    }
    #[cfg(not(feature = "engineering"))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--verify-eight-sleep-registration")) {
        if std::env::args_os().len() != 2 {
            eprintln!("INVALID_INPUT");
            std::process::exit(2);
        }
        if ptds_cli::eight_sleep::product_login_ready() {
            println!("EIGHT_REGISTRATION_CONFIGURED");
            return;
        }
        eprintln!("EIGHT_APP_SETUP_REQUIRED");
        std::process::exit(2);
    }
    ptds_app::ui_locale::register_preference_reader(native_language);
    #[cfg(not(feature="engineering"))]
    if let Some(mode @ ("--verify-standing-base" | "--verify-whoop-owner-base")) = std::env::args_os().nth(1).as_deref().and_then(std::ffi::OsStr::to_str) {
        let whoop = mode == "--verify-whoop-owner-base";
        let file=std::env::args_os().nth(2);
        let result=file.filter(|_|std::env::args_os().count()==3).ok_or_else(||ptds_app::Error::new("INVALID_INPUT"))
            .and_then(|p|crate::platform::verify_standing_base(std::path::Path::new(&p), whoop));
        match result {Ok(())=>{println!("{}",if whoop {"WHOOP_OWNER_BASE_VERIFIED"} else {"SIGNED_MOI_BASE_VERIFIED"});return;},Err(e)=>{eprintln!("{}",e.code);std::process::exit(2);}}
    }
    if std::env::args().len() == 2
        && std::env::args().nth(1).as_deref()
            == Some(ptds_cli::oura_credentials::VAULT_WORKER_ARGUMENT)
    {
        std::process::exit(ptds_cli::oura_credentials::run_owned_vault_worker());
    }
    #[cfg(target_os="macos")]
    if crate::sync::enabled() && std::env::args().nth(1).as_deref()==Some("--standing-owner"){
        if crate::sync::serve().is_err(){eprintln!("STANDING_OWNER_START_OR_CLOSE_FAILED");std::process::exit(2);}
        return;
    }
    println!("CONNECT_PID {}", std::process::id());
    let context=native_context();
    #[cfg(feature="offline-sleep-rehearsal")]
    {
        let id=&context.config().identifier;
        let version=context.package_info().version.to_string();
        let name=&context.package_info().name;
        if id!="local.ptds.connect.synthetic" || version!=env!("CARGO_PKG_VERSION")
            || name!="PTDS Offline Sleep Rehearsal" {
            eprintln!("OFFLINE_IDENTITY_MISMATCH");
            std::process::exit(2);
        }
        eprintln!("OFFLINE_IDENTITY {id} {version} {name} assets={}",env!("PTDS_BOUND_ASSETS_SHA256"));
    }
    let builder=tauri::Builder::default()
        .append_invoke_initialization_script(concat!(";Object.defineProperty(globalThis,'__PTDS_DOMAINS__',{value:",
            include_str!("../../../desktop/src/observation-domains.json"), ",writable:false,configurable:false});"))
        .append_invoke_initialization_script(concat!(";Object.defineProperty(globalThis,'__PTDS_MESSAGES__',{value:",
            include_str!("../../../desktop/src/messages.json"), ",writable:false,configurable:false});"))
        .manage(commands::Host::start());
    let builder=if cfg!(feature="offline-sleep-rehearsal") {
        builder.invoke_handler(tauri::generate_handler![
            commands::connect_state, commands::connect_action, commands::connect_review,
            ui_language, ui_mode, ui_theme, joint::joint_mode,
            commands::catalog_quit, commands::normal_exit
        ])
    } else {
        builder.invoke_handler(tauri::generate_handler![
            commands::connect_state,
            commands::connect_action,
            commands::connect_review,
            whoop_dashboard,
            provider_website,
            ui_language,
            ui_mode,
            ui_theme,
            joint::joint_mode,
            joint::joint_sample,
            commands::catalog_choose,
            commands::report_choose,
            commands::ocr_preview::report_ocr_pixels,
            commands::ocr_preview::report_ocr_cancel,
            commands::ocr_preview::report_ocr_page,
            commands::catalog_quit,
            commands::open_bluetooth_settings,
            commands::normal_exit
        ])
    };
    builder.on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let c = window.state::<commands::Host>();
                let ok = c.close();
                println!(
                    "CONNECT_EXIT {}",
                    if ok { c.close_label() } else { "FAILED" }
                );
                window.app_handle().exit(if ok { 0 } else { 2 })
            }
        })
        .run(context)
        .expect("native host failed");
}

// The background owner has no WebView. Read the same bounded display preference as the window.
fn native_language() -> Option<ptds_app::ui_locale::Language> {
    if cfg!(feature="offline-sleep-rehearsal") { return None; }
    #[cfg(feature="engineering")]
    let dir = crate::imports::root()?.to_path_buf();
    #[cfg(all(not(feature="engineering"),target_os="macos"))]
    let dir = std::path::PathBuf::from(std::env::var_os("HOME")?)
        .join("Library/Application Support/org.ptds.connect");
    #[cfg(all(not(feature="engineering"),not(target_os="macos")))]
    let dir = NATIVE_PREF_DIR.get()?.clone();
    let file=dir.join("ui-language");
    let metadata=std::fs::symlink_metadata(&file).ok()?;
    if !metadata.is_file() || metadata.len()!=2 {return None;}
    ptds_app::ui_locale::Language::parse(&std::fs::read_to_string(file).ok()?)
}
#[cfg(all(not(feature="engineering"),not(target_os="macos")))]
static NATIVE_PREF_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// The display mode only selects controls. The host still enforces each operation's admission.
#[tauri::command]
fn ui_mode(app: tauri::AppHandle, mode: Option<String>) -> Result<Option<String>, String> {
    display_preference(&app, "ui-mode", &["consumer", "developer"], mode)
}

#[tauri::command]
fn ui_theme(app: tauri::AppHandle, theme: Option<String>) -> Result<Option<String>, String> {
    display_preference(&app, "ui-theme", &["auto", "light", "dark"], theme)
}

fn display_preference(app: &tauri::AppHandle, name: &str, accepted: &[&str], value: Option<String>) -> Result<Option<String>, String> {
    use std::fs;
    use std::io::{ErrorKind, Write};
    if value.as_ref().is_some_and(|v| !accepted.contains(&v.as_str())) {
        return Err("UI_PREFERENCE_UNSUPPORTED".into());
    }
    if cfg!(feature="offline-sleep-rehearsal") {
        // Only for this process. Never migrate, write or read a stored preference.
        return Ok(value);
    }
    #[cfg(feature = "engineering")]
    let directory = {
        let _ = app;
        let root = crate::imports::root().ok_or("ENGINEERING_FIXTURE_REQUIRED")?;
        if root.canonicalize().ok().as_deref() != Some(root) { return Err("ENGINEERING_FIXTURE_REQUIRED".into()); }
        root.to_path_buf()
    };
    #[cfg(not(feature = "engineering"))]
    let directory = app.path().app_config_dir().map_err(|_| "UI_PREFERENCE_UNAVAILABLE")?;
    #[cfg(all(not(feature="engineering"),not(target_os="macos")))]
    let _ = NATIVE_PREF_DIR.set(directory.clone());
    let path = directory.join(name);
    if let Some(value) = value {
        fs::create_dir_all(&directory).map_err(|_| "UI_PREFERENCE_UNAVAILABLE")?;
        let draft = directory.join(format!(".{name}-{}", std::process::id()));
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&draft)
            .map_err(|_| "UI_PREFERENCE_UNAVAILABLE")?;
        if file.write_all(value.as_bytes()).and_then(|_| file.sync_all()).and_then(|_| fs::rename(&draft, &path)).is_err() {
            let _ = fs::remove_file(&draft); return Err("UI_PREFERENCE_UNAVAILABLE".into());
        }
        return Ok(Some(value));
    }
    // Keep the previous acceptance version's preference until a setting is explicitly changed.
    #[cfg(all(not(feature="engineering"),target_os="macos"))]
    let path = if !path.try_exists().map_err(|_|"UI_PREFERENCE_UNAVAILABLE")? {
        directory.parent().ok_or("UI_PREFERENCE_UNAVAILABLE")?.join("org.ptds.jointacceptance.v270").join(name)
    } else { path };
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind()==ErrorKind::NotFound => Ok(None),
        Ok(info) if info.is_file() && info.len()<=16 => {
            let saved=fs::read_to_string(path).map_err(|_|"UI_PREFERENCE_UNAVAILABLE")?;
            if accepted.contains(&saved.as_str()) {Ok(Some(saved))} else {Err("UI_PREFERENCE_UNSUPPORTED".into())}
        }
        _ => Err("UI_PREFERENCE_UNAVAILABLE".into()),
    }
}

#[tauri::command]
fn ui_language(app: tauri::AppHandle, language: Option<String>) -> Result<Option<String>, String> {
    let value=display_preference(&app,"ui-language",&["zh","en"],language)
        .map_err(|error|match error.as_str() {
            "UI_PREFERENCE_UNAVAILABLE"=>"UI_LANGUAGE_UNAVAILABLE".to_owned(),
            "UI_PREFERENCE_UNSUPPORTED"=>"UI_LANGUAGE_UNSUPPORTED".to_owned(),
            _=>error,
        })?;
    if !cfg!(feature="offline-sleep-rehearsal") && let Some(lang)=value.as_deref().and_then(ptds_app::ui_locale::Language::parse)
        && let Some(window)=app.get_webview_window("main") {
        let _=window.set_title(ptds_app::ui_locale::message(lang,"native.title"));
    }
    Ok(value)
}

fn native_context() -> tauri::Context<tauri::Wry> {
    tauri::generate_context!()
}
#[cfg(test)]
mod packaging_tests {
    #[test]
    fn embedded_identity_matches_build_mode() {
        let context = super::native_context();
        assert_eq!(
            context.config().identifier,
            if cfg!(all(feature="engineering", feature="owner-acceptance")) { "local.ptds.jointsample.v272" }
            else if cfg!(feature="owner-acceptance") { "org.ptds.connect" }
            else if cfg!(feature = "engineering") {
                "local.ptds.connect.synthetic"
            } else {
                "org.ptds.connect"
            }
        );
    }
}


#[tauri::command]
fn whoop_dashboard(window:tauri::WebviewWindow)->Result<(),String>{
    open_provider_site(window,"https://developer-dashboard.whoop.com/")
}

#[tauri::command]
fn provider_website(window:tauri::WebviewWindow, key:String, place:Option<String>)->Result<(),String>{
    let site=regions::destination(&key,place.as_deref()).map_err(|e|e.code.to_string())?;
    open_provider_site(window,site)
}

fn open_provider_site(window:tauri::WebviewWindow, site:&'static str)->Result<(),String>{
    if window.label()!="main" {return Err("WINDOW_DENIED".into());}
    if std::process::Command::new("/usr/bin/open").arg(site)
        .status().is_ok_and(|s|s.success()){Ok(())}else{Err("BROWSER_UNAVAILABLE".into())}
}
