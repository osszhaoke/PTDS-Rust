//! The terminal adapter never accepts secrets through argv or environment.
use crate::oura_credentials::Secret;
use ptds_app::{Error, Result};
use std::io::IsTerminal;
pub trait SecretInput {
    fn read_secret(&mut self) -> Result<Secret>;
}
pub struct TerminalSecretInput;
impl SecretInput for TerminalSecretInput {
    fn read_secret(&mut self) -> Result<Secret> {
        if !std::io::stdin().is_terminal() {
            return Err(Error::new("SECURE_TTY_REQUIRED"));
        }
        eprintln!("请在此输入（不回显），回车提交：");
        let text = zeroize::Zeroizing::new(
            rpassword::read_password().map_err(|_| Error::new("SECURE_INPUT_UNAVAILABLE"))?,
        );
        Secret::new(text.as_bytes().to_vec())
    }
}

/// Independent backup recovery secret; the caller displays the non-secret prompt.
/// No Vault fallback and no automatic retention of the entered recovery material.
pub fn recovery_key(input: &mut dyn SecretInput) -> Result<ptds_sqlite::encryption::DataKey> {
    let first = input.read_secret()?;
    let second = input.read_secret()?;
    if first.0 != second.0 {
        return Err(Error::new("RECOVERY_SECRET_MISMATCH"));
    }
    ptds_sqlite::encryption::DataKey::recovery_phrase(first.0.to_vec())
}
