//! Provider admission and commit share the Store request namespace and transaction owner.
mod commit;
mod connection;
mod health;
mod receipts;
use receipts::{finish_job, interrupt_jobs};
pub(crate) use receipts::{Verified, interrupt};
use crate::*;
#[path = "provider_standing.rs"]
mod standing;
#[path = "standing_metrics.rs"]
mod metrics;
use ptds_app::{
    access::Action,
    ports::{Clock, Ids},
    provider_api::{self, CompleteWindow, FetchPlan, PermissionScope},
};
use rusqlite::OptionalExtension;
use ptds_app::connect_contract::{OAuthDiagnostic, OuraOAuthProfile};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use ptds_app::connect_contract::{Health7Control, VerifiedHealth7Grant};
use ptds_app::provider_api::{Health7Binding,Health7Diagnostic};
use ptds_app::provider_admission::Operation;
use std::sync::{Arc,atomic::{AtomicBool,Ordering}};

/// Session-local, confirmed, single-operation capability. No public constructor.
#[derive(Clone)]
pub struct Health7Access {
    plan:FetchPlan,
    binding:Health7Binding,
    mode:Operation,
    admission:ptds_app::connect_contract::RuntimeAdmission,
    grant:VerifiedHealth7Grant,
    started:u64,
    started_unix:u64,
    deadline:u64,
    active:Arc<AtomicBool>,
}
pub(crate) struct Health7Owner(Health7Access);
impl Drop for Health7Owner {fn drop(&mut self){self.0.active.store(false,Ordering::SeqCst);}}
impl Health7Access {
    pub fn plan(&self)->&FetchPlan {&self.plan}
    pub fn is_standing(&self) -> bool { self.grant.grant().standing.is_some() }
    pub fn binding(&self)->&Health7Binding {&self.binding}
    pub fn current(&self,clock:&dyn Clock)->Result<()> {
        if !self.active.load(Ordering::SeqCst) || clock.millis()<self.started || clock.millis()>=self.deadline {
            return Err(Error::new("HEALTH7_ACCESS_EXPIRED"));
        }
        let now=ptds_app::connect_contract::unix(clock)?;
        if now<self.started_unix{return Err(Error::new("HEALTH7_ACCESS_EXPIRED"));}
        self.grant.current(&self.admission,now)
    }
    pub fn page(&self,plan:&FetchPlan,clock:&dyn Clock)->Result<()> {
        self.current(clock)?;
        if plan!=&self.plan {return Err(Error::new("HEALTH7_BINDING"));}
        Ok(())
    }
}

fn health7_controls(c:&Connection)->Result<Vec<(String,Context,Health7Control)>> {
    let mut q=c.prepare("SELECT job_id,context,payload,state FROM job WHERE kind='PROVIDER_CONTROL' AND json_extract(payload,'$.health7') IS NOT NULL ORDER BY audit_seq").map_err(db)?;
    let rows=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?))).map_err(db)?;
    let profile=crate::retirement::profile(c)?;
    let mut result:Vec<(String,Context,Health7Control)>=Vec::new();
    for row in rows {
        let (id,context,payload,state)=row.map_err(db)?;
        let ctx:Context=serde_json::from_str(&context).map_err(|_|Error::new("HEALTH7_HISTORY"))?;
        let payload=decode(&payload)?;
        let control:Health7Control=serde_json::from_value(payload["health7"].clone()).map_err(|_|Error::new("HEALTH7_HISTORY"))?;
        let grant=ptds_app::connect_contract::oura_policy::record_fields(&control.grant_file).map_err(|_|Error::new("HEALTH7_HISTORY"))?;
        grant.grant.validate()?;
        let g=&grant.grant;
        let previous=result.iter().rev().find(|(_,old,_)|old.space==ctx.space && old.principal==ctx.principal && old.branch==ctx.branch && old.epoch==ctx.epoch);
        if !profile.is_connection_only() || state!="PUBLISHED" || control.format!="PTDS-HEALTH7-CONTROL/1"
            || !["HEALTH7_INSTALL","HEALTH7_WITHDRAW"].contains(&control.operation.as_str())
            || control.grant_file.len()>32768 || control.grant_file_sha256!=canonical::sha256(control.grant_file.as_bytes())
            || control.grant_digest!=g.digest()? || g.asset_profile_digest!=profile.digest()?
            || g.space!=ctx.space || g.principal!=ctx.principal || g.branch!=ctx.branch || g.epoch!=ctx.epoch
            || control.previous_request.as_deref()!=previous.map(|(r,_,_)|r.as_str())
            || ptds_app::grants::uint(&control.control_revision)?!=previous.map_or(Ok(1),|(_,_,p)|ptds_app::grants::uint(&p.control_revision).map(|n|n+1))?
        {return Err(Error::new("HEALTH7_HISTORY"));}
        if let Some((_,_,prior))=previous {
            let pg=ptds_app::connect_contract::oura_policy::record_fields(&prior.grant_file).map_err(|_|Error::new("HEALTH7_HISTORY"))?;
            if control.operation=="HEALTH7_WITHDRAW" {
                if prior.operation!="HEALTH7_INSTALL" || prior.grant_file!=control.grant_file {return Err(Error::new("HEALTH7_HISTORY"));}
            } else if g.previous.as_deref()!=Some(prior.grant_digest.as_str())
                || ptds_app::grants::uint(&g.revision)?!=ptds_app::grants::uint(&pg.grant.revision)?+1 {
                return Err(Error::new("HEALTH7_HISTORY"));
            }
        } else if control.operation!="HEALTH7_INSTALL" || g.revision!="1" || g.previous.is_some() {
            return Err(Error::new("HEALTH7_HISTORY"));
        }
        let h=body(c,"SELECT body FROM confirmation WHERE request_id=?1",&id)?.ok_or_else(||Error::new("HEALTH7_HISTORY"))?;
        let expected=json!({"profile":profile,"profile_digest":profile.digest()?,"scope":control});
        let digest=canonical::digest("command/1",&json!({"operation":control.operation,"payload":expected,"request":id,"space":ctx.space,"principal":ctx.principal,"branch":ctx.branch}))?;
        if payload!=json!({"health7":control,"command_digest":digest}) || h["request"]!=id || h["operation"]!=control.operation
            || h["context"]!=canonical::value(&ctx)? || h["payload"]!=expected || h["payload_digest"]!=digest || h["policy"]!=profile.policy()? {
            return Err(Error::new("HEALTH7_HISTORY"));
        }
        result.push((id,ctx,control));
    }
    Ok(result)
}

#[derive(Clone)]
pub(crate) struct LivePermission {
    id: String,
    revision: u64,
    scope: PermissionScope,
    started: u64,
    deadline: u64,
    state: String,
    records: u64,
    bytes: u64,
    blocked: bool,
}
fn u(v: &Value, k: &str) -> Result<u64> {
    ptds_app::grants::uint(
        v[k].as_str()
            .ok_or_else(|| Error::new("PROVIDER_HISTORY"))?,
    )
}
fn body(c: &Connection, sql: &str, id: &str) -> Result<Option<Value>> {
    c.query_row(sql, [id], |r| r.get::<_, String>(0))
        .optional()
        .map_err(db)?
        .map(|v| decode(&v))
        .transpose()
}
fn job(c: &Connection, id: &str) -> Result<Option<(String, String, Value)>> {
    c.query_row(
        "SELECT kind,state,payload FROM job WHERE job_id=?1",
        [id],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        },
    )
    .optional()
    .map_err(db)?
    .map(|(k, s, p)| Ok((k, s, decode(&p)?)))
    .transpose()
}

// A release/6 foreground SAVE has a durable original number before requesting
// a page. The reviewed permission owns that number until the short publish
// transaction can use the database's single pending PROVIDER_SYNC slot.
fn reserved_foreground(c: &Connection, id: &str) -> Result<Option<FetchPlan>> {
    let raw = body(c, "SELECT json_extract(payload,'$.foreground_save') FROM job
        WHERE kind='PROVIDER_CONTROL' AND json_extract(payload,'$.foreground_save.request_id')=?1", id)?;
    raw.map(|v| serde_json::from_value(v).map_err(|_| Error::new("PROVIDER_HISTORY"))).transpose()
}

fn retire_reserved_foreground(c: &Connection, plan: &FetchPlan, state: &str, outcome: Option<&str>, at: &str) -> Result<()> {
    let mut payload = json!({"plan":plan, "command_digest":plan.digest()?, "terminal_audit_seq":null});
    if let Some(value) = outcome {
        payload["foreground_outcome"] = json!(value);
    }
    add_job(c, &plan.context, &plan.request_id, "PROVIDER_SYNC", "PENDING", &payload, "PROVIDER_INTENT", at)?;
    finish_job(c, &plan.request_id, state, at)
}

pub(crate) fn status(c: &Connection, id: &str, requester: &Context) -> Result<Option<Value>> {
    let ordinary=receipts::status(c,id,requester)?;
    if !crate::retirement::profile(c)?.connect.as_ref().is_some_and(|p|p.scoped_foreground_sleep()) {return Ok(ordinary);}
    let Some(plan) = reserved_foreground(c, id)? else { return Ok(ordinary); };
    if plan.context.space != requester.space || plan.context.principal != requester.principal {
        return Err(Error::new("BINDING_MISMATCH"));
    }
    if let Some(mut status)=ordinary {
        let (kind,_,payload)=job(c,id)?.ok_or_else(||Error::new("PROVIDER_HISTORY"))?;
        if kind!="PROVIDER_SYNC" || payload["plan"]!=canonical::value(&plan)? || !payload["standing_request"].is_null() {
            return Err(Error::new("REQUEST_CONFLICT"));
        }
        if payload["foreground_outcome"]=="UNCHANGED" && status["state"]=="CANCELLED" {
            status["outcome"]=json!("UNCHANGED");
        }
        return Ok(Some(status));
    }
    crate::grants::request_unused(c,id)?;
    let (revision,state):(i64,String) = c.query_row(
        "SELECT revision,state FROM provider_permission WHERE permission_id=?1 ORDER BY revision DESC LIMIT 1",
        [&plan.permission_id], |r| Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
    let live = state=="ACTIVE" && revision.to_string()==plan.permission_revision && plan.context==*requester;
    Ok(Some(json!({"request_id":id,"kind":"PROVIDER_SYNC","state":if live {"PENDING"} else {"INTERRUPTED"},
        "phase":"FOREGROUND_FETCH","durability":"PERSISTED","receipt":null})))
}

/// Read-only reconciliation inside the caller's audited day query. Reopening
/// can retire either a reserved foreground number or a pending sync job.
/// A new session alone is not evidence that the original was interrupted.
pub(crate) fn interrupted_sleep_day(
    c: &Connection, ctx: &Context, id: &str, connection: &str, day: &str, first: &str, last: &str,
) -> Result<bool> {
    if !crate::retirement::profile(c)?.connect.as_ref().is_some_and(|p| p.scoped_foreground_sleep()) {
        return Ok(false);
    }
    let Some(plan) = reserved_foreground(c, id)? else { return Ok(false) };
    if plan.request_id != id || plan.context.space != ctx.space
        || plan.context.principal != ctx.principal || plan.context.branch != ctx.branch
        || plan.connection_id != connection || plan.window.start_day != first
        || plan.window.end_day != last || day < first || day > last
    { return Ok(false); }

    let Some(original) = status(c, id, ctx)? else { return Ok(false) };
    if original["kind"] != "PROVIDER_SYNC" || original["request_id"] != id
        || original["state"] != "INTERRUPTED" || !original["receipt"].is_null()
    { return Ok(false); }
    // With no sync row yet, status can also describe a non-live binding.
    // Require the actual terminal permission in that case. Never infer it
    // from a timeout, a missing job, a pause or a changed session.
    let reserved = original["phase"] == "FOREGROUND_FETCH";
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM job g JOIN connect_connection x
           ON x.connection_id=?1 AND x.generation=?2 AND x.provider='WHOOP'
         WHERE g.job_id=?3 AND g.kind='PROVIDER_CONTROL' AND g.state='PUBLISHED'
           AND json_extract(g.payload,'$.operation')='GRANT_START'
           AND json_extract(g.payload,'$.foreground_save.request_id')=?4
           AND (NOT ?5 OR (SELECT state FROM provider_permission
                 WHERE permission_id=g.job_id ORDER BY revision DESC LIMIT 1)='INTERRUPTED'))",
        params![connection,plan.connection_generation,plan.permission_id,id,reserved], |r| r.get(0),
    ).map_err(db)
}

pub(crate) fn verify(c: &Connection, used: &mut BTreeSet<String>, claimed: &mut BTreeSet<i64>) -> Result<Vec<Verified>> {
    let result = receipts::verify(c,used,claimed)?;
    let mut q = c.prepare("SELECT j.job_id,j.payload,p.body FROM job j LEFT JOIN provider_permission p
        ON p.permission_id=j.job_id AND p.revision=1 WHERE json_type(j.payload,'$.foreground_save') IS NOT NULL").map_err(db)?;
    let mut rows=q.query([]).map_err(db)?;
    let mut reservations=BTreeSet::new();
    while let Some(row)=rows.next().map_err(db)? {
        let grant:String=row.get(0).map_err(db)?;
        let payload=decode(&row.get::<_,String>(1).map_err(db)?)?;
        let permission=decode(&row.get::<_,String>(2).map_err(db)?)?;
        let plan:FetchPlan=serde_json::from_value(payload["foreground_save"].clone()).map_err(|_|Error::new("PROVIDER_HISTORY"))?;
        let scope:PermissionScope=serde_json::from_value(permission["scope"].clone()).map_err(|_|Error::new("PROVIDER_HISTORY"))?;
        let profile=crate::retirement::profile(c)?;
        plan.validate()?;
        let whoop:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM connect_connection WHERE connection_id=?1
            AND generation=?2 AND provider='WHOOP')",params![plan.connection_id,plan.connection_generation],|r|r.get(0)).map_err(db)?;
        if !profile.connect.as_ref().is_some_and(|p|p.scoped_foreground_sleep()) || !whoop
            || payload["operation"]!="GRANT_START" || plan.permission_id!=grant || plan.permission_revision!="1"
            || plan.context!=scope.context || plan.connection_id!=scope.connection_id || plan.connection_generation!=scope.connection_generation
            || plan.window!=scope.window || plan.nature!=scope.nature || plan.admission_digest!=scope.admission_digest
            || !reservations.insert(plan.request_id.clone()) {return Err(Error::new("PROVIDER_HISTORY"));}
        if let Some((kind,_,saved))=job(c,&plan.request_id)? {
            if kind!="PROVIDER_SYNC" || saved["plan"]!=payload["foreground_save"] || !saved["standing_request"].is_null() {
                return Err(Error::new("PROVIDER_HISTORY"));
            }
        } else {
            // This is the unapplied SAVE number referenced by its confirmed
            // GRANT_START. Only the grant has a separate confirmation row.
            crate::grants::request_unused(c,&plan.request_id)?;
        }
    }
    Ok(result)
}
#[expect(
    clippy::too_many_arguments,
    reason = "Explicit transaction context and audit binding"
)]
fn add_job(
    c: &Connection,
    ctx: &Context,
    id: &str,
    kind: &str,
    state: &str,
    payload: &Value,
    op: &str,
    utc: &str,
) -> Result<()> {
    crate::grants::request_unused(c, id)?;
    c.execute("UPDATE space SET history_dirty=1", [])
        .map_err(db)?;
    let seq = audit(
        c,
        ctx,
        op,
        id,
        if kind == "PROVIDER_CONTROL" {
            "MAINTENANCE"
        } else {
            "BUSINESS"
        },
        "LOCAL_CONTROL",
        utc,
    )?;
    c.execute(
        "INSERT INTO job VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![
            id,
            kind,
            state,
            text(&canonical::value(ctx)?)?,
            revision(c)?,
            text(payload)?,
            seq
        ],
    )
    .map_err(db)?;
    Ok(())
}
#[expect(
    clippy::too_many_arguments,
    reason = "Append-only permission and its control/audit owner"
)]
fn permission_record(
    c: &Connection,
    ctx: &Context,
    id: &str,
    rev: u64,
    state: &str,
    scope: &PermissionScope,
    request: Option<&str>,
    clock_bounds: (u64, u64),
    op: &str,
    utc: &str,
) -> Result<()> {
    c.execute("UPDATE space SET history_dirty=1", [])
        .map_err(db)?;
    let seq = audit(c, ctx, op, id, "MAINTENANCE", "LOCAL_CONTROL", utc)?;
    let b = json!({"permission_id":id,"revision":rev.to_string(),"state":state,"scope":scope,"control_request":request,"started_ms":clock_bounds.0.to_string(),"deadline_ms":clock_bounds.1.to_string(),"audit_seq":seq.to_string(),"operation":op});
    if canonical::bytes(&b)?.len() > 4096 {
        return Err(Error::new("LIMIT_EXCEEDED"));
    }
    c.execute(
        "INSERT INTO provider_permission VALUES(?1,?2,?3,?4,?5)",
        params![id, rev as i64, state, text(&b)?, seq],
    )
    .map_err(db)?;
    Ok(())
}
pub(crate) struct PendingWhoopCheck {
    context: Context,
    connection: String,
    request: String,
    pause_revision: i64,
}

impl Store {
    /// Only the confirmed request in this open Store can complete the foreground CHECK.
    pub fn prepare_provider_check(&mut self, s: &Session, plan: &FetchPlan,
        profile: &ptds_app::provider_admission::AssetProfile, review: &mut dyn ptds_app::ports::Review,
        ids: &dyn Ids, clock: &dyn Clock) -> Result<Action> {
        let context = self.context(s)?;
        if plan.context != context { return Err(Error::new("PROVIDER_BINDING")); }
        if profile.whoop_standing() {return Err(Error::new("STANDING_INSTRUCTION_REQUIRED"));}
        let scoped = profile.connect.as_ref().is_some_and(|p| p.scoped_foreground_sleep());
        let revision = if scoped {
            if self.connect_provider(s, &plan.connection_id, &plan.connection_generation, clock)? != "WHOOP" {
                return Err(Error::new("PROVIDER_BINDING"));
            }
            let active = self.whoop_sleep_revision(s, &plan.connection_id)?;
            self.pending_whoop_check = None;
            Some(active)
        } else { None };
        let action = s.prepare_profile_action("PROVIDER_CHECK", plan.check_scope(), profile, review, ids, clock)?;
        if let Some(pause_revision) = revision {
            self.pending_whoop_check = Some(PendingWhoopCheck {
                context, connection: plan.connection_id.clone(), request: action.request().to_owned(), pause_revision,
            });
        }
        Ok(action)
    }

    pub fn invalidate_checks(&mut self, s: &Session, utc: &str) -> Result<()> {
        self.invalidate_health_selection(s,None,utc)
    }
    pub(crate) fn invalidate_health_selection(&mut self,s:&Session,target:Option<(&str,&BTreeSet<String>)>,utc:&str)->Result<()> {
        // Only the exact owning session can revoke its volatile prerequisite.
        // This precedes fallible physical/database checks, never another session's state.
        let supplied = s.context()?;
        if self.pending_whoop_check.as_ref().is_some_and(|pending| &pending.context == supplied
            && target.is_none_or(|(connection, _)| pending.connection == connection)) {
            self.pending_whoop_check = None;
        }
        if self.health7_access.as_ref().is_some_and(|a|&a.0.plan.context==supplied && target.is_none_or(|(id,_)|a.0.plan.connection_id==id)) {
            self.health7_access.take();
        }
        if self
            .current_check
            .as_ref()
            .is_some_and(|(c, id)| c == supplied && target.is_none_or(|(_,members)|members.contains(id)))
        {
            self.current_check = None;
        }
        let ctx = self.context(s)?;
        self.transact(|tx|{
            check_context(tx,s,&ctx.space,&ctx.principal)?;
            let mut q=tx.prepare("SELECT job_id,payload,state FROM job WHERE kind='PROVIDER_CHECK' AND state IN ('COMMITTED','PENDING') AND json_extract(context,'$.session')=?1 AND (?2 IS NULL OR json_extract(payload,'$.plan.connection_id')=?2)").map_err(db)?;
            let rows=q.query_map(params![ctx.session,target.map(|t|t.0)],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).map_err(db)?.collect::<std::result::Result<Vec<_>,_>>().map_err(db)?;drop(q);
            for (id,raw,state) in rows {
                let mut p=decode(&raw)?;
                // The one-shot CHECK grants no SAVE capability. Preserve its
                // completed diagnostic when the session forgets live permission.
                if state=="COMMITTED" && let Some(control)=p["health7_binding"]["grant_request"].as_str() {
                    let (_,_,data)=job(tx,control)?.ok_or_else(||Error::new("HEALTH7_HISTORY"))?;
                    let file=data["health7"]["grant_file"].as_str().ok_or_else(||Error::new("HEALTH7_HISTORY"))?;
                    let signed=ptds_app::connect_contract::oura_policy::record_fields(file).map_err(|_|Error::new("HEALTH7_HISTORY"))?;
                    if signed.grant.once_only() {signed.grant.check_only()?;continue;}
                }
                let seq=audit(tx,&ctx,"PROVIDER_TERMINAL",&id,"MAINTENANCE",s.release_channel()?,utc)?;
                p["terminal_audit_seq"]=json!(seq.to_string());
                tx.execute("UPDATE job SET state='CANCELLED',payload=?1 WHERE job_id=?2",params![text(&p)?,id]).map_err(db)?;
            }
            Ok(())
        })?;
        if self.provider_live.as_ref().is_some_and(|p|p.scope.context==ctx && target.is_none_or(|(id,_)|p.scope.connection_id==id) && matches!(p.state.as_str(),"ACTIVE"|"PAUSED"))
            && crate::retirement::profile(&self.conn)?.is_connection_only() {
            let mut p=self.provider_live.clone().unwrap();p.blocked=true;self.provider_live=Some(p.clone());
            self.transact_reserved(|tx|{
                permission_record(tx,&ctx,&p.id,p.revision+1,"INTERRUPTED",&p.scope,None,(p.started,p.deadline),"PROVIDER_PERMISSION",utc)?;
                interrupt_jobs(tx,Some(&p.id),"INTERRUPTED",utc)
            })?;
            p.state="INTERRUPTED".into();p.revision+=1;p.blocked=false;self.provider_live=Some(p);
        }
        Ok(())
    }
    pub fn provider_check(
        &mut self,
        s: &Session,
        action: &mut Action,
        result: &ptds_app::provider_api::Conformity,
        clock: &dyn Clock,
    ) -> Result<Value> {
        let ctx = self.context(s)?;
        self.require_owner(
            s,
            ptds_app::provider_admission::Operation::ConformityCheck,
            Some(&result.plan().window),
            clock,
        )?;
        let profile = crate::retirement::profile(&self.conn)?;
        action.verify_profile(&profile)?;
        let plan = result.plan();
        self.require_sleep_running(s,&plan.connection_id)?;
        if self.connect_provider(s, &plan.connection_id, &plan.connection_generation, clock)?
            != result.provider() || (profile.connect.as_ref().is_some_and(|p|p.scoped_foreground_sleep()) && result.provider() != "WHOOP")
        {
            return Err(Error::new("PROVIDER_BINDING"));
        }
        self.require_connect_binding(s, &plan.connection_id, &plan.connection_generation, clock)?;
        if profile.connect.as_ref().is_some_and(|p| p.scoped_foreground_sleep()) {
            let revision = self.whoop_sleep_revision(s, &plan.connection_id)?;
            if self.pending_whoop_check.as_ref().is_none_or(|p| p.context != ctx || p.connection != plan.connection_id
                || p.request != action.request() || p.pause_revision != revision) {
                return Err(Error::new("CANCELLED"));
            }
        }
        if action.operation() != "PROVIDER_CHECK"
            || plan.context != ctx
            || plan.request_id != action.request()
            || plan.nature != profile.nature
            || plan.admission_digest.as_deref() != Some(profile.digest()?.as_str())
            || action.payload()["scope"] != plan.check_scope()
        {
            return Err(Error::new("CHECK_BINDING_MISMATCH"));
        }
        let history = action.history();
        action.consume(s, clock)?;
        if profile.connect.as_ref().is_some_and(|p| p.scoped_foreground_sleep()) {
            self.pending_whoop_check = None;
        }
        self.transact(|tx| {
            business(tx)?;
            check_context(tx,s,&ctx.space,&ctx.principal)?;
            add_job(tx,&ctx,action.request(),"PROVIDER_CHECK","COMMITTED",
                &json!({"plan":plan,"command_digest":action.digest(),"checked_ms":clock.millis().to_string(),"state":"CHECK_PASSED_NO_SAVE_PERMISSION"}),
                "PROVIDER_CHECK",&clock.utc())?;
            tx.execute("INSERT INTO confirmation VALUES(?1,?2,?3)",params![action.request(),text(&history)?,clock.utc()]).map_err(db)?;
            Ok(())
        })?;
        let status = self.request_status(s, action.request(), &clock.utc())?;
        self.current_check = Some((ctx, action.request().to_owned()));
        Ok(status)
    }
    pub fn provider_start(
        &mut self,
        s: &Session,
        action: &mut Action,
        clock: &dyn Clock,
    ) -> Result<Value> {
        self.provider_start_checked(s, action, None, clock)
    }
    pub fn provider_start_checked(
        &mut self,
        s: &Session,
        action: &mut Action,
        check_request: Option<&str>,
        clock: &dyn Clock,
    ) -> Result<Value> {
        let ctx = self.context(s)?;
        let scope: PermissionScope = serde_json::from_value(action.payload().clone())
            .map_err(|_| Error::new("PROVIDER_PERMISSION_SCOPE"))?;
        scope.validate()?;
        self.require_owner(
            s,
            ptds_app::provider_admission::Operation::Save,
            Some(&scope.window),
            clock,
        )?;
        let profile = crate::retirement::profile(&self.conn)?;
        if scope.nature != profile.nature {
            return Err(Error::new("NATURE_PROFILE_MISMATCH"));
        }
        self.require_connect_binding(s, &scope.connection_id, &scope.connection_generation, clock)?;
        self.require_sleep_running(s,&scope.connection_id)?;
        if profile.connect.as_ref().is_some_and(|p|p.scoped_foreground_sleep())
            && self.connect_provider(s, &scope.connection_id, &scope.connection_generation, clock)? != "WHOOP" {
            return Err(Error::new("PROVIDER_BINDING"));
        }
        if scope.nature == "REAL" || profile.connect.is_some() {
            let id = check_request.ok_or_else(|| Error::new("CHECK_REQUIRED"))?;
            if self
                .current_check
                .as_ref()
                .is_none_or(|(c, r)| c != &ctx || r != id)
            {
                return Err(Error::new("CHECK_REQUIRED"));
            }
            let (kind, state, p) =
                job(&self.conn, id)?.ok_or_else(|| Error::new("CHECK_REQUIRED"))?;
            self.require_current_sleep_request(s, &scope.connection_id, id)?;
            let plan: FetchPlan = serde_json::from_value(p["plan"].clone())
                .map_err(|_| Error::new("CHECK_REQUIRED"))?;
            if kind != "PROVIDER_CHECK"
                || state != "COMMITTED"
                || plan.context != ctx
                || plan.connection_id != scope.connection_id
                || plan.connection_generation != scope.connection_generation
                || plan.window != scope.window
                || plan.nature != scope.nature
                || plan.admission_digest != scope.admission_digest
                || clock
                    .millis()
                    .checked_sub(u(&p, "checked_ms")?)
                    .is_none_or(|n| n >= 600000)
            {
                return Err(Error::new("CHECK_REQUIRED"));
            }
        }

        if scope.admission_digest.as_deref()
            != Some(crate::retirement::profile(&self.conn)?.digest()?.as_str())
        {
            return Err(Error::new("ASSET_PROFILE_MISMATCH"));
        }
        if action.operation() != "GRANT_START" || scope.context != ctx {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        if self
            .provider_live
            .as_ref()
            .is_some_and(|x| !matches!(x.state.as_str(), "REVOKED" | "INTERRUPTED" | "EXPIRED"))
        {
            return Err(Error::new("PROVIDER_PERMISSION_EXISTS"));
        }
        let id = action.request().to_owned();
        let digest = action.digest().to_owned();
        crate::grants::request_unused(&self.conn, &id)?;
        let started = clock.millis();
        let deadline = started
            .checked_add(ptds_app::grants::uint(&scope.duration_ms)?)
            .ok_or_else(|| Error::new("OVERFLOW"))?;
        let history = action.history();
        action.consume(s, clock)?;
        self.transact(|tx|{
            business(tx)?;check_context(tx,s,&ctx.space,&ctx.principal)?;
            add_job(tx,&ctx,&id,"PROVIDER_CONTROL","PUBLISHED",&json!({"operation":"GRANT_START","permission_id":id,"revision":"1","command_digest":digest,"check_request":check_request}),"PROVIDER_CONTROL",&clock.utc())?;
            tx.execute("INSERT INTO confirmation VALUES(?1,?2,?3)",params![id,text(&history)?,clock.utc()]).map_err(db)?;
            permission_record(tx,&ctx,&id,1,"ACTIVE",&scope,Some(&id),(started,deadline),"PROVIDER_PERMISSION",&clock.utc())
        })?;
        self.provider_live = Some(LivePermission {
            id: id.clone(),
            revision: 1,
            scope,
            started,
            deadline,
            state: "ACTIVE".into(),
            records: 0,
            bytes: 0,
            blocked: false,
        });
        self.request_status(s, &id, &clock.utc())
    }
    pub fn provider_control(
        &mut self,
        s: &Session,
        a: &mut Action,
        clock: &dyn Clock,
    ) -> Result<Value> {
        let ctx = self.context(s)?;
        let old = self
            .provider_live
            .clone()
            .ok_or_else(|| Error::new("PROVIDER_PERMISSION_INACTIVE"))?;
        if old.blocked {
            return Err(Error::new("UNKNOWN"));
        }
        if a.payload()
            != &json!({"permission_id":old.id,"expected_revision":old.revision.to_string()})
        {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        let state = match (a.operation(), old.state.as_str()) {
            ("GRANT_PAUSE", "ACTIVE") => "PAUSED",
            ("GRANT_RESUME", "PAUSED") if clock.millis() < old.deadline => "ACTIVE",
            ("GRANT_REVOKE", "ACTIVE" | "PAUSED") => "REVOKED",
            ("GRANT_DISCONNECT", "ACTIVE" | "PAUSED") => "INTERRUPTED",
            _ => return Err(Error::new("PROVIDER_CONTROL_STATE")),
        };
        crate::grants::request_unused(&self.conn, a.request())?;
        let history = a.history();
        a.consume(s, clock)?;
        self.provider_live.as_mut().unwrap().blocked = true;
        let result=self.transact_reserved(|tx|{
            check_context(tx,s,&ctx.space,&ctx.principal)?;
            add_job(tx,&ctx,a.request(),"PROVIDER_CONTROL","PUBLISHED",&json!({"operation":a.operation(),"permission_id":old.id,"revision":(old.revision+1).to_string(),"command_digest":a.digest()}),"PROVIDER_CONTROL",&clock.utc())?;
            tx.execute("INSERT INTO confirmation VALUES(?1,?2,?3)",params![a.request(),text(&history)?,clock.utc()]).map_err(db)?;
            permission_record(tx,&ctx,&old.id,old.revision+1,state,&old.scope,Some(a.request()),(old.started,old.deadline),"PROVIDER_PERMISSION",&clock.utc())?;
            interrupt_jobs(tx,Some(&old.id),"INTERRUPTED",&clock.utc())
        });
        if result.is_err() {
            self.poisoned = true;
            return Err(Error::new("UNKNOWN"));
        }
        self.provider_live = Some(LivePermission {
            revision: old.revision + 1,
            state: state.into(),
            blocked: false,
            ..old
        });
        self.request_status(s, a.request(), &clock.utc())
    }
    fn provider_permission(
        &self,
        s: &Session,
        plan: &FetchPlan,
        clock: &dyn Clock,
        records: usize,
        bytes: usize,
    ) -> Result<()> {
        let ctx = self.context(s)?;
        plan.validate()?;
        self.require_connect_binding(s, &plan.connection_id, &plan.connection_generation, clock)?;
        self.require_sleep_running(s,&plan.connection_id)?;
        self.require_owner(
            s,
            ptds_app::provider_admission::Operation::Save,
            Some(&plan.window),
            clock,
        )?;
        if self.poisoned {
            return Err(Error::new("UNKNOWN"));
        }
        let live = self
            .provider_live
            .as_ref()
            .ok_or_else(|| Error::new("PROVIDER_PERMISSION_INACTIVE"))?;
        if live.blocked {
            return Err(Error::new("UNKNOWN"));
        }
        if live.state != "ACTIVE"
            || clock.millis() < live.started
            || clock.millis() >= live.deadline
        {
            return Err(Error::new("PROVIDER_PERMISSION_INACTIVE"));
        }
        if plan.context != ctx
            || live.scope.context != ctx
            || plan.permission_id != live.id
            || plan.permission_revision != live.revision.to_string()
            || plan.connection_id != live.scope.connection_id
            || plan.connection_generation != live.scope.connection_generation
            || plan.window != live.scope.window
            || plan.nature != live.scope.nature
            || plan.nature != crate::retirement::profile(&self.conn)?.nature
            || plan.admission_digest != live.scope.admission_digest
            || plan.admission_digest.as_deref()
                != Some(crate::retirement::profile(&self.conn)?.digest()?.as_str())
        {
            return Err(Error::new("PROVIDER_BINDING_MISMATCH"));
        }
        if live.records + records as u64 > ptds_app::grants::uint(&live.scope.max_records)?
            || live.bytes + bytes as u64 > ptds_app::grants::uint(&live.scope.max_raw_bytes)?
        {
            return Err(Error::new("PROVIDER_QUOTA"));
        }
        self.require_current_sleep_request(s, &plan.connection_id, &plan.permission_id)?;
        Ok(())
    }
    pub fn provider_admit(
        &mut self,
        s: &Session,
        plan: &FetchPlan,
        clock: &dyn Clock,
    ) -> Result<Value> {
        self.admit_sync(s,plan,clock,false)
    }

    /// Keep network wait outside the single database publication slot. No
    /// live capability is recovered from this durable link on reopen.
    pub fn reserve_whoop_fetch(&mut self,s:&Session,plan:&FetchPlan,clock:&dyn Clock)->Result<()> {
        self.provider_permission(s,plan,clock,0,0)?;
        if !crate::retirement::profile(&self.conn)?.connect.as_ref().is_some_and(|p|p.scoped_foreground_sleep())
            || self.connect_provider(s,&plan.connection_id,&plan.connection_generation,clock)?!="WHOOP" {
            return Err(Error::new("PROVIDER_BINDING"));
        }
        self.transact(|tx|{
            business(tx)?;
            check_context(tx,s,&plan.context.space,&plan.context.principal)?;
            crate::grants::request_unused(tx,&plan.request_id)?;
            if reserved_foreground(tx,&plan.request_id)?.is_some(){return Err(Error::new("REQUEST_CONFLICT"));}
            let changed=tx.execute("UPDATE job SET payload=json_set(payload,'$.foreground_save',json(?1))
                WHERE job_id=?2 AND kind='PROVIDER_CONTROL' AND state='PUBLISHED'
                AND json_extract(payload,'$.operation')='GRANT_START' AND json_type(payload,'$.foreground_save') IS NULL",
                params![text(&canonical::value(plan)?)?,plan.permission_id]).map_err(db)?;
            if changed!=1 {return Err(Error::new("REQUEST_CONFLICT"));} Ok(())
        })
    }

    pub fn end_whoop_fetch(&mut self,s:&Session,plan:&FetchPlan,state:&str,clock:&dyn Clock)->Result<()> {
        let error = match state {
            "CANCELLED" => Error::new("CANCELLED"),
            "FAILED" => Error::new("PROVIDER_SYNC_FAILED"),
            _ => return Err(Error::new("INVALID_INPUT")),
        };
        self.end_whoop_failure(s, plan, true, &error, clock)
    }

    pub fn end_whoop_failure(
        &mut self, s: &Session, plan: &FetchPlan, save: bool, cause: &Error, clock: &dyn Clock,
    ) -> Result<()> {
        if self.context(s)? != plan.context {
            return Err(Error::new("PROVIDER_BINDING"));
        }
        plan.validate()?;
        let at = clock.utc();
        self.transact_reserved(|tx| {
            check_context(tx, s, &plan.context.space, &plan.context.principal)?;
            if save {
                if reserved_foreground(tx, &plan.request_id)?.as_ref() != Some(plan) {
                    return Err(Error::new("PROVIDER_BINDING"));
                }
                let state = match cause.code {
                    "CANCELLED" | "WHOOP_SLEEP_PAUSED" => "CANCELLED",
                    _ => "FAILED",
                };
                match job(tx, &plan.request_id)? {
                    Some((kind, current, payload)) => {
                        if kind != "PROVIDER_SYNC" || payload["plan"] != canonical::value(plan)? {
                            return Err(Error::new("REQUEST_CONFLICT"));
                        }
                        match current.as_str() {
                            "COMMITTED" => return Ok(()),
                            "CANCELLED" | "FAILED" => (),
                            "PENDING" => finish_job(tx, &plan.request_id, state, &at)?,
                            _ => return Err(Error::new("QUERY_ORIGINAL_REQUEST")),
                        }
                    }
                    None => retire_reserved_foreground(tx, plan, state, None, &at)?,
                }
            }
            crate::day_receipts::end_whoop_sleep_days(tx, plan, cause, &at)
        })
    }

    pub fn whoop_window_unchanged(&self,s:&Session,window:&CompleteWindow)->Result<bool> {
        let plan=window.plan();
        if self.context(s)?!=plan.context || window.provider()!="WHOOP" || window.count()==0 {
            return Err(Error::new("PROVIDER_BINDING"));
        }
        self.require_sleep_running(s,&plan.connection_id)?;
        let mut query=self.conn.prepare("SELECT content_version FROM provider_version
            WHERE connection_id=?1 AND collection=?2 AND vendor_id=?3 ORDER BY revision DESC LIMIT 1").map_err(db)?;
        for page in window.pages(){
            for record in &page.records{
                let latest:Option<String>=query.query_row(params![plan.connection_id,page.collection.label(),record.vendor_id],|row|row.get(0)).optional().map_err(db)?;
                if latest.as_ref()!=Some(&record.content_version){return Ok(false);}
            }
        }
        Ok(true)
    }

    pub fn finish_unchanged_whoop(&mut self,s:&Session,window:&CompleteWindow,clock:&dyn Clock)->Result<Value>{
        let plan=window.plan();
        self.provider_permission(s,plan,clock,0,0)?;
        if !self.whoop_window_unchanged(s,window)? {return Err(Error::new("REQUEST_CONFLICT"));}
        self.day_provider_checked(s,window,true,clock)?;
        self.end_foreground_fetch(s,plan,"CANCELLED",Some("UNCHANGED"),clock)?;
        self.request_status(s,&plan.request_id,&clock.utc())
    }

    fn end_foreground_fetch(&mut self,s:&Session,plan:&FetchPlan,state:&str,outcome:Option<&str>,clock:&dyn Clock)->Result<()> {
        if self.context(s)?!=plan.context || !matches!(state,"CANCELLED"|"FAILED")
            || reserved_foreground(&self.conn,&plan.request_id)?.as_ref()!=Some(plan) {return Err(Error::new("PROVIDER_BINDING"));}
        self.transact_reserved(|tx|{
            retire_reserved_foreground(tx, plan, state, outcome, &clock.utc())
        })
    }
    fn admit_sync(&mut self,s:&Session,plan:&FetchPlan,clock:&dyn Clock,standing:bool)->Result<Value> {
        self.context(s)?;
        let digest = plan.digest()?;
        if let Some(reserved)=reserved_foreground(&self.conn,&plan.request_id)?
            && (standing || reserved!=*plan) {return Err(Error::new("REQUEST_CONFLICT"));}
        if !standing && let Some((_,_,permission))=job(&self.conn,&plan.permission_id)?
            && let Some(original)=permission.get("foreground_save")
            && *original!=canonical::value(plan)? {return Err(Error::new("REQUEST_CONFLICT"));}
        if let Some((kind, _, p)) = job(&self.conn, &plan.request_id)? {
            if kind != "PROVIDER_SYNC" || p["command_digest"] != digest {
                return Err(Error::new("REQUEST_CONFLICT"));
            }
            return self.request_status(s, &plan.request_id, &clock.utc());
        }
        crate::grants::request_unused(&self.conn, &plan.request_id)?;
        let companion=crate::local_whoop::companion_connection(&self.conn,&plan.connection_id,&plan.connection_generation)?;
        if !standing && (companion || crate::retirement::profile(&self.conn)?.whoop_standing()) {return Err(Error::new("STANDING_INSTRUCTION_REQUIRED"));}
        if standing {self.standing_current(s,plan,clock)?;} else {self.provider_permission(s, plan, clock, 0, 0)?;}
        let health7=self.health7_access.as_ref().filter(|_|!companion).map(|a|a.0.binding.clone());
        self.transact(|tx| {
            business(tx)?;
            check_context(tx, s, &plan.context.space, &plan.context.principal)?;
            add_job(
                tx,
                &plan.context,
                &plan.request_id,
                "PROVIDER_SYNC",
                "PENDING",
                &if standing {
                    let mut intent=json!({"plan":plan,"command_digest":digest,"terminal_audit_seq":null,"standing_request":plan.permission_id});
                    if let Some(binding)=&health7 {intent["health7_binding"]=canonical::value(binding)?;}
                    intent
                }
                    else if let Some(binding)=&health7 {json!({"plan":plan,"command_digest":digest,"terminal_audit_seq":null,"health7_binding":binding})}
                    else {json!({"plan":plan,"command_digest":digest,"terminal_audit_seq":null})},
                "PROVIDER_INTENT",
                &clock.utc(),
            )
        })?;
        self.request_status(s, &plan.request_id, &clock.utc())
    }
    pub fn provider_end(
        &mut self,
        s: &Session,
        id: &str,
        state: &str,
        clock: &dyn Clock,
    ) -> Result<()> {
        self.context(s)?;
        if !["CANCELLED", "FAILED"].contains(&state) {
            return Err(Error::new("INVALID_INPUT"));
        }
        let r = self.transact_reserved(|tx| finish_job(tx, id, state, &clock.utc()));
        if r.is_err() {
            self.poisoned = true;
        }
        r
    }
    /// Record a bounded parsing failure before publication, against the original health SAVE.
    pub fn health7_end_fetch(&mut self, s: &Session, access: &Health7Access, error: &Error, clock: &dyn Clock) -> Result<()> {
        let plan = access.plan();
        let context = self.context(s)?;
        if context != plan.context || access.mode != Operation::Save {
            return Err(Error::new("HEALTH7_BINDING"));
        }
        let diagnostic = Health7Diagnostic::from_error(error.code);
        let state = if error.code == "CANCELLED" { "CANCELLED" } else { "FAILED" };
        let result = self.transact_reserved(|tx| {
            let (kind, _, payload) = job(tx, &plan.request_id)?.ok_or_else(|| Error::new("REQUEST_UNKNOWN"))?;
            if kind != "PROVIDER_SYNC" || payload["health7_binding"] != canonical::value(access.binding())?
                || payload["plan"] != canonical::value(plan)? {
                return Err(Error::new("HEALTH7_BINDING"));
            }
            finish_job(tx, &plan.request_id, state, &clock.utc())?;
            tx.execute("UPDATE job SET payload=json_set(payload,'$.health7_fetch_failure',?1) WHERE job_id=?2",
                params![canonical::value(&diagnostic)?.as_str(), plan.request_id]).map_err(db)?;
            Ok(())
        });
        if result.is_err() { self.poisoned = true; }
        result
    }
}
