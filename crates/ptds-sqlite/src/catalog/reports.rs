//! The encrypted Store owns both the original bytes and the confirmed transcription.
//! Known physical source type IMAGE_OCR also accommodates directly extracted document text.
use super::*;
use ptds_app::{
    access::Action,
    commands::Receipt,
    ports::Clock,
    report::{self, Review},
};
use std::collections::BTreeSet;
use ptds_app::medical_adoption as medical;
use crate::medical_observations;

fn invalid() -> Error {
    Error::new("REPORT_INVALID")
}
fn corrupt() -> Error {
    Error::new("HISTORY_CLOSURE_ERROR")
}

fn document(c: &Connection, id: &str) -> Result<Value> {
    let raw = c
        .query_row(
            "SELECT locations FROM source WHERE source_id=?1 AND source_kind='IMAGE_OCR'
        AND availability='AVAILABLE' AND json_extract(locations,'$.format')=?2",
            params![id, report::FORMAT],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db)?
        .ok_or(Error::new("NOT_FOUND"))?;
    decode(&raw)
}
fn latest_before(c: &Connection, original: &str, before: i64) -> Result<Option<String>> {
    c.query_row("SELECT r.request_id FROM receipt r JOIN confirmation f USING(request_id)
        WHERE json_extract(r.body,'$.source_id')=?1 AND json_extract(f.body,'$.operation') IN ('IMPORT_REPORT','AMEND_REPORT','P0_IMPORT_AND_ADOPT')
        AND CAST(json_extract(r.body,'$.data_revision') AS INTEGER)<?2
        ORDER BY CAST(json_extract(r.body,'$.data_revision') AS INTEGER) DESC LIMIT 1",params![original,before],
        |r|r.get(0)).optional().map_err(db)
}
fn check_payload(op: &str, p: &Value, source: &Value) -> Result<()> {
    if !report::is_action(op)
        || p.as_object().is_none_or(|o| o.len() != 7)
        || p["format"] != report::FORMAT
        || !p["label"].as_str().is_some_and(report::label_ok)
        || p["sha256"] != source["sha256"]
        || p["draft_digest"] != canonical::digest("input/1", source)?
    {
        return Err(invalid());
    }
    if op == report::IMPORT {
        if !p["original"].is_null() || !p["previous"].is_null() {
            return Err(invalid());
        }
    } else {
        for k in ["original", "previous"] {
            opaque(p[k].as_str().ok_or_else(invalid)?)?;
        }
    }
    let r: Review = serde_json::from_value(p["review"].clone()).map_err(|_| invalid())?;
    report::validate_review(source, &r)
}
pub fn payload(
    document: &Value,
    label: &str,
    reviewed: &Value,
    original: Option<&str>,
    previous: Option<&str>,
) -> Result<Value> {
    let p = json!({"format":report::FORMAT,"label":label,"original":original,"previous":previous,
        "sha256":document["sha256"],"draft_digest":canonical::digest("input/1",document)?,"review":reviewed});
    check_payload(
        if original.is_some() {
            report::AMEND
        } else {
            report::IMPORT
        },
        &p,
        document,
    )?;
    Ok(p)
}

impl Store {
    pub fn commit_report(
        &mut self,
        session: &Session,
        action: &mut Action,
        input: Option<(&[u8], &Value)>,
        clock: &dyn Clock,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Receipt> {
        self.commit_reviewed(session,action,input,None,clock,cancelled)
    }
    pub fn commit_reviewed(
        &mut self,session:&Session,action:&mut Action,input:Option<(&[u8],&Value)>,material:Option<&Value>,
        clock:&dyn Clock,cancelled:&dyn Fn()->bool
    )->Result<Receipt>{
        let ctx = self.context(session)?;
        if session.release_channel()? != "LOCAL_HOST_UI" {
            return Err(Error::new("SOURCE_NOT_ADMITTED"));
        }
        action.require_health_review(self.scope.is_production())?;
        let op = action.operation().to_owned();
        let new_source=op==report::IMPORT || op==medical::IMPORT;
        if medical::is_action(&op)!=material.is_some() || new_source!=input.is_some() ||
           !(medical::is_action(&op)||report::is_action(&op)) || material.is_some() && self.scope.is_production() {
            return Err(invalid());
        }
        let p = action.payload().clone();
        let request = action.request().to_owned();
        let original = p["original"].as_str().unwrap_or(&request).to_owned();
        let source = match input {
            Some((bytes, d)) => {
                report::validate_draft(d)?;
                if report::checked_media(bytes)? != d["media"]
                    || canonical::sha256(bytes) != d["sha256"]
                {
                    return Err(Error::new("IMPORT_BINDING"));
                }
                d.clone()
            }
            None => document(&self.conn, &original)?,
        };
        if let Some(m)=material {
            medical_observations::verify_material(&source,&p,m)?;
            if new_source != p["original"].is_null() || new_source != p["previous"].is_null(){return Err(invalid());}
        } else {check_payload(&op,&p,&source)?;}
        let encoded = if input.is_some() {
            Some(text(&source)?)
        } else {
            None
        };
        let digest = action.digest().to_owned();
        let mut history=action.history();
        if let Some(m)=material{history["medical_material"]=m.clone();}
        let history=text(&history)?;
        let utc = clock.utc();
        self.transact(|tx|{
            check_context(tx,session,&ctx.space,&ctx.principal)?;
            if let Some(r)=crate::commit::original_receipt(tx,&request,&digest)?{return Ok(r);}
            crate::grants::request_unused(tx,&request)?;business(tx)?;
            if cancelled(){return Err(Error::new("CANCELLED_NOT_COMMITTED"));}
            let version=revision(tx)?.checked_add(1).ok_or(Error::new("OVERFLOW"))?;
            if latest_before(tx,&original,version)?.as_deref()!=p["previous"].as_str(){return Err(Error::new("VERSION_CONFLICT"));}
            if let Some(m)=material {
                crate::medical_schema::enable(tx)?;
                if !new_source {
                    let prev=p["previous"].as_str().ok_or_else(invalid)?;
                    let raw:String=tx.query_row("SELECT coalesce(json_extract(body,'$.payload.review'),json_extract(body,'$.medical_material.review')) FROM confirmation WHERE request_id=?1",[prev],|r|r.get(0)).map_err(db)?;
                    if decode(&raw)?!=m["review"] {return Err(Error::new("REPORT_TRANSCRIPTION_CHANGED"));}
                }
            }
            action.consume(session,clock)?;
            let raw=input.map_or(0,|(bytes,_)|bytes.len() as i64);
            tx.execute("UPDATE space SET data_revision=?1,raw_bytes=raw_bytes+?2",params![version,raw]).map_err(db)?;
            if let (Some((bytes,_)),Some(locations))=(input,encoded.as_ref()) {
                tx.execute("INSERT INTO source(source_id,source_kind,content_sha256,byte_length,original,availability,locations,bom,replaces_source,recorded_at)
                    VALUES(?1,'IMAGE_OCR',?2,?3,?4,'AVAILABLE',?5,0,NULL,?6)",params![original,p["sha256"].as_str(),raw,bytes,locations,utc]).map_err(db)?;
            }
            let seq=audit(tx,&ctx,&op,&original,"BUSINESS",session.release_channel()?,&utc)?;
            let observations=if let Some(m)=material {
                medical_observations::insert(tx,&original,p["previous"].as_str().unwrap_or(&request),&request,m)?
            }else{Vec::new()};
            let receipt=Receipt{space:ctx.space.clone(),principal:ctx.principal.clone(),branch_id:ctx.branch.clone(),request_id:request.clone(),
                source_id:original.clone(),command_digest:digest.clone(),status:"COMMITTED".into(),observations,
                data_revision:version.to_string(),history_revision:(history_revision(tx)?+1).to_string(),audit_seq:seq.to_string()};
            crate::commit::finish(tx,&request,&digest,&history,&text(&canonical::value(&receipt)?)?,&utc)?;
            if cancelled(){return Err(Error::new("CANCELLED_NOT_COMMITTED"));}
            Ok(receipt)
        })
    }
    pub fn prior_report(&mut self,session:&Session,hash:&str,utc:&str)->Result<Option<String>>{
        self.audited(session,"PAGE","REPORT_ORIGINAL",utc,|c|
            c.query_row("SELECT source_id FROM source WHERE source_kind='IMAGE_OCR' AND availability='AVAILABLE' AND content_sha256=?1 ORDER BY source_id LIMIT 1",
                [hash],|row|row.get(0)).optional().map_err(db))
    }
    pub fn report_media(&mut self, s: &Session, id: &str, utc: &str) -> Result<Vec<u8>> {
        opaque(id)?;
        self.audited(s,"PAGE","REPORT_ORIGINAL",utc,|c|
            c.query_row("SELECT original FROM source WHERE source_id=?1 AND source_kind='IMAGE_OCR' AND availability='AVAILABLE'
                AND json_extract(locations,'$.format')=?2",params![id,report::FORMAT],|r|r.get(0)).optional().map_err(db)?.ok_or(Error::new("NOT_FOUND")))
    }
    pub fn report_comparisons(&mut self, session: &Session, utc: &str) -> Result<Value> {
        self.audited(session,"PAGE","REPORT_COMPARISON",utc,|c|{
            // Only comparable confirmed rows participate. Bounds, qualitative and blank findings remain in the source.
            let mut query=c.prepare("WITH revisions AS (SELECT c.body AS body,r.body AS receipt,ROW_NUMBER() OVER(
                PARTITION BY json_extract(r.body,'$.source_id') ORDER BY CAST(json_extract(r.body,'$.data_revision') AS INTEGER) DESC) AS rank
                FROM confirmation c JOIN receipt r USING(request_id) WHERE json_extract(c.body,'$.operation') IN ('IMPORT_REPORT','AMEND_REPORT','P0_IMPORT_AND_ADOPT')),
                terms AS (SELECT json_extract(receipt,'$.source_id') AS original,json_extract(receipt,'$.request_id') AS revision,
                json_extract(item.value,'$.fields.test') AS test,json_extract(item.value,'$.fields.unit') AS unit,
                json_extract(item.value,'$.fields.result') AS result,json_extract(item.value,'$.exam_date') AS day,
                json_extract(item.value,'$.key') AS field FROM revisions,json_each(coalesce(json_extract(body,'$.payload.review.rows'),json_extract(body,'$.medical_material.review.rows'))) item
                WHERE rank=1 AND json_extract(item.value,'$.included')=1)
                SELECT original,revision,test,unit,result,day,field FROM terms WHERE day<>'' AND unit<>'' ORDER BY test,unit,day DESC,original,field LIMIT 1001").map_err(db)?;
            let mut groups=std::collections::BTreeMap::<(String,String),Vec<Value>>::new();
            let mut cursor=query.query([]).map_err(db)?;
            let mut count=0;
            while let Some(row)=cursor.next().map_err(db)?{
                count+=1;
                if count>1000{break;}
                let get=|i|row.get::<_,String>(i).map_err(db);
                let (test,unit,val)=(get(2)?,get(3)?,get(4)?);
                if !val.parse::<f64>().is_ok_and(f64::is_finite){continue;}
                let group=groups.entry((test,unit)).or_default();
                let (original,day)=(get(0)?,get(5)?);
                if group.len()<2 && !group.iter().any(|record|record["original"]==original || record["day"]==day){
                    group.push(json!({"original":original,"revision":get(1)?,"value":val,"day":day,"key":get(6)?}));
                }
            }
            Ok(json!({"more":count>1000,"series":groups.into_iter().filter(|(_,r)|r.len()==2).map(|((test,unit),rows)|json!({"test":test,"unit":unit,"rows":rows})).collect::<Vec<_>>()}))
        })
    }
}

pub(super) fn detail(c: &Connection, id: &str, offset: u64) -> Result<Value> {
    let source = document(c, id)?;
    let mut q=c.prepare("SELECT r.request_id,c.recorded_at,coalesce(json_extract(c.body,'$.payload.review'),json_extract(c.body,'$.medical_material.review'))
        FROM confirmation c JOIN receipt r USING(request_id) WHERE json_extract(r.body,'$.source_id')=?1
        AND json_extract(c.body,'$.operation') IN ('IMPORT_REPORT','AMEND_REPORT','P0_IMPORT_AND_ADOPT')
        ORDER BY CAST(json_extract(r.body,'$.data_revision') AS INTEGER) DESC LIMIT 9 OFFSET ?2").map_err(db)?;
    let mut cur = q.query(params![id, offset as i64]).map_err(db)?;
    let mut history = Vec::new();
    while let Some(row) = cur.next().map_err(db)? {
        let raw: String = row.get(2).map_err(db)?;
        history.push(json!({"request":row.get::<_,String>(0).map_err(db)?,"at":row.get::<_,String>(1).map_err(db)?,"review":decode(&raw)?}));
    }
    let more = history.len() > 8;
    history.truncate(8);
    Ok(json!({"document":source,"history":history,"more":more,"observations":medical_observations::list(c,id)?}))
}
pub(crate) fn verify(
    c: &Connection,
    r: &Receipt,
    confirm: &Value,
    digest: &str,
    space: &str,
    principal: &str,
    claimed: &mut BTreeSet<i64>,
    revisions: &mut BTreeSet<i64>,
    sources: &mut BTreeSet<String>,
) -> Result<()> {
    let op = confirm["operation"].as_str().ok_or_else(corrupt)?;
    let p = &confirm["payload"];
    let doc = document(c, &r.source_id)?;
    report::validate_draft(&doc)?;
    let is_medical=medical::is_action(op);
    if is_medical{
        let m=&confirm["medical_material"];
        if !crate::medical_schema::enabled(c)? || confirm["selection_profile"]!=medical::PROFILE || confirm["dictionary"]!=p["resources"] || confirm["rules"]!=p["resources"] {return Err(corrupt());}
        medical_observations::verify_material(&doc,p,m)?;
        medical_observations::verify_refs(c,r,m)?;
    }else{check_payload(op,p,&doc)?;}
    let context = &confirm["context"];
    let version = r.data_revision.parse().map_err(|_| corrupt())?;
    let seq = r.audit_seq.parse().map_err(|_| corrupt())?;
    let expected = canonical::digest(
        "command/1",
        &json!({"operation":op,"payload":p,"request":r.request_id,"space":space,"principal":principal,"branch":r.branch_id}),
    )?;
    if r.status != "COMMITTED"
        || !is_medical && !r.observations.is_empty()
        || r.space != space
        || r.principal != principal
        || context["space"] != space
        || context["principal"] != principal
        || context["branch"] != r.branch_id
        || confirm["request"] != r.request_id
        || digest != expected
        || r.command_digest != digest
        || confirm["payload_digest"] != digest
        || r.source_id != p["original"].as_str().unwrap_or(&r.request_id)
        || !claimed.insert(seq)
        || !revisions.insert(version)
        || latest_before(c, &r.source_id, version)?.as_deref() != p["previous"].as_str()
    {
        return Err(corrupt());
    }
    let linked:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM source s,access_event e WHERE s.source_id=?1
        AND s.content_sha256=?2 AND e.seq=?3 AND e.operation=?4 AND e.scope=?1 AND e.class='BUSINESS' AND e.channel='LOCAL_HOST_UI'
        AND e.snapshot=?5 AND e.actor=?6 AND e.session=?7 AND e.epoch=?8 AND e.branch_snapshot=?9 AND e.decision='RELEASE_INTENT')",
        params![r.source_id,p["sha256"].as_str(),seq,op,version,principal,context["session"].as_str(),context["epoch"].as_str(),r.branch_id],|r|r.get(0)).map_err(db)?;
    if !linked || (matches!(op,report::IMPORT|medical::IMPORT) && !sources.insert(r.source_id.clone())) {
        return Err(corrupt());
    }
    Ok(())
}
