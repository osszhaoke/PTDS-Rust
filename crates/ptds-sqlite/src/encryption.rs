//! Admitted SQLCipher backend. Key material never enters SQL text, Debug or exports.
use ptds_app::{Error, Result};
use rusqlite::Connection;
use zeroize::Zeroizing;

pub struct DataKey(Zeroizing<Vec<u8>>);
impl DataKey {
    /// The host obtains random bytes from the OS and retains them in its vault.
    pub fn local(bytes: Vec<u8>) -> Result<Self> {
        let bytes = Zeroizing::new(bytes);
        if bytes.len() != 32 {
            return Err(Error::new("KEY_REQUIRED"));
        }
        Ok(Self(bytes))
    }
    /// Explicit portable recovery secret; never automatically saved/exported.
    /// Length is a minimum input guard, not a claim about human-secret entropy.
    pub fn recovery_phrase(bytes: Vec<u8>) -> Result<Self> {
        let bytes = Zeroizing::new(bytes);
        if !(24..=1024).contains(&bytes.len()) || bytes.iter().all(u8::is_ascii_whitespace) {
            return Err(Error::new("RECOVERY_SECRET_TOO_SHORT"));
        }
        Ok(Self(bytes))
    }
    pub(crate) fn apply(&self, conn: &Connection) -> Result<()> {
        conn.key(None::<&str>, self.0.as_slice(), false)
            .map_err(|_| Error::new("ENCRYPTION_KEY_REJECTED"))?;
        conn.execute_batch("PRAGMA cipher_compatibility=4; PRAGMA cipher_memory_security=ON; PRAGMA temp_store=MEMORY; PRAGMA cipher_log_level=NONE;")
            .map_err(|_|Error::new("ENCRYPTION_CONFIGURATION"))?;
        let version: String = conn
            .pragma_query_value(None, "cipher_version", |r| r.get(0))
            .map_err(|_| Error::new("ENCRYPTION_NOT_AVAILABLE"))?;
        if !version.starts_with("4.20.0") || rusqlite::version_number() != 3_054_001 {
            return Err(Error::new("ENCRYPTION_NOT_ADMITTED"));
        }
        let kdf: String = conn
            .pragma_query_value(None, "kdf_iter", |r| r.get(0))
            .map_err(|_| Error::new("CIPHER_KDF_CONFIGURATION"))?;
        let hmac: String = conn
            .pragma_query_value(None, "cipher_use_hmac", |r| r.get(0))
            .map_err(|_| Error::new("CIPHER_HMAC_CONFIGURATION"))?;
        let temp: i64 = conn
            .pragma_query_value(None, "temp_store", |r| r.get(0))
            .map_err(crate::db)?;
        if kdf != "256000" || hmac != "1" || temp != 2 {
            return Err(Error::new("ENCRYPTION_CONFIGURATION"));
        }
        Ok(())
    }
}
impl std::fmt::Debug for DataKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DataKey([REDACTED])")
    }
}
pub(crate) fn envelope(conn: &Connection) -> Result<()> {
    let mut q = conn
        .prepare("PRAGMA cipher_integrity_check")
        .map_err(crate::db)?;
    if q.exists([]).map_err(crate::db)? {
        return Err(Error::new("ENCRYPTED_INTEGRITY_ERROR"));
    }
    Ok(())
}
