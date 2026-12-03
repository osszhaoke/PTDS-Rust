//! Trusted launch capability. Ordinary commands cannot widen this scope.
use ptds_app::{Error, Result};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
};
const OURA_FIXTURE: &str = "PTDS-Rust-R02-Oura-Synthetic-Run-01";
const O3_FIXTURE: &str = "PTDS-Rust-R02-Oura-O3-Synthetic-Run-01";

/// The engineering build fixes the parent. Commands and process environment
/// can select no other parent after the binary has been built.
fn fixture_root(name: &str) -> Result<PathBuf> {
    let parent = option_env!("PTDS_R02_SYNTHETIC_PARENT")
        .map(Path::new)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?;
    Ok(parent.join(name))
}

#[derive(Clone, Copy)]
enum ScopeKind {
    Oura,
    O3,
    Personal,
    ConnectSynthetic,
    ConnectProduction,
}
#[derive(Clone, Copy)]
pub enum SyntheticSlice {
    A,
    B0,
    B1,
    C,
    Oura,
}
#[derive(Clone)]
pub struct HostStorageScope {
    root: PathBuf,
    kind: ScopeKind,
    runtime: Option<ptds_app::connect_contract::RuntimeAdmission>,
}
impl HostStorageScope {
    pub fn synthetic(slice: SyntheticSlice) -> Result<Self> {
        if !matches!(slice, SyntheticSlice::Oura) {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        let result = Self {
            root: fixture_root(OURA_FIXTURE)?,
            kind: ScopeKind::Oura,
            runtime: None,
        };
        result.directory(result.root(), false)?;
        Ok(result)
    }
    /// Called only by the trusted process launcher, before accepting commands.
    pub fn launch(path: &Path) -> Result<Self> {
        let scope = Self::synthetic(SyntheticSlice::Oura)?;
        if path.starts_with(scope.root()) {
            return Ok(scope);
        }
        Err(Error::new("PATH_NOT_ADMITTED"))
    }
    /// The launcher chooses one preallocated task-owned child of the new O3 root.
    /// Commands cannot use this to widen an existing scope.
    pub fn o3_synthetic(root: &Path) -> Result<Self> {
        let base = fixture_root(O3_FIXTURE)?;
        if root.parent() != Some(base.as_path())
            || root.file_name().and_then(|s| s.to_str()).is_none_or(|s| {
                s.is_empty()
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            })
        {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        let result = Self {
            root: root.to_owned(),
            kind: ScopeKind::O3,
            runtime: None,
        };
        result.directory(root, false)?;
        Ok(result)
    }
    /// Host resolves the user's private directory. This is path authority only,
    /// not permission for provider access or creation. No test-root substitution.
    pub fn personal(home: &Path) -> Result<Self> {
        if !home.is_absolute()
            || home
                .canonicalize()
                .map_err(|_| Error::new("PATH_NOT_ADMITTED"))?
                != home
        {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        let root = home.join("Library/Application Support/PTDS/Oura");
        let result = Self {
            root,
            kind: ScopeKind::Personal,
            runtime: None,
        };
        result.directory(result.root(), false)?;
        Ok(result)
    }
    /// Trusted native launcher chooses this root before receiving user commands.
    /// Does not authorize creation or provider access; historical access needs no
    /// live release. No developer-directory or username dependency.
    pub fn connect_synthetic(root: &Path) -> Result<Self> {
        let result = Self {
            root: root.to_owned(),
            kind: ScopeKind::ConnectSynthetic,
            runtime: None,
        };
        result.directory(root, false)?;
        Ok(result)
    }
    /// Private host-selected directory; current signed runtime grants new operations separately.
    pub fn connect_production(root: &Path) -> Result<Self> {
        let result = Self {
            root: root.to_owned(),
            kind: ScopeKind::ConnectProduction,
            runtime: None,
        };
        result.directory(root, false)?;
        Ok(result)
    }
    pub fn with_runtime(
        mut self,
        admission: &ptds_app::connect_contract::RuntimeAdmission,
        clock: &dyn ptds_app::ports::Clock,
    ) -> Result<Self> {
        if !self.is_connect() {
            return Err(Error::new("CONNECT_SCOPE_REQUIRED"));
        }
        admission.current(ptds_app::connect_contract::unix(clock)?)?;
        if self.is_production() != admission.is_production() {
            return Err(Error::new("RUNTIME_ENVIRONMENT_MISMATCH"));
        }
        self.runtime = Some(admission.clone());
        Ok(self)
    }
    pub fn is_connect(&self) -> bool {
        matches!(
            self.kind,
            ScopeKind::ConnectSynthetic | ScopeKind::ConnectProduction
        )
    }
    pub fn validate_profile_creation(
        &self,
        profile: &ptds_app::provider_admission::AssetProfile,
        clock: &dyn ptds_app::ports::Clock,
    ) -> Result<()> {
        if profile.connect.is_some() || self.is_connect() {
            let a = self
                .runtime
                .as_ref()
                .ok_or_else(|| Error::new("RUNTIME_ADMISSION_REQUIRED"))?;
            a.current(ptds_app::connect_contract::unix(clock)?)?;
            if !self.is_connect() || profile != &a.profile() {
                return Err(Error::new("RUNTIME_PROFILE_MISMATCH"));
            }
        }
        Ok(())
    }
    pub fn is_production(&self) -> bool {
        matches!(self.kind, ScopeKind::Personal | ScopeKind::ConnectProduction)
    }
    pub fn is_o3(&self) -> bool {
        !matches!(self.kind, ScopeKind::Oura)
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn directory(&self, path: &Path, parent_only: bool) -> Result<PathBuf> {
        if !path.is_absolute()
            || !path.starts_with(&self.root)
            || path
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        let check = if parent_only {
            path.parent()
                .ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?
        } else {
            path
        };
        if fs::canonicalize(check).map_err(|_| Error::new("STORAGE_IO"))? != check
            || !fs::symlink_metadata(check)
                .map_err(|_| Error::new("STORAGE_IO"))?
                .is_dir()
        {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        Ok(path.to_owned())
    }
    pub fn file(&self, path: &Path) -> Result<()> {
        self.directory(path, true)?;
        let m = fs::symlink_metadata(path).map_err(|_| Error::new("STORAGE_IO"))?;
        if !m.is_file() || m.file_type().is_symlink() || m.nlink() != 1 {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        Ok(())
    }
    pub fn category(&self, path: &Path, kind: &str, parent_only: bool) -> Result<()> {
        if !["spaces", "backups", "exports", "fixtures"].contains(&kind)
            || path.parent() != Some(self.root.join(kind).as_path())
        {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        self.directory(path, parent_only)?;
        Ok(())
    }
    pub fn target(&self, kind: &str, label: &str) -> Result<PathBuf> {
        if label.is_empty()
            || label.len() > 64
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        {
            return Err(Error::new("INVALID_TARGET_NAME"));
        }
        let p = self.root.join(kind).join(label);
        self.category(&p, kind, true)?;
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_not_admitted(result: Result<HostStorageScope>) {
        assert_eq!(
            result.err().expect("scope was admitted").code,
            "PATH_NOT_ADMITTED"
        );
    }

    #[test]
    fn frozen_slices_have_no_storage_scope() {
        for slice in [
            SyntheticSlice::A,
            SyntheticSlice::B0,
            SyntheticSlice::B1,
            SyntheticSlice::C,
        ] {
            assert_not_admitted(HostStorageScope::synthetic(slice));
        }
    }

    #[test]
    fn only_the_compiled_fixture_parent_can_admit_oura_and_o3() {
        let requested = std::env::var_os("PTDS_O3_TEST_ROOT").map(PathBuf::from);
        let Some(parent) = option_env!("PTDS_R02_SYNTHETIC_PARENT") else {
            assert_not_admitted(HostStorageScope::synthetic(SyntheticSlice::Oura));
            assert_not_admitted(HostStorageScope::o3_synthetic(
                requested.as_deref().unwrap_or(Path::new("outside")),
            ));
            return;
        };
        let legacy_root = Path::new(parent).join(OURA_FIXTURE);
        let legacy = HostStorageScope::launch(&legacy_root).expect("preallocate the Oura fixture");
        assert_eq!(legacy.root(), legacy_root);
        assert!(!legacy.is_o3());
        let root = requested.expect("set PTDS_O3_TEST_ROOT to the preallocated O3 child");
        let o3 = HostStorageScope::o3_synthetic(&root).expect("preallocate the O3 fixture");
        assert_eq!(o3.root(), root);
        assert!(o3.is_o3() && !o3.is_production() && !o3.is_connect());
        assert_not_admitted(HostStorageScope::launch(&root));
        assert_not_admitted(HostStorageScope::o3_synthetic(&legacy_root.join("case")));
        assert_not_admitted(HostStorageScope::o3_synthetic(&root.join("nested")));
        assert_not_admitted(HostStorageScope::o3_synthetic(
            &root.with_file_name("invalid.name"),
        ));
    }
}
