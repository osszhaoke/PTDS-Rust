//! Non-secret release installation. Trust is supplied by the native build, never IPC.
//! Trusted local user / no malicious concurrent path replacement; not an OS sandbox.
use ptds_app::{Error, Result, canonical, connect_contract::RuntimeAdmission};
use ptds_sqlite::Store;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
const LIMIT: u64 = 16384;
pub struct Prepared {
    raw: Vec<u8>,
    pub admission: RuntimeAdmission,
    previous: Option<String>,
    root: PathBuf,
    space: ReplacementScope,
}

#[derive(Debug, PartialEq, Eq)]
enum ReplacementScope {
    Identical,
    Empty,
    Ordinary(String),
}

fn replacement_scope(
    root: &Path,
    installed: Option<&[u8]>,
    proposed: &[u8],
    owner: Option<&Store>,
) -> Result<ReplacementScope> {
    if installed == Some(proposed) {
        return Ok(ReplacementScope::Identical);
    }
    let unverified = || Error::new("CONFIGURATION_SPACE_UNVERIFIED");
    let spaces = root.join("spaces");
    path_check(&spaces)?;
    let mut entries = match fs::read_dir(&spaces) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && owner.is_none() => {
            return Ok(ReplacementScope::Empty);
        }
        Err(_) => return Err(unverified()),
    };
    let Some(entry) = entries.next() else {
        return if owner.is_none() { Ok(ReplacementScope::Empty) } else { Err(unverified()) };
    };
    let entry = entry.map_err(|_| unverified())?;
    if entries.next().is_some() || entry.file_name() != "local-assets"
        || !entry.file_type().map_err(|_| unverified())?.is_dir()
    {
        return Err(unverified());
    }
    let (space, schema) = owner.ok_or_else(unverified)?.configuration_space_identity(&entry.path())?;
    match schema {
        ptds_app::host_contract::STORAGE_SCHEMA if installed.is_some() => Ok(ReplacementScope::Ordinary(space)),
        schema if ptds_app::host_contract::is_health_schema(schema) => Err(Error::new("CONFIGURATION_HEALTH_BASE_PINNED")),
        _ => Err(unverified()),
    }
}
fn path_check(path: &Path) -> Result<()> {
    if !path.is_absolute()
        || path.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
    {
        return Err(Error::new("CONFIGURATION_PATH"));
    }
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(m) if m.file_type().is_symlink() => return Err(Error::new("CONFIGURATION_PATH")),
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(_) => return Err(Error::new("CONFIGURATION_PATH")),
        }
    }
    Ok(())
}
fn read(path: &Path) -> Result<Vec<u8>> {
    path_check(path)?;
    let f = File::open(path).map_err(|_| Error::new("CONFIGURATION_IO"))?;
    let m = f.metadata().map_err(|_| Error::new("CONFIGURATION_IO"))?;
    if !m.is_file() || m.len() > LIMIT {
        return Err(Error::new("CONFIGURATION_LIMIT"));
    }
    let mut bytes = Vec::new();
    f.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::new("CONFIGURATION_IO"))?;
    if bytes.len() as u64 > LIMIT {
        return Err(Error::new("CONFIGURATION_LIMIT"));
    }
    Ok(bytes)
}
fn previous(root: &Path) -> Result<Option<Vec<u8>>> {
    path_check(root)?;
    let p = root.join("release.json");
    path_check(&p)?;
    match fs::symlink_metadata(&p) {
        Ok(_) => read(&p).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Error::new("CONFIGURATION_IO")),
    }
}

fn configuration_lock(root: &Path) -> Result<File> {
    let lock_path = root.join("configuration.lock");
    path_check(&lock_path)?;
    Store::lock_configuration_file(root)
}

/// A process can load a release before another process installs its replacement.
/// Hold the install lock while binding a migration to the still-installed bytes.
pub fn lock_installed_base(root: &Path, base: &RuntimeAdmission) -> Result<File> {
    let lock = configuration_lock(root)?;
    if previous(root)?.as_deref().map(canonical::sha256).as_deref() != Some(base.file_digest()) {
        return Err(Error::new("CONFIGURATION_CHANGED"));
    }
    Ok(lock)
}
pub fn checked_health_base(root:&Path,base:&RuntimeAdmission,now:u64)->Result<File> {
    let lock=configuration_lock(root)?;
    check_health_bytes(root,base,now)?;
    Ok(lock)
}
pub fn check_health_bytes(root:&Path,base:&RuntimeAdmission,now:u64)->Result<()> {
    let bytes=previous(root)?.ok_or_else(||Error::new("CONFIGURATION_CHANGED"))?;
    base.check_health_base(&bytes,now)
}

/// Publish only a completely written owner-readable file. A collision never
/// overwrites an earlier delivery. Both links live on the same filesystem.
pub fn deliver_health_binding(root:&Path,request:&str,binding:&ptds_app::connect_contract::Health7DeviceBinding)->Result<PathBuf> {
    deliver_binding_file(root,request,"health7",serde_json::to_vec_pretty(binding))
}
pub fn deliver_standing_binding(root:&Path,request:&str,binding:&ptds_app::connect_contract::StandingDeviceBinding)->Result<PathBuf> {
    deliver_binding_file(root,request,"standing",serde_json::to_vec_pretty(binding))
}
pub fn deliver_whoop_binding(root:&Path, request:&str, binding:&ptds_app::connect_contract::whoop_local::LocalWhoopBinding)->Result<PathBuf> {
    deliver_binding_file(root,request,"whoop-local",serde_json::to_vec_pretty(binding))
}
/// A product operator prepares one signed response for the key of this installation.
pub fn prepare_whoop_binding(root:&Path, request:&str, binding:&ptds_app::connect_contract::whoop_local::LocalWhoopBinding)->Result<()> {
    ptds_app::grants::id(&binding.space)?;
    ptds_app::grants::id(request)?;
    let path=root.join(format!("whoop-setup-binding-{}.json",binding.space));
    let bytes=serde_json::to_vec_pretty(binding).map_err(|_|Error::new("WHOOP_SUPPLEMENT_FORMAT"))?;
    path_check(&path)?;
    if path.exists() {
        return if read(&path)?==bytes { Ok(()) } else {Err(Error::new("WHOOP_SUPPLEMENT_BINDING"))};
    }
    publish_file(root,&path,&root.join(format!(".binding-{request}.tmp")),&bytes)
}
pub fn prepared_whoop_settings(root:&Path,space:&str)->Result<Vec<u8>> {
    ptds_app::grants::id(space)?;
    let path=root.join(format!("whoop-setup-settings-{space}.json"));
    path_check(&path)?;
    if !path.exists(){return Err(Error::new("WHOOP_SUPPLEMENT_REQUIRED"));}
    read(&path)
}
pub fn installed_whoop_supplement(root:&Path, space:&str)->Result<Option<Vec<u8>>> {
    ptds_app::grants::id(space)?;
    let path=root.join(format!("whoop-local-{space}.json"));
    path_check(&path)?;
    match fs::symlink_metadata(&path) {
        Ok(_)=>read(&path).map(Some),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(None),
        Err(_)=>Err(Error::new("CONFIGURATION_IO")),
    }
}
/// The host holds the base configuration lock throughout verification and publication.
pub fn install_whoop_supplement(root:&Path, space:&str, request:&str, bytes:&[u8])->Result<()> {
    ptds_app::grants::id(request)?;
    if let Some(prior)=installed_whoop_supplement(root,space)? {
        if prior != bytes {return Err(Error::new("CONFIGURATION_CHANGED"));}
        return File::open(root).and_then(|dir| dir.sync_all()).map_err(|_|Error::new("CONFIGURATION_DELIVERY_UNKNOWN"));
    }
    publish_file(root,&root.join(format!("whoop-local-{space}.json")),&root.join(format!(".whoop-{request}.tmp")),bytes)
}

fn deliver_binding_file(root:&Path,request:&str,purpose:&str,serialized:serde_json::Result<Vec<u8>>)->Result<PathBuf> {
    ptds_app::grants::id(request)?;
    path_check(root)?;
    let file=root.join(format!("{purpose}-binding-{request}.json"));
    let pending=root.join(format!(".{purpose}-binding-{request}.tmp"));
    let bytes=serialized.map_err(|_|Error::new("HEALTH7_BINDING_DELIVERY"))?;
    publish_file(root,&file,&pending,&bytes)?;
    Ok(file)
}
fn publish_file(root:&Path,file:&Path,pending:&Path,bytes:&[u8])->Result<()> {
    let mut opts=OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;opts.mode(0o600);}
    let mut out=opts.open(&pending).map_err(|_|Error::new("HEALTH7_BINDING_DELIVERY"))?;
    let published=out.write_all(&bytes).and_then(|_|out.sync_all()).and_then(|_|fs::hard_link(&pending,&file));
    drop(out);
    let removed=fs::remove_file(&pending);
    published.and(removed).and_then(|_|File::open(root)?.sync_all()).map_err(|_|Error::new("HEALTH7_BINDING_DELIVERY"))?;
    Ok(())
}
fn verified(raw: &[u8], key: &[u8], now: u64) -> Result<RuntimeAdmission> {
    if key.len() != 32 || ptds_app::connect_contract::engineering_release_key(&ptds_app::connect_contract::hex(key)) {
        return Err(Error::new("PRODUCTION_TRUST_REQUIRED"));
    }
    let a = RuntimeAdmission::historical_configuration(raw, key, &"0".repeat(32))?;
    if !a.is_production() {
        return Err(Error::new("PRODUCTION_RELEASE_REQUIRED"));
    }
    let start = ptds_app::grants::uint(&a.release().issued_unix)?;
    let end = ptds_app::grants::uint(&a.release().expires_unix)?;
    if now < start || now >= end || end.checked_sub(start).is_none_or(|n| n > 366 * 86400) {
        return Err(Error::new("CONFIGURATION_EXPIRED"));
    }
    Ok(a)
}
#[cfg(test)]
pub fn prepare(source: &Path, root: &Path, key: &[u8], now: u64) -> Result<Prepared> {
    prepare_for_space(source, root, key, now, None)
}
/// First launch consumes the software's signed public settings. An existing
/// node retains its own configuration, including expired historical readers.
pub fn installed_or_bundled(root:&Path, source:&Path, key:&[u8], now:u64, cancel:&dyn Fn()->bool) -> Result<Vec<u8>> {
    if let Some(installed) = previous(root)? {
        return Ok(installed);
    }
    if !source.try_exists().map_err(|_|Error::new("CONFIGURATION_IO"))? {
        return Err(Error::new("PRODUCTION_CONFIGURATION_REQUIRED"));
    }
    let pending=prepare_for_space(source,root,key,now,None)?;
    let proposed_digest=pending.admission.file_digest().to_owned();
    match pending.install_for_space(root,key,now,cancel,None) {
        Ok(()) => (),
        Err(e) if e.code=="CONFIGURATION_CHANGED" => {
            if previous(root)?.as_deref().map(canonical::sha256).as_ref()!=Some(&proposed_digest) { return Err(e); }
            if cancel() {return Err(Error::new("CANCELLED"));}
        }
        Err(e) => return Err(e),
    }
    previous(root)?.ok_or_else(||Error::new("CONFIGURATION_CHANGED"))
}

pub fn prepare_for_space(source: &Path, root: &Path, key: &[u8], now: u64, owner: Option<&Store>) -> Result<Prepared> {
    let raw = read(source)?;
    let admission = verified(&raw, key, now)?;
    let old = previous(root)?;
    if let Some(ref bytes) = old {
        let a = RuntimeAdmission::historical_configuration(bytes, key, &"0".repeat(32))?;
        // Account/app/policy migration is a separate approval, not a config replacement.
        if a.release().app_policy != admission.release().app_policy
            || a.release().auth_origin != admission.release().auth_origin
        {
            return Err(Error::new("CONFIGURATION_MIGRATION_REQUIRED"));
        }
    }
    let space = replacement_scope(root, old.as_deref(), &raw, owner)?;
    Ok(Prepared {
        root: root.into(),
        space,
        raw,
        admission,
        previous: old.map(|b| canonical::sha256(&b)),
    })
}
impl Prepared {
    pub fn summary(&self) -> serde_json::Value {
        let release = self.admission.release();
        let mut local_callbacks = std::collections::BTreeMap::new();
        if release.direct() {
            for provider in &release.app_policy.app.providers {
                if provider.status == "AVAILABLE" {
                    local_callbacks.insert(&provider.id, ptds_cli::connect_local::LocalOAuth::registered_redirect(&self.admission, provider));
                }
            }
        }
        if release.app_policy.whoop_broker() {
            local_callbacks.insert(&release.app_policy.app.providers[0].id, format!("{}/callback/WHOOP",release.auth_origin));
        }
        let oauth = release.oura_profile().map(|p| serde_json::json!({
            "issuer":p.issuer,"authorize":p.authorize,"token":p.token,
            "scope":ptds_app::connect_contract::OURA_API_SCOPE
        }));
        serde_json::json!({"release":release,"local_callbacks":local_callbacks,"oura_api_profile":oauth,"digest":self.admission.digest(),"notice":"签名核验不代替厂商权利依据；不授予CHECK或SAVE。"})
    }
    /// Caller consumes the existing native one-shot confirmation before invoking this.
    #[cfg(test)]
    pub fn install(self, root: &Path, key: &[u8], now: u64, cancel: &dyn Fn() -> bool) -> Result<()> {
        self.install_for_space(root, key, now, cancel, None)
    }

    fn recheck(&self, root: &Path, owner: Option<&Store>) -> Result<()> {
        let old = previous(root)?;
        if self.root != root || old.as_deref().map(canonical::sha256) != self.previous {
            return Err(Error::new("CONFIGURATION_CHANGED"));
        }
        if replacement_scope(root, old.as_deref(), &self.raw, owner)? != self.space {
            return Err(Error::new("CONFIGURATION_CHANGED"));
        }
        Ok(())
    }

    pub fn install_for_space(
        self,
        root: &Path,
        key: &[u8],
        now: u64,
        cancel: &dyn Fn() -> bool,
        owner: Option<&Store>,
    ) -> Result<()> {
        verified(&self.raw, key, now)?;
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        self.recheck(root, owner)?;
        fs::create_dir_all(root).map_err(|_| Error::new("CONFIGURATION_IO"))?;
        let _lock = configuration_lock(root)?;
        self.recheck(root, owner)?;
        if self.space == ReplacementScope::Identical {
            return if cancel() { Err(Error::new("CANCELLED")) } else { Ok(()) };
        }
        use ptds_app::ports::Ids;
        let tmp = root.join(format!(
            "release-{}.pending",
            ptds_cli::connect_service::NativeIds.next()?
        ));
        path_check(&tmp)?;
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|_| Error::new("CONFIGURATION_IO"))?;
        let result = (|| {
            f.write_all(&self.raw)
                .and_then(|_| f.sync_all())
                .map_err(|_| Error::new("CONFIGURATION_IO"))?;
            if cancel() {
                return Err(Error::new("CANCELLED"));
            }
            self.recheck(root, owner)?;
            path_check(&root.join("release.json"))?;
            fs::rename(&tmp, root.join("release.json"))
                .map_err(|_| Error::new("CONFIGURATION_IO"))?;
            File::open(root)
                .and_then(|f| f.sync_all())
                .map_err(|_| Error::new("CONFIGURATION_DELIVERY_UNKNOWN"))?;
            Ok(())
        })();
        // Only our unpublished temp is removable. Never undo a possibly committed release.
        if tmp.exists() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }
}

/// Public supplemental file only. Platform chooser supplies its path; the shared
/// service verifies the signature and all Store bindings before showing review.
pub fn health7_file(source:&Path)->Result<Vec<u8>> { read(source) }
