//! Eight Sleep consent and readings use the existing encrypted space, audit and receipt tables.
use crate::*;
use ptds_app::eight_sleep::owned_fields::SourceRecord;
#[path="eight_source_docs.rs"] mod source_docs;
mod coverage;
use ptds_app::{
    access::Action,
    commands::{ObservationRef, Receipt},
    eight_sleep::{Reading, VERSION},
    garmin_personal::Interval,
    ingest::ObservationData,
    ports::{Clock, Ids},
    source::Locator,
};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
pub const CONTROL: &str = "EIGHT_SLEEP_CONTROL";
pub const SAVE: &str = "EIGHT_SLEEP_SAVE";
fn changed() -> Error {
    Error::new("EIGHT_CONNECTION_CHANGED")
}
fn invalid() -> Error {
    Error::new("EIGHT_SCHEMA")
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub personal:Option<ptds_app::eight_sleep::compat::Account>,
    pub operation: String,
    pub previous: Option<String>,
    pub connection: String,
    pub side: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    pub start_year: Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub recent_days: Option<String>,
}
pub type Authority = (String, Grant);
impl Grant {
    pub fn history_year(&self) -> Result<Option<u16>> {
        self.start_year
            .as_deref()
            .map(|s| {
                s.parse::<u16>()
                    .ok()
                    .filter(|y| (1900..=9999).contains(y) && y.to_string() == s)
                    .ok_or_else(invalid)
            })
            .transpose()
    }
    pub fn earliest(&self,anchor:&str)->Result<String>{
        let choice=match self.history_year()? {
            Some(y)=>format!("{y:04}-01-01"),
            None=>format!("LAST_{}",self.recent_days.as_deref().unwrap_or("7"))};
        ptds_app::provider_api::history_start_day(&choice,anchor)
    }
    pub fn enabled(&self) -> bool {
        matches!(self.operation.as_str(), "CONNECT" | "RESUME" | "HISTORY")
    }
    pub fn connected(&self) -> bool {
        self.operation != "DISCONNECT"
    }
    fn validate(&self, prior: Option<&Authority>) -> Result<()> {
        opaque(&self.connection)?;
        if let Some(person)=&self.personal{person.validate()?;}
        if (if self.personal.is_some(){self.side!="account"}else{!matches!(self.side.as_str(),"left"|"right")})
            || self.previous.as_ref() != prior.map(|(id, _)| id)
        {
            return Err(changed());
        }
        if self.operation == "CONNECT" {
            if self.start_year.is_some() || self.recent_days.is_some()
                || prior.is_some_and(|(_, p)| p.connected() || p.connection == self.connection)
            {
                return Err(changed());
            }
            return Ok(());
        }
        let (_, p) = prior
            .filter(|(_, p)| {
                p.connected()
                    && p.personal == self.personal
                    && p.side == self.side
                    && p.connection == self.connection
                    && p.zone == self.zone
            })
            .ok_or_else(changed)?;
        if self.operation != "HISTORY" && (self.start_year != p.start_year || self.recent_days!=p.recent_days) {
            return Err(changed());
        }
        match self.operation.as_str() {
            "STOP" if p.enabled() => Ok(()),
            "RESUME" if !p.enabled() => Ok(()),
            "DISCONNECT" => Ok(()),
            "HISTORY" if p.enabled() && matches!((self.history_year()?, self.recent_days.as_deref()), (Some(_), None) | (None, Some("7" | "14" | "30"))) => Ok(()),
            _ => Err(changed()),
        }
    }
}
fn authority(c: &Connection, ctx: &Context, before: i64) -> Result<Option<Authority>> {
    let r:Option<(String,String)>=c.query_row("SELECT f.request_id,json_extract(f.body,'$.payload') FROM confirmation f
        JOIN access_event a ON a.scope=f.request_id AND a.operation=?1 WHERE json_extract(f.body,'$.operation')=?1
        AND a.branch_snapshot=?2 AND a.epoch=?3 AND a.actor=?4 AND a.seq<?5 ORDER BY a.seq DESC LIMIT 1",
        params![CONTROL,ctx.branch,ctx.epoch,ctx.principal,before],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;
    r.map(|(id, s)| Ok((id, serde_json::from_str(&s).map_err(|_| invalid())?)))
        .transpose()
}
fn make_row(
    item: &Reading,
    connection: &str,
    zone: &str,
    request: &str,
    ordinal: usize,
    locator: String,
    nature: &str,
) -> Result<ObservationData> {
    let observed=item.evidence.as_ref().and_then(|e|e.at.as_deref()).unwrap_or("");
    let time_kind=if observed.is_empty(){"UNKNOWN"}else{"INSTANT"};
    let loc = Locator::EightSleepReading {
        evidence:item.evidence.clone(),
        business_key:item.evidence.as_ref().map(|e|ptds_app::eight_sleep::compat::identity(&item.day,&item.side,&item.key,e)).transpose()?,
        connection_id: connection.into(),
        fetch_request_id: request.into(),
        vendor_day: item.day.clone(),
        side: item.side.clone(),
        account_zone: Some(zone.into()),
        tool: item.tool.clone(),
        field: item.key.clone(),
        source_unit: item.source_unit.clone(),
        dictionary: VERSION.into(),
    };
    loc.validate(0, None)?;
    Ok(ObservationData {
        metric_id: item.metric.clone(),
        value_state: "EXACT".into(),
        value: item.value.clone(),
        canonical_value: Some(item.value.clone()),
        unit: item.unit.clone(),
        time_kind: time_kind.into(),
        observed_at: observed.into(),
        observed_date: String::new(),
        utc_offset: String::new(),
        time_key:ptds_app::time_profile::key(time_kind,observed,"","")?,
        nature: nature.into(),
        trust_tier: "UNASSESSED".into(),
        trust_basis: String::new(),
        note: String::new(),
        location: loc,
        ordinal: ordinal.to_string(),
        locator_id: locator,
    })
}
/// The encrypted source holds only the selected owner's original fields and their
/// coordinates. Shared-bed responses must never be archived wholesale.
pub(super) fn source_excerpt(items:&[ObservationData])->Result<Option<Vec<u8>>>{
    let mut records=Vec::new();
    for item in items {
        let Locator::EightSleepReading{evidence,vendor_day,account_zone,side,..}=&item.location else{return Err(invalid());};
        if let Some(e)=evidence {
            records.push(json!({"sleep_or_read_day":vendor_day,"account_zone":account_zone,"side":side,"source":e}));
        }
    }
    if records.is_empty(){return Ok(None);}
    if records.len()!=items.len(){return Err(invalid());}
    let raw=serde_json::to_vec(&json!({"format":"EIGHT_PERSONAL_OWN_FIELDS_1","records":records})).map_err(|_|invalid())?;
    if raw.len()>1024*1024{return Err(Error::new("LIMIT_EXCEEDED"));}
    Ok(Some(raw))
}

fn same_reading(a:&ObservationData,b:&ObservationData)->bool{
    if (&a.canonical_value,&a.metric_id,&a.unit)!=(&b.canonical_value,&b.metric_id,&b.unit){return false;}
    match (&a.location,&b.location){
        (Locator::EightSleepReading{evidence:x,vendor_day:old_day,..},Locator::EightSleepReading{evidence:y,vendor_day:new_day,..})=>
            match (x,y){
                (None,None)=>true,
                (Some(l),Some(r))=>l.same_context(r,old_day,new_day),
                _=>false,
            },
        _=>false,
    }
}

impl Store {
    pub fn eight_authority(&self, s: &Session, clock: &dyn Clock) -> Result<Option<Authority>> {
        self.require_owner_access(s, clock)?;
        if !self.scope.is_connect() || s.release_channel()? != "LOCAL_HOST_UI" {
            return Err(changed());
        }
        authority(&self.conn, &self.context(s)?, i64::MAX)
    }
    pub fn eight_control(
        &mut self,
        s: &Session,
        action: &mut Action,
        clock: &dyn Clock,
    ) -> Result<Authority> {
        let ctx = self.context(s)?;
        self.eight_authority(s, clock)?;
        if action.operation() != CONTROL {
            return Err(changed());
        }
        action.require_health_review(self.scope.is_production())?;
        let g: Grant = serde_json::from_value(action.payload().clone()).map_err(|_| invalid())?;
        if g.operation == "CONNECT" {
            let zone = g
                .zone
                .as_deref()
                .ok_or_else(|| Error::new("EIGHT_ZONE_REQUIRED"))?;
            ptds_app::eight_sleep::validate_zone(zone)?;
        }
        let id = action.request().to_owned();
        self.transact(|tx| {
            check_context(tx, s, &ctx.space, &ctx.principal)?;
            g.validate(authority(tx, &ctx, i64::MAX)?.as_ref())?;
            business(tx)?;
            crate::grants::request_unused(tx, &id)?;
            action.consume(s, clock)?;
            let utc = clock.utc();
            audit(
                tx,
                &ctx,
                CONTROL,
                &id,
                "BUSINESS",
                s.release_channel()?,
                &utc,
            )?;
            tx.execute(
                "INSERT INTO confirmation VALUES(?1,?2,?3)",
                params![id, text(&action.history())?, utc],
            )
            .map_err(db)?;
            Ok((id, g))
        })
    }
    pub fn eight_save(
        &mut self,
        s: &Session,
        control: &str,
        period: &Interval,
        input: &[Reading],
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Option<String>> {
        self.eight_save_with_progress(s,control,period,input,("official",&[]),ids,clock,None)
    }
    pub fn eight_save_public_return(&mut self,s:&Session,control:&str,period:&Interval,rows:&[Reading],docs:&[SourceRecord],
        ids:&dyn Ids,clock:&dyn Clock)->Result<Option<String>>{
        self.eight_save_with_progress(s,control,period,rows,("official",docs),ids,clock,None)
    }
    fn eight_save_with_progress(
        &mut self,
        s: &Session,
        control: &str,
        period: &Interval,
        input: &[Reading],
        source: (&str,&[SourceRecord]),
        ids: &dyn Ids,
        clock: &dyn Clock,
        next: Option<(&Checkpoint,&Checkpoint,Option<&ptds_app::eight_sleep::compat::CompletedEmptyDays>)>,
    ) -> Result<Option<String>> {
        let ctx = self.context(s)?;
        let expected = self
            .eight_authority(s, clock)?
            .filter(|(id, g)| id == control && g.enabled())
            .ok_or_else(changed)?;
        period.validate()?;
        if input.len() > 1024 {
            return Err(invalid());
        }
        let zone = expected
            .1
            .zone
            .as_deref()
            .ok_or_else(|| Error::new("EIGHT_ZONE_REQUIRED"))?;
        let today = ptds_app::eight_sleep::account_day(&clock.utc(), Some(zone))?;
        // A fetch may finish just after midnight in the account zone. Its recorded
        // in-flight interval remains eligible only under the same consent.
        let progress = self.eight_progress(s, &expected, clock)?;
        let yesterday = ptds_app::provider_api::date(&today)?
            .previous_day()
            .map(|d| d.to_string());
        let anchored = progress.control == control
            && progress.pending.as_ref() == Some(period)
            && yesterday.as_deref() == Some(progress.day.as_str());
        let window_day = if anchored { &progress.day } else { &today };
        let recent = ptds_app::garmin_personal::intervals(window_day, 7)?.remove(0);
        let profile = crate::retirement::profile(&self.conn)?;
        let defs = ptds_app::definitions()?;
        self.transact(|tx|{
            check_context(tx,s,&ctx.space,&ctx.principal)?;let actual=authority(tx,&ctx,i64::MAX)?.ok_or_else(changed)?;if actual!=expected{return Err(changed());}let (id,g)=actual;
            let earliest=g.earliest(window_day)?.min(recent.start.clone());
            if id!=control||!g.enabled()||period.end>today||period.start<earliest{return Err(changed());}
            let request=ids.next()?;let mut refs=Vec::new();let mut rows=Vec::new();let mut keys=BTreeSet::new();
            let mut known = std::collections::HashMap::new();
            if let Some(person) = &g.personal {
                let wanted = input.iter().map(|r| {
                    let e = r.evidence.as_ref().filter(|e| e.permitted(person,&r.side)).ok_or_else(invalid)?;
                    ptds_app::eight_sleep::compat::identity(&r.day,&r.side,&r.key,e)
                }).collect::<Result<Vec<_>>>()?;
                let sql = "SELECT json_extract(row_json,'$.location.business_key'),observation_id,revision,row_json
                    FROM observation WHERE json_extract(row_json,'$.location.type')='EIGHT_SLEEP_READING'
                    AND json_extract(row_json,'$.location.business_key') IN (SELECT value FROM json_each(?1))
                    ORDER BY revision DESC";
                let mut stmt = tx.prepare(sql).map_err(db)?;
                let mut cursor = stmt.query([serde_json::to_string(&wanted).map_err(|_|invalid())?]).map_err(db)?;
                while let Some(row) = cursor.next().map_err(db)? {
                    known.entry(row.get::<_,String>(0).map_err(db)?)
                        .or_insert((row.get(1).map_err(db)?,row.get(2).map_err(db)?,row.get(3).map_err(db)?));
                }
            }
            for r in input{
                let natural=match (&r.evidence,&g.personal) {
                    (Some(e),Some(a)) if e.permitted(a,&r.side)=>ptds_app::eight_sleep::compat::identity(&r.day,&r.side,&r.key,e)?,
                    (None,None) if r.side==g.side=>canonical::digest("input/1",&json!([r.day,r.side,r.tool,r.key]))?,
                    _=>return Err(invalid()),
                };
                if r.day<period.start||r.day>period.end||!keys.insert(natural.clone()){return Err(invalid());}
                let data=make_row(r,&g.connection,zone,&request,rows.len()+1,ids.next()?,&profile.nature)?;
                data.validate_for_profile(&defs,&profile)?;
                let select="SELECT observation_id,revision,row_json FROM observation";
                let prior:Option<(String,i64,String)>=if r.evidence.is_some(){
                    known.remove(&natural)
                } else {
                    let sql=format!("{select} WHERE json_extract(row_json,'$.location.type')='EIGHT_SLEEP_READING'
                        AND json_extract(row_json,'$.location.evidence') IS NULL AND json_extract(row_json,'$.location.connection_id')=?1
                        AND json_extract(row_json,'$.location.vendor_day')=?2 AND json_extract(row_json,'$.location.side')=?3
                        AND json_extract(row_json,'$.location.tool')=?4 AND json_extract(row_json,'$.location.field')=?5 ORDER BY revision DESC LIMIT 1");
                    tx.query_row(&sql,params![g.connection,r.day,r.side,r.tool,r.key],|q|Ok((q.get(0)?,q.get(1)?,q.get(2)?))).optional().map_err(db)?
                };
                let (oid,rev)=if let Some((oid,rev,raw))=prior{
                    let old:ObservationData=serde_json::from_str(&raw).map_err(|_|invalid())?;
                    if same_reading(&old,&data){continue;}
                    (oid,rev+1)
                } else {(ids.next()?,1)};
                refs.push(ObservationRef{observation_id:oid,revision:rev.to_string()});rows.push(data);
            }
            let documents=source_docs::changed_documents(tx,&ctx,&g,period,source.0,source.1)?;
            if let Some((_, after, Some(empty))) = next {
                coverage::record(tx, &ctx, &g, period, empty, &after.at)?;
            }
            if rows.is_empty() && documents.is_empty(){
                if let Some((before,after,_))=next{store_batch_checkpoint(tx,&g.connection,before,after,None)?;}
                return Ok(None);
            }
            business(tx)?;
            let mut proof=json!({"operation":SAVE,"context":ctx,"request":request,"authority":control,"interval":period,"entries_digest":canonical::digest("input/1",&canonical::value(&rows)?)?});
            let original=source_docs::encode(&rows,&documents,&mut proof)?;
            let version=revision(tx)?+1;
            crate::garmin_personal::append_api_rows(tx,s,&ctx,SAVE,VERSION,request.clone(),ids.next()?,&clock.utc(),version,refs,rows,&proof,original)?;
            if let Some((before,after,_))=next{store_batch_checkpoint(tx,&g.connection,before,after,Some(&request))?;}
            Ok(Some(request))
        })
    }
}

fn corrupt() -> Error {
    Error::new("EIGHT_HISTORY")
}
fn audit_seq(
    c: &Connection,
    ctx: &Context,
    op: &str,
    request: &str,
) -> Result<(i64, i64, i64, String)> {
    c.query_row("SELECT seq,snapshot,history_snapshot,recorded_at FROM access_event WHERE operation=?1 AND scope=?2
        AND actor=?3 AND session=?4 AND epoch=?5 AND branch_snapshot=?6 AND class='BUSINESS' AND decision='RELEASE_INTENT' AND channel='LOCAL_HOST_UI'",
        params![op,request,ctx.principal,ctx.session,ctx.epoch,ctx.branch],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(db)?.ok_or_else(corrupt)
}
pub(crate) fn verify_control_history(
    c: &Connection,
    space: &str,
    principal: &str,
    used: &mut BTreeSet<String>,
    claimed: &mut BTreeSet<i64>,
) -> Result<()> {
    let mut q=c.prepare("SELECT request_id,body,recorded_at FROM confirmation WHERE json_extract(body,'$.operation')='EIGHT_SLEEP_CONTROL'").map_err(db)?;
    let mut rows = q.query([]).map_err(db)?;
    while let Some(r) = rows.next().map_err(db)? {
        let id: String = r.get(0).map_err(db)?;
        opaque(&id)?;
        let body = decode(&r.get::<_, String>(1).map_err(db)?)?;
        let ctx: Context =
            serde_json::from_value(body["context"].clone()).map_err(|_| corrupt())?;
        let p: Grant = serde_json::from_value(body["payload"].clone()).map_err(|_| corrupt())?;
        let (seq, _, _, at) = audit_seq(c, &ctx, CONTROL, &id)?;
        let digest = canonical::digest(
            "command/1",
            &json!({"request":id,"operation":CONTROL,"payload":p,"space":ctx.space,"principal":ctx.principal,"branch":ctx.branch}),
        )?;
        if body["request"] != id
            || body["payload_digest"] != digest
            || body["origin"] != "INTERACTIVE_UNVERIFIED" && body["origin"] != "ENGINEERING"
            || ctx.space != space
            || ctx.principal != principal
            || r.get::<_, String>(2).map_err(db)? != at
            || !claimed.insert(seq)
            || !used.insert(id)
        {
            return Err(corrupt());
        }
        p.validate(authority(c, &ctx, seq)?.as_ref())?;
    }
    Ok(())
}
pub(crate) fn verify_save(
    c: &Connection,
    r: &Receipt,
    proof: &Value,
    id: &str,
    digest: &str,
    space: &str,
    principal: &str,
) -> Result<(i64, i64)> {
    let ctx: Context = serde_json::from_value(proof["context"].clone()).map_err(|_| corrupt())?;
    let interval: Interval =
        serde_json::from_value(proof["interval"].clone()).map_err(|_| corrupt())?;
    interval.validate()?;
    let (seq, version, hs, at) = audit_seq(c, &ctx, SAVE, id)?;
    let (grant_id, grant) = authority(c, &ctx, seq)?.ok_or_else(corrupt)?;
    if !grant.enabled()
        || proof["authority"] != grant_id
        || proof["request"] != id
        || r.space != space
        || r.principal != principal
        || ctx.space != space
        || ctx.principal != principal
        || r.branch_id != ctx.branch
        || r.request_id != id
        || r.command_digest != digest
        || r.status != "COMMITTED"
        || r.data_revision != version.to_string()
        || r.audit_seq != seq.to_string()
        || r.history_revision != hs.to_string()
        || (r.observations.is_empty() && proof.get("field_record_digests").is_none())
        || r.observations.len() > 1024
        || canonical::digest("command/1", proof)? != digest
    {
        return Err(corrupt());
    }
    let (loc,n,sha,availability,original):(String,i64,String,String,Option<Vec<u8>>)=c.query_row(
        "SELECT locations,byte_length,content_sha256,availability,original FROM source WHERE source_id=?1 AND source_kind='PROVIDER_API' AND recorded_at=?2",
        params![r.source_id,at],|q|Ok((q.get(0)?,q.get(1)?,q.get(2)?,q.get(3)?,q.get(4)?))).map_err(db)?;
    let mut items = Vec::new();
    let mut keys = BTreeSet::new();
    let profile = crate::retirement::profile(c)?;
    let definitions = ptds_app::definitions()?;
    for (i, reference) in r.observations.iter().enumerate() {
        let rev: i64 = reference.revision.parse().map_err(|_| corrupt())?;
        let raw:String=c.query_row("SELECT row_json FROM observation WHERE observation_id=?1 AND revision=?2 AND source_id=?3 AND status='ACTIVE'
            AND record_ordinal=?4 AND recorded_at=?5",params![reference.observation_id,rev,r.source_id,(i+1) as i64,at],|q|q.get(0)).map_err(db)?;
        let item: ObservationData = serde_json::from_str(&raw).map_err(|_| corrupt())?;
        let Locator::EightSleepReading {
            evidence,business_key,connection_id,
            fetch_request_id,
            vendor_day,
            account_zone,
            side,
            tool,
            field,
            ..
        } = &item.location
        else {
            return Err(corrupt());
        };
        item.location.validate(0, None)?;
        item.validate_for_profile(&definitions, &profile)?;
        if account_zone != &grant.zone
            || !match (evidence,&grant.personal){(Some(e),Some(a))=>e.permitted(a,side),(None,None)=>side==&grant.side,_=>false}
            || connection_id != &grant.connection
            || fetch_request_id != id
            || vendor_day < &interval.start
            || vendor_day > &interval.end
            || !keys.insert(match business_key {Some(k)=>k.clone(),None=>canonical::digest("input/1",&json!([vendor_day,side,tool,field]))?})
        {
            return Err(corrupt());
        }
        if rev > 1 {
            let old: String = c
                .query_row(
                    "SELECT row_json FROM observation WHERE observation_id=?1 AND revision=?2",
                    params![reference.observation_id, rev - 1],
                    |q| q.get(0),
                )
                .map_err(db)?;
            let previous: ObservationData = serde_json::from_str(&old).map_err(|_| corrupt())?;
            let same_identity=match &previous.location {
                Locator::EightSleepReading{business_key:old_key,connection_id:a,vendor_day:b,side:c,tool:d,field:e,..}=>
                    if business_key.is_some(){old_key==business_key}else{old_key.is_none()&&(a,b,c,d,e)==(connection_id,vendor_day,side,tool,field)},
                _=>false
            };
            if !same_identity || same_reading(&item,&previous) {
                return Err(corrupt());
            }
        }
        items.push(item);
    }
    let expected=source_excerpt(&items)?;
    let valid=if proof.get("field_record_digests").is_some() {
        match original.as_deref() {
            Some(bytes)=>availability=="AVAILABLE" && n==bytes.len() as i64 && sha==canonical::sha256(bytes)
                && source_docs::verify(&items,bytes,proof,&grant,&interval)?,
            None=>false,
        }
    } else {match (&original,&expected){
        (Some(bytes),Some(fields))=>availability=="AVAILABLE" && n==bytes.len() as i64 && sha==canonical::sha256(bytes) && bytes==fields,
        (None,None)=>availability=="UNAVAILABLE" && n==0 && sha.is_empty(),
        _=>false,
    }};
    if !valid{return Err(corrupt());}

    if decode(&loc)?
        != json!({"format":VERSION,"coordinates":items.iter().map(|i|&i.location).collect::<Vec<_>>(),"ids":items.iter().map(|i|&i.locator_id).collect::<Vec<_>>()})
        || proof["entries_digest"] != canonical::digest("input/1", &canonical::value(&items)?)?
    {
        return Err(corrupt());
    }
    Ok((seq, version))
}

#[derive(Clone,Default,Debug,PartialEq,Serialize,Deserialize)]
pub struct BatchProgress {pub digest:String,pub next:usize,pub total:usize,pub last_save:Option<String>}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Checkpoint {
    #[serde(default,skip_serializing_if="std::collections::BTreeMap::is_empty")]
    pub batches:std::collections::BTreeMap<String,BatchProgress>,
    pub control: String,
    pub day: String,
    pub covered_from: Option<String>,
    pub pending: Option<Interval>,
    pub outcome: String,
    pub at: String,
}
fn store_batch_checkpoint(tx:&Connection,connection:&str,before:&Checkpoint,after:&Checkpoint,request:Option<&str>)->Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS eight_sleep_progress(connection TEXT PRIMARY KEY,body TEXT NOT NULL) STRICT").map_err(db)?;
    let old:Option<String>=tx.query_row("SELECT body FROM eight_sleep_progress WHERE connection=?1",[connection],|r|r.get(0)).optional().map_err(db)?;
    let exact:Checkpoint=old.map(|x|serde_json::from_str(&x).map_err(|_|invalid())).transpose()?.unwrap_or_default();
    if exact.batches!=before.batches || exact.control!=before.control || exact.at!=before.at {return Err(changed());}
    let mut updated=after.clone();
    if let Some(id)=request{
        let key=after.batches.iter().find(|(k,v)|before.batches.get(*k)!=Some(*v)).map(|(k,_)|k.clone());
        if let Some(key)=key{updated.batches.get_mut(&key).unwrap().last_save=Some(id.into());}
    }
    tx.execute("INSERT INTO eight_sleep_progress VALUES(?1,?2) ON CONFLICT(connection) DO UPDATE SET body=excluded.body",
        params![connection,serde_json::to_string(&updated).map_err(|_|invalid())?]).map_err(db)?;
    Ok(())
}
impl Store {
    /// Each batch and its resume position commit together. A changed response
    /// restarts comparison by source identity. Each call rechecks current consent.
    pub fn eight_personal_batch(&mut self,s:&Session,a:&Authority,plan:&ptds_app::eight_sleep::compat::ImportWindow,
        ids:&dyn Ids,clock:&dyn Clock)->Result<BatchProgress> {
        let (period,kind,input,digest,outcome)=(plan.period(),plan.kind(),plan.rows(),plan.digest(),plan.outcome());
        if a.1.personal.is_none() || !matches!(kind,"sleep"|"device") || digest.len()!=64 || input.len()>65536 ||
            !matches!(outcome,"READ"|"PARTIAL_FIELDS"|"PARTIAL_DEVICE_SCOPE"|"PARTIAL_DEVICE_SUBSCRIPTION"|"PARTIAL_DEVICE_FORBIDDEN"|"PROCESSING"|"CONFIRMED_EMPTY"|"UNSUPPORTED_FIELDS"|"IDENTITY_INSUFFICIENT") {return Err(invalid());}
        let before=self.eight_progress_raw(s,a,clock)?;
        let prior=before.batches.get(kind);
        let mut batch=before.batches.get(kind).filter(|b|b.digest==digest && b.total==input.len() && before.control==a.0)
            .cloned().unwrap_or_else(||BatchProgress{digest:digest.into(),next:0,total:input.len(),last_save:prior.and_then(|b|b.last_save.clone())});
        if batch.last_save.is_none() {
            batch.last_save=latest_personal_save(&self.conn,&self.context(s)?,a,kind)?;
        }
        if batch.next>input.len(){return Err(invalid());}
        let start=batch.next;
        batch.next=start.saturating_add(ptds_app::eight_sleep::compat::BATCH).min(input.len());
        let mut after=before.clone();after.control=a.0.clone();after.day=period.end.clone();after.at=clock.utc();
        after.outcome=if batch.next==input.len(){outcome}else{"READING_BATCH"}.into();
        after.pending=if batch.next==input.len(){None}else{Some(period.clone())};
        after.batches.insert(kind.into(),batch.clone());
        let completed = if batch.next == input.len() { plan.completed_empty_days() } else { None };
        let saved=self.eight_save_with_progress(s,&a.0,period,&input[start..batch.next],(kind,if start==0 {plan.sources()}else{&[]}),ids,clock,Some((&before,&after,completed)))?;
        if saved.is_some(){batch.last_save=saved;}
        Ok(batch)
    }
}

impl Store {
    pub fn eight_progress(
        &self, s: &Session, a: &Authority, clock: &dyn Clock,
    ) -> Result<Checkpoint> {
        let mut progress = self.eight_progress_raw(s,a,clock)?;
        if a.1.personal.is_some() {
            let ctx = self.context(s)?;
            for (kind, batch) in &mut progress.batches {
                if batch.last_save.is_none() {
                    batch.last_save = latest_personal_save(&self.conn,&ctx,a,kind)?;
                }
            }
        }
        Ok(progress)
    }
    fn eight_progress_raw(
        &self,
        s: &Session,
        a: &Authority,
        clock: &dyn Clock,
    ) -> Result<Checkpoint> {
        if self.eight_authority(s, clock)?.as_ref() != Some(a) {
            return Err(changed());
        }
        let c = &self.conn;
        let exists:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='eight_sleep_progress' AND type='table')",[],|r|r.get(0)).map_err(db)?;
        if !exists {
            return Ok(Checkpoint::default());
        }
        let data: Option<String> = c
            .query_row(
                "SELECT body FROM eight_sleep_progress WHERE connection=?1",
                [&a.1.connection],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        data.map(|v| serde_json::from_str(&v).map_err(|_| invalid()))
            .transpose()
            .map(Option::unwrap_or_default)
    }
    pub fn eight_checkpoint(
        &mut self,
        s: &Session,
        a: &Authority,
        p: &Checkpoint,
        clock: &dyn Clock,
    ) -> Result<()> {
        self.eight_authority(s, clock)?;
        let ctx = self.context(s)?;
        self.transact(|tx|{
            check_context(tx,s,&ctx.space,&ctx.principal)?;
            if authority(tx,&ctx,i64::MAX)?.as_ref()!=Some(a)||!a.1.enabled()||p.control!=a.0{return Err(changed());}
            tx.execute_batch("CREATE TABLE IF NOT EXISTS eight_sleep_progress(connection TEXT PRIMARY KEY,body TEXT NOT NULL) STRICT").map_err(db)?;
            tx.execute("INSERT INTO eight_sleep_progress VALUES(?1,?2) ON CONFLICT(connection) DO UPDATE SET body=excluded.body",
                params![a.1.connection,serde_json::to_string(p).map_err(|_|invalid())?]).map_err(db)?;Ok(())
        })
    }
}

// Older checkpoints could lose their pointer after a zero-change read. Fetch only
// committed, subject- and route-scoped receipt metadata, never the original blob.
fn latest_personal_save(c: &Connection, ctx: &Context, a: &Authority, kind: &str) -> Result<Option<String>> {
    let subject = &a.1.personal.as_ref().ok_or_else(invalid)?.subject;
    let tool = match kind { "device" => "device_state", "sleep" => "account_trends", _ => return Err(invalid()) };
    c.query_row("SELECT r.request_id FROM access_event e JOIN receipt r ON r.request_id=e.scope
        JOIN source src ON src.source_id=json_extract(r.body,'$.source_id')
        JOIN confirmation f ON f.request_id=r.request_id
        WHERE e.operation=?1 AND e.class='BUSINESS' AND e.decision='RELEASE_INTENT'
        AND e.actor=?2 AND e.branch_snapshot=?3 AND json_extract(r.body,'$.space')=?4
        AND json_extract(r.body,'$.principal')=?2 AND json_extract(r.body,'$.branch_id')=?3
        AND json_extract(r.body,'$.status')='COMMITTED'
        AND ((json_extract(src.locations,'$.coordinates[0].evidence.subject')=?5
              AND json_extract(src.locations,'$.coordinates[0].tool')=?6) OR
              (json_extract(f.body,'$.field_record_digests') IS NOT NULL AND EXISTS(
               SELECT 1 FROM json_each(CAST(src.original AS TEXT),'$.documents') groups,json_each(groups.value) item
               WHERE json_extract(item.value,'$.subject')=?5 AND json_extract(item.value,'$.kind')=?7)))
        ORDER BY e.seq DESC LIMIT 1", params![SAVE,ctx.principal,ctx.branch,ctx.space,subject,tool,kind],|r| r.get(0))
        .optional().map_err(db)
}
