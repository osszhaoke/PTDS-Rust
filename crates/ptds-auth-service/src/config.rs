use ptds_app::{Error, Result};
use serde::{Deserialize, Serialize};
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub format: String,
    pub listen: String,
    pub origin: String,
    pub vendor_origin: String,
    pub app_id: String,
    pub app_version: String,
    #[serde(default)]
    pub oura_client_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub whoop_client_id: String,
    pub oura_client_secret: String,
    pub whoop_client_secret: String,
}
impl Config {
    pub fn whoop_standing(&self) -> bool {
        self.format == "PTDS-AUTH-PRODUCTION/4-WHOOP-STANDING"
            || self.format == "PTDS-AUTH-SYNTHETIC/2-WHOOP-STANDING"
    }
    pub fn whoop_service(&self) -> bool {
        self.format == "PTDS-AUTH-PRODUCTION/3-WHOOP-SLEEP" || self.whoop_standing()
    }
    pub fn production(&self) -> bool {
        self.format == "PTDS-AUTH-PRODUCTION/2" || (self.whoop_service() && self.format != "PTDS-AUTH-SYNTHETIC/2-WHOOP-STANDING")
    }
    pub fn validate(&self) -> Result<()> {
        if self.production() {
            let (origin, id, secret, other_id, other_secret) = if self.whoop_service() {
                ("https://api.prod.whoop.com", &self.whoop_client_id, &self.whoop_client_secret,
                    &self.oura_client_id, &self.oura_client_secret)
            } else {
                ("https://api.ouraring.com", &self.oura_client_id, &self.oura_client_secret,
                    &self.whoop_client_id, &self.whoop_client_secret)
            };
            if cfg!(feature = "synthetic")
                || self.app_version != "2"
                || !ptds_app::connect_contract::production_service_origin(&self.origin)
                || self.vendor_origin != origin
                || self
                    .listen
                    .strip_prefix("127.0.0.1:")
                    .and_then(|p| p.parse::<u16>().ok())
                    .is_none_or(|p| p <= 1024)
                || (self.whoop_service() && self.app_id!=if self.whoop_standing() {ptds_app::connect_contract::WHOOP_STANDING_APP} else {"ptds.connect.whoop.sleep"})
                || self.app_id.is_empty()
                || self.app_id.len() > 128
                || id.is_empty() || id.len() > 128 || id.starts_with("SYNTHETIC-")
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                || !self.credential(secret) || !other_id.is_empty() || !other_secret.is_empty()
            {
                return Err(Error::new("SERVICE_NOT_ADMITTED"));
            }
            return Ok(());
        }
        if !cfg!(feature = "synthetic")
            || !matches!(self.format.as_str(), "PTDS-AUTH-SYNTHETIC/1" | "PTDS-AUTH-SYNTHETIC/2-WHOOP-STANDING")
            || self.app_id != "ptds.connect.synthetic"
            || self.app_version != "1"
            || self.origin != format!("http://{}", self.listen)
            || self.origin == self.vendor_origin
            || (self.whoop_standing() && (self.whoop_client_id!="SYNTHETIC-WHOOP" || !self.oura_client_id.is_empty() || !self.oura_client_secret.is_empty()))
            || (!self.whoop_standing() && !self.oura_client_secret.starts_with("SYNTHETIC-"))
            || !self.whoop_client_secret.starts_with("SYNTHETIC-")
        {
            return Err(Error::new("SERVICE_NOT_ADMITTED"));
        }
        for u in [&self.origin, &self.vendor_origin] {
            let p = u
                .strip_prefix("http://127.0.0.1:")
                .and_then(|p| p.parse::<u16>().ok())
                .filter(|n| *n > 1024);
            if p.is_none() {
                return Err(Error::new("SERVICE_NOT_ADMITTED"));
            }
        }
        Ok(())
    }
    pub fn client(&self, provider: &str) -> Result<(&str, &str, &str)> {
        if self.whoop_service() {
            return if provider == "WHOOP" {
                Ok((&self.whoop_client_id, &self.whoop_client_secret, if self.whoop_standing() {ptds_app::connect_contract::WHOOP_STANDING_SCOPE} else {"offline read:sleep"}))
            } else { Err(Error::new("PROVIDER_NOT_AVAILABLE")) };
        }
        if self.production() {
            return if provider == "OURA" {
                Ok((&self.oura_client_id, &self.oura_client_secret, "daily"))
            } else {
                Err(Error::new("PROVIDER_NOT_AVAILABLE"))
            };
        }
        match provider {
            "OURA" => Ok(("SYNTHETIC-OURA", &self.oura_client_secret, "daily")),
            "WHOOP" => Ok((
                "SYNTHETIC-WHOOP",
                &self.whoop_client_secret,
                "offline read:sleep",
            )),
            _ => Err(Error::new("PROVIDER_NOT_AVAILABLE")),
        }
    }
    pub fn scope_matches(&self, provider: &str, scope: &str) -> Result<bool> {
        let expected = self.client(provider)?.2;
        if !self.whoop_service() { return Ok(scope == expected); }
        let mut received: Vec<_> = scope.split(' ').collect();
        received.sort_unstable();
        Ok(received.into_iter().eq(expected.split(' ')))
    }
    pub fn credential(&self, value: &str) -> bool {
        !value.is_empty()
            && value.len() <= 4096
            && !value.chars().any(char::is_control)
            && if self.production() {
                !value.starts_with("SYNTHETIC-")
            } else {
                value.starts_with("SYNTHETIC-")
            }
    }
    pub fn authorize_endpoint(&self, provider: &str) -> Result<String> {
        self.client(provider)?;
        Ok(if self.production() {
            ptds_app::connect_contract::oauth_endpoints(provider)?.0.into()
        } else {
            format!("{}/oauth/{provider}/authorize", self.vendor_origin)
        })
    }
    pub fn token_endpoint(&self, provider: &str) -> Result<String> {
        self.client(provider)?;
        Ok(if self.production() {
            ptds_app::connect_contract::oauth_endpoints(provider)?.1.into()
        } else {
            format!("{}/oauth/{provider}/token", self.vendor_origin)
        })
    }
    pub fn redirect(&self, p: &str) -> Result<String> {
        self.client(p)?;
        Ok(format!("{}/callback/{p}", self.origin))
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.oura_client_secret.zeroize();
        self.whoop_client_secret.zeroize();
    }
}

/// Secure administrator input: no links, bounded regular file, current effective uid.
/// Same-user trusted filesystem, not protection against malicious concurrent replacement.
#[cfg(unix)]
pub fn protected_input(path: &std::path::Path) -> Result<std::fs::File> {
    use std::os::unix::fs::MetadataExt;
    unsafe extern "C" {
        fn geteuid() -> u32;
    }
    // POSIX query only; no input pointers or ownership changes.
    let uid = unsafe { geteuid() };
    let m = std::fs::symlink_metadata(path).map_err(|_| Error::new("ADMIN_INPUT_UNAVAILABLE"))?;
    if !path.is_absolute()
        || path
            .canonicalize()
            .map_err(|_| Error::new("ADMIN_INPUT_UNAVAILABLE"))?
            != path
        || !m.is_file()
        || m.file_type().is_symlink()
        || m.nlink() != 1
        || m.mode() & 0o077 != 0
        || m.uid() != uid
    {
        return Err(Error::new("ADMIN_INPUT_PROTECTION"));
    }
    let file = std::fs::File::open(path).map_err(|_| Error::new("ADMIN_INPUT_UNAVAILABLE"))?;
    let opened = file
        .metadata()
        .map_err(|_| Error::new("ADMIN_INPUT_UNAVAILABLE"))?;
    if opened.dev() != m.dev()
        || opened.ino() != m.ino()
        || opened.uid() != uid
        || opened.mode() & 0o077 != 0
        || opened.nlink() != 1
    {
        return Err(Error::new("ADMIN_INPUT_CHANGED"));
    }
    Ok(file)
}
