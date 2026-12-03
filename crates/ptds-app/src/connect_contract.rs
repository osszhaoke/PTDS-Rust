//! Versioned host contracts. No terminal, platform vault, database or HTTP calls.
pub mod whoop_local;
pub mod oura_policy;
#[cfg(feature="file-engineering")]
pub mod rehearsal_access;
use crate::{Error, Result, canonical};
use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};

/// Public keys of the packaged, self-authored engineering fixtures. Neither
/// fixture key can be used as a production configuration trust root.
pub fn engineering_release_key(key: &str) -> bool {
    matches!(key,
        "363be23ecaed2cada6b2b6ea66656ed83af34fe6095e5a15815c44ffaa7494d0" |
        "4f3fc6a6dacff074b0a464d010a91f87b0df41dae2189dab597303b1d2d332cd" |
        "68c1589043412d2fedf0c16a0eafe7e0ba178c6e78b48b1c4a88dcea99af2147" |
        "bed7d2ab668da3efad613998f06f7abf7875f3a6b7677a9f3ce947d77d7760a6" |
        "cff86ba2ece775967e4d56ae8cd878e997775153803da6887517cee473d483de")
}

/// Official OAuth targets shared by the broker and the desktop origin check.
pub fn oauth_endpoints(provider: &str) -> Result<(&'static str, &'static str)> {
    match provider {
        "OURA" => Ok(("https://cloud.ouraring.com/oauth/authorize", "https://api.ouraring.com/oauth/token")),
        "WHOOP" => Ok(("https://api.prod.whoop.com/oauth/oauth2/auth", "https://api.prod.whoop.com/oauth/oauth2/token")),
        _ => Err(Error::new("PROVIDER_NOT_AVAILABLE")),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provider {
    pub id: String,
    pub status: String,
    pub scopes: Vec<String>,
    pub collections: Vec<String>,
    pub client_id: String,
    pub subject_strategy: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Application {
    pub app_id: String,
    pub version: String,
    pub providers: Vec<Provider>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub policy_id: String,
    pub version: String,
    pub rights_basis: String,
    pub foreground_only: bool,
    pub retention_deadline: Option<String>,
    pub export: bool,
    pub encrypted_backup: bool,
    pub isolated_restore: bool,
    /// Present only for release/3. Include the service identity in the policy
    /// persisted by Store. The digest identifies the operator's connection
    /// basis record; a signed declaration is not evidence of vendor consent.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present_connection_scope")]
    pub connection_scope: Option<ConnectionScope>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionScope {
    pub service_origin: String,
    pub basis_sha256: String,
}
fn present_connection_scope<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<ConnectionScope>, D::Error> {
    ConnectionScope::deserialize(d).map(Some)
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppPolicy {
    pub app: Application,
    pub policy: Policy,
}
pub const WHOOP_SLEEP_RELEASE: &str = "PTDS-CONNECT-RELEASE/7-WHOOP-BROKER-SLEEP-1";
pub const WHOOP_STANDING_RELEASE: &str = "PTDS-CONNECT-RELEASE/8-WHOOP-STANDING-1";
pub const WHOOP_STANDING_SCOPE: &str = "offline read:cycles read:sleep";
pub const WHOOP_STANDING_POLICY: &str = "ptds.whoop.standing.cycles-sleep";
pub const WHOOP_STANDING_APP: &str = "ptds.connect.whoop.standing";
pub const WHOOP_API_ORIGIN: &str = "https://api.prod.whoop.com";
pub const STANDING_RELEASE: &str = "PTDS-CONNECT-RELEASE/5-SYNTHETIC-STANDING-1";
pub const DUAL_STANDING_RELEASE: &str = "PTDS-CONNECT-RELEASE/6-SYNTHETIC-DUAL-1";
impl AppPolicy {
    pub fn dual_standing(&self) -> bool {
        self.policy.version == "6" && self.policy.policy_id == "ptds.synthetic.oura-standing.whoop-foreground-sleep"
    }
    pub fn whoop_broker_sleep(&self) -> bool {
        self.policy.version == "7" && self.policy.policy_id == "ptds.whoop.foreground.sleep"
    }
    pub fn whoop_standing(&self) -> bool {
        self.policy.version == "8" && self.policy.policy_id == WHOOP_STANDING_POLICY
    }
    pub fn whoop_broker(&self) -> bool {
        self.whoop_broker_sleep() || self.whoop_standing()
    }
    pub fn scoped_foreground_sleep(&self) -> bool {
        self.dual_standing() || self.whoop_broker_sleep()
    }
    pub fn provider_scoped_connections(&self) -> bool {
        self.policy.version == "4" || self.scoped_foreground_sleep() || self.whoop_standing()
    }
    pub fn standing(&self) -> bool {
        (self.policy.version == "5" && self.policy.policy_id == "ptds.synthetic.standing-oura") || self.dual_standing()
    }
    /// Structural history validation has no current-time dependency. Expired
    /// runtime configuration never makes past assets unreadable.
    pub fn validate(&self) -> Result<()> {
        if self.whoop_broker() {
            let standing = self.whoop_standing();
            let [provider] = self.app.providers.as_slice() else { return Err(Error::new("CONNECT_PROVIDER_INVALID")); };
            let scope=self.policy.connection_scope.as_ref().ok_or_else(||Error::new("CONNECTION_BASIS_REQUIRED"))?;
            let synthetic = standing && self.app.version == "1";
            let app = if synthetic { "ptds.connect.synthetic" } else if standing { WHOOP_STANDING_APP } else { "ptds.connect.whoop.sleep" };
            let scopes: &[&str] = if standing { &["offline", "read:cycles", "read:sleep"] } else { &["offline", "read:sleep"] };
            let collections: &[&str] = if standing { &["cycle", "sleep"] } else { &["sleep"] };
            if self.app.app_id != app || (!synthetic && self.app.version!="2") ||
                !(if synthetic { loopback_origin(&scope.service_origin) } else { production_service_origin(&scope.service_origin) }) || scope.basis_sha256!=self.policy.rights_basis ||
                scope.basis_sha256.len()!=64 || !scope.basis_sha256.bytes().all(|b| b.is_ascii_digit()||(b'a'..=b'f').contains(&b)) ||
                scope.basis_sha256.bytes().all(|b|b==b'0') || self.policy.foreground_only == standing || self.policy.retention_deadline.is_some() ||
                self.policy.export || self.policy.encrypted_backup || self.policy.isolated_restore ||
                provider.id!="WHOOP" || provider.status!=if synthetic {"SYNTHETIC_AVAILABLE"} else {"AVAILABLE"} || provider.scopes!=scopes ||
                provider.collections!=collections || provider.subject_strategy!="NEW_CONNECTION_ON_NEW_LOGIN" ||
                provider.client_id.is_empty() || provider.client_id.len()>128 || (synthetic && provider.client_id!="SYNTHETIC-WHOOP") || (!synthetic && provider.client_id.starts_with("SYNTHETIC-")) ||
                provider.client_id.starts_with("REQUIRES_") || !provider.client_id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)) {
                return Err(Error::new("CONNECT_POLICY_INVALID"));
            }
            return Ok(());
        }
        if self.connection_only() {
            return self.validate_connection_policy();
        }
        if self.policy.connection_scope.is_some() {
            return Err(Error::new("CONNECT_POLICY_INVALID"));
        }
        if self.app.version == "2" {
            return self.validate_production_policy();
        }
        if matches!(self.policy.version.as_str(), "5" | "6") {
            let provider = self.app.providers.iter().find(|p| p.id == "OURA").ok_or_else(|| Error::new("CONNECT_PROVIDER_INVALID"))?;
            if !self.standing() || self.app.app_id != "ptds.connect.synthetic" || self.app.version != "1"
                || self.policy.rights_basis != "SELF_AUTHORED_FIXTURES/1" || self.policy.foreground_only
                || self.policy.retention_deadline.is_some() || self.policy.export || self.policy.encrypted_backup
                || self.policy.isolated_restore || self.app.providers.len() != if self.dual_standing() { 2 } else { 1 }
                || provider.status != "SYNTHETIC_AVAILABLE" || provider.client_id != "SYNTHETIC-OURA"
                || provider.scopes != ["daily"] || provider.collections != ["daily_activity", "sleep"]
                || provider.subject_strategy != "NEW_CONNECTION_ON_NEW_LOGIN" {
                return Err(Error::new("CONNECT_POLICY_INVALID"));
            }
            if self.dual_standing() {
                let whoop = self.app.providers.iter().find(|p| p.id == "WHOOP").ok_or_else(|| Error::new("CONNECT_PROVIDER_INVALID"))?;
                if whoop.status != "SYNTHETIC_AVAILABLE" || whoop.client_id != "SYNTHETIC-WHOOP"
                    || whoop.collections != ["sleep"] || whoop.scopes != ["offline", "read:sleep"]
                    || whoop.subject_strategy != "VERIFIED_SYNTHETIC_SUBJECT" {
                    return Err(Error::new("CONNECT_PROVIDER_INVALID"));
                }
            }
            return Ok(());
        }
        if self.app.app_id.is_empty()
            || self.app.app_id.len() > 128
            || self.app.version != "1"
            || self.policy.policy_id.is_empty()
            || self.policy.version != "1"
            || self.policy.rights_basis != "SELF_AUTHORED_FIXTURES/1"
            || !self.policy.foreground_only
            || self.policy.retention_deadline.is_some()
            || !self.policy.export
            || !self.policy.encrypted_backup
            || !self.policy.isolated_restore
            || self.app.providers.len() != 3
        {
            return Err(Error::new("CONNECT_POLICY_INVALID"));
        }
        let mut names = std::collections::BTreeSet::new();
        for p in &self.app.providers {
            if !names.insert(p.id.as_str()) || !p.client_id.starts_with("SYNTHETIC-") {
                return Err(Error::new("CONNECT_PROVIDER_INVALID"));
            }
            let expected = match p.id.as_str() {
                "OURA" => (
                    "SYNTHETIC_AVAILABLE",
                    vec!["daily"],
                    vec!["daily_activity", "sleep"],
                    "NEW_CONNECTION_ON_NEW_LOGIN",
                ),
                "WHOOP" => (
                    "SYNTHETIC_AVAILABLE",
                    vec!["offline", "read:sleep"],
                    vec!["sleep"],
                    "VERIFIED_SYNTHETIC_SUBJECT",
                ),
                "GARMIN" => ("NOT_IMPLEMENTED", vec![], vec![], "NONE"),
                _ => return Err(Error::new("CONNECT_PROVIDER_INVALID")),
            };
            if p.status != expected.0
                || p.scopes != expected.1
                || p.collections != expected.2
                || p.subject_strategy != expected.3
            {
                return Err(Error::new("CONNECT_PROVIDER_INVALID"));
            }
        }
        Ok(())
    }
    pub fn connection_only(&self) -> bool {
        matches!(self.policy.version.as_str(), "3" | "4")
    }

    fn validate_dual_connections(&self, origin: &str) -> Result<()> {
        let production = self.app.version == "2";
        let id_ok = |s: &str| !s.is_empty() && s.len() <= 128 &&
            s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
        if !id_ok(&self.app.app_id) || !id_ok(&self.policy.policy_id)
            || self.app.providers.len() != 2
            || direct_callback_endpoint(origin).is_err()
            || (!production && (self.app.version != "1" || self.app.app_id != "ptds.connect.synthetic"))
        { return Err(Error::new("CONNECT_POLICY_INVALID")); }
        let mut enabled = 0;
        for (name, scopes) in [("OURA", &["daily"][..]), ("WHOOP", &["offline","read:sleep"][..])] {
            let p = self.app.providers.iter().find(|p| p.id == name).ok_or_else(|| Error::new("CONNECT_PROVIDER_INVALID"))?;
            if p.scopes != scopes || !p.collections.is_empty() || p.subject_strategy != "NEW_CONNECTION_ON_NEW_LOGIN" {
                return Err(Error::new("CONNECT_PROVIDER_INVALID"));
            }
            if p.status == "UNCONFIGURED" && p.client_id.is_empty() { continue; }
            let valid = if production {
                p.status == "AVAILABLE" && id_ok(&p.client_id) && !p.client_id.starts_with("SYNTHETIC-") && !p.client_id.starts_with("REQUIRES_")
            } else {
                p.status == "SYNTHETIC_AVAILABLE" && p.client_id == format!("SYNTHETIC-{name}")
            };
            if !valid { return Err(Error::new("CONNECT_PROVIDER_INVALID")); }
            enabled += 1;
        }
        if enabled == 0 { return Err(Error::new("CONNECT_PROVIDER_INVALID")); }
        Ok(())
    }
    fn validate_connection_policy(&self) -> Result<()> {
        let policy = &self.policy;
        let scope = policy.connection_scope.as_ref().ok_or_else(|| Error::new("CONNECTION_BASIS_REQUIRED"))?;
        if scope.basis_sha256.len() != 64
            || !scope.basis_sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || scope.basis_sha256.bytes().all(|b| b == b'0')
            || policy.rights_basis != "CONNECTION_ONLY/1"
            || !policy.foreground_only || policy.retention_deadline.is_some()
            || policy.export || policy.encrypted_backup || policy.isolated_restore
        {
            return Err(Error::new("CONNECT_POLICY_INVALID"));
        }
        if policy.version == "4" { return self.validate_dual_connections(&scope.service_origin); }
        if self.app.version == "2" && production_service_origin(&scope.service_origin) {
            return self.validate_production_policy();
        }
        let [provider] = self.app.providers.as_slice() else { return Err(Error::new("CONNECT_PROVIDER_INVALID")); };
        if self.app.version != "1" || self.app.app_id != "ptds.connect.synthetic"
            || policy.policy_id.is_empty() || policy.policy_id.len() > 128
            || !loopback_origin(&scope.service_origin)
            || provider.id != "OURA" || provider.client_id != "SYNTHETIC-OURA"
            || provider.status != "SYNTHETIC_AVAILABLE" || provider.scopes != ["daily"]
            || provider.collections != ["daily_activity", "sleep"]
            || provider.subject_strategy != "NEW_CONNECTION_ON_NEW_LOGIN"
        {
            return Err(Error::new("CONNECT_POLICY_INVALID"));
        }
        Ok(())
    }
    fn validate_production_policy(&self) -> Result<()> {
        let valid_id = |s: &str| {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        };
        let asset_policy = self.policy.version == "2"
            && self.policy.rights_basis.len() == 64
            && self.policy.rights_basis.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && self.policy.export && self.policy.encrypted_backup && self.policy.isolated_restore;
        if !valid_id(&self.app.app_id)
            || !valid_id(&self.policy.policy_id)
            || !(asset_policy || self.policy.version == "3")
            || !self.policy.foreground_only
            || self.policy.retention_deadline.is_some()
            || self.app.providers.len() != 1
        {
            return Err(Error::new("CONNECT_POLICY_INVALID"));
        }
        let p = &self.app.providers[0];
        if p.id != "OURA"
            || p.status != "AVAILABLE"
            || p.scopes != ["daily"]
            || p.collections != ["daily_activity", "sleep"]
            || p.subject_strategy != "NEW_CONNECTION_ON_NEW_LOGIN"
            || !valid_id(&p.client_id)
            || p.client_id.starts_with("SYNTHETIC-")
        {
            return Err(Error::new("CONNECT_PROVIDER_INVALID"));
        }
        Ok(())
    }
    pub fn digest(&self) -> Result<String> {
        self.validate()?;
        canonical::digest("definition/1", &canonical::value(self)?)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub format: String,
    pub build_id: String,
    pub environment: String,
    pub app_policy: AppPolicy,
    pub issued_unix: String,
    pub expires_unix: String,
    pub new_access_enabled: bool,
    pub auth_origin: String,
    pub vendor_origin: String,
}
pub const OURA_API_PROFILE: &str = "PTDS-CONNECT-RELEASE/4-OURA-API-V2-1";
pub const OURA_API_ISSUER: &str = "https://api.ouraring.com";
pub const OURA_MOI_PROFILE: &str = "PTDS-CONNECT-RELEASE/4-OURA-MOI-1";
pub const OURA_MOI_ISSUER: &str = "https://moi.ouraring.com/oauth/v2/ext/oauth-anonymous";
pub const OURA_API_SCOPE: &str = "extapi:daily";

/// A signed format selects one complete server declaration before the attempt.
pub struct OuraOAuthProfile {
    pub format: &'static str,
    pub origin: &'static str,
    pub issuer: &'static str,
    pub authorize: &'static str,
    pub token: &'static str,
    pub issuer_class: IssuerClass,
}

const OURA_PROFILES: [OuraOAuthProfile; 2] = [
    OuraOAuthProfile { format: OURA_API_PROFILE, origin: "https://api.ouraring.com",
        issuer: OURA_API_ISSUER, authorize: "https://api.ouraring.com/v2/oauth/authorize",
        token: "https://api.ouraring.com/v2/oauth/token", issuer_class: IssuerClass::OuraApi },
    OuraOAuthProfile { format: OURA_MOI_PROFILE, origin: "https://moi.ouraring.com",
        issuer: OURA_MOI_ISSUER, authorize: "https://moi.ouraring.com/oauth/v2/ext/oauth-authorize",
        token: "https://moi.ouraring.com/oauth/v2/ext/oauth-token", issuer_class: IssuerClass::OuraMoi },
];

impl OuraOAuthProfile {
    pub fn from_format(format: &str) -> Option<&'static Self> {
        OURA_PROFILES.iter().find(|profile| profile.format == format)
    }
}

/// Bounded observations only, never callback values or response bodies.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IssuerClass { #[default] Unobserved, Missing, OuraApi, OuraMoi, Other }
impl IssuerClass {
    pub fn classify(value: Option<&[u8]>) -> Self {
        match value {
            None => Self::Missing,
            Some(v) if v == OURA_API_ISSUER.as_bytes() => Self::OuraApi,
            Some(v) if v == OURA_MOI_ISSUER.as_bytes() => Self::OuraMoi,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScopeClass { #[default] Unobserved, Missing, ExtapiDaily, LegacyDaily, Multiple, Other }
impl ScopeClass {
    pub fn classify<'a>(mut words: impl Iterator<Item = &'a str>) -> Self {
        match (words.next(), words.next()) {
            (None, _) => Self::Missing,
            (_, Some(_)) => Self::Multiple,
            (Some(OURA_API_SCOPE), None) => Self::ExtapiDaily,
            (Some("daily"), None) => Self::LegacyDaily,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OAuthStage { #[default] Intent, Callback, TokenRequest, TokenResponse }
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OAuthDiagnostic {
    pub stage: OAuthStage,
    pub issuer: IssuerClass,
    pub callback_scope: ScopeClass,
    pub token_scope: ScopeClass,
    /// An interrupted request without a settled transport outcome stays unknown.
    pub token_request_started: Option<bool>,
}

impl Release {
    pub fn oura_api_v2(&self) -> bool { self.format == OURA_API_PROFILE }
    pub fn oura_profile(&self) -> Option<&'static OuraOAuthProfile> { OuraOAuthProfile::from_format(&self.format) }
    pub fn direct(&self) -> bool { self.format == "PTDS-CONNECT-RELEASE/4" || self.oura_profile().is_some() }
    pub fn oauth_targets(&self, provider: &str) -> Result<(&'static str, &'static str)> {
        if let Some(profile) = self.oura_profile() {
            if provider != "OURA" { return Err(Error::new("PROVIDER_NOT_AVAILABLE")); }
            return Ok((profile.authorize, profile.token));
        }
        oauth_endpoints(provider)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedRelease {
    pub release: Release,
    pub signature: String,
}

#[derive(Clone)]
pub struct RuntimeAdmission {
    release: Release,
    digest: String,
    installation: String,
    file_digest: String,
    verification_key: Vec<u8>,
}
impl RuntimeAdmission {
    /// The native host supplies its compiled trust root, never an IPC caller.
    /// Engineering admission remains distinct from production configuration.
    pub fn engineering(
        raw: &[u8],
        trusted_public_key: &[u8],
        installation: &str,
        now: u64,
    ) -> Result<Self> {
        let a = Self::historical_configuration(raw, trusted_public_key, installation)?;
        if a.release.environment != "SYNTHETIC_TEST" {
            return Err(Error::new("ENGINEERING_RELEASE_REQUIRED"));
        }
        a.current(now)?;
        Ok(a)
    }
    /// Only the trusted native host selects the compiled production trust root.
    /// A valid signature binds configuration; it does not itself grant CHECK/SAVE.
    pub fn production(
        raw: &[u8],
        trusted_public_key: &[u8],
        installation: &str,
        now: u64,
    ) -> Result<Self> {
        let a = Self::historical_configuration(raw, trusted_public_key, installation)?;
        if !a.is_production() {
            return Err(Error::new("PRODUCTION_RELEASE_REQUIRED"));
        }
        a.current(now)?;
        Ok(a)
    }
    pub fn is_production(&self) -> bool {
        self.release.environment == "PRODUCTION"
    }

    /// A verified historical configuration is not current access permission.
    pub fn historical_configuration(
        raw: &[u8],
        trusted_public_key: &[u8],
        installation: &str,
    ) -> Result<Self> {
        crate::grants::id(installation)?;
        if raw.len() > 32768 {
            return Err(Error::new("RELEASE_TOO_LARGE"));
        }
        let envelope: SignedRelease =
            serde_json::from_slice(raw).map_err(|_| Error::new("RELEASE_FORMAT"))?;
        let bytes = canonical::bytes(&canonical::value(&envelope.release)?)?;
        UnparsedPublicKey::new(&ED25519, trusted_public_key)
            .verify(&bytes, &unhex(&envelope.signature)?)
            .map_err(|_| Error::new("RELEASE_SIGNATURE"))?;
        let r = envelope.release;
        r.app_policy.validate()?;
        let connection_only = r.app_policy.connection_only();
        if (r.format == WHOOP_STANDING_RELEASE) != r.app_policy.whoop_standing()
            || (r.format == WHOOP_SLEEP_RELEASE) != r.app_policy.whoop_broker_sleep()
            || (r.format == STANDING_RELEASE) != (r.app_policy.policy.version == "5")
            || (r.format == DUAL_STANDING_RELEASE) != r.app_policy.dual_standing()
            || (r.format == "PTDS-CONNECT-RELEASE/3") != (r.app_policy.policy.version == "3")
            || r.direct() != (r.app_policy.policy.version == "4")
            || r.app_policy.policy.connection_scope.as_ref().is_some_and(|s| s.service_origin != r.auth_origin)
        {
            return Err(Error::new("RELEASE_SCOPE"));
        }
        if r.oura_profile().is_some() {
            let oura = r.app_policy.app.providers.iter().find(|p| p.id == "OURA");
            let whoop = r.app_policy.app.providers.iter().find(|p| p.id == "WHOOP");
            if !oura.is_some_and(|p| p.status != "UNCONFIGURED")
                || !whoop.is_some_and(|p| p.status == "UNCONFIGURED")
                || direct_callback_endpoint(&r.auth_origin).is_err() {
                return Err(Error::new("RELEASE_SCOPE"));
            }
        }
        if r.environment == "PRODUCTION" {
            if engineering_release_key(&hex(trusted_public_key)) {
                return Err(Error::new("PRODUCTION_TRUST_REQUIRED"));
            }
            if r.app_policy.app.version != "2"
                || !(connection_only || r.app_policy.whoop_broker() || (r.format == "PTDS-CONNECT-RELEASE/2" && r.app_policy.policy.version == "2"))
                || r.build_id != "CONNECT-0.2.0-PRODUCTION"
                || r.vendor_origin != if r.app_policy.whoop_broker() {WHOOP_API_ORIGIN} else {r.oura_profile().map_or("https://api.ouraring.com", |p| p.origin)}
                || if r.app_policy.policy.version == "4" { direct_callback_endpoint(&r.auth_origin).is_err() } else { !production_service_origin(&r.auth_origin) }
            {
                return Err(Error::new("RELEASE_SCOPE"));
            }
        } else {
            if !(connection_only || matches!(r.format.as_str(), "PTDS-CONNECT-RELEASE/1" | STANDING_RELEASE | DUAL_STANDING_RELEASE | WHOOP_STANDING_RELEASE))
                || r.environment != "SYNTHETIC_TEST"
                || r.build_id != "CONNECT-0.1.0-SYNTHETIC"
                || r.app_policy.app.version != "1"
                || r.auth_origin == r.vendor_origin
            {
                return Err(Error::new("RELEASE_SCOPE"));
            }
            let callback_ok = if r.direct() {
                direct_callback_endpoint(&r.auth_origin).is_ok()
            } else { loopback_origin(&r.auth_origin) };
            if !callback_ok || !loopback_origin(&r.vendor_origin) { return Err(Error::new("SYNTHETIC_ORIGIN_REQUIRED")); }
        }
        let result = Self {
            digest: canonical::sha256(&bytes),
            release: r,
            installation: installation.into(),
            file_digest: canonical::sha256(raw),
            verification_key: trusted_public_key.to_vec(),
        };
        Ok(result)
    }
    pub fn current(&self, now: u64) -> Result<()> {
        let issued = crate::grants::uint(&self.release.issued_unix)?;
        let expires = crate::grants::uint(&self.release.expires_unix)?;
        if !self.release.new_access_enabled
            || now < issued
            || now >= expires
            || expires.checked_sub(issued).is_none_or(|n| n > 366 * 86400)
        {
            return Err(Error::new("RUNTIME_ACCESS_DISABLED"));
        }
        Ok(())
    }
    pub fn release(&self) -> &Release {
        &self.release
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn file_digest(&self) -> &str { &self.file_digest }
    pub fn issuer_key_digest(&self) -> String { canonical::sha256(&self.verification_key) }

    pub fn check_health_base(&self, raw: &[u8], now: u64) -> Result<()> {
        let installed = Self::historical_configuration(raw, &self.verification_key, &self.installation)?;
        installed.current(now)?;
        if installed.file_digest() != self.file_digest() || installed.digest() != self.digest() {
            return Err(Error::new("CONFIGURATION_CHANGED"));
        }
        self.check_health_profile()
    }

    pub fn check_health_profile(&self) -> Result<()> {
        // Construction verifies the native trust root, issuer, application policy and callback.
        // Each Store separately binds the exact signed file used for its own records.
        if self.release.format != OURA_MOI_PROFILE {
            return Err(Error::new("HEALTH7_BASE_NOT_ADMITTED"));
        }
        Ok(())
    }
    pub fn installation(&self) -> &str {
        &self.installation
    }
    pub fn profile(&self) -> crate::provider_admission::AssetProfile {
        let mut p = if self.release.app_policy.whoop_standing() {
            crate::provider_admission::AssetProfile::whoop_standing_profile(self.release.app_policy.policy.rights_basis.clone(), self.is_production())
        } else if self.release.app_policy.whoop_broker_sleep() {
            crate::provider_admission::AssetProfile::whoop_foreground(self.release.app_policy.policy.rights_basis.clone())
        } else if self.release.app_policy.connection_only() {
            crate::provider_admission::AssetProfile::connection_profile(self.is_production())
        } else if self.release.app_policy.standing() {
            crate::provider_admission::AssetProfile::standing_synthetic()
        } else if self.is_production() {
            crate::provider_admission::AssetProfile::production(
                self.release.app_policy.policy.rights_basis.clone(),
            )
        } else {
            crate::provider_admission::AssetProfile::synthetic()
        };
        if self.is_production() {
            p.format = crate::host_contract::ASSET_PROFILE.into();
        }
        p.connect = Some(self.release.app_policy.clone());
        p
    }
    pub fn provider(&self, id: &str, now: u64) -> Result<&Provider> {
        self.current(now)?;
        self.release
            .app_policy
            .app
            .providers
            .iter()
            .find(|p| {
                p.id == id
                    && p.status
                        == if self.is_production() {
                            "AVAILABLE"
                        } else {
                            "SYNTHETIC_AVAILABLE"
                        }
            })
            .ok_or_else(|| Error::new("PROVIDER_NOT_AVAILABLE"))
    }
}

/// Separately signed, narrowly scoped addition. It never mutates the base release,
/// AssetProfile, OAuth identity or credential namespace.
pub const HEALTH7_FORMAT: &str = "PTDS-OURA-HEALTH-GRANT/1";
pub const STANDING_HEALTH_FORMAT: &str = "PTDS-OURA-STANDING-MINIMAL/1";
pub const HISTORY_WINDOW_POLICY: &str = "OWNER_SELECTED_HISTORY_SEVEN_DAY_WINDOWS/1";
pub const STANDING_WINDOW_POLICY: &str = "LAST_THREE_CLOSED_WEEKS_POLL_300S/1";
pub const HEALTH7_PROJECTION: &str = "OURA-HEALTH-7D-PROJECTION/1";

/// Exported only after a device-local confirmation. Contains no OAuth or health content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Health7DeviceBinding {
    pub schema: i64, pub base_file_sha256: String, pub base_release_digest: String,
    pub asset_profile_digest: String, pub issuer_key_sha256: String, pub installation: String,
    pub space: String, pub principal: String, pub branch: String, pub epoch: String,
    pub revision: String, pub previous: Option<String>,
}

/// Administrator's device-local decision. Only the references and the narrow
/// attested processing terms enter the signed grant; the decision stays local.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Health7CheckDecision {
    pub decision_id: String, pub subject: String, pub application: String,
    pub purpose: String, pub applicability_record: String, pub basis_source_sha256: String,
    pub terms_version: String,
    pub body_handling: String, pub control_handling: String, pub control_exit: String,
    pub decision: String, pub issued_unix: String, pub expires_unix: String,
}
impl Health7CheckDecision {
    pub fn basis(&self) -> Result<String> {
        crate::grants::id(&self.decision_id)?;
        let meaningful = |s:&str| s.chars().count() >= 8 && s.len() <= 512 &&
            !s.chars().any(char::is_control) && !["PENDING","UNKNOWN","TODO","待填","待确认","待核实","示例","PLACEHOLDER","<",">"]
                .iter().any(|word| s.to_uppercase().contains(word));
        let personal = self.application == "PTDS Connect" && crate::grants::id(&self.subject).is_ok();
        let historical = self.subject == "E-OS" && self.application == "E-OS Local Node";
        if !(personal || historical)
            || self.purpose != "OWNER_LOCAL_SINGLE_SEVEN_DAY_CONFORMITY_CHECK"
            || self.body_handling != "MEMORY_ONLY_NO_CONTENT_IDENTIFIERS_OR_COUNTS"
            || self.control_handling != "WINDOW_BINDINGS_REQUEST_TIME_RESULT_CONFIRMATION_AUDIT"
            || self.control_exit != "STOP_ACCESS_RETAIN_CONTROL_UNTIL_EXPLICIT_SPACE_RETIREMENT"
            || self.decision != "APPROVED_FOR_STATED_PURPOSE_AND_CONTROL_RETENTION"
            || !meaningful(&self.applicability_record) || !meaningful(&self.terms_version) || !health7_hash(&self.basis_source_sha256)
            || crate::grants::uint(&self.expires_unix)? <= crate::grants::uint(&self.issued_unix)? {
            return Err(Error::new("HEALTH7_BASIS"));
        }
        let digest=canonical::sha256(&canonical::bytes(&canonical::value(self)?)?);
        let issuer = if personal { "PTDS" } else { "E-OS" };
        Ok(format!("{issuer}/HEALTH7-CHECK/1:{}:{digest}",self.decision_id))
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Health7Rights {
    pub check_basis: String,
    pub values_basis: Option<String>,
    pub raw_pages_basis: Option<String>,
    pub revisions_basis: Option<String>,
    pub deletion_basis: Option<String>,
    pub date_boundary_basis: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Health7Grant {
    pub format: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standing: Option<StandingConnection>,
    pub revision: String,
    pub previous: Option<String>,
    pub base_file_sha256: String,
    pub base_release_digest: String,
    pub asset_profile_digest: String,
    pub issuer_key_sha256: String,
    pub environment: String,
    pub installation: String,
    pub space: String,
    pub principal: String,
    pub branch: String,
    pub epoch: String,
    pub provider: String,
    pub client_id: String,
    pub projection: String,
    pub resource_origin: String,
    pub collections: Vec<String>,
    pub window_policy: String,
    pub rights: Health7Rights,
    pub issued_unix: String,
    pub expires_unix: String,
    pub foreground_only: bool,
    pub export: bool,
    pub backup: bool,
    pub restore: bool,
    pub ai: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StandingConnection {
    pub connection_id: String,
    pub generation: String,
    pub token_request: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StandingDeviceBinding {
    pub device: Health7DeviceBinding,
    pub connection: StandingConnection,
}

/// Completed by the issuer with the decision record on their own device.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StandingDecision {
    pub decision_id: String,
    pub application: String,
    pub purpose: String,
    pub source_sha256: String,
    pub continuous_reading: String,
    pub retained_values: String,

    pub withdrawal_and_erasure: String,
    pub date_boundaries: String,
    pub issued_unix: String,
    pub expires_unix: String,
}
fn health7_hash(s: &str) -> bool {
    s.len()==64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
impl Health7Grant {
    pub fn from_standing_decision(b:&StandingDeviceBinding,d:&StandingDecision,base:&RuntimeAdmission,now:u64)->Result<Self>{
        base.check_health_profile()?;
        base.current(now)?;
        let device=&b.device;
        let supported_binding = matches!(device.schema, 8 | 9)
            || (d.purpose == "OURA_OWNER_SELECTED_HISTORY_STEPS_SLEEP_UNTIL_STOPPED"
                && crate::host_contract::is_dual_schema(device.schema));
        if !supported_binding || device.installation!=base.installation()
            || device.base_file_sha256!=base.file_digest() || device.base_release_digest!=base.digest()
            || device.asset_profile_digest!=base.profile().digest()? || device.issuer_key_sha256!=base.issuer_key_digest() {
            return Err(Error::new("HEALTH7_BINDING"));
        }
        crate::grants::id(&d.decision_id)?;
        if !matches!(d.application.as_str(),"PTDS Connect" | "E-OS Local Node") || !matches!(d.purpose.as_str(),
            "OURA_LOCAL_STEPS_AND_SLEEP_UNTIL_STOPPED" | "OURA_OWNER_SELECTED_HISTORY_STEPS_SLEEP_UNTIL_STOPPED")
            || !health7_hash(&d.source_sha256) {return Err(Error::new("HEALTH7_BASIS"));}
        for reference in [&d.continuous_reading,&d.retained_values,&d.withdrawal_and_erasure,&d.date_boundaries]{
            if reference.trim().len()<4 || reference.len()>512 || reference.chars().any(char::is_control)
                || ["PENDING","UNKNOWN","待核","待填"].iter().any(|word|reference.to_uppercase().contains(word)){
                return Err(Error::new("HEALTH7_BASIS"));
            }
        }
        let issued=crate::grants::uint(&d.issued_unix)?;
        let expires=crate::grants::uint(&d.expires_unix)?;
        if issued>now || now>=expires || issued<crate::grants::uint(&base.release().issued_unix)?
            || expires>crate::grants::uint(&base.release().expires_unix)? {return Err(Error::new("HEALTH7_EXPIRED_OR_REPLACED"));}
        let authority = if d.application == "PTDS Connect" { "PTDS" } else { "E-OS" };
        let basis=format!("{authority}/OURA-STANDING/1:{}:{}",d.decision_id,canonical::sha256(&canonical::bytes(&canonical::value(d)?)?));
        let rights=Health7Rights{values_basis:Some(format!("{basis}#VALUES")),raw_pages_basis:None,
            revisions_basis:None,deletion_basis:Some(format!("{basis}#ERASURE")),
            date_boundary_basis:Some(format!("{basis}#VENDOR_DATE")),check_basis:basis};
        let grant=Self{format:STANDING_HEALTH_FORMAT.into(),standing:Some(b.connection.clone()),revision:device.revision.clone(),previous:device.previous.clone(),
            base_file_sha256:device.base_file_sha256.clone(),base_release_digest:device.base_release_digest.clone(),
            asset_profile_digest:device.asset_profile_digest.clone(),issuer_key_sha256:device.issuer_key_sha256.clone(),
            environment:base.release().environment.clone(),installation:device.installation.clone(),space:device.space.clone(),
            principal:device.principal.clone(),branch:device.branch.clone(),epoch:device.epoch.clone(),provider:"OURA".into(),
            client_id:base.provider("OURA",now)?.client_id.clone(),projection:HEALTH7_PROJECTION.into(),resource_origin:"https://api.ouraring.com".into(),
            collections:vec!["daily_activity".into(),"sleep".into()],window_policy:if d.purpose=="OURA_OWNER_SELECTED_HISTORY_STEPS_SLEEP_UNTIL_STOPPED"{HISTORY_WINDOW_POLICY}else{STANDING_WINDOW_POLICY}.into(),rights,
            issued_unix:d.issued_unix.clone(),expires_unix:d.expires_unix.clone(),foreground_only:false,export:false,backup:false,restore:false,ai:false};
        grant.validate()?;
        Ok(grant)
    }
    pub fn from_device_check(b:&Health7DeviceBinding, decision:&Health7CheckDecision,
                             base:&RuntimeAdmission, now:u64)->Result<Self> {
        base.check_health_profile()?;
        base.current(now)?;
        if !matches!(b.schema,8|9) || b.installation!=base.installation() ||
            b.base_file_sha256!=base.file_digest() || b.base_release_digest!=base.digest() ||
            b.asset_profile_digest!=base.profile().digest()? || b.issuer_key_sha256!=base.issuer_key_digest() {
            return Err(Error::new("HEALTH7_BINDING"));
        }
        if decision.application == "PTDS Connect" && decision.subject != b.principal {
            return Err(Error::new("HEALTH7_BINDING"));
        }
        let at=crate::grants::uint(&decision.issued_unix)?;
        let end=crate::grants::uint(&decision.expires_unix)?;
        if base.is_production() && ["SYNTHETIC","FICTIONAL","TEST FIXTURE","虚构","自造","合成"]
            .iter().any(|s|decision.applicability_record.to_uppercase().contains(s)||decision.terms_version.to_uppercase().contains(s)) {
            return Err(Error::new("HEALTH7_BASIS"));
        }
        if now<at || now>=end || at<crate::grants::uint(&base.release.issued_unix)? ||
            end>crate::grants::uint(&base.release.expires_unix)? {return Err(Error::new("HEALTH7_EXPIRED_OR_REPLACED"));}
        let grant=Self{format:HEALTH7_FORMAT.into(),standing:None,revision:b.revision.clone(),previous:b.previous.clone(),
            base_file_sha256:b.base_file_sha256.clone(),base_release_digest:b.base_release_digest.clone(),
            asset_profile_digest:b.asset_profile_digest.clone(),issuer_key_sha256:b.issuer_key_sha256.clone(),
            environment:base.release.environment.clone(),installation:b.installation.clone(),space:b.space.clone(),
            principal:b.principal.clone(),branch:b.branch.clone(),epoch:b.epoch.clone(),provider:"OURA".into(),
            client_id:base.provider("OURA",now)?.client_id.clone(),projection:HEALTH7_PROJECTION.into(),
            resource_origin:"https://api.ouraring.com".into(),collections:vec!["daily_activity".into(),"sleep".into()],
            window_policy:"EXPLICIT_CLOSED_VENDOR_D_MINUS_6_D/1".into(),rights:Health7Rights{
                check_basis:decision.basis()?,values_basis:None,raw_pages_basis:None,revisions_basis:None,
                deletion_basis:None,date_boundary_basis:None},issued_unix:decision.issued_unix.clone(),
            expires_unix:decision.expires_unix.clone(),foreground_only:true,export:false,backup:false,restore:false,ai:false};
        grant.validate()?;
        grant.check_only()?;
        Ok(grant)
    }
    pub fn once_only(&self) -> bool {
        self.rights.check_basis.starts_with("PTDS/HEALTH7-CHECK/1:") || self.rights.check_basis.starts_with("E-OS/HEALTH7-CHECK/1:")
    }
    pub fn standing_connection(&self) -> Result<&StandingConnection> {
        let invalid = || Error::new("STANDING_SUPPLEMENT_REQUIRED");
        let connection = self.standing.as_ref().ok_or_else(invalid)?;
        if self.format != STANDING_HEALTH_FORMAT || self.foreground_only
            || !matches!(self.window_policy.as_str(), STANDING_WINDOW_POLICY | HISTORY_WINDOW_POLICY) || self.rights.raw_pages_basis.is_some() || self.rights.revisions_basis.is_some() {
            return Err(invalid());
        }
        crate::grants::id(&connection.connection_id)?;
        crate::grants::id(&connection.token_request)?;
        if crate::grants::uint(&connection.generation)? == 0 { return Err(invalid()); }
        let decision = self.rights.check_basis.strip_prefix("PTDS/OURA-STANDING/1:")
            .or_else(|| self.rights.check_basis.strip_prefix("E-OS/OURA-STANDING/1:")).ok_or_else(invalid)?;
        let (id, digest) = decision.split_once(':').ok_or_else(invalid)?;
        crate::grants::id(id)?;
        if !health7_hash(digest) { return Err(invalid()); }
        for (reference, purpose) in [
            (&self.rights.values_basis, "VALUES"), (&self.rights.deletion_basis, "ERASURE"),
            (&self.rights.date_boundary_basis, "VENDOR_DATE"),
        ] {
            let expected = format!("{}#{purpose}", self.rights.check_basis);
            if reference.as_deref() != Some(expected.as_str()) { return Err(invalid()); }
        }
        Ok(connection)
    }
    pub fn check_only(&self) -> Result<()> {
        let Some((id, digest)) = self.rights.check_basis.strip_prefix("PTDS/HEALTH7-CHECK/1:")
            .or_else(|| self.rights.check_basis.strip_prefix("E-OS/HEALTH7-CHECK/1:"))
            .and_then(|s|s.split_once(':')) else { return Err(Error::new("HEALTH7_BASIS")); };
        if crate::grants::id(id).is_err() || !health7_hash(digest) ||
            [&self.rights.values_basis,&self.rights.raw_pages_basis,&self.rights.revisions_basis,
             &self.rights.deletion_basis,&self.rights.date_boundary_basis].iter().any(|b|b.is_some()) {
            return Err(Error::new("HEALTH7_BASIS"));
        }
        Ok(())
    }
    /// Public structural checks are not signature verification or current consent.
    pub fn validate(&self) -> Result<()> {
        for id in [&self.installation,&self.space,&self.principal,&self.branch] { crate::grants::id(id)?; }
        let revision=crate::grants::uint(&self.revision)?;
        let issued=crate::grants::uint(&self.issued_unix)?;
        let expires=crate::grants::uint(&self.expires_unix)?;
        let supported = match self.format.as_str() {
            HEALTH7_FORMAT => self.standing.is_none() && self.foreground_only && self.window_policy=="EXPLICIT_CLOSED_VENDOR_D_MINUS_6_D/1",
            STANDING_HEALTH_FORMAT => self.standing_connection().is_ok(),
            _ => false,
        };
        if !supported || self.projection!=HEALTH7_PROJECTION
            || self.provider!="OURA" || self.client_id.is_empty() || self.client_id.len()>128
            || self.client_id.chars().any(char::is_control)
            || !["SYNTHETIC_TEST","PRODUCTION"].contains(&self.environment.as_str())
            || revision==0 || crate::grants::uint(&self.epoch)?==0
            || (revision==1)!=self.previous.is_none()
            || self.previous.as_ref().is_some_and(|d| !health7_hash(d))
            || [&self.base_file_sha256,&self.base_release_digest,&self.asset_profile_digest,&self.issuer_key_sha256].iter().any(|d|!health7_hash(d))
            || self.resource_origin!="https://api.ouraring.com"
            || self.collections!=["daily_activity","sleep"] || self.export || self.backup || self.restore || self.ai
            || expires.checked_sub(issued).is_none_or(|s| s==0 || s>366*86400)
        { return Err(Error::new("HEALTH7_SCOPE")); }
        let basis=|s:&str| !s.is_empty() && s.len()<=256 && !s.chars().any(char::is_control);
        if !basis(&self.rights.check_basis) || [&self.rights.values_basis,&self.rights.raw_pages_basis,
            &self.rights.revisions_basis,&self.rights.deletion_basis,&self.rights.date_boundary_basis]
            .into_iter().flatten().any(|s|!basis(s)) {return Err(Error::new("HEALTH7_BASIS"));}
        Ok(())
    }
    pub fn digest(&self) -> Result<String> {
        self.validate()?;
        Ok(canonical::sha256(&canonical::bytes(&canonical::value(self)?)?))
    }
    pub fn save_basis_complete(&self) -> bool {
        [&self.rights.values_basis,&self.rights.raw_pages_basis,&self.rights.revisions_basis,
         &self.rights.deletion_basis,&self.rights.date_boundary_basis].iter().all(|s|s.is_some())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedHealth7Grant { pub grant: Health7Grant, pub signature: String }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Health7Control {
    pub format: String,
    pub operation: String,
    pub control_revision: String,
    pub previous_request: Option<String>,
    pub grant_file: String,
    pub grant_file_sha256: String,
    pub grant_digest: String,
}

/// Only a trusted runtime's already-verified key can produce this value.
#[derive(Clone)]
pub struct VerifiedHealth7Grant { grant: Health7Grant, file_digest: String }
impl VerifiedHealth7Grant {
    pub fn verify(raw:&[u8],base:&RuntimeAdmission)->Result<Self> {
        if raw.len()>32768 {return Err(Error::new("HEALTH7_SIZE"));}
        let envelope: serde_json::Value = serde_json::from_slice(raw).map_err(|_| Error::new("HEALTH7_FORMAT"))?;
        if envelope.get("policy").is_some() {
            return oura_policy::verify_node_record(raw, base);
        }
        let signed:SignedHealth7Grant=serde_json::from_slice(raw).map_err(|_|Error::new("HEALTH7_FORMAT"))?;
        signed.grant.validate()?;
        UnparsedPublicKey::new(&ED25519,&base.verification_key)
            .verify(&canonical::bytes(&canonical::value(&signed.grant)?)?,&unhex(&signed.signature)?)
            .map_err(|_|Error::new("HEALTH7_SIGNATURE"))?;
        let g=&signed.grant;
        let oura=base.release.app_policy.app.providers.iter().find(|p|p.id=="OURA")
            .ok_or_else(||Error::new("HEALTH7_BINDING"))?;
        if base.release.format!=OURA_MOI_PROFILE || g.environment!=base.release.environment
            || g.base_file_sha256!=base.file_digest || g.base_release_digest!=base.digest
            || g.asset_profile_digest!=base.profile().digest()? || g.installation!=base.installation
            || g.issuer_key_sha256!=canonical::sha256(&base.verification_key) || g.client_id!=oura.client_id
        {return Err(Error::new("HEALTH7_BINDING"));}
        Ok(Self{grant:signed.grant,file_digest:canonical::sha256(raw)})
    }
    pub fn grant(&self)->&Health7Grant {&self.grant}
    pub fn file_digest(&self)->&str {&self.file_digest}
    pub fn current(&self,base:&RuntimeAdmission,now:u64)->Result<()> {
        base.current(now)?;
        let g=self.grant();
        if base.is_production() || g.once_only() || g.standing.is_some() {
            base.check_health_profile()?;
            if g.standing.is_some() { g.standing_connection()?; } else { g.check_only()?; }
            if crate::grants::uint(&g.issued_unix)? < crate::grants::uint(&base.release().issued_unix)?
                || crate::grants::uint(&g.expires_unix)? > crate::grants::uint(&base.release().expires_unix)? {
                return Err(Error::new("HEALTH7_EXPIRED_OR_REPLACED"));
            }
        }
        if g.base_release_digest!=base.digest() || g.base_file_sha256!=base.file_digest()
            || g.installation!=base.installation() || now<crate::grants::uint(&g.issued_unix)?
            || now>=crate::grants::uint(&g.expires_unix)? {return Err(Error::new("HEALTH7_EXPIRED_OR_REPLACED"));}
        Ok(())
    }
}
fn loopback_origin(origin: &str) -> bool {
    origin.strip_prefix("http://127.0.0.1:").and_then(|p| p.parse::<u16>().ok()).is_some_and(|p| p > 1024)
}
/// Signed native redirect origin. Only these exact spellings identify an owned loopback socket.
pub fn direct_callback_endpoint(origin:&str)->Result<(&'static str,u16)> {
    for host in ["localhost","127.0.0.1"] {
        if let Some(raw)=origin.strip_prefix(&format!("http://{host}:"))
            && let Ok(port)=raw.parse::<u16>() && port>1024 && raw==port.to_string() {
            return Ok((host,port));
        }
    }
    Err(Error::new("CALLBACK_FORMAT"))
}
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|v| format!("{v:02x}")).collect()
}
pub fn unhex(text: &str) -> Result<Vec<u8>> {
    if text.len() > 8192
        || !text.len().is_multiple_of(2)
        || !text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(Error::new("HEX_FORMAT"));
    }
    (0..text.len())
        .step_by(2)
        .map(|n| u8::from_str_radix(&text[n..n + 2], 16).map_err(|_| Error::new("HEX_FORMAT")))
        .collect()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    pub connection_id: String,
    pub generation: String,
    pub provider: String,
    pub app_id: String,
    pub app_version: String,
    pub policy_id: String,
    pub policy_version: String,
    pub installation: String,
    pub token_request: String,
}

pub fn unix(clock: &dyn crate::ports::Clock) -> Result<u64> {
    unix_at(&clock.utc())
}
/// Parse the same authoritative clock format for recorded audit times.
pub fn unix_at(utc: &str) -> Result<u64> {
    let instant =
        time::OffsetDateTime::parse(utc, &time::format_description::well_known::Rfc3339)
            .map_err(|_| Error::new("INVALID_CLOCK"))?;
    u64::try_from(instant.unix_timestamp()).map_err(|_| Error::new("INVALID_CLOCK"))
}

pub fn utc_now() -> Result<String> {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| Error::new("INVALID_CLOCK"))?
        .as_secs();
    time::OffsetDateTime::from_unix_timestamp(
        i64::try_from(n).map_err(|_| Error::new("INVALID_CLOCK"))?,
    )
    .map_err(|_| Error::new("INVALID_CLOCK"))?
    .format(&time::format_description::well_known::Rfc3339)
    .map_err(|_| Error::new("INVALID_CLOCK"))
}

/// Signatures bind the whole finite operation, including host and service nonce.
/// Bodies can contain secrets; these types deliberately implement no Debug.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AuthBinding {
    pub provider: String,
    pub app_id: String,
    pub app_version: String,
    pub installation_key: String,
    pub space: String,
    pub principal: String,
    pub branch: String,
    pub connection: String,
    pub generation: String,
    pub local_request: String,
}
impl AuthBinding {
    pub fn validate(&self) -> Result<()> {
        for id in [
            &self.space,
            &self.principal,
            &self.branch,
            &self.connection,
            &self.local_request,
        ] {
            crate::grants::id(id)?;
        }
        if !["OURA", "WHOOP"].contains(&self.provider.as_str())
            || self.app_id.is_empty()
            || self.app_id.len() > 128
            || !self
                .app_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            || !["1", "2"].contains(&self.app_version.as_str())
            || (self.app_version == "1" && self.app_id != "ptds.connect.synthetic")
            || unhex(&self.installation_key)?.len() != 32
            || crate::grants::uint(&self.generation)? == 0
        {
            return Err(Error::new("AUTH_BINDING"));
        }
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProofRequest {
    pub operation: String,
    pub attempt: String,
    pub nonce: String,
    pub binding: AuthBinding,
    pub body: serde_json::Value,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProofEnvelope {
    pub request: ProofRequest,
    pub signature: String,
}
impl ProofEnvelope {
    pub fn verify(&self, expected: &AuthBinding, nonce: &str) -> Result<()> {
        expected.validate()?;
        if &self.request.binding != expected
            || self.request.nonce != nonce
            || unhex(nonce)?.len() != 32
        {
            return Err(Error::new("AUTH_BINDING"));
        }
        let bytes = canonical::bytes(&canonical::value(&self.request)?)?;
        UnparsedPublicKey::new(&ED25519, unhex(&expected.installation_key)?)
            .verify(&bytes, &unhex(&self.signature)?)
            .map_err(|_| Error::new("INSTALLATION_PROOF"))
    }
}
pub struct InstallationKey(aws_lc_rs::signature::Ed25519KeyPair);
impl InstallationKey {
    pub fn generate() -> Result<Vec<u8>> {
        aws_lc_rs::signature::Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new())
            .map(|k| k.as_ref().to_vec())
            .map_err(|_| Error::new("RANDOM_UNAVAILABLE"))
    }
    pub fn restore(bytes: &[u8]) -> Result<Self> {
        aws_lc_rs::signature::Ed25519KeyPair::from_pkcs8(bytes)
            .map(Self)
            .map_err(|_| Error::new("INSTALLATION_KEY"))
    }
    pub fn public(&self) -> String {
        use aws_lc_rs::signature::KeyPair;
        hex(self.0.public_key().as_ref())
    }
    pub fn sign(&self, request: ProofRequest) -> Result<ProofEnvelope> {
        let b = canonical::bytes(&canonical::value(&request)?)?;
        Ok(ProofEnvelope {
            request,
            signature: hex(self.0.sign(&b).as_ref()),
        })
    }
}

/// User-reviewed vendor-calendar anchor. The OS date is never treated as vendor truth.
/// A persisted complete window can advance at most seven dates per foreground batch;
/// one overlapping date discovers revisions without claiming discovery of all old edits.
pub fn foreground_window(
    confirmed_vendor_day: &str,
    last_committed_day: Option<&str>,
) -> Result<crate::provider_api::Window> {
    let anchor = crate::provider_api::date(confirmed_vendor_day)?;
    let (start, end) = match last_committed_day {
        None => (
            anchor
                .checked_sub(time::Duration::days(6))
                .ok_or_else(|| Error::new("INVALID_DATE"))?,
            anchor,
        ),
        Some(day) => {
            let previous = crate::provider_api::date(day)?;
            if previous > anchor {
                return Err(Error::new("VENDOR_DAY_BEFORE_PROGRESS"));
            }
            let end = previous
                .checked_add(time::Duration::days(6))
                .ok_or_else(|| Error::new("INVALID_DATE"))?
                .min(anchor);
            (previous, end)
        }
    };
    let window = crate::provider_api::Window {
        start_day: start.to_string(),
        end_day: end.to_string(),
        last_completed_vendor_day: anchor.to_string(),
    };
    window.validate_incremental()?;
    Ok(window)
}

/// Restricted signed service origin: DNS HTTPS default port, no credentials,
/// path/query/fragment, numeric hosts or local names. Endpoint choice is not IPC input.
pub fn production_service_origin(origin: &str) -> bool {
    let Some(host) = origin.strip_prefix("https://") else {
        return false;
    };
    host.len() <= 253
        && host.contains('.')
        && !host.ends_with(".localhost")
        && !host.ends_with(".local")
        && !host.ends_with(".invalid")
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        && host.bytes().any(|b| b.is_ascii_lowercase())
}
