//! Reusable foreground orchestration. No TTY, printing, browser, sockets or second Store.
use crate::{
    oura_credentials::{Secret, TokenBinding, Vault},
    oura_http::{Wire, token_call},
};
use oauth2::{
    AuthType, AuthUrl, AuthorizationCode, ClientId, ClientSecret, CsrfToken, PkceCodeChallenge,
    PkceCodeVerifier, RedirectUrl, RefreshToken, Scope, TokenResponse, TokenUrl,
    basic::{BasicClient, BasicTokenType},
};
use ptds_app::{
    Error, Result, canonical,
    commands::{Context, Session},
    ports::{Clock, Ids, Review},
    provider_api::{FetchPlan, FetchService, MAX_TOTAL_BYTES, PermissionScope, Transport, Window},
};
use ptds_sqlite::Store;
use serde_json::{Value, json};
use zeroize::Zeroizing;

pub struct Binding {
    pub context: Context,
    pub connection_id: String,
    pub generation: String,
}
impl Binding {
    fn matches(&self, other: &Self) -> bool {
        self.context == other.context
            && self.connection_id == other.connection_id
            && self.generation == other.generation
    }
    fn validate(&self) -> Result<()> {
        ptds_app::grants::id(&self.connection_id)?;
        if ptds_app::grants::uint(&self.generation)? == 0 {
            return Err(Error::new("CONNECTION_GENERATION"));
        }
        Ok(())
    }
}
struct Pending {
    binding: Binding,
    state: Zeroizing<String>,
    verifier: Zeroizing<String>,
    deadline: u64,
    redirect: String,
}
#[derive(Default)]
pub struct OAuth {
    pending: Option<Pending>,
    blocked: bool,
}
pub struct Client {
    pub client_id: String,
    pub secret: Secret,
    pub registered_redirect: String,
}
impl Client {
    fn validate(&self, direct: bool) -> Result<()> {
        if self.client_id.is_empty()
            || self.client_id.chars().any(char::is_control)
            || self.client_id.len() > 128
            || !(self.registered_redirect.starts_with("http://127.0.0.1:")
                || direct && self.registered_redirect.starts_with("http://localhost:"))
        {
            return Err(Error::new("REAL_ENABLE_NOT_ADMITTED"));
        }
        let u = oauth2::url::Url::parse(&self.registered_redirect)
            .map_err(|_| Error::new("CALLBACK_FORMAT"))?;
        if !(u.host_str() == Some("127.0.0.1") || direct && u.host_str()==Some("localhost"))
            || u.port().is_none()
            || u.query().is_some()
            || u.fragment().is_some()
            || !u.username().is_empty()
            || u.password().is_some()
        {
            return Err(Error::new("CALLBACK_FORMAT"));
        }
        Ok(())
    }
}
fn client(
    c: &Client,
) -> Result<
    oauth2::basic::BasicClient<
        oauth2::EndpointSet,
        oauth2::EndpointNotSet,
        oauth2::EndpointNotSet,
        oauth2::EndpointNotSet,
        oauth2::EndpointSet,
    >,
> {
    provider_client(c,ptds_app::connect_contract::oauth_endpoints("OURA")?, false)
}
pub(crate) fn provider_client(
    c: &Client,
    targets: (&str,&str),
    direct: bool,
) -> Result<
    oauth2::basic::BasicClient<
        oauth2::EndpointSet,
        oauth2::EndpointNotSet,
        oauth2::EndpointNotSet,
        oauth2::EndpointNotSet,
        oauth2::EndpointSet,
    >,
> {
    c.validate(direct)?;
    let (auth,token) = targets;
    Ok(BasicClient::new(ClientId::new(c.client_id.clone()))
        .set_client_secret(ClientSecret::new(
            std::str::from_utf8(&c.secret.0)
                .map_err(|_| Error::new("CREDENTIAL_FORMAT"))?
                .to_owned(),
        ))
        .set_auth_type(AuthType::RequestBody)
        .set_auth_uri(
            AuthUrl::new(auth.into())
                .map_err(|_| Error::new("ENDPOINT"))?,
        )
        .set_token_uri(
            TokenUrl::new(token.into())
                .map_err(|_| Error::new("ENDPOINT"))?,
        )
        .set_redirect_uri(
            RedirectUrl::new(c.registered_redirect.clone()).map_err(|_| Error::new("ENDPOINT"))?,
        ))
}
impl OAuth {
    /// Returns a sensitive authorization URL for the host browser handoff only; never log it.
    pub fn begin(&mut self, c: &Client, binding: Binding, clock: &dyn Clock) -> Result<Secret> {
        if !c.client_id.starts_with("SYNTHETIC-") {
            return Err(Error::new("REAL_ENABLE_NOT_ADMITTED"));
        }
        self.begin_inner(c, binding, clock)
    }
    pub fn begin_owner(
        &mut self,
        c: &Client,
        binding: Binding,
        owner: &ptds_app::provider_admission::OwnerOperation,
        clock: &dyn Clock,
    ) -> Result<Secret> {
        owner.current(clock)?;
        if c.client_id != owner.client_id()
            || c.registered_redirect != owner.redirect()
            || c.secret.0.starts_with(b"SYNTHETIC-")
        {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        self.begin_inner(c, binding, clock)
    }
    fn begin_inner(&mut self, c: &Client, binding: Binding, clock: &dyn Clock) -> Result<Secret> {
        binding.validate()?;
        if self.pending.is_some() {
            return Err(Error::new("AUTHORIZATION_PENDING"));
        }
        let c1 = client(c)?;
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let (url, state) = c1
            .authorize_url(CsrfToken::new_random)
            .add_scope(Scope::new("daily".into()))
            .set_pkce_challenge(challenge)
            .url();
        self.pending = Some(Pending {
            binding,
            state: Zeroizing::new(state.secret().clone()),
            verifier: Zeroizing::new(verifier.secret().clone()),
            deadline: clock
                .millis()
                .checked_add(300000)
                .ok_or_else(|| Error::new("OVERFLOW"))?,
            redirect: c.registered_redirect.clone(),
        });
        self.blocked = false;
        Secret::new(url.to_string().into_bytes())
    }
    pub fn cancel(&mut self) {
        self.pending = None;
        self.blocked = true;
    }
    pub fn status(&self) -> Value {
        json!({"authorization":if self.pending.is_some(){"PENDING"}else if self.blocked{"REAUTHORIZE_REQUIRED"}else{"IDLE"},"real_connection":"NOT_CONNECTED"})
    }
    #[allow(clippy::too_many_arguments)]
    pub fn exchange(
        &mut self,
        c: &Client,
        current: &Binding,
        state: &str,
        code: Secret,
        store: &mut Store,
        s: &Session,
        request: &str,
        vault: &mut dyn Vault,
        wire: &dyn Wire,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let pending = self
            .pending
            .take()
            .ok_or_else(|| Error::new("STATE_UNAVAILABLE"))?;
        if !pending.binding.matches(current)
            || s.context()? != &current.context
            || clock.millis() >= pending.deadline
            || pending.state.as_str() != state
            || pending.redirect != c.registered_redirect
            || cancel()
        {
            self.blocked = true;
            return Err(Error::new("STATE_BINDING_REJECTED"));
        }
        let sdk = client(c)?;
        store.provider_token_intent(
            s,
            request,
            &current.connection_id,
            &current.generation,
            "EXCHANGE",
            clock,
        )?;
        self.blocked = true;
        let code = std::str::from_utf8(&code.0)
            .map_err(|_| Error::new("CODE_FORMAT"))?
            .to_owned();
        let result = sdk
            .exchange_code(AuthorizationCode::new(code))
            .set_pkce_verifier(PkceCodeVerifier::new(pending.verifier.to_string()))
            .request(&|r| token_call(wire, r, cancel));
        self.accept_token(
            result.ok(),
            current,
            store,
            s,
            request,
            vault,
            clock,
            cancel,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub fn refresh(
        &mut self,
        c: &Client,
        current: &Binding,
        store: &mut Store,
        s: &Session,
        request: &str,
        vault: &mut dyn Vault,
        wire: &dyn Wire,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        current.validate()?;
        if self.blocked || self.pending.is_some() || s.context()? != &current.context || cancel() {
            return Err(Error::new("REAUTHORIZE_REQUIRED"));
        }
        if let Some(owner) = store.current_owner(s, clock)? {
            if c.client_id != owner.client_id() || c.registered_redirect != owner.redirect() {
                return Err(Error::new("BINDING_MISMATCH"));
            }
        } else if !c.client_id.starts_with("SYNTHETIC-") {
            return Err(Error::new("REAL_ENABLE_NOT_ADMITTED"));
        }
        let (key, record) = credential_record(current, vault, store, s, clock)?;
        let sdk = client(c)?;
        store.provider_token_intent(
            s,
            request,
            &current.connection_id,
            &current.generation,
            "REFRESH",
            clock,
        )?;
        // Persistently invalidate the old credential BEFORE any single-use token request.
        // Vault failure means no network call; pending intent remains unknown on recovery.
        self.blocked = true;
        vault.erase(&key)?;
        let token = record["refresh"]
            .as_str()
            .ok_or_else(|| Error::new("CREDENTIAL_FORMAT"))?;
        let result = sdk
            .exchange_refresh_token(&RefreshToken::new(token.into()))
            .add_scope(Scope::new("daily".into()))
            .request(&|r| token_call(wire, r, cancel));
        self.accept_token(
            result.ok(),
            current,
            store,
            s,
            request,
            vault,
            clock,
            cancel,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn accept_token(
        &mut self,
        token: Option<oauth2::basic::BasicTokenResponse>,
        binding: &Binding,
        store: &mut Store,
        s: &Session,
        request: &str,
        vault: &mut dyn Vault,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let result = (|| {
            let token = token.ok_or_else(|| Error::new("TOKEN_DELIVERY_UNKNOWN"))?;
            store.require_owner_access(s, clock)?;
            let bound = token_binding(binding, s)?;
            let intent = store.request_status(s, request, &clock.utc())?;
            bound.check_status(&intent, "PENDING")?;
            let provider =
                store.connect_provider(s, &binding.connection_id, &binding.generation, clock)?;
            let fixed_profile = fixed_oura_receipt(&intent)?;
            let scope_evidence = if fixed_profile {
                if provider != "OURA" || !token.scopes().is_some_and(|v| v.len() == 1 && v[0].as_str() == ptds_app::connect_contract::OURA_API_SCOPE) {
                    return Err(Error::new("TOKEN_SCOPE_OR_CANCEL"));
                }
                "EXPLICIT_EXTAPI_DAILY"
            } else if provider == "WHOOP" {
                let scopes = token
                    .scopes()
                    .ok_or_else(|| Error::new("TOKEN_SCOPE_OR_CANCEL"))?;
                let expected = whoop_token_scope(&intent)?;
                let mut received: Vec<_> = scopes.iter().map(|scope| scope.as_str()).collect();
                received.sort_unstable();
                if !received.into_iter().eq(expected.split(' ')) {
                    return Err(Error::new("TOKEN_SCOPE_OR_CANCEL"));
                }
                if expected == ptds_app::connect_contract::WHOOP_STANDING_SCOPE {
                    "EXPLICIT_WHOOP_CYCLES_SLEEP"
                } else { "EXPLICIT_WHOOP_SLEEP" }
            } else {
                match token.scopes() {
                    Some(scopes) if scopes.len() == 1 && scopes[0].as_str() == "daily" => {
                        "EXPLICIT_DAILY"
                    }
                    None => "REQUESTED_DAILY_RFC6749_5_1",
                    _ => return Err(Error::new("TOKEN_SCOPE_OR_CANCEL")),
                }
            };
            if token.token_type() != &BasicTokenType::Bearer || cancel() {
                return Err(Error::new("TOKEN_SCOPE_OR_CANCEL"));
            }
            let refresh = token
                .refresh_token()
                .ok_or_else(|| Error::new("TOKEN_REFRESH_MISSING"))?;
            let raw=serde_json::to_vec(&json!({"format":"PTDS-OURA-CREDENTIAL/2","authority":intent["authorization_context"],"connection_id":binding.connection_id,"generation":binding.generation,"request_id":request,"access":token.access_token().secret(),"refresh":refresh.secret(),"scope":if fixed_profile {ptds_app::connect_contract::OURA_API_SCOPE}else if provider=="WHOOP"{whoop_token_scope(&intent)?}else{"daily"}})).map_err(|_|Error::new("CREDENTIAL_FORMAT"))?;
            let secret = Secret::new(raw)?;
            let key = bound.key()?;
            vault.save(&key, &secret)?;
            if vault.load(&key)?.0 != secret.0 {
                return Err(Error::new("CREDENTIAL_SAVE_UNKNOWN"));
            }
            if cancel() {
                let _ = vault.erase(&key);
                return Err(Error::new("CANCELLED"));
            }
            Ok(scope_evidence)
        })();
        match result {
            Ok(scope_evidence) => {
                store.provider_token_finish_scope(
                    s,
                    request,
                    "PUBLISHED",
                    Some(scope_evidence),
                    clock,
                )?;
                let status = store.request_status(s, request, &clock.utc())?;
                token_binding(binding, s)?.check_status(&status, "PUBLISHED")?;
                self.blocked = false;
                Ok(status)
            }
            Err(e) => {
                store.provider_token_finish(s, request, "DELIVERY_UNKNOWN", clock)?;
                Err(e)
            }
        }
    }
    pub fn disconnect(
        &mut self,
        b: &Binding,
        vault: &mut dyn Vault,
        store: &mut Store,
        s: &Session,
        clock: &dyn Clock,
    ) -> Result<()> {
        self.cancel();
        let (key, _) = credential_record(b, vault, store, s, clock)?;
        vault.erase(&key)
    }
}

fn fixed_oura_receipt(status: &Value) -> Result<bool> {
    match status.get("oauth_profile") {
        None => Ok(false),
        Some(value) if value.as_str().and_then(ptds_app::connect_contract::OuraOAuthProfile::from_format).is_some() => Ok(true),
        Some(_) => Err(Error::new("CREDENTIAL_BINDING")),
    }
}

fn token_binding(b: &Binding, s: &Session) -> Result<TokenBinding> {
    b.validate()?;
    let context = s.context()?;
    if context != &b.context {
        return Err(Error::new("BINDING_MISMATCH"));
    }
    TokenBinding::new(context, &b.connection_id, &b.generation)
}

/// Read only this connection's credential after an audited durable token outcome.
fn whoop_token_scope(status: &Value) -> Result<&'static str> {
    match status.get("whoop_standing_scope") {
        None => Ok("offline read:sleep"),
        Some(scope) if scope == ptds_app::connect_contract::WHOOP_STANDING_SCOPE => Ok(ptds_app::connect_contract::WHOOP_STANDING_SCOPE),
        Some(_) => Err(Error::new("CREDENTIAL_BINDING")),
    }
}

fn credential_record(
    b: &Binding,
    vault: &dyn Vault,
    store: &mut Store,
    s: &Session,
    clock: &dyn Clock,
) -> Result<(String, Value)> {
    let bound = token_binding(b, s)?;
    let key = bound.key()?;
    // No fallback to the old unscoped key, including after a normal reopen.
    let raw = vault.load(&key)?;
    let record: Value =
        serde_json::from_slice(&raw.0).map_err(|_| Error::new("CREDENTIAL_FORMAT"))?;
    bound.check_record(&record)?;
    let id = record["request_id"]
        .as_str()
        .ok_or_else(|| Error::new("CREDENTIAL_FORMAT"))?;
    let status = store.request_status(s, id, &clock.utc())?;
    bound.check_status(&status, "PUBLISHED")?;
    if record["scope"]
        != if fixed_oura_receipt(&status)? {
            ptds_app::connect_contract::OURA_API_SCOPE
        } else if status["provider"] == "WHOOP" {
            whoop_token_scope(&status)?
        } else {
            "daily"
        }
    {
        return Err(Error::new("CREDENTIAL_BINDING"));
    }
    Ok((key, record))
}
/// For a foreground HTTP adapter; this does not grant local storage permission.
#[allow(
    dead_code,
    reason = "Shared CONNECT library consumer; legacy CLI binary has no CONNECT route"
)]
pub(crate) fn refresh_secret(
    b: &Binding,
    vault: &dyn Vault,
    store: &mut Store,
    s: &Session,
    clock: &dyn Clock,
) -> Result<Secret> {
    store.require_owner_access(s, clock)?;
    store.require_connect_binding(s, &b.connection_id, &b.generation, clock)?;
    let (_, r) = credential_record(b, vault, store, s, clock)?;
    Secret::new(
        r["refresh"]
            .as_str()
            .ok_or_else(|| Error::new("CREDENTIAL_FORMAT"))?
            .as_bytes()
            .to_vec(),
    )
}
pub fn access_token(
    b: &Binding,
    vault: &dyn Vault,
    store: &mut Store,
    s: &Session,
    clock: &dyn Clock,
) -> Result<Secret> {
    store.require_health_credential(s, clock)?;
    store.require_connect_binding(s, &b.connection_id, &b.generation, clock)?;
    let (_, record) = credential_record(b, vault, store, s, clock)?;
    Secret::new(
        record["access"]
            .as_str()
            .ok_or_else(|| Error::new("CREDENTIAL_FORMAT"))?
            .as_bytes()
            .to_vec(),
    )
}


pub(crate) fn local_whoop_bearer(plan:&FetchPlan,vault:&dyn Vault,store:&mut Store,s:&Session,clock:&dyn Clock)
    ->Result<(Secret,ptds_app::connect_contract::whoop_local::LocalWhoopProjection)> {
    let access=store.local_whoop_projection(s,plan,clock)?;
    let binding=Binding{context:plan.context.clone(),connection_id:plan.connection_id.clone(),generation:plan.connection_generation.clone()};
    let (_,record)=credential_record(&binding,vault,store,s,clock)?;
    if record["scope"]!=ptds_app::connect_contract::WHOOP_STANDING_SCOPE{return Err(Error::new("CREDENTIAL_BINDING"));}
    store.local_whoop_projection(s,plan,clock)?;
    let token=Secret::new(record["access"].as_str().ok_or_else(||Error::new("CREDENTIAL_FORMAT"))?.as_bytes().to_vec())?;
    Ok((token,access))
}
pub struct Health7Bearer {token:Secret,binding:ptds_app::provider_api::Health7Binding}
impl Health7Bearer {pub(crate) fn into_parts(self)->(Secret,ptds_app::provider_api::Health7Binding){(self.token,self.binding)}}
/// A confirmed supplemental operation is required before the platform Vault is read.
pub fn health7_access_token(b:&Binding,vault:&dyn Vault,store:&mut Store,s:&Session,
    access:&ptds_sqlite::Health7Access,clock:&dyn Clock)->Result<Health7Bearer> {
    store.require_health7_access(s,access,clock)?;
    if b.context!=access.plan().context || b.connection_id!=access.plan().connection_id || b.generation!=access.plan().connection_generation {return Err(Error::new("HEALTH7_BINDING"));}
    let (_,record)=credential_record(b,vault,store,s,clock)?;
    store.require_health7_access(s,access,clock)?;
    if record["request_id"]!=access.binding().token_request || record["scope"]!=ptds_app::connect_contract::OURA_API_SCOPE {return Err(Error::new("CREDENTIAL_BINDING"));}
    Ok(Health7Bearer{token:Secret::new(record["access"].as_str().ok_or_else(||Error::new("CREDENTIAL_FORMAT"))?.as_bytes().to_vec())?,binding:access.binding().clone()})
}

/// Verify the current connection without handing a bearer token to the caller.
#[allow(dead_code, reason = "Used by the shared CONNECT host")]
pub(crate) fn verify_connection_credential(
    b: &Binding,
    vault: &dyn Vault,
    store: &mut Store,
    session: &Session,
    clock: &dyn Clock,
) -> Result<()> {
    store.require_owner_access(session, clock)?;
    store.require_connect_binding(session, &b.connection_id, &b.generation, clock)?;
    credential_record(b, vault, store, session, clock).map(|_| ())
}

#[derive(Default)]
pub struct Ingest {
    plan: Option<FetchPlan>,
    last_request: Option<String>,
    check_request: Option<String>,
    permission_state: Option<String>,
}
impl Ingest {
    pub fn status(&self) -> Value {
        json!({"protocol":ptds_app::provider_api::PROTOCOL,"state":self.permission_state.as_deref().unwrap_or("NO_LOCAL_PERMISSION"),"request_id":self.last_request,"scope":"CURRENT_SESSION","nature":self.plan.as_ref().map(|p|&p.nature),"permission_id":self.plan.as_ref().map(|p|&p.permission_id)})
    }
    pub fn clear_check(&mut self) {
        self.check_request = None;
    }
    pub fn checked(&mut self, request: String) {
        self.check_request = Some(request);
    }
    pub fn start(
        &mut self,
        store: &mut Store,
        s: &Session,
        window: Window,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Value> {
        let b = Binding {
            context: s.context()?.clone(),
            connection_id: ids.next()?,
            generation: "1".into(),
        };
        self.start_connection(store, s, &b, window, review, ids, clock)
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "Explicit connection and local-save permission capabilities"
    )]
    pub fn start_connection(
        &mut self,
        store: &mut Store,
        s: &Session,
        b: &Binding,
        window: Window,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Value> {
        self.require_known(store, s, clock)?;
        b.validate()?;
        if s.context()? != &b.context {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        let admission = store.asset_profile(s, &clock.utc())?;
        let scope = PermissionScope {
            context: b.context.clone(),
            connection_id: b.connection_id.clone(),
            connection_generation: b.generation.clone(),
            window,
            duration_ms: "600000".into(),
            max_records: "2000".into(),
            max_raw_bytes: MAX_TOTAL_BYTES.to_string(),
            nature: admission["profile"]["nature"]
                .as_str()
                .ok_or_else(|| Error::new("ASSET_PROFILE_NOT_ADMITTED"))?
                .into(),
            admission_digest: Some(
                admission["profile_digest"]
                    .as_str()
                    .ok_or_else(|| Error::new("ASSET_PROFILE_NOT_ADMITTED"))?
                    .to_owned(),
            ),
            preserve_projected_response: true,
            purpose: if admission["profile"]["nature"] == "REAL" {
                "LOCAL_PERSONAL_PROVIDER_INGEST"
            } else {
                "LOCAL_SYNTHETIC_PROVIDER_INGEST"
            }
            .into(),
        };
        scope.validate()?;
        let mut a =
            s.prepare_action("GRANT_START", canonical::value(&scope)?, review, ids, clock)?;
        let permission = a.request().to_owned();
        self.last_request = Some(permission.clone());
        self.plan = None;
        self.permission_state = None;
        let status =
            store.provider_start_checked(s, &mut a, self.check_request.as_deref(), clock)?;
        self.last_request = None;
        self.permission_state = Some("LOCAL_PERMISSION_READY".into());
        self.plan = Some(FetchPlan {
            context: scope.context,
            connection_id: scope.connection_id,
            connection_generation: scope.connection_generation,
            request_id: ids.next()?,
            permission_id: permission,
            permission_revision: "1".into(),
            window: scope.window,
            nature: scope.nature,
            admission_digest: scope.admission_digest,
        });
        Ok(status)
    }
    pub fn change(
        &mut self,
        store: &mut Store,
        s: &Session,
        op: &str,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Value> {
        let p = self
            .plan
            .as_ref()
            .ok_or_else(|| Error::new("PROVIDER_PERMISSION_INACTIVE"))?;
        let mut a = s.prepare_action(
            op,
            json!({"permission_id":p.permission_id,"expected_revision":p.permission_revision}),
            review,
            ids,
            clock,
        )?;
        self.last_request = Some(a.request().to_owned());
        let result = store.provider_control(s, &mut a, clock);
        self.permission_state = Some(
            if result.is_err() {
                "QUERY_REQUIRED"
            } else {
                match op {
                    "GRANT_PAUSE" => "PAUSED",
                    "GRANT_REVOKE" => "REVOKED",
                    "GRANT_DISCONNECT" => "DISCONNECTED",
                    _ => "LOCAL_PERMISSION_READY",
                }
            }
            .into(),
        );
        if let Ok(v) = &result {
            self.plan.as_mut().unwrap().permission_revision = v["revision"]
                .as_str()
                .ok_or_else(|| Error::new("PROVIDER_HISTORY"))?
                .into();
            if op == "GRANT_REVOKE" || op == "GRANT_DISCONNECT" {
                self.plan = None;
            }
        }
        result
    }
    pub fn sync(
        &mut self,
        store: &mut Store,
        s: &Session,
        t: &mut dyn Transport,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let p = self.next_sync_plan(store, s, ids, clock)?;
        store.provider_admit(s, &p, clock)?;
        let mut service = FetchService::default();
        let done = match service.fetch(p.clone(), t, cancel) {
            Ok(v) => v,
            Err(e) => {
                store.provider_end(
                    s,
                    &p.request_id,
                    if e.code == "CANCELLED" {
                        "CANCELLED"
                    } else {
                        "FAILED"
                    },
                    clock,
                )?;
                return Err(e);
            }
        };
        store.provider_commit(s, &done, ids, clock, cancel)
    }
    pub(crate) fn next_sync_plan(&mut self, store: &mut Store, s: &Session, ids: &dyn Ids, clock: &dyn Clock) -> Result<FetchPlan> {
        let mut p = self
            .plan
            .clone()
            .ok_or_else(|| Error::new("PROVIDER_PERMISSION_INACTIVE"))?;
        self.require_known(store, s, clock)?;
        p.request_id = ids.next()?;
        self.last_request = Some(p.request_id.clone());
        Ok(p)
    }
    fn require_known(&self, store: &mut Store, s: &Session, clock: &dyn Clock) -> Result<()> {
        if let Some(old) = &self.last_request {
            let status = store.request_status(s, old, &clock.utc())?;
            if ![
                "COMMITTED",
                "FAILED",
                "CANCELLED",
                "INTERRUPTED",
                "ABSENT_CONFIRMED",
            ]
            .contains(&status["state"].as_str().unwrap_or("UNKNOWN"))
            {
                return Err(Error::new("QUERY_ORIGINAL_REQUEST"));
            }
        }
        Ok(())
    }
    pub fn accepts_binding(&self, binding: &Binding) -> bool {
        self.plan.as_ref().is_some_and(|p| {
            p.context == binding.context
                && p.connection_id == binding.connection_id
                && p.connection_generation == binding.generation
        })
    }
    pub fn query(&self, store: &mut Store, s: &Session, clock: &dyn Clock) -> Result<Value> {
        match &self.last_request {
            Some(id) => store.request_status(s, id, &clock.utc()),
            None => store.latest_provider_status(s, &clock.utc()),
        }
    }
}
/// Strict fixture replay uses original JSON strings, not reserialized provider bodies.
pub struct Fixture {
    pages: std::collections::VecDeque<(String, Option<String>, Vec<u8>)>,
}
impl Fixture {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > 16 * 1024 * 1024 {
            return Err(Error::new("FIXTURE_LIMIT"));
        }
        let v = canonical::parse(bytes)?;
        if v["format"] != "PTDS-OURA-SYNTHETIC-FIXTURE/1" || v["nature"] != "SYNTHETIC" {
            return Err(Error::new("FIXTURE_NOT_ADMITTED"));
        }
        let mut pages = std::collections::VecDeque::new();
        for p in v["pages"]
            .as_array()
            .ok_or_else(|| Error::new("FIXTURE_FORMAT"))?
        {
            let collection = p["collection"]
                .as_str()
                .ok_or_else(|| Error::new("FIXTURE_FORMAT"))?
                .to_owned();
            let cursor = if p["requested_cursor"].is_null() {
                None
            } else {
                Some(
                    p["requested_cursor"]
                        .as_str()
                        .ok_or_else(|| Error::new("FIXTURE_FORMAT"))?
                        .to_owned(),
                )
            };
            let raw = p["raw"]
                .as_str()
                .ok_or_else(|| Error::new("FIXTURE_FORMAT"))?
                .as_bytes()
                .to_vec();
            pages.push_back((collection, cursor, raw));
        }
        Ok(Self { pages })
    }
}
impl Transport for Fixture {
    fn page(
        &mut self,
        r: ptds_app::provider_api::PageRequest<'_>,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Vec<u8>> {
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        let (c, cursor, b) = self
            .pages
            .pop_front()
            .ok_or_else(|| Error::new("FIXTURE_INCOMPLETE"))?;
        if c != r.collection.label() || cursor.as_deref() != r.next_token {
            return Err(Error::new("FIXTURE_ORDER"));
        }
        Ok(b)
    }
}
