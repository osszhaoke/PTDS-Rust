use super::*;
use ptds_app::{access::Action, commands::Receipt, manual::Form, ports::Clock};
use std::collections::BTreeSet;

const FORMAT: &str = "PTDS-MANUAL/1";

fn invalid() -> Error { Error::new("MANUAL_INPUT_INVALID") }

fn check_payload(op: &str, p: &Value) -> Result<()> {
    let obj=p.as_object().ok_or_else(invalid)?;
    if obj.len()!=4 || !["format","original","previous","form"].iter().all(|k|obj.contains_key(*k))
        || p["format"]!=FORMAT { return Err(invalid()); }
    if op=="MANUAL_SAVE" {
        if !p["original"].is_null() || !p["previous"].is_null() { return Err(invalid()); }
    } else {
        if !matches!(op,"MANUAL_CORRECT"|"MANUAL_RETRACT") { return Err(invalid()); }
        for k in ["original","previous"] { opaque(p[k].as_str().ok_or_else(invalid)?)?; }
    }
    if op=="MANUAL_RETRACT" {
        if !p["form"].is_null() { return Err(invalid()); }
    } else {
        let form:Form=serde_json::from_value(p["form"].clone()).map_err(|_|invalid())?;
        form.validate()?;
    }
    Ok(())
}

fn predecessor(conn: &Connection, original: &str, before: i64) -> Result<Option<(String,String)>> {
    conn.query_row("SELECT r.request_id,json_extract(c.body,'$.operation')
        FROM receipt r JOIN confirmation c USING(request_id)
        WHERE json_extract(c.body,'$.payload.format')=?1 AND json_extract(r.body,'$.source_id')=?2
        AND CAST(json_extract(r.body,'$.data_revision') AS INTEGER)<?3
        ORDER BY CAST(json_extract(r.body,'$.data_revision') AS INTEGER) DESC LIMIT 1",
        params![FORMAT,original,before],|r| Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)
}

fn check_previous(conn:&Connection,op:&str,p:&Value,original:&str,version:i64)->Result<()> {
    let found=predecessor(conn,original,version)?;
    match (op,found) {
        ("MANUAL_SAVE",None)=>Ok(()),
        ("MANUAL_CORRECT"|"MANUAL_RETRACT",Some((id,op))) if p["previous"]==id && op!="MANUAL_RETRACT"=>Ok(()),
        _=>Err(Error::new("VERSION_CONFLICT"))
    }
}

impl Store {
    pub fn save_manual(&mut self, session:&Session, action:&mut Action, clock:&dyn Clock, cancel:&dyn Fn()->bool)->Result<Receipt> {
        let ctx=self.context(session)?;
        if crate::retirement::profile(&self.conn)?.nature != if self.scope.is_production() { "REAL" } else { "SYNTHETIC" } {
            return Err(Error::new("SOURCE_NOT_ADMITTED"));
        }
        let op=action.operation().to_owned();
        if !ptds_app::manual::is_action(&op) { return Err(invalid()); }
        let payload=action.payload().clone();
        check_payload(&op,&payload)?;
        let request=action.request().to_owned();
        let digest=action.digest().to_owned();
        let original=payload["original"].as_str().unwrap_or(&request).to_owned();
        let history=text(&action.history())?;
        let utc=clock.utc();
        self.transact(|tx|{
            check_context(tx,session,&ctx.space,&ctx.principal)?;
            if let Some(existing)=crate::commit::original_receipt(tx,&request,&digest)? {return Ok(existing);}
            crate::grants::request_unused(tx,&request)?;
            business(tx)?;
            if cancel(){return Err(Error::new("CANCELLED_NOT_COMMITTED"))}
            let version=revision(tx)?.checked_add(1).ok_or(Error::new("OVERFLOW"))?;
            check_previous(tx,&op,&payload,&original,version)?;
            action.consume(session,clock)?;
            tx.execute("UPDATE space SET data_revision=?1",[version]).map_err(db)?;
            let seq=audit(tx,&ctx,&op,&original,"BUSINESS",session.release_channel()?,&utc)?;
            let receipt=Receipt {space:ctx.space.clone(),principal:ctx.principal.clone(),request_id:request.clone(),command_digest:digest.clone(),
                status:"COMMITTED".into(),source_id:original.clone(),observations:vec![],data_revision:version.to_string(),
                history_revision:(history_revision(tx)?+1).to_string(),audit_seq:seq.to_string(),branch_id:ctx.branch.clone()};
            crate::commit::finish(tx,&request,&digest,&history,&text(&canonical::value(&receipt)?)?,&utc)?;
            if cancel(){return Err(Error::new("CANCELLED_NOT_COMMITTED"))}
            Ok(receipt)
        })
    }
}

/// A manual submission lives in its typed confirmation and the standard receipt, including text-only entries.
/// Old readers reject its unknown operation on open. A new reader validates the complete original-to-latest chain.
pub(crate) fn verify(conn:&Connection, receipt:&Receipt, c:&Value, digest:&str, space:&str, principal:&str,
    seen:&mut BTreeSet<i64>, revisions:&mut BTreeSet<i64>)->Result<()> {
    let bad=||Error::new("HISTORY_CLOSURE_ERROR");
    let op=c["operation"].as_str().ok_or_else(bad)?;
    let p=&c["payload"];
    check_payload(op,p)?;
    let ctx=&c["context"];
    let ver=receipt.data_revision.parse::<i64>().map_err(|_|bad())?;
    let seq=receipt.audit_seq.parse::<i64>().map_err(|_|bad())?;
    let expected=canonical::digest("command/1",&json!({"operation":op,"payload":p,"request":receipt.request_id,
        "space":space,"principal":principal,"branch":receipt.branch_id}))?;
    if receipt.space!=space || receipt.principal!=principal || ctx["space"]!=space || ctx["principal"]!=principal
        || ctx["branch"]!=receipt.branch_id || receipt.request_id!=c["request"] || receipt.status!="COMMITTED"
        || !receipt.observations.is_empty() || receipt.command_digest!=digest || digest!=expected || c["payload_digest"]!=expected
        || receipt.source_id!=p["original"].as_str().unwrap_or(&receipt.request_id) || !revisions.insert(ver) || !seen.insert(seq) {
        return Err(bad());
    }
    check_previous(conn,op,p,&receipt.source_id,ver)?;
    let event:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM access_event WHERE seq=?1 AND operation=?2 AND scope=?3
        AND snapshot=?4 AND class='BUSINESS' AND decision='RELEASE_INTENT' AND actor=?5 AND session=?6
        AND epoch=?7 AND branch_snapshot=?8)",params![seq,op,receipt.source_id,ver,principal,
        ctx["session"].as_str().ok_or_else(bad)?,ctx["epoch"].as_str().ok_or_else(bad)?,receipt.branch_id],|r|r.get(0)).map_err(db)?;
    if !event{return Err(bad());}
    Ok(())
}
