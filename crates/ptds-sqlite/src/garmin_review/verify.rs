use super::*;

pub(crate) fn proposals(c: &Connection, claimed: &mut BTreeSet<i64>) -> Result<()> {
    if !present(c)? {
        return Ok(());
    }
    if crate::retirement::profile(c)?.nature != "SYNTHETIC" {
        return Err(corrupt());
    }
    // Verify the schema as well as the data. SQLite strips the trailing semicolon.
    let mut schema=c.prepare("SELECT sql FROM sqlite_schema WHERE name IN
        ('garmin_summary_review','garmin_review_grant','garmin_one_decision','garmin_review_append','garmin_review_retain','garmin_review_budget')").map_err(db)?;
    let definitions = schema
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(db)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db)?;
    if definitions.len() != 6 || definitions.iter().any(|d| !DDL.contains(&format!("{d};"))) {
        return Err(corrupt());
    }
    let mut statement = c
        .prepare("SELECT proposal FROM garmin_summary_review ORDER BY audit_seq")
        .map_err(db)?;
    let mut rows = statement.query([]).map_err(db)?;
    while let Some(r) = rows.next().map_err(db)? {
        let id = r.get::<_, String>(0).map_err(db)?;
        opaque(&id)?;
        let p = Proposal::load(c, &id)?;
        let candidate = p.candidate()?;
        let Locator::SyntheticEvent {
            host_receive_utc,
            host_monotonic_ms,
            ..
        } = &candidate.locations[0]
        else {
            return Err(corrupt());
        };
        let valid:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM access_event a JOIN grant_history h ON h.grant_id=?3 AND h.revision=?4
            JOIN batch_intent b ON b.request_id=?5 JOIN ingest_event e ON e.event_id=?6 JOIN source s ON s.source_id=e.source_id
            WHERE a.seq=?1 AND a.operation='GARMIN_PROPOSE' AND a.scope=?2 AND a.decision='RELEASE_INTENT' AND a.class='BUSINESS'
            AND a.actor=json_extract(h.body,'$.scope.context.principal') AND a.branch_snapshot=json_extract(h.body,'$.scope.context.branch')
            AND h.state='ACTIVE' AND json_extract(h.body,'$.scope.adapter')='GARMIN_DAILY_PUSH'
            AND a.session=json_extract(h.body,'$.context.session') AND h.audit_seq<a.seq AND b.terminal_audit_seq<a.seq AND b.state='COMMITTED'
            AND e.batch_id=b.request_id AND s.content_sha256<>?7 AND s.source_kind='SYNTHETIC_EVENT'
            AND CAST(?8 AS INTEGER)>=CAST(json_extract(h.body,'$.started_monotonic_ms') AS INTEGER)
            AND CAST(?8 AS INTEGER)<CAST(json_extract(h.body,'$.deadline_monotonic_ms') AS INTEGER)
            AND date(?9) IS NOT NULL)",
            params![p.sequence,p.id,p.ticket.grant,sql_count(p.ticket.revision)?,p.original,p.event,p.digest,host_monotonic_ms,host_receive_utc],
            |r|r.get(0)).map_err(db)?;
        if !valid || !applicable(c, &p, &p.ticket, p.sequence)? || !claimed.insert(p.sequence) {
            return Err(corrupt());
        }
    }
    let collisions:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM garmin_summary_review p WHERE EXISTS(SELECT 1 FROM receipt r WHERE r.request_id=p.proposal)
        OR EXISTS(SELECT 1 FROM batch_intent i WHERE i.request_id=p.proposal) OR EXISTS(SELECT 1 FROM job j WHERE j.job_id=p.proposal)
        OR EXISTS(SELECT 1 FROM grant_control gc WHERE gc.request_id=p.proposal) OR EXISTS(SELECT 1 FROM confirmation f WHERE f.request_id=p.proposal))",
        [],|r|r.get(0)).map_err(db)?;
    if collisions {
        return Err(corrupt());
    }
    Ok(())
}

pub(crate) fn decision(
    c: &Connection,
    receipt: &Receipt,
    h: &Value,
    id: &str,
    digest: &str,
    space: &str,
    principal: &str,
) -> Result<(i64, i64)> {
    let q = &h["payload"];
    let op = h["operation"].as_str().ok_or_else(corrupt)?;
    let accept = op == "GARMIN_ACCEPT";
    let proposal = Proposal::load(c, q["proposal"].as_str().ok_or_else(corrupt)?)?;
    let candidate = proposal.candidate()?;
    let row = &candidate.rows[0];
    let payload = parse(&proposal.raw)?;
    let origin = payload.origin.as_ref().ok_or_else(corrupt)?;
    let seq = receipt.audit_seq.parse::<i64>().map_err(|_| corrupt())?;
    let version = receipt
        .data_revision
        .parse::<i64>()
        .map_err(|_| corrupt())?;
    let prev = q["expected_revision"]
        .as_str()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v > 0)
        .ok_or_else(corrupt)?;
    let (source, previous): (String, String) = c
        .query_row(
            "SELECT source_id,row_json FROM observation
        WHERE observation_id=?1 AND revision=?2 AND status='ACTIVE'",
            params![proposal.observation, prev],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db)?;
    let old = decode(&previous)?;
    let ctx = &h["context"];
    let expected = canonical::digest(
        "command/1",
        &json!({"operation":op,"payload":q,"request":id,"space":space,"principal":principal,"branch":receipt.branch_id}),
    )?;
    let ticket = read_ticket(&q["ticket"])?;
    if receipt.request_id != id
        || receipt.space != space
        || receipt.principal != principal
        || receipt.status != "COMMITTED"
        || ctx["space"] != space
        || ctx["principal"] != principal
        || ctx["branch"] != receipt.branch_id
        || h["request"] != id
        || digest != expected
        || h["payload_digest"] != digest
        || receipt.command_digest != digest
        || q["original"] != proposal.original
        || q["digest"] != proposal.digest
        || q["observation_id"] != proposal.observation
        || q["device"] != origin.device
        || q["saved"]
            != json!({"day":old["observed_date"],"offset":old["utc_offset"],"steps":old["canonical_value"]})
        || q["incoming"]
            != json!({"day":row.observed_date,"offset":row.utc_offset,"steps":row.canonical_value})
        || proposal.sequence >= seq
        || !applicable(c, &proposal, &ticket, seq)?
    {
        return Err(corrupt());
    }
    let verified:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM access_event WHERE seq=?1 AND actor=?2 AND session=?3
        AND operation=?4 AND scope=?5 AND branch_snapshot=?6 AND epoch=?7 AND snapshot=?8 AND history_snapshot=?9
        AND decision='RELEASE_INTENT' AND class='BUSINESS')",params![seq,principal,ctx["session"].as_str(),op,proposal.original,
        receipt.branch_id,ctx["epoch"].as_str(),version,receipt.history_revision],|r|r.get(0)).map_err(db)?;
    if !verified {
        return Err(corrupt());
    }
    // Count earlier accepted decisions, independently of the revision named in the prompt.
    let before:i64=c.query_row("SELECT count(*) FROM confirmation f JOIN receipt r USING(request_id)
        WHERE json_extract(f.body,'$.operation')='GARMIN_ACCEPT' AND json_extract(f.body,'$.payload.observation_id')=?1
        AND CAST(json_extract(r.body,'$.audit_seq') AS INTEGER)<?2",params![proposal.observation,seq],|r|r.get(0)).map_err(db)?;
    if prev != before + 1 {
        return Err(corrupt());
    }
    if accept {
        let references = vec![ObservationRef {
            observation_id: proposal.observation.clone(),
            revision: (prev + 1).to_string(),
        }];
        let matches:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM observation o JOIN source s ON s.source_id=o.source_id
            WHERE o.observation_id=?1 AND o.revision=?2 AND o.source_id=?3 AND o.previous_revision=?4 AND o.status='ACTIVE'
            AND s.source_kind='SYNTHETIC_EVENT' AND s.original=?5 AND s.replaces_source=?6 AND s.locations=?7 AND o.row_json=?8)",
            params![proposal.observation,prev+1,proposal.id,prev,proposal.raw,source,
                text(&json!({"coordinates":candidate.locations,"ids":candidate.locator_ids}))?,text(&canonical::value(row)?)?],|r|r.get(0)).map_err(db)?;
        if !matches || receipt.observations != references || receipt.source_id != proposal.id {
            return Err(corrupt());
        }
    } else if !receipt.observations.is_empty() || receipt.source_id != source {
        return Err(corrupt());
    }
    Ok((seq, version))
}
