//! Readiness decisions only; these values are not save capabilities.
//! Store-side authorization and publication checks remain independently required.
use crate::{Error, Result};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    ConformityCheck,
    Save,
}

/// New supplemental path only. This evaluates the signed, separately reviewed
/// basis references; it does not infer vendor rights from a hash or OAuth scope.
pub fn health7_admit(grant:&crate::connect_contract::Health7Grant,mode:Operation)->Result<()> {
    grant.validate()?;
    // The Store verifies the persisted start instruction and its connection at
    // every use. This supplement is never a foreground CHECK or SAVE grant.
    if grant.standing.is_some() {return Err(Error::new("STANDING_INSTRUCTION_REQUIRED"));}
    if grant.environment=="PRODUCTION" || grant.once_only() {
        grant.check_only()?;
        if mode==Operation::Save { return Err(Error::new("HEALTH7_SAVE_BASIS_PENDING")); }
    }
    if mode==Operation::Save {
        if !grant.save_basis_complete() {return Err(Error::new("HEALTH7_SAVE_BASIS_PENDING"));}
        // Existing retirement is whole-space only. It cannot satisfy selective
        // deletion/copy obligations in a mixed production space.
        if grant.environment=="PRODUCTION" {return Err(Error::new("HEALTH7_SELECTIVE_DELETE_UNAVAILABLE"));}
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Readiness {
    pub long_term_rights: bool,
    pub platform_security: bool,
    pub registration: bool,
    pub independent_review: bool,
    pub owner_check_permission: bool,
    pub owner_save_permission: bool,
    pub conformity_passed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Blocked,
    EligibleForCheck,
    EligibleForSave,
}

impl Readiness {
    pub fn evaluate(self, operation: Operation) -> Decision {
        if !(self.long_term_rights
            && self.platform_security
            && self.registration
            && self.independent_review)
        {
            return Decision::Blocked;
        }
        match operation {
            Operation::ConformityCheck if self.owner_check_permission => Decision::EligibleForCheck,
            Operation::Save if self.owner_save_permission && self.conformity_passed => {
                Decision::EligibleForSave
            }
            _ => Decision::Blocked,
        }
    }
}

/// No elapsed-time default for historical assets. Synchronization permission
/// deadlines belong to the operation, never to this retention policy.
pub const DEFAULT_RETENTION_DEADLINE: Option<u64> = None;

#[cfg(test)]
mod tests {
    use super::*;
    fn ready() -> Readiness {
        Readiness {
            long_term_rights: true,
            platform_security: true,
            registration: true,
            independent_review: true,
            ..Readiness::default()
        }
    }
    #[test]
    fn check_does_not_require_its_own_result() {
        let r = Readiness {
            owner_check_permission: true,
            ..ready()
        };
        assert_eq!(
            r.evaluate(Operation::ConformityCheck),
            Decision::EligibleForCheck
        );
        assert_eq!(r.evaluate(Operation::Save), Decision::Blocked);
    }
    #[test]
    fn result_is_not_save_permission() {
        let r = Readiness {
            conformity_passed: true,
            ..ready()
        };
        assert_eq!(r.evaluate(Operation::Save), Decision::Blocked);
        assert_eq!(
            Readiness {
                owner_save_permission: true,
                ..r
            }
            .evaluate(Operation::Save),
            Decision::EligibleForSave
        );
    }
    #[test]
    fn permission_is_not_conformity() {
        assert_eq!(
            Readiness {
                owner_save_permission: true,
                ..ready()
            }
            .evaluate(Operation::Save),
            Decision::Blocked
        );
    }
    #[test]
    fn rights_gate_applies_to_both_operations() {
        let r = Readiness {
            long_term_rights: false,
            owner_check_permission: true,
            owner_save_permission: true,
            conformity_passed: true,
            ..ready()
        };
        assert_eq!(r.evaluate(Operation::ConformityCheck), Decision::Blocked);
        assert_eq!(r.evaluate(Operation::Save), Decision::Blocked);
    }
    #[test]
    fn secure_defaults() {
        assert_eq!(
            Readiness::default().evaluate(Operation::Save),
            Decision::Blocked
        );
        assert_eq!(DEFAULT_RETENTION_DEADLINE, None);
    }
}

/// Immutable asset policy. These are policy declarations, not an OAuth or save grant.
/// REAL activation requires a future separately approved owner gate; this build
/// cannot turn caller-supplied readiness booleans into that capability.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetProfile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect: Option<crate::connect_contract::AppPolicy>,
    pub format: String,
    pub nature: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    pub purpose: String,
    pub rights_basis: String,
    pub default_retention_deadline: Option<String>,
    pub preserve_projected_response: bool,
    pub portable_export: bool,
    pub encrypted_backup: bool,
    pub isolated_restore: bool,
}
impl AssetProfile {
    pub fn synthetic() -> Self {
        Self {
            format: crate::host_contract::ASSET_PROFILE.into(),
            connect: None,
            nature: "SYNTHETIC".into(),
            environment: Some("SYNTHETIC_TEST".into()),
            purpose: "LOCAL_SYNTHETIC_OURA_O3".into(),
            rights_basis: "SELF_AUTHORED_FIXTURES/1".into(),
            default_retention_deadline: None,
            preserve_projected_response: true,
            portable_export: true,
            encrypted_backup: true,
            isolated_restore: true,
        }
    }
    /// Simulated REAL type coverage only; never a production admission.
    pub fn synthetic_real() -> Self {
        Self {
            nature: "REAL".into(),
            purpose: "SIMULATED_REAL_TYPE_COVERAGE".into(),
            ..Self::synthetic()
        }
    }
    /// A declaration only. The host and Store must still verify current authorization.
    pub fn production(rights_basis: String) -> Self {
        Self {
            nature: "REAL".into(),
            environment: Some("PRODUCTION".into()),
            purpose: "PERSONAL_LOCAL_PROVIDER_ASSETS".into(),
            rights_basis,
            ..Self::synthetic()
        }
    }
    pub(crate) fn whoop_standing_profile(basis: String, production: bool) -> Self {
        let mut profile = if production { Self::production(basis.clone()) } else { Self::synthetic() };
        profile.purpose = "LOCAL_WHOOP_CYCLE_STEPS_AND_SLEEP".into();
        profile.rights_basis = basis;
        profile.portable_export = false;
        profile.encrypted_backup = false;
        profile.isolated_restore = false;
        profile
    }
    pub(crate) fn whoop_foreground(basis:String) -> Self {
        Self { purpose:"PERSONAL_WHOOP_SCORED_SLEEP".into(), portable_export:false, encrypted_backup:false,
            isolated_restore:false, ..Self::production(basis) }
    }
    pub fn connection_only() -> Self {
        Self::connection_profile(true)
    }
    pub(crate) fn connection_profile(production: bool) -> Self {
        Self {
            nature: if production { "REAL" } else { "SYNTHETIC" }.into(),
            environment: Some(if production { "PRODUCTION" } else { "SYNTHETIC_TEST" }.into()),
            purpose: if production { "PERSONAL_PROVIDER_CONNECTION_ONLY" } else { "LOCAL_SYNTHETIC_CONNECTION_ONLY" }.into(),
            rights_basis: "CONNECTION_ONLY/1".into(),
            preserve_projected_response: false,
            portable_export: false,
            encrypted_backup: false,
            isolated_restore: false,
            ..Self::synthetic()
        }
    }
    pub(crate) fn standing_synthetic() -> Self {
        Self { portable_export:false, encrypted_backup:false, isolated_restore:false, ..Self::synthetic() }
    }
    pub fn is_standing(&self) -> bool {
        self.connect.as_ref().is_some_and(|p|p.standing())
    }
    pub fn whoop_standing(&self) -> bool {
        self.connect.as_ref().is_some_and(|p| p.whoop_standing())
    }
    pub fn is_connection_only(&self) -> bool {
        self.connect.as_ref().is_some_and(|c| c.connection_only())
    }
    pub fn require_health_access(&self) -> crate::Result<()> {
        if self.is_connection_only() {
            return Err(crate::Error::new("HEALTH_CAPABILITY_NOT_ADMITTED"));
        }
        Ok(())
    }
    pub fn is_production(&self) -> bool {
        self.environment.as_deref() == Some("PRODUCTION")
    }
    pub fn validate(&self) -> crate::Result<()> {
        if let Some(connect) = &self.connect {
            connect.validate()?;
            let mut base = self.clone();
            base.connect = None;
            let expected = if connect.whoop_standing() {
                Self::whoop_standing_profile(connect.policy.rights_basis.clone(), connect.app.version == "2")
            } else if connect.whoop_broker_sleep() {
                Self::whoop_foreground(connect.policy.rights_basis.clone())
            } else if connect.connection_only() {
                Self::connection_profile(connect.app.version == "2")
            } else if connect.standing() {
                Self::standing_synthetic()
            } else if connect.app.version == "2" {
                let mut expected = Self::production(connect.policy.rights_basis.clone());
                expected.format = crate::host_contract::ASSET_PROFILE.into();
                expected
            } else {
                Self::synthetic()
            };
            if base != expected {
                return Err(crate::Error::new("CONNECT_PROFILE_INVALID"));
            }
            return Ok(());
        }
        let valid = if self.is_production() {
            let expected = Self::production(self.rights_basis.clone());
            self == &expected
                && self.rights_basis.len() == 64
                && self
                    .rights_basis
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        } else {
            self == &Self::synthetic() || self == &Self::synthetic_real()
        };
        if !valid {
            return Err(crate::Error::new("ASSET_PROFILE_NOT_ADMITTED"));
        }
        Ok(())
    }
    pub fn digest(&self) -> crate::Result<String> {
        self.validate()?;
        crate::canonical::digest("definition/1", &crate::canonical::value(self)?)
    }
    pub fn policy(&self) -> crate::Result<String> {
        Ok(format!("O3-ASSET/4:{}", self.digest()?))
    }
}

/// Current owner operation, loaded from the existing human-maintained registration.
/// This is not serializable; hashes bind reviewed objects, not legal truth. The
/// trusted workstation/owner registration is the authority (not hostile same-user code).
#[derive(Clone)]
pub struct OwnerOperation {
    profile: AssetProfile,
    window: crate::provider_api::Window,
    mode: Operation,
    issued_ms: u64,
    registration_digest: String,
    evidence: Vec<(std::path::PathBuf, String)>,
    client_id: String,
    redirect: String,
}
impl OwnerOperation {
    pub fn profile(&self) -> &AssetProfile {
        &self.profile
    }
    pub fn window(&self) -> &crate::provider_api::Window {
        &self.window
    }
    pub fn mode(&self) -> Operation {
        self.mode
    }
    pub fn registration_digest(&self) -> &str {
        &self.registration_digest
    }
    pub fn client_id(&self) -> &str {
        &self.client_id
    }
    pub fn redirect(&self) -> &str {
        &self.redirect
    }
    pub fn verify_registration(&self) -> crate::Result<()> {
        for (path, digest) in &self.evidence {
            if path.canonicalize().ok().as_ref() != Some(path)
                || std::fs::metadata(path)
                    .map_or(true, |m| !m.is_file() || m.len() > 4 * 1024 * 1024)
                || std::fs::read(path).map_or(true, |b| crate::canonical::sha256(&b) != *digest)
            {
                return Err(crate::Error::new("OWNER_OPERATION_CHANGED"));
            }
        }
        Ok(())
    }
    pub fn remaining_ms(&self, clock: &dyn crate::ports::Clock) -> crate::Result<u64> {
        self.current(clock)?;
        Ok(600_000 - (clock.millis() - self.issued_ms))
    }
    pub fn current(&self, clock: &dyn crate::ports::Clock) -> crate::Result<()> {
        if clock
            .millis()
            .checked_sub(self.issued_ms)
            .is_none_or(|v| v >= 600_000)
        {
            return Err(crate::Error::new("OWNER_OPERATION_EXPIRED"));
        }
        self.verify_registration()
    }
    /// Reads only explicit non-secret governance evidence. No private data root.
    pub fn load(
        root: &std::path::Path,
        review: &mut dyn crate::ports::Review,
        ids: &dyn crate::ports::Ids,
        clock: &dyn crate::ports::Clock,
    ) -> crate::Result<Self> {
        Self::load_inner(root, review, ids, clock, true)
    }
    /// Non-authorizing inspection for engineering fixtures and registration review.
    /// It returns only a policy declaration, never a network/storage capability.
    pub fn inspect(
        root: &std::path::Path,
        review: &mut dyn crate::ports::Review,
        ids: &dyn crate::ports::Ids,
        clock: &dyn crate::ports::Clock,
    ) -> crate::Result<AssetProfile> {
        Ok(Self::load_inner(root, review, ids, clock, false)?.profile)
    }
    fn load_inner(
        root: &std::path::Path,
        review: &mut dyn crate::ports::Review,
        ids: &dyn crate::ports::Ids,
        clock: &dyn crate::ports::Clock,
        production: bool,
    ) -> crate::Result<Self> {
        use crate::{Error, canonical};
        use serde_json::Value;
        let fail = || Error::new("OWNER_OPERATION_NOT_ADMITTED");
        fn read(root: &std::path::Path, name: &str) -> crate::Result<Vec<u8>> {
            use std::path::Component;
            let p = root.join(name);
            if std::path::Path::new(name).is_absolute()
                || std::path::Path::new(name)
                    .components()
                    .any(|c| !matches!(c, Component::Normal(_)))
                || p.canonicalize()
                    .map_err(|_| crate::Error::new("OWNER_EVIDENCE"))?
                    != p
            {
                return Err(crate::Error::new("OWNER_EVIDENCE"));
            }
            let m =
                std::fs::symlink_metadata(&p).map_err(|_| crate::Error::new("OWNER_EVIDENCE"))?;
            if !m.is_file() || m.len() > 4 * 1024 * 1024 {
                return Err(crate::Error::new("OWNER_EVIDENCE"));
            }
            std::fs::read(p).map_err(|_| crate::Error::new("OWNER_EVIDENCE"))
        }
        if !root.is_absolute() || root.canonicalize().map_err(|_| fail())? != root {
            return Err(fail());
        }
        let a: Value = serde_json::from_slice(&read(root, ".ai-context/ACTIVE_TASK.json")?)
            .map_err(|_| fail())?;
        let plan: Value =
            serde_json::from_slice(&read(root, "tests/test-plan.json")?).map_err(|_| fail())?;
        if a["real_data_authorized"] != true
            || a["status"] != "IN_PROGRESS"
            || !a["product_writer"].is_null()
            || a["commands"] != serde_json::json!([])
            || plan["commands"] != serde_json::json!([])
            || ["product_write", "product_execution", "network"]
                .iter()
                .any(|k| a["capabilities"][k] != false)
        {
            return Err(fail());
        }
        let path = a["authorization_manifest"].as_str().ok_or_else(fail)?;
        if !path.starts_with("delivery/") {
            return Err(fail());
        }
        let raw = read(root, path)?;
        if canonical::sha256(&raw) != a["authorization_sha256"] {
            return Err(fail());
        }
        let g: Value = serde_json::from_slice(&raw).map_err(|_| fail())?;
        let op = &a["owner_operation"];
        if op != &g["owner_operation"]
            || g["real_data_authorized"] != true
            || g["commands"] != serde_json::json!([])
            || op["format"] != "PTDS-OWNER-OPERATION/1"
            || op["actor"] != "Oss"
        {
            return Err(fail());
        }
        let text =
            String::from_utf8(read(root, ".ai-context/DECISIONS.md")?).map_err(|_| fail())?;
        let decision = a["authorization_decision"].as_str().ok_or_else(fail)?;
        let section = text
            .split(&format!("## {decision} "))
            .nth(1)
            .ok_or_else(fail)?
            .split("\n## ")
            .next()
            .ok_or_else(fail)?;
        let registration_digest = canonical::sha256(&canonical::bytes(op)?);
        if !section.contains(&format!("Authorization-Manifest: {path}"))
            || !section.contains(&format!(
                "Authorization-SHA256: {}",
                canonical::sha256(&raw)
            ))
            || !section.contains(&format!("Owner-Operation-SHA256: {registration_digest}"))
        {
            return Err(fail());
        }
        let evidence = std::cell::RefCell::new(vec![
            (
                root.join(".ai-context/ACTIVE_TASK.json"),
                canonical::sha256(&read(root, ".ai-context/ACTIVE_TASK.json")?),
            ),
            (
                root.join("tests/test-plan.json"),
                canonical::sha256(&read(root, "tests/test-plan.json")?),
            ),
            (
                root.join(".ai-context/DECISIONS.md"),
                canonical::sha256(text.as_bytes()),
            ),
            (root.join(path), canonical::sha256(&raw)),
        ]);
        let reference = |v: &Value| -> crate::Result<Vec<u8>> {
            let n = v["path"].as_str().ok_or_else(fail)?;
            if !n.starts_with("delivery/") {
                return Err(fail());
            }
            let bytes = read(root, n)?;
            if canonical::sha256(&bytes) != v["sha256"] {
                return Err(fail());
            }
            evidence
                .borrow_mut()
                .push((root.join(n), canonical::sha256(&bytes)));
            Ok(bytes)
        };
        let candidate: Value =
            serde_json::from_slice(&reference(&op["candidate"])?).map_err(|_| fail())?;
        let exe = std::env::current_exe()
            .map_err(|_| fail())?
            .canonicalize()
            .map_err(|_| fail())?;
        let name = exe
            .strip_prefix(root)
            .map_err(|_| fail())?
            .to_str()
            .ok_or_else(fail)?;
        let bytes = std::fs::read(&exe).map_err(|_| fail())?;
        if candidate["files"][name] != canonical::sha256(&bytes) {
            return Err(fail());
        }
        // Only the frozen production entrypoint can receive a production operation.
        // Test executables and fixture manifests may exercise validation but cannot
        // mint a capability consumed by LiveWire or a production Store.
        if production
            && (candidate["production_entrypoint"] != name
                || exe.file_name().and_then(|n| n.to_str()) != Some("ptds"))
        {
            return Err(fail());
        }
        let audit: Value =
            serde_json::from_slice(&reference(&op["independent_review"])?).map_err(|_| fail())?;
        if (production && audit["classification"] != "INDEPENDENT_REVIEW")
            || audit["verdict"] != "ACCEPT_OURA_REAL_IMPLEMENTATION"
            || audit["candidate_manifest_sha256"] != op["candidate"]["sha256"]
        {
            return Err(fail());
        }
        for key in ["G01", "G02", "G03", "G04", "G05"] {
            if op["gates"][key]["status"] != "SATISFIED" {
                return Err(fail());
            }
            reference(&op["gates"][key]["evidence"])?;
        }
        let config: Value = serde_json::from_slice(&reference(&op["gates"]["G03"]["evidence"])?)
            .map_err(|_| fail())?;
        let client_id = config["client_id"].as_str().ok_or_else(fail)?.to_owned();
        let redirect = config["registered_redirect"]
            .as_str()
            .ok_or_else(fail)?
            .to_owned();
        if client_id.is_empty()
            || client_id.len() > 128
            || client_id.starts_with("SYNTHETIC-")
            || client_id.chars().any(char::is_control)
            || redirect != "http://127.0.0.1:8765/oauth/oura/callback"
        {
            return Err(fail());
        }
        let mode = match op["mode"].as_str() {
            Some("CONFORMITY_CHECK")
                if op["formal_save"] == false
                    && op["gates"]["G06"] == serde_json::json!({"status":"NOT_RUN"}) =>
            {
                Operation::ConformityCheck
            }
            Some("SAVE") if op["formal_save"] == true && op["gates"]["G06"]["status"] == "PASS" => {
                reference(&op["gates"]["G06"]["evidence"])?;
                Operation::Save
            }
            _ => return Err(fail()),
        };
        let scope = &op["scope"];
        if scope["nature"] != "REAL"
            || scope["purpose"] != "LOCAL_PERSONAL_OURA"
            || scope["foreground_only"] != true
            || scope["log_response_body"] != false
            || scope["collections"] != serde_json::json!(["daily_activity", "sleep"])
            || scope["fields"]
                != serde_json::json!({"daily_activity":["id","day","steps","timestamp"],"sleep":["id","day","total_sleep_duration","bedtime_start","bedtime_end","type"]})
        {
            return Err(fail());
        }
        let string = |k: &str| scope[k].as_str().map(str::to_owned).ok_or_else(fail);
        let window = crate::provider_api::Window {
            start_day: string("start_day")?,
            end_day: string("end_day")?,
            last_completed_vendor_day: string("last_completed_vendor_day")?,
        };
        window.validate_incremental()?;
        let profile = AssetProfile::production(
            op["gates"]["G01"]["evidence"]["sha256"]
                .as_str()
                .ok_or_else(fail)?
                .into(),
        );
        profile.validate()?;
        if review.confirm(
            "OWNER_OPERATION",
            &ids.next()?,
            &String::from_utf8(canonical::bytes(op)?).map_err(|_| fail())?,
        )? != crate::ports::ReviewKind::InteractiveUnverified
        {
            return Err(fail());
        }
        Ok(Self {
            profile,
            window,
            mode,
            issued_ms: clock.millis(),
            registration_digest,
            evidence: evidence.into_inner(),
            client_id,
            redirect,
        })
    }
}
