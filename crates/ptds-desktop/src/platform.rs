use ptds_app::{
    Error, Result,
    connect_contract::{RuntimeAdmission, unhex},
    ports::{Clock, Ids},
};
use ptds_cli::{
    connect_service::NativeIds,
    oura_credentials::{ScopedVault, Secret, Vault, namespace},
};
use ptds_sqlite::HostStorageScope;
use std::path::PathBuf;
#[cfg(feature="offline-sleep-rehearsal")]
pub(crate) mod rehearsal;
#[cfg(feature = "engineering")]
#[path = "config_install.rs"]
mod health7_files;
#[cfg(not(feature = "engineering"))]
use crate::config_install as health7_files;
#[cfg(feature = "engineering")]
const PUBLIC_KEY: &str = "363be23ecaed2cada6b2b6ea66656ed83af34fe6095e5a15815c44ffaa7494d0";
#[cfg(not(feature = "engineering"))]
include!(concat!(env!("OUT_DIR"), "/production_trust.rs"));
#[cfg(not(feature = "engineering"))]
pub type LaunchVault = ScopedVault;

#[cfg(feature = "engineering")]
pub struct LaunchVault {
    platform: ScopedVault,
    fixture: Option<std::collections::BTreeMap<String, Secret>>,
    demo: Option<DemoSlots>,
}

#[cfg(feature = "engineering")]
struct DemoSlots(PathBuf);

#[cfg(feature = "engineering")]
impl DemoSlots {
    fn open(scope:&HostStorageScope)->Result<Option<Self>> {
        if option_env!("PTDS_WHOOP5_DEMO")!=Some("1"){return Ok(None);}
        if scope.is_production() || crate::imports::root()!=Some(scope.root()) {return Err(Error::new("ENGINEERING_FIXTURE_REQUIRED"));}
        let dir=scope.root().join("fixtures").join("demo-slots");
        scope.directory(&dir,false)?;
        Ok(Some(Self(dir)))
    }
    fn slot(&self, key:&str)->Result<PathBuf>{
        if key.len()!=64 || !key.bytes().all(|c|c.is_ascii_hexdigit()&&!c.is_ascii_uppercase()){
            return Err(Error::new("CREDENTIAL_KEY"));
        }
        Ok(self.0.join(key))
    }
}
#[cfg(feature = "engineering")]
impl Vault for DemoSlots {
    fn load(&self,key:&str)->Result<Secret>{
        let p=self.slot(key)?;
        let m=std::fs::symlink_metadata(&p).map_err(|e|Error::new(if e.kind()==std::io::ErrorKind::NotFound{"CREDENTIAL_MISSING"}else{"CREDENTIAL_STORE_UNAVAILABLE"}))?;
        if !m.is_file() || m.len()>65536 {return Err(Error::new("ENGINEERING_FIXTURE_REQUIRED"));}
        Secret::new(std::fs::read(p).map_err(|_|Error::new("CREDENTIAL_STORE_UNAVAILABLE"))?)
    }
    fn save(&mut self,key:&str,value:&Secret)->Result<()>{
        use std::{io::Write,os::unix::fs::OpenOptionsExt};
        let path=self.slot(key)?;
        let tmp=self.0.join(format!(".{}-{}",key,NativeIds.next()?));
        let mut f=std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)
            .map_err(|_|Error::new("CREDENTIAL_STORE_UNAVAILABLE"))?;
        f.write_all(&value.0).and_then(|()|f.sync_all()).and_then(|()|std::fs::rename(tmp,path))
            .map_err(|_|Error::new("CREDENTIAL_STORE_UNAVAILABLE"))
    }
    fn erase(&mut self,key:&str)->Result<()>{
        match std::fs::remove_file(self.slot(key)?) {
            Ok(())=>Ok(()),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(()),
            _=>Err(Error::new("CREDENTIAL_ERASE_UNKNOWN")),
        }
    }
}
pub fn auth_vault(scope:&HostStorageScope,cancel:std::sync::Arc<std::sync::atomic::AtomicBool>)->Result<Box<dyn Vault>> {
    if cfg!(feature="offline-sleep-rehearsal") { return Err(Error::new("OFFLINE_ENTRY_DENIED")); }
    #[cfg(feature="engineering")]
    if let Some(slots)=DemoSlots::open(scope)? { return Ok(Box::new(slots)); }
    Ok(Box::new(ScopedVault::for_scope(scope).with_process_owner(
        std::env::current_exe().map_err(|_|Error::new("HOST_EXECUTABLE_UNAVAILABLE"))?,cancel)))
}
#[cfg(feature = "engineering")]
impl Vault for LaunchVault {
    fn load(&self, key: &str) -> Result<Secret> {
        if let Some(slots)=&self.demo{return slots.load(key);}
        match &self.fixture {
            Some(slots) => Secret::new(slots.get(key).ok_or_else(|| Error::new("CREDENTIAL_MISSING"))?.0.to_vec()),
            None => self.platform.load(key),
        }
    }
    fn save(&mut self, key: &str, value: &Secret) -> Result<()> {
        if let Some(slots)=&mut self.demo{return slots.save(key,value);}
        if self.fixture.is_some() { return Err(Error::new("ENGINEERING_FIXTURE_READ_ONLY")); }
        self.platform.save(key, value)
    }
    fn erase(&mut self, key: &str) -> Result<()> {
        if let Some(slots)=&mut self.demo{return slots.erase(key);}
        if self.fixture.is_some() { return Err(Error::new("ENGINEERING_FIXTURE_READ_ONLY")); }
        self.platform.erase(key)
    }
}

#[cfg(feature = "engineering")]
fn validate_engineering_root(root: &std::path::Path) -> Result<bool> {
    use std::io::IsTerminal;
    let invalid = || Error::new("ENGINEERING_FIXTURE_REQUIRED");
    if option_env!("PTDS_UNIFIED_OWNER_ROOT").is_some() && crate::imports::root().is_none() {return Err(invalid());}
    if let Some(bound)=crate::imports::root() {
        if option_env!("PTDS_ENGINEERING_CONNECTION_ONLY").is_some() || root!=bound
            || !root.is_absolute() || root.canonicalize().ok().as_deref()!=Some(root)
            || std::io::stdin().is_terminal() {return Err(invalid());}
        return Ok(true);
    }
    let health_review = option_env!("PTDS_ENGINEERING_CONNECTION_ONLY") == Some("HEALTH7");
    let Some(bound) = option_env!("PTDS_HEALTH7_NATIVE_REVIEW_ROOT") else {
        return if health_review { Err(invalid()) } else { Ok(false) };
    };
    if !health_review || !root.is_absolute() || root.as_os_str() != std::ffi::OsStr::new(bound)
        || root.canonicalize().map_err(|_| invalid())?.as_os_str() != root.as_os_str()
        || std::io::stdin().is_terminal()
    {
        return Err(invalid());
    }
    Ok(true)
}

// Validate the isolated root before launch can create a directory or initialize a vault.
#[cfg(feature = "engineering")]
fn engineering_vault(platform: ScopedVault, use_fixture: bool, scope:&HostStorageScope) -> Result<LaunchVault> {
    if let Some(slots)=DemoSlots::open(scope)?{return Ok(LaunchVault{platform,fixture:None,demo:Some(slots)});}
    use std::io::Read;
    if !use_fixture {
        return Ok(LaunchVault { platform, fixture: None, demo:None });
    }
    let invalid = || Error::new("ENGINEERING_FIXTURE_REQUIRED");
    let mut input = Vec::new();
    std::io::stdin().take(65_537).read_to_end(&mut input).map_err(|_|invalid())?;
    if input.len()>65_536 {return Err(invalid());}
    let slots:std::collections::BTreeMap<String, Vec<u8>> = serde_json::from_slice(&input).map_err(|_|invalid())?;
    if slots.is_empty() || slots.len()>16 {return Err(invalid());}
    let mut values = std::collections::BTreeMap::new();
    for (key, value) in slots {
        if key.len()!=64 || !key.bytes().all(|c|c.is_ascii_hexdigit() && !c.is_ascii_uppercase()) {return Err(invalid());}
        values.insert(key, Secret::new(value)?);
    }
    Ok(LaunchVault {platform, fixture: Some(values),demo:None})
}

fn resource_path(name: &str) -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|_| Error::new("HOST_EXECUTABLE_UNAVAILABLE"))?;
    let bin = exe.parent().ok_or_else(|| Error::new("HOST_EXECUTABLE_UNAVAILABLE"))?;
    #[cfg(target_os = "macos")]
    let dir = bin.parent().ok_or_else(|| Error::new("HOST_EXECUTABLE_UNAVAILABLE"))?.join("Resources");
    #[cfg(not(target_os = "macos"))]
    let dir = bin.to_path_buf();
    Ok(dir.join(name))
}

pub(crate) fn product_settings(name: &str) -> Result<Option<Vec<u8>>> {
    let path = resource_path(name)?;
    if !path.try_exists().map_err(|_| Error::new("CONFIGURATION_IO"))? { return Ok(None); }
    health7_files::health7_file(&path).map(Some)
}

pub fn launch(
    clock: &dyn Clock,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<(HostStorageScope, PathBuf, RuntimeAdmission, LaunchVault)> {
    #[cfg(feature = "engineering")]
    if cfg!(feature="offline-sleep-rehearsal") { return Err(Error::new("OFFLINE_ENTRY_DENIED")); }
    #[cfg(feature = "engineering")]
    let (root, scope, key, config, use_fixture) = {
        #[cfg(feature="owner-acceptance")]
        let root = crate::joint::sample_root().ok_or_else(||Error::new("ENGINEERING_FIXTURE_REQUIRED"))?.to_owned();
        #[cfg(not(feature="owner-acceptance"))]
        let root = PathBuf::from(
            std::env::var_os("PTDS_CONNECT_RUNTIME_ROOT")
                .or_else(||(option_env!("PTDS_WHOOP5_DEMO")==Some("1")).then(crate::imports::root).flatten().map(|p|p.as_os_str().to_owned()))
                .ok_or_else(|| Error::new("SYNTHETIC_INSTALL_ROOT_REQUIRED"))?,
        );
        let use_fixture = validate_engineering_root(&root)?;
        let scope = HostStorageScope::connect_synthetic(&root)?;
        let connection_mode = option_env!("PTDS_ENGINEERING_CONNECTION_ONLY");
        let (key, raw) = if let (Some(key),Some(hash))=(option_env!("PTDS_WHOOP_STANDING_FIXTURE_KEY"),option_env!("PTDS_WHOOP_STANDING_FIXTURE_SHA256")) {
            if !use_fixture || option_env!("PTDS_STANDING_SYNC")!=Some("1") || option_env!("PTDS_WHOOP5_DEMO")!=Some("1") {return Err(Error::new("ENGINEERING_FIXTURE_REQUIRED"));}
            let path=root.join("fixtures/release.json");
            let meta=std::fs::symlink_metadata(&path).map_err(|_|Error::new("ENGINEERING_FIXTURE_REQUIRED"))?;
            if !meta.is_file() || meta.len()>32768 {return Err(Error::new("ENGINEERING_FIXTURE_REQUIRED"));}
            let bytes=std::fs::read(path).map_err(|_|Error::new("ENGINEERING_FIXTURE_REQUIRED"))?;
            if ptds_app::canonical::sha256(&bytes)!=hash {return Err(Error::new("ENGINEERING_FIXTURE_REQUIRED"));}
            (unhex(key)?,bytes)
        } else if option_env!("PTDS_SYNTHETIC_DUAL_STANDING")==Some("1") {
            if !use_fixture || option_env!("PTDS_STANDING_SYNC")!=Some("1") {return Err(Error::new("ENGINEERING_FIXTURE_REQUIRED"));}
            (unhex("cff86ba2ece775967e4d56ae8cd878e997775153803da6887517cee473d483de")?, include_bytes!("../../../tests/fixtures/connect/standing-dual-synthetic-v1.json").to_vec())
        } else if option_env!("PTDS_STANDING_SYNC")==Some("1") && connection_mode!=Some("HEALTH7") {
            if !use_fixture {return Err(Error::new("ENGINEERING_FIXTURE_REQUIRED"));}
            (unhex("bed7d2ab668da3efad613998f06f7abf7875f3a6b7677a9f3ce947d77d7760a6")?, include_bytes!("../../../tests/fixtures/connect/standing-synthetic-v1.json").to_vec())
        } else if connection_mode==Some("HEALTH7") {
            let fixture:serde_json::Value=serde_json::from_slice(include_bytes!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).map_err(|_|Error::new("RELEASE_FORMAT"))?;
            let signed=&fixture["signed"];
            (unhex(signed["public_key"].as_str().ok_or_else(||Error::new("RELEASE_FORMAT"))?)?,signed["base_file"].as_str().ok_or_else(||Error::new("RELEASE_FORMAT"))?.as_bytes().to_vec())
        } else if matches!(connection_mode, Some("1" | "4")) {
            let bytes: &[u8] = if connection_mode == Some("4") { include_bytes!("../../../tests/fixtures/connect/release-v4.json") }
                else { include_bytes!("../../../tests/fixtures/connect/release-v3.json") };
            let fixture: serde_json::Value = serde_json::from_slice(bytes)
                .map_err(|_| Error::new("RELEASE_FORMAT"))?;
            let key = fixture["public_key"].as_str().ok_or_else(|| Error::new("RELEASE_FORMAT"))?;
            if !ptds_app::connect_contract::engineering_release_key(key) {
                return Err(Error::new("ENGINEERING_RELEASE_REQUIRED"));
            }
            (unhex(key)?, serde_json::to_vec(&fixture["envelope"]).map_err(|_| Error::new("RELEASE_FORMAT"))?)
        } else {
            (unhex(PUBLIC_KEY)?, include_bytes!("../../../resources/connect/release-profile-v1.json").to_vec())
        };
        let probe = RuntimeAdmission::historical_configuration(&raw, &key, &"0".repeat(32))?;
        if probe.is_production() {
            return Err(Error::new("ENGINEERING_RELEASE_REQUIRED"));
        }
        (root, scope, key, raw, use_fixture)
    };
    #[cfg(not(feature = "engineering"))]
    let (root, scope, key, config) = {
        if PRODUCTION_VERIFY_KEY.is_empty() {
            return Err(Error::new("PRODUCTION_CONFIGURATION_REQUIRED"));
        }
        let root = production_root()?;
        let key = unhex(PRODUCTION_VERIFY_KEY)?;
        let config = crate::config_install::installed_or_bundled(&root,&resource_path("connector-release.json")?,
            &key,ptds_app::connect_contract::unix(clock)?,&||cancel.load(std::sync::atomic::Ordering::SeqCst))?;
        let scope = HostStorageScope::connect_production(&root)?;
        let probe = RuntimeAdmission::historical_configuration(&config, &key, &"0".repeat(32))?;
        if !probe.is_production() {
            return Err(Error::new("RUNTIME_ENVIRONMENT_MISMATCH"));
        }
        (root, scope, key, config)
    };
    for name in ["spaces", "exports", "backups", "fixtures"] {
        let p = root.join(name);
        if !p.exists() {
            std::fs::create_dir(&p).map_err(|_| Error::new("STORAGE_IO"))?;
        }
        scope.directory(&p, false)?;
    }
    eprintln!("CONNECT_BOOTSTRAP DIRECTORIES_READY");
    let platform = ScopedVault::for_scope(&scope).with_process_owner(
        std::env::current_exe().map_err(|_| Error::new("HOST_EXECUTABLE_UNAVAILABLE"))?,
        cancel,
    );
    #[cfg(feature = "engineering")]
    let mut vault = engineering_vault(platform, use_fixture,&scope)?;
    #[cfg(not(feature = "engineering"))]
    let mut vault = platform;
    let slot = namespace(
        root.to_str()
            .ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?,
        "INSTALLATION",
        "ID",
    );
    eprintln!("CONNECT_BOOTSTRAP INSTALLATION_LOOKUP_BEGIN");
    let installation = match vault.load(&slot) {
        Ok(v) => String::from_utf8(v.0.to_vec()).map_err(|_| Error::new("INSTALLATION_ID"))?,
        Err(e) if e.code == "CREDENTIAL_MISSING" => {
            if scope.target("spaces", "local-assets")?.try_exists().map_err(|_| Error::new("STORAGE_IO"))? {
                return Err(Error::new("PERSONAL_NODE_CREDENTIAL_MISSING"));
            }
            let id = NativeIds.next()?;
            let secret = Secret::new(id.as_bytes().to_vec())?;
            eprintln!("CONNECT_BOOTSTRAP INSTALLATION_SAVE_BEGIN");
            vault.save(&slot, &secret)?;
            eprintln!("CONNECT_BOOTSTRAP INSTALLATION_READBACK_BEGIN");
            if vault.load(&slot)?.0 != secret.0 {
                return Err(Error::new("CREDENTIAL_SAVE_UNKNOWN"));
            }
            id
        }
        Err(e) => return Err(e),
    };
    eprintln!("CONNECT_BOOTSTRAP INSTALLATION_READY");
    let a = RuntimeAdmission::historical_configuration(&config, &key, &installation)?;
    let _ = clock;
    let target = scope.target("spaces", "local-assets")?;
    Ok((scope, target, a, vault))
}

#[cfg(all(test, not(feature = "engineering")))]
mod production_entry_tests {
    use super::*;
    struct NoInputClock;
    impl Clock for NoInputClock {
        fn millis(&self) -> u64 {
            panic!("unconfigured entry must reject before operational input")
        }
        fn utc(&self) -> String {
            panic!("unconfigured entry must reject before operational input")
        }
    }
    #[test]
    fn two_clean_homes_bootstrap_public_settings_without_personal_inputs() {
        use crate::config_install::installed_or_bundled;
        let work=PathBuf::from(std::env::var_os("PTDS_INSTALL_TEST_ROOT").unwrap());
        let source=work.join("PTDSConnect.app/Contents/Resources/connector-release.json");
        let key=unhex(PRODUCTION_VERIFY_KEY).unwrap();
        let original=std::fs::read(&source).unwrap();
        let now=1795795200;
        for name in ["fresh-a","fresh-b"] {
            let root=work.join(name).join("Library/Application Support/PTDS/Connect");
            assert!(!root.exists());
            assert_eq!(installed_or_bundled(&root,&source,&key,now,&||false).unwrap(),original);
            assert_eq!(installed_or_bundled(&root,&work.join("moved.app"),&key,now+366*86400,&||false).unwrap(),original);
            let a=RuntimeAdmission::historical_configuration(&original,&key,&"0".repeat(32)).unwrap();
            assert!(a.is_production());
        }
        let bad=work.join("bad-settings.json");
        let mut changed:serde_json::Value=serde_json::from_slice(&original).unwrap();
        changed["signature"]=serde_json::Value::String("00".repeat(64));
        std::fs::write(&bad,serde_json::to_vec(&changed).unwrap()).unwrap();
        let foreign=work.join("third/Connect");
        assert!(installed_or_bundled(&foreign,&bad,&key,now,&||false).is_err());
        assert!(!foreign.join("release.json").exists());
        assert_eq!(installed_or_bundled(&foreign,&work.join("missing.json"),&key,now,&||false).unwrap_err().code,"PRODUCTION_CONFIGURATION_REQUIRED");
    }

    #[test]
    fn unconfigured_production_rejects_before_credentials_or_storage() {
        assert!(
            PRODUCTION_VERIFY_KEY.is_empty(),
            "this negative build intentionally has no admitted production key"
        );
        let result = launch(
            &NoInputClock,
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        );
        assert!(matches!(result, Err(e) if e.code == "PRODUCTION_CONFIGURATION_REQUIRED"));
    }
}

#[cfg(all(target_os="macos",not(feature="engineering")))]
pub(crate) fn personal_base() -> Result<PathBuf> {
    Ok(PathBuf::from(std::env::var_os("HOME").ok_or_else(|| Error::new("USER_DIRECTORY_UNAVAILABLE"))?)
        .join("Library/Application Support/PTDS"))
}

#[cfg(not(feature = "engineering"))]
pub(crate) fn production_root() -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    let root = crate::personal_node::root(&personal_base()?)?;
    #[cfg(target_os = "windows")]
    let root = PathBuf::from(
        std::env::var_os("LOCALAPPDATA").ok_or_else(|| Error::new("USER_DIRECTORY_UNAVAILABLE"))?,
    )
    .join("PTDS/Connect");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return Err(Error::new("PLATFORM_NOT_VALIDATED"));
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    Ok(root)
}

#[cfg(not(feature="engineering"))]
pub fn verify_standing_base(path:&std::path::Path, whoop_upgrade:bool)->Result<()>{
    let raw=crate::config_install::health7_file(path)?;
    let key=unhex(PRODUCTION_VERIFY_KEY)?;
    let base=RuntimeAdmission::historical_configuration(&raw,&key,&"0".repeat(32))?;
    if !base.is_production(){return Err(Error::new("PRODUCTION_RELEASE_REQUIRED"));}
    if whoop_upgrade { base.check_local_whoop_upgrade()?; } else { base.check_health_profile()?; }
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_|Error::new("CLOCK"))?.as_secs();
    base.current(now)
}

pub fn install_configuration(
    bridge: &mut crate::review::Bridge,
    clock: &dyn Clock,
    owner: Option<&ptds_sqlite::Store>,
) -> Result<()> {
    #[cfg(feature = "engineering")]
    {
        let _ = (bridge, clock, owner);
        Err(Error::new("PRODUCTION_RELEASE_REQUIRED"))
    }
    #[cfg(not(feature = "engineering"))]
    {
        use ptds_app::ports::Review;
        if PRODUCTION_VERIFY_KEY.is_empty() {
            return Err(Error::new("PRODUCTION_TRUST_REQUIRED"));
        }
        let root = production_root()?;
        // A distributor may include its signed public application configuration.
        // Existing installations retain their explicit replacement workflow.
        let bundled = Some(resource_path("connector-release.json")?);
        let source = match bundled {
            Some(path) if owner.is_none() && !root.join("release.json").try_exists().map_err(|_|Error::new("CONFIGURATION_IO"))?
                && path.try_exists().map_err(|_|Error::new("CONFIGURATION_IO"))? => path,
            _ => crate::secure_input::release_file(&|| bridge.cancel.load(std::sync::atomic::Ordering::SeqCst))?,
        };
        let key = unhex(PRODUCTION_VERIFY_KEY)?;
        let pending = crate::config_install::prepare_for_space(
            &source,
            &root,
            &key,
            ptds_app::connect_contract::unix(clock)?,
            owner,
        )?;
        let request = NativeIds.next()?;
        bridge.confirm(
            "INSTALL_CONFIGURATION",
            &request,
            &pending.summary().to_string(),
        )?;
        pending.install_for_space(
            &root,
            &key,
            ptds_app::connect_contract::unix(clock)?,
            &|| bridge.cancel.load(std::sync::atomic::Ordering::SeqCst),
            owner,
        )
    }
}

/// A bounded public JSON chooser; no credential input and no frontend path input.
pub fn health7_file(bridge:&mut crate::review::Bridge)->Result<Vec<u8>> {
    select_supplement_file(bridge,"health7.json")
}
pub fn whoop_supplement_file(bridge:&mut crate::review::Bridge)->Result<Vec<u8>> {
    select_supplement_file(bridge,"whoop-local.json")
}
fn select_supplement_file(bridge:&mut crate::review::Bridge,_fixture:&str)->Result<Vec<u8>> {
    if bridge.cancel.load(std::sync::atomic::Ordering::SeqCst){return Err(Error::new("CANCELLED"));}
    // Engineering has one preselected public fixture in its isolated install.
    // Production accepts only native selection; both use the same bounded reader.
    #[cfg(feature = "engineering")]
    let source=PathBuf::from(std::env::var_os("PTDS_CONNECT_RUNTIME_ROOT").ok_or_else(||Error::new("SYNTHETIC_INSTALL_ROOT_REQUIRED"))?).join("fixtures").join(_fixture);
    #[cfg(not(feature = "engineering"))]
    let source=crate::secure_input::supplement_file(&||bridge.cancel.load(std::sync::atomic::Ordering::SeqCst))?;
    health7_files::health7_file(&source)
}
pub use health7_files::{prepare_whoop_binding,prepared_whoop_settings,deliver_whoop_binding,installed_whoop_supplement,install_whoop_supplement,checked_health_base,check_health_bytes,deliver_health_binding,deliver_standing_binding};
