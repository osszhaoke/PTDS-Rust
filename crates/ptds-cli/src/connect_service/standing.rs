//! Standing instructions, source-specific receipt and transport selection.
use super::*;

/// The Store owner retains the reviewed operation; a worker receives only the
/// corresponding fetch plan and the transport bound to the selected release.
pub struct WhoopForeground {
    plan: ptds_app::provider_api::FetchPlan,
    review: Option<ptds_app::access::Action>,
    pause_revision: i64,
}
impl WhoopForeground {
    pub fn plan(&self) -> &ptds_app::provider_api::FetchPlan { &self.plan }
}

impl ConnectService {
    pub fn begin_dual_whoop(&mut self, save:bool, window:Window, vault:&dyn Vault, review:&mut dyn Review,
        ids:&dyn Ids, clock:&dyn Clock) -> Result<(WhoopForeground, crate::connect_auth_transport::WhoopSleepPages)> {
        if !self.admission.release().app_policy.scoped_foreground_sleep() {
            return Err(Error::new("PROVIDER_NOT_AVAILABLE"));
        }
        self.select_connection("WHOOP")?;
        self.access_ready()?;
        if save && self.phase!="CHECKED_NOT_SAVED"{return Err(Error::new("CHECK_REQUIRED"));}
        let binding=self.connection.as_ref().ok_or_else(||Error::new("REAUTH_REQUIRED"))?;
        let (id,generation)=(binding.connection_id.clone(),binding.generation.clone());
        self.flow.store.require_connect_binding(&self.flow.session,&id,&generation,clock)?;
        let pause_revision = self.flow.store.whoop_sleep_revision(&self.flow.session, &id)?;
        let pending = if save {
            self.flow.allow(&id,&generation,window,review,ids,clock)?;
            let plan=self.flow.prepare_foreground_save(ids,clock)?;
            WhoopForeground{plan,review:None,pause_revision}
        } else {
            self.flow.cancel_check(clock)?;
            if !self.flow.status()["permission_id"].is_null(){self.flow.control("GRANT_REVOKE",review,ids,clock)?;}
            let (review,plan)=self.flow.prepare_check(&id,&generation,window,review,ids,clock)?;
            WhoopForeground{plan,review:Some(review),pause_revision}
        };
        let started = self.flow.store.day_provider_attempt(&self.flow.session, &pending.plan, "WHOOP",
            &[ptds_app::provider_api::Collection::Sleep], None, clock);
        let pages = match started.and_then(|()| self.whoop_sleep_transport(vault, clock)) {
            Ok(pages) => pages,
            Err(error) => {
                self.flow.store.end_whoop_failure(&self.flow.session, &pending.plan, save, &error, clock)?;
                return Err(error);
            }
        };
        self.phase=if save {"SYNCING"} else {"CHECKING"};
        Ok((pending,pages))
    }

    pub fn finish_dual_whoop(&mut self, pending:WhoopForeground, result:Result<ptds_app::provider_api::CompleteWindow>,
        ids:&dyn Ids, clock:&dyn Clock, cancel:&dyn Fn()->bool) -> Result<Value> {
        if !self.admission.release().app_policy.scoped_foreground_sleep() {return Err(Error::new("PROVIDER_NOT_AVAILABLE"));}
        let was_save=pending.review.is_none();
        let id=pending.plan.request_id.clone();
        // Retire only this original request. A newer CHECK or a resumed card owns its own state.
        let stale = match self.binding_for("WHOOP") {
            None => Some(Error::new("REAUTH_REQUIRED")),
            Some(b) if b.context != pending.plan.context || b.connection_id != pending.plan.connection_id
                || b.generation != pending.plan.connection_generation => Some(Error::new("PROVIDER_BINDING")),
            Some(_) => match self.flow.store.whoop_sleep_revision(&self.flow.session, &pending.plan.connection_id) {
                Ok(current) if current != pending.pause_revision => Some(Error::new("CANCELLED")),
                Err(error) if error.code == "WHOOP_SLEEP_PAUSED" => Some(error),
                Err(error) => return Err(error),
                Ok(_) => None,
            },
        };
        if let Some(error) = stale {
            self.flow.store.end_whoop_failure(&self.flow.session, &pending.plan, was_save, &error, clock)?;
            return Err(error);
        }
        let local = (|| {
            if cancel(){return Err(Error::new("CANCELLED"));}
            self.flow.store.require_connect_binding(&self.flow.session,&pending.plan.connection_id,&pending.plan.connection_generation,clock)?;
            let complete=result?;
            if complete.provider()!="WHOOP" || complete.plan()!=&pending.plan {return Err(Error::new("PROVIDER_BINDING"));}
            let unchanged=self.flow.store.whoop_window_unchanged(&self.flow.session,&complete)?;
            Ok((complete,unchanged))
        })();
        let unchanged=matches!(&local,Ok((_,true)));
        let outcome = match (local,pending.review) {
            (Ok((batch,_)),Some(mut action))=>{
                self.flow.complete_check(&mut action,&batch,clock).and_then(|result| {
                    self.flow.store.day_provider_checked(&self.flow.session,&batch,unchanged,clock)?;
                    if unchanged {self.flow.cancel_check(clock)?;} Ok(result)
                })
            },
            (Ok((batch,true)),None)=>self.flow.store.finish_unchanged_whoop(&self.flow.session,&batch,clock),
            (Ok((batch,false)),None)=>{
                // The reviewed foreground request has its original number on
                // disk already; take the publication slot only after all pages arrive.
                match self.flow.store.provider_admit(&self.flow.session,&pending.plan,clock) {
                    Ok(status) if status["state"]=="PENDING"=>self.flow.store.provider_commit(&self.flow.session,&batch,ids,clock,cancel),
                    Ok(status) if status["state"]=="COMMITTED"=>Ok(status),
                    Ok(_)=>Err(Error::new("QUERY_ORIGINAL_REQUEST")),
                    Err(error)=>Err(error),
                }
            }
            (Err(error),_)=>Err(error),
        };
        if let Err(error) = &outcome
            && !matches!(error.code, "UNKNOWN" | "DELIVERY_UNKNOWN" | "QUERY_ORIGINAL_REQUEST") {
            self.flow.store.end_whoop_failure(&self.flow.session, &pending.plan, was_save, error, clock)?;
        }
        let phase=match &outcome {
            Ok(_) if unchanged=>"UNCHANGED",
            Ok(_) if was_save=>"COMMITTED", Ok(_)=>"CHECKED_NOT_SAVED",
            Err(e) if matches!(e.code,"UNKNOWN"|"DELIVERY_UNKNOWN")=>"DELIVERY_UNKNOWN",
            Err(e) if e.code=="CANCELLED"=>"CANCELLED", Err(_)=>"FAILED"
        };
        let last=outcome.as_ref().cloned().unwrap_or_else(|_|json!({"request_id":id,"state":phase}));
        let connected=self.binding_for("WHOOP").is_some();
        if self.selected()==Some("WHOOP"){if connected {self.phase=phase;} self.last_result=last;}
        else {if connected {self.other.phase=phase;} self.other.result=last;}
        outcome.map(|_|self.state())
    }

    pub fn standing_provider(&self) -> &'static str {
        if self.admission.profile().whoop_standing() { "WHOOP" } else { "OURA" }
    }
    pub fn standing_control(&mut self, enable:bool,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock)->Result<Value>{
        if !self.standing_host(){return Err(Error::new("STANDING_PROFILE_REQUIRED"));}
        let binding=if enable {
            let provider=self.standing_provider();
            self.provider_access_ready(provider)?;
            let b=self.binding_for(provider).ok_or_else(||Error::new("REAUTH_REQUIRED"))?;
            Some((b.connection_id.clone(),b.generation.clone()))
        }else{None};
        self.flow.standing_control(binding.as_ref().map(|(id,generation)|(id.as_str(),generation.as_str())),review,ids,clock)
    }
    pub fn local_whoop_control(&mut self,enable:bool,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock)->Result<Value>{
        if !self.flow.store.local_storage_version()?["schema"].as_i64().is_some_and(ptds_app::host_contract::is_dual_schema) {return Err(Error::new("WHOOP_LOCAL_SCHEMA_REQUIRED"));}
        let binding=if enable {
            if !self.flow.store.local_whoop_available(&self.flow.session,clock)?{return Err(Error::new("WHOOP_SUPPLEMENT_REQUIRED"));}
            let b=self.binding_for("WHOOP").ok_or_else(||Error::new("REAUTH_REQUIRED"))?;
            Some((b.connection_id.clone(),b.generation.clone()))
        } else { None };
        let control=self.flow.store.standing_scope_for(&self.flow.session,"WHOOP",binding.as_ref().map(|(id,g)|(id.as_str(),g.as_str())),clock)?;
        let mut action=self.flow.session.prepare_action(if enable{"GRANT_START"}else{"GRANT_REVOKE"},ptds_app::canonical::value(&control)?,review,ids,clock)?;
        self.flow.store.standing_apply(&self.flow.session,&mut action,clock)
    }
    pub fn standing_history_from(&mut self, provider:&str, year:u64, review:&mut dyn Review, ids:&dyn Ids, clock:&dyn Clock)->Result<Value>{
        self.standing_range(provider,&format!("{year:04}-01-01"),review,ids,clock)
    }
    pub fn standing_range(&mut self,provider:&str,choice:&str,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock)->Result<Value>{
        self.provider_access_ready(provider)?;
        let scope=self.flow.store.history_scope(&self.flow.session,provider,choice,clock)?;
        let mut action=self.flow.session.prepare_action("GRANT_START",ptds_app::canonical::value(&scope)?,review,ids,clock)?;
        self.flow.store.standing_apply(&self.flow.session,&mut action,clock)
    }
    pub fn standing_fetch(&mut self,vault:&dyn Vault,ids:&dyn Ids,clock:&dyn Clock)
        ->Result<(Vec<ptds_app::provider_api::FetchPlan>,crate::connect_auth_transport::DirectPages)>{
        if !self.admission.profile().is_standing(){return Err(Error::new("STANDING_PROFILE_REQUIRED"));}
        let plans=self.flow.store.standing_plans(&self.flow.session,ids,clock)?;
        let first=plans.first().ok_or_else(||Error::new("STANDING_BINDING"))?;
        let binding=Binding{context:first.context.clone(),connection_id:first.connection_id.clone(),generation:first.connection_generation.clone()};
        Ok((plans,self.pages_for_binding(&binding,vault,clock,Some("OURA"))?))
    }
    pub fn standing_oura_pages(&mut self,plan:&ptds_app::provider_api::FetchPlan,vault:&dyn Vault,clock:&dyn Clock)
        ->Result<crate::connect_auth_transport::DirectPages>{
        let binding=Binding{context:plan.context.clone(),connection_id:plan.connection_id.clone(),generation:plan.connection_generation.clone()};
        self.pages_for_binding(&binding,vault,clock,Some("OURA"))
    }

    pub fn standing_whoop_fetch(&mut self, vault:&dyn Vault, ids:&dyn Ids, clock:&dyn Clock)
        -> Result<(ptds_app::provider_api::FetchPlan, crate::connect_auth_transport::WhoopSleepPages)> {
        let local=self.flow.store.local_whoop_available(&self.flow.session,clock)?;
        if !local && !self.admission.profile().whoop_standing(){return Err(Error::new("STANDING_PROFILE_REQUIRED"));}
        let mut plans=self.flow.store.standing_plans_for(&self.flow.session,"WHOOP",ids,clock)?;
        if plans.len()!=1 {return Err(Error::new("STANDING_BINDING"));}
        let plan=plans.pop().ok_or_else(|| Error::new("STANDING_BINDING"))?;
        let binding=Binding{context:plan.context.clone(),connection_id:plan.connection_id.clone(),generation:plan.connection_generation.clone()};
        let calendar=crate::connect_auth_transport::WhoopCalendar::Iana(clock.oura_zone()?);
        let pages=if local {
            let (bearer,access)=crate::oura::local_whoop_bearer(&plan,vault,&mut self.flow.store,&self.flow.session,clock)?;
            crate::connect_auth_transport::DirectPages::from_local_whoop(self.admission.clone(),bearer,access)?
        }else{self.pages_for_binding(&binding,vault,clock,Some("WHOOP"))?};
        Ok((plan,crate::connect_auth_transport::WhoopSleepPages{pages,binding,account:None,calendar}))
    }
    pub fn standing_needs_supplement(&self)->bool { self.admission.release().format==ptds_app::connect_contract::OURA_MOI_PROFILE }
    pub fn standing_host(&self)->bool {
        self.admission.profile().is_standing() || self.admission.profile().whoop_standing() || self.admission.release().format==ptds_app::connect_contract::OURA_MOI_PROFILE
    }
    pub fn standing_health_source(&mut self,plan:&ptds_app::provider_api::FetchPlan,vault:&dyn Vault,clock:&dyn Clock)
        ->Result<(RuntimeAdmission,crate::oura::Health7Bearer,ptds_sqlite::Health7Access)> {
        let access=self.flow.store.standing_access(&self.flow.session,plan,clock)?;
        let binding=Binding{context:plan.context.clone(),connection_id:plan.connection_id.clone(),generation:plan.connection_generation.clone()};
        let token=crate::oura::health7_access_token(&binding,vault,&mut self.flow.store,&self.flow.session,&access,clock)?;
        Ok((self.admission.clone(),token,access))
    }
    pub fn engineering_whoop_sleep_pages(&mut self, vault: &dyn Vault, clock: &dyn Clock,
        expected_account: i64, offset: &str) -> Result<crate::connect_auth_transport::WhoopSleepPages> {
        if self.admission.is_production() || expected_account <= 0 || self.provider(clock)? != "WHOOP" {
            return Err(Error::new("PROVIDER_NOT_AVAILABLE"));
        }
        ptds_app::time_profile::offset(offset)?;
        let held = self.connection.as_ref().ok_or_else(|| Error::new("REAUTH_REQUIRED"))?;
        let binding = Binding { context: held.context.clone(), connection_id: held.connection_id.clone(), generation: held.generation.clone() };
        let pages = self.direct_pages(vault,clock)?;
        Ok(crate::connect_auth_transport::WhoopSleepPages { pages, binding, account: Some(expected_account),
            calendar: crate::connect_auth_transport::WhoopCalendar::FixedOffset(offset.into()) })
    }

    pub fn whoop_sleep_enabled(&self) -> bool {
        self.health_schema10() || self.admission.release().app_policy.whoop_broker() || !self.admission.is_production() && (self.admission.release().format=="PTDS-CONNECT-RELEASE/1" || self.admission.release().app_policy.dual_standing()) &&
            self.admission.release().app_policy.app.providers.iter().any(|p|p.id=="WHOOP" &&
                p.status=="SYNTHETIC_AVAILABLE" && p.collections==["sleep"] && p.scopes==["offline","read:sleep"])
    }

    pub fn whoop_sleep_info(&mut self, request:Option<&str>, clock:&dyn Clock)->Result<Value>{
        if !self.whoop_sleep_enabled(){return Err(Error::new("PROVIDER_NOT_AVAILABLE"));}
        let connected = if self.admission.release().app_policy.provider_scoped_connections() {
            self.binding_for("WHOOP").is_some()
        } else { self.connection.is_some() && self.provider(clock)?=="WHOOP" };
        let (paused,attempt) = match self.binding_for("WHOOP") {
            Some(b) if self.health_schema10() || self.admission.profile().whoop_standing() => (false,self.flow.store.latest_sleep_attempt(&self.flow.session,&b.connection_id)?),
            Some(b) if self.admission.release().app_policy.scoped_foreground_sleep() =>
                (self.flow.store.whoop_sleep_paused(&self.flow.session,&b.connection_id)?,
                 self.flow.store.latest_sleep_attempt(&self.flow.session,&b.connection_id)?),
            _ => (false,None),
        };
        let active = self.binding_for("WHOOP").filter(|_| connected).map(|b|b.connection_id.clone());
        let mut view = self.flow.store.whoop_sleep_history_view(&self.flow.session,request,active.as_deref(),&clock.utc())?;
        view["connected"] = json!(connected);
        view["paused"] = json!(paused);
        view["last_attempt"] = json!(attempt);
        Ok(view)
    }

    pub fn record_sleep_attempt(&mut self,code:&str,clock:&dyn Clock)->Result<()> {
        let Some(b)=self.binding_for("WHOOP") else {return Ok(())};
        let (id,generation)=(b.connection_id.clone(),b.generation.clone());
        self.flow.store.record_sleep_attempt(&self.flow.session,&id,&generation,code,clock)
    }

    pub fn set_sleep_pause(&mut self,pause:bool,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock)->Result<Value> {
        if !self.admission.release().app_policy.scoped_foreground_sleep(){return Err(Error::new("PROVIDER_NOT_AVAILABLE"));}
        let b=self.binding_for("WHOOP").ok_or_else(||Error::new("REAUTH_REQUIRED"))?;
        let (id,generation)=(b.connection_id.clone(),b.generation.clone());
        let mut action=self.flow.session.prepare_action(if pause {"GRANT_PAUSE"} else {"GRANT_RESUME"},
            json!({"provider":"WHOOP","purpose":"FOREGROUND_SLEEP","connection":id,"generation":generation}),review,ids,clock)?;
        self.flow.store.change_whoop_sleep_pause(&self.flow.session,&mut action,&id,&generation,pause,clock)?;
        self.forget_sleep_check();
        let next=if pause {"PAUSED"} else {"REOPENED_NO_SAVE_PERMISSION"};
        if self.selected()==Some("WHOOP"){self.phase=next;}else{self.other.phase=next;}
        // Resuming never restores a previous foreground save confirmation.
        self.flow.cancel_check(clock)?;
        let mut state=self.state();
        state["whoop_sleep"]=self.whoop_sleep_info(None,clock)?;
        Ok(state)
    }

    /// The connection binding comes from the Store; the UI never supplies a token, endpoint or account.
    pub fn whoop_sleep_transport(&mut self, vault:&dyn Vault, clock:&dyn Clock)
        ->Result<crate::connect_auth_transport::WhoopSleepPages> {
        if !self.whoop_sleep_enabled() || self.provider(clock)?!="WHOOP" {return Err(Error::new("PROVIDER_NOT_AVAILABLE"));}
        let held=self.connection.as_ref().ok_or_else(|| Error::new("REAUTH_REQUIRED"))?;
        let binding=Binding{context:held.context.clone(),connection_id:held.connection_id.clone(),generation:held.generation.clone()};
        let calendar=crate::connect_auth_transport::WhoopCalendar::Iana(clock.oura_zone()?);
        Ok(crate::connect_auth_transport::WhoopSleepPages{pages:self.direct_pages(vault,clock)?,binding,account:None,calendar})
    }

    pub fn direct_pages(
        &mut self,
        vault: &dyn Vault,
        clock: &dyn Clock,
    ) -> Result<crate::connect_auth_transport::DirectPages> {
        if self.admission.profile().whoop_standing() || self.admission.profile().is_standing() && !(self.admission.release().app_policy.dual_standing() && self.selected()==Some("WHOOP")) {
            return Err(Error::new("STANDING_INSTRUCTION_REQUIRED"));
        }
        self.bound_pages(vault,clock)
    }
    pub(super) fn bound_pages(&mut self,vault:&dyn Vault,clock:&dyn Clock)->Result<crate::connect_auth_transport::DirectPages>{
        let binding = self
            .connection
            .as_ref()
            .ok_or_else(|| Error::new("REAUTH_REQUIRED"))?;
        let binding=Binding{context:binding.context.clone(),connection_id:binding.connection_id.clone(),generation:binding.generation.clone()};
        self.pages_for_binding(&binding,vault,clock,self.selected())
    }
    fn pages_for_binding(&mut self,binding:&Binding,vault:&dyn Vault,clock:&dyn Clock,expected:Option<&str>)->Result<crate::connect_auth_transport::DirectPages>{
        self.flow.store.require_connect_binding(
            &self.flow.session,
            &binding.connection_id,
            &binding.generation,
            clock,
        )?;
        let provider = self.flow.store.connect_provider(
            &self.flow.session,
            &binding.connection_id,
            &binding.generation,
            clock,
        )?;
        if expected.is_some_and(|id|provider!=id) {return Err(Error::new("PROVIDER_BINDING"));}
        let token = crate::oura::access_token(binding,vault,&mut self.flow.store,&self.flow.session,clock)?;
        crate::connect_auth_transport::DirectPages::from_connection(self.admission.clone(), token, &provider)
    }
}
