//! Finite-service client. No shared client secret, health proxy or CLI parsing.
use crate::{
    connect_service::{Authenticator, TokenResponse},
    oura::Binding,
    oura_credentials::{Secret, Vault, namespace},
};
use ptds_app::{
    Error, Result, canonical,
    connect_contract::{AuthBinding, InstallationKey, ProofRequest, RuntimeAdmission},
    ports::Clock,
    provider_api::{PageRequest, Transport, requested_fields},
};
use serde_json::{Value, json};
use std::time::Duration;
use zeroize::Zeroizing;
pub trait Browser {
    fn open(&mut self, url: &str, cancel: &dyn Fn() -> bool) -> Result<()>;
}
fn now() -> Result<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|v| v.as_secs())
        .map_err(|_| Error::new("INVALID_CLOCK"))
}
fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Error::new("HTTP_RUNTIME"))
}
#[derive(Clone, Copy)]
enum ClientUse { Authorization, Resource }

fn client(purpose: ClientUse) -> Result<reqwest::Client> {
    let builder = reqwest::Client::builder()
        .no_proxy()
        .user_agent("PTDS-Connect/0.2")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(35));
    let builder = match purpose {
        ClientUse::Resource => builder.retry(reqwest::retry::never()),
        ClientUse::Authorization => builder,
    };
    #[cfg(test)]
    let builder = health7_wire_test::configure(builder, purpose);
    builder.build()
        .map_err(|_| Error::new("HTTP_CONFIGURATION"))
}
async fn bytes(
    c: &reqwest::Client,
    url: &str,
    body: Option<Vec<u8>>,
    token: Option<&str>,
    limit: usize,
    cancel: &dyn Fn() -> bool,
) -> Result<Zeroizing<Vec<u8>>> {
    bytes_with_language(c,url,body,token,limit,cancel,None).await
}
async fn bytes_with_language(
    c: &reqwest::Client, url: &str, body: Option<Vec<u8>>, token: Option<&str>,
    limit: usize, cancel: &dyn Fn() -> bool, language: Option<ptds_app::ui_locale::Language>,
) -> Result<Zeroizing<Vec<u8>>> {
    let request = if let Some(body) = body {
        c.post(url)
            .header("content-type", "application/json")
            .body(body)
    } else {
        c.get(url)
    };
    let request = match language {
        Some(lang) => request.header("Accept-Language", lang.tag()),
        None => request,
    };
    let request = if let Some(t) = token {
        request.bearer_auth(t)
    } else {
        request
    };
    let work = async {
        let mut r = request
            .send()
            .await
            .map_err(|_| Error::new("DELIVERY_UNKNOWN"))?;
        if token.is_some() {
            match r.status().as_u16() {
                401 => return Err(Error::new("REAUTH_REQUIRED")),
                403 => return Err(Error::new("PROVIDER_ACCESS_DENIED")),
                429 => return Err(Error::new("PROVIDER_RATE_LIMITED")),
                200..=299 => (),
                _ => return Err(Error::new("PROVIDER_HTTP_FAILED")),
            }
        }
        let success = r.status().is_success();
        let mut raw = Zeroizing::new(Vec::new());
        while let Some(chunk) = r
            .chunk()
            .await
            .map_err(|_| Error::new("DELIVERY_UNKNOWN"))?
        {
            if raw.len() + chunk.len() > limit {
                return Err(Error::new("RESPONSE_LIMIT"));
            }
            raw.extend_from_slice(&chunk)
        }
        if !success {
            let v: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
            return Err(Error::new(match v["code"].as_str() {
                Some("ATTEMPT_EXPIRED_OR_UNKNOWN") => "ATTEMPT_EXPIRED_OR_UNKNOWN",
                Some("SERVICE_BUSY") => "SERVICE_BUSY",
                Some("REAUTH_REQUIRED") => "REAUTH_REQUIRED",
                _ => "AUTH_SERVICE_REJECTED",
            }));
        }
        Ok(raw)
    };
    tokio::pin!(work);
    loop {
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        tokio::select! {v=&mut work=>return v,_=tokio::time::sleep(Duration::from_millis(25))=>()}
    }
}
/// Release/8 grants this broker one specific application, callback and permission set.
/// Check the public authorization parameters before handing the URL to the browser.
fn whoop_authorization_parameters(url: &reqwest::Url, client_id: &str, callback: &str) -> Result<()> {
    let mut fields = std::collections::BTreeMap::new();
    for (key, value) in url.query_pairs() {
        if fields.insert(key.into_owned(), value.into_owned()).is_some() {
            return Err(Error::new("WHOOP_AUTHORIZATION_PARAMETERS"));
        }
    }
    let value = |name: &str| fields.get(name).map(String::as_str);
    let scopes = value("scope").unwrap_or_default().split(' ').collect::<std::collections::BTreeSet<_>>();
    let expected = ptds_app::connect_contract::WHOOP_STANDING_SCOPE.split(' ').collect::<std::collections::BTreeSet<_>>();
    let valid_challenge = value("code_challenge").is_some_and(|s| s.len()==43 &&
        s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_')));
    if fields.len() != 7 || value("response_type") != Some("code") || value("client_id") != Some(client_id)
        || value("redirect_uri") != Some(callback) || value("code_challenge_method") != Some("S256")
        || !valid_challenge || !value("state").is_some_and(|s| !s.is_empty() && s.len()<=256 && !s.chars().any(char::is_control))
        || scopes != expected || value("scope").is_none_or(|s| s.split(' ').count()!=expected.len()) {
        return Err(Error::new("WHOOP_AUTHORIZATION_PARAMETERS"));
    }
    Ok(())
}

pub struct AuthClient {
    provider: String,
    attempt_purpose: String,
    admission: RuntimeAdmission,
    vault: Box<dyn Vault>,
    key: InstallationKey,
    browser: Box<dyn Browser>,
    client: reqwest::Client,
}
impl AuthClient {
    pub fn new(
        admission: RuntimeAdmission,
        mut vault: Box<dyn Vault>,
        browser: Box<dyn Browser>,
    ) -> Result<Self> {
        if admission.release().app_policy.policy.version == "4" { return Err(Error::new("LOCAL_OAUTH_REQUIRED")); }
        admission.current(now()?)?;
        let attempt_purpose = if admission.profile().is_connection_only() {
            format!("AUTH_ATTEMPT/3/{}", admission.release().app_policy.digest()?)
        } else {
            "AUTH_ATTEMPT".into()
        };
        let slot = namespace(admission.installation(), "CONNECT", "INSTALLATION_PROOF");
        let raw = match vault.load(&slot) {
            Ok(s) => s,
            Err(e) if e.code == "CREDENTIAL_MISSING" => {
                let s = Secret::new(InstallationKey::generate()?)?;
                vault.save(&slot, &s)?;
                if vault.load(&slot)?.0 != s.0 {
                    return Err(Error::new("CREDENTIAL_SAVE_UNKNOWN"));
                }
                s
            }
            Err(e) => return Err(e),
        };
        Ok(Self {
            provider: "OURA".into(),
            attempt_purpose,
            admission,
            vault,
            key: InstallationKey::restore(&raw.0)?,
            browser,
            client: client(ClientUse::Authorization)?,
        })
    }
    pub fn select_provider(mut self, provider: &str) -> Result<Self> {
        self.admission.provider(provider, now()?)?;
        self.provider = provider.into();
        Ok(self)
    }
    fn slot(&self, request: &str) -> String {
        namespace(self.admission.installation(), request, &self.attempt_purpose)
    }
    fn persist(&mut self, request: &str, v: &Value) -> Result<()> {
        let slot = self.slot(request);
        let raw = Secret::new(serde_json::to_vec(v).map_err(|_| Error::new("AUTH_FORMAT"))?)?;
        self.vault.save(&slot, &raw)?;
        if self.vault.load(&slot)?.0 != raw.0 {
            return Err(Error::new("CREDENTIAL_SAVE_UNKNOWN"));
        }
        Ok(())
    }
    fn load(&self, request: &str) -> Result<Value> {
        let raw = self.vault.load(&self.slot(request))?;
        serde_json::from_slice(&raw.0).map_err(|_| Error::new("AUTH_FORMAT"))
    }
    fn post(&self, path: &str, v: &Value, cancel: &dyn Fn() -> bool) -> Result<Value> {
        self.admission.current(now()?)?;
        let raw = runtime()?.block_on(bytes_with_language(
            &self.client,
            &format!("{}{path}", self.admission.release().auth_origin),
            Some(serde_json::to_vec(v).map_err(|_| Error::new("AUTH_FORMAT"))?),
            None,
            65536,
            cancel,
            if path == "/v1/challenge" { ptds_app::ui_locale::current() } else { None },
        ))?;
        serde_json::from_slice(&raw).map_err(|_| Error::new("AUTH_FORMAT"))
    }
    fn operation(
        &self,
        m: &Value,
        operation: &str,
        body: Value,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let binding: AuthBinding =
            serde_json::from_value(m["binding"].clone()).map_err(|_| Error::new("AUTH_BINDING"))?;
        if binding.installation_key != self.key.public() {
            return Err(Error::new("INSTALLATION_PROOF"));
        }
        let request = ProofRequest {
            operation: operation.into(),
            attempt: m["attempt"]
                .as_str()
                .ok_or_else(|| Error::new("AUTH_FORMAT"))?
                .into(),
            nonce: m["nonce"]
                .as_str()
                .ok_or_else(|| Error::new("AUTH_FORMAT"))?
                .into(),
            binding,
            body,
        };
        self.post(
            "/v1/operation",
            &serde_json::to_value(self.key.sign(request)?)
                .map_err(|_| Error::new("AUTH_FORMAT"))?,
            cancel,
        )
    }
    pub fn status(&self, request: &str, cancel: &dyn Fn() -> bool) -> Result<Value> {
        let m = self.load(request)?;
        if m["attempt"].is_null() {
            return Ok(json!({"state":"DELIVERY_UNKNOWN","request_id":request}));
        }
        let mut v = match self.operation(&m, "STATUS", json!({}), cancel) {
            Ok(v) => v,
            Err(e) if e.code == "ATTEMPT_EXPIRED_OR_UNKNOWN" => {
                return Ok(json!({"state":"DELIVERY_UNKNOWN","request_id":request}));
            }
            Err(e) => return Err(e),
        };
        if v["attempt"]!=m["attempt"] || v["binding"]!=m["binding"] {
            return Err(Error::new("AUTH_BINDING"));
        }
        v.as_object_mut()
            .ok_or_else(|| Error::new("AUTH_FORMAT"))?
            .remove("token");
        Ok(v)
    }
    fn delivery(
        &mut self,
        request: &str,
        m: &mut Value,
        cancel: &dyn Fn() -> bool,
    ) -> Result<TokenResponse> {
        let v = self.operation(m, "STATUS", json!({}), cancel)?;
        if v["binding"] != m["binding"] || v["attempt"] != m["attempt"] {
            return Err(Error::new("AUTH_BINDING"));
        }
        if v["state"] != "DELIVERY_READY" {
            return Err(Error::new(if v["state"] == "EXPIRED" {
                "REAUTH_REQUIRED"
            } else if v["state"]=="CANCELLED" && v["denied_before_exchange"]==true
                && v["token"].is_null() && v["delivery_digest"].is_null() {
                "BROKER_AUTHORIZATION_DECLINED"
            } else if v["state"] == "CANCELLED" {
                "AUTH_CANCELLED"
            } else if ["PREPARED", "EXCHANGING"].contains(&v["state"].as_str().unwrap_or("")) {
                "AUTH_PENDING"
            } else {
                "DELIVERY_UNKNOWN"
            }));
        }
        let digest = canonical::sha256(&canonical::bytes(&v["token"])?);
        if v["delivery_digest"] != digest {
            return Err(Error::new("DELIVERY_INTEGRITY"));
        }
        m["delivery_digest"] = json!(digest);
        self.persist(request, m)?;
        let mut decoded = v["token"].clone();
        if let Some(value) = decoded.get("expires_in") {
            let text = value.as_str().ok_or_else(|| Error::new("TOKEN_FORMAT"))?;
            let seconds = text
                .parse::<u64>()
                .map_err(|_| Error::new("TOKEN_FORMAT"))?;
            if seconds == 0 || seconds.to_string() != text {
                return Err(Error::new("TOKEN_FORMAT"));
            }
            decoded["expires_in"] = json!(seconds);
        }
        let token: TokenResponse =
            serde_json::from_value(decoded).map_err(|_| Error::new("TOKEN_FORMAT"))?;
        Ok(token)
    }
    pub fn resume(&mut self, request: &str, cancel: &dyn Fn() -> bool) -> Result<TokenResponse> {
        let mut m = self.load(request)?;
        self.delivery(request, &mut m, cancel)
    }
    pub fn revoke(&mut self, request: &str, cancel: &dyn Fn() -> bool) -> Result<()> {
        let mut m = self.load(request)?;
        match self.operation(&m, "REVOKE", json!({}), cancel) {
            Ok(_) => return Ok(()),
            Err(e) if e.code == "ATTEMPT_EXPIRED_OR_UNKNOWN" => (),
            Err(e) => return Err(e),
        }
        // A new proof challenge can revoke the same authoritative connection after
        // its old delivery tombstone expires. It never exchanges or refreshes tokens.
        let c = self.post("/v1/challenge", &m["binding"], cancel)?;
        m["attempt"] = c["attempt"].clone();
        m["nonce"] = c["nonce"].clone();
        self.persist(request, &m)?;
        self.operation(&m, "REVOKE", json!({}), cancel)?;
        Ok(())
    }
}
impl Authenticator for AuthClient {
    fn provider(&self) -> &str {
        &self.provider
    }
    fn status(&mut self, request: &str, cancel: &dyn Fn() -> bool) -> Result<Value> {
        AuthClient::status(self, request, cancel)
    }
    fn resume(&mut self, request: &str, cancel: &dyn Fn() -> bool) -> Result<TokenResponse> {
        AuthClient::resume(self, request, cancel)
    }
    fn exchange(
        &mut self,
        a: &RuntimeAdmission,
        b: &Binding,
        request: &str,
        cancel: &dyn Fn() -> bool,
    ) -> Result<TokenResponse> {
        self.login(a, b, request, cancel, "START")
    }
    fn reauthorize(
        &mut self,
        a: &RuntimeAdmission,
        b: &Binding,
        request: &str,
        cancel: &dyn Fn() -> bool,
    ) -> Result<TokenResponse> {
        self.login(a, b, request, cancel, "REAUTHORIZE")
    }
    fn disconnect(&mut self, request: &str, cancel: &dyn Fn() -> bool) -> Result<()> {
        self.revoke(request, cancel)
    }
    fn refresh(
        &mut self,
        a: &RuntimeAdmission,
        b: &Binding,
        request: &str,
        refresh: &Secret,
        cancel: &dyn Fn() -> bool,
    ) -> Result<TokenResponse> {
        a.current(now()?)?;
        if a.digest() != self.admission.digest() {
            return Err(Error::new("AUTH_BINDING"));
        }
        match self.vault.load(&self.slot(request)) {
            Ok(_) => return self.resume(request, cancel),
            Err(e) if e.code == "CREDENTIAL_MISSING" => (),
            Err(e) => return Err(e),
        }
        let binding = AuthBinding {
            provider: self.provider.clone(),
            app_id: a.release().app_policy.app.app_id.clone(),
            app_version: a.release().app_policy.app.version.clone(),
            installation_key: self.key.public(),
            space: b.context.space.clone(),
            principal: b.context.principal.clone(),
            branch: b.context.branch.clone(),
            connection: b.connection_id.clone(),
            generation: b.generation.clone(),
            local_request: request.into(),
        };
        binding.validate()?;
        let binding = serde_json::to_value(binding).map_err(|_| Error::new("AUTH_FORMAT"))?;
        self.persist(
            request,
            &json!({"binding":binding,"state":"CHALLENGE_REQUESTED"}),
        )?;
        let c = self.post("/v1/challenge", &binding, cancel)?;
        let mut m = json!({"binding":binding,"attempt":c["attempt"],"nonce":c["nonce"],"state":"CHALLENGE","delivery_digest":null});
        self.persist(request, &m)?;
        self.operation(&m,"REFRESH",json!({"refresh_token":std::str::from_utf8(&refresh.0).map_err(|_|Error::new("TOKEN_FORMAT"))?}),cancel)?;
        self.delivery(request, &mut m, cancel)
    }
    fn acknowledge(&mut self, request: &str, cancel: &dyn Fn() -> bool) -> Result<()> {
        let mut m = self.load(request)?;
        let v = self.operation(
            &m,
            "ACK",
            json!({"delivery_digest":m["delivery_digest"]}),
            cancel,
        )?;
        if v["state"] != "ACKED" {
            return Err(Error::new("ACK_UNKNOWN"));
        }
        m["state"] = json!("ACKED");
        self.persist(request, &m)
    }
}
/// Only the engineering host constructs this local fictional browser adapter.
/// It follows one exact registered callback; no arbitrary URL or redirect chain.
pub struct SyntheticBrowser {
    pub admission: RuntimeAdmission,
}
impl Browser for SyntheticBrowser {
    fn open(&mut self, url: &str, cancel: &dyn Fn() -> bool) -> Result<()> {
        if self.admission.is_production() {
            return Err(Error::new("TEST_SCOPE_REQUIRED"));
        }
        let c = client(ClientUse::Authorization)?;
        let u = reqwest::Url::parse(url).map_err(|_| Error::new("AUTH_ORIGIN"))?;
        if u.origin().ascii_serialization() != self.admission.release().vendor_origin {
            return Err(Error::new("AUTH_ORIGIN"));
        }
        let raw = runtime()?.block_on(bytes(&c, url, None, None, 16384, cancel))?;
        let v: Value = serde_json::from_slice(&raw).map_err(|_| Error::new("AUTH_FORMAT"))?;
        let callback = v["callback"]
            .as_str()
            .ok_or_else(|| Error::new("CALLBACK_FORMAT"))?;
        let u = reqwest::Url::parse(callback).map_err(|_| Error::new("CALLBACK_FORMAT"))?;
        if u.origin().ascii_serialization() != self.admission.release().auth_origin
            || !["/callback/OURA", "/callback/WHOOP"].contains(&u.path())
        {
            return Err(Error::new("CALLBACK_BINDING"));
        }
        runtime()?.block_on(bytes(&c, callback, None, None, 16384, cancel))?;
        Ok(())
    }
}
pub struct DirectPages {
    local_whoop:Option<ptds_app::connect_contract::whoop_local::LocalWhoopProjection>,
    provider: String,
    admission: RuntimeAdmission,
    token: Secret,
    client: reqwest::Client,
}
impl DirectPages {
    pub fn new(admission: RuntimeAdmission, token: Secret, provider: &str) -> Result<Self> {
        if admission.is_production() && provider=="WHOOP" {return Err(Error::new("PROVIDER_BINDING"));}
        Self::from_connection(admission,token,provider)
    }
    pub(crate) fn from_connection(admission: RuntimeAdmission, token: Secret, provider: &str) -> Result<Self> {
        admission.profile().require_health_access()?;
        Self::checked_token(admission,token,provider)
    }
    fn checked_token(admission:RuntimeAdmission,token:Secret,provider:&str)->Result<Self> {
        Self::with_local_projection(admission,token,provider,None)
    }
    pub(crate) fn from_local_whoop(admission:RuntimeAdmission,token:Secret,access:ptds_app::connect_contract::whoop_local::LocalWhoopProjection)->Result<Self>{
        access.current(now()?)?;
        Self::with_local_projection(admission,token,"WHOOP",Some(access))
    }
    fn with_local_projection(admission:RuntimeAdmission,token:Secret,provider:&str,local_whoop:Option<ptds_app::connect_contract::whoop_local::LocalWhoopProjection>)->Result<Self>{
        if token.0.is_empty()
            || token.0.len() > 4096
            || token.0.iter().any(|b| b.is_ascii_control())
            || (admission.is_production() == token.0.starts_with(b"SYNTHETIC-"))
        {
            return Err(Error::new("SYNTHETIC_TOKEN_REQUIRED"));
        }
        if !["OURA", "WHOOP"].contains(&provider)
            || (admission.is_production() && local_whoop.is_none() && if admission.release().app_policy.whoop_broker() {provider!="WHOOP"} else {provider!="OURA"})
        {
            return Err(Error::new("PROVIDER_NOT_AVAILABLE"));
        }
        Ok(Self {
            provider: provider.into(),
            local_whoop,
            admission,
            token,
            client: client(ClientUse::Resource)?,
        })
    }
}
/// WHOOP v2 uses the bound connection and the input profile verified at construction.
pub struct WhoopSleepPages {
    pub(crate) pages: DirectPages,
    pub(crate) binding: crate::oura::Binding,
    pub(crate) account: Option<i64>,
    pub(crate) calendar: WhoopCalendar,
}

pub(crate) enum WhoopCalendar {
    FixedOffset(String), Iana(String), Reviewed(ptds_app::single_batch::LocalDays),
}
impl WhoopCalendar {
    fn midnight(&self, date: &str) -> Result<String> {
        let day = ptds_app::provider_api::date(date)?;
        match self {
            Self::FixedOffset(offset) => Ok(format!("{day}T00:00:00{offset}")),
            Self::Iana(name) => ptds_app::oura_calendar::midnight(name, day),
            Self::Reviewed(_) => Err(Error::new("LOCAL_WINDOW_CHANGED")),
        }
    }
}
impl Transport for WhoopSleepPages {
    fn provider(&self) -> &str { "WHOOP" }
    fn whoop_v2_account(&self) -> Option<i64> { self.account }
    fn uses_whoop_v2(&self) -> bool { true }
    fn whoop_release(&self) -> Option<&RuntimeAdmission> {Some(&self.pages.admission)}
    fn local_whoop_projection(&self)->Option<&ptds_app::connect_contract::whoop_local::LocalWhoopProjection>{self.pages.local_whoop.as_ref()}
    fn page(&mut self, r: PageRequest<'_>, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        use ptds_app::{provider_api::{Collection, date}, whoop::{QueryPeriod, Resource}};
        let resource=match r.collection {
            Collection::Sleep => Resource::Sleep,
            Collection::Cycle if self.pages.local_whoop.is_some() || self.pages.admission.release().app_policy.whoop_standing() => Resource::Cycle,
            _ => return Err(Error::new("PROVIDER_BINDING")),
        };
        if r.fields!=requested_fields("WHOOP",r.collection)? || r.plan.nature != if self.pages.admission.is_production() {"REAL"} else {"SYNTHETIC"} ||
            r.plan.connection_id != self.binding.connection_id || r.plan.connection_generation != self.binding.generation ||
            r.plan.context != self.binding.context { return Err(Error::new("PROVIDER_BINDING")); }
        if self.pages.local_whoop.as_ref().is_some_and(|a|!a.matches(r.plan)){return Err(Error::new("WHOOP_SUPPLEMENT_BINDING"));}
        if let WhoopCalendar::Reviewed(days) = &self.calendar {
            if resource != Resource::Sleep || self.pages.local_whoop.is_some()
                || !self.pages.admission.release().app_policy.scoped_foreground_sleep() {
                return Err(Error::new("PROVIDER_BINDING"));
            }
            let period = days.sleep_query(&r.plan.window, &crate::connect_service::NativeClock::default())?;
            if cancel() { return Err(Error::new("CANCELLED")); }
            return self.pages.whoop_raw_page(resource, &period, r.next_token, cancel);
        }
        let until = date(&r.plan.window.end_day)?.next_day().ok_or_else(|| Error::new("INVALID_DATE"))?;
        let period = QueryPeriod::new(&self.calendar.midnight(&r.plan.window.start_day)?,
            &self.calendar.midnight(&until.to_string())?)?;
        self.pages.whoop_raw_page(resource, &period, r.next_token, cancel)
    }
}

impl Transport for DirectPages {
    fn provider(&self) -> &str {
        &self.provider
    }
    fn page(&mut self, r: PageRequest<'_>, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        self.admission.current(now()?)?;
        self.admission.profile().require_health_access()?;
        self.request(r,cancel)
    }
}
impl DirectPages {
    /// Resource access still requires a verified profile and provider-scoped
    /// bearer. Production WHOOP access uses the release-bound foreground transport.
    pub fn whoop_v2(
        &self,
        resource: ptds_app::whoop::Resource,
        account: i64,
        period: &ptds_app::whoop::QueryPeriod,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Vec<ptds_app::whoop::Event>> {
        if self.provider != "WHOOP" || self.admission.is_production() {
            return Err(Error::new("PROVIDER_NOT_AVAILABLE"));
        }
        let provider = self.admission.provider("WHOOP", now()?)?;
        self.admission.profile().require_health_access()?;
        let scopes: Vec<_> = provider.scopes.iter().map(String::as_str).collect();
        let events = ptds_app::whoop::fetch(resource, account, &scopes, |_, cursor| {
            self.whoop_raw_page(resource, period, cursor, cancel)
        }, cancel)?;
        if events.iter().any(|event| !period.overlaps(event)) {
            return Err(Error::new("OUTSIDE_WINDOW"));
        }
        Ok(events)
    }

    fn whoop_raw_page(&self, resource: ptds_app::whoop::Resource, period: &ptds_app::whoop::QueryPeriod,
        cursor: Option<&str>, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        if self.provider!="WHOOP" {return Err(Error::new("PROVIDER_NOT_AVAILABLE"));}
        let now=now()?;
        self.admission.current(now)?;
        let origin=if let Some(access)=&self.local_whoop {
            access.current(now)?;
            if !matches!(resource,ptds_app::whoop::Resource::Cycle|ptds_app::whoop::Resource::Sleep) {return Err(Error::new("PROVIDER_SCOPE_DENIED"));}
            if self.admission.is_production(){ptds_app::connect_contract::WHOOP_API_ORIGIN}else{&self.admission.release().vendor_origin}
        } else {
            if self.admission.is_production() && !self.admission.release().app_policy.whoop_broker(){return Err(Error::new("PROVIDER_NOT_AVAILABLE"));}
            self.admission.profile().require_health_access()?;
            let provider=self.admission.provider("WHOOP",now)?;
            if !provider.scopes.iter().any(|s|s==resource.scope()){return Err(Error::new("PROVIDER_SCOPE_DENIED"));}
            &self.admission.release().vendor_origin
        };
        let (start, end) = period.wire()?;
        let mut url = reqwest::Url::parse(origin)
            .and_then(|origin| origin.join(resource.path())).map_err(|_| Error::new("ENDPOINT"))?;
        {
            let mut params = url.query_pairs_mut();
            params.append_pair("start", &start).append_pair("end", &end).append_pair("limit", "25");
            if let Some(token) = cursor { params.append_pair("nextToken", token); }
        }
        let bearer = std::str::from_utf8(&self.token.0).map_err(|_| Error::new("TOKEN_FORMAT"))?;
        Ok(runtime()?.block_on(bytes(&self.client, url.as_str(), None, Some(bearer),
            ptds_app::provider_api::MAX_PAGE_BYTES, cancel)).map_err(|e| {
                if e.code=="REAUTH_REQUIRED" && (self.local_whoop.is_some() || self.admission.release().app_policy.whoop_standing()) {Error::new("WHOOP_RESOURCE_TOKEN_EXPIRED")} else {e}
            })?.to_vec())
    }

    fn request(&mut self,r:PageRequest<'_>,cancel:&dyn Fn()->bool)->Result<Vec<u8>> {
        if self.admission.is_production() && self.provider!="OURA" {return Err(Error::new("PROVIDER_BINDING"));}
        if r.fields != requested_fields(&self.provider, r.collection)? {
            return Err(Error::new("UNREQUESTED_PROVIDER_FIELD"));
        }
        let endpoint = if self.admission.is_production() {
            format!(
                "https://api.ouraring.com/v2/usercollection/{}",
                r.collection.label()
            )
        } else {
            format!(
                "{}/health/{}/{}",
                self.admission.release().vendor_origin,
                self.provider,
                r.collection.label()
            )
        };
        let mut u = reqwest::Url::parse(&endpoint).map_err(|_| Error::new("ENDPOINT"))?;
        #[cfg(test)]
        health7_wire_test::route_loopback(&mut u)?;
        {
            let mut q = u.query_pairs_mut();
            q.append_pair("start_date", &r.plan.window.start_day)
                .append_pair("end_date", &r.plan.window.end_day)
                .append_pair("fields", r.fields);
            if let Some(t) = r.next_token {
                q.append_pair("next_token", t);
            }
        }
        let token = std::str::from_utf8(&self.token.0).map_err(|_| Error::new("TOKEN_FORMAT"))?;
        let raw = runtime()?.block_on(bytes(
            &self.client,
            u.as_str(),
            None,
            Some(token),
            r.max_bytes,
            cancel,
        ))?;
        Ok(raw.to_vec())
    }
}

/// No URL/CA injection or public construction from a boolean. The Store-issued
/// capability and exact immutable base release authorize every request.
pub struct Health7Pages<'a>{inner:DirectPages,access:ptds_sqlite::Health7Access,clock:&'a dyn Clock}
impl<'a> Health7Pages<'a>{
    pub fn new(admission:RuntimeAdmission,bearer:crate::oura::Health7Bearer,access:ptds_sqlite::Health7Access,clock:&'a dyn Clock)->Result<Self>{
        access.current(clock)?;
        let (token,binding)=bearer.into_parts();
        if &binding!=access.binding(){return Err(Error::new("HEALTH7_BINDING"));}
        if admission.digest()!=access.binding().base_release_digest || admission.file_digest()!=access.binding().base_file_sha256
            || admission.profile().digest()?!=access.binding().asset_profile_digest || admission.installation()!=access.binding().installation {return Err(Error::new("HEALTH7_BINDING"));}
        Ok(Self{inner:DirectPages::checked_token(admission,token,"OURA")?,access,clock})
    }
}
impl Transport for Health7Pages<'_> {
    fn page(&mut self, request: PageRequest<'_>, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        self.resource_page(request, cancel, false)
    }
    fn standing_page(&mut self, request: PageRequest<'_>, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        if !self.access.is_standing() { return Err(Error::new("STANDING_BINDING")); }
        self.resource_page(request, cancel, true)
    }
}

impl Health7Pages<'_> {
    fn resource_page(&mut self, r: PageRequest<'_>, cancel: &dyn Fn() -> bool, standing: bool) -> Result<Vec<u8>> {
        self.access.page(r.plan, self.clock)?;
        if cancel() { return Err(Error::new("CANCELLED")); }
        let mut wire_plan = r.plan.clone();
        // Never change the logical window used to validate the returned vendor day.
        // Standing queries send the last authorized vendor date for both collections.
        // Foreground CHECK keeps its separately verified wire contract.
        if !standing {
            wire_plan.window.end_day = ptds_app::provider_api::date(&r.plan.window.end_day)?
                .next_day().ok_or_else(|| Error::new("INVALID_DATE"))?.to_string();
        }
        let result = self.inner.request(PageRequest { plan: &wire_plan, ..r },
            &|| cancel() || self.access.current(self.clock).is_err());
        self.access.current(self.clock)?;
        if cancel() { return Err(Error::new("CANCELLED")); }
        result
    }
}

impl AuthClient {
    fn login(
        &mut self,
        a: &RuntimeAdmission,
        b: &Binding,
        request: &str,
        cancel: &dyn Fn() -> bool,
        operation: &str,
    ) -> Result<TokenResponse> {
        a.current(now()?)?;
        if a.digest() != self.admission.digest() {
            return Err(Error::new("AUTH_BINDING"));
        }
        let binding = AuthBinding {
            provider: self.provider.clone(),
            app_id: a.release().app_policy.app.app_id.clone(),
            app_version: a.release().app_policy.app.version.clone(),
            installation_key: self.key.public(),
            space: b.context.space.clone(),
            principal: b.context.principal.clone(),
            branch: b.context.branch.clone(),
            connection: b.connection_id.clone(),
            generation: b.generation.clone(),
            local_request: request.into(),
        };
        binding.validate()?;
        // Existing metadata always recovers the original attempt. Never replay START
        // or allocate a second server attempt after an uncertain transport response.
        match self.vault.load(&self.slot(request)) {
            Ok(_) => return self.resume(request, cancel),
            Err(e) if e.code == "CREDENTIAL_MISSING" => (),
            Err(e) => return Err(e),
        }
        let binding = serde_json::to_value(binding).map_err(|_| Error::new("AUTH_FORMAT"))?;
        self.persist(
            request,
            &json!({"binding":binding,"state":"CHALLENGE_REQUESTED"}),
        )?;
        let c = self.post("/v1/challenge", &binding, cancel)?;
        let mut m = json!({"binding":binding,"attempt":c["attempt"],"nonce":c["nonce"],"state":"CHALLENGE","delivery_digest":null});
        self.persist(request, &m)?;
        let ready = self.operation(&m, operation, json!({}), cancel)?;
        let url = ready["authorize_url"]
            .as_str()
            .ok_or_else(|| Error::new("AUTH_FORMAT"))?;
        let u = reqwest::Url::parse(url).map_err(|_| Error::new("AUTH_FORMAT"))?;
        let (origin, path) = if self.admission.is_production() {
            let (authorize, _) = ptds_app::connect_contract::oauth_endpoints(&self.provider)?;
            let expected = reqwest::Url::parse(authorize).map_err(|_| Error::new("AUTH_ORIGIN"))?;
            (expected.origin().ascii_serialization(), expected.path().to_owned())
        } else {
            (
                self.admission.release().vendor_origin.clone(),
                format!("/oauth/{}/authorize", self.provider),
            )
        };
        if u.origin().ascii_serialization() != origin
            || u.path() != path
            || !u.username().is_empty()
            || u.password().is_some()
            || u.fragment().is_some()
        {
            return Err(Error::new("AUTH_ORIGIN"));
        }
        if self.provider=="WHOOP" && self.admission.release().app_policy.whoop_standing() {
            let configured = self.admission.release().app_policy.app.providers.iter().find(|p|p.id=="WHOOP")
                .ok_or_else(||Error::new("PROVIDER_NOT_AVAILABLE"))?;
            let callback=format!("{}/callback/WHOOP",self.admission.release().auth_origin);
            whoop_authorization_parameters(&u,&configured.client_id,&callback)?;
        }
        if let Err(e) = self.browser.open(url, cancel) {
            let _ = self.operation(&m, "CANCEL", json!({}), &|| false);
            return Err(e);
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(300);
        loop {
            if cancel() {
                let _ = self.operation(&m, "CANCEL", json!({}), &|| false);
                return Err(Error::new("CANCELLED"));
            }
            match self.delivery(request, &mut m, cancel) {
                // The callback can own the service while exchanging the code. Only poll
                // STATUS on the existing attempt; START and the callback are not replayed.
                Err(e) if matches!(e.code, "AUTH_PENDING" | "SERVICE_BUSY")
                    && std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(200))
                }
                result => return result,
            }
        }
    }
}

// The test binary exercises the real resource client against a TLS peer owned by the
// harness. Neither the trust anchor nor the routing/timeout controls exist in a product build.
#[cfg(test)]
mod health7_wire_test {
    use super::*;
    use crate::connect_service::{ConnectService, NativeIds};
    use ptds_app::{connect_contract::{SignedHealth7Grant, hex, unhex}, ports::{Review, ReviewKind}, provider_api::Window};
    use std::{cell::RefCell, collections::BTreeMap, fs, path::PathBuf, time::Instant};

    struct Route { port: u16, host: &'static str, ca: Option<Vec<u8>>, timeout: Duration }
    thread_local! { static ROUTE: RefCell<Option<Route>> = const { RefCell::new(None) }; }

    pub(super) fn configure(builder: reqwest::ClientBuilder, purpose: ClientUse) -> reqwest::ClientBuilder {
        if !matches!(purpose, ClientUse::Resource) { return builder; }
        ROUTE.with_borrow(|r| {
            let Some(r) = r else { return builder };
            let builder = builder.timeout(r.timeout);
            match &r.ca {
                None => builder,
                Some(pem) => builder.tls_certs_only([reqwest::Certificate::from_pem(pem).unwrap()]),
            }
        })
    }

    pub(super) fn route_loopback(url: &mut reqwest::Url) -> Result<()> {
        ROUTE.with_borrow(|r| {
            if let Some(r) = r {
                if url.scheme() != "http" || url.host_str() != Some("127.0.0.1") || url.port()!=Some(18782)
                    || !url.path().starts_with("/health/OURA/") { return Err(Error::new("TEST_ROUTE_SCOPE")); }
                url.set_scheme("https").unwrap();
                url.set_host(Some(r.host)).unwrap();
                url.set_port(Some(r.port)).unwrap();
            }
            Ok(())
        })
    }

    #[derive(Default)]
    struct TestVault(BTreeMap<String, Vec<u8>>);
    impl Vault for TestVault {
        fn load(&self,k:&str)->Result<Secret>{Secret::new(self.0.get(k).ok_or_else(||Error::new("CREDENTIAL_MISSING"))?.clone())}
        fn save(&mut self,k:&str,v:&Secret)->Result<()>{self.0.insert(k.into(),v.0.to_vec());Ok(())}
        fn erase(&mut self,k:&str)->Result<()>{self.0.remove(k);Ok(())}
    }
    struct Fixture;
    impl Clock for Fixture {
        fn millis(&self)->u64{100}
        fn utc(&self)->String{"2026-11-13T00:00:00Z".into()}
    }
    impl Review for Fixture {
        fn confirm(&mut self,_:&str,_:&str,_:&str)->Result<ReviewKind>{Ok(ReviewKind::Engineering)}
    }
    impl Authenticator for Fixture {
        fn oauth_diagnostic(&self)->Option<ptds_app::connect_contract::OAuthDiagnostic>{
            use ptds_app::connect_contract::{OAuthDiagnostic,OAuthStage,IssuerClass,ScopeClass};
            Some(OAuthDiagnostic{stage:OAuthStage::TokenResponse,issuer:IssuerClass::OuraMoi,callback_scope:ScopeClass::Missing,token_request_started:Some(true),token_scope:ScopeClass::ExtapiDaily})
        }
        fn exchange(&mut self,_:&RuntimeAdmission,_:&Binding,_:&str,_:&dyn Fn()->bool)->Result<TokenResponse>{
            serde_json::from_value(json!({"access_token":"SYNTHETIC-MOI-ACCESS","refresh_token":"SYNTHETIC-MOI-REFRESH","token_type":"Bearer","scope":"extapi:daily"})).map_err(|_|Error::new("FIXTURE"))
        }
        fn acknowledge(&mut self,_:&str,_:&dyn Fn()->bool)->Result<()>{Ok(())}
    }

    #[test]
    #[ignore="requires the bounded loopback TLS peer and an exclusive synthetic Store"]
    fn health7_real_resource_client_tls_redirect_timeout_cancel_and_late() {
        let root=PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap());
        for dir in ["spaces","exports","backups","fixtures"] { fs::create_dir_all(root.join(dir)).unwrap(); }
        let wire=PathBuf::from(std::env::var_os("PTDS_H7_WIRE").unwrap());
        let port=fs::read_to_string(wire.join("port")).unwrap().parse::<u16>().unwrap();
        let ca=fs::read(wire.join("ca.pem")).unwrap();
        let use_peer=|host,trust,timeout_ms| ROUTE.with_borrow_mut(|slot|*slot=Some(Route{port,host,ca:if trust{Some(ca.clone())}else{None},timeout:Duration::from_millis(timeout_ms)}));
        let mode=|s:&str|{let tmp=wire.join("mode.new");fs::write(&tmp,s).unwrap();fs::rename(tmp,wire.join("mode")).unwrap();};
        let counts=||->Value{serde_json::from_slice(&fs::read(wire.join("counts.json")).unwrap()).unwrap()};
        let window=|| Window{start_day:"2026-11-06".into(),end_day:"2026-11-12".into(),last_completed_vendor_day:"2026-11-12".into()};
        let fixture:Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
        let signed=&fixture["signed"];
        let admission=RuntimeAdmission::engineering(signed["base_file"].as_str().unwrap().as_bytes(),&unhex(signed["public_key"].as_str().unwrap()).unwrap(),&"d".repeat(32),1794528000).unwrap();
        let scope=ptds_sqlite::HostStorageScope::connect_synthetic(&root).unwrap();
        let path=scope.target("spaces","wire").unwrap();
        let mut vault=TestVault::default();let ids=NativeIds;
        let mut service=ConnectService::create(scope.clone(),&path,admission.clone(),&mut vault,&mut Fixture,&ids,&Fixture).unwrap();
        service.authorize(&mut Fixture,&mut vault,&ids,&Fixture,&||false).unwrap();
        let ctx=service.flow.session.context().unwrap();
        let mut grant:SignedHealth7Grant=serde_json::from_str(signed["grant_file"].as_str().unwrap()).unwrap();
        grant.grant.space=ctx.space.clone();grant.grant.principal=ctx.principal.clone();grant.grant.branch=ctx.branch.clone();grant.grant.epoch=ctx.epoch.clone();
        let key=aws_lc_rs::signature::Ed25519KeyPair::from_seed_unchecked(&[37;32]).unwrap();
        grant.signature=hex(key.sign(&canonical::bytes(&canonical::value(&grant.grant).unwrap()).unwrap()).as_ref());
        service.health7_install(&canonical::bytes(&canonical::value(&grant).unwrap()).unwrap(),false,&mut Fixture,&ids,&Fixture).unwrap();
        for (host,trust) in [("localhost",false),("127.0.0.1",true)] {
            use_peer(host,trust,3000);mode("ok");
            assert_eq!(service.health7_direct(window(),false,&vault,&mut Fixture,&ids,&Fixture,&||false).unwrap_err().code,"DELIVERY_UNKNOWN");
            assert_eq!(counts()["requests"],0);assert_eq!(counts()["bearers"],0);
        }
        use_peer("localhost",true,3000);mode("ok");
        assert!(service.health7_direct(window(),false,&vault,&mut Fixture,&ids,&Fixture,&||false).is_ok());
        assert_eq!(counts()["requests"],2);assert_eq!(counts()["bearers"],2);
        mode("redirect");
        assert_eq!(service.health7_direct(window(),true,&vault,&mut Fixture,&ids,&Fixture,&||false).unwrap_err().code,"PROVIDER_HTTP_FAILED");
        assert_eq!(counts()["requests"],3);assert_eq!(counts()["target"],0);assert_eq!(counts()["target_bearers"],0);
        for (behavior,expected) in [("timeout","DELIVERY_UNKNOWN"),("cancel","CANCELLED"),("close","DELIVERY_UNKNOWN")] {
            use_peer("localhost",true,3000);mode("ok");
            service.health7_direct(window(),false,&vault,&mut Fixture,&ids,&Fixture,&||false).unwrap();
            use_peer("localhost",true,if behavior=="timeout"{160}else{3000});mode(behavior);
            let before=counts()["requests"].as_u64().unwrap();
            let cancel=||behavior=="cancel" && counts()["requests"].as_u64().unwrap()>before;
            assert_eq!(service.health7_direct(window(),true,&vault,&mut Fixture,&ids,&Fixture,&cancel).unwrap_err().code,expected);
            let receipt=service.health7_query(&Fixture).unwrap()["health7"]["results"]["save"].clone();
            assert_eq!(receipt["state"],if behavior=="cancel"{"CANCELLED"}else{"FAILED"});
            assert!(receipt["receipt"].is_null());assert_eq!(service.health7_window().unwrap_err().code,"CHECK_REQUIRED");
            // Wait for the peer's delayed write attempt; the original result cannot grant a new capability.
            if behavior!="close" {
                let deadline=Instant::now()+Duration::from_secs(3);
                while counts()["late"].as_u64().unwrap()<if behavior=="timeout"{1}else{2}{
                    assert!(Instant::now()<deadline);std::thread::sleep(Duration::from_millis(10));
                }
            }
            assert_eq!(counts()["requests"],before+1);
            assert_eq!(service.health7_query(&Fixture).unwrap()["health7"]["results"]["save"],receipt);
            assert_eq!(service.health7_window().unwrap_err().code,"CHECK_REQUIRED");
        }
        assert_eq!(counts()["target"],0);
        service.close().unwrap();ROUTE.with_borrow_mut(|r|*r=None);
    }
}

#[cfg(test)]
mod whoop_authorization_tests {
    use super::*;
    #[test]
    fn browser_grant_matches_registered_application_callback_and_permissions() {
        let base = "http://127.0.0.1:19682/oauth/WHOOP/authorize";
        let callback = "http://127.0.0.1:19681/callback/WHOOP";
        let challenge = "X".repeat(43);
        let expected = [("client_id","test-app"),("response_type","code"),("scope","offline read:cycles read:sleep"),
            ("redirect_uri",callback),("state","fictional-nonce"),("code_challenge_method","S256"),("code_challenge",challenge.as_str())];
        let check = |pairs: &[(&str,&str)]| {
            let mut url=reqwest::Url::parse(base).unwrap();
            url.query_pairs_mut().extend_pairs(pairs.iter().copied());
            whoop_authorization_parameters(&url,"test-app",callback)
        };
        check(&expected).unwrap();
        for (key,bad) in [("redirect_uri","http://127.0.0.1:19681/callback/OURA"),("client_id","another-app"),
            ("scope","offline read:sleep"),("scope","offline read:profile read:sleep read:cycles"),("scope","offline read:sleep read:cycles offline"),
            ("code_challenge_method","plain"),("code_challenge","short"),("state","")] {
            let pairs=expected.map(|(name,value)|(name,if name==key {bad} else {value}));
            assert_eq!(check(&pairs).unwrap_err().code,"WHOOP_AUTHORIZATION_PARAMETERS", "{key}");
        }
        let mut dup=expected.to_vec();dup.push(("client_id","test-app"));
        assert!(check(&dup).is_err());
    }
}
