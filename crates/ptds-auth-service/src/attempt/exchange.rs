//! Owned HTTP work carries one durable attempt. Waiting for the vendor never borrows Service.
use super::*;

pub(crate) enum Prepared {
    Immediate(Value),
    Vendor(TokenWork),
}

pub(crate) struct TokenWork {
    id: String,
    provider: String,
    request: reqwest::RequestBuilder,
}
pub(crate) struct TokenReply {
    id: String,
    provider: String,
    bytes: Result<Zeroizing<Vec<u8>>>,
}
impl TokenWork {
    pub(crate) async fn receive(self) -> TokenReply {
        let bytes = async {
            let mut response = self.request.send().await.map_err(|_| Error::new("DELIVERY_UNKNOWN"))?;
            if !response.status().is_success() {
                return Err(Error::new("REAUTH_REQUIRED"));
            }
            let mut raw = Zeroizing::new(Vec::new());
            while let Some(chunk) = response.chunk().await.map_err(|_| Error::new("DELIVERY_UNKNOWN"))? {
                if raw.len() + chunk.len() > 65536 {
                    return Err(Error::new("TOKEN_RESPONSE_LIMIT"));
                }
                raw.extend_from_slice(&chunk);
            }
            Ok(raw)
        }.await;
        TokenReply { id: self.id, provider: self.provider, bytes }
    }
}

impl Service {
    pub(super) fn token_work(&self, id: &str, provider: &str, pairs: &[(&str, &str)]) -> Result<TokenWork> {
        let (client, secret, scope) = self.config.client(provider)?;
        let whoop = self.config.whoop_service();
        let mut form = reqwest::Url::parse("http://unused.invalid/").map_err(|_| Error::new("ENDPOINT"))?;
        {
            let mut q = form.query_pairs_mut();
            for (key, value) in pairs { q.append_pair(key, value); }
            if whoop {
                q.append_pair("client_id", client).append_pair("client_secret", secret);
                if pairs.iter().any(|pair| *pair==("grant_type","refresh_token")) { q.append_pair("scope","offline"); }
            } else { q.append_pair("scope", scope); }
        }
        let body = Zeroizing::new(form.query().unwrap_or("").to_owned());
        let request = self.client.post(self.config.token_endpoint(provider)?);
        let request = if whoop {request} else {request.basic_auth(client,Some(secret))};
        let request = request.header("content-type","application/x-www-form-urlencoded")
            .header("cache-control","no-store").body(body.to_string());
        Ok(TokenWork { id: id.to_owned(), provider: provider.to_owned(), request })
    }

    pub async fn callback(&mut self, provider: &str, state: &str, code: &str, now: u64) -> Result<()> {
        let work = self.prepare_exchange(provider, state, code, now)?;
        self.finish_token(work.receive().await, now)?;
        Ok(())
    }

    pub(crate) fn prepare_exchange(&mut self, provider: &str, state: &str, code: &str, now: u64) -> Result<TokenWork> {
        self.expire(now)?;
        if !self.config.credential(code) {
            return Err(Error::new("CODE_NOT_ADMITTED"));
        }
        let id = self
            .state
            .attempts
            .iter()
            .find(|(_, a)| {
                a.oauth_state == state && a.binding.provider == provider && a.state == "PREPARED"
            })
            .map(|(k, _)| k.clone())
            .ok_or_else(|| Error::new("CALLBACK_BINDING"))?;
        self.pending_authority(&id)?;
        let work = self.token_work(&id, provider, &[
            ("grant_type", "authorization_code"), ("code", code),
            ("redirect_uri", &self.config.redirect(provider)?),
            ("code_verifier", &self.state.attempts[&id].verifier),
        ])?;
        let a = self.state.attempts.get_mut(&id).unwrap();
        a.state = "EXCHANGING".into();
        a.verifier.zeroize();
        a.oauth_state.zeroize();
        self.persist()?;
        Ok(work)
    }

    pub(crate) fn finish_token(&mut self, reply: TokenReply, now: u64) -> Result<Value> {
        self.expire(now)?;
        self.pending_authority(&reply.id)?;
        if !matches!(self.state.attempts[&reply.id].state.as_str(), "EXCHANGING" | "REFRESH_IN_FLIGHT") {
            return Err(Error::new("AUTH_STATE"));
        }
        let result = reply.bytes.and_then(|raw| self.decode_token(&reply.provider, &raw));
        self.complete(&reply.id, result, now)
    }

    fn decode_token(&self, provider: &str, raw: &[u8]) -> Result<Tokens> {
        self.config.client(provider)?;
        let mut token: Tokens =
            serde_json::from_slice(raw).map_err(|_| Error::new("TOKEN_RESPONSE_FORMAT"))?;
        #[derive(Deserialize)]
        struct ScopeField {
            #[serde(default)]
            scope: Option<String>,
        }
        let shape: ScopeField =
            serde_json::from_slice(raw).map_err(|_| Error::new("TOKEN_RESPONSE_FORMAT"))?;
        let omitted_scope = self.config.production() && !self.config.whoop_service() && shape.scope.is_none();
        if !token.token_type.eq_ignore_ascii_case("bearer")
            || (!omitted_scope && !self.config.scope_matches(provider,&token.scope)?)
            || !self.config.credential(&token.access_token)
            || !self.config.credential(&token.refresh_token)
            || token.expires_in == Some(0)
            || token.access_token.len() > 4096
            || token.refresh_token.len() > 4096
            || (provider == "WHOOP" && !self.config.whoop_service()
                && token
                    .subject
                    .as_ref()
                    .is_none_or(|s| !s.starts_with("SYNTHETIC-SUBJECT-") || s.len() > 128))
        {
            return Err(Error::new("TOKEN_SCOPE"));
        }
        if self.config.whoop_service() {
            // The sleep grant does not identify a person for merging two logins.
            token.subject = None;
            token.scope = self.config.client(provider)?.2.into();
        }
        token.token_type = "Bearer".into();
        Ok(token)
    }
}

#[cfg(all(test,not(feature="synthetic")))]
mod whoop_tests {
    use super::*;
    #[test]
    fn fixed_whoop_token_forms_and_response_scopes() {
        let path=std::path::PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").expect("registered fixture directory")).join("broker");
        std::fs::create_dir(&path).unwrap();
        #[cfg(unix)] {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path,std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let config=serde_json::from_value(json!({"format":"PTDS-AUTH-PRODUCTION/3-WHOOP-SLEEP",
            "listen":"127.0.0.1:19871","origin":"https://auth.example.com","vendor_origin":"https://api.prod.whoop.com",
            "app_id":"ptds.connect.whoop.sleep","app_version":"2","oura_client_id":"","oura_client_secret":"",
            "whoop_client_id":"fixture-whoop-only","whoop_client_secret":"fixture-only-not-an-account"})).unwrap();
        let service=Service::open(config,&path,&[99;32]).unwrap();
        for grant in ["authorization_code","refresh_token"]{
            let work=service.token_work("local","WHOOP",&[("grant_type",grant)]).unwrap();
            let request=work.request.build().unwrap();
            assert_eq!(request.url().as_str(),"https://api.prod.whoop.com/oauth/oauth2/token");
            assert!(request.headers().get("authorization").is_none());
            let body=std::str::from_utf8(request.body().unwrap().as_bytes().unwrap()).unwrap();
            let mut url=reqwest::Url::parse("https://fixture.invalid/").unwrap();url.set_query(Some(body));
            let fields:BTreeMap<_,_>=url.query_pairs().collect();
            assert_eq!(fields.get("client_id").unwrap(),"fixture-whoop-only");
            assert_eq!(fields.get("client_secret").unwrap(),"fixture-only-not-an-account");
            assert_eq!(fields.get("scope").map(|s|s.as_ref()),(grant=="refresh_token").then_some("offline"));
        }
        assert!(service.token_work("local","OURA",&[]).is_err());
        let mut response=json!({"access_token":"fictional-A","refresh_token":"fictional-R","token_type":"bearer","expires_in":3600,"scope":"read:sleep offline"});
        let token=service.decode_token("WHOOP",&serde_json::to_vec(&response).unwrap()).unwrap();
        assert_eq!(token.scope,"offline read:sleep");assert!(token.subject.is_none());
        for invalid in [json!(""),json!("read:sleep"),json!("offline read:sleep read:cycles"),Value::Null]{
            response["scope"]=invalid;assert!(service.decode_token("WHOOP",&serde_json::to_vec(&response).unwrap()).is_err());
        }
        response.as_object_mut().unwrap().remove("scope");
        assert!(service.decode_token("WHOOP",&serde_json::to_vec(&response).unwrap()).is_err());
    }
}
