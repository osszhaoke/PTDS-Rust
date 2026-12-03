//! Trusted launch capability. Ordinary commands cannot widen this scope.
use ptds_app::{Error, Result};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
};
const SYNTHETIC_ROOT: &str = "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-Synthetic-Run-01";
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
    production: bool,
    connect: bool,
    runtime: Option<ptds_app::connect_contract::RuntimeAdmission>,
}
impl HostStorageScope {
    pub fn synthetic(slice: SyntheticSlice) -> Result<Self> {
        let part = match slice {
            SyntheticSlice::A => "A",
            SyntheticSlice::B0 => "B0",
            SyntheticSlice::B1 => "B1",
            SyntheticSlice::C => "C",
            SyntheticSlice::Oura => "Oura",
        };
        if part != "Oura" {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        let root = PathBuf::from(SYNTHETIC_ROOT);
        let result = Self {
            root,
            production: false,
            connect: false,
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
        let base = Path::new("/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01");
        if root.parent() != Some(base)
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
            production: false,
            connect: false,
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
            production: true,
            connect: false,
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
            production: false,
            connect: true,
            runtime: None,
        };
        result.directory(root, false)?;
        Ok(result)
    }
    /// Private host-selected directory; current signed runtime grants new operations separately.
    pub fn connect_production(root: &Path) -> Result<Self> {
        let result = Self {
            root: root.to_owned(),
            production: true,
            connect: true,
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
        if !self.connect {
            return Err(Error::new("CONNECT_SCOPE_REQUIRED"));
        }
        admission.current(ptds_app::connect_contract::unix(clock)?)?;
        if self.production != admission.is_production() {
            return Err(Error::new("RUNTIME_ENVIRONMENT_MISMATCH"));
        }
        self.runtime = Some(admission.clone());
        Ok(self)
    }
    pub fn is_connect(&self) -> bool {
        self.connect
    }
    pub fn validate_profile_creation(
        &self,
        profile: &ptds_app::provider_admission::AssetProfile,
        clock: &dyn ptds_app::ports::Clock,
    ) -> Result<()> {
        if profile.connect.is_some() || self.connect {
            let a = self
                .runtime
                .as_ref()
                .ok_or_else(|| Error::new("RUNTIME_ADMISSION_REQUIRED"))?;
            a.current(ptds_app::connect_contract::unix(clock)?)?;
            if !self.connect || profile != &a.profile() {
                return Err(Error::new("RUNTIME_PROFILE_MISMATCH"));
            }
        }
        Ok(())
    }
    pub fn is_production(&self) -> bool {
        self.production
    }
    pub fn is_o3(&self) -> bool {
        self.production
            || self.connect
            || self.root.parent()
                == Some(Path::new(
                    "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01",
                ))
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
