use ptds_app::{Error, Result, csv_input::MAX_BYTES};
use std::{
    fs::{File, Metadata},
    io::Read,
    os::unix::fs::MetadataExt,
    path::Path,
};
fn identity(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.size() == b.size()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
}
pub fn read_csv(path: &Path, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
    read_bounded(path, MAX_BYTES, cancel)
}
#[cfg(feature = "storage")]
pub fn read_manifest(path: &Path, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
    read_bounded(path, ptds_app::export::MAX_PACKAGE as usize, cancel)
}
fn read_bounded(path: &Path, maximum: usize, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
    #[cfg(feature = "storage")]
    {
        let scope = ptds_sqlite::HostStorageScope::launch(path)?;
        read_scoped(&scope, path, maximum, cancel)
    }
    #[cfg(not(feature = "storage"))]
    read_snapshot(path, maximum, cancel)
}

#[cfg(feature = "storage")]
fn read_scoped(
    scope: &ptds_sqlite::HostStorageScope,
    path: &Path,
    maximum: usize,
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<u8>> {
    scope.file(path)?;
    read_snapshot(path, maximum, cancel)
}

fn read_snapshot(path: &Path, maximum: usize, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
    let before = std::fs::symlink_metadata(path).map_err(|_| Error::new("INPUT_IO"))?;
    if !before.is_file() || before.file_type().is_symlink() {
        return Err(Error::new("FILE_TYPE"));
    }
    let mut file = File::open(path).map_err(|_| Error::new("INPUT_IO"))?;
    let opened = file.metadata().map_err(|_| Error::new("INPUT_IO"))?;
    if !identity(&before, &opened) {
        return Err(Error::new("SOURCE_CHANGED"));
    }
    let mut bytes = Vec::new();
    let mut block = [0_u8; 65_536];
    loop {
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        let n = file.read(&mut block).map_err(|_| Error::new("INPUT_IO"))?;
        if n == 0 {
            break;
        }
        if bytes.len() + n > maximum {
            return Err(Error::new("LIMIT_EXCEEDED"));
        }
        bytes.extend_from_slice(&block[..n]);
    }
    let after = file.metadata().map_err(|_| Error::new("INPUT_IO"))?;
    let path_after = std::fs::symlink_metadata(path).map_err(|_| Error::new("SOURCE_CHANGED"))?;
    if !identity(&before, &after)
        || !identity(&before, &path_after)
        || path_after.file_type().is_symlink()
    {
        return Err(Error::new("SOURCE_CHANGED"));
    }
    Ok(bytes)
}

#[cfg(feature = "storage")]
pub struct Staging {
    pub directory: std::path::PathBuf,
    target: std::path::PathBuf,
    scope: ptds_sqlite::HostStorageScope,
    file: Option<File>,
}
#[cfg(feature = "storage")]
type ReleaseGate<'a> = dyn FnMut(&mut dyn FnMut() -> Result<()>) -> Result<()> + 'a;
#[cfg(feature = "storage")]
impl Staging {
    pub fn new(scope: ptds_sqlite::HostStorageScope, target: &Path, id: &str) -> Result<Self> {
        use std::os::unix::fs::PermissionsExt;
        let parent = target
            .parent()
            .ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?;
        let root = scope.root();
        if parent != root.join("exports") && parent != root.join("backups") {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        if std::fs::canonicalize(parent).map_err(|_| Error::new("EXPORT_IO"))? != parent
            || target.try_exists().map_err(|_| Error::new("EXPORT_IO"))?
        {
            return Err(Error::new("TARGET_EXISTS_OR_UNSAFE"));
        }
        scope.directory(target, true)?;
        let directory = parent.join(format!(".partial-{id}"));
        std::fs::create_dir(&directory).map_err(|_| Error::new("EXPORT_IO"))?;
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))
            .map_err(|_| Error::new("EXPORT_IO"))?;
        std::fs::create_dir(directory.join("originals")).map_err(|_| Error::new("EXPORT_IO"))?;
        std::fs::set_permissions(
            directory.join("originals"),
            std::fs::Permissions::from_mode(0o700),
        )
        .map_err(|_| Error::new("EXPORT_IO"))?;
        Ok(Self {
            directory,
            scope,
            target: target.to_path_buf(),
            file: None,
        })
    }
    pub fn publish(
        self,
        manifest: &serde_json::Value,
        cancel: &dyn Fn() -> bool,
        release: &mut ReleaseGate<'_>,
    ) -> Result<()> {
        if self.file.is_some() {
            return Err(Error::new("EXPORT_INCOMPLETE"));
        }
        for entry in manifest["files"]
            .as_array()
            .ok_or_else(|| Error::new("INVALID_MANIFEST"))?
        {
            let name = entry["path"]
                .as_str()
                .ok_or_else(|| Error::new("INVALID_MANIFEST"))?;
            let mut f =
                File::open(self.directory.join(name)).map_err(|_| Error::new("EXPORT_IO"))?;
            let (hash, length) =
                ptds_app::canonical::reader_hash(&mut f, ptds_app::export::MAX_PACKAGE, cancel)?;
            let length_text = length.to_string();
            if entry["sha256"] != hash || entry["bytes"].as_str() != Some(length_text.as_str()) {
                return Err(Error::new("EXPORT_INTEGRITY_ERROR"));
            }
        }
        File::open(self.directory.join("originals"))
            .and_then(|f| f.sync_all())
            .map_err(|_| Error::new("EXPORT_IO"))?;
        File::open(&self.directory)
            .and_then(|f| f.sync_all())
            .map_err(|_| Error::new("EXPORT_IO"))?;
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        self.scope.directory(&self.directory, false)?;
        self.scope.directory(&self.target, true)?;
        release(&mut || rename_exclusive(&self.directory, &self.target))?;
        File::open(
            self.target
                .parent()
                .ok_or_else(|| Error::new("EXPORT_IO"))?,
        )
        .and_then(|f| f.sync_all())
        .map_err(|_| Error::new("DELIVERY_UNKNOWN"))?;
        Ok(())
    }
}
#[cfg(feature = "storage")]
impl ptds_app::ports::PackageSink for Staging {
    fn start(&mut self, relative: &str) -> Result<()> {
        use std::os::unix::fs::OpenOptionsExt;
        if self.file.is_some() {
            return Err(Error::new("EXPORT_INCOMPLETE"));
        }
        let p = Path::new(relative);
        if p.is_absolute()
            || p.components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        self.file = Some(
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(self.directory.join(p))
                .map_err(|_| Error::new("EXPORT_IO"))?,
        );
        Ok(())
    }
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        use std::io::Write;
        self.file
            .as_mut()
            .ok_or_else(|| Error::new("EXPORT_INCOMPLETE"))?
            .write_all(bytes)
            .map_err(|_| Error::new("EXPORT_IO"))
    }
    fn finish(&mut self) -> Result<()> {
        use std::io::Write;
        let mut f = self
            .file
            .take()
            .ok_or_else(|| Error::new("EXPORT_INCOMPLETE"))?;
        f.flush()
            .and_then(|_| f.sync_all())
            .map_err(|_| Error::new("EXPORT_IO"))
    }
}
/// Publish an entire directory atomically, including when another process has
/// created an empty destination since staging began.
#[cfg(all(feature = "storage", any(target_os = "macos", target_os = "linux")))]
fn rename_exclusive(from: &Path, to: &Path) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};

    let from = CString::new(from.as_os_str().as_bytes()).map_err(|_| Error::new("PATH_NOT_ADMITTED"))?;
    let to = CString::new(to.as_os_str().as_bytes()).map_err(|_| Error::new("PATH_NOT_ADMITTED"))?;

    // SAFETY: both NUL-terminated path buffers remain live for the host call.
    #[cfg(target_os = "macos")]
    let result = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD, from.as_ptr(),
            libc::AT_FDCWD, to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 { Ok(()) } else { Err(Error::new("PUBLISH_FAILED")) }
}

#[cfg(all(feature = "storage", not(any(target_os = "macos", target_os = "linux"))))]
fn rename_exclusive(_: &Path, _: &Path) -> Result<()> {
    Err(Error::new("PUBLISH_FAILED"))
}
#[cfg(all(test, feature = "storage"))]
mod tests {
    use super::*;
    use ptds_app::ports::PackageSink;

    struct TestDirectory(std::path::PathBuf);

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn export_fixture() -> (TestDirectory, ptds_sqlite::HostStorageScope) {
        use std::os::unix::fs::DirBuilderExt;

        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).unwrap();
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("ptds-export-{:032x}", u128::from_ne_bytes(nonce)));
        std::fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let fixture = TestDirectory(root);
        for directory in ["exports", "fixtures"] {
            std::fs::create_dir(fixture.0.join(directory)).unwrap();
        }
        let scope = ptds_sqlite::HostStorageScope::connect_synthetic(&fixture.0).unwrap();
        (fixture, scope)
    }

    #[test]
    fn final_target_collision_never_overwrites_even_empty_directory() {
        let (_fixture, scope) = export_fixture();
        let id = format!("{:032x}", std::process::id());
        let target = scope.root().join("exports").join(format!(
            "collision-{}",
            ptds_app::time_profile::utc_now().replace(':', "-")
        ));
        let mut sink = Staging::new(scope.clone(), &target, &id).unwrap();
        sink.start("data.json").unwrap();
        sink.write(b"{}").unwrap();
        sink.finish().unwrap();
        std::fs::create_dir(&target).unwrap();
        let before = std::fs::metadata(&target).unwrap().ino();
        let m = serde_json::json!({"files":[{"path":"data.json","bytes":"2","sha256":ptds_app::canonical::sha256(b"{}")} ]});
        assert_eq!(
            sink.publish(&m, &|| false, &mut |rename| rename())
                .unwrap_err()
                .code,
            "PUBLISH_FAILED"
        );
        assert_eq!(std::fs::metadata(&target).unwrap().ino(), before);
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
    }
    #[test]
    fn no_follow_and_exact_input_snapshot() {
        let (_fixture, scope) = export_fixture();
        let root = scope.root().join("fixtures");
        let source = root.join(format!("input-{}", std::process::id()));
        let path = root.join(format!("link-{}", std::process::id()));
        std::fs::write(&source, b"synthetic").unwrap();
        std::os::unix::fs::symlink(&source, &path).unwrap();
        assert_eq!(
            read_scoped(&scope, &path, MAX_BYTES, &|| false).unwrap_err().code,
            "PATH_NOT_ADMITTED"
        );
        assert_eq!(read_scoped(&scope, &source, MAX_BYTES, &|| true).unwrap_err().code, "CANCELLED");
        assert_eq!(read_scoped(&scope, &source, MAX_BYTES, &|| false).unwrap(), b"synthetic");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn accepted_revoke_and_physical_publish_have_deterministic_order() {
        use crate::terminal::Control;
        use std::sync::atomic::Ordering;
        let (_fixture, scope) = export_fixture();
        for first in [true, false] {
            let c = Control::new();
            let id = format!(
                "{:032x}",
                u64::from(std::process::id()) * 10 + u64::from(first) + 1
            );
            let target = scope.target("exports", &format!("release-{id}")).unwrap();
            let mut sink = Staging::new(scope.clone(), &target, &id).unwrap();
            sink.start("data.json").unwrap();
            sink.write(b"{}").unwrap();
            sink.finish().unwrap();
            let m = serde_json::json!({"files":[{"path":"data.json","bytes":"2","sha256":ptds_app::canonical::sha256(b"{}")} ]});
            sink.start("manifest.json").unwrap();
            sink.write(&ptds_app::canonical::bytes(&m).unwrap())
                .unwrap();
            sink.finish().unwrap();
            if first {
                let _gate = c.release_gate.lock().unwrap();
                c.revoked.store(true, Ordering::SeqCst);
            }
            let result = sink.publish(&m, &|| false, &mut |rename| c.release(0, rename));
            if first {
                assert_eq!(result.unwrap_err().code, "CANCELLED");
                assert!(!target.exists());
            } else {
                result.unwrap();
                {
                    let _gate = c.release_gate.lock().unwrap();
                    c.revoked.store(true, Ordering::SeqCst);
                }
                assert!(target.join("data.json").is_file());
                assert_eq!(c.release(0, || Ok(())).unwrap_err().code, "CANCELLED");
            }
        }
    }
}

/// A bounded NDJSON transport; each newline is retained as part of the original JSON bytes.
/// At most 512 bytes per event and 10 MiB per replay input; no device metadata is added.
#[cfg(feature = "storage")]
pub(crate) struct EventInput {
    reader: std::io::BufReader<File>,
    path: std::path::PathBuf,
    before: Metadata,
    total: usize,
}
#[cfg(feature = "storage")]
impl EventInput {
    pub fn open(path: &Path) -> Result<Self> {
        let scope = ptds_sqlite::HostStorageScope::launch(path)?;
        scope.category(path, "fixtures", true)?;
        scope.file(path)?;
        let before = std::fs::symlink_metadata(path).map_err(|_| Error::new("INPUT_IO"))?;
        if !before.is_file() || before.len() > 10 * 1024 * 1024 {
            return Err(Error::new("LIMIT_EXCEEDED"));
        }
        let f = File::open(path).map_err(|_| Error::new("INPUT_IO"))?;
        if !identity(&before, &f.metadata().map_err(|_| Error::new("INPUT_IO"))?) {
            return Err(Error::new("SOURCE_CHANGED"));
        }
        Ok(Self {
            reader: std::io::BufReader::with_capacity(4096, f),
            path: path.into(),
            before,
            total: 0,
        })
    }
    pub fn next(&mut self, cancel: &dyn Fn() -> bool) -> Result<Option<Vec<u8>>> {
        let mut raw = Vec::new();
        let mut b = [0u8; 1];
        loop {
            if cancel() {
                return Err(Error::new("CANCELLED"));
            }
            let n = self
                .reader
                .read(&mut b)
                .map_err(|_| Error::new("INPUT_IO"))?;
            if n == 0 {
                break;
            }
            self.total += 1;
            if raw.len() == 512 || self.total > 10 * 1024 * 1024 {
                return Err(Error::new("EVENT_LIMIT"));
            }
            raw.push(b[0]);
            if b[0] == b'\n' {
                break;
            }
        }
        if raw.is_empty() {
            Ok(None)
        } else {
            Ok(Some(raw))
        }
    }
    pub fn finish(&self) -> Result<()> {
        let after = self
            .reader
            .get_ref()
            .metadata()
            .map_err(|_| Error::new("INPUT_IO"))?;
        let current =
            std::fs::symlink_metadata(&self.path).map_err(|_| Error::new("SOURCE_CHANGED"))?;
        if !identity(&self.before, &after)
            || !identity(&self.before, &current)
            || current.file_type().is_symlink()
        {
            return Err(Error::new("SOURCE_CHANGED_PARTIAL_COMMITS_PRESERVED"));
        }
        Ok(())
    }
}
