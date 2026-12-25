//! One external synthetic pre-provisioner and a foreground child. The child
//! cannot create a space, install a credential or look in a system vault.
use super::*;
use ptds_app::canonical::sha256;
use ptds_cli::connect_service::{ConnectService, NativeClock};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Read,
    os::{fd::AsFd, unix::fs::{FileTypeExt, MetadataExt}},
    path::Path,
};

const SPACE: &str = "00000000000000000000000000000001";
const OPERATOR: &str = "00000000000000000000000000000002";
const BRANCH: &str = "00000000000000000000000000000003";
const PIN: &str = env!("PTDS_OFFLINE_SCOPE_SHA256");
fn denied() -> Error { Error::new("OFFLINE_SCOPE_REQUIRED") }

pub(crate) fn entry() -> Result<()> {
    if std::env::args_os().len()!=1 || std::env::vars_os().any(|(k,_)| {
        let name=k.to_string_lossy();
        (name.starts_with("PTDS_") && name!="PTDS_CONNECT_RUNTIME_ROOT")
            || matches!(name.as_ref(), "TAURI_CONFIG" | "TAURI_DEV_HOST")
    }) { return Err(Error::new("OFFLINE_ENTRY_DENIED")); }
    Ok(())
}

fn children(dir: &Path, expected: &[&str]) -> Result<()> {
    let entries=fs::read_dir(dir).map_err(|_|denied())?
        .map(|f| f.map_err(|_|denied())?.file_name().into_string().map_err(|_|denied()))
        .collect::<Result<BTreeSet<_>>>()?;
    if entries.len()!=expected.len() || !expected.iter().all(|s|entries.contains(*s)) {
        return Err(denied());
    }
    Ok(())
}

// Sidecars belong only to this reopen. Never fold them into the fixed
// operator/space pin or infer a commit from them. Retain identity across
// the pipe read, including a same-name substitution or an in-place change.
type Sidecars = BTreeMap<&'static str, (u64, u64, u64, i64, i64, i64, i64)>;

// Canonical absolute path and identities of the pre-existing private objects.
// No content reads, database open, migration or fallback before this check.
fn location(fresh: bool) -> Result<(PathBuf, String, Sidecars)> {
    let root=crate::imports::root().ok_or_else(denied)?;
    if std::env::var_os("PTDS_CONNECT_RUNTIME_ROOT").as_deref()!=Some(root.as_os_str())
        || !validate_engineering_root(root)? || root.canonicalize().map_err(|_|denied())?.as_os_str()!=root.as_os_str()
    { return Err(denied()); }
    let name=root.to_str().filter(|s| !s.contains(['|','\n','\r'])).ok_or_else(denied)?;
    let mut stamp=format!("PTDS-OFFLINE-SLEEP/1|LOCAL_HOST_UI|{OPERATOR}|{SPACE}|{BRANCH}|1|{name}");
    let uid=fs::symlink_metadata(root).map_err(|_|denied())?.uid();
    for (suffix,is_file) in [("",false),("spaces",false),("spaces/local-assets",false),
        ("spaces/local-assets/space.sqlite3",true),("spaces/local-assets/host.lock",true),
        ("fixtures",false),("backups",false),("exports",false)] {
        let path=if suffix.is_empty(){root.to_owned()}else{root.join(suffix)};
        let m=fs::symlink_metadata(&path).map_err(|_|denied())?;
        if m.uid()!=uid || (if is_file { !m.is_file() || m.nlink()!=1 || m.mode()&0o7777!=0o600 }
                            else { !m.is_dir() || m.mode()&0o7777!=0o700 }) {
            return Err(denied());
        }
        stamp.push_str(&format!("|{}:{}:{}",m.dev(),m.ino(),uid));
    }
    children(root,&["spaces","fixtures","backups","exports"])?;
    for dir in ["fixtures","exports","backups"] { children(&root.join(dir),&[])?; }
    children(&root.join("spaces"),&["local-assets"])?;
    let dir=root.join("spaces/local-assets");
    let mut names=vec!["space.sqlite3","host.lock"];
    let mut sidecars=Sidecars::new();
    if !fresh {
        let device=fs::symlink_metadata(dir.join("space.sqlite3")).map_err(|_|denied())?.dev();
        for name in ["space.sqlite3-wal","space.sqlite3-shm"] {
            let m=match fs::symlink_metadata(dir.join(name)) {
                Ok(m)=>m,
                Err(e) if e.kind()==std::io::ErrorKind::NotFound=>continue,
                Err(_)=>return Err(denied()),
            };
            if !m.is_file() || m.nlink()!=1 || m.uid()!=uid || m.dev()!=device || m.mode()&0o7777!=0o600 {
                return Err(denied());
            }
            names.push(name);
            sidecars.insert(name,(m.dev(),m.ino(),m.len(),m.ctime(),m.ctime_nsec(),m.mtime(),m.mtime_nsec()));
        }
        // Reject a live writer early. Only the Store's own exclusive lease
        // authorizes its open, including if another writer arrives later.
        let lock=File::open(dir.join("host.lock")).map_err(|_|denied())?;
        lock.try_lock_shared().map_err(|_|Error::new("SPACE_BUSY"))?;
    }
    children(&dir,&names)?;
    Ok((root.to_owned(),stamp,sidecars))
}

pub(crate) struct Slots(BTreeMap<String, Secret>);
impl Vault for Slots {
    fn load(&self, slot:&str) -> Result<Secret> {
        Secret::new(self.0.get(slot).ok_or_else(denied)?.0.to_vec())
    }
    fn save(&mut self,_:&str,_:&Secret) -> Result<()> { Err(denied()) }
    fn erase(&mut self,_:&str) -> Result<()> { Err(denied()) }
}
pub(crate) struct Launch { root:PathBuf, stamp:String, sidecars:Sidecars, fresh:bool, slots:Slots }

pub(crate) fn prepare() -> Result<Launch> {
    entry()?;
    let fd=std::io::stdin().as_fd().try_clone_to_owned().map_err(|_|denied())?;
    let mut pipe=File::from(fd);
    if !pipe.metadata().map_err(|_|denied())?.file_type().is_fifo() { return Err(denied()); }
    // File::read_exact, not buffered stdin. Check the out-of-store operator,
    // purpose, branch and node against the independent build pin before
    // consuming even the first slot byte. The launch mode never grants a save.
    let mut first=[0;1];
    pipe.read_exact(&mut first).map_err(|_|denied())?;
    let fresh=match first[0] { b'N'=>true, b'R'=>false, _=>return Err(denied()) };
    let (root,stamp,sidecars)=location(fresh)?;
    let prefix=format!("{stamp}|");
    let mut header=vec![0;prefix.len()+64];
    pipe.read_exact(&mut header).map_err(|_|denied())?;
    if !header.starts_with(prefix.as_bytes()) || sha256(&header)!=PIN { return Err(denied()); }
    eprintln!("OFFLINE_SCOPE operator_space=verified access=local slots=not_read");
    let mut bytes=Vec::new();
    pipe.take(16_385).read_to_end(&mut bytes).map_err(|_|denied())?;
    if bytes.len()>16_384 || sha256(&bytes).as_bytes()!=&header[prefix.len()..] {return Err(denied());}
    let raw:BTreeMap<String,Vec<u8>>=serde_json::from_slice(&bytes).map_err(|_|denied())?;
    let root_name=root.to_str().ok_or_else(denied)?;
    if raw.len()!=3 || raw.get(&namespace(root_name,"INSTALLATION","ID")).map(Vec::as_slice)!=Some(&[b'd';32])
        || !raw.get(&namespace(&format!("{root_name}/spaces/local-assets"),"LOCAL_SPACE","DATA_KEY"))
            .is_some_and(|s|s.len()==32) { return Err(denied()); }
    let slots=Slots(raw.into_iter().map(|(k,b)|Ok((k,Secret::new(b)?))).collect::<Result<_>>()?);
    eprintln!("OFFLINE_SLOTS verified read_only");
    Ok(Launch{root,stamp,sidecars,fresh,slots})
}

impl Launch {
    pub(crate) fn open(mut self, clock:&NativeClock) -> Result<(ConnectService,RuntimeAdmission,Slots)> {
        let scope=HostStorageScope::connect_synthetic(&self.root)?;
        let target=scope.target("spaces","local-assets")?;
        let admission=RuntimeAdmission::historical_configuration(
            include_bytes!("../../../../tests/fixtures/connect/standing-dual-synthetic-v1.json"),
            &unhex("cff86ba2ece775967e4d56ae8cd878e997775153803da6887517cee473d483de")?,
            &"d".repeat(32))?;
        if admission.is_production() || !admission.release().app_policy.dual_standing() { return Err(denied()); }
        if location(self.fresh)? != (self.root.clone(),self.stamp,self.sidecars) {return Err(denied());}
        let mut s=ConnectService::open_desktop(scope,&target,admission.clone(),&mut self.slots,&NativeIds,clock)?;
        let validated=(|| {
            let session=&s.flow.session;
            let ctx=session.context()?;
            if ctx.space!=SPACE || ctx.principal!=OPERATOR || ctx.branch!=BRANCH || ctx.epoch!="1"
                || session.release_channel()? != "LOCAL_HOST_UI" { return Err(denied()); }
            let store=&mut s.flow.store;
            let revision=store.revision_for_confirmation()?;
            let utc=clock.utc();
            let file=store.official_file_lookup(session,None,&utc)?.is_some();
            let foreground=store.foreground_sleep_request(session,None,&utc)?.is_some();
            if self.fresh && (revision!="0" || file || foreground) { return Err(denied()); }
            eprintln!("OFFLINE_OPEN fresh={} revision={revision} file={file} foreground={foreground} slots=read_only",self.fresh);
            Ok(())
        })();
        if let Err(e)=validated { let _=s.close(); return Err(e); }
        Ok((s,admission,self.slots))
    }
}
