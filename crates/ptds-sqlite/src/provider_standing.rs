//! A user starts/stops one background connection. Only the current owner of
//! this Store can create intents or turn a fetched window into a transaction.
use super::*;
use ptds_app::provider_api::{STANDING_POLICY, StandingControl, standing_windows};
#[path = "provider_standing/history.rs"]
mod history;
const WHOOP_CONTROL: &str = "PTDS-WHOOP-STANDING-CONTROL/1";

const BOUND_CONTROL: &str = "PTDS-OURA-STANDING-CONTROL/2";

const ZONED_CONTROL: &str = "PTDS-OURA-STANDING-CONTROL/3";

#[derive(Clone)]
struct Control {
    id: String,
    context: Context,
    scope: StandingControl,
    seq: i64,
}
fn same_owner(a: &Context, b: &Context) -> bool {
    a.space == b.space && a.principal == b.principal && a.branch == b.branch && a.epoch == b.epoch
}
fn windows(utc:&str, control:&StandingControl)->Result<Vec<provider_api::Window>> {
    if control.format == WHOOP_CONTROL {
        let zone = control.vendor_zone.as_deref().ok_or_else(|| Error::new("STANDING_BINDING"))?;
        let today = ptds_app::oura_calendar::vendor_today(utc, zone)?;
        return Ok(vec![provider_api::whoop_cycle_window(today)?]);
    }
    let mut windows=match &control.vendor_zone {
        Some(zone) => provider_api::standing_windows_for_day(ptds_app::oura_calendar::vendor_today(utc, zone)?)?,
        None => standing_windows(utc)?, // Replay the original meaning of legacy controls.
    };
    if control.health_grant.is_some() {
        // Each bounded health projection has its own closed end date. The
        // instruction's latest permitted window is checked again at commit.
        for window in &mut windows {window.last_completed_vendor_day=window.end_day.clone();}
    }
    Ok(windows)
}
fn live_zone(control: &StandingControl, clock: &dyn Clock) -> Result<()> {
    if control.health_grant.is_some() {
        let bound = control.vendor_zone.as_ref().ok_or_else(|| Error::new("OURA_VENDOR_ZONE_REQUIRED"))?;
        if bound != &clock.oura_zone()? { return Err(Error::new("OURA_VENDOR_ZONE_CHANGED")); }
    }
    Ok(())
}
fn read_control(row: &rusqlite::Row<'_>) -> rusqlite::Result<(String,String,String,i64)> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
}
fn parse_control((id,ctx,scope,seq):(String,String,String,i64)) -> Result<Control> {
    Ok(Control{id,context:serde_json::from_str(&ctx).map_err(|_|Error::new("STANDING_HISTORY"))?,
        scope:serde_json::from_str(&scope).map_err(|_|Error::new("STANDING_HISTORY"))?,seq})
}
const CONTROLS:&str="SELECT job_id,context,json_extract(payload,'$.standing_control'),audit_seq
    FROM job WHERE kind='PROVIDER_CONTROL' AND json_type(payload,'$.standing_control') IS NOT NULL";
fn provider_of(scope: &StandingControl) -> &'static str {
    if scope.format == WHOOP_CONTROL {"WHOOP"} else {"OURA"}
}
fn default_source(c:&Connection)->Result<&'static str> {
    Ok(if crate::retirement::profile(c)?.whoop_standing() {"WHOOP"} else {"OURA"})
}
fn latest(c:&Connection, before:i64, provider:&str)->Result<Option<Control>> {
    if !matches!(provider,"WHOOP"|"OURA") {return Err(Error::new("PROVIDER_BINDING"));}
    c.query_row(&format!("{CONTROLS} AND audit_seq < ?1
        AND (json_extract(payload,'$.standing_control.format')=?2)=?3 ORDER BY audit_seq DESC LIMIT 1"),params![before,WHOOP_CONTROL,provider=="WHOOP"],read_control)
        .optional().map_err(db)?.map(parse_control).transpose()
}

/// Read the last confirmed calendar even when the standing instruction is stopped.
impl Store {
pub(crate) fn whoop_trend_zone(c: &Connection, owner: &Context) -> Result<Option<String>> {
    let Some(control) = latest(c, i64::MAX, "WHOOP")?.filter(|r| same_owner(&r.context, owner)) else {
        return Ok(None);
    };
    control.scope.vendor_zone.map(Some).ok_or_else(|| Error::new("STANDING_BINDING"))
}
pub(crate) fn trend_end(c: &Connection, owner: &Context, utc: &str) -> Result<String> {
    let control = latest(c, i64::MAX, default_source(c)?)?.filter(|r| same_owner(&r.context, owner));
    let current_day=control.as_ref().is_some_and(|r|r.scope.format==WHOOP_CONTROL);
    let today = match control.and_then(|r| r.scope.vendor_zone) {
        Some(zone) => ptds_app::oura_calendar::vendor_today(utc, &zone)?,
        None => {
            // A space without a confirmed source timezone uses the Store's UTC calendar.
            provider_api::utc_calendar_day(utc)?
        }
    };
    if current_day {Ok(today.to_string())} else {Ok(today.previous_day().ok_or_else(|| Error::new("INVALID_DATE"))?.to_string())}
}
}

fn token_at(c:&Connection, scope:&StandingControl, context:&Context, seq:i64)->Result<()> {
    let valid:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM connect_connection cc JOIN job j ON j.job_id=cc.token_request
        WHERE cc.token_request=?1 AND cc.connection_id=?2 AND cc.generation=?3 AND cc.installation=?4 AND cc.provider=?10
        AND json_extract(j.context,'$.space')=?5 AND json_extract(j.context,'$.principal')=?6
        AND json_extract(j.context,'$.branch')=?7 AND json_extract(j.context,'$.epoch')=?8
        AND j.state='PUBLISHED' AND CAST(json_extract(j.payload,'$.terminal_audit_seq') AS INTEGER) < ?9
        AND coalesce(CAST(json_extract(j.payload,'$.disconnected_audit_seq') AS INTEGER),?9+1)>=?9
        AND NOT EXISTS(SELECT 1 FROM connect_connection later JOIN job newer ON newer.job_id=later.token_request
        WHERE later.connection_id=cc.connection_id AND CAST(later.generation AS INTEGER)>CAST(cc.generation AS INTEGER)
        AND newer.audit_seq<?9 AND (newer.state IN ('PUBLISHED','PENDING','DELIVERY_UNKNOWN')
        OR CAST(json_extract(newer.payload,'$.terminal_audit_seq') AS INTEGER)>=?9)))",
        params![scope.token_request,scope.connection_id,scope.generation,scope.installation,context.space,
        context.principal,context.branch,context.epoch,seq,if scope.format==WHOOP_CONTROL {"WHOOP"} else {"OURA"}],|r|r.get(0)).map_err(db)?;
    if valid { Ok(()) } else { Err(Error::new("STANDING_CONNECTION_CHANGED")) }
}

pub(super) fn verify_controls(c:&Connection, used:&mut BTreeSet<String>)->Result<()> {
    let profile=crate::retirement::profile(c)?;
    let mut q=c.prepare(&format!("{CONTROLS} ORDER BY audit_seq")).map_err(db)?;
    let mut chains = BTreeMap::<&str,Control>::new();
    for row in q.query_map([],read_control).map_err(db)? {
        let current=parse_control(row.map_err(db)?)?;
        let grant=&current.scope;
        let provider=provider_of(grant);
        let previous=chains.get(provider);
        let err=||Error::new("STANDING_HISTORY");
        let supported = match (&grant.health_grant,grant.format.as_str()) {
            (None,WHOOP_CONTROL) => profile.whoop_standing() || (crate::local_whoop::companion_connection(c,&grant.connection_id,&grant.generation)?
                && (!grant.enabled || crate::local_whoop::admitted_at(c,current.seq,&c.query_row("SELECT recorded_at FROM access_event WHERE seq=?1",[current.seq],|r|r.get::<_,String>(0)).map_err(db)?)?)),
            (None,STANDING_POLICY) => profile.is_standing(),
            (Some(binding),BOUND_CONTROL | ZONED_CONTROL) => profile.is_connection_only() && binding.installation==grant.installation
                && binding.asset_profile_digest==grant.profile_digest && binding.base_file_sha256==grant.release_sha256
                && binding.token_request==grant.token_request,
            _ => false,
        };
        let zone_valid = match (&grant.vendor_zone, grant.format.as_str()) {
            (Some(zone), ZONED_CONTROL | WHOOP_CONTROL) => ptds_app::oura_calendar::validate_name(zone).is_ok(),
            (None, STANDING_POLICY | BOUND_CONTROL) => true,
            _ => false,
        };
        if !zone_valid || !supported || grant.profile_digest!=profile.digest()?
            || grant.previous.as_deref()!=previous.as_ref().map(|p|p.id.as_str())
            || !history::valid_transition(c, previous, &current)?
            || (previous.as_ref().is_some_and(|old|old.scope.enabled)==grant.enabled
                && !(grant.enabled && grant.history_from.is_some() && previous.is_some_and(|old|old.scope.history_from!=grant.history_from)))
            || grant.release_sha256.len()!=64 || !grant.release_sha256.bytes().all(|b|b.is_ascii_hexdigit()&&!b.is_ascii_uppercase())
        {return Err(err());}
        opaque(&grant.installation)?;opaque(&grant.connection_id)?;opaque(&grant.token_request)?;
        if grant.enabled {
            token_at(c,&current.scope,&current.context,current.seq)?;
            if grant.health_grant.is_some() { verify_grant_at(c,&current,current.seq)?; }
        } else {
            let old=previous.as_ref().ok_or_else(err)?;
            let mut expected=old.scope.clone();expected.enabled=false;expected.previous=Some(old.id.clone());
            if &expected!=grant || !same_owner(&current.context,&old.context){return Err(err());}
        }
        let op=if grant.enabled{"GRANT_START"}else{"GRANT_REVOKE"};
        let h=body(c,"SELECT body FROM confirmation WHERE request_id=?1",&current.id)?.ok_or_else(err)?;
        let digest=canonical::digest("command/1",&json!({"operation":op,"payload":grant,"request":current.id,
            "space":current.context.space,"principal":current.context.principal,"branch":current.context.branch}))?;
        let (_,state,payload)=job(c,&current.id)?.ok_or_else(err)?;
        if state!="PUBLISHED" || payload!=json!({"standing_control":grant,"command_digest":digest})
            || h["context"]!=canonical::value(&current.context)? || h["request"]!=current.id || h["operation"]!=op
            || h["payload"]!=canonical::value(grant)? || h["payload_digest"]!=digest || h["policy"]!=profile.policy()?
            || !matches!(h["origin"].as_str(),Some("ENGINEERING"|"INTERACTIVE_UNVERIFIED"))
            || (profile.nature=="REAL" && h["origin"]!="INTERACTIVE_UNVERIFIED")
            || !used.insert(current.id.clone()) {return Err(err());}
        chains.insert(provider,current);
    }
    Ok(())
}
fn verify_grant_at(c:&Connection,control:&Control,seq:i64)->Result<()> {
    let scope=&control.scope;
    let binding=scope.health_grant.as_ref().ok_or_else(||Error::new("STANDING_SUPPLEMENT_REQUIRED"))?;
    let (id,raw,operation):(String,String,String)=c.query_row(
        "SELECT job_id,json_extract(payload,'$.health7.grant_file'),json_extract(payload,'$.health7.operation')
         FROM job WHERE kind='PROVIDER_CONTROL' AND json_type(payload,'$.health7')='object'
         AND json_extract(context,'$.branch')=?1 AND json_extract(context,'$.epoch')=?2 AND audit_seq<?3
         ORDER BY audit_seq DESC LIMIT 1",params![control.context.branch,control.context.epoch,seq],
         |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(db)?.ok_or_else(||Error::new("STANDING_SUPPLEMENT_REQUIRED"))?;
    let signed=ptds_app::connect_contract::oura_policy::record_fields(&raw).map_err(|_|Error::new("HEALTH7_HISTORY"))?;
    let g=&signed.grant;
    let conn=g.standing_connection()?;
    if (scope.history_from.as_deref().is_some_and(|v|!matches!(v,"LAST_7"|"LAST_14")) && g.window_policy != ptds_app::connect_contract::HISTORY_WINDOW_POLICY)
        || operation!="HEALTH7_INSTALL" || binding.grant_request!=id || g.digest()?!=binding.grant_digest
        || g.base_file_sha256!=scope.release_sha256 || g.base_release_digest!=binding.base_release_digest
        || g.projection!=binding.projection || g.installation!=scope.installation || g.asset_profile_digest!=scope.profile_digest
        || g.space!=control.context.space || g.principal!=control.context.principal || g.branch!=control.context.branch || g.epoch!=control.context.epoch
        || conn.connection_id!=scope.connection_id || conn.generation!=scope.generation || conn.token_request!=scope.token_request {
        return Err(Error::new("STANDING_BINDING"));
    }
    Ok(())
}
/// Only published refreshes of the same principal, installation, policy and connection can advance a standing WHOOP binding.
fn effective_control(c:&Connection, initial:&Control, seq:i64)->Result<Control> {
    let mut current=initial.clone();
    if current.scope.format!=WHOOP_CONTROL {return Ok(current);}
    let grant=&initial.scope;
    let mut q=c.prepare("SELECT cc.token_request,cc.generation,j.state,json_extract(j.payload,'$.operation'),json_extract(j.payload,'$.terminal_audit_seq'),j.context,cc.installation,cc.provider,cc.policy_version FROM connect_connection cc JOIN job j ON j.job_id=cc.token_request WHERE cc.connection_id=?1 AND CAST(cc.generation AS INTEGER)>CAST(?2 AS INTEGER) AND j.audit_seq<?3 ORDER BY CAST(cc.generation AS INTEGER)").map_err(db)?;
    let mut rows=q.query(params![grant.connection_id,grant.generation,seq]).map_err(db)?;
    let mut generation=ptds_app::grants::uint(&grant.generation)?;
    while let Some(row)=rows.next().map_err(db)? {
        let text=|i|row.get::<_,String>(i).map_err(db);
        let ctx:Context=serde_json::from_str(&text(5)?).map_err(|_|Error::new("STANDING_BINDING"))?;
        let terminal=row.get::<_,Option<String>>(4).map_err(db)?.and_then(|s|s.parse::<i64>().ok());
        generation=generation.checked_add(1).ok_or_else(||Error::new("GENERATION_LIMIT"))?;
        if !same_owner(&ctx,&initial.context) || text(2)?!="PUBLISHED" || text(3)?!="REFRESH" || terminal.is_none_or(|n|n>=seq) || text(6)?!=grant.installation || text(7)?!="WHOOP" || !(text(8)?=="8" || (text(8)?==ptds_app::connect_contract::whoop_local::LOCAL_VERSION && crate::local_whoop::companion_connection(c,&grant.connection_id,&text(1)?)?)) || text(1)?!=generation.to_string() {return Err(Error::new("STANDING_CONNECTION_CHANGED"));}
        current.scope.generation=text(1)?;current.scope.token_request=text(0)?;
    }
    Ok(current)
}

pub(super) fn check_at(c:&Connection,plan:&FetchPlan,seq:i64,utc:&str)->Result<StandingControl> {
    let provider: String = c.query_row("SELECT provider FROM connect_connection WHERE connection_id=?1 AND generation=?2",
        params![plan.connection_id,plan.connection_generation], |r|r.get(0)).map_err(|_|Error::new("STANDING_BINDING"))?;
    let latest=latest(c,seq,&provider)?.ok_or_else(||Error::new("STANDING_STOPPED"))?;
    if !latest.scope.enabled || latest.id!=plan.permission_id {return Err(Error::new("STANDING_STOPPED"));}
    let latest=effective_control(c,&latest,seq)?;
    if !same_owner(&latest.context,&plan.context) || plan.permission_revision!="1" || plan.nature!=crate::retirement::profile(c)?.nature
        || plan.connection_id!=latest.scope.connection_id || plan.connection_generation!=latest.scope.generation
        || plan.admission_digest.as_ref()!=Some(&latest.scope.profile_digest) || !history::permitted(utc,&latest.scope,&plan.window)? {
        return Err(Error::new("STANDING_BINDING"));
    }
    token_at(c,&latest.scope,&latest.context,seq)?;
    if latest.scope.health_grant.is_some(){verify_grant_at(c,&latest,seq)?;}
    Ok(latest.scope)
}
pub(super) fn verify_sync(c:&Connection,plan:&FetchPlan,seq:i64)->Result<()> {
    let utc:String=c.query_row("SELECT recorded_at FROM access_event WHERE seq=?1",[seq],|r|r.get(0)).map_err(db)?;
    check_at(c,plan,seq,&utc).map(|_|())
}
impl Store {
    pub(crate) fn standing_erasure_scope(&self,s:&Session,connection:&str)->Result<bool>{
        let ctx=self.context(s)?;
        let Some(last)=latest(&self.conn,i64::MAX-1,"OURA")? else{return Ok(false)};
        if last.scope.enabled && last.scope.connection_id==connection {return Err(Error::new("STOP_BEFORE_ERASURE"));}
        let matched:bool=self.conn.query_row("SELECT EXISTS(SELECT 1 FROM job WHERE kind='PROVIDER_CONTROL'
            AND state='PUBLISHED' AND json_extract(payload,'$.standing_control.format') IN (?1,?7)
            AND json_extract(payload,'$.standing_control.enabled')=1 AND json_extract(payload,'$.standing_control.connection_id')=?2
            AND json_extract(context,'$.space')=?3 AND json_extract(context,'$.principal')=?4
            AND json_extract(context,'$.branch')=?5 AND json_extract(context,'$.epoch')=?6)",
            params![BOUND_CONTROL,connection,ctx.space,ctx.principal,ctx.branch,ctx.epoch,ZONED_CONTROL],|r|r.get(0)).map_err(db)?;
        Ok(matched)
    }
    pub fn standing_connection(&mut self,s:&Session,clock:&dyn Clock)->Result<ptds_app::connect_contract::StandingConnection>{
        let record=self.connection_attempt_for(s,Some("OURA"),true,&clock.utc())?.ok_or_else(||Error::new("REAUTH_REQUIRED"))?;
        let field=|name:&str|record[name].as_str().map(str::to_owned).ok_or_else(||Error::new("STANDING_BINDING"));
        let binding=ptds_app::connect_contract::StandingConnection{connection_id:field("connection_id")?,generation:field("connection_generation")?,token_request:field("request_id")?};
        self.require_connect_binding(s,&binding.connection_id,&binding.generation,clock)?;
        Ok(binding)
    }
    /// List committed minimal Oura saves in this owner's current branch, newest first.
    pub fn standing_history(&mut self, s: &Session, before: Option<&str>, utc: &str) -> Result<Value> {
        let ctx = self.context(s)?;
        if let Some(id) = before { opaque(id)?; }
        self.audited(s, "PAGE", "OURA_STANDING_SAVES", utc, |c| {
            let mut q = c.prepare("WITH saves AS (
                SELECT j.job_id, j.audit_seq, t.recorded_at FROM job j JOIN provider_receipt r ON j.job_id=r.request_id
                LEFT JOIN access_event t ON t.seq=json_extract(j.payload,'$.terminal_audit_seq')
                    AND t.scope=j.job_id AND t.operation='PROVIDER_COMMIT'
                WHERE j.kind='PROVIDER_SYNC' AND j.state='COMMITTED' AND json_type(j.payload,'$.standing_request')='text'
                AND json_extract(r.body,'$.storage_format')='OURA-API-MINIMAL/1'
                AND json_extract(j.context,'$.space')=?1 AND json_extract(j.context,'$.principal')=?2
                AND json_extract(j.context,'$.branch')=?3 AND json_extract(j.context,'$.epoch')=?4)
                SELECT job_id,recorded_at FROM saves WHERE ?5 IS NULL OR audit_seq<(SELECT audit_seq FROM saves WHERE job_id=?5)
                ORDER BY audit_seq DESC LIMIT 21").map_err(db)?;
            let mut items = q.query_map(params![ctx.space,ctx.principal,ctx.branch,ctx.epoch,before],
                |r| Ok((r.get::<_,String>(0)?, r.get::<_,Option<String>>(1)?)))
                .map_err(db)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?;
            let more = items.len()>20;
            items.truncate(20);
            let requests: Vec<_> = items.iter().map(|(id, _)| id).collect();
            let times: BTreeMap<_, _> = items.iter().map(|(id, time)| (id, time)).collect();
            Ok(json!({"requests":requests,"committed_at":times,"more":more}))
        })
    }

    /// Read the exact receipt with its original revisions in the same audited snapshot.
    pub fn standing_saved_records(&mut self, s: &Session, id: &str, offset: usize, utc: &str) -> Result<Value> {
        opaque(id)?;
        let ctx = self.context(s)?;
        self.audited(s, "RECEIPT", id, utc, |c| {
            let reject = ||Error::new("STANDING_RECEIPT_UNAVAILABLE");
            let belongs = c.prepare("SELECT 1 FROM job WHERE job_id=?1 AND kind='PROVIDER_SYNC' AND state='COMMITTED'
                AND json_type(payload,'$.standing_request')='text' AND json_extract(context,'$.branch')=?2
                AND json_extract(context,'$.epoch')=?3").map_err(db)?.exists(params![id,ctx.branch,ctx.epoch]).map_err(db)?;
            if !belongs { return Err(reject()); }
            let status = crate::provider_ingest::status(c,id,&ctx)?.ok_or_else(reject)?;
            let receipt = &status["receipt"];
            if receipt["storage_format"]!=metrics::FORMAT || receipt["source"]!="Oura API" { return Err(reject()); }
            let refs = receipt["observations"].as_array().ok_or_else(reject)?;
            if offset >= refs.len() || offset % 50 != 0 { return Err(reject()); }
            let mut q = c.prepare("SELECT o.row_json FROM observation o JOIN provider_version v
                ON v.observation_id=o.observation_id AND v.revision=o.revision
                WHERE o.observation_id=?1 AND o.revision=?2 AND v.request_id=?3").map_err(db)?;
            let mut rows = Vec::new();
            for r in refs.iter().skip(offset).take(50) {
                let raw:String=q.query_row(params![r["observation_id"].as_str().ok_or_else(reject)?,
                    r["revision"].as_str().ok_or_else(reject)?,id], |row|row.get(0)).map_err(db)?;
                let row=decode(&raw)?;
                rows.push(json!({"id":r["observation_id"],"revision":r["revision"],"day":row["location"]["location"]["vendor_day"],
                    "metric":row["metric_id"],"value":row["canonical_value"],"unit":row["unit"]}));
            }
            Ok(json!({"request":id,"state":status["state"],"changes_deferred":receipt.get("deferred_observations").is_some(),"committed_at":status["outcome_at"],"source":receipt["source"],"rows":rows,
                "offset":offset,"more":offset+rows.len()<refs.len()}))
        })
    }
    pub fn standing_state(&mut self,s:&Session,utc:&str)->Result<Value>{
        let provider=default_source(&self.conn)?;
        self.standing_state_for(s,provider,utc)
    }
    pub fn standing_state_for(&mut self,s:&Session,provider:&str,utc:&str)->Result<Value>{
        self.audited(s,"STANDING_STATUS",provider,utc,|c|{
            let control=latest(c,i64::MAX-1,provider)?;
            let receipt:Option<(String,Option<String>,bool)>=c.query_row("SELECT j.job_id,t.recorded_at,json_type(r.body,'$.deferred_observations') IS NOT NULL FROM job j JOIN provider_receipt r ON r.request_id=j.job_id
                LEFT JOIN access_event t ON t.seq=json_extract(j.payload,'$.terminal_audit_seq') AND t.scope=j.job_id AND t.operation='PROVIDER_COMMIT'
                WHERE j.kind='PROVIDER_SYNC' AND j.state='COMMITTED'
                AND json_type(j.payload,'$.standing_request') IS NOT NULL
                AND EXISTS (SELECT 1 FROM connect_connection x WHERE x.connection_id=json_extract(j.payload,'$.plan.connection_id')
                AND x.generation=json_extract(j.payload,'$.plan.connection_generation') AND x.provider=?1)
                ORDER BY j.audit_seq DESC LIMIT 1",[provider],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(db)?;
            let (request, committed_at,changes_deferred) = receipt.map_or((None,None,false), |(id,time,deferred)| (Some(id),time,deferred));
            let history=history::status(c, control.as_ref(), utc)?;
            Ok(json!({"provider":provider,"history":history,"enabled":control.as_ref().is_some_and(|r|r.scope.enabled),
                "control_request":control.as_ref().map(|r|r.id.as_str()),"save_request":request,"committed_at":committed_at,"changes_deferred":changes_deferred}))
        })
    }
    pub fn standing_scope(&mut self,s:&Session,binding:Option<(&str,&str)>,clock:&dyn Clock)->Result<StandingControl>{
        let provider=default_source(&self.conn)?;
        self.standing_scope_for(s,provider,binding,clock)
    }
    pub fn standing_scope_for(&mut self,s:&Session,provider:&str,binding:Option<(&str,&str)>,clock:&dyn Clock)->Result<StandingControl>{
        let ctx=self.context(s)?;
        let profile=crate::retirement::profile(&self.conn)?;
        if !profile.is_standing() && !profile.is_connection_only() && !profile.whoop_standing() {return Err(Error::new("STANDING_PROFILE_REQUIRED"));}
        let local=provider=="WHOOP" && crate::local_whoop::has_companion(&self.conn)?;
        if provider!=default_source(&self.conn)? && !local {return Err(Error::new("PROVIDER_BINDING"));}
        let old=latest(&self.conn,i64::MAX-1,provider)?;
        let Some((connection,generation))=binding else {
            let old=old.filter(|o|o.scope.enabled && same_owner(&o.context,&ctx)).ok_or_else(||Error::new("STANDING_STOPPED"))?;
            return Ok(StandingControl{enabled:false,previous:Some(old.id),..old.scope});
        };
        self.require_connect_binding(s,connection,generation,clock)?;

        if self.connect_provider(s,connection,generation,clock)? != provider {
            return Err(Error::new("PROVIDER_BINDING"));
        }
        if old.as_ref().is_some_and(|o|o.scope.enabled){return Err(Error::new("STANDING_ALREADY_ENABLED"));}
        let health_grant=if !local && profile.is_connection_only(){Some(self.bound_health_grant(s,connection,generation,None,clock)?)}else{None};
        let (a,_)=self.runtime_admission.as_ref().ok_or_else(||Error::new("STANDING_PROFILE_REQUIRED"))?;
        let token=self.conn.query_row("SELECT token_request FROM connect_connection WHERE connection_id=?1 AND generation=?2 AND provider=?3",
            params![connection,generation,provider],|r|r.get(0)).map_err(db)?;
        let vendor_zone=if health_grant.is_some() || provider=="WHOOP" {
            let zone=clock.oura_zone()?;
            ptds_app::oura_calendar::vendor_today(&clock.utc(), &zone)?;
            Some(zone)
        } else { None };
        let history_from=old.as_ref().filter(|o|o.scope.connection_id==connection && o.scope.health_grant==health_grant)
            .and_then(|o|o.scope.history_from.clone());
        Ok(StandingControl{vendor_zone,history_from,format:if provider=="WHOOP"{WHOOP_CONTROL}else if health_grant.is_some(){ZONED_CONTROL}else{STANDING_POLICY}.into(),health_grant,enabled:true,previous:old.map(|r|r.id),
            installation:a.installation().into(),release_sha256:a.file_digest().into(),profile_digest:a.profile().digest()?,
            connection_id:connection.into(),generation:generation.into(),token_request:token})
    }
    pub fn standing_apply(&mut self,s:&Session,action:&mut Action,clock:&dyn Clock)->Result<Value>{
        self.standing_apply_checked(s, action, clock, || Ok(()))
    }

    /// The final check may only withdraw an existing, explicitly confirmed decision.
    /// A refused check rolls back the control, confirmation and audit together.
    pub fn standing_apply_checked(&mut self, s:&Session, action:&mut Action, clock:&dyn Clock,
        before_commit: impl FnOnce() -> Result<()>) -> Result<Value> {
        let control:StandingControl=serde_json::from_value(action.payload().clone()).map_err(|_|Error::new("STANDING_BINDING"))?;
        action.require_health_review(self.scope.is_production())?;
        let binding=control.enabled.then_some((control.connection_id.as_str(),control.generation.as_str()));
        let provider=provider_of(&control);
        let expected=if control.enabled && control.history_from.is_some() && latest(&self.conn,i64::MAX,provider)?.is_some_and(|old|old.scope.enabled) {
            self.history_scope(s,provider,control.history_from.as_deref().unwrap(),clock)?
        } else {self.standing_scope_for(s,provider,binding,clock)?};
        if expected!=control || action.operation()!=if control.enabled{"GRANT_START"}else{"GRANT_REVOKE"}{
            return Err(Error::new("STANDING_BINDING"));
        }
        let ctx=self.context(s)?;
        action.consume(s,clock)?;
        self.transact_reserved(|tx|{
            check_context(tx,s,&ctx.space,&ctx.principal)?;
            if latest(tx,i64::MAX-1,provider)?.map(|r|r.id)!=control.previous{return Err(Error::new("STANDING_BINDING"));}
            if control.enabled { token_at(tx, &control, &ctx, i64::MAX-1)?; }
            add_job(tx,&ctx,action.request(),"PROVIDER_CONTROL","PUBLISHED",
                &json!({"standing_control":control,"command_digest":action.digest()}),"PROVIDER_CONTROL",&clock.utc())?;
            tx.execute("INSERT INTO confirmation VALUES(?1,?2,?3)",params![action.request(),text(&action.history())?,clock.utc()]).map_err(db)?;
            before_commit()
        })?;
        if !control.enabled && provider=="OURA" { self.forget_health7(); }
        self.standing_state_for(s,provider,&clock.utc())
    }
    /// Preview an explicit new instruction while the same WHOOP connection is rotating.
    /// It cannot fetch or commit. standing_apply must rederive the entire scope after publication.
    pub fn standing_after_refresh_preview(&self,s:&Session,request:&str,clock:&dyn Clock)->Result<StandingControl>{
        let ctx=self.context(s)?;
        let (admission,_)=self.runtime_admission.as_ref().ok_or_else(||Error::new("STANDING_PROFILE_REQUIRED"))?;
        if crate::local_whoop::has_companion(&self.conn)?{
            crate::local_whoop::verified_now(&self.conn,admission,clock)?;
        }else{
            if !admission.profile().whoop_standing(){return Err(Error::new("STANDING_PROFILE_REQUIRED"));}
            admission.provider("WHOOP",ptds_app::connect_contract::unix(clock)?)?;
        }
        let stopped=latest(&self.conn,i64::MAX-1,"WHOOP")?
            .filter(|r|!r.scope.enabled && r.scope.format==WHOOP_CONTROL && same_owner(&r.context,&ctx))
            .ok_or_else(||Error::new("STANDING_BINDING"))?;
        let (generation,context):(String,String)=self.conn.query_row(
            "SELECT c.generation,j.context FROM connect_connection c JOIN job j ON j.job_id=c.token_request
             WHERE c.token_request=?1 AND c.connection_id=?2 AND c.provider='WHOOP' AND c.installation=?3
             AND j.state IN ('PENDING','PUBLISHED') AND json_extract(j.payload,'$.operation')='REFRESH'
             AND json_extract(j.payload,'$.disconnected_audit_seq') IS NULL",
            params![request,stopped.scope.connection_id,admission.installation()],|r|Ok((r.get(0)?,r.get(1)?)))
            .optional().map_err(db)?.ok_or_else(||Error::new("STANDING_BINDING"))?;
        let token_context:Context=serde_json::from_str(&context).map_err(|_|Error::new("STORAGE_CORRUPT"))?;
        if !same_owner(&ctx,&token_context)||stopped.scope.release_sha256!=admission.file_digest()
            ||stopped.scope.profile_digest!=admission.profile().digest()? {return Err(Error::new("STANDING_BINDING"));}
        let zone=clock.oura_zone()?;
        ptds_app::oura_calendar::vendor_today(&clock.utc(),&zone)?;
        Ok(StandingControl{enabled:true,previous:Some(stopped.id),generation,token_request:request.into(),
                           vendor_zone:Some(zone),..stopped.scope})
    }
    pub fn standing_plans(&self,s:&Session,ids:&dyn Ids,clock:&dyn Clock)->Result<Vec<FetchPlan>> {
        let provider=default_source(&self.conn)?;
        self.standing_plans_for(s,provider,ids,clock)
    }
    pub fn standing_plans_for(&self,s:&Session,provider:&str,ids:&dyn Ids,clock:&dyn Clock)->Result<Vec<FetchPlan>> {
        let control=latest(&self.conn,i64::MAX-1,provider)?.filter(|r|r.scope.enabled).ok_or_else(||Error::new("STANDING_STOPPED"))?;
        let control=effective_control(&self.conn,&control,i64::MAX-1)?;
        live_zone(&control.scope,clock)?;
        let nature=crate::retirement::profile(&self.conn)?.nature;
        let scheduled=if control.scope.history_from.is_some(){
            vec![history::next(&self.conn,&control,&clock.utc())?]
        }else{windows(&clock.utc(),&control.scope)?};
        scheduled.into_iter().map(|window|{
            let plan=FetchPlan{context:self.context(s)?,connection_id:control.scope.connection_id.clone(),connection_generation:control.scope.generation.clone(),
                request_id:ids.next()?,permission_id:control.id.clone(),permission_revision:"1".into(),window,nature:nature.clone(),
                admission_digest:Some(control.scope.profile_digest.clone())};
            self.standing_current(s,&plan,clock)?;
            Ok(plan)
        }).collect()
    }
    pub(crate) fn standing_current(&self,s:&Session,plan:&FetchPlan,clock:&dyn Clock)->Result<()> {
        if self.poisoned {return Err(Error::new("UNKNOWN"));}
        plan.validate()?;
        let grant=check_at(&self.conn,plan,i64::MAX-1,&clock.utc())?;
        live_zone(&grant,clock)?;
        self.require_connect_binding(s,&plan.connection_id,&plan.connection_generation,clock)?;
        let (a,ctx)=self.runtime_admission.as_ref().ok_or_else(||Error::new("STANDING_PROFILE_REQUIRED"))?;
        if grant.health_grant.is_some() {
            a.check_health_profile()?;
            a.current(ptds_app::connect_contract::unix(clock)?)?;
            if a.is_production(){self.check_health_file(a,clock)?;}
        } else if grant.format==WHOOP_CONTROL && crate::local_whoop::companion_connection(&self.conn,&plan.connection_id,&plan.connection_generation)? {
            crate::local_whoop::verified_now(&self.conn,a,clock)?;
        } else if grant.format == WHOOP_CONTROL && a.profile().whoop_standing() {
            a.provider("WHOOP", ptds_app::connect_contract::unix(clock)?)?;
        } else if !a.profile().is_standing() || a.is_production(){return Err(Error::new("STANDING_PROFILE_REQUIRED"));}
        if a.file_digest()!=grant.release_sha256 || a.installation()!=grant.installation
            || ctx!=&plan.context || self.context(s)?!=plan.context {return Err(Error::new("STANDING_BINDING"));}
        Ok(())
    }
    pub fn standing_access(&mut self,s:&Session,plan:&FetchPlan,clock:&dyn Clock)->Result<Health7Access>{
        self.standing_current(s,plan,clock)?;
        let control=check_at(&self.conn,plan,i64::MAX-1,&clock.utc())?;
        let bound=self.bound_health_grant(s,&plan.connection_id,&plan.connection_generation,None,clock)?;
        if control.health_grant.as_ref()!=Some(&bound){return Err(Error::new("STANDING_BINDING"));}
        let access=self.access_for_binding(s,plan,Operation::Save,None,bound,clock)?;
        self.health7_access=Some(Health7Owner(access.clone()));
        Ok(access)
    }
    /// This is a poll, not a user import. Validate both terminal collections but
    /// preserve source bytes only when this connection contributes new facts or revisions.
    pub fn standing_publish(&mut self,s:&Session,window:&CompleteWindow,ids:&dyn Ids,clock:&dyn Clock,cancel:&dyn Fn()->bool)->Result<Value>{
        let plan=window.plan();
        self.standing_current(s,plan,clock)?;
        window.revalidate()?;
        let local=crate::local_whoop::companion_connection(&self.conn,&plan.connection_id,&plan.connection_generation)?;
        if !local && crate::retirement::profile(&self.conn)?.is_connection_only(){
            self.require_health7_operation(s,Operation::Save,Some(&plan.window),clock)?;
            let access=&self.health7_access.as_ref().ok_or_else(||Error::new("STANDING_BINDING"))?.0;
            access.page(plan,clock)?;
            window.validate_health7()?;
        }
        if cancel(){return Err(Error::new("CANCELLED"));}
        let profile=crate::retirement::profile(&self.conn)?;
        let is_whoop=local || profile.whoop_standing();
        if window.provider()!=if is_whoop {"WHOOP"} else {"OURA"} || (is_whoop && window.pages().first().is_none_or(|p|p.collection!=provider_api::Collection::Cycle)) {return Err(Error::new("PROVIDER_BINDING"));}
        if let Some((kind,_,payload))=job(&self.conn,&plan.request_id)? {
            if kind!="PROVIDER_SYNC" || payload["standing_request"]!=plan.permission_id
                || payload["command_digest"]!=plan.digest()? {return Err(Error::new("REQUEST_CONFLICT"));}
            return self.request_status(s,&plan.request_id,&clock.utc());
        }
        if !local && self.health7_access.is_some() {
            let selection=metrics::select(&self.conn,window)?;
            if selection.fresh.is_empty(){
                if !selection.deferred.is_empty(){return Err(Error::new("METRIC_REVISION_NOT_ADMITTED"));}
                self.day_provider_checked(s,window,true,clock)?;
                return Ok(json!({"state":"UNCHANGED","instruction":plan.permission_id}));
            }
        } else {
            let mut q=self.conn.prepare("SELECT content_version FROM provider_version WHERE connection_id=?1 AND collection=?2 AND vendor_id=?3 ORDER BY revision DESC LIMIT 1").map_err(db)?;
            let mut changed=false;
            for p in window.pages() {
                for record in &p.records {
                    let prior:Option<String>=q.query_row(params![plan.connection_id,p.collection.label(),record.vendor_id],|r|r.get(0)).optional().map_err(db)?;
                    if prior.as_ref()!=Some(&record.content_version) {changed=true;break;}
                }
                if changed{break;}
            }
            drop(q);
            if !changed {
                self.day_provider_checked(s,window,true,clock)?;
                return Ok(json!({"state":"UNCHANGED","instruction":plan.permission_id}));
            }
        }
        self.admit_sync(s,plan,clock,true)?;
        self.provider_commit(s,window,ids,clock,cancel)
    }
}
