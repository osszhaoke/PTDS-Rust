//! Eight Sleep's read-only public connector. All network targets are bound here.
use crate::{
    oura_browser::platform_open,
    oura_callback::{Callback, ExpectedIssuer},
    oura_credentials::Secret,
};
use oauth2::{CsrfToken, PkceCodeChallenge, url::Url};
use ptds_app::{Error, Result};
use reqwest::{
    Client, RequestBuilder,
    header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue},
};
use serde_json::{Value, json};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use zeroize::Zeroizing;

pub const ISSUER: &str = "https://auth-api.8slp.net";
pub const RESOURCE: &str = "https://public-api.8slp.net/mcp";
const SCOPES: &str = "read_sleep read_device";
const VERSION: &str = "2025-06-18";
#[cfg(test)]
mod local_login_tests;
pub mod personal;
#[derive(Clone, Copy)]
enum ClientIdentity {
    Packaged {
        id: Option<&'static str>,
        redirect_uri: Option<&'static str>,
    },
    #[cfg(feature = "garmin-exercise")]
    ExerciseRegistration,
}
const PRODUCT_ID: Option<&str> = option_env!("PTDS_EIGHT_SLEEP_PUBLIC_CLIENT_ID");
const REGISTERED_REDIRECT: Option<&str> = option_env!("PTDS_EIGHT_SLEEP_REDIRECT_URI");

fn setup_required() -> Error {
    Error::new("EIGHT_APP_SETUP_REQUIRED")
}

fn public_app<'a>(id: Option<&'a str>, redirect_uri: Option<&str>) -> Result<(&'a str, u16)> {
    let id = id
        .filter(|v| !v.is_empty() && v.len() <= 2048 && v.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or_else(setup_required)?;
    if id.contains("://") {
        let url = Url::parse(id).map_err(|_| setup_required())?;
        if url.scheme() != "https"
            || !url.has_host()
            || matches!(url.path(), "" | "/")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || url.query().is_some()
        {
            return Err(setup_required());
        }
    }
    let registered = redirect_uri.ok_or_else(setup_required)?;
    let port = registered.strip_prefix("http://127.0.0.1:")
        .and_then(|rest| rest.strip_suffix(crate::oura_callback::EIGHT_SLEEP_PATH))
        .and_then(|digits| digits.parse::<u16>().ok())
        .filter(|&port| port >= 1024)
        .ok_or_else(setup_required)?;
    if registered != format!("http://127.0.0.1:{port}{}", crate::oura_callback::EIGHT_SLEEP_PATH) {
        return Err(setup_required());
    }
    Ok((id, port))
}

pub fn product_login_ready() -> bool {
    public_app(PRODUCT_ID, REGISTERED_REDIRECT).is_ok()
}
/// The two recorded PTDS Connect DCR attempts used loopback ports 51398
/// and 19869. Their rejection applies to those requests; a separately issued
/// client may still use a verified callback. Configuration alone permits a
/// login attempt and does not prove acceptance by the issuer.
pub fn product_identity_status() -> &'static str {
    if product_login_ready() { "CONFIGURED_UNVERIFIED" }
    else if PRODUCT_ID.is_none() && REGISTERED_REDIRECT.is_none() { "UNCONFIGURED" }
    else { "INVALID_CONFIGURATION" }
}

pub struct ClientSession {
    http: Client,
    runtime: tokio::runtime::Runtime,
    issuer: &'static str,
    resource: &'static str,
    identity: ClientIdentity,
}
pub struct Grant {
    pub client_id: String,
    pub bearer: Secret,
    pub refresh: Option<Secret>,
}
pub struct Reader<'a> {
    client: &'a ClientSession,
    bearer: &'a Secret,
    session: Option<HeaderValue>,
    protocol: String,
}
fn schema() -> Error {
    Error::new("EIGHT_SCHEMA")
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 8192 && !s.chars().any(char::is_control))
        .ok_or_else(schema)
}
fn exact_scopes(s: &str) -> bool {
    let mut v = s.split_ascii_whitespace().collect::<Vec<_>>();
    v.sort_unstable();
    v == ["read_device", "read_sleep"]
}
fn string(s: &Secret) -> Result<&str> {
    std::str::from_utf8(&s.0).map_err(|_| schema())
}
fn sse_frame(bytes: &[u8]) -> Option<(usize, usize)> {
    let a = bytes.windows(2).position(|w| w == b"\n\n").map(|p| (p, 2));
    let b = bytes
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|p| (p, 4));
    a.into_iter().chain(b).min()
}
impl ClientSession {
    pub fn official() -> Result<Self> {
        Self::new(ISSUER, RESOURCE, ClientIdentity::Packaged { id: PRODUCT_ID, redirect_uri: REGISTERED_REDIRECT })
    }
    #[cfg(feature = "garmin-exercise")]
    pub fn exercise() -> Result<Self> {
        Self::new(
            "http://127.0.0.1:19868",
            "http://127.0.0.1:19868/mcp",
            ClientIdentity::ExerciseRegistration,
        )
    }
    fn new(issuer: &'static str, resource: &'static str, identity: ClientIdentity) -> Result<Self> {
        Ok(Self {
            issuer,
            resource,
            identity,
            http: Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .timeout(Duration::from_secs(22))
                .build()
                .map_err(|_| Error::new("HTTP_CONFIGURATION"))?,
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| Error::new("HTTP_RUNTIME"))?,
        })
    }
    fn request(
        &self,
        req: RequestBuilder,
        limit: usize,
        event_id: Option<u32>,
        cancel: &AtomicBool,
    ) -> Result<(HeaderMap, Zeroizing<Vec<u8>>)> {
        self.runtime.block_on(async {
            let work=async {
                let mut res=req.send().await.map_err(|_|Error::new("EIGHT_NETWORK"))?;
                match res.status().as_u16(){200..=204=>(),401=>return Err(Error::new("REAUTH_REQUIRED")),403=>return Err(Error::new("PROVIDER_ACCESS_DENIED")),
                    429=>return Err(Error::new("PROVIDER_RATE_LIMITED")),_=>return Err(Error::new("EIGHT_SERVICE"))}
                let headers=res.headers().clone();let mut body=Zeroizing::new(Vec::new());
                let stream=headers.get(CONTENT_TYPE).and_then(|v|v.to_str().ok()).is_some_and(|v|v.starts_with("text/event-stream"));
                let mut event_start=0;

                while let Some(chunk)=res.chunk().await.map_err(|_|Error::new("EIGHT_NETWORK"))?{
                    if body.len()+chunk.len()>limit{return Err(Error::new("RESPONSE_LIMIT"));} body.extend_from_slice(&chunk);
                    if let Some(expected)=event_id.filter(|_|stream){
                        while let Some((len,delimiter))=sse_frame(&body[event_start..]){
                            let frame=&body[event_start..event_start+len];
                            event_start+=len+delimiter;
                            let lines=std::str::from_utf8(frame).map_err(|_|schema())?.lines();
                            let data=lines.filter_map(|line|line.strip_prefix("data:")).collect::<Vec<_>>().join("\n");
                            if serde_json::from_str::<Value>(&data).ok().is_some_and(|v|v["jsonrpc"]=="2.0"&&v["id"]==expected){
                                return Ok((headers,body));
                            }
                        }
                    }
                }
                Ok((headers,body))
            };
            tokio::pin!(work);
            loop{if cancel.load(Ordering::Acquire){return Err(Error::new("CANCELLED"));}
                tokio::select!{r=&mut work=>return r,_=tokio::time::sleep(Duration::from_millis(40))=>()}}
        })
    }
    #[cfg(feature = "garmin-exercise")]
    fn post_json(&self, url: String, body: &Value, cancel: &AtomicBool) -> Result<Value> {
        let req = self
            .http
            .post(url)
            .header(CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(body).map_err(|_| schema())?);
        serde_json::from_slice(&self.request(req, 16384, None, cancel)?.1).map_err(|_| schema())
    }
    fn token(
        &self,
        client_id: String,
        pairs: &[(&str, &str)],
        cancel: &AtomicBool,
    ) -> Result<Grant> {
        let mut form = oauth2::url::form_urlencoded::Serializer::new(String::new());
        form.extend_pairs(pairs.iter().copied())
            .append_pair("client_id", &client_id)
            .append_pair("resource", self.resource);
        let req = self
            .http
            .post(format!("{}/v1/tokens", self.issuer))
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(form.finish());
        let mut v: Value = serde_json::from_slice(&self.request(req, 32768, None, cancel)?.1)
            .map_err(|_| schema())?;
        if !field(&v, "token_type")?.eq_ignore_ascii_case("bearer")
            || v.get("scope")
                .is_some_and(|s| !s.as_str().is_some_and(exact_scopes))
        {
            return Err(Error::new("EIGHT_SCOPE"));
        }
        let secret = |x: &mut Value| -> Result<Secret> {
            match x.take() {
                Value::String(s) => Secret::new(s.into_bytes()),
                _ => Err(schema()),
            }
        };
        let bearer = secret(&mut v["access_token"])?;
        let refresh = if v["refresh_token"].is_null() {
            None
        } else {
            Some(secret(&mut v["refresh_token"])?)
        };
        Ok(Grant {
            client_id,
            bearer,
            refresh,
        })
    }
    pub fn authorize(
        &self,
        cancel: &AtomicBool,
        open: impl FnOnce(&str) -> Result<()>,
    ) -> Result<Grant> {
        self.authorize_staged(cancel,open,|_|{})
    }
    fn authorize_staged(&self,cancel:&AtomicBool,open:impl FnOnce(&str)->Result<()>,stage:impl Fn(u8))->Result<Grant>{
        stage(1);
        let (cb, id) = match self.identity {
            ClientIdentity::Packaged { id, redirect_uri } => {
                let (id, port) = public_app(id, redirect_uri)?;
                let cb = Callback::bind_provider(port, "EIGHT_SLEEP")?;
                if Some(cb.redirect().as_str()) != redirect_uri {
                    return Err(setup_required());
                }
                stage(2);
                (cb, id.to_owned())
            }
            #[cfg(feature = "garmin-exercise")]
            ClientIdentity::ExerciseRegistration => {
                let cb = Callback::bind_provider(0, "EIGHT_SLEEP")?;
                stage(2);
                let redirect = cb.redirect();
                let registration = self.post_json(format!("{}/v1/oauth/register", self.issuer), &json!({
                    "client_name":"PTDS Connect","application_type":"native","token_endpoint_auth_method":"none",
                    "redirect_uris":[redirect],"grant_types":["authorization_code","refresh_token"],"response_types":["code"],"scope":SCOPES
                }), cancel).map_err(|e| match e.code {
                    "EIGHT_SCHEMA" | "EIGHT_SERVICE" | "REAUTH_REQUIRED" | "PROVIDER_ACCESS_DENIED" => Error::new("EIGHT_REGISTRATION"),
                    _ => e,
                })?;
                let id = field(&registration, "client_id").map_err(|_| Error::new("EIGHT_REGISTRATION"))?;
                if registration.get("token_endpoint_auth_method").is_some_and(|v| v != "none")
                    || registration.get("redirect_uris").is_some_and(|v| v != &json!([redirect])) {
                    return Err(Error::new("EIGHT_REGISTRATION"));
                }
                (cb, id.to_owned())
            }
        };
        let cb = cb.with_issuer(Some(ExpectedIssuer {
                identifier: self.issuer,
                advertised: true,
            }))
            .with_whoop_scopes(&["read_sleep", "read_device"]);
        let redirect = cb.redirect();
        let state = CsrfToken::new_random();
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let mut url =
            Url::parse(&format!("{}/v1/ui/authorize", self.issuer)).map_err(|_| schema())?;
        url.query_pairs_mut().extend_pairs([
            ("client_id", id.as_str()),
            ("response_type", "code"),
            ("redirect_uri", &redirect),
            ("scope", SCOPES),
            ("resource", self.resource),
            ("state", state.secret()),
            ("code_challenge_method", "S256"),
            ("code_challenge", challenge.as_str()),
        ]);
        if cancel.load(Ordering::Acquire) {
            return Err(Error::new("CANCELLED"));
        }
        stage(3);open(url.as_str())?;stage(4);
        let code = cb.receive_oauth(
            Duration::from_secs(180),
            &|| cancel.load(Ordering::Acquire),
            state.secret().as_bytes(),
        )?;
        stage(5);
        let token=self.token(
            id,
            &[
                ("grant_type", "authorization_code"),
                ("redirect_uri", &redirect),
                ("code", string(&code.code)?),
                ("code_verifier", verifier.secret()),
            ],
            cancel,
        )?;stage(6);Ok(token)
    }
    pub fn connect_with_stage(&self,cancel:&AtomicBool,stage:impl Fn(u8))->Result<Grant>{
        self.authorize_staged(cancel,platform_open,stage)
    }
    pub fn connect(&self, cancel: &AtomicBool) -> Result<Grant> {
        self.authorize(cancel, platform_open)
    }
    fn check_grant_client(&self, grant_client: &str) -> Result<()> {
        match self.identity {
            ClientIdentity::Packaged { id, redirect_uri } => {
                let (registered_id, _) = public_app(id, redirect_uri)?;
                if registered_id != grant_client {
                    return Err(Error::new("EIGHT_APP_ID_CHANGED"));
                }
                Ok(())
            }
            #[cfg(feature = "garmin-exercise")]
            ClientIdentity::ExerciseRegistration => Ok(()),
        }
    }
    pub fn renew(&self, id: &str, refresh: &Secret, cancel: &AtomicBool) -> Result<Grant> {
        self.check_grant_client(id)?;
        self.token(
            id.to_owned(),
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", string(refresh)?),
            ],
            cancel,
        )
    }
    pub fn reader<'a>(&'a self, grant: &'a Grant, cancel: &AtomicBool) -> Result<Reader<'a>> {
        self.check_grant_client(&grant.client_id)?;
        let mut r = Reader {
            client: self,
            bearer: &grant.bearer,
            session: None,
            protocol: VERSION.into(),
        };
        let version = option_env!("PTDS_DESKTOP_BUILD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
        let (headers,v)=r.rpc(Some(1),"initialize",json!({"protocolVersion":VERSION,"capabilities":{},"clientInfo":{"name":"PTDS Connect","version":version}}),cancel)?;
        r.protocol = field(&v, "protocolVersion")?.to_owned();
        if !matches!(
            r.protocol.as_str(),
            "2025-03-26" | "2025-06-18" | "2025-11-25"
        ) {
            return Err(schema());
        }
        r.session = headers.get("mcp-session-id").cloned();
        r.rpc(None, "notifications/initialized", json!({}), cancel)?;
        Ok(r)
    }
}
impl Reader<'_> {
    fn rpc(
        &self,
        id: Option<u32>,
        method: &str,
        params: Value,
        cancel: &AtomicBool,
    ) -> Result<(HeaderMap, Value)> {
        let mut msg = json!({"jsonrpc":"2.0","method":method,"params":params});
        if let Some(i) = id {
            msg["id"] = json!(i);
        }
        let mut req = self
            .client
            .http
            .post(self.client.resource)
            .header(ACCEPT, "application/json, text/event-stream")
            .header(CONTENT_TYPE, "application/json")
            .header("MCP-Protocol-Version", &self.protocol)
            .bearer_auth(string(self.bearer)?)
            .body(serde_json::to_vec(&msg).map_err(|_| schema())?);
        if let Some(s) = &self.session {
            req = req.header("Mcp-Session-Id", s);
        }
        let (headers, body) = self.client.request(req, 4 * 1024 * 1024, id, cancel)?;
        if id.is_none() {
            return Ok((headers, Value::Null));
        }
        let mut v = if headers
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/event-stream"))
        {
            let text = std::str::from_utf8(&body)
                .map_err(|_| schema())?
                .replace("\r\n", "\n");
            text.split("\n\n")
                .filter_map(|event| {
                    let data = event
                        .lines()
                        .filter_map(|line| line.strip_prefix("data:"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    serde_json::from_str::<Value>(&data)
                        .ok()
                        .filter(|v| v.get("id") == Some(&json!(id)))
                })
                .next()
                .ok_or_else(schema)?
        } else {
            serde_json::from_slice(&body).map_err(|_| schema())?
        };
        if v["jsonrpc"] != "2.0"
            || v["id"] != json!(id)
            || !v.get("result").is_some_and(Value::is_object)
            || v.get("error").is_some()
        {
            return Err(Error::new("EIGHT_TOOL_RESULT"));
        }
        Ok((headers, v["result"].take()))
    }
    pub fn tools(&self, cancel: &AtomicBool) -> Result<Value> {
        let (_, v) = self.rpc(Some(2), "tools/list", json!({}), cancel)?;
        Ok(v)
    }
    pub fn read(&self, name: &str, args: Value, cancel: &AtomicBool) -> Result<Value> {
        if !matches!(
            name,
            "get_device_status"
                | "get_temperature_settings"
                | "get_sleep_days"
                | "get_sleep_sessions"
        ) || !args.is_object()
        {
            return Err(Error::new("EIGHT_TOOL_SCOPE"));
        }
        let (_, mut v) = self.rpc(
            Some(3),
            "tools/call",
            json!({"name":name,"arguments":args}),
            cancel,
        )?;
        if v["isError"] == true {
            return Err(Error::new("EIGHT_TOOL_RESULT"));
        }
        if v["structuredContent"].is_object() {
            return Ok(v["structuredContent"].take());
        }
        let rows = v["content"]
            .as_array()
            .filter(|rows| rows.len() == 1)
            .ok_or_else(schema)?;
        if rows[0]["type"] != "text" {
            return Err(schema());
        }
        serde_json::from_str(rows[0]["text"].as_str().ok_or_else(schema)?).map_err(|_| schema())
    }
}
