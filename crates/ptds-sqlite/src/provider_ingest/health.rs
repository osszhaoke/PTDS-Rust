//! Verified health admission, per-session checks and independent saves.
use super::*;

impl Store {
    pub fn health7_check_spent(&mut self,s:&Session,control:&str,utc:&str)->Result<bool> {
        ptds_app::grants::id(control)?;
        self.audited(s,"HEALTH7_STATUS",control,utc,|c|Ok(c.query_row(
            "SELECT EXISTS(SELECT 1 FROM job WHERE kind='PROVIDER_CHECK' AND json_extract(payload,'$.health7_binding.grant_request')=?1)",
            [control],|r|r.get(0)).map_err(db)?))
    }
    /// Host identity/navigation changes cannot retain a live health capability.
    /// Durable outcomes remain queryable; the next operation appends invalidation.
    pub fn forget_health7(&mut self) {self.health7_access.take();self.current_check=None;}

    /// Opaque confirmation snapshot. No values leave the Store before consent.
    pub fn health7_binding_snapshot(&self,s:&Session,target:&std::path::Path,clock:&dyn Clock)->Result<String> {
        self.require_connect(s,clock)?;
        let ctx=self.context(s)?;
        let (base,bound)=self.runtime_admission.as_ref().ok_or_else(||Error::new("RUNTIME_ADMISSION_REQUIRED"))?;
        base.check_health_profile()?;
        self.check_health_file(base,clock)?;
        let (space,schema)=self.configuration_space_identity(target)?;
        if bound!=&ctx || space!=ctx.space || self.principal!=ctx.principal || self.epoch()?.to_string()!=ctx.epoch {
            return Err(Error::new("HEALTH7_BINDING"));
        }
        let previous=health7_controls(&self.conn)?.into_iter().rev().find(|(_,c,_)|
            c.space==ctx.space && c.principal==ctx.principal && c.branch==ctx.branch && c.epoch==ctx.epoch);
        let previous_id=previous.as_ref().map(|(id,_,_)|id);
        Ok(canonical::sha256(&canonical::bytes(&json!([ctx,schema.to_string(),base.file_digest(),base.installation(),previous_id]))?))
    }

    pub fn health7_device_binding(&mut self,s:&Session,target:&std::path::Path,action:&mut Action,clock:&dyn Clock)
        ->Result<ptds_app::connect_contract::Health7DeviceBinding> {
        let base=self.runtime_admission.as_ref().ok_or_else(||Error::new("RUNTIME_ADMISSION_REQUIRED"))?.0.clone();
        action.require_health_review(base.is_production())?;
        action.verify_profile(&base.profile())?;
        if action.operation()!="HEALTH7_BINDINGS" {return Err(Error::new("HEALTH7_BINDING_CHANGED"));}
        action.consume(s,clock)?;
        let snapshot=self.health7_binding_snapshot(s,target,clock)?;
        let mut expected=json!({"snapshot":snapshot});
        if action.payload()["scope"].get("standing_connection").is_some() {
            expected["standing_connection"]=canonical::value(&self.standing_connection(s,clock)?)?;
        }
        if action.payload()["scope"]!=expected {
            return Err(Error::new("HEALTH7_BINDING_CHANGED"));
        }
        self.personal_oura_binding(s, target, clock)
    }

    pub fn personal_oura_binding(&mut self, s:&Session, target:&std::path::Path, clock:&dyn Clock)
        ->Result<ptds_app::connect_contract::Health7DeviceBinding> {
        self.health7_binding_snapshot(s, target, clock)?;
        let base=self.runtime_admission.as_ref().ok_or_else(||Error::new("RUNTIME_ADMISSION_REQUIRED"))?.0.clone();
        let ctx=self.context(s)?;
        let (_,schema)=self.configuration_space_identity(target)?;
        let previous=self.health7_installed(s,&clock.utc())?;
        let (revision,previous)=match previous {
            None=>(1,None),
            Some(record)=>{
                let file=record["control"]["grant_file"].as_str().ok_or_else(||Error::new("HEALTH7_HISTORY"))?;
                let checked=VerifiedHealth7Grant::verify(file.as_bytes(),&base)?;
                let next=ptds_app::grants::uint(&checked.grant().revision)?.checked_add(1).ok_or_else(||Error::new("HEALTH7_REVISION"))?;
                (next,Some(checked.grant().digest()?))
            }
        };
        Ok(ptds_app::connect_contract::Health7DeviceBinding{schema,base_file_sha256:base.file_digest().into(),
            base_release_digest:base.digest().into(),asset_profile_digest:base.profile().digest()?,
            issuer_key_sha256:base.issuer_key_digest(),installation:base.installation().into(),space:ctx.space,
            principal:ctx.principal,branch:ctx.branch,epoch:ctx.epoch,revision:revision.to_string(),previous})
    }
    pub(crate) fn health7_verified(&mut self,s:&Session,clock:&dyn Clock)->Result<(String,VerifiedHealth7Grant)> {
        self.require_connect(s,clock)?;
        let record=self.health7_installed(s,&clock.utc())?.ok_or_else(||Error::new("HEALTH7_REQUIRED"))?;
        let control:Health7Control=serde_json::from_value(record["control"].clone()).map_err(|_|Error::new("HEALTH7_HISTORY"))?;
        if control.operation!="HEALTH7_INSTALL" {return Err(Error::new("HEALTH7_WITHDRAWN"));}
        let (a,_)=self.runtime_admission.as_ref().ok_or_else(||Error::new("RUNTIME_ADMISSION_REQUIRED"))?;
        let grant=VerifiedHealth7Grant::verify(control.grant_file.as_bytes(),a)?;
        grant.current(a,ptds_app::connect_contract::unix(clock)?)?;
        if a.is_production() || grant.grant().once_only() {self.check_health_file(a,clock)?;}
        Ok((record["request_id"].as_str().ok_or_else(||Error::new("HEALTH7_HISTORY"))?.into(),grant))
    }
    pub fn health7_binding(&mut self,s:&Session,connection:&str,generation:&str,mode:Operation,clock:&dyn Clock)->Result<Health7Binding> {
        self.bound_health_grant(s,connection,generation,Some(mode),clock)
    }
    pub(super) fn bound_health_grant(&mut self,s:&Session,connection:&str,generation:&str,mode:Option<Operation>,clock:&dyn Clock)->Result<Health7Binding> {
        let (request,grant)=self.health7_verified(s,clock)?;
        if let Some(mode)=mode { ptds_app::provider_admission::health7_admit(grant.grant(),mode)?; }
        else { grant.grant().standing_connection()?; }
        if !ptds_app::host_contract::is_health_schema(crate::recovery::storage_header(&self.conn)?) {
            return Err(Error::new("HEALTH9_UPGRADE_REQUIRED"));
        }
        crate::provider_erasure::check_available(&self.conn,connection)?;
        self.require_connect_binding(s,connection,generation,clock)?;
        let (token,provider):(String,String)=self.conn.query_row("SELECT token_request,provider FROM connect_connection WHERE connection_id=?1 AND generation=?2",params![connection,generation],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
        if provider!="OURA" {return Err(Error::new("HEALTH7_BINDING"));}
        let g=grant.grant();
        if let Some(expected)=&g.standing && (expected.connection_id!=connection || expected.generation!=generation
            || expected.token_request!=token) {return Err(Error::new("STANDING_CONNECTION_CHANGED"));}
        Ok(Health7Binding{projection:g.projection.clone(),grant_request:request,grant_digest:g.digest()?,base_release_digest:g.base_release_digest.clone(),
            base_file_sha256:g.base_file_sha256.clone(),asset_profile_digest:g.asset_profile_digest.clone(),installation:g.installation.clone(),token_request:token})
    }
    pub(crate) fn require_health7_operation(&self,s:&Session,mode:Operation,window:Option<&provider_api::Window>,clock:&dyn Clock)->Result<()> {
        let access=&self.health7_access.as_ref().ok_or_else(||Error::new("HEALTH_CAPABILITY_NOT_ADMITTED"))?.0;
        self.require_health7_access(s,access,clock)?;
        if access.mode!=mode || window.is_none_or(|w|w!=&access.plan.window) {return Err(Error::new("HEALTH7_BINDING"));}
        Ok(())
    }
    pub fn require_health7_access(&self,s:&Session,access:&Health7Access,clock:&dyn Clock)->Result<()> {
        access.current(clock)?;self.require_connect(s,clock)?;
        let current=&self.health7_access.as_ref().ok_or_else(||Error::new("HEALTH7_REQUIRED"))?.0;
        if access.admission.is_production() || access.grant.grant().once_only() {self.check_health_file(&access.admission,clock)?;}
        if !Arc::ptr_eq(&current.active,&access.active) || &access.plan.context!=s.context()? {return Err(Error::new("HEALTH7_BINDING"));}
        self.require_connect_binding(s,&access.plan.connection_id,&access.plan.connection_generation,clock)?;
        let latest=health7_controls(&self.conn)?.into_iter().rev().find(|(_,ctx,_)|ctx.branch==access.plan.context.branch && ctx.epoch==access.plan.context.epoch);
        if latest.is_none_or(|(id,_,control)|id!=access.binding.grant_request || control.operation!="HEALTH7_INSTALL" || control.grant_digest!=access.binding.grant_digest) {
            return Err(Error::new("HEALTH7_WITHDRAWN"));
        }
        Ok(())
    }
    fn health7_access_for(&mut self,s:&Session,plan:&FetchPlan,mode:Operation,deadline:Option<u64>,clock:&dyn Clock)->Result<Health7Access> {
        plan.validate()?;plan.window.validate()?;
        let binding=self.health7_binding(s,&plan.connection_id,&plan.connection_generation,mode,clock)?;
        self.access_for_binding(s,plan,mode,deadline,binding,clock)
    }
    pub(super) fn access_for_binding(&mut self,s:&Session,plan:&FetchPlan,mode:Operation,deadline:Option<u64>,binding:Health7Binding,clock:&dyn Clock)->Result<Health7Access> {
        let (_,grant)=self.health7_verified(s,clock)?;
        let (a,ctx)=self.runtime_admission.as_ref().ok_or_else(||Error::new("RUNTIME_ADMISSION_REQUIRED"))?;
        if &plan.context!=ctx || &plan.context!=s.context()? || plan.admission_digest.as_deref()!=Some(a.profile().digest()?.as_str()) || plan.nature!=a.profile().nature {return Err(Error::new("HEALTH7_BINDING"));}
        Ok(Health7Access{plan:plan.clone(),binding,mode,admission:a.clone(),grant,started:clock.millis(),started_unix:ptds_app::connect_contract::unix(clock)?,deadline:deadline.unwrap_or(clock.millis().checked_add(600000).ok_or_else(||Error::new("CLOCK"))?),active:Arc::new(AtomicBool::new(true))})
    }
    /// Confirm and persist a non-body intent before reading any credential.
    pub fn health7_begin_check(&mut self,s:&Session,plan:&FetchPlan,action:&mut Action,clock:&dyn Clock)->Result<Health7Access> {
        self.invalidate_checks(s,&clock.utc())?;
        let access=self.health7_access_for(s,plan,Operation::ConformityCheck,None,clock)?;
        action.require_health_review(access.admission.is_production())?;
        action.verify_profile(&access.admission.profile())?;
        if action.operation()!="PROVIDER_CHECK" || action.request()!=plan.request_id
            || action.payload()["scope"]!=json!({"plan":plan.check_scope(),"health7":access.binding}) {return Err(Error::new("HEALTH7_BINDING"));}
        let history=action.history();action.consume(s,clock)?;
        self.transact(|tx| {
            check_context(tx,s,&plan.context.space,&plan.context.principal)?;business(tx)?;
            if access.grant.grant().once_only() {
                let used:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM job WHERE kind='PROVIDER_CHECK'
                    AND json_extract(payload,'$.health7_binding.grant_request')=?1)",[&access.binding.grant_request],|r|r.get(0)).map_err(db)?;
                if used {return Err(Error::new("HEALTH7_CHECK_ALREADY_USED"));}
            }
            add_job(tx,&plan.context,&plan.request_id,"PROVIDER_CHECK","PENDING",
                &json!({"plan":plan,"command_digest":action.digest(),"health7_binding":access.binding,"checked_ms":null,"state":"HEALTH7_CHECK/1","diagnostic":Health7Diagnostic::Started,"terminal_audit_seq":null}),"PROVIDER_CHECK",&clock.utc())?;
            crate::day_receipts::oura_check_status(tx,plan,clock.oura_zone().ok().as_deref(),&clock.utc(),None)?;
            tx.execute("INSERT INTO confirmation VALUES(?1,?2,?3)",params![action.request(),text(&history)?,clock.utc()]).map_err(db)?;
            Ok(())
        })?;
        self.health7_access=Some(Health7Owner(access.clone()));
        Ok(access)
    }
    pub fn health7_finish_check(&mut self,s:&Session,access:&Health7Access,result:Result<CompleteWindow>,clock:&dyn Clock)->Result<Value> {
        let result=result.and_then(|w|{self.require_health7_access(s,access,clock)?;if w.plan()!=access.plan(){return Err(Error::new("HEALTH7_BINDING"));}w.revalidate()?;w.validate_health7()?;Ok(())});
        let diagnostic=match &result {Ok(())=>Health7Diagnostic::Compatible,Err(e)=>Health7Diagnostic::from_error(e.code)};
        let state=if result.is_ok(){"COMMITTED"}else{"FAILED"};
        self.health7_access.take();
        let ctx=self.context(s)?;
        self.transact_reserved(|tx|{
            let (k,st,p)=job(tx,&access.plan.request_id)?.ok_or_else(||Error::new("REQUEST_UNKNOWN"))?;
            if k!="PROVIDER_CHECK" || st!="PENDING" || p["health7_binding"]!=canonical::value(&access.binding)? {return Err(Error::new("REQUEST_CONFLICT"));}
            crate::day_receipts::oura_check_status(tx,&access.plan,clock.oura_zone().ok().as_deref(),&clock.utc(),Some(&result))?;
            let seq=audit(tx,&ctx,"HEALTH7_CHECK_RESULT",&access.plan.request_id,"MAINTENANCE",s.release_channel()?,&clock.utc())?;
            tx.execute("UPDATE job SET state=?2,payload=json_set(payload,'$.diagnostic',json(?3),'$.checked_ms',?4,'$.result_audit_seq',?5) WHERE job_id=?1",
                params![access.plan.request_id,state,text(&canonical::value(&diagnostic)?)?,if result.is_ok(){Some(clock.millis().to_string())}else{None},seq.to_string()]).map_err(db)?;
            Ok(())
        })?;
        if result.is_ok(){self.current_check=Some((ctx,access.plan.request_id.clone()));}
        // Fixed result persists even if the caller receives an error. Original request remains queryable.
        result?;
        self.request_status(s,&access.plan.request_id,&clock.utc())
    }
    pub fn health7_begin_save(&mut self,s:&Session,plan:&FetchPlan,action:&mut Action,clock:&dyn Clock)->Result<Health7Access> {
        let ctx=self.context(s)?;
        let check=self.current_check.as_ref().filter(|(c,_)|c==&ctx).map(|(_,id)|id.clone()).ok_or_else(||Error::new("CHECK_REQUIRED"))?;
        let (kind,state,p)=job(&self.conn,&check)?.ok_or_else(||Error::new("CHECK_REQUIRED"))?;
        let prior:FetchPlan=serde_json::from_value(p["plan"].clone()).map_err(|_|Error::new("CHECK_REQUIRED"))?;
        if kind!="PROVIDER_CHECK" || state!="COMMITTED" || p["state"]!="HEALTH7_CHECK/1" || prior.check_scope()!=plan.check_scope() {return Err(Error::new("CHECK_REQUIRED"));}
        let checked_ms=u(&p,"checked_ms")?;
        let checked_at:String=self.conn.query_row("SELECT recorded_at FROM access_event WHERE seq=?1 AND operation='HEALTH7_CHECK_RESULT' AND scope=?2",
            params![u(&p,"result_audit_seq")? as i64,check],|r|r.get(0)).map_err(db)?;
        let checked_unix=ptds_app::connect_contract::unix_at(&checked_at).map_err(|_|Error::new("HEALTH7_HISTORY"))?;
        if clock.millis()<checked_ms || ptds_app::connect_contract::unix(clock)?<checked_unix {
            self.current_check=None;return Err(Error::new("HEALTH7_ACCESS_EXPIRED"));
        }
        let deadline=checked_ms.checked_add(600000).ok_or_else(||Error::new("CLOCK"))?;
        let access=self.health7_access_for(s,plan,Operation::Save,Some(deadline),clock)?;access.current(clock)?;
        if p["health7_binding"]!=canonical::value(&access.binding)? || plan.permission_id!=action.request() || plan.permission_revision!="1" {return Err(Error::new("HEALTH7_BINDING"));}
        self.health7_access=Some(Health7Owner(access.clone()));
        let result=self.provider_start_checked(s,action,Some(&check),clock).and_then(|_|self.provider_admit(s,plan,clock));
        if let Err(e)=result {self.health7_access.take();return Err(e);}
        Ok(access)
    }
    /// Audited control metadata only; no bearer, health page or current permission.
    pub fn health7_installed(&mut self,s:&Session,utc:&str)->Result<Option<Value>> {
        let ctx=self.context(s)?;
        self.audited(s,"HEALTH7_STATUS","CURRENT_BRANCH",utc,|c| {
            Ok(health7_controls(c)?.into_iter().rev().find(|(_,old,_)|
                old.space==ctx.space && old.principal==ctx.principal && old.branch==ctx.branch && old.epoch==ctx.epoch)
                .map(|(id,_,control)|json!({"request_id":id,"control":control})))
        })
    }
    pub fn health7_prepare_control(&mut self,s:&Session,verified:&VerifiedHealth7Grant,raw:&str,withdraw:bool,clock:&dyn Clock)->Result<Health7Control> {
        self.require_connect(s,clock)?;
        let (base,_)=self.runtime_admission.as_ref().ok_or_else(||Error::new("RUNTIME_ADMISSION_REQUIRED"))?;
        // Reverify with this host's trust; a proof minted by another runtime is insufficient.
        let actual=VerifiedHealth7Grant::verify(raw.as_bytes(),base)?;
        if actual.grant()!=verified.grant() || actual.file_digest()!=verified.file_digest() {return Err(Error::new("HEALTH7_BINDING"));}
        if !withdraw {
            actual.current(base,ptds_app::connect_contract::unix(clock)?)?;
            if base.is_production() || actual.grant().once_only() {self.check_health_file(base,clock)?;}
        }
        let ctx=self.context(s)?;let g=actual.grant();
        if g.space!=ctx.space || g.principal!=ctx.principal || g.branch!=ctx.branch || g.epoch!=ctx.epoch {return Err(Error::new("HEALTH7_BINDING"));}
        if !withdraw {
            if let Some(connection) = &g.standing {
                if *connection != self.standing_connection(s,clock)? {
                    return Err(Error::new("HEALTH7_BINDING"));
                }
            }
        }
        let previous=self.health7_installed(s,&clock.utc())?;
        let prior=previous.as_ref().map(|p|serde_json::from_value::<Health7Control>(p["control"].clone()).map_err(|_|Error::new("HEALTH7_HISTORY"))).transpose()?;
        if withdraw {
            if prior.as_ref().is_none_or(|p|p.operation!="HEALTH7_INSTALL" || p.grant_file!=raw) {return Err(Error::new("HEALTH7_REVISION"));}
        } else if let Some(p)=&prior {
            let pg=ptds_app::connect_contract::oura_policy::record_fields(&p.grant_file).map_err(|_|Error::new("HEALTH7_HISTORY"))?;
            if g.previous.as_deref()!=Some(p.grant_digest.as_str()) || ptds_app::grants::uint(&g.revision)?!=ptds_app::grants::uint(&pg.grant.revision)?+1 {return Err(Error::new("HEALTH7_REVISION"));}
        } else if g.revision!="1" || g.previous.is_some() {return Err(Error::new("HEALTH7_REVISION"));}
        Ok(Health7Control{format:"PTDS-HEALTH7-CONTROL/1".into(),operation:if withdraw{"HEALTH7_WITHDRAW"}else{"HEALTH7_INSTALL"}.into(),
            control_revision:prior.as_ref().map_or(Ok(1),|p|ptds_app::grants::uint(&p.control_revision).map(|n|n+1))?.to_string(),
            previous_request:previous.and_then(|p|p["request_id"].as_str().map(str::to_owned)),grant_file:raw.into(),
            grant_file_sha256:actual.file_digest().into(),grant_digest:g.digest()?})
    }
    pub fn health7_control(&mut self,s:&Session,verified:&VerifiedHealth7Grant,action:&mut Action,clock:&dyn Clock)->Result<Value> {
        let _lock=Self::lock_configuration_file(self.scope.root())?;
        let ctx=self.context(s)?;let profile=crate::retirement::profile(&self.conn)?;
        action.require_health_review(self.scope.is_production())?;
        action.verify_profile(&profile)?;
        let requested:Health7Control=serde_json::from_value(action.payload()["scope"].clone()).map_err(|_|Error::new("HEALTH7_BINDING"))?;
        if action.operation()!=requested.operation {return Err(Error::new("HEALTH7_BINDING"));}
        let current=self.health7_prepare_control(s,verified,&requested.grant_file,requested.operation=="HEALTH7_WITHDRAW",clock)?;
        if requested!=current {return Err(Error::new("HEALTH7_REVISION"));}
        let history=action.history();action.consume(s,clock)?;
        self.invalidate_checks(s,&clock.utc())?;
        self.transact(|tx| {
            check_context(tx,s,&ctx.space,&ctx.principal)?;
            add_job(tx,&ctx,action.request(),"PROVIDER_CONTROL","PUBLISHED",&json!({"health7":current,"command_digest":action.digest()}),"PROVIDER_CONTROL",&clock.utc())?;
            tx.execute("INSERT INTO confirmation VALUES(?1,?2,?3)",params![action.request(),text(&history)?,clock.utc()]).map_err(db)?;
            health7_controls(tx)?;
            Ok(())
        })?;
        self.request_status(s,action.request(),&clock.utc())
    }
}
