//! A compatibility configuration deliberately installed by the owner of one node.
//! Endpoints and the grant are code-owned. The selected document contains no secret.
use super::http::Profile;
use super::{ROUTE, Secret};
use crate::oura_credentials::Vault;
use ptds_app::{Error, Result, canonical, commands::Context};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ClientAuthentication {
    None,
    ClientSecretPost,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeProfile {
    format: String,
    source: String,
    revision: String,
    client_id: String,
    auth_method: ClientAuthentication,
}

fn invalid() -> Error {
    Error::new("EIGHT_PROFILE_INVALID")
}

impl NodeProfile {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > 4096 {
            return Err(invalid());
        }
        let doc: Self = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        doc.validate()?;
        Ok(doc)
    }

    fn validate(&self) -> Result<()> {
        let tag = |s: &str| !s.is_empty() && s.len() <= 96
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
        if self.format != "PTDS_EIGHT_NODE_CLIENT_1" || !tag(&self.source)
            || !tag(&self.revision) || self.client_id.is_empty() || self.client_id.len() > 256
            || !self.client_id.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn needs_key(&self) -> bool {
        self.auth_method == ClientAuthentication::ClientSecretPost
    }

    pub fn slot(context: &Context) -> Result<String> {
        canonical::digest("input/1", &json!(["eight-node-client/1", ROUTE,
            context.space, context.branch, context.principal, context.epoch]))
    }

    fn key<'a>(&self, secret: Option<&'a Secret>) -> Result<Option<&'a str>> {
        if self.needs_key() != secret.is_some() { return Err(invalid()); }
        secret.map(|v| std::str::from_utf8(&v.0).ok().filter(|s| !s.is_empty()
            && s.len() <= 4096 && s.bytes().all(|b| b.is_ascii_graphic())).ok_or_else(invalid)).transpose()
    }

    pub fn install(&self, vault: &mut dyn Vault, context: &Context, key: Option<&Secret>) -> Result<()> {
        self.validate()?;
        let record = serde_json::to_vec(&(self, self.key(key)?)).map_err(|_| invalid())?;
        // One write commits both the descriptor and any locally entered secret.
        vault.save(&Self::slot(context)?, &Secret::new(record)?)
    }

    pub fn load(vault: &dyn Vault, context: &Context) -> Result<Option<Profile>> {
        let raw = match vault.load(&Self::slot(context)?) {
            Ok(v) => v,
            Err(e) if e.code == "CREDENTIAL_MISSING" => return Ok(None),
            Err(e) => return Err(e),
        };
        // JSON escaping is valid for graphic client secrets. Zeroize the decoded copy.
        let (doc, key): (Self, Option<String>) = serde_json::from_slice(&raw.0).map_err(|_| invalid())?;
        let key = key.map(|k| Secret::new(k.into_bytes())).transpose()?;
        doc.validate()?;
        doc.key(key.as_ref())?;
        Ok(Some(Profile::local(doc.source, doc.revision, doc.client_id, key)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct MemoryVault(HashMap<String, Vec<u8>>);
    impl Vault for MemoryVault {
        fn load(&self, slot: &str) -> Result<Secret> {
            Secret::new(self.0.get(slot).ok_or_else(|| Error::new("CREDENTIAL_MISSING"))?.clone())
        }
        fn save(&mut self, slot: &str, value: &Secret) -> Result<()> {
            self.0.insert(slot.to_owned(), value.0.to_vec()); Ok(())
        }
        fn erase(&mut self, slot: &str) -> Result<()> { self.0.remove(slot); Ok(()) }
    }

    fn context(space: &str) -> Context {
        Context {space:space.into(), branch:"main".into(), principal:"owner".into(),
            session:"open-1".into(), generation:"one".into(), epoch:"epoch".into()}
    }
    fn public() -> serde_json::Value {
        json!({"format":"PTDS_EIGHT_NODE_CLIENT_1","source":"synthetic.operator",
            "revision":"v1","client_id":"synthetic-example","auth_method":"client_secret_post"})
    }

    #[test]
    fn profile_is_scoped_atomic_and_survives_new_session() {
        let mut vault=MemoryVault::default();
        let a=context("a"); let mut reopened=a.clone(); reopened.session="new".into();
        let settings=NodeProfile::parse(&serde_json::to_vec(&public()).unwrap()).unwrap();
        assert!(NodeProfile::load(&vault,&a).unwrap().is_none());
        assert!(settings.install(&mut vault,&a,None).is_err());
        assert!(vault.0.is_empty());
        let key=Secret::new(b"synthetic-only".to_vec()).unwrap();
        settings.install(&mut vault,&a,Some(&key)).unwrap();
        assert_eq!(vault.0.len(),1);
        let restored=NodeProfile::load(&vault,&reopened).unwrap().unwrap();
        assert_eq!(restored.node_source(),Some("synthetic.operator"));
        assert!(NodeProfile::load(&vault,&context("b")).unwrap().is_none());
        for change in ["branch","epoch","principal"] {
            let mut other=a.clone();
            match change {"branch"=>other.branch="two".into(), "epoch"=>other.epoch="next".into(), _=>other.principal="someone".into()}
            assert!(NodeProfile::load(&vault,&other).unwrap().is_none());
        }
        let mut alternate=public(); alternate["source"]=json!("another.operator");
        let changed=NodeProfile::parse(&serde_json::to_vec(&alternate).unwrap()).unwrap();
        changed.install(&mut vault,&a,Some(&key)).unwrap();
        assert_ne!(restored.identity().unwrap(),NodeProfile::load(&vault,&a).unwrap().unwrap().identity().unwrap());
        assert!(changed.install(&mut vault,&a,None).is_err());
        assert_eq!(NodeProfile::load(&vault,&a).unwrap().unwrap().node_source(),Some("another.operator"));
    }

    #[test]
    fn import_accepts_only_public_descriptor_shape() {
        for key in ["auth_url","data_url","headers","grant","password","access_token","client_secret","userId","outcome"] {
            let mut doc=public(); doc[key]=json!("unrequested-input");
            assert!(NodeProfile::parse(&serde_json::to_vec(&doc).unwrap()).is_err());
        }
        let mut doc=public();doc["auth_method"]=json!("none");
        let settings=NodeProfile::parse(&serde_json::to_vec(&doc).unwrap()).unwrap();
        let mut vault=MemoryVault::default();let a=context("a");
        let extraneous=Secret::new(b"synthetic".to_vec()).unwrap();
        assert!(settings.install(&mut vault,&a,Some(&extraneous)).is_err());
        settings.install(&mut vault,&a,None).unwrap();
        assert!(NodeProfile::load(&vault,&a).unwrap().is_some());
        assert!(NodeProfile::parse(&vec![b'x';4097]).is_err());
        assert!(NodeProfile::parse(br#"{"http_status":200,"access_token_present":true}"#).is_err());
    }
}
