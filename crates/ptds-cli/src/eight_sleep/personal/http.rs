//! Fixed read-only operations. Distribution settings identify this software;
//! account credentials and session tokens are held by the current node.
use super::*;
use oauth2::url::Url;
use reqwest::{
    Client, RequestBuilder,
    header::{ACCEPT, CONTENT_TYPE, RETRY_AFTER, USER_AGENT},
};
use serde_json::Value;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use zeroize::Zeroizing;

pub const FIXTURE_VERSION: &str = "eight-personal-loopback/1";
#[derive(Clone)]
pub struct Profile {
    pub version: String,
    client_id: String,
    installation_auth: bool,
    local_source: Option<String>,
    application_key: Option<std::sync::Arc<Secret>>,
    auth: Url,
    data: Url,
}

impl Profile {
    pub(super) fn local(source: String, revision: String, client_id: String, key: Option<Secret>) -> Self {
        Self {
            version: revision, client_id, installation_auth: key.is_some(),
            application_key: key.map(std::sync::Arc::new), local_source: Some(source),
            auth: Url::parse("https://auth-api.8slp.net/").unwrap(),
            data: Url::parse("https://client-api.8slp.net/").unwrap(),
        }
    }

    pub fn node_source(&self) -> Option<&str> { self.local_source.as_deref() }

    pub fn descriptor(&self) -> Self {
        let mut result = self.clone();
        result.application_key = None;
        result
    }

    pub fn identity(&self) -> Result<String> {
        let origins = if self.local_source.is_none() && self.version == FIXTURE_VERSION {
            "isolated-loopback".to_owned()
        } else {
            format!("{} {}", self.auth, self.data)
        };
        let binding=if let Some(origin) = &self.local_source {
            json!([ROUTE,"NODE_CLIENT_1",origin,&self.version,&self.client_id,origins,self.installation_auth])
        } else if self.installation_auth {
            json!([ROUTE,&self.version,&self.client_id,origins,"PTDS_INSTALLATION_CLIENT"])
        }else{json!([ROUTE,&self.version,&self.client_id,origins])};
        canonical::digest("input/1",&binding)
    }

    pub fn product() -> Result<Option<Self>> {
        let doc: Value = serde_json::from_str(include_str!(
            "../../../../../resources/connect/eight-personal-profile.json"
        ))
        .map_err(|_| Error::new("EIGHT_PROFILE_INVALID"))?;
        if doc["format"] != "PTDS_EIGHT_ACCOUNT_PROFILE_1" {
            return Err(Error::new("EIGHT_PROFILE_INVALID"));
        }
        if doc.get("profile") == Some(&Value::Null) {
            return Ok(None);
        }
        // The signed application identifies its own profile; a confidential installation
        // key, if provisioned, remains in the selected node's Vault.
        let p = &doc["profile"];
        let read = |k: &str| {
            p[k].as_str()
                .filter(|s| {
                    !s.is_empty() && s.len() <= 256 && s.bytes().all(|b| b.is_ascii_graphic())
                })
                .ok_or_else(|| Error::new("EIGHT_PROFILE_INVALID"))
        };
        if p["application"] != "PTDS"
            || !matches!(p["auth_method"].as_str(),Some("none"|"installation_vault"))
            || p["grant"] != "password"
            || p.as_object().is_none_or(|fields| fields.len() != 6)
            || read("basis_sha256")?.len() != 64
            || !read("basis_sha256")?.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(Error::new("EIGHT_PROFILE_INVALID"));
        }
        Ok(Some(Self {
            client_id: read("client_id")?.into(),
            local_source: None,
            installation_auth:p["auth_method"]=="installation_vault",
            application_key:None,
            version: read("revision")?.into(),
            auth: Url::parse("https://auth-api.8slp.net/").unwrap(),
            data: Url::parse("https://client-api.8slp.net/").unwrap(),
        }))
    }
    pub fn bind_installation(&mut self,vault:&dyn crate::oura_credentials::Vault,space:&str,principal:&str)->Result<()> {
        if !self.installation_auth {return Ok(())}
        if self.local_source.is_some() {
            return self.application_key.as_ref().map(|_| ()).ok_or_else(|| Error::new("EIGHT_INSTALLATION_CREDENTIAL_REQUIRED"));
        }
        let slot=canonical::digest("input/1",&json!(["PTDS-EIGHT-OWN-INSTALLATION-KEY/1",space,principal,self.identity()?]))?;
        let key=vault.load(&slot).map_err(|err|if err.code=="CREDENTIAL_MISSING"{Error::new("EIGHT_INSTALLATION_CREDENTIAL_REQUIRED")}else{err})?;
        let valid=!key.0.is_empty() && key.0.len()<=4096 && std::str::from_utf8(&key.0).is_ok_and(|s|s.bytes().all(|b|b.is_ascii_graphic()));
        if !valid{return Err(Error::new("EIGHT_PROFILE_INVALID"))}
        self.application_key=Some(std::sync::Arc::new(key));
        Ok(())
    }
    #[cfg(any(test, feature = "garmin-exercise"))]
    pub fn fixture(port: u16) -> Self {
        let origin = Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
        Self {
            version: FIXTURE_VERSION.into(),
            client_id: "ptds-local-fixture".into(),
            installation_auth:false,application_key:None,local_source:None,
            auth: origin.clone(),
            data: origin,
        }
    }
}

pub fn unix_time() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct AuthFields {
    pub user_id_present: bool,
    pub user_id_valid: bool,
    pub access_token_present: bool,
    pub access_token_valid: bool,
    pub alternate_token_present: bool,
    pub refresh_token_present: bool,
}
impl AuthFields {
    fn inspect(reply: &Value) -> Self {
        let nonempty = |v: Option<&Value>| v.and_then(Value::as_str).is_some_and(|s| !s.is_empty());
        Self {
            user_id_present: reply.get("userId").is_some(),
            user_id_valid: ptds_app::eight_sleep::compat::subject_id(&reply["userId"]).is_ok(),
            access_token_present: reply.get("access_token").is_some(),
            access_token_valid: reply["access_token"].as_str().is_some_and(|s| !s.is_empty() && s.len() <= 8192 && s.bytes().all(|b| b.is_ascii_graphic())),
            alternate_token_present: nonempty(reply.get("token")) || nonempty(reply.pointer("/session/token")),
            refresh_token_present: nonempty(reply.get("refresh_token")),
        }
    }
}

pub struct ClientAccount {
    pub profile: Profile,
    http: Client,
    rt: tokio::runtime::Runtime,
    login: Secret,
    last_auth_http: std::sync::atomic::AtomicU16,
    auth_fields: std::sync::Mutex<Option<AuthFields>>,
}
impl ClientAccount {
    pub fn new(profile: Profile, login: Secret) -> Result<Self> {
        let http = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(6))
            .timeout(Duration::from_secs(18))
            .build()
            .map_err(|_| Error::new("HTTP_CONFIGURATION"))?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| Error::new("HTTP_RUNTIME"))?;
        Ok(Self {
            profile,
            http,
            rt,
            login,
            last_auth_http: std::sync::atomic::AtomicU16::new(0),
            auth_fields: std::sync::Mutex::new(None),
        })
    }
    pub fn last_auth_http(&self) -> Option<u16> {
        let code = self.last_auth_http.load(Ordering::Acquire);
        (code != 0).then_some(code)
    }
    pub fn auth_fields(&self) -> Option<AuthFields> {
        self.auth_fields.lock().ok().and_then(|value| *value)
    }
    pub fn discard_password(&mut self) -> Result<()> {
        self.login = Secret::new(b"[]".to_vec())?;
        self.profile.application_key=None;
        Ok(())
    }
    pub fn credentials(&self) -> &Secret {
        &self.login
    }
    pub fn request<'a>(
        &'a self,
        user: &'a str,
        device: Option<&'a str>,
        window: Option<(&'a str, &'a str, &'a str)>,
        cancel: &'a AtomicBool,
    ) -> Request<'a> {
        Request {
            client: self,
            user,
            device,
            window,
            cancel,
            complete_trends: AtomicBool::new(false),
        }
    }
    fn reply(
        &self,
        request: RequestBuilder,
        stage: Stage,
        cancel: &AtomicBool,
        complete_trends: Option<&AtomicBool>,
    ) -> std::result::Result<Value, Diagnostic> {
        if cancel.load(Ordering::Acquire) {
            return Err(Diagnostic::new(stage, "EIGHT_REVOKED"));
        }
        self.rt.block_on(async {
            let read=async{
                let mut response=request.send().await.map_err(|_|Diagnostic::missing_response(stage))?;
                let status=response.status().as_u16();
                // Retain rows from partial responses; only a complete representation
                // of this initial request may attest to an empty calendar day.
                if let Some(complete) = complete_trends {
                    complete.store(status == 200
                        && !response.headers().contains_key(reqwest::header::CONTENT_RANGE)
                        && !response.headers().contains_key(reqwest::header::LINK), Ordering::Release);
                }
                if stage.auth() { self.last_auth_http.store(status, Ordering::Release); }
                let retry_after=response.headers().get(RETRY_AFTER).and_then(|v|v.to_str().ok()).filter(|v|v.len()<=128).map(str::to_owned);
                let ok=(200..300).contains(&status);
                let limit=if !ok {8192} else if stage==Stage::Trends {8*1024*1024} else {128*1024};
                let mut bytes=Zeroizing::new(Vec::new());
                while let Some(block)=response.chunk().await.map_err(|_|Diagnostic::missing_response(stage))?{
                    if bytes.len().saturating_add(block.len())>limit {
                        if ok{return Err(Diagnostic::bad_response(stage));}
                        break;
                    }
                    bytes.extend_from_slice(&block);
                }
                let body=serde_json::from_slice(&bytes).ok();
                if !ok{return Err(Diagnostic::from_reply(&Reply{status,json:body,retry_after},stage,unix_time()));}
                body.ok_or_else(||Diagnostic::bad_response(stage))
            };
            tokio::select!{ result=read=>result, _=async{
                while !cancel.load(Ordering::Acquire){tokio::time::sleep(Duration::from_millis(50)).await;}
            }=>Err(Diagnostic::new(stage,"EIGHT_REVOKED"))}
        })
    }
}

pub struct Request<'a> {
    client: &'a ClientAccount,
    user: &'a str,
    device: Option<&'a str>,
    window: Option<(&'a str, &'a str, &'a str)>,
    cancel: &'a AtomicBool,
    complete_trends: AtomicBool,
}
impl Request<'_> {
    pub fn complete_trends_response(&self) -> bool {
        self.complete_trends.load(Ordering::Acquire)
    }
}
fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
        && s != "."
        && s != ".."
}
pub fn identifier(v: &Value) -> Result<String> {
    let s = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) if n.is_u64() => n.to_string(),
        _ => return Err(Error::new("EIGHT_SCHEMA")),
    };
    if !valid_id(&s) {
        return Err(Error::new("EIGHT_SCHEMA"));
    }
    Ok(s)
}
impl ReadTransport for Request<'_> {
    fn password(&self, stage: Stage) -> std::result::Result<AccountToken, Diagnostic> {
        if !stage.auth() {
            return Err(Diagnostic::new(stage, "EIGHT_WRONG_OPERATION"));
        }
        let c = self.client;
        let credentials: Vec<String> = serde_json::from_slice(&c.login.0)
            .map_err(|_| Diagnostic::new(stage, "EIGHT_LOCAL_INPUT"))?;
        let credentials = Zeroizing::new(credentials);
        if credentials.len() != 2 || credentials.iter().any(|s| s.is_empty() || s.len() > 4096) {
            return Err(Diagnostic::new(stage, "EIGHT_LOCAL_INPUT"));
        }
        #[derive(Serialize)]
        struct Body<'a> {
            grant_type: &'static str,
            client_id: &'a str,
            #[serde(skip_serializing_if="Option::is_none")]
            client_secret: Option<&'a str>,
            username: &'a str,
            password: &'a str,
        }
        let app_key=c.profile.application_key.as_ref().and_then(|v|std::str::from_utf8(&v.0).ok());
        if c.profile.installation_auth && app_key.is_none(){return Err(Diagnostic::new(stage,"EIGHT_INSTALLATION_CREDENTIAL_REQUIRED"))}
        let data = serde_json::to_vec(&Body {
            grant_type: "password",client_secret:app_key,
            client_id: &c.profile.client_id,
            username: &credentials[0],
            password: &credentials[1],
        })
        .map_err(|_| Diagnostic::bad_response(stage))?;
        let req = c
            .http
            .post(c.profile.auth.join("v1/tokens").unwrap())
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json")
            .header(USER_AGENT, "PTDS/0.2.72 (Eight Sleep local compatibility)")
            .body(data);
        let mut result = c.reply(req, stage, self.cancel, None)?;
        let fields = AuthFields::inspect(&result);
        *c.auth_fields.lock().map_err(|_| Diagnostic::bad_response(stage))? = Some(fields);
        if !fields.user_id_valid || !fields.access_token_valid {
            let mut diag = Diagnostic::new(stage, "EIGHT_AUTH_RESPONSE_SCHEMA");
            diag.status = c.last_auth_http();
            return Err(diag);
        }
        let subject = ptds_app::eight_sleep::compat::subject_id(&result["userId"])
            .map_err(|_| Diagnostic::bad_response(stage))?;
        let token = match result["access_token"].take() {
            Value::String(s) if s.len() <= 8192 && s.bytes().all(|b| b.is_ascii_graphic()) => {
                Secret::new(s.into_bytes()).map_err(|_| Diagnostic::bad_response(stage))?
            }
            _ => return Err(Diagnostic::bad_response(stage)),
        };
        Ok(AccountToken { subject, token })
    }
    fn resource(&self, stage: Stage, secret: &Secret) -> std::result::Result<Value, Diagnostic> {
        let c = self.client;
        let path = match stage {
            Stage::Account => "v1/users/me".into(),
            Stage::Device | Stage::DeviceDiscovery => format!(
                "v1/devices/{}",
                self.device
                    .filter(|s| valid_id(s))
                    .ok_or_else(|| Diagnostic::new(stage, "EIGHT_DEVICE_UNCONFIRMED"))?
            ),
            Stage::Trends if valid_id(self.user) => format!("v1/users/{}/trends", self.user),
            _ => return Err(Diagnostic::new(stage, "EIGHT_WRONG_OPERATION")),
        };
        let mut u = c
            .profile
            .data
            .join(&path)
            .map_err(|_| Diagnostic::bad_response(stage))?;
        if stage == Stage::Trends {
            let (start, end, tz) = self.window.ok_or_else(|| Diagnostic::bad_response(stage))?;
            let (a, b) = (
                ptds_app::provider_api::date(start),
                ptds_app::provider_api::date(end),
            );
            if !a
                .ok()
                .zip(b.ok())
                .is_some_and(|(a, b)| (0..=6).contains(&(b - a).whole_days()))
                || tz.is_empty()
                || tz.len() > 96
            {
                return Err(Diagnostic::bad_response(stage));
            }
            u.query_pairs_mut().extend_pairs([
                ("from", start),
                ("to", end),
                ("tz", tz),
                ("include-main", "false"),
                ("include-all-sessions", "true"),
                ("model-version", "v2"),
            ]);
        }
        if stage == Stage::DeviceDiscovery {
            u.query_pairs_mut().append_pair("filter","leftUserId,rightUserId");
        } else if stage == Stage::Device {
            u.query_pairs_mut().append_pair("filter","leftUserId,rightUserId,leftHeatingLevel,rightHeatingLevel,leftTargetHeatingLevel,rightTargetHeatingLevel");
        }
        let bearer = std::str::from_utf8(&secret.0).map_err(|_| Diagnostic::bad_response(stage))?;
        c.reply(c.http.get(u).bearer_auth(bearer), stage, self.cancel,
            (stage == Stage::Trends).then_some(&self.complete_trends))
    }
}
#[cfg(all(test,feature="garmin-exercise"))]
mod installation_profile_tests {
    use super::*;
    use crate::oura_credentials::Vault;
    struct LocalKey{slot:String}
    impl Vault for LocalKey {
        fn load(&self,k:&str)->Result<Secret>{
            if k!=self.slot{return Err(Error::new("CREDENTIAL_MISSING"))}
            Secret::new(b"synthetic-installation-only".to_vec())
        }
        fn save(&mut self,_:&str,_:&Secret)->Result<()>{unreachable!()}
        fn erase(&mut self,_:&str)->Result<()>{unreachable!()}
    }
    #[test]
    fn installation_credential_requires_own_node_and_posts_once() {
        let server=fixture::Server::installation_key().unwrap();
        let mut profile=server.profile.clone();
        profile.installation_auth=true;
        let mut key=LocalKey{slot:String::new()};
        assert_eq!(profile.bind_installation(&key,"node A","owner").unwrap_err().code,"EIGHT_INSTALLATION_CREDENTIAL_REQUIRED");
        key.slot=canonical::digest("input/1",&json!(["PTDS-EIGHT-OWN-INSTALLATION-KEY/1","node A","owner",profile.identity().unwrap()])).unwrap();
        assert_eq!(profile.bind_installation(&key,"node B","owner").unwrap_err().code,"EIGHT_INSTALLATION_CREDENTIAL_REQUIRED");
        assert_eq!(server.counts(),[0,0]);
        profile.bind_installation(&key,"node A","owner").unwrap();
        let account=ClientAccount::new(profile,fixture::login().unwrap()).unwrap();
        let cancel=AtomicBool::new(false);let request=account.request("",None,None,&cancel);
        let attempt=LoginAttempt::default();
        assert!(attempt.submit(&request).is_ok());
        assert!(attempt.submit(&request).is_err());
        assert_eq!(server.counts(),[1,0]);
    }
}

#[cfg(test)]
mod local_response_contract_tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicBool;

    fn respond_once(response: &'static str) -> (Result<AccountToken>, u16, AuthFields) {
        let listener=TcpListener::bind(("127.0.0.1",0)).unwrap();
        let url=Url::parse(&format!("http://{}/",listener.local_addr().unwrap())).unwrap();
        let server=std::thread::spawn(move || {
            let (mut stream,_) = listener.accept().unwrap();
            let mut input=BufReader::new(&stream);
            let mut headers=String::new();
            loop {
                let mut line=String::new(); assert!(input.read_line(&mut line).unwrap()>0);
                if line=="\r\n" {break;} headers.push_str(&line.to_ascii_lowercase());
            }
            assert!(headers.starts_with("post /v1/tokens http/1.1\r\n"));
            assert!(headers.contains("accept: application/json\r\n") && headers.contains("content-type: application/json\r\n"));
            assert!(headers.contains("user-agent: ptds/0.2.72"));
            let length:usize=headers.lines().find_map(|l|l.strip_prefix("content-length: ")).unwrap().parse().unwrap();
            let mut bytes=vec![0;length];input.read_exact(&mut bytes).unwrap();
            let body:Value=serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body,json!({"grant_type":"password","client_id":"local-test","client_secret":"test-key","username":"fixture@example.invalid","password":"fake"}));
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",response.len(),response).unwrap();
        });
        let mut profile=Profile::local("synthetic".into(),"v1".into(),"local-test".into(),Some(Secret::new(b"test-key".to_vec()).unwrap()));
        profile.auth=url;
        let client=ClientAccount::new(profile,Secret::new(br#"["fixture@example.invalid","fake"]"#.to_vec()).unwrap()).unwrap();
        let cancel=AtomicBool::new(false);
        let attempt=LoginAttempt::default();
        let req=client.request("",None,None,&cancel);
        let result=attempt.submit(&req).map_err(|e|{assert_eq!(e.status,Some(200)); Error::new(e.reason)});
        assert!(attempt.submit(&req).is_err());
        server.join().unwrap();
        (result,client.last_auth_http().unwrap(),client.auth_fields().unwrap())
    }
    #[test]
    fn valid_200_has_redacted_shape_and_no_discovery() {
        let (result,status,f)=respond_once(r#"{"access_token":"test-token","userId":"synthetic-account","refresh_token":"test-refresh"}"#);
        assert_eq!(status,200);assert!(result.is_ok());
        assert!(f.user_id_valid && f.access_token_valid && f.refresh_token_present);
        let fields=serde_json::to_string(&f).unwrap();
        assert!(!fields.contains("test-token") && !fields.contains("synthetic-account") && !fields.contains("test-refresh"));
    }
    #[test]
    fn token_shape_without_subject_is_a_received_but_unusable_200() {
        let (res,_,f)=respond_once(r#"{"access_token":"test-token"}"#);
        assert_eq!(res.err().unwrap().code,"EIGHT_AUTH_RESPONSE_SCHEMA");
        assert!(f.access_token_valid && !f.user_id_present);
    }
    #[test]
    fn legacy_or_nested_tokens_do_not_manufacture_a_session() {
        let (res,_,f)=respond_once(r#"{"session":{"token":"test-token"},"userId":"me"}"#);
        assert!(res.is_err() && f.alternate_token_present && !f.access_token_present);
        let (res,_,f)=respond_once(r#"{"token":"other","access_token":"","userId":null}"#);
        assert!(res.is_err() && f.user_id_present && !f.user_id_valid && f.access_token_present && !f.access_token_valid);
    }
}
