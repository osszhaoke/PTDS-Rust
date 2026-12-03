//! Provider connection ownership, credentials and original request binding.
use super::*;
use ptds_app::connect_contract::whoop_local::{LOCAL_APP, LOCAL_POLICY, LOCAL_VERSION};

impl Store {
    /// A pause belongs to one user's connection in the current space and branch.
    /// Token rotation keeps this connection id; a fresh connection has its own id.
    fn whoop_sleep_control(&self, s: &Session, connection: &str) -> Result<(i64, bool)> {
        let ctx = self.context(s)?;
        let last = self.conn.query_row(
            "SELECT seq, operation FROM access_event WHERE scope=?1 AND actor=?2 AND branch_snapshot=?3
             AND operation IN ('WHOOP_SLEEP_PAUSED','WHOOP_SLEEP_RESUMED') ORDER BY seq DESC LIMIT 1",
            params![connection, ctx.principal, ctx.branch],
            |row| Ok((row.get(0)?, row.get::<_, String>(1)? == "WHOOP_SLEEP_PAUSED")),
        ).optional().map_err(db)?;
        Ok(last.unwrap_or((0, false)))
    }

    pub fn whoop_sleep_paused(&self, s: &Session, connection: &str) -> Result<bool> {
        Ok(self.whoop_sleep_control(s, connection)?.1)
    }

    /// A resume permits new work. Every earlier confirmed operation keeps its original revision.
    pub fn whoop_sleep_revision(&self, s: &Session, connection: &str) -> Result<i64> {
        let (revision, paused) = self.whoop_sleep_control(s, connection)?;
        if paused { Err(Error::new("WHOOP_SLEEP_PAUSED")) } else { Ok(revision) }
    }

    pub(super) fn require_current_sleep_request(&self, s: &Session, connection: &str, request: &str) -> Result<()> {
        if self.runtime_admission.as_ref().is_some_and(|(a, _)| a.release().app_policy.scoped_foreground_sleep()) {
            let revision = self.whoop_sleep_revision(s, connection)?;
            let issued: i64 = self.conn.query_row("SELECT audit_seq FROM job WHERE job_id=?1", [request], |r| r.get(0)).map_err(db)?;
            if issued <= revision { return Err(Error::new("CANCELLED")); }
        }
        Ok(())
    }

    pub(super) fn require_sleep_running(&self, s: &Session, connection: &str) -> Result<()> {
        if self.runtime_admission.as_ref().is_some_and(|(a,_)| a.release().app_policy.scoped_foreground_sleep())
            && self.whoop_sleep_paused(s, connection)? {
            return Err(Error::new("WHOOP_SLEEP_PAUSED"));
        }
        Ok(())
    }

    pub fn latest_sleep_attempt(&self,s:&Session,connection:&str)->Result<Option<Value>> {
        let ctx=self.context(s)?;
        self.conn.query_row("SELECT channel,recorded_at FROM access_event WHERE operation='WHOOP_SLEEP_ATTEMPT'
            AND scope=?1 AND actor=?2 AND branch_snapshot=?3 ORDER BY seq DESC LIMIT 1",params![connection,ctx.principal,ctx.branch],
            |row| Ok(json!({"phase":"FINISHED","code":row.get::<_,String>(0)?,"at":row.get::<_,String>(1)?})))
            .optional().map_err(db)
    }

    pub fn record_sleep_attempt(&mut self,s:&Session,connection:&str,generation:&str,code:&str,clock:&dyn Clock)->Result<()> {
        if !self.runtime_admission.as_ref().is_some_and(|(a,_)| a.release().app_policy.scoped_foreground_sleep() || a.profile().whoop_standing())
            || self.connect_provider(s,connection,generation,clock)?!="WHOOP" {return Err(Error::new("PROVIDER_BINDING"));}
        let ctx=self.context(s)?;
        let code=match code {
            "COMMITTED"|"CHECKED"|"UNCHANGED"|"CANCELLED"|"WHOOP_WAITING_FOR_DATA"|"WHOOP_SLEEP_UNSCORABLE"|"WHOOP_WAITING_FOR_SCORED_SLEEP"|"WHOOP_SLEEP_PAUSED"|
            "PROVIDER_ACCESS_DENIED"|"PROVIDER_SCOPE_DENIED"|
            "PROVIDER_RATE_LIMITED"|"PROVIDER_HTTP_FAILED"|"REAUTH_REQUIRED"|"TOKEN_EXPIRED"|"OFFLINE"|
            "PROVIDER_PAGE_FORMAT"|"PROVIDER_DURATION_CONFLICT"|"PROVIDER_OUTSIDE_WINDOW"|
            "WHOOP_CYCLE_REVISION_CONFLICT"|"WHOOP_CYCLE_REVISION_STALE"|"WHOOP_SLEEP_REVISION_CONFLICT"|"WHOOP_SLEEP_REVISION_STALE"|
            "UNKNOWN"|"DELIVERY_UNKNOWN" =>code,
            _=>"PROVIDER_SYNC_FAILED"
        };
        self.transact_reserved(|tx| {
            check_context(tx,s,&ctx.space,&ctx.principal)?;
            audit(tx,&ctx,"WHOOP_SLEEP_ATTEMPT",connection,"BUSINESS",code,&clock.utc())?;
            Ok(())
        })
    }

    pub fn change_whoop_sleep_pause(&mut self, s: &Session, action: &mut Action,
        connection: &str, generation: &str, pause: bool, clock: &dyn Clock) -> Result<()> {
        self.require_connect_binding(s, connection, generation, clock)?;
        let ctx = self.context(s)?;
        if !self.runtime_admission.as_ref().is_some_and(|(a,_)| a.release().app_policy.scoped_foreground_sleep())
            || self.connect_provider(s, connection, generation, clock)? != "WHOOP"
            || action.operation() != (if pause {"GRANT_PAUSE"} else {"GRANT_RESUME"})
            || action.payload() != &json!({"provider":"WHOOP","purpose":"FOREGROUND_SLEEP","connection":connection,"generation":generation}) {
            return Err(Error::new("PROVIDER_BINDING"));
        }
        if self.whoop_sleep_paused(s, connection)? == pause { return Err(Error::new("PROVIDER_CONTROL_STATE")); }
        action.consume(s, clock)?;
        self.transact_reserved(|tx| {
            check_context(tx,s,&ctx.space,&ctx.principal)?;
            audit(tx,&ctx,if pause {"WHOOP_SLEEP_PAUSED"} else {"WHOOP_SLEEP_RESUMED"},
                connection,"BUSINESS","LOCAL",&clock.utc())?;
            Ok(())
        })
    }

    /// Progress derives only from committed receipts, in the audited read snapshot.
    pub fn completed_provider_day(
        &mut self,
        session: &Session,
        connection: &str,
        utc: &str,
    ) -> Result<Option<String>> {
        self.audited(session,"PROVIDER_PROGRESS",connection,utc,|c| {
            let mut query=c.prepare("SELECT r.body,j.payload,j.state FROM provider_receipt r JOIN job j ON j.job_id=r.request_id WHERE json_extract(r.body,'$.plan.connection_id')=?1").map_err(db)?;
            let rows=query.query_map([connection],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).map_err(db)?;
            let mut end: Option<String>=None;
            for row in rows {
                let (receipt,payload,state)=row.map_err(db)?;let receipt=decode(&receipt)?;let payload=decode(&payload)?;
                if state!="COMMITTED" || receipt["state"]!="COMMITTED" || receipt["plan"]!=payload["plan"] {return Err(Error::new("STORAGE_CORRUPT"));}
                let w: provider_api::Window=serde_json::from_value(receipt["plan"]["window"].clone()).map_err(|_|Error::new("STORAGE_CORRUPT"))?;
                w.validate_incremental()?;
                if end.as_ref().is_none_or(|day| day < &w.end_day) {end=Some(w.end_day);}
            }
            Ok(end)
        })
    }

    /// Record only a non-body CHECK result. It grants no save capability.
    /// Audited connection identity only. Restored branches cannot inherit it.
    pub fn provider_connection(&mut self, s: &Session, utc: &str) -> Result<Option<Value>> {
        self.connection_attempt_for(s, None, true, utc)
    }
    pub fn connect_latest_attempt(&mut self, s: &Session, utc: &str) -> Result<Option<Value>> {
        self.connection_attempt_for(s, None, false, utc)
    }
    /// Current-branch lookup. Legacy token jobs without CONNECT metadata are
    /// visible only to the historical unfiltered API.
    pub fn connection_attempt_for(&mut self, s: &Session, provider: Option<&str>, published: bool, utc: &str) -> Result<Option<Value>> {
        let ctx = self.context(s)?;
        if provider.is_some_and(|p| !matches!(p,"OURA"|"WHOOP")) { return Err(Error::new("PROVIDER_BINDING")); }
        if provider.is_none() && self.runtime_admission.as_ref()
            .is_some_and(|(a,_)| a.release().app_policy.provider_scoped_connections()) {
            return Err(Error::new("PROVIDER_BINDING"));
        }
        let row: Option<String> = self.conn.query_row(
            "SELECT j.job_id FROM job j LEFT JOIN connect_connection c ON c.token_request=j.job_id
             WHERE j.kind='PROVIDER_TOKEN' AND (?3 IS NULL OR c.provider=?3)
             AND (?4=0 OR j.state='PUBLISHED') AND json_extract(j.context,'$.branch')=?1
             AND json_extract(j.context,'$.epoch')=?2 ORDER BY j.audit_seq DESC LIMIT 1",
            params![ctx.branch,ctx.epoch.to_string(),provider,published], |r| r.get(0)).optional().map_err(db)?;
        if let Some(id) = row { return self.request_status(s, &id, utc).map(Some); }
        self.transact(|tx| audit(tx,&ctx,"PROVIDER_CONNECTION","CURRENT_BRANCH","MAINTENANCE",s.release_channel()?,utc).map(|_| ()))?;
        Ok(None)
    }
    /// End only the local handling of the inspected direct attempt. The vendor
    /// outcome stays unknown, including after a new login. No token is retried.
    pub fn end_direct_attempt(&mut self,s:&Session,provider:&str,id:&str,
        review:&mut dyn ptds_app::ports::Review,clock:&dyn Clock,cancel:&dyn Fn()->bool)->Result<Value> {
        let ctx=self.context(s)?;
        let a=&self.runtime_admission.as_ref().ok_or_else(||Error::new("RUNTIME_ADMISSION_REQUIRED"))?.0;
        if a.release().app_policy.policy.version!="4"{return Err(Error::new("LOCAL_OAUTH_REQUIRED"));}
        let app=a.provider(provider,ptds_app::connect_contract::unix(clock)?)?.client_id.clone();
        let installation=a.installation().to_owned();let digest=a.digest().to_owned();
        let latest=self.connection_attempt_for(s,Some(provider),false,&clock.utc())?.ok_or_else(||Error::new("REQUEST_UNKNOWN"))?;
        if latest["request_id"]!=id || latest["provider"]!=provider || latest["state"]!="DELIVERY_UNKNOWN" {return Err(Error::new("REQUEST_CONFLICT"));}
        if latest["local_handling"]=="ENDED"{return Ok(latest);}
        let channel=s.release_channel()?;
        let summary=json!({"provider":provider,"client_id":app,"original_request":id,"installation":installation,"configuration":digest,
            "space":ctx.space,"branch":ctx.branch,"outcome":"DELIVERY_UNKNOWN","replay":false});
        if cancel(){return Err(Error::new("CANCELLED"));}
        let decision=review.confirm("END_CONNECTION_ATTEMPT",id,&text(&summary)?)?;
        self.require_owner_access(s,clock)?;
        self.transact_reserved(|tx|{
            if cancel(){return Err(Error::new("CANCELLED"));}
            let actual:Option<(String,String,String,String)>=tx.query_row(
              "SELECT j.job_id,j.state,c.installation,j.payload FROM job j JOIN connect_connection c ON c.token_request=j.job_id
               WHERE c.provider=?1 AND json_extract(j.context,'$.space')=?2 AND json_extract(j.context,'$.principal')=?3
               AND json_extract(j.context,'$.branch')=?4 AND json_extract(j.context,'$.epoch')=?5 ORDER BY j.audit_seq DESC LIMIT 1",
               params![provider,ctx.space,ctx.principal,ctx.branch,ctx.epoch],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(db)?;
            let (r,st,ins,payload)=actual.ok_or_else(||Error::new("REQUEST_UNKNOWN"))?;
            if r!=id || st!="DELIVERY_UNKNOWN" || ins!=installation || !decode(&payload)?["local_end_audit_seq"].is_null(){return Err(Error::new("REQUEST_CONFLICT"));}
            let seq=audit(tx,&ctx,"CONNECT_END_ATTEMPT",id,"MAINTENANCE",channel,&clock.utc())?;
            tx.execute("UPDATE job SET payload=json_set(payload,'$.local_end_audit_seq',?2,'$.local_end_context',json(?3),'$.local_end_review',?4) WHERE job_id=?1",
               params![id,seq.to_string(),text(&canonical::value(&ctx)?)?,decision.label()]).map_err(db)?;
            Ok(())
        })?;
        self.request_status(s,id,&clock.utc())
    }
    pub fn require_connect_binding(
        &self,
        s: &Session,
        connection: &str,
        generation: &str,
        clock: &dyn Clock,
    ) -> Result<()> {
        self.require_connect(s, clock)?;
        if crate::retirement::profile(&self.conn)?.connect.is_none() {
            return Ok(());
        }
        let (admission, _) = self
            .runtime_admission
            .as_ref()
            .ok_or_else(|| Error::new("RUNTIME_ADMISSION_REQUIRED"))?;
        let policy = &admission.release().app_policy;
        let companion=crate::local_whoop::companion_connection(&self.conn,connection,generation)?;
        let (app, version, policy_id, policy_version)=if companion {
            crate::local_whoop::verified_now(&self.conn,admission,clock)?;
            (LOCAL_APP, LOCAL_VERSION, LOCAL_POLICY, LOCAL_VERSION)
        } else { (policy.app.app_id.as_str(),policy.app.version.as_str(),policy.policy.policy_id.as_str(),policy.policy.version.as_str()) };
        let raw: Option<(String, String, String, Option<String>)> = self.conn.query_row(
            "SELECT c.installation,j.context,j.state,json_extract(j.payload,'$.oauth_profile') FROM connect_connection c JOIN job j ON j.job_id=c.token_request
             WHERE c.connection_id=?1 AND c.generation=?2 AND c.app_id=?3 AND c.app_version=?4
               AND c.policy_id=?5 AND c.policy_version=?6
               AND json_extract(j.payload,'$.disconnected_audit_seq') IS NULL
               AND NOT EXISTS (SELECT 1 FROM connect_connection n JOIN job later ON later.job_id=n.token_request
                 WHERE n.connection_id=c.connection_id AND CAST(n.generation AS INTEGER)>CAST(c.generation AS INTEGER)
                   AND later.state IN ('PUBLISHED','PENDING','DELIVERY_UNKNOWN'))",
            params![connection, generation, app, version, policy_id, policy_version],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).optional().map_err(db)?;
        let (installation, context, state, oauth_profile) =
            raw.ok_or_else(|| Error::new("CONNECT_TOKEN_REQUIRED"))?;
        let c: Context =
            serde_json::from_str(&context).map_err(|_| Error::new("STORAGE_CORRUPT"))?;
        let now = self.context(s)?;
        if oauth_profile.as_deref() != (if companion { None } else {admission.release().oura_profile().map(|p| p.format)}) {
            return Err(Error::new("CONNECT_PROFILE_CHANGED"));
        }
        if installation != admission.installation()
            || state != "PUBLISHED"
            || c.space != now.space
            || c.principal != now.principal
            || c.branch != now.branch
            || c.epoch != now.epoch
        {
            return Err(Error::new("CONNECT_TOKEN_REQUIRED"));
        }
        Ok(())
    }
    /// The exchange receipt remains PUBLISHED. An explicitly disconnected
    /// connection cannot become active again if platform credential erasure fails.
    pub fn disconnect_connection(
        &mut self, s: &Session, id: &str, connection: &str, generation: &str, clock: &dyn Clock,
    ) -> Result<()> {
        let ctx = self.context(s)?;
        let profile = crate::retirement::profile(&self.conn)?;
        if !profile.is_connection_only() && !profile.connect.as_ref().is_some_and(|p| p.provider_scoped_connections()) { return Ok(()); }
        let policy = if crate::local_whoop::companion_connection(&self.conn,connection,generation)? {LOCAL_VERSION}
            else {&profile.connect.as_ref().ok_or_else(|| Error::new("CONNECT_TOKEN_REQUIRED"))?.policy.version};
        let channel = s.release_channel()?;
        self.transact_reserved(|tx| {
            let raw: Option<(String, String)> = tx.query_row(
                "SELECT j.context,j.payload FROM job j JOIN connect_connection c ON j.job_id=c.token_request
                 WHERE c.token_request=?1 AND c.connection_id=?2 AND c.generation=?3 AND c.policy_version=?4
                   AND j.kind='PROVIDER_TOKEN' AND j.state='PUBLISHED'",
                params![id, connection, generation, policy], |r| Ok((r.get(0)?, r.get(1)?)),
            ).optional().map_err(db)?;
            let (context, payload) = raw.ok_or_else(|| Error::new("CONNECT_TOKEN_REQUIRED"))?;
            let original: Context = serde_json::from_str(&context).map_err(|_| Error::new("STORAGE_CORRUPT"))?;
            if original.space != ctx.space || original.principal != ctx.principal
                || original.branch != ctx.branch || original.epoch != ctx.epoch {
                return Err(Error::new("BINDING_MISMATCH"));
            }
            if decode(&payload)?["disconnected_audit_seq"].is_null() {
                let seq = audit(tx, &ctx, "CONNECT_DISCONNECT", id, "MAINTENANCE", channel, &clock.utc())?;
                tx.execute("UPDATE job SET payload=json_set(payload,'$.disconnected_audit_seq',?2) WHERE job_id=?1",
                    params![id, seq.to_string()]).map_err(db)?;
            }
            Ok(())
        })
    }
    pub fn connect_provider(
        &mut self,
        s: &Session,
        connection: &str,
        generation: &str,
        clock: &dyn Clock,
    ) -> Result<String> {
        self.context(s)?;
        if crate::retirement::profile(&self.conn)?.connect.is_none() {
            return Ok("OURA".into());
        }
        let (id,provider):(String,String)=self.conn.query_row("SELECT token_request,provider FROM connect_connection WHERE connection_id=?1 AND generation=?2",params![connection,generation],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
        let status = self.request_status(s, &id, &clock.utc())?;
        if status["authorization_context"]["branch"] != s.context()?.branch {
            return Err(Error::new("CONNECT_TOKEN_REQUIRED"));
        }
        Ok(provider)
    }
    /// Non-secret durable ownership for a single-use token exchange/rotation.
    pub fn provider_token_intent(
        &mut self,
        s: &Session,
        id: &str,
        connection: &str,
        generation: &str,
        operation: &str,
        clock: &dyn Clock,
    ) -> Result<Value> {
        self.connect_token_intent(s, id, connection, generation, operation, "OURA", clock)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn connect_token_intent(
        &mut self,
        s: &Session,
        id: &str,
        connection: &str,
        generation: &str,
        operation: &str,
        provider: &str,
        clock: &dyn Clock,
    ) -> Result<Value> {
        let ctx = self.context(s)?;
        // Shared gate distinguishes current CONNECT runtime from legacy owner admission.
        self.require_owner_access(s, clock)?;
        opaque(id)?;
        opaque(connection)?;
        ptds_app::grants::uint(generation)?;
        if !["EXCHANGE", "REFRESH", "REAUTHORIZE"].contains(&operation) {
            return Err(Error::new("INVALID_INPUT"));
        }
        if operation == "REAUTHORIZE" && (provider != "WHOOP" || self.runtime_admission.is_none()) {
            return Err(Error::new("CONNECT_ADMISSION_REQUIRED"));
        }
        let companion = provider=="WHOOP" && crate::local_whoop::has_companion(&self.conn)?;
        let binding = if let Some((a, _)) = &self.runtime_admission {
            if companion {crate::local_whoop::verified_now(&self.conn,a,clock)?;}
            else {a.provider(provider, ptds_app::connect_contract::unix(clock)?)?;}
            if (companion || a.release().app_policy.whoop_broker()) && operation=="REAUTHORIZE" {
                return Err(Error::new("REAUTH_OWNER"));
            }
            if (a.profile().is_connection_only() || a.release().app_policy.whoop_standing()) && operation == "REFRESH" {
                let predecessor = ptds_app::grants::uint(generation)?.checked_sub(1)
                    .ok_or_else(|| Error::new("CONNECTION_GENERATION_MISMATCH"))?;
                self.require_connect_binding(s, connection, &predecessor.to_string(), clock)?;
            }
            let p = &a.release().app_policy;
            Some(ptds_app::connect_contract::Connection {
                connection_id: connection.into(),
                generation: generation.into(),
                provider: provider.into(),
                app_id: if companion {LOCAL_APP.into()} else {p.app.app_id.clone()},
                app_version: if companion {LOCAL_VERSION.into()} else {p.app.version.clone()},
                policy_id: if companion {LOCAL_POLICY.into()} else {p.policy.policy_id.clone()},
                policy_version: if companion {LOCAL_VERSION.into()} else {p.policy.version.clone()},
                installation: a.installation().into(),
                token_request: id.into(),
            })
        } else {
            if provider != "OURA" {
                return Err(Error::new("CONNECT_ADMISSION_REQUIRED"));
            }
            None
        };
        let oauth_profile = self.runtime_admission.as_ref().filter(|_|provider=="OURA").and_then(|(a,_)| a.release().oura_profile());
        self.transact(|tx|{
            business(tx)?;
            if let Some(b)=&binding {
                if companion || matches!(b.policy_version.as_str(), "4" | "6" | "7" | "8") {
                    let last:Option<(String,String,String)>=tx.query_row(
                      "SELECT j.state,j.payload,c.connection_id FROM connect_connection c JOIN job j ON j.job_id=c.token_request
                       WHERE c.provider=?1 AND json_extract(j.context,'$.branch')=?2 AND json_extract(j.context,'$.epoch')=?3
                       ORDER BY j.audit_seq DESC LIMIT 1",params![b.provider,ctx.branch,ctx.epoch],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(db)?;
                    if let Some((st,raw,previous))=last {
                        let last=decode(&raw)?;
                        if matches!(st.as_str(),"PENDING"|"DELIVERY_UNKNOWN") && last["local_end_audit_seq"].is_null(){return Err(Error::new("QUERY_ORIGINAL_AUTH_FIRST"));}
                        if operation=="REFRESH" && previous==connection && st!="PUBLISHED"{return Err(Error::new("REAUTH_REQUIRED"));}
                    }
                }
                let previous:Option<(String,String,String)>=tx.query_row("SELECT generation,provider,installation FROM connect_connection WHERE connection_id=?1 ORDER BY cast(generation AS INTEGER) DESC LIMIT 1",[connection],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(db)?;
                match (operation,previous) {
                    ("EXCHANGE",None) if generation=="1"=>(),
                    ("REFRESH"|"REAUTHORIZE",Some((g,p,i))) if p==b.provider && i==b.installation && g.parse::<u64>().ok().and_then(|x|x.checked_add(1)).map(|x|x.to_string()).as_deref()==Some(generation)=>(),
                    _=>return Err(Error::new("CONNECTION_GENERATION_MISMATCH")),
                }
            }
            let mut payload=json!({"connection_id":connection,"connection_generation":generation,"operation":operation,"terminal_audit_seq":null});
            if companion || binding.as_ref().is_some_and(|b| b.provider=="WHOOP" && b.policy_id==ptds_app::connect_contract::WHOOP_STANDING_POLICY && b.policy_version=="8") {
                payload["whoop_standing_scope"] = json!(ptds_app::connect_contract::WHOOP_STANDING_SCOPE);
            }
            if let Some(profile) = oauth_profile {
                payload["oauth_profile"]=json!(profile.format);
                payload["oauth_diagnostic"]=json!(OAuthDiagnostic::default());
            }
            add_job(tx,&ctx,id,"PROVIDER_TOKEN","PENDING",&payload,"PROVIDER_TOKEN_INTENT",&clock.utc())?;
            if let Some(b)=&binding {
                tx.execute("INSERT INTO connect_connection VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",params![b.token_request,b.connection_id,b.generation,b.provider,b.app_id,b.app_version,b.policy_id,b.policy_version,b.installation,text(&canonical::value(b)?)?]).map_err(db)?;
            }
            Ok(())
        })?;
        self.request_status(s, id, &clock.utc())
    }
    /// One write for the transport outcome, while the bound token job is still pending.
    /// A crash before this checkpoint leaves the initial "unknown" evidence intact.
    pub fn record_direct_diagnostic(&mut self, s: &Session, id: &str, diagnostic: OAuthDiagnostic) -> Result<()> {
        let ctx = text(&canonical::value(&self.context(s)?)?)?;
        let (a, _) = self.runtime_admission.as_ref().ok_or_else(|| Error::new("RUNTIME_ADMISSION_REQUIRED"))?;
        let profile = a.release().oura_profile().ok_or_else(|| Error::new("PROVIDER_BINDING"))?;
        let installation = a.installation().to_owned();
        self.transact_reserved(|tx| {
            let count = tx.execute("UPDATE job SET payload=json_set(payload,'$.oauth_diagnostic',json(?1))
                WHERE job_id=?2 AND kind='PROVIDER_TOKEN' AND state='PENDING' AND context=?3
                AND json_extract(payload,'$.oauth_profile')=?4
                AND json_extract(payload,'$.oauth_diagnostic.token_request_started') IS NULL
                AND EXISTS(SELECT 1 FROM connect_connection WHERE token_request=job.job_id AND provider='OURA' AND installation=?5)",
                params![text(&canonical::value(&diagnostic)?)?,id,ctx,profile.format,installation]).map_err(db)?;
            if count != 1 { return Err(Error::new("PROVIDER_BINDING")); }
            Ok(())
        })
    }
    pub fn provider_token_finish(
        &mut self,
        s: &Session,
        id: &str,
        state: &str,
        clock: &dyn Clock,
    ) -> Result<()> {
        self.provider_token_finish_scope(s, id, state, None, clock)
    }
    pub fn provider_token_finish_scope(
        &mut self,
        s: &Session,
        id: &str,
        state: &str,
        scope_evidence: Option<&str>,
        clock: &dyn Clock,
    ) -> Result<()> {
        self.context(s)?;
        if scope_evidence.is_some_and(|v| {
            ![
                "EXPLICIT_EXTAPI_DAILY",
                "EXPLICIT_DAILY",
                "REQUESTED_DAILY_RFC6749_5_1",
                "EXPLICIT_WHOOP_SLEEP",
                "EXPLICIT_WHOOP_CYCLES_SLEEP",
            ]
            .contains(&v)
        }) || (scope_evidence.is_some() && state != "PUBLISHED")
        {
            return Err(Error::new("TOKEN_SCOPE_EVIDENCE"));
        }
        if !["PUBLISHED", "FAILED", "DELIVERY_UNKNOWN"].contains(&state) {
            return Err(Error::new("INVALID_INPUT"));
        }
        let k = job(&self.conn, id)?.ok_or_else(|| Error::new("REQUEST_UNKNOWN"))?;
        if k.0 != "PROVIDER_TOKEN" {
            return Err(Error::new("REQUEST_CONFLICT"));
        }
        if state == "PUBLISHED" && crate::retirement::profile(&self.conn)?.connect.is_some() {
            self.require_owner_access(s, clock)?;
            let provider: String = self
                .conn
                .query_row(
                    "SELECT provider FROM connect_connection WHERE token_request=?1",
                    [id],
                    |r| r.get(0),
                )
                .map_err(db)?;
            if provider=="WHOOP" && crate::local_whoop::has_companion(&self.conn)? {
                let base=&self.runtime_admission.as_ref().ok_or_else(||Error::new("RUNTIME_ADMISSION_REQUIRED"))?.0;
                crate::local_whoop::verified_now(&self.conn,base,clock)?;
            }
            if !super::receipts::scope_matches_provider(&provider, &k.2, scope_evidence) {
                return Err(Error::new("TOKEN_SCOPE_EVIDENCE"));
            }
        }
        let r = self.transact_reserved(|tx| {
            finish_job(tx,id,state,&clock.utc())?;
            if let Some(evidence)=scope_evidence{tx.execute("UPDATE job SET payload=json_set(payload,'$.scope_evidence',?2) WHERE job_id=?1",params![id,evidence]).map_err(db)?;}
            Ok(())
        });
        if r.is_err() {
            self.poisoned = true;
        }
        r
    }
}
