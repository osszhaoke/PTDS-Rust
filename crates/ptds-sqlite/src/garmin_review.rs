//! A Garmin summary has a stable identity, but this transport supplies no revision ordering.
//! Conflicting content is retained locally until an explicit, version-bound decision.
use crate::*;
use ptds_app::{
    access::Action,
    commands::{ObservationRef, Receipt},
    device_delivery::{DeliveryTicket, GARMIN},
    ports::{Clock, Ids},
    source::Locator,
    synthetic_events::{Event, candidate_at, parse},
};
use rusqlite::OptionalExtension;
use serde_json::{Value, json};
use std::collections::BTreeSet;

mod verify;
pub(crate) use verify::{decision as verify_decision, proposals as verify_proposals};

const APP_FLAG: i64 = 0x01000000;
const DDL: &str = include_str!("garmin_review.sql");
const DECISION: &str = "json_extract(f.body,'$.operation') IN ('GARMIN_ACCEPT','GARMIN_KEEP')";
fn sql_count(v: u64) -> Result<i64> {
    i64::try_from(v).map_err(|_| corrupt())
}
fn unsigned(v: i64) -> Result<u64> {
    u64::try_from(v).map_err(|_| corrupt())
}
fn corrupt() -> Error {
    Error::new("GARMIN_REVIEW_INTEGRITY")
}
pub(crate) fn present(c: &Connection) -> Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='garmin_summary_review')",[],|r|r.get(0)).map_err(db)
}
pub(crate) fn base_app(c: &Connection, raw: i64) -> Result<i64> {
    let tagged = raw & 0xff000000 == 0x51000000;
    if tagged != present(c)? {
        return Err(corrupt());
    }
    Ok(if tagged { raw - APP_FLAG } else { raw })
}
pub(crate) fn header_for(c: &Connection, base: i64) -> Result<i64> {
    Ok(if present(c)? { base + APP_FLAG } else { base })
}
fn enable(c: &Connection) -> Result<()> {
    let raw: i64 = c
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(db)?;
    let base = base_app(c, raw)?;
    if raw == base {
        crate::recovery::version_identity(c)?;
        c.execute_batch(DDL).map_err(db)?;
        c.pragma_update(None, "application_id", base + APP_FLAG)
            .map_err(db)?;
    }
    Ok(())
}
pub(crate) fn extra_usage(c: &Connection, grant: &str, cutoff: i64) -> Result<(i64, i64)> {
    if !present(c)? {
        return Ok((0, 0));
    }
    c.query_row("SELECT count(*),coalesce(sum(length(raw)),0) FROM garmin_summary_review WHERE grant_id=?1 AND audit_seq<=?2",
        params![grant,cutoff],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)
}
pub(crate) fn metadata(c: &Connection) -> Result<i64> {
    if !present(c)? {
        return Ok(0);
    }
    c.query_row("SELECT coalesce(sum(length(raw)+length(CAST(locator AS BLOB))+512),0) FROM garmin_summary_review",[],|r|r.get(0)).map_err(db)
}
pub(crate) fn reserved(c: &Connection, id: &str) -> Result<bool> {
    if !present(c)? {
        return Ok(false);
    }
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM garmin_summary_review WHERE proposal=?1)",
        [id],
        |r| r.get(0),
    )
    .map_err(db)
}
fn resolution(c: &Connection, proposal: &str) -> Result<Option<String>> {
    c.query_row(&format!("SELECT request_id FROM confirmation f WHERE {DECISION} AND json_extract(f.body,'$.payload.proposal')=?1"),
        [proposal],|r|r.get(0)).optional().map_err(db)
}
pub(crate) fn pending_originals(c: &Connection, stream: &str) -> Result<Vec<String>> {
    if !present(c)? {
        return Ok(vec![]);
    }
    let mut q=c.prepare(&format!("SELECT e.batch_id FROM garmin_summary_review p JOIN ingest_event e ON e.event_id=p.event
        JOIN grant_history h ON h.grant_id=p.grant_id AND h.revision=p.grant_revision
        WHERE json_extract(h.body,'$.scope.stream_id')=?1 AND p.audit_seq=(SELECT max(latest.audit_seq) FROM garmin_summary_review latest WHERE latest.event=p.event AND latest.digest=p.digest)
        AND NOT EXISTS(SELECT 1 FROM confirmation f WHERE {DECISION}
            AND json_extract(f.body,'$.payload.proposal')=p.proposal) GROUP BY e.batch_id ORDER BY max(p.audit_seq) DESC LIMIT 50")).map_err(db)?;
    q.query_map([stream], |r| r.get(0))
        .map_err(db)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db)
}

struct Proposal {
    id: String,
    original: String,
    event: String,
    observation: String,
    ticket: DeliveryTicket,
    raw: Vec<u8>,
    digest: String,
    locator: Locator,
    sequence: i64,
}
impl Proposal {
    fn load(c: &Connection, id: &str) -> Result<Self> {
        let (original,event,observation,stream,grant,revision,generation,raw,digest,locator,sequence):
            (String,String,String,String,String,i64,i64,Vec<u8>,String,String,i64)=
            c.query_row("SELECT e.batch_id,p.event,e.observation_id,json_extract(h.body,'$.scope.stream_id'),p.grant_id,p.grant_revision,
                p.generation,p.raw,p.digest,p.locator,p.audit_seq FROM garmin_summary_review p JOIN ingest_event e ON e.event_id=p.event
                JOIN grant_history h ON h.grant_id=p.grant_id AND h.revision=p.grant_revision WHERE p.proposal=?1",[id],
                |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?,r.get(9)?,r.get(10)?)))
                .optional().map_err(db)?.ok_or(Error::new("NOT_FOUND"))?;
        let ticket = DeliveryTicket {
            stream,
            grant,
            revision: unsigned(revision)?,
            generation: unsigned(generation)?,
        };
        Ok(Self {
            id: id.into(),
            original,
            event,
            observation,
            ticket,
            raw,
            digest,
            locator: serde_json::from_str(&locator).map_err(|_| corrupt())?,
            sequence,
        })
    }
    fn candidate(&self) -> Result<ptds_app::ingest::Candidate> {
        let payload = parse(&self.raw)?;
        let origin = payload.origin.as_ref().ok_or_else(corrupt)?;
        if origin.adapter != GARMIN
            || origin.key(&self.ticket.stream, "event")? != self.event
            || origin.key(&self.ticket.stream, "observation")? != self.observation
            || canonical::sha256(&self.raw) != self.digest
        {
            return Err(corrupt());
        }
        let Locator::SyntheticEvent {
            event_id,
            stream_id,
            ..
        } = &self.locator
        else {
            return Err(corrupt());
        };
        if event_id != &self.id || stream_id != &self.ticket.stream {
            return Err(corrupt());
        }
        candidate_at(self.raw.clone(), &payload, self.locator.clone())
    }
}
// Observation content and receipt identity come from the same Store snapshot.
fn current(c: &Connection, p: &Proposal) -> Result<ptds_app::commands::StoredObservation> {
    crate::query::load_one(c, &p.observation)?
        .filter(|o| o.status == "ACTIVE")
        .ok_or(Error::new("VERSION_CONFLICT"))
}
fn applicable(c: &Connection, p: &Proposal, t: &DeliveryTicket, at: i64) -> Result<bool> {
    if t.stream != p.ticket.stream {
        return Ok(false);
    }
    c.query_row("SELECT EXISTS(SELECT 1 FROM grant_history h WHERE h.grant_id=?1 AND h.revision=?2
        AND h.state='ACTIVE' AND json_extract(h.body,'$.scope.stream_id')=?3
        AND CAST(json_extract(h.body,'$.connection_generation') AS INTEGER)=?4 AND h.audit_seq<=?6
        AND NOT EXISTS(SELECT 1 FROM grant_history newer WHERE json_extract(newer.body,'$.scope.stream_id')=?3
            AND newer.audit_seq>h.audit_seq AND newer.audit_seq<=?6)
        AND NOT EXISTS(SELECT 1 FROM grant_history other JOIN access_event a ON other.audit_seq=a.seq
            WHERE json_extract(other.body,'$.scope.stream_id')=?3 AND other.audit_seq>?5 AND other.audit_seq<=?6
              AND a.operation NOT IN ('GRANT_CLOSE','GRANT_RESTART','GRANT_START')))",
        params![t.grant,sql_count(t.revision)?,t.stream,sql_count(t.generation)?,p.sequence,at],|r|r.get(0)).map_err(db)
}
// Canonical confirmation commands use decimal strings for integer fields.
fn bound_ticket(ticket: &DeliveryTicket) -> Value {
    json!({"stream":ticket.stream,"grant":ticket.grant,"revision":ticket.revision.to_string(),"generation":ticket.generation.to_string()})
}
fn read_ticket(v: &Value) -> Result<DeliveryTicket> {
    let field = |key: &str| v[key].as_str().ok_or_else(corrupt);
    Ok(DeliveryTicket {
        stream: field("stream")?.into(),
        grant: field("grant")?.into(),
        revision: ptds_app::grants::uint(field("revision")?)?,
        generation: ptds_app::grants::uint(field("generation")?)?,
    })
}
fn active_at(c: &Connection, stream: &str) -> Result<Option<DeliveryTicket>> {
    c.query_row("SELECT state,grant_id,revision,CAST(json_extract(body,'$.connection_generation') AS INTEGER)
        FROM grant_history WHERE json_extract(body,'$.scope.stream_id')=?1 ORDER BY audit_seq DESC LIMIT 1",
        [stream],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?))).optional().map_err(db)?
        .filter(|(state,_,_,_)|state=="ACTIVE").map(|(_,grant,revision,generation)|Ok(DeliveryTicket{stream:stream.into(),grant,
            revision:unsigned(revision)?,generation:unsigned(generation)?})).transpose()
}
pub(crate) fn detail(c: &Connection, original: &str) -> Result<Vec<Value>> {
    if !present(c)? {
        return Ok(vec![]);
    }
    let mut stmt=c.prepare(&format!("SELECT p.proposal FROM garmin_summary_review p JOIN ingest_event e ON e.event_id=p.event
        WHERE e.batch_id=?1 AND p.audit_seq=(SELECT max(latest.audit_seq) FROM garmin_summary_review latest WHERE latest.event=p.event AND latest.digest=p.digest)
        AND NOT EXISTS(SELECT 1 FROM confirmation f WHERE {DECISION} AND json_extract(f.body,'$.payload.proposal')=p.proposal)
        ORDER BY p.audit_seq DESC LIMIT 32")).map_err(db)?;
    let ids = stmt
        .query_map([original], |r| r.get(0))
        .map_err(db)?
        .collect::<rusqlite::Result<Vec<String>>>()
        .map_err(db)?;
    ids.into_iter().map(|id|{
        let p=Proposal::load(c,&id)?;let old=current(c,&p)?;let candidate=p.candidate()?;let row=&candidate.rows[0];
        let eligible=match active_at(c,&p.ticket.stream)? {Some(t)=>applicable(c,&p,&t,i64::MAX)?,None=>false};
        Ok(json!({"proposal":id,"revision":old.revision,"eligible":eligible,
            "saved":{"day":old.row.observed_date,"offset":old.row.utc_offset,"steps":old.row.canonical_value},
            "incoming":{"day":row.observed_date,"offset":row.utc_offset,"steps":row.canonical_value}}))
    }).collect()
}

impl Store {
    pub(crate) fn record_garmin_proposal(
        &mut self,
        s: &Session,
        ticket: &DeliveryTicket,
        event: &str,
        original: &str,
        raw: Vec<u8>,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let digest = canonical::sha256(&raw);
        if present(&self.conn)? {
            let old:Option<String>=self.conn.query_row("SELECT proposal FROM garmin_summary_review WHERE event=?1 AND digest=?2 ORDER BY audit_seq DESC LIMIT 1",
                params![event,digest],|r|r.get(0)).optional().map_err(db)?;
            if let Some(id) = old {
                if resolution(&self.conn, &id)?.is_some() {
                    return self.request_status(s, original, &clock.utc());
                }
                if applicable(
                    &self.conn,
                    &Proposal::load(&self.conn, &id)?,
                    ticket,
                    i64::MAX,
                )? {
                    return Ok(json!({"state":"PENDING_REVIEW","original":original,"proposal":id}));
                }
                // This is a fresh delivery under a new permission. The old confirmation stays invalid.
            }
        }
        let ctx = self.context(s)?;
        let live = self
            .live_grant
            .as_ref()
            .ok_or(Error::new("GRANT_NOT_ACTIVE"))?;
        let index = live.last_receive.map_or(1, |(i, _)| i + 1);
        let progress = live.progress.clone();
        let observed = Event::receive(raw.clone(), &ticket.stream, index, ids, clock)?;
        if observed.event_id != event {
            return Err(corrupt());
        }
        let proposal = ids.next()?;
        opaque(&proposal)?;
        let mut loc = observed.candidate.locations[0].clone();
        let Locator::SyntheticEvent {
            event_id,
            host_monotonic_ms,
            ..
        } = &mut loc
        else {
            return Err(corrupt());
        };
        *event_id = proposal.clone();
        let tick = host_monotonic_ms.parse::<u64>().map_err(|_| corrupt())?;
        let locator = text(&canonical::value(&loc)?)?;
        let utc = clock.utc();
        let next=self.transact(|tx|{
            check_context(tx,s,&ctx.space,&ctx.principal)?;business(tx)?;
            if cancel(){return Err(Error::new("CANCELLED_NOT_COMMITTED"));}
            let next=progress.commit_batch(&ctx.generation,clock.millis(),ticket.revision,ticket.generation,1,raw.len() as u64)
                .map_err(ptds_app::grants::grant_error)?;
            enable(tx)?;crate::grants::request_unused(tx,&proposal)?;
            tx.execute("UPDATE space SET history_dirty=1",[]).map_err(db)?;
            let seq=audit(tx,&ctx,"GARMIN_PROPOSE",&proposal,"BUSINESS","LOCAL_CONTROL",&utc)?;
            tx.execute("INSERT INTO garmin_summary_review(proposal,event,grant_id,grant_revision,generation,digest,raw,locator,audit_seq)
                VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",params![proposal,event,ticket.grant,sql_count(ticket.revision)?,sql_count(ticket.generation)?,digest,raw,locator,seq]).map_err(db)?;
            if cancel(){return Err(Error::new("CANCELLED_NOT_COMMITTED"));}
            Ok(next)
        })?;
        let live = self
            .live_grant
            .as_mut()
            .ok_or(Error::new("GRANT_NOT_ACTIVE"))?;
        live.progress = next;
        live.last_receive = Some((index, tick));
        Ok(json!({"state":"PENDING_REVIEW","original":original,"proposal":proposal}))
    }

    pub fn garmin_decision_payload(
        &mut self,
        s: &Session,
        original: &str,
        proposal: &str,
        expected: &str,
        clock: &dyn Clock,
    ) -> Result<Value> {
        self.exercise_space()?;
        opaque(original)?;
        opaque(proposal)?;
        if !present(&self.conn)? {
            return Err(Error::new("NOT_FOUND"));
        }
        let p = Proposal::load(&self.conn, proposal)?;
        if p.original != original || resolution(&self.conn, proposal)?.is_some() {
            return Err(Error::new("VERSION_CONFLICT"));
        }
        let old = current(&self.conn, &p)?;
        if old.revision != expected {
            return Err(Error::new("VERSION_CONFLICT"));
        }
        let candidate = p.candidate()?;
        let row = &candidate.rows[0];
        let origin = parse(&p.raw)?.origin.ok_or_else(corrupt)?;
        let ticket = self.device_ticket(s, GARMIN, &origin.device, clock)?;
        if !applicable(&self.conn, &p, &ticket, i64::MAX)? {
            return Err(Error::new("GRANT_BINDING_MISMATCH"));
        }
        Ok(
            json!({"original":original,"proposal":proposal,"digest":p.digest,"observation_id":p.observation,
            "expected_revision":expected,"ticket":bound_ticket(&ticket),"device":origin.device,
            "saved":{"day":old.row.observed_date,"offset":old.row.utc_offset,"steps":old.row.canonical_value},
            "incoming":{"day":row.observed_date,"offset":row.utc_offset,"steps":row.canonical_value}}),
        )
    }

    pub fn resolve_garmin(
        &mut self,
        s: &Session,
        action: &mut Action,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Receipt> {
        self.exercise_space()?;
        let ctx = self.context(s)?;
        let op = action.operation().to_owned();
        let accept = op == "GARMIN_ACCEPT";
        if !accept && op != "GARMIN_KEEP" {
            return Err(Error::new("INVALID_QUERY"));
        }
        let request = action.request().to_owned();
        let digest = action.digest().to_owned();
        if let Some(known) = crate::commit::original_receipt(&self.conn, &request, &digest)? {
            return Ok(known);
        }
        let payload = action.payload().clone();
        let field = |k: &str| payload[k].as_str().ok_or(Error::new("INVALID_QUERY"));
        let original = field("original")?;
        let id = field("proposal")?;
        let expected = field("expected_revision")?;
        let fresh = self.garmin_decision_payload(s, original, id, expected, clock)?;
        if fresh != payload {
            return Err(Error::new("VERSION_CONFLICT"));
        }
        let proposal = Proposal::load(&self.conn, id)?;
        let candidate = proposal.candidate()?;
        let prev = current(&self.conn, &proposal)?;
        let base_rev = expected.parse::<i64>().map_err(|_| corrupt())?;
        let ticket = read_ticket(&payload["ticket"])?;
        let deadline = self
            .device_grants
            .get(&ticket.stream)
            .ok_or(Error::new("GRANT_NOT_ACTIVE"))?
            .progress
            .deadline_ms();
        let history = text(&action.history())?;
        let utc = clock.utc();
        let row = text(&canonical::value(&candidate.rows[0])?)?;
        let coords = text(&json!({"coordinates":candidate.locations,"ids":candidate.locator_ids}))?;
        self.transact(|tx|{
            check_context(tx,s,&ctx.space,&ctx.principal)?;business(tx)?;
            if cancel(){return Err(Error::new("CANCELLED_NOT_COMMITTED"));}
            if clock.millis()>=deadline || !applicable(tx,&proposal,&ticket,i64::MAX)? {return Err(Error::new("GRANT_BINDING_MISMATCH"));}
            if current(tx,&proposal)?.revision!=expected || resolution(tx,id)?.is_some(){return Err(Error::new("VERSION_CONFLICT"));}
            action.consume(s,clock)?;
            let mut observations=vec![];
            if accept {
                tx.execute("INSERT INTO source VALUES(?1,'SYNTHETIC_EVENT',?2,?3,?4,'AVAILABLE',?5,0,?6,?7)",
                    params![id,proposal.digest,proposal.raw.len() as i64,proposal.raw,coords,prev.source_id,utc]).map_err(db)?;
                tx.execute("INSERT INTO observation VALUES(?1,?2,?3,1,'ACTIVE',?4,?5,?6,'FACT')",
                    params![proposal.observation,base_rev+1,id,base_rev,utc,row]).map_err(db)?;
                tx.execute("UPDATE space SET version_count=version_count+1,data_revision=data_revision+1,raw_bytes=raw_bytes+?1",
                    [proposal.raw.len() as i64]).map_err(db)?;
                observations.push(ObservationRef{observation_id:proposal.observation.clone(),revision:(base_rev+1).to_string()});
            }
            tx.execute("UPDATE space SET history_dirty=1",[]).map_err(db)?;
            let seq=audit(tx,&ctx,&op,original,"BUSINESS",s.release_channel()?,&utc)?;
            let receipt=Receipt{request_id:request.clone(),command_digest:digest.clone(),space:ctx.space.clone(),
                principal:ctx.principal.clone(),status:"COMMITTED".into(),branch_id:ctx.branch.clone(),observations,
                source_id:if accept{id.into()}else{prev.source_id.clone()},data_revision:revision(tx)?.to_string(),
                history_revision:(history_revision(tx)?+1).to_string(),audit_seq:seq.to_string()};
            crate::commit::write_receipt(tx,&request,&digest,&history,&text(&canonical::value(&receipt)?)?,&utc)?;
            if accept {tx.execute("DELETE FROM current_projection",[]).map_err(db)?;}
            if cancel(){return Err(Error::new("CANCELLED_NOT_COMMITTED"));}
            Ok(receipt)
        })
    }
}
