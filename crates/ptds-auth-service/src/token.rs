//! Standard AWS-LC AES-GCM envelope. The key is supplied by the service owner.
use aws_lc_rs::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use ptds_app::{Error, Result};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;
pub struct Journal {
    root: PathBuf,
    key: LessSafeKey,
    _lease: File,
}
impl Journal {
    pub fn open(root: &Path, key: &[u8]) -> Result<Self> {
        if !root.is_absolute()
            || root
                .canonicalize()
                .map_err(|_| Error::new("SERVICE_STORAGE"))?
                != root
        {
            return Err(Error::new("SERVICE_PATH"));
        }
        for name in ["owner.lock", "attempts.aead"] {
            let p = root.join(name);
            match std::fs::symlink_metadata(p) {
                Ok(m) => {
                    if !m.is_file() || m.file_type().is_symlink() {
                        return Err(Error::new("SERVICE_PATH"));
                    }
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::MetadataExt;
                        if m.nlink() != 1 {
                            return Err(Error::new("SERVICE_PATH"));
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(_) => return Err(Error::new("SERVICE_PATH")),
            }
        }
        let lease = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("owner.lock"))
            .map_err(|_| Error::new("SERVICE_STORAGE"))?;
        lease.try_lock().map_err(|_| Error::new("SERVICE_BUSY"))?;
        let key = LessSafeKey::new(
            UnboundKey::new(&AES_256_GCM, key).map_err(|_| Error::new("SERVICE_KEY"))?,
        );
        Ok(Self {
            root: root.into(),
            key,
            _lease: lease,
        })
    }
    pub fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let path = self.root.join("attempts.aead");
        if !path.exists() {
            return Ok(None);
        }
        if std::fs::symlink_metadata(&path)
            .map_err(|_| Error::new("SERVICE_STORAGE"))?
            .file_type()
            .is_symlink()
        {
            return Err(Error::new("SERVICE_PATH"));
        }
        let mut b = Zeroizing::new(Vec::new());
        File::open(path)
            .map_err(|_| Error::new("SERVICE_STORAGE"))?
            .take(16 * 1024 * 1024 + 1)
            .read_to_end(&mut b)
            .map_err(|_| Error::new("SERVICE_STORAGE"))?;
        if b.len() < 28 || b.len() > 16 * 1024 * 1024 {
            return Err(Error::new("SERVICE_INTEGRITY"));
        }
        let nonce = Nonce::try_assume_unique_for_key(&b[..12])
            .map_err(|_| Error::new("SERVICE_INTEGRITY"))?;
        let plain = self
            .key
            .open_in_place(nonce, Aad::from(b"PTDS-AUTH-JOURNAL/1"), &mut b[12..])
            .map_err(|_| Error::new("SERVICE_INTEGRITY"))?;
        Ok(Some(Zeroizing::new(plain.to_vec())))
    }
    pub fn save<T: serde::Serialize>(&self, state: &T) -> Result<()> {
        let mut b =
            Zeroizing::new(serde_json::to_vec(state).map_err(|_| Error::new("SERVICE_FORMAT"))?);
        if b.len() > 16 * 1024 * 1024 - 28 {
            return Err(Error::new("SERVICE_CAPACITY"));
        }
        let mut nonce = [0; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| Error::new("RANDOM_UNAVAILABLE"))?;
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(b"PTDS-AUTH-JOURNAL/1"),
                &mut *b,
            )
            .map_err(|_| Error::new("SERVICE_ENCRYPTION"))?;
        let tmp = self.root.join(format!(
            ".pending-{}",
            ptds_app::connect_contract::hex(&nonce)
        ));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut f = options
            .open(&tmp)
            .map_err(|_| Error::new("SERVICE_STORAGE"))?;
        f.write_all(&nonce)
            .and_then(|_| f.write_all(&b))
            .and_then(|_| f.sync_all())
            .map_err(|_| Error::new("SERVICE_STORAGE"))?;
        drop(f);
        std::fs::rename(&tmp, self.root.join("attempts.aead"))
            .map_err(|_| Error::new("SERVICE_STORAGE_UNKNOWN"))?;
        #[cfg(unix)]
        File::open(&self.root)
            .and_then(|f| f.sync_all())
            .map_err(|_| Error::new("SERVICE_STORAGE_UNKNOWN"))?;
        Ok(())
    }
}
