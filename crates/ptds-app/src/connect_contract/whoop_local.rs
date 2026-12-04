//! Owner-Mac WHOOP supplement. Verification is separate from installation, a
//! user start instruction, token delivery and access to the health collections.
use super::*;
use crate::commands::Context;

pub const REDIRECT: &str = "http://localhost:8781/oauth/whoop/callback";
/// Historical supplement defaults. New software settings carry their own signed redirect.
pub fn callback(production: bool) -> (&'static str, u16) {
    if !production && option_env!("PTDS_ISOLATED_WHOOP_CALLBACK") == Some("19581") {
        ("http://localhost:19581/oauth/whoop/callback", 19581)
    } else { (REDIRECT, 8781) }
}
pub const LOCAL_APP: &str = "ptds.connect.whoop.local";
pub const LOCAL_POLICY: &str = "ptds.whoop.local.cycles-sleep";
pub const LOCAL_VERSION: &str = "1";
const LOCAL_FORMAT: &str = "PTDS-WHOOP-LOCAL-SUPPLEMENT/1";
const APPLICATION_FORMAT: &str = "PTDS-WHOOP-APPLICATION/1";

impl RuntimeAdmission {
    /// The base signature establishes the software publisher. Each settings envelope
    /// and the subsequent account and Store decisions are verified independently.
    pub fn check_local_whoop_upgrade(&self) -> Result<()> {
        self.check_health_profile()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalWhoopBinding {
    pub installation: String,
    pub base_file_sha256: String,
    pub space: String,
    pub principal: String,
    pub branch: String,
    pub epoch: String,
    pub installation_public_key: String,
}

impl LocalWhoopBinding {
    pub fn from_session(base: &RuntimeAdmission, ctx: &Context, key: String) -> Self {
        Self { installation: base.installation.clone(), base_file_sha256: base.file_digest.clone(),
            space: ctx.space.clone(), principal: ctx.principal.clone(), branch: ctx.branch.clone(),
            epoch: ctx.epoch.clone(), installation_public_key: key }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalWhoopGrant {
    format: String,
    environment: String,
    base_file_sha256: String,
    installation: String,
    space: String,
    principal: String,
    branch: String,
    epoch: String,
    installation_public_key: String,
    client_id: String,
    redirect_uri: String,
    authorize_endpoint: String,
    token_endpoint: String,
    scope: String,
    issued_unix: String,
    expires_unix: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedLocalWhoop {
    pub grant: LocalWhoopGrant,
    pub signature: String,
}

/// Public application settings can accompany the software. They contain no node
/// credentials, subject, installation key or permission to read or save.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WhoopApplication {
    pub format: String,
    pub environment: String,
    pub base_file_sha256: String,
    pub client_id: String,
    pub redirect_uri: String,
    pub scope: String,
    pub issued_unix: String,
    pub expires_unix: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedWhoopApplication {
    pub grant: WhoopApplication,
    pub signature: String,
}

pub fn callback_endpoint(uri: &str) -> Result<(&'static str, u16)> {
    let origin = uri.strip_suffix("/oauth/whoop/callback")
        .ok_or_else(|| Error::new("CALLBACK_FORMAT"))?;
    direct_callback_endpoint(origin)
}

fn validate_app(id: &str, redirect: &str) -> Result<()> {
    if id.is_empty() || id.len() > 256 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b)) {
        return Err(Error::new("WHOOP_CLIENT_ID"));
    }
    callback_endpoint(redirect)?;
    Ok(())
}

impl LocalWhoopGrant {
    /// Engineering fixtures have a built-in application. Production needs signed settings.
    pub fn prepare(base: &RuntimeAdmission, context: &LocalWhoopBinding,
                   start: &str, end: &str, now: u64) -> Result<Self> {
        Self::bound(base, context, start, end, now, None)
    }

    /// Derive a node supplement within the signed software application's validity window.
    pub fn prepare_from_application(raw: &[u8], base: &RuntimeAdmission, context: &LocalWhoopBinding,
                                    start: &str, end: &str, now: u64) -> Result<Self> {
        let mut grant = Self::verify(raw, base, context, now)?;
        if grant.format != APPLICATION_FORMAT {
            return Err(Error::new("WHOOP_SUPPLEMENT_FORMAT"));
        }
        let issued = crate::grants::uint(start)?;
        let expires = crate::grants::uint(end)?;
        if issued < crate::grants::uint(&grant.issued_unix)? || expires > crate::grants::uint(&grant.expires_unix)?
            || !(issued..expires).contains(&now) {
            return Err(Error::new("WHOOP_SUPPLEMENT_BINDING"));
        }
        grant.format = LOCAL_FORMAT.into();
        grant.issued_unix = start.into();
        grant.expires_unix = end.into();
        Ok(grant)
    }

    fn bound(base: &RuntimeAdmission, context: &LocalWhoopBinding, start: &str, end: &str,
             now: u64, application: Option<(&str, &str)>) -> Result<Self> {
        if let Some((id, redirect)) = application {
            validate_app(id, redirect)?;
            if base.is_production() && (id.starts_with("SYNTHETIC-") || id.starts_with("REQUIRES_")) {
                return Err(Error::new("WHOOP_CLIENT_ID"));
            }
        }
        base.check_health_profile()?;
        base.current(now)?;
        for id in [&context.space, &context.principal, &context.branch] {
            crate::grants::id(id)?;
        }
        let issued = crate::grants::uint(start)?;
        let expires = crate::grants::uint(end)?;
        let public_key = context.installation_public_key.as_str();
        if context.installation != base.installation || context.base_file_sha256 != base.file_digest
            || !health7_hash(public_key) || public_key.bytes().all(|b| b == b'0')
            || crate::grants::uint(&context.epoch)? == 0
            || issued < crate::grants::uint(&base.release.issued_unix)?
            || expires > crate::grants::uint(&base.release.expires_unix)?
            || !(issued..expires).contains(&now) {
            return Err(Error::new("WHOOP_SUPPLEMENT_BINDING"));
        }
        let (client_id, redirect_uri) = match application {
            Some(settings) => settings,
            None if base.is_production() => return Err(Error::new("WHOOP_APP_NOT_CONFIGURED")),
            None => ("SYNTHETIC-WHOOP", callback(false).0),
        };
        let (authorize, token) = oauth_endpoints("WHOOP")?;
        Ok(Self {
            format: LOCAL_FORMAT.into(),
            environment: base.release.environment.clone(),
            base_file_sha256: base.file_digest.clone(), installation: base.installation.clone(),
            space: context.space.clone(), principal: context.principal.clone(),
            branch: context.branch.clone(), epoch: context.epoch.clone(),
            installation_public_key: public_key.into(),
            client_id: client_id.into(), redirect_uri: redirect_uri.into(), authorize_endpoint: authorize.into(),
            token_endpoint: token.into(), scope: WHOOP_STANDING_SCOPE.into(),
            issued_unix: start.into(), expires_unix: end.into(),
        })
    }

    pub fn redirect_uri(&self) -> &str { &self.redirect_uri }
    pub fn client_id(&self) -> &str { &self.client_id }
    pub fn valid_at(&self, now: u64) -> Result<()> {
        if (crate::grants::uint(&self.issued_unix)?..crate::grants::uint(&self.expires_unix)?).contains(&now) {
            Ok(())
        } else {
            Err(Error::new("WHOOP_SUPPLEMENT_EXPIRED"))
        }
    }
    pub fn application_record(&self) -> serde_json::Value {
        serde_json::json!({"app_id":LOCAL_APP,"version":LOCAL_VERSION,"provider":"WHOOP",
            "client_id":self.client_id,"redirect_uri":self.redirect_uri,
            "authorize_endpoint":self.authorize_endpoint,"token_endpoint":self.token_endpoint})
    }

    pub fn policy_record(&self) -> serde_json::Value {
        let mut policy = serde_json::json!({"policy_id":LOCAL_POLICY,"version":LOCAL_VERSION,
            "supplement_format":self.format,"scope":self.scope,"collections":["cycle","sleep"],
            "base_file_sha256":self.base_file_sha256,"installation_public_key":self.installation_public_key});
        if self.format == APPLICATION_FORMAT {
            policy["node"] = serde_json::json!({"installation":self.installation,"space":self.space,
                "principal":self.principal,"branch":self.branch,"epoch":self.epoch});
        }
        policy
    }

    pub fn verify(raw: &[u8], base: &RuntimeAdmission, context: &LocalWhoopBinding, now: u64) -> Result<Self> {
        if raw.len() > 16384 { return Err(Error::new("WHOOP_SUPPLEMENT_SIZE")); }
        let envelope: serde_json::Value = serde_json::from_slice(raw)
            .map_err(|_| Error::new("WHOOP_SUPPLEMENT_FORMAT"))?;
        if envelope["grant"]["format"] == APPLICATION_FORMAT {
            let signed: SignedWhoopApplication = serde_json::from_slice(raw)
                .map_err(|_| Error::new("WHOOP_SUPPLEMENT_FORMAT"))?;
            let app = signed.grant;
            let payload = canonical::bytes(&canonical::value(&app)?)?;
            UnparsedPublicKey::new(&ED25519, &base.verification_key)
                .verify(&payload, &unhex(&signed.signature)?)
                .map_err(|_| Error::new("WHOOP_SUPPLEMENT_SIGNATURE"))?;
            if app.base_file_sha256 != base.file_digest() || app.environment != base.release().environment
                || app.scope != WHOOP_STANDING_SCOPE {
                return Err(Error::new("WHOOP_SUPPLEMENT_BINDING"));
            }
            let mut bound = Self::bound(base, context, &app.issued_unix, &app.expires_unix, now,
                                        Some((&app.client_id, &app.redirect_uri)))?;
            bound.format = app.format;
            return Ok(bound);
        }
        let signed: SignedLocalWhoop = serde_json::from_slice(raw)
            .map_err(|_| Error::new("WHOOP_SUPPLEMENT_FORMAT"))?;
        let payload = canonical::bytes(&canonical::value(&signed.grant)?)?;
        UnparsedPublicKey::new(&ED25519, &base.verification_key)
            .verify(&payload, &unhex(&signed.signature)?)
            .map_err(|_| Error::new("WHOOP_SUPPLEMENT_SIGNATURE"))?;
        let g = signed.grant;
        g.valid_at(now)?;
        let expected = Self::bound(base, context, &g.issued_unix, &g.expires_unix, now,
                                   Some((&g.client_id, &g.redirect_uri)))?;
        if g != expected { return Err(Error::new("WHOOP_SUPPLEMENT_BINDING")); }
        Ok(g)
    }
}

/// Proof for a single fetch plan. This can only be constructed from verified
/// signed settings. The Store independently checks the standing instruction
/// before release of the bearer and again before committing its result.
#[derive(Clone)]
pub struct LocalWhoopProjection {
    plan: crate::provider_api::FetchPlan,
    grant: LocalWhoopGrant,
}
impl LocalWhoopProjection {
    pub fn verify(raw:&[u8],base:&RuntimeAdmission,binding:&LocalWhoopBinding,
        plan:&crate::provider_api::FetchPlan,now:u64)->Result<Self> {
        let grant=LocalWhoopGrant::verify(raw,base,binding,now)?;
        plan.validate()?;
        if plan.context.space!=binding.space || plan.context.principal!=binding.principal
            || plan.context.branch!=binding.branch || plan.context.epoch!=binding.epoch
            || plan.nature!=base.profile().nature || plan.admission_digest.as_deref()!=Some(&base.profile().digest()?) {
            return Err(Error::new("WHOOP_SUPPLEMENT_BINDING"));
        }
        Ok(Self{plan:plan.clone(),grant})
    }
    pub fn matches(&self,plan:&crate::provider_api::FetchPlan)->bool {&self.plan==plan}
    pub fn current(&self,now:u64)->Result<()> {
        if !(crate::grants::uint(&self.grant.issued_unix)?..crate::grants::uint(&self.grant.expires_unix)?).contains(&now) {
            return Err(Error::new("WHOOP_SUPPLEMENT_EXPIRED"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

    const NOW: u64 = 1794528000;
    fn fixture() -> (RuntimeAdmission, Ed25519KeyPair, LocalWhoopBinding) {
        let key = Ed25519KeyPair::from_seed_unchecked(&[37; 32]).unwrap();
        let f: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
        let mut release: SignedRelease = serde_json::from_str(f["signed"]["base_file"].as_str().unwrap()).unwrap();
        release.signature = hex(key.sign(&canonical::bytes(&canonical::value(&release.release).unwrap()).unwrap()).as_ref());
        let installation = "d".repeat(32);
        let base = RuntimeAdmission::engineering(&serde_json::to_vec(&release).unwrap(),
            key.public_key().as_ref(), &installation, NOW).unwrap();
        let context = Context { space: "1".repeat(32), principal: "2".repeat(32), branch: "3".repeat(32),
            epoch: "1".into(), generation: "1".into(), session: "4".repeat(32) };
        let binding = LocalWhoopBinding::from_session(&base, &context, "ab".repeat(32));
        (base, key, binding)
    }
    #[test]
    fn software_settings_bind_two_nodes_without_reusing_their_grants() {
        let (a,key,first) = fixture();
        let mut b = a.clone();
        b.installation = "c".repeat(32);
        let ctx = Context { space:"5".repeat(32), principal:"6".repeat(32), branch:"7".repeat(32),
            epoch:"2".into(), generation:"1".into(), session:"8".repeat(32) };
        let second = LocalWhoopBinding::from_session(&b, &ctx, "cd".repeat(32));
        let app = WhoopApplication { format:"PTDS-WHOOP-APPLICATION/1".into(),
            environment:a.release().environment.clone(), base_file_sha256:a.file_digest().into(),
            client_id:"ptds-independent-application".into(), redirect_uri:"http://127.0.0.1:17323/oauth/whoop/callback".into(),
            scope:WHOOP_STANDING_SCOPE.into(), issued_unix:NOW.to_string(), expires_unix:(NOW+600).to_string() };
        let signature = hex(key.sign(&canonical::bytes(&canonical::value(&app).unwrap()).unwrap()).as_ref());
        let bytes = serde_json::to_vec(&SignedWhoopApplication { grant:app, signature }).unwrap();
        let one=LocalWhoopGrant::verify(&bytes,&a,&first,NOW).unwrap();
        let two=LocalWhoopGrant::verify(&bytes,&b,&second,NOW).unwrap();
        assert_eq!(one.application_record(),two.application_record());
        assert_eq!(callback_endpoint(two.redirect_uri()).unwrap(),("127.0.0.1",17323));
        assert_ne!(one.installation,two.installation);
        assert_ne!(one.space,two.space);
        assert_ne!(one.principal,two.principal);
        assert_ne!(one.policy_record(),two.policy_record());
        assert!(LocalWhoopGrant::verify(&bytes,&b,&first,NOW).is_err());
        assert!(LocalWhoopGrant::verify(&bytes,&a,&first,NOW+600).is_err());
        let mut altered:serde_json::Value=serde_json::from_slice(&bytes).unwrap();
        altered["grant"]["client_id"]=serde_json::json!("other-id");
        assert!(LocalWhoopGrant::verify(&serde_json::to_vec(&altered).unwrap(),&a,&first,NOW).is_err());
        assert!(callback_endpoint("http://localhost:17323/oauth/oura/callback").is_err());
        assert!(callback_endpoint("https://example.invalid/oauth/whoop/callback").is_err());
    }

    fn sign(g: &LocalWhoopGrant, key: &Ed25519KeyPair) -> Vec<u8> {
        let signature = hex(key.sign(&canonical::bytes(&canonical::value(g).unwrap()).unwrap()).as_ref());
        serde_json::to_vec(&SignedLocalWhoop { grant: g.clone(), signature }).unwrap()
    }
    #[test]
    fn local_supplement_cannot_replace_oura_or_retarget_the_broker() {
        let (base,key,b) = fixture();
        let g = LocalWhoopGrant::prepare(&base,&b,&NOW.to_string(),&(NOW+600).to_string(),NOW).unwrap();
        let bytes = sign(&g,&key);
        assert_eq!(LocalWhoopGrant::verify(&bytes,&base,&b,NOW).unwrap(),g);
        assert!(base.provider("OURA",NOW).is_ok());
        assert!(base.provider("WHOOP",NOW).is_err());
        let mut alternate = g.clone();
        alternate.client_id = "another-app".into();
        alternate.redirect_uri = "http://127.0.0.1:18437/oauth/whoop/callback".into();
        assert_eq!(LocalWhoopGrant::verify(&sign(&alternate,&key),&base,&b,NOW).unwrap(),alternate);
        for alter in ["client","endpoint","redirect","scope","env","base"] {
            let mut other=g.clone();
            match alter {
                "client"=> other.client_id="invalid application identifier".into(),
                "endpoint"=> other.token_endpoint="https://example.invalid/token".into(),
                "redirect"=> other.redirect_uri="http://localhost:8780/oauth/oura/callback".into(),
                "scope"=> other.scope.push_str(" read:profile"),
                "env"=> other.environment="PRODUCTION".into(),
                _=> other.base_file_sha256="f".repeat(64),
            }
            assert!(LocalWhoopGrant::verify(&sign(&other,&key),&base,&b,NOW).is_err());
        }
        assert!(LocalWhoopGrant::verify(&sign(&g,&Ed25519KeyPair::from_seed_unchecked(&[71;32]).unwrap()),&base,&b,NOW).is_err());
        for alter in ["space","principal","branch","epoch","installation","proof"] {
            let mut other=b.clone();
            let field=match alter {"space"=>&mut other.space,"principal"=>&mut other.principal,
                "branch"=>&mut other.branch,"epoch"=>&mut other.epoch,"installation"=>&mut other.installation,
                _=>&mut other.installation_public_key};
            *field=if alter=="epoch" {"2".into()} else {"ef".repeat(field.len()/2)};
            assert!(LocalWhoopGrant::verify(&bytes,&base,&other,NOW).is_err());
        }
        assert!(LocalWhoopGrant::verify(&bytes,&base,&b,NOW+600).is_err());
    }
}
