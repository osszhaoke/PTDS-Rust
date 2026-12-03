//! Host-neutral CONNECT/1 owner. The GUI supplies ports, never a second Store.
mod requests;
mod standing;
mod standing_refresh;
pub use standing_refresh::{StandingRefresh,RefreshReceipt};
pub use standing::WhoopForeground;
use crate::{
    oura::{Binding, OAuth},
    oura_callback::CallbackIssue,
    oura_credentials::Vault,
    oura_flow::Flow,
};
use ptds_app::{
    Error, Result,
    connect_contract::RuntimeAdmission,
    ports::{Clock, Ids, Review},
    provider_api::{Transport, Window},
};
use ptds_sqlite::HostStorageScope;
use serde_json::{Value, json};
use std::path::Path;
/// A transport must validate its delivery against the original signed attempt.
/// Tokens stay in Rust and are never part of the state DTO.
pub type TokenResponse = oauth2::basic::BasicTokenResponse;
pub trait Authenticator {
    fn oauth_diagnostic(&self) -> Option<ptds_app::connect_contract::OAuthDiagnostic> { None }
    /// True only when the local transport proves the most recent exchange never submitted a code.
    fn exchange_unsubmitted(&self) -> bool { false }
    fn provider(&self) -> &str {
        "OURA"
    }
    fn status(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<Value> {
        Err(Error::new("AUTH_QUERY_UNAVAILABLE"))
    }
    fn resume(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<TokenResponse> {
        Err(Error::new("AUTH_QUERY_UNAVAILABLE"))
    }
    fn reauthorize(
        &mut self,
        _: &RuntimeAdmission,
        _: &Binding,
        _: &str,
        _: &dyn Fn() -> bool,
    ) -> Result<TokenResponse> {
        Err(Error::new("REAUTH_CONTINUATION_UNAVAILABLE"))
    }
    fn refresh(
        &mut self,
        _: &RuntimeAdmission,
        _: &Binding,
        _: &str,
        _: &crate::oura_credentials::Secret,
        _: &dyn Fn() -> bool,
    ) -> Result<TokenResponse> {
        Err(Error::new("REFRESH_UNAVAILABLE"))
    }
    fn disconnect(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<()> {
        Err(Error::new("SERVICE_REVOKE_UNAVAILABLE"))
    }
    fn exchange(
        &mut self,
        admission: &RuntimeAdmission,
        binding: &Binding,
        request: &str,
        cancel: &dyn Fn() -> bool,
    ) -> Result<oauth2::basic::BasicTokenResponse>;
    fn acknowledge(&mut self, request: &str, cancel: &dyn Fn() -> bool) -> Result<()>;
}
struct ProviderSession {
    connection: Option<Binding>,
    phase: &'static str,
    result: Value,
    request: Option<String>,
}
impl Default for ProviderSession {
    fn default() -> Self { Self { connection: None, phase: "DISCONNECTED", result: Value::Null, request: None } }
}

#[derive(Default)]
struct Health7Host { installed:Value, results:Value, phase:&'static str, window:Option<Window> }
pub struct ConnectService {
    health7:Health7Host,
    pub flow: Flow,
    admission: RuntimeAdmission,
    active_provider: &'static str,
    other: ProviderSession,
    // A display hint for one foreground Oura attempt. Only an audited FAILED
    // receipt for that request may release it. Reopening starts with no hint.
    oura_callback_failure: Option<(String, CallbackIssue)>,
    connection: Option<Binding>,
    phase: &'static str,
    last_result: Value,
    auth_request: Option<String>,
    history_offset: u64,
    history_filters: Value,
    observation_offsets: [u64; 2],
}
impl ConnectService {
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        scope: HostStorageScope,
        target: &Path,
        admission: RuntimeAdmission,
        vault: &mut dyn Vault,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Self> {
        let legacy_channel=admission.release().format==ptds_app::connect_contract::OURA_MOI_PROFILE;
        Self::create_channel(scope,target,admission,vault,review,ids,clock,legacy_channel)
    }
    pub fn create_desktop(
        scope: HostStorageScope,
        target: &Path,
        admission: RuntimeAdmission,
        vault: &mut dyn Vault,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Self> {
        Self::create_channel(scope,target,admission,vault,review,ids,clock,true)
    }
    fn create_channel(
        scope: HostStorageScope,
        target: &Path,
        admission: RuntimeAdmission,
        vault: &mut dyn Vault,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
        local_ui:bool,
    ) -> Result<Self> {
        let scope = scope.with_runtime(&admission, clock)?;
        let mut flow = Flow::create_runtime_channel(
            scope,
            target,
            vault,
            &admission.profile(),
            review,
            ids,
            clock,
            local_ui,
        )?;
        flow.store
            .activate_connect(&flow.session, &admission, clock)?;
        Ok(Self {
            health7:Health7Host::default(),
            flow,
            admission,
            active_provider: "OURA",
            other: ProviderSession::default(),
            oura_callback_failure: None,
            connection: None,
            phase: "DISCONNECTED",
            last_result: Value::Null,
            auth_request: None,
            history_offset: 0,
            history_filters: json!({}),
            observation_offsets: [0, 0],
        })
    }
    pub fn open(
        scope: HostStorageScope,
        target: &Path,
        admission: RuntimeAdmission,
        vault: &mut dyn Vault,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Self> {
        let legacy_channel=admission.release().format==ptds_app::connect_contract::OURA_MOI_PROFILE;
        Self::open_channel(scope,target,admission,vault,ids,clock,legacy_channel)
    }
    pub fn open_desktop(
        scope: HostStorageScope,
        target: &Path,
        admission: RuntimeAdmission,
        vault: &mut dyn Vault,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Self> {
        Self::open_channel(scope,target,admission,vault,ids,clock,true)
    }
    fn open_channel(
        scope: HostStorageScope,
        target: &Path,
        admission: RuntimeAdmission,
        vault: &mut dyn Vault,
        ids: &dyn Ids,
        clock: &dyn Clock,
        local_ui:bool,
    ) -> Result<Self> {
        let key = crate::oura_credentials::local_data_key(vault, target, false)?;
        let store = ptds_sqlite::Store::open_connect_health(scope, target, &key, &admission)?;
        let mut flow = Flow::from_open_store(store, ids,local_ui)?;
        // Offline history remains accessible even if new access configuration expires.
        let current = admission
            .current(ptds_app::connect_contract::unix(clock)?)
            .is_ok();
        if current {
            flow.store
                .activate_connect(&flow.session, &admission, clock)?;
        }
        // A new foreground session never restores save consent or CHECK. Credentials
        // are recovered only through current-branch authoritative token receipts.
        let dual = admission.release().app_policy.provider_scoped_connections();
        let selected = dual.then_some("OURA");
        let latest = flow.store.connection_attempt_for(&flow.session,selected,false,&clock.utc())?;
        let auth_request = latest
            .as_ref()
            .filter(|v| if dual { Self::unresolved(v) } else { v["state"] != "PUBLISHED" })
            .and_then(|v| v["request_id"].as_str())
            .map(str::to_owned);
        let connection = if current && auth_request.is_none() && (!dual || latest.as_ref().is_some_and(|v| v["state"]=="PUBLISHED")) {
            Self::verified_connection(&mut flow, vault, selected, clock)?
        } else {
            None
        };
        let phase = if auth_request.is_some() {
            "DELIVERY_UNKNOWN"
        } else if dual && latest.as_ref().is_some_and(|v|v["connection_state"]=="DISCONNECTED") { "DISCONNECTED" } else if dual && latest.as_ref().is_some_and(|v|v["local_handling"]=="ENDED") { "REAUTH_REQUIRED" } else {
            "REOPENED_NO_SAVE_PERMISSION"
        };
        let mut other = ProviderSession::default();
        if dual {
            if let Some(latest) = flow.store.connection_attempt_for(&flow.session,Some("WHOOP"),false,&clock.utc())? {
                if Self::unresolved(&latest) {
                    other.request = latest["request_id"].as_str().map(str::to_owned);
                    other.phase = "DELIVERY_UNKNOWN";
                } else if current && latest["state"]=="PUBLISHED" && latest["connection_state"] != "DISCONNECTED" {
                    match Self::verified_connection(&mut flow, vault, Some("WHOOP"), clock) {
                        Ok(Some(binding)) => {
                            other.connection = Some(binding);
                            other.phase = "REOPENED_NO_SAVE_PERMISSION";
                        }
                        Ok(None) => {}
                        // This permission gates new WHOOP reads. Existing saves belong to the local space.
                        Err(error) if error.code == "WHOOP_SUPPLEMENT_EXPIRED" => {
                            other.phase = "WHOOP_SUPPLEMENT_EXPIRED";
                        }
                        Err(error) => return Err(error),
                    }
                } else if latest["connection_state"]=="DISCONNECTED" {other.phase="DISCONNECTED";}
                else if latest["local_handling"]=="ENDED" {other.phase="REAUTH_REQUIRED";}
                other.result = latest;
            }
        }
        Ok(Self {
            health7:Health7Host::default(),
            flow,
            admission,
            active_provider: "OURA",
            other,
            oura_callback_failure: None,
            connection,
            phase,
            last_result: latest.unwrap_or(Value::Null),
            auth_request,
            history_offset: 0,
            history_filters: json!({}),
            observation_offsets: [0, 0],
        })
    }
    fn selected(&self) -> Option<&'static str> {
        self.admission.release().app_policy.provider_scoped_connections().then_some(self.active_provider)
    }
    fn binding_for(&self, provider: &str) -> Option<&Binding> {
        if self.selected().is_some_and(|selected| selected != provider) {
            self.other.connection.as_ref()
        } else {
            self.connection.as_ref()
        }
    }
    fn unresolved(v:&Value)->bool {matches!(v["state"].as_str(),Some("PENDING"|"DELIVERY_UNKNOWN")) && v["local_handling"]!="ENDED"}
    fn transport_failure(&mut self,auth:&dyn Authenticator,request:&str,e:&Error,clock:&dyn Clock)->Result<()> {
        self.handle_transport_failure(auth.exchange_unsubmitted(),request,e,clock)
    }
    fn handle_transport_failure(&mut self,unsubmitted:bool,request:&str,e:&Error,clock:&dyn Clock)->Result<()> {
        self.phase="DELIVERY_UNKNOWN";
        if self.selected().is_none(){return Ok(());}
        let proven=unsubmitted || matches!(e.code,"OAUTH_CLIENT_REJECTED"|"OAUTH_REQUEST_REJECTED"|"BROKER_AUTHORIZATION_DECLINED");
        if self.selected() == Some("OURA") {
            self.oura_callback_failure = if unsubmitted {
                CallbackIssue::from_code(e.code).map(|issue| (request.to_owned(), issue))
            } else { None };
        }
        self.last_result = Value::Null;
        self.connection=None;
        self.flow.store.provider_token_finish(&self.flow.session,request,if proven{"FAILED"}else{"DELIVERY_UNKNOWN"},clock)?;
        if proven {self.auth_request=None;self.phase=if matches!(e.code,"CANCELLED"|"CALLBACK_DECLINED"|"BROKER_AUTHORIZATION_DECLINED"){"CANCELLED"}else{"FAILED"};}
        self.last_result=self.flow.store.request_status(&self.flow.session,request,&clock.utc())?;
        Ok(())
    }
    pub fn select_connection(&mut self, provider: &str) -> Result<()> {
        if self.selected().is_none() { return Err(Error::new("PROVIDER_BINDING")); }
        let next = match provider { "OURA"=>"OURA", "WHOOP"=>"WHOOP", _=>return Err(Error::new("PROVIDER_BINDING")) };
        if self.active_provider != next {
            self.flow.store.forget_health7();self.health7.window=None;
            std::mem::swap(&mut self.connection,&mut self.other.connection);
            std::mem::swap(&mut self.phase,&mut self.other.phase);
            std::mem::swap(&mut self.last_result,&mut self.other.result);
            std::mem::swap(&mut self.auth_request,&mut self.other.request);
            self.active_provider = next;
        }
        Ok(())
    }
    fn verified_connection(
        flow: &mut Flow,
        vault: &dyn Vault,
        selected: Option<&str>,
        clock: &dyn Clock,
    ) -> Result<Option<Binding>> {
        let mut connection = flow
            .store
            .connection_attempt_for(&flow.session, selected, true, &clock.utc())?
            .filter(|v| v["connection_state"] != "DISCONNECTED")
            .map(|v| -> Result<Binding> {
                Ok(Binding {
                    context: flow.session.context()?.clone(),
                    connection_id: v["connection_id"]
                        .as_str()
                        .ok_or_else(|| Error::new("CREDENTIAL_BINDING"))?
                        .into(),
                    generation: v["connection_generation"]
                        .as_str()
                        .ok_or_else(|| Error::new("CREDENTIAL_BINDING"))?
                        .into(),
                })
            })
            .transpose()?;
        if let Some(b) = &connection {
            match crate::oura::verify_connection_credential(b, vault, &mut flow.store, &flow.session, clock) {
                Ok(_) => (),
                Err(e) if matches!(e.code,"CREDENTIAL_MISSING"|"CONNECT_PROFILE_CHANGED") => connection = None,
                Err(e) => return Err(e),
            }
        }
        Ok(connection)
    }
    pub fn refresh(
        &mut self,
        auth: &mut dyn Authenticator,
        vault: &mut dyn Vault,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        self.rotate(auth, vault, ids, clock, cancel, false)
    }
    pub fn reauthorize_same_subject(
        &mut self,
        auth: &mut dyn Authenticator,
        vault: &mut dyn Vault,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        self.rotate(auth, vault, ids, clock, cancel, true)
    }
    fn rotate(
        &mut self,
        auth: &mut dyn Authenticator,
        vault: &mut dyn Vault,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
        reauthorize: bool,
    ) -> Result<Value> {
        let (binding,request,secret)=self.prepare_rotation(auth.provider(),vault,ids,clock,reauthorize)?;
        let delivered = if reauthorize {
            auth.reauthorize(&self.admission, &binding, &request, cancel)
        } else {
            auth.refresh(
                &self.admission,
                &binding,
                &request,
                secret.as_ref().unwrap(),
                cancel,
            )
        };
        self.record_transport_outcome(auth, &request, &delivered)?;
        let token = match delivered {
            Ok(v) => v,
            Err(e) => {
                self.transport_failure(auth,&request,&e,clock)?;
                return Err(e);
            }
        };
        self.publish_rotation(token,binding,&request,vault,clock,cancel)?;
        if auth.acknowledge(&request,cancel).is_ok() {
            self.phase="AUTHORIZED_NOT_SAVED";
            self.auth_request=None;
        }
        Ok(self.state())
    }
    fn prepare_rotation(&mut self,expected_provider:&str,vault:&dyn Vault,ids:&dyn Ids,clock:&dyn Clock,reauthorize:bool)
        ->Result<(Binding,String,Option<crate::oura_credentials::Secret>)> {
        if self.auth_request.is_some() {
            return Err(Error::new("QUERY_ORIGINAL_AUTH_FIRST"));
        }
        if self.phase == "DELIVERY_UNKNOWN" {
            return Err(Error::new("QUERY_ORIGINAL_REQUEST"));
        }
        self.flow.cancel_check(clock)?;
        let old = self
            .connection
            .as_ref()
            .ok_or_else(|| Error::new("REAUTH_REQUIRED"))?;
        let provider = self.flow.store.connect_provider(
            &self.flow.session,
            &old.connection_id,
            &old.generation,
            clock,
        )?;
        if provider != expected_provider {
            return Err(Error::new("PROVIDER_BINDING"));
        }
        if reauthorize && provider != "WHOOP" {
            return Err(Error::new("SUBJECT_UNAVAILABLE"));
        }
        let secret = if reauthorize {
            None
        } else {
            Some(crate::oura::refresh_secret(
                old,
                vault,
                &mut self.flow.store,
                &self.flow.session,
                clock,
            )?)
        };
        let binding = Binding {
            context: old.context.clone(),
            connection_id: old.connection_id.clone(),
            generation: ptds_app::grants::uint(&old.generation)?
                .checked_add(1)
                .ok_or_else(|| Error::new("GENERATION_LIMIT"))?
                .to_string(),
        };
        let request = ids.next()?;
        self.flow.store.connect_token_intent(
            &self.flow.session,
            &request,
            &binding.connection_id,
            &binding.generation,
            if reauthorize {
                "REAUTHORIZE"
            } else {
                "REFRESH"
            },
            &provider,
            clock,
        )?;
        self.auth_request = Some(request.clone());
        self.phase = "REFRESHING";
        Ok((binding,request,secret))
    }
    fn publish_rotation(&mut self,token:TokenResponse,binding:Binding,request:&str,vault:&mut dyn Vault,clock:&dyn Clock,cancel:&dyn Fn()->bool)->Result<()> {
        match OAuth::default().accept_token(Some(token),&binding,&mut self.flow.store,&self.flow.session,request,vault,clock,cancel){
            Ok(receipt)=>{
                self.connection=Some(binding);
                self.last_result=receipt;
                self.phase="ACK_PENDING";
                Ok(())
            }
            Err(e)=>{self.phase="DELIVERY_UNKNOWN";Err(e)}
        }
    }
    pub fn pause(
        &mut self,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Value> {
        self.flow.cancel_check(clock)?;
        if !self.flow.status()["permission_id"].is_null() {
            self.last_result = self.flow.control("GRANT_PAUSE", review, ids, clock)?;
        }
        self.phase = "PAUSED";
        Ok(self.state())
    }
    pub fn disconnect(
        &mut self,
        auth: &mut dyn Authenticator,
        vault: &mut dyn Vault,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        if self.selected().is_some_and(|p| p != auth.provider()) { return Err(Error::new("PROVIDER_BINDING")); }
        self.disconnect_with(|request| auth.disconnect(request, cancel), vault, review, ids, clock, cancel)
    }
    /// Establish the local terminal state before constructing a possibly unavailable remote client.
    pub fn disconnect_with(
        &mut self,
        revoke: impl FnOnce(&str) -> Result<()>,
        vault: &mut dyn Vault,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        if cancel() { return Err(Error::new("CANCELLED")); }
        if !self.admission.release().app_policy.dual_standing() || self.selected()==Some("WHOOP") {
            self.flow.cancel_check(clock)?;
            if !self.flow.status()["permission_id"].is_null() {
                self.flow.control("GRANT_DISCONNECT", review, ids, clock)?;
            }
        }
        let status = self
            .flow
            .store
            .connection_attempt_for(&self.flow.session, self.selected(), true, &clock.utc())?
            .ok_or_else(|| Error::new("REAUTH_REQUIRED"))?;
        if status["connection_state"] == "DISCONNECTED"
            || self.connection.is_none() && !self.admission.profile().is_connection_only() {
            return Err(Error::new("REAUTH_REQUIRED"));
        }
        let binding = Binding {
            context: self.flow.session.context()?.clone(),
            connection_id: status["connection_id"].as_str().ok_or_else(|| Error::new("CREDENTIAL_BINDING"))?.into(),
            generation: status["connection_generation"].as_str().ok_or_else(|| Error::new("CREDENTIAL_BINDING"))?.into(),
        };
        if self.connection.as_ref().is_some_and(|held| held.connection_id != binding.connection_id
            || held.generation != binding.generation || held.context != binding.context) {
            return Err(Error::new("CREDENTIAL_BINDING"));
        }
        let request = status["request_id"]
            .as_str()
            .ok_or_else(|| Error::new("CREDENTIAL_BINDING"))?;
        self.flow.store.disconnect_connection(&self.flow.session, request, &binding.connection_id,
            &binding.generation, clock)?;
        let remote = self.flow.store.require_owner_access(&self.flow.session, clock).and_then(|_| revoke(request));
        let cleanup = OAuth::default().disconnect(
            &binding,
            vault,
            &mut self.flow.store,
            &self.flow.session,
            clock,
        );
        if !self.admission.profile().is_connection_only() {
            cleanup?;
        } else if let Err(error) = cleanup {
            self.connection = None;
            self.phase = "DISCONNECTED";
            self.last_result = json!({"local":"DISCONNECTED","credential_cleanup":"UNKNOWN","request_id":request});
            return Err(error);
        }
        self.connection = None;
        self.phase = "DISCONNECTED";
        self.last_result = json!({"local":"DISCONNECTED","service":if remote.is_ok(){"REVOKED"}else{"UNKNOWN"},"vendor_revocation":"NOT_PERFORMED","history":"RETAINED"});
        Ok(self.state())
    }
    pub fn cancel(&mut self, clock: &dyn Clock) -> Result<Value> {
        self.flow.cancel_check(clock)?;
        self.health7.window=None;self.health7.phase="CANCELLED";
        self.phase = if self.auth_request.is_some() {
            "DELIVERY_UNKNOWN"
        } else {
            "CANCELLED"
        };
        Ok(self.state())
    }
    fn access_ready(&self) -> Result<()> {
        Self::check_pending_access(self.auth_request.as_deref(), self.phase)
    }
    fn check_pending_access(pending: Option<&str>, phase: &str) -> Result<()> {
        if pending.is_some() {
            Err(Error::new("QUERY_ORIGINAL_AUTH_FIRST"))
        } else if phase == "DELIVERY_UNKNOWN" {
            Err(Error::new("QUERY_ORIGINAL_REQUEST"))
        } else {
            Ok(())
        }
    }
    fn provider_access_ready(&self, provider: &str) -> Result<()> {
        if self.selected().is_some_and(|selected| selected != provider) {
            Self::check_pending_access(self.other.request.as_deref(), self.other.phase)
        } else {
            self.access_ready()
        }
    }
    pub fn health_schema10(&self)->bool{self.health7.results["storage"]["schema"].as_i64().is_some_and(ptds_app::host_contract::is_dual_schema)}
    pub fn state(&self) -> Value {
        let mut state = json!({"protocol":"CONNECT/1","state":self.phase,"result":self.last_result,"connected":self.connection.is_some(),"synthetic":!self.admission.is_production(),"real_connection":"NOT_RUN","allowed_actions":if self.auth_request.is_some() || self.phase=="DELIVERY_UNKNOWN"{vec!["QUERY","HISTORY","EXPORT","BACKUP","RESTORE","CANCEL","QUIT"]}else if self.connection.is_none(){vec!["AUTHORIZE","AUTHORIZE_WHOOP","QUERY","HISTORY","EXPORT","BACKUP","RESTORE","QUIT"]}else if self.phase=="CHECKED_NOT_SAVED"{vec!["SAVE","CHECK","CANCEL","QUERY","HISTORY","EXPORT","BACKUP","RESTORE","PAUSE","DISCONNECT","QUIT"]}else{vec!["AUTHORIZE","AUTHORIZE_WHOOP","CHECK","QUERY","HISTORY","EXPORT","BACKUP","RESTORE","REFRESH","REAUTHORIZE_WHOOP","PAUSE","DISCONNECT","QUIT"]}});
        if let Ok(ctx)=self.flow.session.context(){state["view_context"]=json!(ctx.session);}

        if let Some(actions) = state["allowed_actions"].as_array_mut() {
            for action in ["SEVEN_DAY_TREND", "OBSERVATIONS", "OBSERVATIONS_NEXT", "OBSERVATIONS_PREVIOUS"] { actions.push(json!(action)); }
            actions.push(json!("HISTORY_NEXT"));
            actions.push(json!("HISTORY_PREVIOUS"));
            if self.whoop_sleep_enabled() {
                actions.extend(["WHOOP_SAVES","WHOOP_RECEIPT"].map(|a|json!(a)));
                if self.connection.is_some() {
                    actions.push(json!("WHOOP_SLEEP_CHECK"));
                    if self.phase=="CHECKED_NOT_SAVED" {actions.push(json!("WHOOP_SLEEP_SAVE"));}
                }
            }
        }
        if self.admission.profile().is_standing() && let Some(list)=state["allowed_actions"].as_array_mut(){
            list.retain(|a|matches!(a.as_str(),Some("HISTORY"|"HISTORY_NEXT"|"HISTORY_PREVIOUS"|"OBSERVATIONS"|"OBSERVATIONS_NEXT"|"OBSERVATIONS_PREVIOUS"|"SEVEN_DAY_TREND"|"QUIT")));
            list.extend(["STANDING_START","STANDING_STOP","STANDING_QUERY"].map(|v|json!(v)));
        }
        if (self.admission.is_production() || self.admission.profile().is_connection_only())
            && let Some(actions) = state["allowed_actions"].as_array_mut()
        {
            actions.retain(|a| a != "AUTHORIZE_WHOOP" && a != "REAUTHORIZE_WHOOP");
        }
        if self.admission.profile().is_connection_only() {
            state["health_capability"] = json!("NOT_ENABLED");
            if let Some(actions) = state["allowed_actions"].as_array_mut() {
                actions.retain(|a| !["CHECK", "SAVE", "EXPORT", "BACKUP", "RESTORE"].contains(&a.as_str().unwrap_or("")));
            }
        }
        if let Some(selected) = self.selected() {
            let other = if selected == "OURA" { "WHOOP" } else { "OURA" };
            let mut actions = Vec::new();
            for (id,connected,phase,request,result) in [
                (selected,self.connection.is_some(),self.phase,&self.auth_request,&self.last_result),
                (other,self.other.connection.is_some(),self.other.phase,&self.other.request,&self.other.result)
            ] {
                let companion=id=="WHOOP" && self.health7.results["local_whoop_current"]==true;
                let configured = companion || self.admission.release().app_policy.app.providers.iter().any(|p|p.id == id && p.status != "UNCONFIGURED");
                // A health save or pause may be the latest action on this card. Only the
                // provider's original token request can supply the authorisation receipt.
                let auth_receipt = (result["kind"] == "PROVIDER_TOKEN" && result["provider"] == id
                    && request.as_deref().is_none_or(|r| result["request_id"] == r)).then_some(result);
                state["providers"][id] = json!({"configured":configured,"connected":connected,"state":phase,
                    "request_id":request.as_deref().or_else(|| auth_receipt.and_then(|r| r["request_id"].as_str())),
                    "scope_evidence":auth_receipt.filter(|r| connected && r["state"]=="PUBLISHED").and_then(|r|r["scope_evidence"].as_str()),
                    "receipt_state":auth_receipt.and_then(|r| r["state"].as_str()),
                    "outcome_at":auth_receipt.and_then(|r| r["outcome_at"].as_str())});
                actions.push(format!("QUERY_{id}"));
                if configured {
                    if !companion {actions.push(format!("CREDENTIAL_{id}"));}
                    if request.is_some() && result["state"]=="DELIVERY_UNKNOWN" && result["local_handling"]!="ENDED" {
                        actions.push(format!("END_{id}"));
                    }
                }
                if configured && request.is_none() && phase != "DELIVERY_UNKNOWN" { actions.push(format!("CONNECT_{id}")); }
                if connected { actions.push(format!("DISCONNECT_{id}")); if configured && request.is_none() { actions.push(format!("REFRESH_{id}")); } }
            }
            state["active_provider"] = json!(selected);
            if selected == "OURA" && self.last_result["kind"] == "PROVIDER_TOKEN"
                && self.phase == "FAILED" && self.last_result["state"] == "FAILED"
                && let Some((request, issue)) = &self.oura_callback_failure
                && self.last_result["request_id"].as_str() == Some(request.as_str())
            {
                state["callback_diagnostic"] = json!({"provider":selected,"request_id":request,"code":issue.code()});
            }
            state["allowed_actions"] = json!(actions);
            state["allowed_actions"].as_array_mut().unwrap().extend(["QUIT","HISTORY","OBSERVATIONS","SEVEN_DAY_TREND"].map(|v|json!(v)));
            if self.admission.profile().whoop_standing() {
                let connected=self.binding_for("WHOOP").is_some();
                let actions=state["allowed_actions"].as_array_mut().unwrap();
                actions.retain(|a|a!="CREDENTIAL_WHOOP" && a!="END_WHOOP");
                actions.extend(["WHOOP_SAVES","WHOOP_RECEIPT","STANDING_QUERY","STANDING_STOP"].map(|a|json!(a)));
                if connected {actions.push(json!("STANDING_START"));}
            }
            if self.admission.release().app_policy.scoped_foreground_sleep() {
                let whoop_phase = if selected == "WHOOP" { self.phase } else { self.other.phase };
                let actions = state["allowed_actions"].as_array_mut().unwrap();
                actions.retain(|v| !v.as_str().is_some_and(|a| a.starts_with("CREDENTIAL_") || a.starts_with("END_")));
                actions.extend(["WHOOP_SAVES", "WHOOP_RECEIPT", "CANCEL"].map(|a|json!(a)));
                if self.admission.release().app_policy.dual_standing() {
                    actions.push(json!("STANDING_QUERY"));
                    if self.binding_for("OURA").is_some() { actions.extend(["STANDING_START","STANDING_STOP"].map(|a|json!(a))); }
                }
                if self.binding_for("WHOOP").is_some() {
                    actions.extend(["WHOOP_SLEEP_PAUSE","WHOOP_SLEEP_RESUME"].map(|action|json!(action)));
                }
                if self.binding_for("WHOOP").is_some() && !matches!(whoop_phase,"SYNCING"|"CHECKING") {
                    actions.push(json!("WHOOP_SLEEP_CHECK"));
                    if whoop_phase=="CHECKED_NOT_SAVED" {actions.push(json!("WHOOP_SLEEP_SAVE"));}
                }
            }
        }
        if self.admission.release().format==ptds_app::connect_contract::OURA_MOI_PROFILE {
            state["health7"]=json!({"installed":self.health7.installed,"phase":self.health7.phase,"results":self.health7.results,"window":self.health7.window,"production_save_blocker":if self.admission.is_production() && self.health7.installed["standing"]!=true {Some("HEALTH7_SAVE_BASIS_PENDING")}else{None},"carry":false});
            let actions=state["allowed_actions"].as_array_mut().unwrap();
            actions.extend(["HEALTH7_BINDINGS","HEALTH7_INSTALL","HEALTH7_QUERY","HEALTH7_WITHDRAW","CANCEL"].map(|a|json!(a)));
            let storage9=self.health7.results["storage"]["schema"].as_i64().is_some_and(ptds_app::host_contract::is_health_schema);
            if self.health_schema10(){
                actions.extend(["WHOOP_SAVES","WHOOP_RECEIPT","WHOOP_STANDING_QUERY","WHOOP_STANDING_STOP"].map(|a|json!(a)));
                if self.health7.results["local_whoop_current"]==true && self.binding_for("WHOOP").is_some(){actions.push(json!("WHOOP_STANDING_START"));}
            }
            actions.push(json!("OURA_SETUP_CHECK"));
            if self.admission.check_local_whoop_upgrade().is_ok() {
                actions.push(json!("WHOOP_SETUP_PREPARE"));
            }
            if storage9 {
                actions.extend(["WHOOP_LOCAL_BIND","WHOOP_LOCAL_INSTALL","WHOOP_LOCAL_STATUS"].map(|a|json!(a)));
                if self.health7.results["storage"]["schema"]==9 && self.admission.check_local_whoop_upgrade().is_ok() {
                    actions.push(json!("WHOOP_LOCAL_UPGRADE"));
                }
            }
            let installed=self.health7.installed["operation"]=="HEALTH7_INSTALL";
            let check_only=self.health7.installed["check_only"]==true;
            let standing=self.health7.installed["standing"]==true;
            if self.selected()==Some("OURA") && self.connection.is_some(){
                actions.push(json!("HEALTH7_STANDING_BINDINGS"));
                actions.push(json!("HEALTH7_PERSONAL_ENABLE"));
            }
            actions.extend(["OURA_EXPORT_PICK","OURA_EXPORT_QUERY","STANDING_QUERY","STANDING_HISTORY","STANDING_MORE","STANDING_RECEIPT","STANDING_STOP"].map(|action|json!(action)));
            if standing && installed && storage9 && self.binding_for("OURA").is_some() && self.provider_access_ready("OURA").is_ok() {
                actions.push(json!("STANDING_START"));
            }
            if !storage9 && installed && (!self.admission.is_production() || check_only || standing) {
                actions.push(json!("HEALTH7_UPGRADE"));
            }
            if !self.admission.is_production() || standing || self.health7.results["erasure"]["state"]=="CLEANUP_PENDING" {
                if storage9 && self.health7.results["erasable_connections"].as_array().is_some_and(|c|!c.is_empty()) {actions.push(json!("HEALTH7_ERASE"));}
                if matches!(self.health7.results["erasure"]["state"].as_str(),Some("INTENT"|"CLEANUP_PENDING")){actions.push(json!("HEALTH7_RESUME_ERASURE"));}
            }
            if self.selected()==Some("OURA") && self.connection.is_some() && self.auth_request.is_none() && storage9 && installed && !standing {
                if !check_only || self.health7.installed["spent"]!=true {actions.push(json!("HEALTH7_CHECK"));}
                if self.health7.window.is_some() && !self.admission.is_production() && !check_only {actions.push(json!("HEALTH7_SAVE"));}
            }
        }
        state
    }
    fn record_transport_outcome(&mut self, auth: &dyn Authenticator, request: &str, delivered: &Result<TokenResponse>) -> Result<()> {
        use oauth2::TokenResponse as _;
        use ptds_app::connect_contract::{OAuthStage, ScopeClass};
        if auth.provider()=="OURA" && self.admission.release().oura_profile().is_some() {
            let mut diagnostic = auth.oauth_diagnostic().ok_or_else(|| Error::new("PROVIDER_BINDING"))?;
            if let Ok(token) = delivered {
                diagnostic.stage = OAuthStage::TokenResponse;
                diagnostic.token_scope = ScopeClass::classify(token.scopes().into_iter().flatten().map(|s| s.as_str()));
            }
            self.flow.store.record_direct_diagnostic(&self.flow.session, request, diagnostic)?;
        }
        Ok(())
    }

    pub fn authorize(
        &mut self,
        auth: &mut dyn Authenticator,
        vault: &mut dyn Vault,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        if self.selected().is_some_and(|p| p != auth.provider()) { return Err(Error::new("PROVIDER_BINDING")); }
        if self.auth_request.is_some() {
            return Err(Error::new("QUERY_ORIGINAL_AUTH_FIRST"));
        }
        if self.phase == "DELIVERY_UNKNOWN" {
            return Err(Error::new("QUERY_ORIGINAL_REQUEST"));
        }
        if !self.admission.release().app_policy.dual_standing() || self.selected()==Some("WHOOP") {
            self.flow.cancel_check(clock)?;
        }
        self.phase = "AUTHORIZING";
        self.flow
            .store
            .require_owner_access(&self.flow.session, clock)?;
        if cancel() {
            self.phase = "CANCELLED";
            return Err(Error::new("CANCELLED"));
        }
        let binding = Binding {
            context: self.flow.session.context()?.clone(),
            connection_id: ids.next()?,
            generation: "1".into(),
        };
        let request = ids.next()?;
        self.flow.store.connect_token_intent(
            &self.flow.session,
            &request,
            &binding.connection_id,
            &binding.generation,
            "EXCHANGE",
            auth.provider(),
            clock,
        )?;
        self.auth_request = Some(request.clone());
        let delivered = auth.exchange(&self.admission, &binding, &request, cancel);
        self.record_transport_outcome(auth, &request, &delivered)?;
        let token = match delivered {
            Ok(v) => v,
            Err(e) => {
                self.transport_failure(auth,&request,&e,clock)?;
                return Err(e);
            }
        };
        let mut oauth = OAuth::default();
        let status = oauth.accept_token(
            Some(token),
            &binding,
            &mut self.flow.store,
            &self.flow.session,
            &request,
            vault,
            clock,
            cancel,
        );
        match status {
            Ok(status) => {
                self.connection = Some(binding);
                self.last_result = status;
                self.phase = "AUTHORIZED_NOT_SAVED";
                if auth.acknowledge(&request, cancel).is_err() {
                    self.phase = "ACK_PENDING";
                } else {
                    self.auth_request = None;
                }
                Ok(self.state())
            }
            Err(e) => {
                self.phase = "DELIVERY_UNKNOWN";
                Err(e)
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn next_window(&mut self, confirmed_vendor_day: &str, clock: &dyn Clock) -> Result<Window> {
        self.admission.profile().require_health_access()?;
        if self.admission.release().app_policy.dual_standing() && self.selected()!=Some("WHOOP") {
            return Err(Error::new("PROVIDER_BINDING"));
        }
        let binding = self
            .connection
            .as_ref()
            .ok_or_else(|| Error::new("REAUTH_REQUIRED"))?;
        let last = self.flow.store.completed_provider_day(
            &self.flow.session,
            &binding.connection_id,
            &clock.utc(),
        )?;
        ptds_app::connect_contract::foreground_window(confirmed_vendor_day, last.as_deref())
    }
    pub fn check(
        &mut self,
        window: Window,
        transport: &mut dyn Transport,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        if self.admission.profile().is_connection_only() {
            return Err(Error::new("HEALTH_CAPABILITY_NOT_ADMITTED"));
        }
        if self.admission.release().app_policy.scoped_foreground_sleep() && (self.selected()!=Some("WHOOP") || transport.provider()!="WHOOP" || !transport.uses_whoop_v2()) {
            return Err(Error::new("PROVIDER_BINDING"));
        }
        self.flow.cancel_check(clock)?;
        self.access_ready()?;
        self.phase = "CHECK_REQUIRED";
        // A new foreground review explicitly retires any earlier local save grant.
        // It cannot silently reuse or extend the old scope when starting a new window.
        if !self.flow.status()["permission_id"].is_null() {
            self.flow.control("GRANT_REVOKE", review, ids, clock)?;
        }
        let b = self
            .connection
            .as_ref()
            .ok_or_else(|| Error::new("REAUTH_REQUIRED"))?;
        self.flow.store.require_connect_binding(
            &self.flow.session,
            &b.connection_id,
            &b.generation,
            clock,
        )?;
        let result = self.flow.check(
            &b.connection_id,
            &b.generation,
            window,
            transport,
            review,
            ids,
            clock,
            cancel,
        )?;
        self.last_result = result;
        self.phase = "CHECKED_NOT_SAVED";
        Ok(self.state())
    }
    #[allow(clippy::too_many_arguments)]
    pub fn save(
        &mut self,
        window: Window,
        transport: &mut dyn Transport,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        if self.admission.profile().is_connection_only() {
            return Err(Error::new("HEALTH_CAPABILITY_NOT_ADMITTED"));
        }
        if self.admission.release().app_policy.scoped_foreground_sleep() && (self.selected()!=Some("WHOOP") || transport.provider()!="WHOOP" || !transport.uses_whoop_v2()) {
            return Err(Error::new("PROVIDER_BINDING"));
        }
        self.access_ready()?;
        let b = self
            .connection
            .as_ref()
            .ok_or_else(|| Error::new("REAUTH_REQUIRED"))?;
        self.flow
            .allow(&b.connection_id, &b.generation, window, review, ids, clock)?;
        self.phase = "SYNCING";
        match self.flow.sync(transport, ids, clock, cancel) {
            Ok(v) => {
                self.last_result = v;
                self.phase = "COMMITTED";
                Ok(self.state())
            }
            Err(e) => {
                self.phase = if ["UNKNOWN", "DELIVERY_UNKNOWN"].contains(&e.code) {
                    "DELIVERY_UNKNOWN"
                } else {
                    "FAILED"
                };
                Err(e)
            }
        }
    }

    pub fn health7_install(&mut self,raw:&[u8],withdraw:bool,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock)->Result<Value>{
        use ptds_app::{canonical,connect_contract::VerifiedHealth7Grant};
        self.flow.cancel_check(clock)?;self.health7.window=None;
        let verified=VerifiedHealth7Grant::verify(raw,&self.admission)?;
        let raw=std::str::from_utf8(raw).map_err(|_|Error::new("HEALTH7_FORMAT"))?;
        let ctrl=self.flow.store.health7_prepare_control(&self.flow.session,&verified,raw,withdraw,clock)?;
        let mut a=self.flow.session.prepare_profile_action(&ctrl.operation,canonical::value(&ctrl)?,&self.admission.profile(),review,ids,clock)?;
        let result=self.flow.store.health7_control(&self.flow.session,&verified,&mut a,clock)?;
        self.health7_query(clock)?;Ok(result)
    }
    pub fn health9_upgrade(&mut self,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock)->Result<Value>{
        let preview=self.flow.store.health9_upgrade_preview(&self.flow.session,clock)?;
        let mut action=self.flow.session.prepare_profile_action("HEALTH7_UPGRADE",preview,&self.admission.profile(),review,ids,clock)?;
        let result=self.flow.store.health9_upgrade(&self.flow.session,&mut action,clock)?;
        self.health7.window=None;
        self.health7_query(clock)?;
        Ok(result)
    }
    pub fn health9_erase(&mut self,connection:&str,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock)->Result<Value>{
        let preview=self.flow.store.health9_erase_preview(&self.flow.session,connection)?;
        let mut action=self.flow.session.prepare_profile_action("HEALTH7_ERASE",preview,&self.admission.profile(),review,ids,clock)?;
        if self.connection.as_ref().is_some_and(|b|b.connection_id==connection) {self.health7.window=None;}
        self.health7.results=Value::Null;
        let result=self.flow.store.health9_erase(&self.flow.session,connection,&mut action,clock)?;
        self.health7_query(clock)?;
        Ok(result)
    }
    pub fn health9_resume(&mut self,id:&str,clock:&dyn Clock)->Result<Value>{
        let result=self.flow.store.health9_resume(&self.flow.session,id,clock)?;
        self.health7_query(clock)?;
        Ok(result)
    }
    pub fn health7_withdraw(&mut self,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock)->Result<Value>{
        self.flow.cancel_check(clock)?;self.health7.window=None;
        let record=self.flow.store.health7_installed(&self.flow.session,&clock.utc())?.ok_or_else(||Error::new("HEALTH7_REQUIRED"))?;
        let raw=record["control"]["grant_file"].as_str().ok_or_else(||Error::new("HEALTH7_HISTORY"))?.as_bytes();
        self.health7_install(raw,true,review,ids,clock)
    }
    /// Offline metadata/read-audit only, independent from OAuth query and Vault.
    pub fn health7_query(&mut self,clock:&dyn Clock)->Result<Value>{
        self.health7.results=Value::Null;self.health7.installed=Value::Null;
        self.health7.phase="REQUEST_STATUS_UNKNOWN";
        let installed=self.flow.store.health7_installed(&self.flow.session,&clock.utc())?;
        if let Some(v)=installed {
            let control=&v["control"];
            let grant=ptds_app::connect_contract::oura_policy::record_fields(control["grant_file"].as_str().ok_or_else(||Error::new("HEALTH7_HISTORY"))?).map_err(|_|Error::new("HEALTH7_HISTORY"))?;
            let spent=self.flow.store.health7_check_spent(&self.flow.session,v["request_id"].as_str().ok_or_else(||Error::new("HEALTH7_HISTORY"))?,&clock.utc())?;
            self.health7.installed=json!({"request_id":v["request_id"],"operation":control["operation"],"revision":control["control_revision"],"grant_digest":control["grant_digest"],"expires_unix":grant.grant.expires_unix,"check_only":grant.grant.check_only().is_ok(),"standing":grant.grant.standing_connection().is_ok(),"spent":spent});
        }
        let check=self.flow.store.health7_latest(&self.flow.session,"PROVIDER_CHECK",None,&clock.utc())?;
        let saved=self.flow.store.health7_latest(&self.flow.session,"PROVIDER_SYNC",None,&clock.utc())?;
        let storage=self.flow.store.local_storage_version()?;
        let migration=self.flow.store.health9_migration_status(&self.flow.session,&clock.utc())?;
        let connections=self.flow.store.health9_connections(&self.flow.session,&clock.utc())?;
        let erasure=self.flow.store.health9_latest_erasure(&self.flow.session,&clock.utc())?;
        let local_current=match self.flow.store.local_whoop_available(&self.flow.session,clock){
            Ok(v)=>v,Err(e) if matches!(e.code,"WHOOP_SUPPLEMENT_EXPIRED"|"WHOOP_SUPPLEMENT_BINDING"|"RUNTIME_ADMISSION_EXPIRED"|"RUNTIME_ADMISSION_REQUIRED"|"RUNTIME_ACCESS_DISABLED")=>false,Err(e)=>return Err(e),
        };
        self.health7.results=json!({"local_whoop_current":local_current,"check":check,"save":saved,"migration":migration,"erasure":erasure,"storage":storage,"erasable_connections":connections});self.health7.phase="STATUS_AVAILABLE";
        Ok(self.state())
    }
    pub fn health7_cancel(&mut self,clock:&dyn Clock)->Result<()> {
        self.health7.window=None;self.health7.phase="CHECK_REQUIRED";self.flow.cancel_check(clock)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn health7_direct(&mut self,window:Window,save:bool,vault:&dyn Vault,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock,cancel:&dyn Fn()->bool)->Result<Value>{
        if !save {self.health7_cancel(clock)?;}
        self.select_connection("OURA")?;self.access_ready()?;
        if save && self.health7.window.as_ref()!=Some(&window){return Err(Error::new("CHECK_REQUIRED"));}
        let b=self.connection.as_ref().ok_or_else(||Error::new("REAUTH_REQUIRED"))?;
        let admission=self.admission.clone();
        let result=self.flow.health7_run(&admission,b,window.clone(),save,review,ids,clock,cancel,|store,session,access|{
            let token=crate::oura::health7_access_token(b,vault,store,session,access,clock)?;
            crate::connect_auth_transport::Health7Pages::new(admission.clone(),token,access.clone(),clock)
        });
        self.health7.window=if result.is_ok()&&!save {Some(window)}else{None};
        if result.as_ref().err().is_some_and(|error| error.code == "REQUEST_STATUS_UNKNOWN") {
            self.health7.results = Value::Null;
            self.health7.phase = "REQUEST_STATUS_UNKNOWN";
            return result;
        }
        let query=self.health7_query(clock);
        // Unknown audit reads never release a cached success or start a new request.
        query?;result?;Ok(self.state())
    }
    pub fn health7_window(&self)->Result<Window>{self.health7.window.clone().ok_or_else(||Error::new("CHECK_REQUIRED"))}
    pub fn check_direct(
        &mut self,
        window: Window,
        vault: &dyn Vault,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        self.flow.cancel_check(clock)?;
        self.access_ready()?;
        self.phase = "CHECK_REQUIRED";
        let mut pages = self.direct_pages(vault, clock)?;
        self.check(window, &mut pages, review, ids, clock, cancel)
    }
    pub fn save_direct(
        &mut self,
        window: Window,
        vault: &dyn Vault,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let mut pages = self.direct_pages(vault, clock)?;
        self.save(window, &mut pages, review, ids, clock, cancel)
    }
    pub fn provider(&mut self, clock: &dyn Clock) -> Result<String> {
        let b = self
            .connection
            .as_ref()
            .ok_or_else(|| Error::new("REAUTH_REQUIRED"))?;
        self.flow
            .store
            .connect_provider(&self.flow.session, &b.connection_id, &b.generation, clock)
    }
    // Keep each security/interaction port explicit at this host boundary, as in create.
    #[allow(clippy::too_many_arguments)]
    pub fn restore(
        &mut self,
        backup: &Path,
        target: &Path,
        vault: &mut dyn Vault,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        if self.admission.profile().is_connection_only() {
            return Err(Error::new("ASSET_CAPABILITY_NOT_ADMITTED"));
        }
        if self.admission.is_production() {
            return Err(Error::new("RECOVERY_KEY_REQUIRED"));
        }
        let recovery = crate::oura_credentials::synthetic_recovery_key()?;
        self.restore_with_key(backup, target, &recovery, vault, review, ids, clock, cancel)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn restore_with_key(
        &mut self,
        backup: &Path,
        target: &Path,
        recovery: &ptds_sqlite::encryption::DataKey,
        vault: &mut dyn Vault,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let scope = self.flow.store.scope().clone();
        if self.admission.profile().is_connection_only() {
            return Err(Error::new("ASSET_CAPABILITY_NOT_ADMITTED"));
        }
        let raw = crate::oura_assets::read_manifest(&scope, backup, cancel)?;
        let mut action = self.flow.session.prepare_action(
            "RESTORE",
            json!({"target":target,"manifest_sha256":ptds_app::canonical::sha256(&raw)}),
            review,
            ids,
            clock,
        )?;
        let mut attempt = crate::oura_credentials::DataKeyAttempt::new(vault, &scope, target)?;
        let result = ptds_sqlite::Store::restore_encrypted_with_key(
            scope.clone(),
            backup,
            target,
            &self.flow.session,
            &mut action,
            clock,
            cancel,
            recovery,
            || attempt.supply(),
        );
        attempt.finish(result)?;
        drop(attempt);
        let key = crate::oura_credentials::local_data_key(vault, target, false)?;
        let mut restored = Flow::open(scope, target, &key, ids)?;
        let result = (|| {
            let rows = restored.store.page(&restored.session, 0, &clock.utc())?;
            let status = restored
                .store
                .restoration_status(&restored.session, &clock.utc())?;
            if restored
                .store
                .provider_connection(&restored.session, &clock.utc())?
                .is_some()
            {
                return Err(Error::new("RESTORE_ACCOUNT_ISOLATION"));
            }
            Ok(
                json!({"state":"RESTORED_ISOLATED","data":{"rows":rows},"result":{"restoration":status,"target":target},"account_capability_restored":false}),
            )
        })();
        restored.close()?;
        result
    }
    pub fn member_export(&mut self,bytes:Vec<u8>,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock,cancel:&dyn Fn()->bool)->Result<Value>{
        if self.admission.release().format!=ptds_app::connect_contract::OURA_MOI_PROFILE {return Err(Error::new("SOURCE_NOT_ADMITTED"));}
        let candidate=ptds_app::official_oura::parse(bytes,&self.admission.profile().nature)?;
        if let Some(r)=self.flow.store.official_file_receipt(&self.flow.session,Some(&candidate.original.sha256),&clock.utc())?{
            return Ok(json!({"source":"本人官方导出","request":r.request_id,"state":r.status,"unchanged":true}));
        }
        struct FileReview<'a>{review:&'a mut dyn Review,summary:String}
        impl Review for FileReview<'_>{fn confirm(&mut self,op:&str,id:&str,_:&str)->Result<ptds_app::ports::ReviewKind>{
            if op!="SAVE"{return Err(Error::new("BINDING_MISMATCH"));}self.review.confirm("OFFICIAL_FILE_SAVE",id,&self.summary)
        }}
        let steps=candidate.rows.iter().filter(|r|r.metric_id=="ACTIVITY.STEPS").count();
        let mut gate=FileReview{review,summary:json!({"steps":steps,"segments":candidate.rows.len()-steps}).to_string()};
        let id=self.flow.session.ingest(candidate,ids,clock)?;
        let result=(||{let mut save=self.flow.session.prepare_save(&id,&mut gate,clock)?;
            self.flow.store.save(&self.flow.session,&mut save,clock,cancel)})();
        self.flow.session.cancel_preview(&id)?;
        let r=result?;
        Ok(json!({"source":"本人官方导出","request":r.request_id,"state":r.status}))
    }
    pub fn close(self) -> Result<()> {
        self.flow.close()
    }
}

#[derive(Clone, Copy)]
pub struct NativeClock(std::time::Instant);
impl Default for NativeClock {
    fn default() -> Self {
        Self(std::time::Instant::now())
    }
}
impl Clock for NativeClock {
    fn oura_zone(&self) -> Result<String> { ptds_app::oura_calendar::mac_zone() }
    fn millis(&self) -> u64 {
        self.0.elapsed().as_millis().try_into().unwrap_or(u64::MAX)
    }
    fn utc(&self) -> String {
        ptds_app::connect_contract::utc_now().unwrap_or_default()
    }
}
pub struct NativeIds;
impl Ids for NativeIds {
    fn next(&self) -> Result<String> {
        let mut b = [0; 16];
        getrandom::fill(&mut b).map_err(|_| Error::new("RANDOM_UNAVAILABLE"))?;
        Ok(ptds_app::connect_contract::hex(&b))
    }
}
