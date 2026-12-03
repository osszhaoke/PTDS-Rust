//! Foreground native OAuth. The browser and the token request terminate at the vendor.
//! Only a verified release/4 can select this transport. Each provider owns a callback path.
use crate::{
    connect_auth_transport::Browser, connect_service::{Authenticator, TokenResponse},
    oura::{Binding, Client, provider_client}, oura_callback::{Callback, ExpectedIssuer},
    oura_credentials::{Secret, Vault, namespace},
};
use oauth2::{AuthorizationCode, CsrfToken, PkceCodeChallenge, RefreshToken, Scope};
use ptds_app::{Error, Result, connect_contract::RuntimeAdmission};
use std::time::{Duration,SystemTime,UNIX_EPOCH};
use ptds_app::connect_contract::{OAuthDiagnostic, OAuthStage};


pub struct LocalOAuth {
    admission: RuntimeAdmission,
    vendor: String,
    companion: Option<ptds_sqlite::LocalWhoopClient>,
    client: Client,
    token_request_started: std::cell::Cell<bool>,
    browser: Box<dyn Browser>,
    diagnostic: std::cell::Cell<OAuthDiagnostic>,
    after_callback: Option<Box<dyn Fn()+Send>>,
}

impl LocalOAuth {
    pub fn with_whoop_credential(admission:RuntimeAdmission, settings:ptds_sqlite::LocalWhoopClient,
        secret:Secret,browser:Box<dyn Browser>,after_callback:Box<dyn Fn()+Send>)->Result<Self>{
        settings.current(&admission,Self::now()?)?;
        Self::validate_secret(&admission,&secret)?;
        let client=Client{client_id:settings.client_id().into(),secret, registered_redirect:
            settings.redirect_uri().into()};
        Ok(Self{admission,vendor:"WHOOP".into(),companion:Some(settings),client,browser,
            diagnostic:Default::default(),token_request_started:Default::default(),after_callback:Some(after_callback)})
    }
    fn response_issuer(production: bool, provider: &str) -> Option<ExpectedIssuer> {
        // The signed engineering release selects a local simulator. It may
        // identify itself, but older fixtures do not advertise RFC 9207.
        if !production && provider == "OURA" {
            return Some(ExpectedIssuer { identifier: "https://oura.ptds.invalid/issuer", advertised: false });
        }
        // The production authorize/token pair has no verified issuer mapping
        // yet. Neither the redirect nor a vendor hostname can supply one.
        None
    }
    /// Both the installation preview and the OAuth client use the verified release origin.
    pub fn registered_redirect(admission: &RuntimeAdmission, provider: &ptds_app::connect_contract::Provider) -> String {
        format!("{}/oauth/{}/callback", admission.release().auth_origin, provider.id.to_ascii_lowercase())
    }
    pub fn secret_slot(admission: &RuntimeAdmission, provider: &str, client_id: &str) -> String {
        namespace(admission.installation(), provider, &format!("LOCAL_APP_SECRET/1/{client_id}/{}",admission.digest()))
    }
    pub fn validate_secret(admission: &RuntimeAdmission, secret: &Secret) -> Result<()> {
        if secret.0.is_empty() || secret.0.len()>4096 || secret.0.iter().any(|b|b.is_ascii_control())
            || admission.is_production()==secret.0.starts_with(b"SYNTHETIC-") {
            return Err(Error::new("CREDENTIAL_FORMAT"));
        }
        std::str::from_utf8(&secret.0).map_err(|_|Error::new("CREDENTIAL_FORMAT"))?;
        Ok(())
    }
    pub fn new(admission: RuntimeAdmission, vendor: &str, secret: Secret, browser: Box<dyn Browser>) -> Result<Self> {
        if !admission.release().direct() { return Err(Error::new("LOCAL_OAUTH_REQUIRED")); }
        let provider=admission.provider(vendor,Self::now()?)?;
        Self::validate_secret(&admission,&secret)?;
        let client=Client{client_id:provider.client_id.clone(), secret,
            registered_redirect:Self::registered_redirect(&admission, provider)};
        Ok(Self{after_callback:None,admission,vendor:vendor.into(),companion:None,client,browser,diagnostic:std::cell::Cell::default(),token_request_started:std::cell::Cell::new(false)})
    }
    /// The native owner loads the secret for this exact migration. It never
    /// crosses the WebView boundary or enters a configurable HTTP destination.
    pub fn local_whoop(admission:RuntimeAdmission, settings:ptds_sqlite::LocalWhoopClient,
        vault:&mut dyn Vault, enroll:bool, browser:Box<dyn Browser>, cancel:&dyn Fn()->bool,
        input:impl FnOnce()->Result<Secret>)->Result<Self>{
        settings.current(&admission,Self::now()?)?;
        let slot=namespace(admission.installation(),settings.space(),&settings.secret_purpose());
        if cancel(){return Err(Error::new("CANCELLED"));}
        let secret=match vault.load(&slot){
            Ok(secret)=>secret,
            Err(e) if e.code=="CREDENTIAL_MISSING" && enroll=>{
                let secret=if admission.is_production(){input()?}else{Secret::new(b"SYNTHETIC-WHOOP-SECRET".to_vec())?};
                Self::validate_secret(&admission,&secret)?;
                settings.current(&admission,Self::now()?)?;
                if cancel(){return Err(Error::new("CANCELLED"));}
                match vault.load(&slot){
                    Err(e) if e.code=="CREDENTIAL_MISSING"=>(),
                    Ok(_)=>return Err(Error::new("CREDENTIAL_SLOT_CHANGED")),
                    Err(e)=>return Err(e),
                }
                vault.save(&slot,&secret).map_err(|_|Error::new("CREDENTIAL_SAVE_UNKNOWN"))?;
                let read=vault.load(&slot).map_err(|_|Error::new("CREDENTIAL_SAVE_UNKNOWN"))?;
                if read.0!=secret.0{return Err(Error::new("CREDENTIAL_SAVE_UNKNOWN"));}
                read
            }
            Err(e)=>return Err(e),
        };
        Self::validate_secret(&admission,&secret)?;
        let client=Client{client_id:settings.client_id().into(),registered_redirect:
            settings.redirect_uri().into(),secret};
        Ok(Self{after_callback:None,admission,vendor:"WHOOP".into(),client,companion:Some(settings),browser,
            diagnostic:Default::default(),token_request_started:std::cell::Cell::new(false)})
    }
    fn targets(&self)->Result<(&'static str,&'static str)>{
        if self.companion.is_some(){ptds_app::connect_contract::oauth_endpoints("WHOOP")}
        else{self.admission.release().oauth_targets(&self.vendor)}
    }
    fn now()->Result<u64> {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d|d.as_secs()).map_err(|_|Error::new("INVALID_CLOCK"))
    }
    fn current(&self,provided:&RuntimeAdmission)->Result<()> {
        if provided.digest()!=self.admission.digest() || provided.installation()!=self.admission.installation(){return Err(Error::new("PROVIDER_BINDING"));}
        if let Some(c)=&self.companion {return c.current(provided,Self::now()?);}
        self.admission.provider(&self.vendor,Self::now()?).map(|_|())
    }
    fn send(&self,request:oauth2::HttpRequest,cancel:&dyn Fn()->bool)->std::result::Result<oauth2::HttpResponse,crate::oura_http::TransportFailure>{
        use crate::oura_http::TransportFailure as Failure;
        self.current(&self.admission).map_err(|_|Failure)?;
        let expected=self.targets().map_err(|_|Failure)?.1;
        if request.method()!=oauth2::http::Method::POST || request.uri().to_string()!=expected || cancel(){return Err(Failure);}
        let destination=if self.admission.is_production(){expected.to_owned()}else{
            format!("{}/oauth/{}/token",self.admission.release().vendor_origin,self.vendor)
        };
        self.token_request_started.set(true);
        let response=crate::oura_live_http::send_bounded(request,&destination,65536,30000,
            self.admission.is_production(),None,cancel)?;
        match response.status().as_u16(){200|400|401=>Ok(response),_=>Err(Failure)}
    }
    fn token_error(error:oauth2::RequestTokenError<crate::oura_http::TransportFailure,oauth2::basic::BasicErrorResponse>)->Error {
        use oauth2::basic::BasicErrorResponseType::*;
        if let oauth2::RequestTokenError::ServerResponse(r)=error {
            match r.error() {
                InvalidClient|UnauthorizedClient=>return Error::new("OAUTH_CLIENT_REJECTED"),
                InvalidGrant|InvalidScope|InvalidRequest|UnsupportedGrantType=>return Error::new("OAUTH_REQUEST_REJECTED"),
                _=>(),
            }
        }
        Error::new("DELIVERY_UNKNOWN")
    }
    /// Only a confirmed replacement may overwrite. First-use enrollment never
    /// turns an unavailable or already occupied slot into permission to replace it.
    pub fn application_secret(admission:&RuntimeAdmission,provider:&str,enroll:bool,
        vault:&mut dyn Vault,clock:&dyn ptds_app::ports::Clock,cancel:&dyn Fn()->bool,
        input:impl FnOnce()->Result<Secret>)->Result<Secret> {
        let app=admission.provider(provider,ptds_app::connect_contract::unix(clock)?)?;
        if !admission.release().direct(){return Err(Error::new("LOCAL_OAUTH_REQUIRED"));}
        let slot=Self::secret_slot(admission,provider,&app.client_id);
        match vault.load(&slot) {
            Ok(secret)=>{Self::validate_secret(admission,&secret)?;Ok(secret)}
            Err(e) if e.code=="CREDENTIAL_MISSING" && !admission.is_production() =>
                Secret::new(format!("SYNTHETIC-{provider}-SECRET").into_bytes()),
            Err(e) if e.code=="CREDENTIAL_MISSING" && enroll=>{
                if cancel(){return Err(Error::new("CANCELLED"));}
                let secret=input()?;
                match vault.load(&slot) {
                    Err(e) if e.code=="CREDENTIAL_MISSING"=>(),
                    Ok(_)=>return Err(Error::new("CREDENTIAL_SLOT_CHANGED")),
                    Err(e)=>return Err(e),
                }
                Self::write_application_secret(admission,provider,&secret,vault,clock,cancel)
            }
            Err(e)=>Err(e),
        }
    }
    /// Readback is required; an ambiguous write is never followed by an erase.
    pub(crate) fn write_application_secret(admission:&RuntimeAdmission,provider:&str,secret:&Secret,
        vault:&mut dyn Vault,clock:&dyn ptds_app::ports::Clock,cancel:&dyn Fn()->bool)->Result<Secret> {
        let app=admission.provider(provider,ptds_app::connect_contract::unix(clock)?)?;
        if !admission.release().direct(){return Err(Error::new("LOCAL_OAUTH_REQUIRED"));}
        Self::validate_secret(admission,secret)?;
        let slot=Self::secret_slot(admission,provider,&app.client_id);
        if cancel(){return Err(Error::new("CANCELLED"));}
        vault.save(&slot,secret).map_err(|_|Error::new("CREDENTIAL_SAVE_UNKNOWN"))?;
        let checked=vault.load(&slot).map_err(|_|Error::new("CREDENTIAL_SAVE_UNKNOWN"))?;
        if checked.0!=secret.0 || cancel(){return Err(Error::new("CREDENTIAL_SAVE_UNKNOWN"));}
        Ok(checked)
    }
}

impl Authenticator for LocalOAuth {
    fn oauth_diagnostic(&self) -> Option<OAuthDiagnostic> {
        if self.vendor!="OURA" {return None;}
        self.admission.release().oura_profile().map(|_| {
            let mut d = self.diagnostic.get();
            d.token_request_started = Some(self.token_request_started.get());
            if self.token_request_started.get() { d.stage = OAuthStage::TokenRequest; }
            d
        })
    }
    fn exchange_unsubmitted(&self) -> bool { !self.token_request_started.get() }
    fn provider(&self)->&str{&self.vendor}
    fn exchange(&mut self,a:&RuntimeAdmission,_:&Binding,_:&str,cancel:&dyn Fn()->bool)->Result<TokenResponse>{
        self.token_request_started.set(false);
        self.diagnostic.set(OAuthDiagnostic::default());
        self.current(a)?;
        let (host,port)=if let Some(settings)=&self.companion {ptds_app::connect_contract::whoop_local::callback_endpoint(settings.redirect_uri())?}else{ptds_app::connect_contract::direct_callback_endpoint(&self.admission.release().auth_origin)?};
        let listener=Callback::bind_host(port,&self.vendor,host)?
            .with_language(ptds_app::ui_locale::current())
            .with_issuer(if self.companion.is_some(){None}else if let Some(profile) = a.release().oura_profile() {
                Some(ExpectedIssuer { identifier: profile.issuer, advertised: true })
            } else { Self::response_issuer(self.admission.is_production(), &self.vendor) });
        if listener.redirect()!=self.client.registered_redirect{return Err(Error::new("CALLBACK_BINDING"));}
        let sdk=provider_client(&self.client,self.targets()?,true)?;
        let (challenge,verifier)=PkceCodeChallenge::new_random_sha256();
        let mut login=sdk.authorize_url(CsrfToken::new_random).set_pkce_challenge(challenge);
        let requested_scopes: Vec<&str> = if self.companion.is_some() {
            ptds_app::connect_contract::WHOOP_STANDING_SCOPE.split(' ').collect()
        } else if a.release().oura_profile().is_some() {
            vec![ptds_app::connect_contract::OURA_API_SCOPE]
        } else {
            self.admission.provider(&self.vendor, Self::now()?)?.scopes.iter().map(String::as_str).collect()
        };
        let listener = if self.vendor == "WHOOP" {
            listener.with_whoop_scopes(&requested_scopes)
        } else {
            listener
        };
        for scope in requested_scopes {
            login = login.add_scope(Scope::new(scope.to_owned()));
        }
        let (official,state)=login.url();
        let target=if self.admission.is_production(){official}else{
            let mut local=reqwest::Url::parse(&format!("{}/oauth/{}/authorize",a.release().vendor_origin,self.vendor)).map_err(|_|Error::new("AUTH_ORIGIN"))?;
            local.set_query(official.query());local
        };
        self.browser.open(target.as_str(),cancel)?;
        let response=listener.receive_oauth(Duration::from_secs(300),cancel,state.secret().as_bytes());
        let (issuer, callback_scope) = listener.observed.get();
        drop(listener);
        self.diagnostic.set(OAuthDiagnostic { stage: OAuthStage::Callback, issuer, callback_scope, ..Default::default() });
        let response=response?;
        self.current(a)?;
        if cancel() || response.state.0.as_slice()!=state.secret().as_bytes(){return Err(Error::new("STATE_BINDING_REJECTED"));}
        if let Some(notify)=&self.after_callback { notify(); }
        let code=String::from_utf8(response.code.0.to_vec()).map_err(|_|Error::new("CODE_FORMAT"))?;
        sdk.exchange_code(AuthorizationCode::new(code)).set_pkce_verifier(verifier)
            .request(&|r|self.send(r,cancel)).map_err(Self::token_error)
    }
    fn refresh(&mut self,a:&RuntimeAdmission,_:&Binding,_:&str,secret:&Secret,cancel:&dyn Fn()->bool)->Result<TokenResponse>{
        self.token_request_started.set(false);
        self.diagnostic.set(OAuthDiagnostic::default());self.current(a)?;
        let sdk=provider_client(&self.client,self.targets()?,true)?;
        let token=RefreshToken::new(std::str::from_utf8(&secret.0).map_err(|_|Error::new("CREDENTIAL_FORMAT"))?.to_owned());
        sdk.exchange_refresh_token(&token).add_scope(Scope::new(if self.vendor=="OURA" && a.release().oura_profile().is_some(){ptds_app::connect_contract::OURA_API_SCOPE}else if self.vendor=="WHOOP"{"offline"}else{"daily"}.into()))
            .request(&|r|self.send(r,cancel)).map_err(Self::token_error)
    }
    fn acknowledge(&mut self,_:&str,_:&dyn Fn()->bool)->Result<()>{Ok(())}
    fn status(&mut self,_:&str,_:&dyn Fn()->bool)->Result<serde_json::Value>{Ok(serde_json::json!({"state":"DELIVERY_UNKNOWN"}))}
}

#[cfg(test)]
mod issuer_tests {
    use super::*;

    #[test]
    fn issuer_fixture_is_unavailable_for_production_and_other_providers() {
        for production in [true, false] {
            assert!(LocalOAuth::response_issuer(production, "WHOOP").is_none());
        }
        assert!(LocalOAuth::response_issuer(true, "OURA").is_none());
        let fixture = LocalOAuth::response_issuer(false, "OURA").unwrap();
        assert_eq!(fixture.identifier, "https://oura.ptds.invalid/issuer");
        assert!(!fixture.advertised);
    }
}
