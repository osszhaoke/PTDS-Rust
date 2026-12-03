//! Recover the original connection request and read versioned local assets.
use super::*;

impl ConnectService {
    pub fn query(&mut self, clock: &dyn Clock) -> Result<Value> {
        if self.admission.profile().is_connection_only() {
            return self.query_connection(clock);
        }
        self.last_result = self.flow.query(clock)?;
        self.phase = match self.last_result["state"].as_str() {
            Some("COMMITTED") => "COMMITTED",
            Some("PENDING") => "PENDING",
            Some("FAILED") => "FAILED",
            Some("INTERRUPTED") => "INTERRUPTED",
            Some("ABSENT_CONFIRMED") => "NO_REQUEST",
            _ => "DELIVERY_UNKNOWN",
        };
        Ok(self.state())
    }

    fn query_connection(&mut self, clock: &dyn Clock) -> Result<Value> {
        self.last_result = Value::Null;
        self.phase = "REQUEST_STATUS_UNKNOWN";
        let result = self.flow.store.connection_attempt_for(&self.flow.session, self.selected(), false, &clock.utc())?
            .unwrap_or(Value::Null);
        if let Some(binding) = &self.connection {
            match self.flow.store.require_connect_binding(&self.flow.session, &binding.connection_id,
                &binding.generation, clock) {
                Ok(()) => (),
                Err(e) if matches!(e.code, "RUNTIME_ADMISSION_REQUIRED" | "RUNTIME_ACCESS_DISABLED" | "CONNECT_TOKEN_REQUIRED" | "CONNECT_PROFILE_CHANGED") => self.connection = None,
                Err(e) => return Err(e),
            }
        }
        if self.selected().is_some() {
            self.auth_request=if Self::unresolved(&result){result["request_id"].as_str().map(str::to_owned)}else{None};
            if result["state"]!="PUBLISHED"{self.connection=None;}
        }
        self.phase = match result["state"].as_str() {
            _ if result["local_handling"]=="ENDED"=>"REAUTH_REQUIRED",
            Some("PUBLISHED") if result["connection_state"] == "DISCONNECTED" => "DISCONNECTED",
            Some("PUBLISHED") if self.connection.is_some() => "AUTHORIZED_NOT_SAVED",
            Some("PUBLISHED") => "REAUTH_REQUIRED",
            Some("PENDING") => "PENDING",
            Some("FAILED") => "FAILED",
            Some("INTERRUPTED") => "INTERRUPTED",
            None => "NO_REQUEST",
            _ => "DELIVERY_UNKNOWN",
        };
        self.last_result = result;
        let mut state = self.state();
        if self.admission.profile().is_connection_only() {
            state["local_assets"] = self.flow.store.connection_asset_presence(&self.flow.session, &clock.utc())?;
        }
        Ok(state)
    }
    /// Reconcile only the original provider-bound receipt and its local credential.
    /// This path never constructs an OAuth client or resends single-use material.
    pub fn query_direct(&mut self,vault:&dyn Vault,clock:&dyn Clock)->Result<Value> {
        let provider=self.selected().ok_or_else(||Error::new("LOCAL_OAUTH_REQUIRED"))?;
        let q=self.query_connection(clock)?;
        if self.last_result["state"]=="PUBLISHED" && self.last_result["connection_state"]!="DISCONNECTED" {
            self.connection=None;
            self.phase="REAUTH_REQUIRED";
            if self.admission.provider(provider,ptds_app::connect_contract::unix(clock)?).is_ok() ||
                provider=="WHOOP" && self.flow.store.local_whoop_available(&self.flow.session,clock)? {
                let expected=&self.last_result;
                self.auth_request=Some(expected["request_id"].as_str().ok_or_else(||Error::new("CREDENTIAL_BINDING"))?.to_owned());
                self.phase="REQUEST_STATUS_UNKNOWN";
                let binding=Self::verified_connection(&mut self.flow,vault,Some(provider),clock)?;
                if let Some(b)=binding {
                    if expected["connection_id"]!=b.connection_id || expected["connection_generation"]!=b.generation {return Err(Error::new("CREDENTIAL_BINDING"));}
                    self.connection=Some(b);self.phase="AUTHORIZED_NOT_SAVED";
                } else {self.phase="REAUTH_REQUIRED";}
                self.auth_request=None;
            }
        }
        let mut state=self.state();state["local_assets"]=q["local_assets"].clone();Ok(state)
    }
    pub fn end_direct(&mut self,review:&mut dyn Review,clock:&dyn Clock,cancel:&dyn Fn()->bool)->Result<Value> {
        let provider=self.selected().ok_or_else(||Error::new("LOCAL_OAUTH_REQUIRED"))?;
        let id=self.auth_request.as_deref().ok_or_else(||Error::new("REQUEST_UNKNOWN"))?;
        if self.last_result["request_id"]!=id || self.last_result["state"]!="DELIVERY_UNKNOWN"{return Err(Error::new("QUERY_ORIGINAL_AUTH_FIRST"));}
        let result=self.flow.store.end_direct_attempt(&self.flow.session,provider,id,review,clock,cancel)?;
        self.auth_request=None;self.connection=None;self.phase="REAUTH_REQUIRED";self.last_result=result;Ok(self.state())
    }
    pub fn replace_local_secret(&mut self,vault:&mut dyn Vault,review:&mut dyn Review,ids:&dyn Ids,
        clock:&dyn Clock,cancel:&dyn Fn()->bool,input:impl FnOnce()->Result<crate::oura_credentials::Secret>)->Result<Value> {
        let provider=self.selected().ok_or_else(||Error::new("LOCAL_OAUTH_REQUIRED"))?;
        self.flow.store.require_owner_access(&self.flow.session,clock)?;
        let app=self.admission.provider(provider,ptds_app::connect_contract::unix(clock)?)?;
        let context=self.flow.session.context()?;
        let summary=json!({"provider":provider,"client_id":app.client_id,"configuration":self.admission.digest(),
            "installation":self.admission.installation(),"space":context.space,"branch":context.branch,"purpose":"LOCAL_APP_SECRET/1"});
        if cancel(){return Err(Error::new("CANCELLED"));}
        review.confirm("REPLACE_APPLICATION_CREDENTIAL",&ids.next()?,&summary.to_string())?;
        if cancel(){return Err(Error::new("CANCELLED"));}
        let secret=input()?;
        self.flow.store.require_owner_access(&self.flow.session,clock)?;
        crate::connect_local::LocalOAuth::write_application_secret(&self.admission,provider,&secret,vault,clock,cancel)?;
        let mut state=self.state();state["credential_update"]=json!({"provider":provider,"status":"VERIFIED"});Ok(state)
    }
    /// Original auth intent recovery is explicit; it never repeats code exchange
    /// or refresh. Store terminal unknown remains terminal and requires new login.
    pub fn query_auth(
        &mut self,
        auth: &mut dyn Authenticator,
        vault: &mut dyn Vault,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        if self.selected().is_some_and(|p| p != auth.provider()) { return Err(Error::new("PROVIDER_BINDING")); }

        let Some(request) = self.auth_request.clone() else {
            return self.query(clock);
        };
        if self.admission.profile().is_connection_only() {
            self.last_result = Value::Null;
            self.phase = "REQUEST_STATUS_UNKNOWN";
        }
        let local = self
            .flow
            .store
            .request_status(&self.flow.session, &request, &clock.utc())?;
        if local["kind"] != "PROVIDER_TOKEN" {
            return Err(Error::new("REQUEST_CONFLICT"));
        }
        // Local outcome remains readable when the service can no longer be contacted.
        if self.admission.profile().is_connection_only() {
            match self.flow.store.require_owner_access(&self.flow.session, clock) {
                Err(e) if matches!(e.code, "RUNTIME_ACCESS_DISABLED" | "RUNTIME_ADMISSION_REQUIRED") => return self.query(clock),
                Err(e) => return Err(e),
                Ok(()) => (),
            }
        }
        let state = local["state"]
            .as_str()
            .ok_or_else(|| Error::new("REQUEST_UNKNOWN"))?;
        if state == "PUBLISHED" {
            let selected = self.selected();
            let binding = Self::verified_connection(&mut self.flow, vault, selected, clock)?
                .ok_or_else(|| Error::new("CREDENTIAL_MISSING"))?;
            if local["connection_id"] != binding.connection_id
                || local["connection_generation"] != binding.generation
            {
                return Err(Error::new("CREDENTIAL_BINDING"));
            }
            // Local publication is authoritative even after the bounded server
            // tombstone expires. Do not claim remote ACK or replay the exchange.
            let ack = match auth.acknowledge(&request, cancel) {
                Ok(()) => "ACKED",
                Err(e) if e.code == "ATTEMPT_EXPIRED_OR_UNKNOWN" => "EXPIRED_OR_UNKNOWN",
                Err(e) => return Err(e),
            };
            self.connection = Some(binding);
            self.auth_request = None;
            self.last_result = local;
            self.phase = "AUTHORIZED_NOT_SAVED";
            let mut result = self.state();
            result["service_delivery_ack"] = json!(ack);
            return Ok(result);
        }
        if state == "PENDING" {
            let remote = auth.status(&request, cancel)?;
            if remote["state"]=="CANCELLED" && remote["denied_before_exchange"]==true
                && remote["delivery_digest"].is_null() {
                self.flow.store.provider_token_finish(&self.flow.session,&request,"FAILED",clock)?;
                self.last_result=self.flow.store.request_status(&self.flow.session,&request,&clock.utc())?;
                self.auth_request=None;
                self.phase="CANCELLED";
                return Ok(self.state());
            }
            if remote["state"] == "DELIVERY_READY" {
                let binding = Binding {
                    context: self.flow.session.context()?.clone(),
                    connection_id: local["connection_id"]
                        .as_str()
                        .ok_or_else(|| Error::new("CREDENTIAL_BINDING"))?
                        .into(),
                    generation: local["connection_generation"]
                        .as_str()
                        .ok_or_else(|| Error::new("CREDENTIAL_BINDING"))?
                        .into(),
                };
                let token = auth.resume(&request, cancel)?;
                self.last_result = OAuth::default().accept_token(
                    Some(token),
                    &binding,
                    &mut self.flow.store,
                    &self.flow.session,
                    &request,
                    vault,
                    clock,
                    cancel,
                )?;
                self.connection = Some(binding);
                self.phase = "AUTHORIZED_NOT_SAVED";
                if auth.acknowledge(&request, cancel).is_ok() {
                    self.auth_request = None;
                } else {
                    self.phase = "ACK_PENDING";
                }
                return Ok(self.state());
            }
            if ["CHALLENGE", "PREPARED", "EXCHANGING", "REFRESH_IN_FLIGHT"]
                .contains(&remote["state"].as_str().unwrap_or(""))
            {
                self.phase = "PENDING";
                self.last_result = local;
                return Ok(self.state());
            }
            self.flow.store.provider_token_finish(
                &self.flow.session,
                &request,
                "DELIVERY_UNKNOWN",
                clock,
            )?;
        }
        self.last_result =
            self.flow
                .store
                .request_status(&self.flow.session, &request, &clock.utc())?;
        self.auth_request = None;
        self.phase = "REAUTH_REQUIRED";
        Ok(self.state())
    }
    pub fn auth_query_pending(&self) -> bool {
        self.auth_request.is_some()
    }
    pub fn auth_query_needs_client(&self, clock: &dyn Clock) -> Result<bool> {
        if !self.auth_query_pending() || !self.admission.profile().is_connection_only() {
            return Ok(self.auth_query_pending());
        }
        match self.flow.store.require_owner_access(&self.flow.session, clock) {
            Ok(()) => Ok(true),
            Err(e) if matches!(e.code, "RUNTIME_ACCESS_DISABLED" | "RUNTIME_ADMISSION_REQUIRED") => Ok(false),
            Err(e) => Err(e),
        }
    }
    pub fn history(&mut self, clock: &dyn Clock) -> Result<Value> {
        self.history_offset = 0;
        self.history_page(clock)
    }
    pub fn history_filtered(&mut self, filters: Value, clock: &dyn Clock) -> Result<Value> {
        // Validate/read first; invalid queries cannot mutate the retained query snapshot.
        let page = self.flow.store.observation_page(&self.flow.session, 0, &filters, false, &clock.utc())?;
        self.history_filters = filters;
        self.history_offset = 0;
        Ok(page)
    }
    pub fn history_next(&mut self, clock: &dyn Clock) -> Result<Value> {
        let next = self.history_offset.checked_add(200).ok_or_else(|| Error::new("LIMIT_EXCEEDED"))?;
        self.read_history(next, clock)
    }
    pub fn history_previous(&mut self, clock: &dyn Clock) -> Result<Value> {
        self.read_history(self.history_offset.saturating_sub(200), clock)
    }
    fn read_history(&mut self, offset: u64, clock: &dyn Clock) -> Result<Value> {
        let page = self.flow.store.observation_page(&self.flow.session, offset,
            &self.history_filters, false, &clock.utc())?;
        self.history_offset = page["offset"].as_str().and_then(|s| s.parse().ok())
            .ok_or_else(|| Error::new("STORAGE_CORRUPT"))?;
        Ok(page)
    }
    pub fn history_page(&mut self, clock: &dyn Clock) -> Result<Value> {
        self.read_history(self.history_offset, clock)
    }
    /// Two independent bounded current-input pages; history navigation cannot change these.
    pub fn observations(&mut self, navigation: Option<(&str, bool)>, clock: &dyn Clock) -> Result<Value> {
        let metrics = ["ACTIVITY.STEPS", "SLEEP.PERIOD_DURATION"];
        let mut offsets = self.observation_offsets;
        if let Some((metric, next)) = navigation {
            let i = metrics.iter().position(|m| *m == metric).ok_or_else(|| Error::new("INVALID_QUERY"))?;
            offsets[i] = if next { offsets[i].checked_add(200).ok_or_else(|| Error::new("LIMIT_EXCEEDED"))? }
                else { offsets[i].saturating_sub(200) };
        }
        let mut pages = json!({});
        for (i, metric) in metrics.iter().enumerate() {
            let page = self.flow.store.observation_page(&self.flow.session, offsets[i],
                &json!({"metric":metric}), true, &clock.utc())?;
            offsets[i] = page["offset"].as_str().and_then(|s| s.parse().ok())
                .ok_or_else(|| Error::new("STORAGE_CORRUPT"))?;
            pages[*metric] = page;
        }
        // Reads are individually audited; never combine pages from different data versions.
        if pages[metrics[0]]["data_revision"] != pages[metrics[1]]["data_revision"] {
            return Err(Error::new("STALE"));
        }
        self.observation_offsets = offsets;
        Ok(pages)
    }
}
