use crate::*;
use ptds_app::{
    access::Action,
    grants::{GrantScope, PreparedGrant, grant_error, uint},
    ports::Clock,
};
use ptds_core::grant::{Control, Progress};
use rusqlite::OptionalExtension;
use serde_json::{Value, json};
use std::collections::BTreeSet;

// Scope IDs/labels/metrics are bounded; enforce the per-record reserve premise.
fn bounded_record(v: &Value) -> Result<String> {
    let body = text(v)?;
    if body.len() > 4096 {
        return Err(Error::new("GRANT_RECORD_LIMIT"));
    }
    Ok(body)
}

pub(crate) struct LiveGrant {
    pub id: String,
    pub scope: GrantScope,
    pub progress: Progress,
    pub blocked: bool,
    pub last_receive: Option<(u64, u64)>,
}
pub(crate) fn request_unused(conn: &Connection, id: &str) -> Result<()> {
    opaque(id)?;
    if crate::garmin_review::reserved(conn,id)? || conn.prepare("SELECT 1 FROM receipt WHERE request_id=?1 UNION ALL SELECT 1 FROM confirmation WHERE request_id=?1 UNION ALL SELECT 1 FROM job WHERE job_id=?1 UNION ALL SELECT 1 FROM grant_control WHERE request_id=?1 UNION ALL SELECT 1 FROM batch_intent WHERE request_id=?1").map_err(db)?.exists([id]).map_err(db)? {
        return Err(Error::new("REQUEST_CONFLICT"));
    }
    Ok(())
}
// One logical request owner; confirmation and batch_receipt are owned children.
pub(crate) fn verify_request_namespace(conn: &Connection) -> Result<()> {
    let duplicate=conn.prepare("SELECT id FROM (SELECT request_id id FROM receipt UNION ALL SELECT job_id FROM job UNION ALL SELECT request_id FROM grant_control UNION ALL SELECT request_id FROM batch_intent) GROUP BY id HAVING count(*)>1 LIMIT 1").map_err(db)?.exists([]).map_err(db)?;
    if duplicate {
        return Err(Error::new("REQUEST_NAMESPACE_CORRUPT"));
    }
    Ok(())
}
pub(crate) fn record(
    conn: &Connection,
    mut body: Value,
    context: &Context,
    operation: &str,
    request: Option<&str>,
    utc: &str,
    class: &str,
) -> Result<Value> {
    conn.execute("UPDATE space SET history_dirty=1", [])
        .map_err(db)?;
    let grant = body["grant_id"]
        .as_str()
        .ok_or_else(|| Error::new("GRANT_SCOPE_INVALID"))?
        .to_owned();
    let seq = audit(
        conn,
        context,
        operation,
        &grant,
        class,
        "LOCAL_CONTROL",
        utc,
    )?;
    body["operation"] = operation.into();
    body["context"] = canonical::value(context)?;
    body["request_id"] = request.map(Value::from).unwrap_or(Value::Null);
    body["audit_seq"] = seq.to_string().into();
    body["recorded_at"] = utc.into();
    body["history_revision"] = (history_revision(conn)? + 1).to_string().into();
    conn.execute(
        "INSERT INTO grant_history VALUES(?1,?2,?3,?4,?5,?6)",
        params![
            grant,
            body["revision"].as_str(),
            body["state"].as_str(),
            bounded_record(&body)?,
            request,
            seq
        ],
    )
    .map_err(db)?;
    Ok(body)
}
pub(crate) fn progress_body(id: &str, scope: &GrantScope, progress: &Progress) -> Result<Value> {
    let (events, bytes) = progress.used();
    Ok(
        json!({"grant_id":id,"revision":progress.revision().to_string(),"state":progress.state().label(),"scope":canonical::value(scope)?,"used_events":events.to_string(),"used_raw_bytes":bytes.to_string(),"connection_generation":progress.connection_generation().to_string(),"started_monotonic_ms":progress.started_ms().to_string(),"deadline_monotonic_ms":progress.deadline_ms().to_string(),"clock_basis":"SESSION_HOST_MONOTONIC"}),
    )
}
fn control_receipt(
    conn: &Connection,
    c: &Context,
    action: &Value,
    digest: &str,
    history: &Value,
    utc: &str,
) -> Result<Value> {
    let request = action["request"]
        .as_str()
        .ok_or_else(|| Error::new("INVALID_REQUEST"))?;
    let receipt = json!({"request_id":request,"kind":"GRANT_CONTROL","state":"COMMITTED","space":c.space,"principal":c.principal,"branch_id":c.branch,"command_digest":digest,"grant_id":history["grant_id"],"grant_revision":history["revision"],"grant_state":history["state"],"audit_seq":history["audit_seq"],"history_revision":history["history_revision"]});
    conn.execute(
        "INSERT INTO confirmation VALUES(?1,?2,?3)",
        params![request, bounded_record(action)?, utc],
    )
    .map_err(db)?;
    conn.execute(
        "INSERT INTO grant_control VALUES(?1,?2,?3,?4,?5)",
        params![
            request,
            digest,
            bounded_record(&receipt)?,
            history["grant_id"].as_str(),
            history["revision"].as_str()
        ],
    )
    .map_err(db)?;
    Ok(receipt)
}
impl Store {
    fn grant_retry(
        &mut self,
        session: &Session,
        request: &str,
        digest: &str,
        utc: &str,
    ) -> Result<Option<Value>> {
        let old: Option<String> = self
            .conn
            .query_row(
                "SELECT digest FROM grant_control WHERE request_id=?1",
                [request],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        if let Some(old) = old {
            if old != digest {
                return Err(Error::new("REQUEST_CONFLICT"));
            }
            return self
                .request_status(session, request, utc)
                .map(|v| Some(v["receipt"].clone()));
        }
        Ok(None)
    }
    pub fn start_grant(
        &mut self,
        session: &Session,
        prepared: &mut PreparedGrant,
        clock: &dyn Clock,
    ) -> Result<Value> {
        if crate::retirement::profile(&self.conn)?.nature == "REAL" {
            return Err(Error::new("SOURCE_NOT_ADMITTED"));
        }

        let c = self.context(session)?;
        if let Some(r) =
            self.grant_retry(session, prepared.request(), prepared.digest(), &clock.utc())?
        {
            return Ok(r);
        }
        prepared.scope().validate(session)?;
        if !(prepared.scope().adapter == ptds_app::synthetic_events::ADAPTER
            && prepared.scope().format == ptds_app::synthetic_events::FORMAT)
            && !ptds_app::device_delivery::check_scope(&prepared.scope().adapter,&prepared.scope().format,&prepared.scope().metric_ids)
        {
            return Err(Error::new("GRANT_SCOPE_INVALID"));
        }
        self.refresh_grant(session, clock)?;
        if self
            .live_grant
            .as_ref()
            .is_some_and(|g| !g.progress.state().terminal() || g.blocked)
        {
            return Err(Error::new("GRANT_ALREADY_ACTIVE"));
        }
        request_unused(&self.conn, prepared.request())?;
        let scope = prepared.scope().clone();
        let request = prepared.request().to_owned();
        let digest = prepared.digest().to_owned();
        let confirmation = prepared.history();
        let progress =
            Progress::start(scope.limits()?, &c.generation, clock.millis()).map_err(grant_error)?;
        let body = progress_body(&request, &scope, &progress)?;
        let utc = clock.utc();
        let receipt = self.transact(|tx| {
            check_context(tx, session, &c.space, &c.principal)?;
            business(tx)?;
            request_unused(tx, &request)?;
            prepared.consume(session, clock)?;
            let history = record(
                tx,
                body,
                &c,
                "GRANT_START",
                Some(&request),
                &utc,
                "BUSINESS",
            )?;
            control_receipt(tx, &c, &confirmation, &digest, &history, &utc)
        })?;
        self.live_grant = Some(LiveGrant {
            id: request,
            scope,
            progress,
            blocked: false,
            last_receive: None,
        });
        Ok(receipt)
    }
    pub fn control_grant(
        &mut self,
        session: &Session,
        action: &mut Action,
        clock: &dyn Clock,
    ) -> Result<Value> {
        let c = self.context(session)?;
        let request = action.request().to_owned();
        let digest = action.digest().to_owned();
        let utc = clock.utc();
        if let Some(r) = self.grant_retry(session, &request, &digest, &utc)? {
            return Ok(r);
        }
        let op = action.operation().to_owned();
        let control = match op.as_str() {
            "GRANT_PAUSE" => Control::Pause,
            "GRANT_RESUME" => Control::Resume,
            "GRANT_REVOKE" => Control::Revoke,
            "GRANT_DISCONNECT" => Control::Disconnect,
            _ => return Err(Error::new("NOT_SUPPORTED")),
        };
        let payload = action.payload();
        if payload.as_object().is_none_or(|o| o.len() != 2) {
            return Err(Error::new("INVALID_INPUT"));
        }
        let id = payload["grant_id"]
            .as_str()
            .ok_or_else(|| Error::new("INVALID_INPUT"))?;
        let expected = uint(
            payload["expected_revision"]
                .as_str()
                .ok_or_else(|| Error::new("VERSION_CONFLICT"))?,
        )?;
        request_unused(&self.conn, &request)?;
        self.refresh_grant(session, clock)?;
        let live = self
            .live_grant
            .as_mut()
            .ok_or_else(|| Error::new("GRANT_NOT_ACTIVE"))?;
        if live.id != id || live.scope.context != c || live.progress.revision() != expected {
            return Err(Error::new("GRANT_BINDING_MISMATCH"));
        }
        if live.blocked {
            return Err(Error::new("UNKNOWN"));
        }
        let next = live
            .progress
            .control(control, &c.generation, clock.millis())
            .map_err(grant_error)?;
        action.consume(session, clock)?;
        // Admission is blocked BEFORE the transaction; audit/storage failure cannot resume it.
        live.blocked = true;
        let body = progress_body(&live.id, &live.scope, &next)?;
        let history = action.history();
        let outcome = self.transact_reserved(|tx| {
            check_context(tx, session, &c.space, &c.principal)?;
            request_unused(tx, &request)?;
            let row = record(tx, body, &c, &op, Some(&request), &utc, "MAINTENANCE")?;
            control_receipt(tx, &c, &history, &digest, &row, &utc)
        });
        match outcome {
            Ok(receipt) => {
                let live = self
                    .live_grant
                    .as_mut()
                    .ok_or_else(|| Error::new("UNKNOWN"))?;
                live.progress = next;
                live.blocked = false;
                Ok(receipt)
            }
            Err(e) => {
                self.uncertain_controls.insert(request);
                self.poisoned = true;
                Err(e)
            }
        }
    }
    pub(crate) fn refresh_grant(&mut self, session: &Session, clock: &dyn Clock) -> Result<()> {
        let c = self.context(session)?;
        let Some(live) = self.live_grant.as_mut() else {
            return Ok(());
        };
        if live.scope.context != c {
            return Err(Error::new("GRANT_BINDING_MISMATCH"));
        }
        if live.blocked {
            return Err(Error::new("UNKNOWN"));
        }
        let next = match live.progress.refresh(&c.generation, clock.millis()) {
            Ok(p) => p,
            Err(e) => {
                live.blocked = true;
                return Err(grant_error(e));
            }
        };
        if next.state() != live.progress.state() {
            live.blocked = true;
            let body = progress_body(&live.id, &live.scope, &next)?;
            let utc = clock.utc();
            self.transact_reserved(|tx| {
                record(tx, body, &c, "GRANT_EXPIRE", None, &utc, "MAINTENANCE")
            })?;
            let live = self
                .live_grant
                .as_mut()
                .ok_or_else(|| Error::new("UNKNOWN"))?;
            live.progress = next;
            live.blocked = false;
        } else {
            live.progress = next;
        }
        Ok(())
    }
    pub fn grant_status(
        &mut self,
        session: &Session,
        id: &str,
        clock: &dyn Clock,
    ) -> Result<Value> {
        opaque(id)?;
        self.refresh_grant(session, clock)?;
        self.audited_control(session,"GRANT_STATUS",id,&clock.utc(),|conn|{
            let body:Option<String>=conn.query_row("SELECT body FROM grant_history WHERE grant_id=?1 ORDER BY revision DESC LIMIT 1",[id],|r|r.get(0)).optional().map_err(db)?;
            let mut history=body.map(|b|decode(&b)).transpose()?.ok_or_else(||Error::new("REFERENCE_UNKNOWN"))?;
            history["current_consumption"]=consumption(conn,id)?;Ok(history)
        })
    }
}

/// Close/recovery records a terminal history; it never reconstructs live authority.
pub(crate) fn interrupt_historical(conn: &Connection, operation: &str) -> Result<()> {
    let context = conn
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
    let mut q=conn.prepare("SELECT h.body FROM grant_history h WHERE h.revision=(SELECT max(revision) FROM grant_history WHERE grant_id=h.grant_id) AND state IN ('ACTIVE','PAUSED')").map_err(db)?;
    let bodies = q
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(db)?
        .map(|r| r.map_err(db))
        .collect::<Result<Vec<_>>>()?;
    for body in bodies {
        let mut body = decode(&body)?;
        body["revision"] = (uint(
            body["revision"]
                .as_str()
                .ok_or_else(|| Error::new("STORAGE_CORRUPT"))?,
        )?
        .checked_add(1)
        .ok_or_else(|| Error::new("OVERFLOW"))?)
        .to_string()
        .into();
        body["state"] = "INTERRUPTED".into();
        let used = consumption(
            conn,
            body["grant_id"]
                .as_str()
                .ok_or_else(|| Error::new("STORAGE_CORRUPT"))?,
        )?;
        body["used_events"] = used["events"].clone();
        body["used_raw_bytes"] = used["raw_bytes"].clone();
        record(
            conn,
            body,
            &context,
            operation,
            None,
            &ptds_app::time_profile::utc_now(),
            "MAINTENANCE",
        )?;
    }
    Ok(())
}

pub(crate) fn verify(
    conn: &Connection,
    used: &mut BTreeSet<String>,
    claimed: &mut BTreeSet<i64>,
) -> Result<()> {
    let fail = || Error::new("GRANT_CLOSURE_ERROR");
    let mut q=conn.prepare("SELECT grant_id,revision,state,body,control_request,audit_seq FROM grant_history ORDER BY grant_id,revision").map_err(db)?;
    let mut rows = q.query([]).map_err(db)?;
    let mut previous = std::collections::BTreeMap::<String, Value>::new();
    let mut controls = BTreeSet::new();
    while let Some(r) = rows.next().map_err(db)? {
        let id: String = r.get(0).map_err(db)?;
        let revision: i64 = r.get(1).map_err(db)?;
        let state: String = r.get(2).map_err(db)?;
        let body = decode(&r.get::<_, String>(3).map_err(db)?)?;
        let request: Option<String> = r.get(4).map_err(db)?;
        let seq: i64 = r.get(5).map_err(db)?;
        let scope: GrantScope =
            serde_json::from_value(body["scope"].clone()).map_err(|_| fail())?;
        scope.validate_shape()?;
        let start = uint(body["started_monotonic_ms"].as_str().ok_or_else(fail)?)?;
        let deadline = uint(body["deadline_monotonic_ms"].as_str().ok_or_else(fail)?)?;
        if body["clock_basis"] != "SESSION_HOST_MONOTONIC"
            || start.checked_add(scope.limits()?.duration_ms) != Some(deadline)
        {
            return Err(fail());
        }
        if body["grant_id"] != id
            || body["revision"].as_str() != Some(revision.to_string().as_str())
            || body["state"] != state
            || body["audit_seq"].as_str() != Some(seq.to_string().as_str())
            || body["request_id"] != request.clone().map(Value::from).unwrap_or(Value::Null)
        {
            return Err(fail());
        }
        if let Some(old) = previous.get(&id) {
            if uint(old["revision"].as_str().ok_or_else(fail)?)? + 1 != revision as u64
                || old["scope"] != body["scope"]
                || old["started_monotonic_ms"] != body["started_monotonic_ms"]
                || old["deadline_monotonic_ms"] != body["deadline_monotonic_ms"]
                || ["REVOKED", "EXPIRED", "INTERRUPTED"]
                    .contains(&old["state"].as_str().ok_or_else(fail)?)
            {
                return Err(fail());
            }
        } else if revision != 1
            || state != "ACTIVE"
            || body["operation"] != "GRANT_START"
            || request.as_deref() != Some(&id)
        {
            return Err(fail());
        }
        if let Some(old) = previous.get(&id) {
            let op = body["operation"].as_str().ok_or_else(fail)?;
            let valid = match op {
                "GRANT_PAUSE" => old["state"] == "ACTIVE" && state == "PAUSED",
                "GRANT_DISCONNECT" => state == "PAUSED",
                "GRANT_RESUME" => old["state"] == "PAUSED" && state == "ACTIVE",
                "GRANT_REVOKE" => state == "REVOKED",
                "GRANT_EXPIRE" => state == "EXPIRED",
                "GRANT_CLOSE" | "GRANT_RESTART" | "GRANT_RESTORE" => state == "INTERRUPTED",
                _ => false,
            };
            if !valid
                || uint(body["connection_generation"].as_str().ok_or_else(fail)?)?
                    != uint(old["connection_generation"].as_str().ok_or_else(fail)?)?
                        + u64::from(op == "GRANT_DISCONNECT")
                || uint(old["audit_seq"].as_str().ok_or_else(fail)?)? >= seq as u64
            {
                return Err(fail());
            }
        }
        let (events,bytes):(i64,i64)=conn.query_row("SELECT count(*),coalesce(sum(cast(json_extract(e.body,'$.byte_length') AS INTEGER)),0) FROM ingest_event e JOIN batch_intent b ON b.request_id=e.batch_id WHERE b.grant_id=?1 AND b.terminal_audit_seq<=?2",params![id,seq],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
        let (extra,extra_bytes)=crate::garmin_review::extra_usage(conn,&id,seq)?;
        let (events,bytes)=(events+extra,bytes+extra_bytes);
        if body["used_events"].as_str() != Some(events.to_string().as_str())
            || body["used_raw_bytes"].as_str() != Some(bytes.to_string().as_str())
            || events as u64 > scope.limits()?.events
            || bytes as u64 > scope.limits()?.raw_bytes
        {
            return Err(fail());
        }
        let event: (String, String, String, String) = conn
            .query_row(
                "SELECT operation,scope,actor,session FROM access_event WHERE seq=?1",
                [seq],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(db)?;
        if event.0 != body["operation"]
            || event.1 != id
            || event.2 != body["context"]["principal"]
            || event.3 != body["context"]["session"]
            || !claimed.insert(seq)
        {
            return Err(fail());
        }
        if let Some(ref request) = request {
            let (digest,receipt):(String,String)=conn.query_row("SELECT digest,body FROM grant_control WHERE request_id=?1 AND grant_id=?2 AND revision=?3",params![request,id,revision],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
            let confirmation: String = conn
                .query_row(
                    "SELECT body FROM confirmation WHERE request_id=?1",
                    [&request],
                    |r| r.get(0),
                )
                .map_err(db)?;
            let c = decode(&confirmation)?;
            let receipt = decode(&receipt)?;
            let expected = canonical::digest(
                "command/1",
                &json!({"operation":c["operation"],"payload":c["payload"],"request":request,"space":c["context"]["space"],"principal":c["context"]["principal"],"branch":c["context"]["branch"]}),
            )?;
            if expected != digest
                || c["operation"] != body["operation"]
                || c["context"] != body["context"]
                || receipt["request_id"] != *request
                || receipt["state"] != "COMMITTED"
                || receipt["audit_seq"].as_str() != Some(seq.to_string().as_str())
                || receipt["grant_revision"].as_str() != Some(revision.to_string().as_str())
                || receipt["grant_id"] != id
                || receipt["command_digest"] != digest
                || (revision == 1 && c["payload"] != body["scope"])
            {
                return Err(fail());
            }
            if body["context"] != body["scope"]["context"]
                || receipt["kind"] != "GRANT_CONTROL"
                || receipt["space"] != scope.context.space
                || receipt["principal"] != scope.context.principal
                || receipt["branch_id"] != scope.context.branch
                || receipt["grant_state"] != state
                || receipt["history_revision"] != body["history_revision"]
                || c["payload_digest"] != digest
                || (revision > 1
                    && c["payload"]
                        != json!({"grant_id":id,"expected_revision":(revision-1).to_string()}))
            {
                return Err(fail());
            }
            if !used.insert(request.clone()) || !controls.insert(request.clone()) {
                return Err(fail());
            }
        }
        if request.is_none()
            && ![
                "GRANT_EXPIRE",
                "GRANT_CLOSE",
                "GRANT_RESTART",
                "GRANT_RESTORE",
            ]
            .contains(&body["operation"].as_str().ok_or_else(fail)?)
        {
            return Err(fail());
        }
        previous.insert(id, body);
    }
    let count: i64 = conn
        .query_row("SELECT count(*) FROM grant_control", [], |r| r.get(0))
        .map_err(db)?;
    if count != controls.len() as i64 {
        return Err(fail());
    }
    Ok(())
}

fn consumption(conn: &Connection, id: &str) -> Result<Value> {
    let (events,bytes):(i64,i64)=conn.query_row("SELECT count(*),coalesce(sum(cast(json_extract(e.body,'$.byte_length') AS INTEGER)),0) FROM ingest_event e JOIN batch_intent b ON b.request_id=e.batch_id WHERE b.grant_id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
    let (extra,extra_bytes)=crate::garmin_review::extra_usage(conn,id,i64::MAX)?;
    Ok(json!({"events":(events+extra).to_string(),"raw_bytes":(bytes+extra_bytes).to_string(),"basis":if extra==0{"COMMITTED_EVENTS"}else{"COMMITTED_AND_RETAINED_INPUTS"}}))
}
