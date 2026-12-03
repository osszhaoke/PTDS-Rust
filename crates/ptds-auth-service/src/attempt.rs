mod exchange;
mod refresh;
pub(crate) use exchange::{Prepared, TokenWork};

use crate::{config::Config, token::Journal};
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use ptds_app::{
    Error, Result, canonical,
    connect_contract::{AuthBinding, ProofEnvelope, hex},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use zeroize::{Zeroize, Zeroizing};
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    pub token_type: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub expires_in: Option<u64>,
    #[serde(default)]
    pub subject: Option<String>,
}
impl Drop for Tokens {
    fn drop(&mut self) {
        self.access_token.zeroize();
        self.refresh_token.zeroize();
    }
}
#[derive(Serialize, Deserialize)]
pub struct Attempt {
    #[serde(skip)]
    pub(crate) language: Option<ptds_app::ui_locale::Language>,
    /// Set exclusively by the state-bound denial callback while still PREPARED.
    #[serde(default)]
    pub(crate) denied_before_exchange: bool,
    pub binding: AuthBinding,
    pub nonce: String,
    pub state: String,
    pub created: u64,
    pub delivery_until: u64,
    pub oauth_state: String,
    pub verifier: String,
    pub token: Option<Tokens>,
    pub ack_digest: Option<String>,
    pub operation: String,
}
impl Drop for Attempt {
    fn drop(&mut self) {
        self.oauth_state.zeroize();
        self.verifier.zeroize();
    }
}
#[derive(Serialize, Deserialize)]
pub struct Connection {
    pub binding: AuthBinding,
    pub active_generation: u64,
    pub pending: Option<String>,
    pub revoked: bool,
    #[serde(default)]
    pub revoked_at: Option<u64>,
    pub subject: Option<String>,
    pub refresh_digest: String,
}
#[derive(Default, Serialize, Deserialize)]
pub struct State {
    pub attempts: BTreeMap<String, Attempt>,
    pub connections: BTreeMap<String, Connection>,
    pub rate: BTreeMap<String, (u64, u64)>,
    pub app_rate: (u64, u64),
}
pub struct Service {
    pub config: Config,
    pub state: State,
    journal: Journal,
    poisoned: bool,
    client: reqwest::Client,
}
fn random(n: usize) -> Result<String> {
    let mut b = vec![0; n];
    SystemRandom::new()
        .fill(&mut b)
        .map_err(|_| Error::new("RANDOM_UNAVAILABLE"))?;
    Ok(hex(&b))
}
impl Service {
    pub fn open(config: Config, root: &std::path::Path, key: &[u8]) -> Result<Self> {
        config.validate()?;
        let journal = Journal::open(root, key)?;
        let state = match journal.load()? {
            None => State::default(),
            Some(raw) => {
                serde_json::from_slice(&raw).map_err(|_| Error::new("SERVICE_INTEGRITY"))?
            }
        };
        let client = reqwest::Client::builder()
            .no_proxy()
            .user_agent("PTDS-Connect-Auth/0.2")
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|_| Error::new("SERVICE_HTTP"))?;
        let mut s = Self {
            config,
            state,
            journal,
            poisoned: false,
            client,
        };
        for a in s.state.attempts.values_mut() {
            if a.state == "EXCHANGING" || a.state == "REFRESH_IN_FLIGHT" {
                a.state = "DELIVERY_UNKNOWN".into();
                a.verifier.zeroize();
            }
        }
        s.persist()?;
        Ok(s)
    }
    fn persist(&mut self) -> Result<()> {
        if self.poisoned {
            return Err(Error::new("SERVICE_STORAGE_UNKNOWN"));
        }
        if let Err(e) = self.journal.save(&self.state) {
            self.poisoned = true;
            return Err(e);
        }
        Ok(())
    }
    pub fn maintain(&mut self, now: u64) -> Result<()> {
        self.expire(now)
    }
    fn expire(&mut self, now: u64) -> Result<()> {
        if self.poisoned {
            return Err(Error::new("SERVICE_STORAGE_UNKNOWN"));
        }
        let mut dirty = false;
        for a in self.state.attempts.values_mut() {
            if now < a.created {
                return Err(Error::new("SERVICE_CLOCK"));
            }
            if matches!(a.state.as_str(), "EXCHANGING" | "REFRESH_IN_FLIGHT") && now - a.created >= 300 {
                // The single-use request may already have reached the vendor.
                // Keep its original identity; expiry cannot authorize publication or replay.
                dirty = true;
                a.state = "DELIVERY_UNKNOWN".into();
                a.token = None;
                a.verifier.zeroize();
                a.oauth_state.zeroize();
            }
            if (["CHALLENGE", "PREPARED"].contains(&a.state.as_str()) && now - a.created >= 300)
                || (a.state == "DELIVERY_READY" && now >= a.delivery_until)
            {
                dirty = true;
                a.state = "EXPIRED".into();
                a.token = None;
                a.verifier.zeroize();
                a.oauth_state.zeroize();
            }
        }
        let before = (
            self.state.attempts.len(),
            self.state.connections.len(),
            self.state.rate.len(),
        );
        self.state.attempts.retain(|_, a| now - a.created < 86400);
        self.state.connections.retain(|_, c| {
            !c.revoked || c.revoked_at.is_none_or(|t| now.saturating_sub(t) < 86400)
        });
        self.state.rate.retain(|_, r| now.saturating_sub(r.0) < 60);
        dirty |= before
            != (
                self.state.attempts.len(),
                self.state.connections.len(),
                self.state.rate.len(),
            );
        if dirty { self.persist() } else { Ok(()) }
    }
    pub fn challenge(&mut self, b: AuthBinding, source: &str, now: u64) -> Result<Value> {
        self.expire(now)?;
        b.validate()?;
        if b.app_id != self.config.app_id || b.app_version != self.config.app_version {
            return Err(Error::new("AUTH_APP_MISMATCH"));
        }
        self.config.client(&b.provider)?;
        let pending = |a: &&Attempt| {
            [
                "CHALLENGE",
                "PREPARED",
                "EXCHANGING",
                "DELIVERY_READY",
                "REFRESH_IN_FLIGHT",
            ]
            .contains(&a.state.as_str())
        };
        if (self.state.connections.len() >= 1000
            && !self.state.connections.contains_key(&b.connection))
            || self.state.attempts.len() >= 1000
            || self.state.attempts.values().filter(pending).count() >= 64
            || self
                .state
                .attempts
                .values()
                .filter(pending)
                .any(|a| a.binding.installation_key == b.installation_key)
        {
            return Err(Error::new("AUTH_CAPACITY"));
        }
        let source = canonical::sha256(source.as_bytes());
        let r = self.state.rate.entry(source).or_insert((now, 0));
        if r.1 >= 10 {
            return Err(Error::new("AUTH_RATE_LIMIT"));
        }
        r.1 += 1;
        if now.saturating_sub(self.state.app_rate.0) >= 60 {
            self.state.app_rate = (now, 0)
        }
        if self.state.app_rate.1 >= 100 {
            return Err(Error::new("AUTH_RATE_LIMIT"));
        }
        self.state.app_rate.1 += 1;
        let id = random(16)?;
        let nonce = random(32)?;
        self.state.attempts.insert(
            id.clone(),
            Attempt {
                language: None,
                denied_before_exchange: false,
                binding: b,
                nonce: nonce.clone(),
                state: "CHALLENGE".into(),
                created: now,
                delivery_until: 0,
                oauth_state: String::new(),
                verifier: String::new(),
                token: None,
                ack_digest: None,
                operation: String::new(),
            },
        );
        self.persist()?;
        Ok(
            json!({"attempt":id,"nonce":nonce,"state":"CHALLENGE","expires_unix":(now+300).to_string()}),
        )
    }
    pub async fn signed(&mut self, e: ProofEnvelope, now: u64) -> Result<Value> {
        match self.prepare_signed(e, now, true)? {
            Prepared::Immediate(value) => Ok(value),
            Prepared::Vendor(work) => self.finish_token(work.receive().await, now),
        }
    }

    pub(crate) fn verify_message(&mut self, e: &ProofEnvelope, now: u64) -> Result<()> {
        self.expire(now)?;
        let a = self.state.attempts.get(&e.request.attempt)
            .ok_or_else(|| Error::new("ATTEMPT_EXPIRED_OR_UNKNOWN"))?;
        e.verify(&a.binding, &a.nonce)
    }

    pub(crate) fn prepare_signed(&mut self, e: ProofEnvelope, now: u64, vendor_available: bool) -> Result<Prepared> {
        self.verify_message(&e, now)?;
        if e.request.operation == "REFRESH" {
            return self.prepare_refresh(&e, vendor_available);
        }
        let id = &e.request.attempt;
        let a = &self.state.attempts[id];
        let operation = e.request.operation.as_str();
        let immediate = match operation {
            "STATUS" => self.status(id),
            "START" | "REAUTHORIZE" => {
                if e.request.body != json!({}) {
                    return Err(Error::new("AUTH_MESSAGE"));
                }
                if a.state == "PREPARED" {
                    return self.login_url(id).map(Prepared::Immediate);
                }
                if a.state != "CHALLENGE" {
                    return Err(Error::new("AUTH_STATE"));
                }
                if operation == "REAUTHORIZE" {
                    let c = self
                        .state
                        .connections
                        .get(&a.binding.connection)
                        .ok_or_else(|| Error::new("REAUTH_REQUIRED"))?;
                    if a.binding.provider != "WHOOP"
                        || c.revoked
                        || c.pending.is_some()
                        || !same_owner(&c.binding, &a.binding)
                        || c.subject.is_none()
                        || ptds_app::grants::uint(&a.binding.generation)? <= c.active_generation
                    {
                        return Err(Error::new("REAUTH_OWNER"));
                    }
                    self.state
                        .connections
                        .get_mut(&a.binding.connection)
                        .unwrap()
                        .pending = Some(id.clone());
                } else if a.binding.generation != "1"
                    || self.state.connections.contains_key(&a.binding.connection)
                    || self.state.attempts.iter().any(|(other_id, other)| {
                        other_id != id && other.binding.connection == a.binding.connection
                            && matches!(other.state.as_str(), "PREPARED" | "EXCHANGING" | "DELIVERY_UNKNOWN")
                    })
                {
                    return Err(Error::new("AUTH_STATE"));
                }
                let (_challenge, verifier) = oauth2::PkceCodeChallenge::new_random_sha256();
                let a = self.state.attempts.get_mut(id).unwrap();
                a.state = "PREPARED".into();
                a.operation = if operation == "REAUTHORIZE" {
                    "REAUTHORIZE"
                } else {
                    "EXCHANGE"
                }
                .into();
                a.oauth_state = random(32)?;
                a.verifier = verifier.secret().clone();
                self.persist()?;
                self.login_url(id)
            }
            "ACK" => {
                let digest = e
                    .request
                    .body
                    .get("delivery_digest")
                    .and_then(Value::as_str)
                    .ok_or_else(|| Error::new("ACK_DIGEST"))?;
                if e.request.body.as_object().map(|v| v.len()) != Some(1)
                    || a.ack_digest.as_deref() != Some(digest)
                    || !["DELIVERY_READY", "ACKED"].contains(&a.state.as_str())
                {
                    return Err(Error::new("ACK_DIGEST"));
                }
                let a = self.state.attempts.get_mut(id).unwrap();
                a.state = "ACKED".into();
                a.token = None;
                self.persist()?;
                Ok(json!({"state":"ACKED","attempt":id}))
            }
            "CANCEL" | "REVOKE" => {
                if operation == "REVOKE" {
                    let c = self
                        .state
                        .connections
                        .get(&a.binding.connection)
                        .ok_or_else(|| Error::new("REAUTH_REQUIRED"))?;
                    if !same_owner(&c.binding, &a.binding) {
                        return Err(Error::new("REFRESH_OWNER"));
                    }
                }
                if e.request.body != json!({}) {
                    return Err(Error::new("AUTH_MESSAGE"));
                }
                let binding = a.binding.clone();
                for (attempt_id, attempt) in &mut self.state.attempts {
                    if attempt_id == id
                        || (operation == "REVOKE" && same_owner(&attempt.binding, &binding))
                    {
                        attempt.state = "CANCELLED".into();
                        attempt.token = None;
                        attempt.ack_digest = None;
                        attempt.verifier.zeroize();
                        attempt.oauth_state.zeroize();
                    }
                }
                if let Some(c) = self.state.connections.get_mut(&binding.connection) {
                    if operation == "REVOKE" {
                        c.revoked = true;
                        // Do not renew the bounded tombstone on an idempotent retry.
                        c.revoked_at.get_or_insert(now);
                        c.refresh_digest.zeroize();
                        c.pending = None;
                    } else if c.pending.as_deref() == Some(id.as_str()) {
                        c.pending = None;
                    }
                }
                self.persist()?;
                Ok(json!({"state":"CANCELLED","vendor_revocation":"NOT_PERFORMED"}))
            }
            _ => Err(Error::new("AUTH_OPERATION")),
        }?;
        Ok(Prepared::Immediate(immediate))
    }
    fn pending_authority(&self, id: &str) -> Result<()> {
        let a = self
            .state
            .attempts
            .get(id)
            .ok_or_else(|| Error::new("ATTEMPT_UNKNOWN"))?;
        if !["PREPARED", "EXCHANGING", "REFRESH_IN_FLIGHT"].contains(&a.state.as_str()) {
            return Err(Error::new("AUTH_STATE"));
        }
        match self.state.connections.get(&a.binding.connection) {
            None if a.operation == "EXCHANGE" && a.binding.generation == "1" => Ok(()),
            Some(c)
                if !c.revoked
                    && same_owner(&c.binding, &a.binding)
                    && c.pending.as_deref() == Some(id)
                    && match a.operation.as_str() {
                        "REFRESH" => {
                            c.active_generation
                                .checked_add(1)
                                .map(|g| g.to_string())
                                .as_deref()
                                == Some(a.binding.generation.as_str())
                        }
                        "REAUTHORIZE" => {
                            ptds_app::grants::uint(&a.binding.generation)? > c.active_generation
                        }
                        _ => false,
                    } =>
            {
                Ok(())
            }
            _ => Err(Error::new("REAUTH_REQUIRED")),
        }
    }
    fn login_url(&self, id: &str) -> Result<Value> {
        self.pending_authority(id)?;
        let a = self
            .state
            .attempts
            .get(id)
            .ok_or_else(|| Error::new("ATTEMPT_UNKNOWN"))?;
        let challenge = oauth2::PkceCodeChallenge::from_code_verifier_sha256(
            &oauth2::PkceCodeVerifier::new(a.verifier.clone()),
        );
        let (client, _, scopes) = self.config.client(&a.binding.provider)?;
        let mut u = reqwest::Url::parse(&self.config.authorize_endpoint(&a.binding.provider)?)
            .map_err(|_| Error::new("ENDPOINT"))?;
        u.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", client)
            .append_pair("scope", scopes)
            .append_pair("redirect_uri", &self.config.redirect(&a.binding.provider)?)
            .append_pair("state", &a.oauth_state)
            .append_pair("code_challenge", challenge.as_str())
            .append_pair("code_challenge_method", "S256");
        Ok(json!({"state":"PREPARED","attempt":id,"authorize_url":u.as_str()}))
    }
    pub fn reject_callback(&mut self, provider: &str, state: &str, now: u64, denied:bool) -> Result<()> {
        self.expire(now)?;
        let id = self
            .state
            .attempts
            .iter()
            .find(|(_, a)| {
                a.oauth_state == state && a.binding.provider == provider && a.state == "PREPARED"
            })
            .map(|(id, _)| id.clone())
            .ok_or_else(|| Error::new("CALLBACK_BINDING"))?;
        self.pending_authority(&id)?;
        let a = self.state.attempts.get_mut(&id).unwrap();
        a.denied_before_exchange = denied;
        a.state = "CANCELLED".into();
        a.oauth_state.zeroize();
        a.verifier.zeroize();
        a.token = None;
        self.persist()
    }
    pub fn callback_scope(&self, provider: &str, scope: &str) -> Result<()> {
        if !self.config.scope_matches(provider,scope)? {
            return Err(Error::new("TOKEN_SCOPE"));
        }
        Ok(())
    }
    fn complete(&mut self, id: &str, result: Result<Tokens>, now: u64) -> Result<Value> {
        self.pending_authority(id)?;
        let a = self
            .state
            .attempts
            .get_mut(id)
            .ok_or_else(|| Error::new("ATTEMPT_UNKNOWN"))?;
        let result = result.and_then(|token| {
            if ["REFRESH", "REAUTHORIZE"].contains(&a.operation.as_str())
                && self
                    .state
                    .connections
                    .get(&a.binding.connection)
                    .is_some_and(|c| c.subject != token.subject)
            {
                Err(Error::new("SUBJECT_CHANGED"))
            } else {
                Ok(token)
            }
        });
        match result {
            Ok(token) => {
                // The server never makes a health request. Only finite OAuth token fields.
                let digest = canonical::sha256(&canonical::bytes(&delivery(&token))?);
                let connection = Connection {
                    binding: a.binding.clone(),
                    active_generation: ptds_app::grants::uint(&a.binding.generation)?,
                    pending: None,
                    revoked: false,
                    revoked_at: None,
                    subject: token.subject.clone(),
                    refresh_digest: canonical::sha256(token.refresh_token.as_bytes()),
                };
                a.state = "DELIVERY_READY".into();
                a.delivery_until = now + 600;
                a.ack_digest = Some(digest);
                a.token = Some(token);
                self.state
                    .connections
                    .insert(a.binding.connection.clone(), connection);
            }
            Err(_) => {
                a.state = "DELIVERY_UNKNOWN".into();
                a.token = None;
            }
        }
        self.persist()?;
        self.status(id)
    }
    fn status(&self, id: &str) -> Result<Value> {
        if self.poisoned {
            return Err(Error::new("SERVICE_STORAGE_UNKNOWN"));
        }
        let a = self
            .state
            .attempts
            .get(id)
            .ok_or_else(|| Error::new("ATTEMPT_UNKNOWN"))?;
        if a.state == "DELIVERY_READY"
            && !self
                .state
                .connections
                .get(&a.binding.connection)
                .is_some_and(|c| {
                    !c.revoked
                        && same_owner(&c.binding, &a.binding)
                        && c.active_generation.to_string() == a.binding.generation
                })
        {
            return Ok(
                json!({"attempt":id,"state":"CANCELLED","binding":a.binding,"delivery_digest":null,"token":null}),
            );
        }
        Ok(
            json!({"attempt":id,"state":a.state,"binding":a.binding,"denied_before_exchange":a.state=="CANCELLED" && a.denied_before_exchange,"delivery_digest":a.ack_digest,"token":if a.state=="DELIVERY_READY"{a.token.as_ref().map(delivery).ok_or_else(||Error::new("TOKEN_FORMAT"))?}else{Value::Null}}),
        )
    }
}

fn delivery(t: &Tokens) -> Value {
    let mut v = json!({"access_token":t.access_token,"refresh_token":t.refresh_token,"token_type":t.token_type,"subject":t.subject});
    if !t.scope.is_empty() {
        v["scope"] = json!(t.scope);
    }
    if let Some(seconds) = t.expires_in {
        v["expires_in"] = json!(seconds.to_string());
    }
    v
}

fn same_owner(a: &AuthBinding, b: &AuthBinding) -> bool {
    a.provider == b.provider
        && a.app_id == b.app_id
        && a.app_version == b.app_version
        && a.installation_key == b.installation_key
        && a.space == b.space
        && a.principal == b.principal
        && a.branch == b.branch
        && a.connection == b.connection
}

#[cfg(all(test, feature="synthetic"))]
mod durable_boundary_tests {
    use super::*;
    use ptds_app::connect_contract::{InstallationKey, ProofRequest};
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};

    fn envelope(key:&InstallationKey,b:&AuthBinding,ch:&Value,op:&str,body:Value)->ProofEnvelope {
        key.sign(ProofRequest{operation:op.into(),attempt:ch["attempt"].as_str().unwrap().into(),
            nonce:ch["nonce"].as_str().unwrap().into(),binding:b.clone(),body}).unwrap()
    }

    #[tokio::test(flavor="current_thread")]
    async fn restart_at_each_exchange_and_refresh_boundary_never_replays_material() {
        use axum::{Router,routing::post,Json};
        let calls=Arc::new(AtomicUsize::new(0));
        let observed=calls.clone();
        let app=Router::new().route("/oauth/OURA/token",post(move || {
            observed.fetch_add(1,Ordering::SeqCst);
            async{Json(json!({"access_token":"SYNTHETIC-ACCESS","refresh_token":"SYNTHETIC-ROTATED","scope":"daily","expires_in":3600,"token_type":"Bearer"}))}
        }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin=format!("http://{}",listener.local_addr().unwrap());
        let (stop,done)=tokio::sync::oneshot::channel::<()>();
        let server=tokio::spawn(async move{axum::serve(listener,app).with_graceful_shutdown(async{let _=done.await;}).await.unwrap()});
        let cfg=||Config{format:"PTDS-AUTH-SYNTHETIC/1".into(),listen:"127.0.0.1:31001".into(),origin:"http://127.0.0.1:31001".into(),
            vendor_origin:origin.clone(),app_id:"ptds.connect.synthetic".into(),app_version:"1".into(),oura_client_id:String::new(),whoop_client_id:String::new(),
            oura_client_secret:"SYNTHETIC-OWNER-O".into(),whoop_client_secret:"SYNTHETIC-OWNER-W".into()};
        for refresh in [false,true] {
            for cut in ["before","reserved","received","expired","ready","acked"] {
                let dir=std::path::PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap()).join(format!("reopen-{refresh}-{cut}"));
                std::fs::create_dir(&dir).unwrap();
                let key=InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
                let mut b=AuthBinding{provider:"OURA".into(),app_id:"ptds.connect.synthetic".into(),app_version:"1".into(),installation_key:key.public(),
                    space:"11".repeat(16),principal:"22".repeat(16),branch:"33".repeat(16),connection:"44".repeat(16),generation:"1".into(),local_request:"55".repeat(16)};
                let mut svc=Service::open(cfg(),&dir,&[44;32]).unwrap();
                let mut ch=svc.challenge(b.clone(),"fixture",100).unwrap();
                svc.signed(envelope(&key,&b,&ch,"START",json!({})),100).await.unwrap();
                let state=svc.state.attempts[ch["attempt"].as_str().unwrap()].oauth_state.clone();
                if refresh {
                    svc.callback("OURA",&state,"SYNTHETIC-CODE",101).await.unwrap();
                    let old=svc.signed(envelope(&key,&b,&ch,"STATUS",json!({})),102).await.unwrap();
                    svc.signed(envelope(&key,&b,&ch,"ACK",json!({"delivery_digest":old["delivery_digest"]})),103).await.unwrap();
                    b.generation="2".into();b.local_request="66".repeat(16);ch=svc.challenge(b.clone(),"fixture",104).unwrap();
                }
                let id=ch["attempt"].as_str().unwrap();
                let prior=calls.load(Ordering::SeqCst);
                let refresh_message=||envelope(&key,&b,&ch,"REFRESH",json!({"refresh_token":"SYNTHETIC-ROTATED"}));
                let work=if cut=="before"{
                    if refresh { assert!(matches!(svc.prepare_signed(refresh_message(),110,false),Err(e) if e.code=="SERVICE_BUSY")); }
                    else { assert!(svc.prepare_exchange("OURA",&state,"",110).is_err()); }
                    None
                }else if refresh {
                    let Prepared::Vendor(work)=svc.prepare_signed(refresh_message(),110,true).unwrap() else{panic!("unreserved refresh")};
                    assert_eq!(svc.state.connections[&b.connection].pending.as_deref(),Some(id));
                    assert_eq!(svc.state.attempts[id].state,"REFRESH_IN_FLIGHT");Some(work)
                }else{
                    let work=svc.prepare_exchange("OURA",&state,"SYNTHETIC-CODE",110).unwrap();
                    assert_eq!(svc.state.attempts[id].state,"EXCHANGING");Some(work)
                };
                assert_eq!(calls.load(Ordering::SeqCst),prior);
                let now=if cut=="expired"{499}else{113};
                let mut digest=Value::Null;
                if let Some(work)=work && cut!="reserved" {
                    let reply=work.receive().await;assert_eq!(calls.load(Ordering::SeqCst),prior+1);
                    if cut=="expired" {assert!(svc.finish_token(reply,now).is_err());}
                    else if cut!="received" {
                        let first=svc.finish_token(reply,112).unwrap();digest=first["delivery_digest"].clone();assert!(digest.is_string());
                        if cut=="acked"{svc.signed(envelope(&key,&b,&ch,"ACK",json!({"delivery_digest":digest})),112).await.unwrap();}
                    }
                }
                drop(svc);let mut opened=Service::open(cfg(),&dir,&[44;32]).unwrap();
                let got=opened.signed(envelope(&key,&b,&ch,"STATUS",json!({})),now).await.unwrap();
                assert_eq!(got["attempt"],id);
                let expected=match cut {"before" if refresh=>"CHALLENGE","before"=>"PREPARED","ready"=>"DELIVERY_READY","acked"=>"ACKED",_=>"DELIVERY_UNKNOWN"};
                assert_eq!(got["state"],expected);
                if cut=="ready"{assert_eq!(got["delivery_digest"],digest);assert!(got["token"].is_object());}else{assert!(got["token"].is_null());}
                let sent=usize::from(!matches!(cut,"before"|"reserved"));
                assert_eq!(calls.load(Ordering::SeqCst)-prior,sent);
                println!("mode={} cut={cut} outbound={sent} reopened={expected}",if refresh{"refresh"}else{"exchange"});
            }
        }
        stop.send(()).unwrap();server.await.unwrap();
    }
}
