use super::*;
use ptds_app::provider_api::{Window, date};

const TABLE: &str = "device_history_coverage";
fn invalid() -> Error { Error::new("HISTORY_SCOPE_INVALID") }

fn first_week(control: &StandingControl, utc: &str) -> Result<Window> {
    windows(utc, control)?.into_iter().next().ok_or_else(invalid)
}

fn lower_bound(from: &str, upper: &str) -> Result<()> {
    provider_api::history_start_day(from,upper).map(|_|())
}

fn within_legacy(choice:&str)->bool { matches!(choice,"LAST_7"|"LAST_14") }
fn supported(c: &Connection, scope: &StandingControl) -> Result<bool> {
    if scope.format == WHOOP_CONTROL { return Ok(true); }
    let Some(binding) = &scope.health_grant else { return Ok(false) };
    // The permission names the original signed grant, also reverified at fetch and commit.
    let policy: Option<String> = c.query_row(
        "SELECT json_extract(json_extract(payload,'$.health7.grant_file'),'$.grant.window_policy')
         FROM job WHERE job_id=?1 AND kind='PROVIDER_CONTROL'",
        [&binding.grant_request], |r| r.get(0)).optional().map_err(db)?.flatten();
    Ok(policy.as_deref() == Some(ptds_app::connect_contract::HISTORY_WINDOW_POLICY))
}

pub(super) fn valid_transition(c: &Connection, prev: Option<&Control>, current: &Control) -> Result<bool> {
    let Some(from) = &current.scope.history_from else { return Ok(true) };
    let Some(prev) = prev else {return Ok(false)};
    if (!within_legacy(from) && !supported(c, &current.scope)?) || !same_owner(&prev.context, &current.context)
        || current.scope.connection_id != prev.scope.connection_id {return Ok(false);}
    if !current.scope.enabled { return Ok(prev.scope.history_from.as_ref() == Some(from)); }
    if prev.scope.enabled {
        let mut expected = effective_control(c,prev,current.seq)?.scope;
        expected.history_from = Some(from.clone());
        expected.previous = Some(prev.id.clone());
        if current.scope != expected {return Ok(false);}
    } else if prev.scope.history_from.as_ref() != Some(from) {return Ok(false);}
    let utc:String=c.query_row("SELECT recorded_at FROM access_event WHERE seq=?1",[current.seq],|r|r.get(0)).map_err(db)?;
    let local_day=ptds_app::oura_calendar::vendor_today(&utc,current.scope.vendor_zone.as_deref().unwrap_or("UTC"))?;
    Ok(lower_bound(from,&local_day.to_string()).is_ok())
}

pub(super) fn permitted(utc: &str, control: &StandingControl, window: &Window) -> Result<bool> {
    let original=windows(utc,control)?;
    let Some(choice)=&control.history_from else {return Ok(original.contains(window));};
    let from=provider_api::history_start_day(choice,&original.first().ok_or_else(invalid)?.end_day)?;
    if within_legacy(choice) && !original.contains(window) && control.format!=WHOOP_CONTROL{return Ok(false);}
    let anchor=&original.first().ok_or_else(invalid)?.end_day;
    Ok(window.start_day >= from && window.end_day <= *anchor && window.validate().is_ok())
}

fn coverage_key(control:&Control)->Result<String>{
    canonical::digest("input/1",&json!([control.context.space,control.context.principal,control.context.branch,
        control.context.epoch,control.scope.connection_id,control.scope.history_from,control.scope.vendor_zone]))
}
fn coverage(c:&Connection,control:&Control)->Result<Option<(String,String)>> {
    let exists:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1)",[TABLE],|r|r.get(0)).map_err(db)?;
    if !exists {return Ok(None);}
    c.query_row("SELECT oldest,newest FROM device_history_coverage WHERE owner_key=?1",[coverage_key(control)?],
        |r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)
}
pub(super) fn next(c:&Connection,control:&Control,utc:&str)->Result<Window>{
    let recent=first_week(&control.scope,utc)?;
    let from=control.scope.history_from.as_deref().ok_or_else(invalid)?;
    let from=provider_api::history_start_day(from,&recent.end_day)?;
    let Some((oldest,newest))=coverage(c,control)? else{return Ok(recent)};
    if newest != recent.end_day || oldest<=from {return Ok(recent);}
    provider_api::previous_history_window(&oldest,&from)
}
pub(super) fn status(c:&Connection,control:Option<&Control>,utc:&str)->Result<Value>{
    let Some(control)=control else{return Ok(Value::Null)};
    let range=windows(utc,&control.scope)?;
    let first=range.first().ok_or_else(invalid)?;
    let last=range.last().ok_or_else(invalid)?;
    let bounds=if control.scope.history_from.is_some(){coverage(c,control)?}else{None};
    let next=control.scope.history_from.as_ref().map(|_|next(c,control,utc)).transpose()?;
    let target=control.scope.history_from.as_deref().map(|v|provider_api::history_start_day(v,&first.end_day)).transpose()?;
    Ok(json!({"target":target,"next":next,"available":supported(c,&control.scope)?,"from":control.scope.history_from,
        "covered_from":bounds.as_ref().map(|v|&v.0),"latest":first.end_day,"permitted_from":last.start_day}))
}

impl Store {
    pub fn history_scope(&mut self,s:&Session,provider:&str,from:&str,clock:&dyn Clock)->Result<StandingControl>{
        self.require_owner_access(s,clock)?;
        let old=latest(&self.conn,i64::MAX-1,provider)?.filter(|p|p.scope.enabled).ok_or_else(||Error::new("STANDING_STOPPED"))?;
        let actual=effective_control(&self.conn,&old,i64::MAX-1)?;
        if !same_owner(&self.context(s)?,&actual.context) || (!within_legacy(from) && !supported(&self.conn,&actual.scope)?) ||
            actual.scope.history_from.as_deref()==Some(from) {return Err(invalid());}
        self.require_connect_binding(s,&actual.scope.connection_id,&actual.scope.generation,clock)?;
        let today=ptds_app::oura_calendar::vendor_today(&clock.utc(),actual.scope.vendor_zone.as_deref().unwrap_or("UTC"))?;
        lower_bound(from,&today.to_string())?;
        Ok(StandingControl{previous:Some(old.id),history_from:Some(from.into()),..actual.scope})
    }
    /// Record coverage after the normal save (or a fully read empty window). A lost checkpoint
    /// is safe to retry through the same storage deduplication and revision checks.
    pub fn standing_window_checked(&mut self,s:&Session,plan:&FetchPlan,clock:&dyn Clock)->Result<bool>{
        let scope=check_at(&self.conn,plan,i64::MAX-1,&clock.utc())?;
        let Some(from)=scope.history_from.as_ref() else{return Ok(false)};
        self.standing_current(s,plan,clock)?;
        self.transact(|tx|{
            let control=latest(tx,i64::MAX-1,provider_of(&scope))?.ok_or_else(invalid)?;
            if control.id!=plan.permission_id || !control.scope.enabled {return Err(Error::new("STANDING_STOPPED"));}
            let expected=next(tx,&control,&clock.utc())?;
            if expected!=plan.window {return Ok(false);}
            let old=coverage(tx,&control)?;
            let (mut first,mut last)=(date(&plan.window.start_day)?,date(&plan.window.end_day)?);
            if let Some((a,b))=old{
                let (a,b)=(date(&a)?,date(&b)?);
                if first<=b.next_day().unwrap_or(b)&&last>=a.previous_day().unwrap_or(a){first=first.min(a);last=last.max(b);}
            }
            tx.execute_batch("CREATE TABLE IF NOT EXISTS device_history_coverage(owner_key TEXT PRIMARY KEY,oldest TEXT NOT NULL,newest TEXT NOT NULL) STRICT").map_err(db)?;
            tx.execute("INSERT INTO device_history_coverage VALUES(?1,?2,?3) ON CONFLICT(owner_key) DO UPDATE SET oldest=excluded.oldest,newest=excluded.newest",
                params![coverage_key(&control)?,first.to_string(),last.to_string()]).map_err(db)?;
            Ok(first>date(&provider_api::history_start_day(from,&first_week(&scope,&clock.utc())?.end_day)?)?)
        })
    }
}
