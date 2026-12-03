use crate::*;
use ptds_app::{
    grants::{grant_error, uint},
    ports::Clock,
    synthetic_events::{Batch, FORMAT},
};
use ptds_core::grant::{Progress, State};
use rusqlite::OptionalExtension;
use serde_json::{Value, json};
use std::collections::BTreeSet;

impl Store {
    fn batch_permission(
        &mut self,
        session: &Session,
        batch: &Batch,
        clock: &dyn Clock,
    ) -> Result<Progress> {
        self.refresh_grant(session, clock)?;
        let c = self.context(session)?;
        let live = self
            .live_grant
            .as_ref()
            .ok_or_else(|| Error::new("GRANT_NOT_ACTIVE"))?;
        if live.blocked {
            return Err(Error::new("UNKNOWN"));
        }
        if live.id != batch.grant_id
            || batch.context != c
            || live.scope.context != c
        {
            return Err(Error::new("GRANT_BINDING_MISMATCH"));
        }
        batch.validate_stream(&live.scope.stream_id, &live.scope.metric_ids)?;
        let mut previous = live.last_receive;
        for event in &batch.events {
            let payload = ptds_app::synthetic_events::parse(&event.candidate.bytes)?;
            ptds_app::device_delivery::check_event(&live.scope,&payload)?;
            if let ptds_app::source::Locator::SyntheticEvent {
                receive_index,
                host_monotonic_ms,
                ..
            } = &event.candidate.locations[0]
            {
                let current = (uint(receive_index)?, uint(host_monotonic_ms)?);
                if current.1 < live.progress.started_ms()
                    || current.1 > clock.millis()
                    || previous.is_some_and(|p| current.0 <= p.0 || current.1 < p.1)
                {
                    return Err(Error::new("RECEIVE_ORDER"));
                }
                previous = Some(current);
            }
        }
        live.progress
            .commit_batch(
                &c.generation,
                clock.millis(),
                batch.grant_revision,
                batch.connection_generation,
                batch.events.len() as u64,
                batch.raw_bytes(),
            )
            .map_err(grant_error)
    }
    fn batch_retry(
        &mut self,
        session: &Session,
        batch: &Batch,
        clock: &dyn Clock,
    ) -> Result<Option<Value>> {
        self.context(session)?;
        if self.poisoned {
            return Err(Error::new("UNKNOWN"));
        }
        let old: Option<String> = self
            .conn
            .query_row(
                "SELECT digest FROM batch_intent WHERE request_id=?1",
                [&batch.request_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        if let Some(d) = old {
            if d != batch.digest()? {
                return Err(Error::new("REQUEST_CONFLICT"));
            }
            return self
                .request_status(session, &batch.request_id, &clock.utc())
                .map(Some);
        }
        Ok(None)
    }
    /// Durable admission is distinct from a volatile queue. No payload is released.
    pub fn admit_batch(
        &mut self,
        session: &Session,
        batch: &Batch,
        clock: &dyn Clock,
    ) -> Result<Value> {
        if let Some(status) = self.batch_retry(session, batch, clock)? {
            return Ok(status);
        }
        let c = self.context(session)?;
        // Event redelivery may return another batch's receipt without inserting an
        // intent. Check the supplied request owner before that early success too.
        // Same-request/same-digest retries were already handled above.
        crate::grants::request_unused(&self.conn, &batch.request_id)?;
        let command = batch.describe()?;
        let digest = batch.digest()?;
        let mut old_batches = BTreeSet::new();
        let mut duplicate_count = 0;
        for event in &batch.events {
            let old: Option<(String, String)> = self
                .conn
                .query_row(
                    "SELECT batch_id,body FROM ingest_event WHERE event_id=?1",
                    [&event.event_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(db)?;
            if let Some((original, body)) = old {
                if decode(&body)? != event.record()? {
                    return Err(Error::new("EVENT_CONFLICT"));
                }
                duplicate_count += 1;
                old_batches.insert(original);
            }
        }
        if duplicate_count > 0 {
            if duplicate_count == batch.events.len() && old_batches.len() == 1 {
                return self.request_status(
                    session,
                    old_batches
                        .iter()
                        .next()
                        .ok_or_else(|| Error::new("UNKNOWN"))?,
                    &clock.utc(),
                );
            }
            return Err(Error::new("DUPLICATE_EVENT_QUERY_ORIGINAL_BATCH"));
        }
        self.batch_permission(session, batch, clock)?;
        let request = &batch.request_id;
        let utc = clock.utc();
        self.transact(|tx|{
            check_context(tx,session,&c.space,&c.principal)?;business(tx)?;crate::grants::request_unused(tx,request)?;
            if tx.prepare("SELECT 1 FROM batch_intent WHERE grant_id=?1 AND state='PENDING'").map_err(db)?.exists([&batch.grant_id]).map_err(db)?{return Err(Error::new("BATCH_PENDING"));}
            tx.execute("UPDATE space SET history_dirty=1",[]).map_err(db)?;
            let seq=audit(tx,&c,"INGEST_INTENT",request,"BUSINESS","LOCAL_CONTROL",&utc)?;
            let body=json!({"request_id":request,"grant_id":batch.grant_id,"state":"PENDING","command":command,"command_digest":digest,"audit_seq":seq.to_string(),"terminal_audit_seq":null,"reason":null});
            tx.execute("INSERT INTO batch_intent VALUES(?1,?2,?3,?4,'PENDING',?5,?6,NULL)",params![request,digest,batch.grant_id,batch.grant_revision as i64,text(&body)?,seq]).map_err(db)?;
            Ok(json!({"request_id":request,"kind":"INGEST_BATCH","state":"PENDING","durability":"PERSISTED","receipt":null}))
        })
    }
    /// Lock-free validation followed by one bounded facts/originals/receipt/audit transaction.
    pub fn commit_batch(
        &mut self,
        session: &Session,
        batch: &Batch,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let status = self
            .batch_retry(session, batch, clock)?
            .ok_or_else(|| Error::new("BATCH_NOT_ADMITTED"))?;
        if status["state"] != "PENDING" {
            return Ok(status);
        }
        if cancel() {
            self.cancel_batch(session, &batch.request_id, clock)?;
            return Err(Error::new("CANCELLED_NOT_COMMITTED"));
        }
        match self.batch_permission(session, batch, clock) {
            Ok(_) => {}
            Err(e) => {
                self.end_batch(session, &batch.request_id, "FAILED", e.code, clock)?;
                return Err(e);
            }
        };
        let c = self.context(session)?;
        let digest = batch.digest()?;
        let utc = clock.utc();
        let rows = batch
            .events
            .iter()
            .map(|e| {
                Ok((
                    text(&canonical::value(&e.candidate.rows[0])?)?,
                    text(
                        &json!({"coordinates":e.candidate.locations,"ids":e.candidate.locator_ids}),
                    )?,
                    text(&e.record()?)?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        let live = self
            .live_grant
            .as_ref()
            .ok_or_else(|| Error::new("GRANT_NOT_ACTIVE"))?;
        let scope = live.scope.clone();
        let progress = live.progress.clone();
        let result=self.transact(|tx|{
            check_context(tx,session,&c.space,&c.principal)?;
            let state:String=tx.query_row("SELECT state FROM batch_intent WHERE request_id=?1 AND digest=?2",params![batch.request_id,digest],|r|r.get(0)).map_err(db)?;
            if state!="PENDING"{return Err(Error::new("BATCH_TERMINAL"));}
            // No parsing/user interaction while locked. Recheck live time at the linearization path.
            let next=progress.commit_batch(&c.generation,clock.millis(),batch.grant_revision,batch.connection_generation,batch.events.len() as u64,batch.raw_bytes()).map_err(grant_error)?;
            let version=revision(tx)?.checked_add(1).ok_or_else(||Error::new("OVERFLOW"))?;
            tx.execute("UPDATE space SET raw_bytes=raw_bytes+?1,version_count=version_count+?2,data_revision=?3,history_dirty=1",params![batch.raw_bytes() as i64,batch.events.len() as i64,version]).map_err(db)?;
            let seq=audit(tx,&c,"INGEST_COMMIT",&batch.request_id,"BUSINESS","LOCAL_CONTROL",&utc)?;
            let receipt=json!({"request_id":batch.request_id,"kind":"INGEST_BATCH","state":"COMMITTED","space":c.space,"principal":c.principal,"branch_id":c.branch,"command_digest":digest,"grant_id":batch.grant_id,"grant_revision":batch.grant_revision.to_string(),"events":batch.events.iter().map(|e|e.event_id.clone()).collect::<Vec<_>>(),"sources":batch.events.iter().map(|e|e.event_id.clone()).collect::<Vec<_>>(),"observations":batch.events.iter().map(|e|json!({"observation_id":e.observation_id,"revision":"1"})).collect::<Vec<_>>(),"data_revision":version.to_string(),"history_revision":(history_revision(tx)?+1).to_string(),"audit_seq":seq.to_string()});
            tx.execute("INSERT INTO batch_receipt VALUES(?1,?2,?3)",params![batch.request_id,digest,text(&receipt)?]).map_err(db)?;
            for (event,(row,locations,record)) in batch.events.iter().zip(&rows) {
                if cancel(){return Err(Error::new("CANCELLED_NOT_COMMITTED"));}
                tx.execute("INSERT INTO source VALUES(?1,'SYNTHETIC_EVENT',?2,?3,?4,'AVAILABLE',?5,0,NULL,?6)",params![event.event_id,event.candidate.original.sha256,event.candidate.bytes.len() as i64,event.candidate.bytes,locations,utc]).map_err(db)?;
                tx.execute("INSERT INTO observation(observation_id,revision,source_id,record_ordinal,status,previous_revision,recorded_at,row_json) VALUES(?1,1,?2,1,'ACTIVE',NULL,?3,?4)",params![event.observation_id,event.event_id,utc,row]).map_err(db)?;
                tx.execute("INSERT INTO ingest_event VALUES(?1,?2,?3,?4,?5)",params![event.event_id,batch.request_id,event.event_id,event.observation_id,record]).map_err(db)?;
            }
            tx.execute("UPDATE batch_intent SET state='COMMITTED',terminal_audit_seq=?2,body=json_set(body,'$.state','COMMITTED','$.terminal_audit_seq',cast(?2 AS TEXT)) WHERE request_id=?1",params![batch.request_id,seq]).map_err(db)?;
            tx.execute("DELETE FROM current_projection",[]).map_err(db)?;
            if next.state()==State::Expired {let body=crate::grants::progress_body(&batch.grant_id,&scope,&next)?;crate::grants::record(tx,body,&c,"GRANT_EXPIRE",None,&utc,"MAINTENANCE")?;}
            if cancel(){return Err(Error::new("CANCELLED_NOT_COMMITTED"));}Ok((receipt,next))
        });
        match result {
            Ok((receipt, next)) => {
                if let Some(live) = self.live_grant.as_mut() {
                    live.progress = next;
                    if let Some(event) = batch.events.last()
                        && let ptds_app::source::Locator::SyntheticEvent {
                            receive_index,
                            host_monotonic_ms,
                            ..
                        } = &event.candidate.locations[0]
                    {
                        live.last_receive = Some((uint(receive_index)?, uint(host_monotonic_ms)?));
                    }
                }
                Ok(
                    json!({"request_id":batch.request_id,"kind":"INGEST_BATCH","state":"COMMITTED","durability":"PERSISTED","receipt":receipt}),
                )
            }
            Err(e) => {
                if !self.poisoned {
                    self.end_batch(
                        session,
                        &batch.request_id,
                        if e.code == "CANCELLED_NOT_COMMITTED" {
                            "CANCELLED"
                        } else {
                            "FAILED"
                        },
                        e.code,
                        clock,
                    )?;
                }
                Err(e)
            }
        }
    }
    fn end_batch(
        &mut self,
        session: &Session,
        id: &str,
        state: &str,
        reason: &str,
        clock: &dyn Clock,
    ) -> Result<()> {
        let c = self.context(session)?;
        let result = self.transact_reserved(|tx| {
            finish_intent(tx, &c, id, state, reason, &clock.utc(), "BUSINESS")
        });
        if result.is_err() {
            self.poisoned = true;
            if let Some(live) = self.live_grant.as_mut() {
                live.blocked = true;
            }
        }
        result
    }
    pub fn cancel_batch(
        &mut self,
        session: &Session,
        id: &str,
        clock: &dyn Clock,
    ) -> Result<Value> {
        let old = self.request_status(session, id, &clock.utc())?;
        if old["state"] == "COMMITTED" {
            return Ok(json!({"outcome":"TOO_LATE_COMMITTED","status":old}));
        }
        if old["kind"] != "INGEST_BATCH" {
            return Err(Error::new("REQUEST_KIND_MISMATCH"));
        }
        if old["state"] != "PENDING" {
            return Ok(json!({"outcome":"ALREADY_TERMINAL","status":old}));
        }
        self.end_batch(session, id, "CANCELLED", "OWNER_CANCEL", clock)?;
        Ok(json!({"outcome":"CANCELLED_NOT_COMMITTED","request_id":id}))
    }
}
fn finish_intent(
    conn: &Connection,
    c: &Context,
    id: &str,
    state: &str,
    reason: &str,
    utc: &str,
    class: &str,
) -> Result<()> {
    // Pending body is already accounted; terminal delta is bounded below one 4KiB row.
    if reason.len() > 128 || !matches!(state, "FAILED" | "CANCELLED" | "INTERRUPTED") {
        return Err(Error::new("INVALID_INPUT"));
    }
    let pending: bool = conn
        .prepare("SELECT 1 FROM batch_intent WHERE request_id=?1 AND state='PENDING'")
        .map_err(db)?
        .exists([id])
        .map_err(db)?;
    if !pending {
        return Ok(());
    }
    conn.execute("UPDATE space SET history_dirty=1", [])
        .map_err(db)?;
    let seq = audit(conn, c, "INGEST_TERMINAL", id, class, "LOCAL_CONTROL", utc)?;
    conn.execute("UPDATE batch_intent SET state=?2,terminal_audit_seq=?3,body=json_set(body,'$.state',?2,'$.terminal_audit_seq',cast(?3 AS TEXT),'$.reason',?4) WHERE request_id=?1",params![id,state,seq,reason]).map_err(db)?;
    Ok(())
}
pub(crate) fn interrupt(conn: &Connection) -> Result<()> {
    let c = conn
        .query_row(
            "SELECT space_id,principal_id,branch_id,policy_epoch FROM space",
            [],
            |r| {
                Ok(Context {
                    space: r.get(0)?,
                    principal: r.get(1)?,
                    branch: r.get(2)?,
                    epoch: r.get::<_, i64>(3)?.to_string(),
                    session: "SYSTEM_LIFECYCLE".into(),
                    generation: "NO_CAPABILITY".into(),
                })
            },
        )
        .map_err(db)?;
    let mut q = conn
        .prepare("SELECT request_id FROM batch_intent WHERE state='PENDING'")
        .map_err(db)?;
    let ids = q
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(db)?
        .map(|r| r.map_err(db))
        .collect::<Result<Vec<_>>>()?;
    for id in ids {
        finish_intent(
            conn,
            &c,
            &id,
            "INTERRUPTED",
            "OWNER_ENDED",
            &ptds_app::time_profile::utc_now(),
            "MAINTENANCE",
        )?;
    }
    Ok(())
}

pub(crate) struct VerifiedBatch {
    pub revision: i64,
    pub facts: Vec<(String, String)>,
    pub sources: Vec<String>,
}
pub(crate) fn verify(conn: &Connection, claimed: &mut BTreeSet<i64>) -> Result<Vec<VerifiedBatch>> {
    crate::grants::verify_request_namespace(conn)?;
    let fail = || Error::new("BATCH_CLOSURE_ERROR");
    let mut out = Vec::new();
    let mut owned_events = BTreeSet::new();
    let mut committed_ids = BTreeSet::new();
    let mut q=conn.prepare("SELECT request_id,digest,grant_id,grant_revision,state,body,audit_seq,terminal_audit_seq FROM batch_intent ORDER BY request_id").map_err(db)?;
    let mut rows = q.query([]).map_err(db)?;
    while let Some(r) = rows.next().map_err(db)? {
        let id: String = r.get(0).map_err(db)?;
        let digest: String = r.get(1).map_err(db)?;
        let grant: String = r.get(2).map_err(db)?;
        let grant_revision: i64 = r.get(3).map_err(db)?;
        let state: String = r.get(4).map_err(db)?;
        let body = decode(&r.get::<_, String>(5).map_err(db)?)?;
        let seq: i64 = r.get(6).map_err(db)?;
        let terminal: Option<i64> = r.get(7).map_err(db)?;
        let command = &body["command"];
        if body["request_id"] != id
            || body["grant_id"] != grant
            || command["grant_id"] != grant
            || command["grant_revision"].as_str() != Some(grant_revision.to_string().as_str())
            || command["request_id"] != id
            || body["state"] != state
            || canonical::digest("command/1", command)? != digest
            || body["command_digest"] != digest
            || body["audit_seq"].as_str() != Some(seq.to_string().as_str())
            || body["terminal_audit_seq"]
                != terminal
                    .map(|v| Value::from(v.to_string()))
                    .unwrap_or(Value::Null)
        {
            return Err(fail());
        }
        let h: String = conn
            .query_row(
                "SELECT body FROM grant_history WHERE grant_id=?1 AND revision=?2",
                params![grant, grant_revision],
                |r| r.get(0),
            )
            .map_err(db)?;
        let h = decode(&h)?;
        if h["state"] != "ACTIVE"
            || h["scope"]["context"] != command["context"]
            || h["connection_generation"] != command["connection_generation"]
            || command["format"] != FORMAT
        {
            return Err(fail());
        }
        let latest: i64 = conn
            .query_row(
                "SELECT max(revision) FROM grant_history WHERE grant_id=?1 AND audit_seq<?2",
                params![grant, seq],
                |r| r.get(0),
            )
            .map_err(db)?;
        if latest != grant_revision {
            return Err(fail());
        }
        let members = command["members"].as_array().ok_or_else(fail)?;
        if members.is_empty() || members.len() > 32 {
            return Err(fail());
        }
        for (audit_seq, op) in [
            (Some(seq), "INGEST_INTENT"),
            (
                terminal,
                if state == "COMMITTED" {
                    "INGEST_COMMIT"
                } else {
                    "INGEST_TERMINAL"
                },
            ),
        ] {
            if let Some(a) = audit_seq {
                let (operation, scope): (String, String) = conn
                    .query_row(
                        "SELECT operation,scope FROM access_event WHERE seq=?1",
                        [a],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .map_err(db)?;
                if operation != op || scope != id || !claimed.insert(a) {
                    return Err(fail());
                }
            }
        }
        if (state == "PENDING") != terminal.is_none() {
            return Err(fail());
        }
        let receipt: Option<String> = conn
            .query_row(
                "SELECT body FROM batch_receipt WHERE request_id=?1",
                [&id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        let event_count: i64 = conn
            .query_row(
                "SELECT count(*) FROM ingest_event WHERE batch_id=?1",
                [&id],
                |r| r.get(0),
            )
            .map_err(db)?;
        if state != "COMMITTED" {
            if receipt.is_some() || event_count != 0 {
                return Err(fail());
            }
            continue;
        }
        let receipt = decode(&receipt.ok_or_else(fail)?)?;
        if receipt["state"] != "COMMITTED"
            || receipt["request_id"] != id
            || receipt["command_digest"] != digest
            || receipt["audit_seq"].as_str() != Some(terminal.unwrap_or(0).to_string().as_str())
            || event_count != members.len() as i64
        {
            return Err(fail());
        }
        let latest: i64 = conn
            .query_row(
                "SELECT max(revision) FROM grant_history WHERE grant_id=?1 AND audit_seq<?2",
                params![grant, terminal],
                |r| r.get(0),
            )
            .map_err(db)?;
        if latest != grant_revision
            || receipt["kind"] != "INGEST_BATCH"
            || receipt["space"] != command["context"]["space"]
            || receipt["principal"] != command["context"]["principal"]
            || receipt["branch_id"] != command["context"]["branch"]
            || receipt["grant_id"] != grant
            || receipt["grant_revision"].as_str() != Some(grant_revision.to_string().as_str())
        {
            return Err(fail());
        }
        let (snapshot, history): (i64, i64) = conn
            .query_row(
                "SELECT snapshot,history_snapshot FROM access_event WHERE seq=?1",
                [terminal],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(db)?;
        if receipt["data_revision"].as_str() != Some(snapshot.to_string().as_str())
            || receipt["history_revision"].as_str() != Some(history.to_string().as_str())
        {
            return Err(fail());
        }
        let mut facts = Vec::new();
        let mut sources = Vec::new();
        let mut raw_bytes = 0;
        for member in members {
            let eid = member["event_id"].as_str().ok_or_else(fail)?;
            let oid = member["observation_id"].as_str().ok_or_else(fail)?;
            let (stored,source,observation):(String,String,String)=conn.query_row("SELECT body,source_id,observation_id FROM ingest_event WHERE event_id=?1 AND batch_id=?2",params![eid,id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(db)?;
            if decode(&stored)? != *member
                || source != eid
                || observation != oid
                || !owned_events.insert(eid.to_owned())
            {
                return Err(fail());
            }
            let (raw, kind, hash): (Vec<u8>, String, String) = conn
                .query_row(
                    "SELECT original,source_kind,content_sha256 FROM source WHERE source_id=?1",
                    [eid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .map_err(db)?;
            if kind != "SYNTHETIC_EVENT"
                || canonical::sha256(&raw) != hash
                || member["payload_sha256"] != hash
                || member["byte_length"].as_str() != Some(raw.len().to_string().as_str())
            {
                return Err(fail());
            }
            let payload = ptds_app::synthetic_events::parse(&raw)?;
            let scope:ptds_app::grants::GrantScope=serde_json::from_value(h["scope"].clone()).map_err(|_|fail())?;
            ptds_app::device_delivery::check_event(&scope,&payload)?;
            if let Some(origin)=&payload.origin {
                if origin.key(&scope.stream_id,"event")?!=eid || origin.key(&scope.stream_id,"observation")?!=oid {
                    return Err(fail());
                }
            }
            let row = &member["row"];
            raw_bytes += raw.len();
            let row_typed: ptds_app::ingest::ObservationData =
                serde_json::from_value(row.clone()).map_err(|_| fail())?;
            let locations: String = conn
                .query_row(
                    "SELECT locations FROM source WHERE source_id=?1",
                    [eid],
                    |r| r.get(0),
                )
                .map_err(db)?;
            if decode(&locations)?
                != json!({"coordinates":[row["location"]],"ids":[row["locator_id"]]})
                || !h["scope"]["metric_ids"]
                    .as_array()
                    .ok_or_else(fail)?
                    .contains(&row["metric_id"])
            {
                return Err(fail());
            }
            let candidate = ptds_app::ingest::Candidate {
                original: ptds_app::source::Original {
                    original_id: eid.into(),
                    media_type: "application/vnd.ptds.synthetic-event+json".into(),
                    sha256: hash.clone(),
                    byte_length: raw.len().to_string(),
                    dimensions: None,
                    availability: "AVAILABLE".into(),
                },
                bytes: raw,
                source_kind: ptds_app::source::SourceKind::SyntheticEvent,
                origin_kind: "GENERATED_EVENT".into(),
                rows: vec![row_typed.clone()],
                base_rows: vec![row_typed.clone()],
                locations: vec![row_typed.location],
                locator_ids: vec![row_typed.locator_id],
                extraction: None,
                edits: vec![],
                csv_bom: None,
            };
            candidate.validate()?;
            if row["metric_id"] != payload.metric_id
                || row["value"] != payload.value
                || row["unit"] != payload.unit
                || row["location"]["event_id"] != eid
                || row["location"]["stream_id"] != h["scope"]["stream_id"]
            {
                return Err(fail());
            }
            let stored:String=conn.query_row("SELECT row_json FROM observation WHERE observation_id=?1 AND revision=1 AND source_id=?2",params![oid,eid],|r|r.get(0)).map_err(db)?;
            if decode(&stored)? != *row {
                return Err(fail());
            }
            facts.push((oid.into(), "1".into()));
            sources.push(eid.into());
        }
        if raw_bytes + canonical::bytes(command)?.len() > 65536 {
            return Err(fail());
        }
        if receipt["events"] != json!(sources)
            || receipt["sources"] != json!(sources)
            || receipt["observations"]
                != json!(
                    facts
                        .iter()
                        .map(|(id, rev)| json!({"observation_id":id,"revision":rev}))
                        .collect::<Vec<_>>()
                )
        {
            return Err(fail());
        }
        committed_ids.insert(id);
        out.push(VerifiedBatch {
            revision: i64::try_from(uint(receipt["data_revision"].as_str().ok_or_else(fail)?)?)
                .map_err(|_| fail())?,
            facts,
            sources,
        });
    }
    for (table, n) in [
        ("ingest_event", owned_events.len()),
        ("batch_receipt", committed_ids.len()),
    ] {
        let count: i64 = conn
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .map_err(db)?;
        if count != n as i64 {
            return Err(fail());
        }
    }
    // No unowned grants are invented by this verifier; grant closure independently
    // claims all grant audit/control rows and confirmations.
    Ok(out)
}
