//! Per-day sync outcomes in the selected encrypted Store. A complete, validated page
//! can attest an empty date. A transport error cannot. Observations keep their original IDs.
use crate::{Store,check_context,db,opaque};
use ptds_app::{Error,Result,commands::{Context,Session},ports::Clock,provider_api::{Collection,CompleteWindow,FetchPlan,date}};
use rusqlite::{Connection,OptionalExtension,params};
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};

const STEPS:&str="ACTIVITY.STEPS";
const SLEEP:&str="SLEEP.PERIOD_DURATION";
const SCHEMA:&str="CREATE TABLE IF NOT EXISTS day_sync_receipt (
  space TEXT NOT NULL, principal TEXT NOT NULL, branch TEXT NOT NULL, connection TEXT NOT NULL,
  brand TEXT NOT NULL, metric TEXT NOT NULL, day TEXT NOT NULL, request TEXT NOT NULL,
  first_day TEXT NOT NULL, last_day TEXT NOT NULL, zone TEXT, attempted TEXT NOT NULL,
  checked TEXT NOT NULL, outcome TEXT NOT NULL, received INTEGER, originals TEXT NOT NULL,
  PRIMARY KEY(space,principal,branch,connection,brand,metric,day,request));
  CREATE INDEX IF NOT EXISTS day_sync_lookup ON day_sync_receipt(space,principal,branch,brand,connection,metric,day,attempted DESC)";
fn present(c:&Connection)->Result<bool>{
    c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='day_sync_receipt' AND type='table')",[],|r|r.get(0)).map_err(db)
}
pub(crate) fn erase_oura(c:&Connection, connection:&str)->Result<()>{
    if present(c)?{c.execute("DELETE FROM day_sync_receipt WHERE brand='OURA' AND connection=?1",[connection]).map_err(db)?;}
    Ok(())
}

struct Attempt<'a>{
    ctx:&'a Context,connection:&'a str,brand:&'a str,metric:&'a str,id:&'a str,
    start:&'a str,end:&'a str,zone:Option<&'a str>,at:&'a str,checked:&'a str,
}
#[derive(Default)]
struct Outcome{count:u32,exact:u32,originals:BTreeSet<String>}
impl Attempt<'_>{
    fn record(&self,c:&Connection,stage:&str,completed:Option<&BTreeMap<String,Outcome>>)->Result<()>{
        let mut d=date(self.start)?;
        let end=date(self.end)?;
        if end<d || (end-d).whole_days()>27 {return Err(Error::new("WINDOW_NOT_ADMITTED"));}
        opaque(self.id)?;opaque(self.connection)?;
        c.execute_batch(SCHEMA).map_err(db)?;
        let mut write=c.prepare("INSERT INTO day_sync_receipt
          (space,principal,branch,connection,brand,metric,day,request,first_day,last_day,zone,attempted,checked,outcome,received,originals)
          VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?16,?13,?14,?15)
          ON CONFLICT(space,principal,branch,connection,brand,metric,day,request) DO UPDATE SET
          checked=excluded.checked,outcome=excluded.outcome,received=excluded.received,originals=excluded.originals
          WHERE day_sync_receipt.outcome='STARTED' AND excluded.outcome!='STARTED'").map_err(db)?;
        loop{
            let day=d.to_string();
            let rows=completed.and_then(|days|days.get(&day));
            let count=completed.map(|_|rows.map_or(0,|r|r.count));
            let outcome=match (count,rows){
                (Some(0),_)=>"VENDOR_EMPTY",
                (Some(_),Some(r)) if r.exact==0=>"FIELD_MISSING",
                (Some(_),_) if stage=="CHECKED_NOT_SAVED"=>"CHECKED_NOT_SAVED",
                (Some(_),Some(r)) if r.originals.is_empty()=>"RETURNED_NOT_SAVED",
                _=>stage,
            };
            let originals=rows.map(|r|json!(r.originals)).unwrap_or_else(||json!([]));
            write.execute(params![self.ctx.space,self.ctx.principal,self.ctx.branch,self.connection,
                self.brand,self.metric,day,self.id,self.start,self.end,self.zone,self.at,outcome,count,
                originals.to_string(),self.checked]).map_err(db)?;
            if d==end{break;}
            d=d.next_day().ok_or(Error::new("INVALID_DATE"))?;
        }
        Ok(())
    }
}

fn series(brand:&str,collection:Collection)->Result<&'static str>{
    match (brand,collection){
        ("OURA",Collection::DailyActivity)|("WHOOP",Collection::Cycle)=>Ok(STEPS),
        ("OURA"|"WHOOP",Collection::Sleep)=>Ok(SLEEP),
        _=>Err(Error::new("PROVIDER_BINDING")),
    }
}
fn provider_attempt<'a>(plan:&'a FetchPlan,brand:&'a str,metric:&'a str,zone:Option<&'a str>,at:&'a str)->Attempt<'a>{
    Attempt{ctx:&plan.context,connection:&plan.connection_id,brand,metric,id:&plan.request_id,start:&plan.window.start_day,end:&plan.window.end_day,zone,at,checked:at}
}
/// The conformity grant permits a diagnostic only. Never infer empty days or
/// retain a health value or count from this operation.
pub(crate) fn oura_check_status(c:&Connection,plan:&FetchPlan,zone:Option<&str>,at:&str,terminal:Option<&Result<()>>)->Result<()>{
    let status=match terminal{
        None=>"STARTED",Some(Ok(()))=>"CHECKED_NO_CONTENT_SAVED",Some(Err(e))=>failure(e.code),
    };
    for metric in [STEPS,SLEEP] {
        provider_attempt(plan,"OURA",metric,zone,at).record(c,status,None)?;
    }
    Ok(())
}
pub(crate) fn provider_result(c:&Connection,window:&CompleteWindow,stage:&str,zone:Option<&str>,at:&str)->Result<()>{
    let plan=window.plan();
    let mut results:BTreeMap<Collection,BTreeMap<String,Outcome>>=BTreeMap::new();
    for p in window.pages(){
        let days=results.entry(p.collection).or_default();
        for r in &p.records{
            let day=days.entry(r.vendor_day.clone()).or_default();
            day.count+=1;
            if r.value.is_some(){day.exact+=1;}
            if stage!="CHECKED_NOT_SAVED" {
                let id:Option<String>=c.query_row("SELECT v.request_id FROM provider_version v JOIN observation o
                    ON o.observation_id=v.observation_id AND o.revision=v.revision WHERE v.connection_id=?1
                    AND v.collection=?2 AND v.vendor_id=?3 AND (v.content_version=?4 OR
                      (json_extract(o.row_json,'$.location.type')='OURA_METRIC' AND json_extract(o.row_json,'$.location.location.vendor_day')=?5
                       AND json_extract(o.row_json,'$.canonical_value') IS ?6))
                    ORDER BY v.revision DESC LIMIT 1",params![plan.connection_id,p.collection.label(),r.vendor_id,r.content_version,r.vendor_day,r.value],|row|row.get(0)).optional().map_err(db)?;
                if let Some(id)=id{day.originals.insert(id);}
            }
        }
    }
    for (collection,days) in results{
        let metric=series(window.provider(),collection)?;
        provider_attempt(plan,window.provider(),metric,zone,at).record(c,stage,Some(&days))?;
    }
    Ok(())
}

pub(crate) fn garmin_result(c:&Connection,ctx:&Context,connection:&str,id:&str,range:&ptds_app::garmin_personal::Interval,
    result:std::result::Result<&ptds_app::garmin_personal::DailyPage,&Error>,saved:Option<&str>,zone:Option<&str>,at:&str,checked:&str)->Result<()>{
    let a=Attempt{ctx,connection,brand:"GARMIN",metric:STEPS,id,start:&range.start,end:&range.end,zone,at,checked};
    let page=match result{Ok(p)=>p,Err(e)=>return a.record(c,failure(e.code),None)};
    let mut days:BTreeMap<String,Outcome>=BTreeMap::new();
    for raw in page.source(){
        if let Some(day)=raw["calendarDate"].as_str(){days.entry(day.into()).or_default().count+=1;}
    }
    for row in page.days(){
        let summary=days.entry(row.day.clone()).or_default();
        if row.steps.is_some(){summary.exact+=1;}
        // An unchanged observation still points to the save that introduced this version.
        let original:Option<String>=c.query_row("SELECT json_extract(row_json,'$.location.fetch_request_id') FROM observation
            WHERE json_extract(row_json,'$.location.type')='GARMIN_PERSONAL_DAY'
            AND json_extract(row_json,'$.location.connection_id')=?1 AND json_extract(row_json,'$.location.vendor_day')=?2
            AND json_extract(row_json,'$.canonical_value') IS ?3 ORDER BY revision DESC LIMIT 1",
            params![connection,row.day,row.steps.map(|n|n.to_string())],|r|r.get(0)).optional().map_err(db)?;
        if let Some(original)=original {summary.originals.insert(original);}
    }
    for (day, hash) in crate::garmin_personal::source_day_hashes(page)? {
        let source_receipt:Option<String>=c.query_row("SELECT f.request_id FROM confirmation f
            JOIN confirmation g ON g.request_id=json_extract(f.body,'$.authority')
            JOIN json_each(f.body,'$.source_days') j
            WHERE json_extract(f.body,'$.operation')='GARMIN_PERSONAL_SAVE'
              AND json_extract(g.body,'$.payload.connection')=?1 AND j.key=?2 AND j.value=?3
            ORDER BY f.rowid DESC LIMIT 1",params![connection,day,hash],|r|r.get(0)).optional().map_err(db)?;
        if let Some(id)=source_receipt {days.entry(day).or_default().originals.insert(id);}
    }
    a.record(c,if saved.is_some(){"SAVED"}else{"UNCHANGED"},Some(&days))
}
/// Complete only the days opened by this foreground request. A revoked binding
/// can close a receipt but cannot create one or disclose any late response.
pub(crate) fn end_whoop_sleep_days(
    c: &Connection,
    plan: &FetchPlan,
    error: &Error,
    at: &str,
) -> Result<()> {
    if present(c)? {
        c.execute(
            "UPDATE day_sync_receipt SET checked=?1, outcome=?2
             WHERE space=?3 AND principal=?4 AND branch=?5 AND connection=?6
               AND request=?7 AND first_day=?8 AND last_day=?9
               AND brand='WHOOP' AND metric='SLEEP.PERIOD_DURATION' AND outcome='STARTED'",
            params![at, failure(error.code), plan.context.space, plan.context.principal,
                plan.context.branch, plan.connection_id, plan.request_id,
                plan.window.start_day, plan.window.end_day],
        ).map_err(db)?;
    }
    Ok(())
}

fn failure(code:&str)->&'static str{
    match code{
        "STANDING_STOPPED"|"WHOOP_SLEEP_PAUSED"=>"PAUSED",
        "REAUTH_REQUIRED"|"TOKEN_EXPIRED"|"WHOOP_RESOURCE_TOKEN_EXPIRED"|"PROVIDER_ACCESS_DENIED"|"PROVIDER_SCOPE_DENIED"=>"PERMISSION_UNAVAILABLE",
        "CANCELLED"=>"CANCELLED",
        "WHOOP_WAITING_FOR_DATA"|"WHOOP_WAITING_FOR_SCORED_SLEEP"|"WHOOP_SLEEP_UNSCORABLE"=>"VENDOR_INCOMPLETE",
        "PROVIDER_RATE_LIMITED"=>"RATE_LIMITED",
        _=>"REQUEST_FAILED",
    }
}
impl Store{
    pub fn standing_day_started(&mut self,s:&Session,plan:&FetchPlan,brand:&str,clock:&dyn Clock)->Result<()>{
        self.standing_current(s,plan,clock)?;
        self.standing_day_status(s,plan,brand,None,clock)
    }
    pub fn standing_day_status(&mut self,s:&Session,plan:&FetchPlan,brand:&str,error:Option<&Error>,clock:&dyn Clock)->Result<()>{
        let main=match brand{"WHOOP"=>Collection::Cycle,"OURA"=>Collection::DailyActivity,_=>return Err(Error::new("PROVIDER_BINDING"))};
        self.day_provider_attempt(s,plan,brand,&[main,Collection::Sleep],error,clock)
    }
    pub fn day_provider_attempt(&mut self,s:&Session,plan:&FetchPlan,brand:&str,collections:&[Collection],
        error:Option<&Error>,clock:&dyn Clock)->Result<()>{
        if self.context(s)?!=plan.context{return Err(Error::new("PROVIDER_BINDING"));}
        plan.validate()?;
        let actual:Option<String>=self.conn.query_row("SELECT provider FROM connect_connection WHERE connection_id=?1 AND generation=?2",
            params![plan.connection_id,plan.connection_generation],|r|r.get(0)).optional().map_err(db)?;
        if actual.as_deref()!=Some(brand){return Err(Error::new("PROVIDER_BINDING"));}
        let zone=clock.oura_zone().ok();let at=clock.utc();
        self.transact(|tx|{
            check_context(tx,s,&plan.context.space,&plan.context.principal)?;
            for &col in collections{
                provider_attempt(plan,brand,series(brand,col)?,zone.as_deref(),&at)
                    .record(tx,error.map_or("STARTED",|e|failure(e.code)),None)?;
            }
            Ok(())
        })
    }

    pub fn day_provider_checked(&mut self,s:&Session,window:&CompleteWindow,unchanged:bool,clock:&dyn Clock)->Result<()>{
        window.revalidate()?;
        let plan=window.plan();
        if self.context(s)?!=plan.context{return Err(Error::new("PROVIDER_BINDING"));}
        self.require_connect_binding(s,&plan.connection_id,&plan.connection_generation,clock)?;
        let at=clock.utc();let zone=clock.oura_zone().ok();
        self.transact(|tx|provider_result(tx,window,if unchanged{"UNCHANGED"}else{"CHECKED_NOT_SAVED"},zone.as_deref(),&at))
    }

    pub fn day_receipts(&mut self,s:&Session,brand:&str,metric:&str,connection:&str,day:&str,offset:u64,at:&str)->Result<Value>{
        date(day)?;opaque(connection)?;
        if offset>1_000_000 || !matches!((brand,metric),("GARMIN",STEPS)|("OURA"|"WHOOP",STEPS|SLEEP)){
            return Err(Error::new("INVALID_QUERY"));
        }
        let ctx=self.context(s)?;
        self.audited(s,"PAGE","DEVICE_DAY_RECEIPT",at,|c|{
            let mut rows=Vec::new();
            if present(c)?{
                let mut q=c.prepare("SELECT request,first_day,last_day,zone,attempted,checked,outcome,received,originals
                    FROM day_sync_receipt WHERE space=?1 AND principal=?2 AND branch=?3
                    AND brand=?4 AND metric=?5 AND connection=?6 AND day=?7
                    ORDER BY attempted DESC,rowid DESC LIMIT 21 OFFSET ?8").map_err(db)?;
                let mut cursor=q.query(params![ctx.space,ctx.principal,ctx.branch,brand,metric,connection,day,offset as i64]).map_err(db)?;
                while let Some(row)=cursor.next().map_err(db)?{
                    let originals=crate::decode(&row.get::<_,String>(8).map_err(db)?)?;
                    let id:String=row.get(0).map_err(db)?;
                    let first:String=row.get(1).map_err(db)?;
                    let last:String=row.get(2).map_err(db)?;
                    let outcome:String=row.get(6).map_err(db)?;
                    let received:Option<u32>=row.get(7).map_err(db)?;
                    let mut item=json!({"request":id,"start":first,"end":last,"zone":row.get::<_,Option<String>>(3).map_err(db)?,
                        "attempted":row.get::<_,String>(4).map_err(db)?,"checked":row.get::<_,String>(5).map_err(db)?,
                        "outcome":outcome,"received":received,"originals":originals});
                    // Keep the original row and timestamps intact. Only the returned
                    // view can distinguish a proved interruption from an open attempt.
                    if brand=="WHOOP" && metric==SLEEP && outcome=="STARTED"
                        && received.is_none() && originals.as_array().is_some_and(Vec::is_empty)
                        && crate::provider_ingest::interrupted_sleep_day(c,&ctx,&id,connection,day,&first,&last)?
                    {
                        item["recorded_outcome"]=json!("STARTED");
                        item["outcome"]=json!("INTERRUPTED");
                    }
                    rows.push(item);
                }
            }
            let more=rows.len()>20;rows.truncate(20);
            Ok(json!({"space":ctx.space,"brand":brand,"metric":metric,"connection":connection,"day":day,"rows":rows,"more":more,"offset":offset}))
        })
    }
}
