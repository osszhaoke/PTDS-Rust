//! Original-request lookup, interruption and durable history verification.
use super::*;

pub(super) fn finish_job(c: &Connection, id: &str, state: &str, utc: &str) -> Result<()> {
    let Some((kind, old, _)) = job(c, id)? else {
        return Err(Error::new("REQUEST_UNKNOWN"));
    };
    if !["PROVIDER_SYNC", "PROVIDER_TOKEN"].contains(&kind.as_str()) {
        return Err(Error::new("REQUEST_CONFLICT"));
    }
    if old != "PENDING" {
        return Err(Error::new("REQUEST_TERMINAL"));
    }
    let ctx: Context = serde_json::from_value(
        body(c, "SELECT context FROM job WHERE job_id=?1", id)?
            .ok_or_else(|| Error::new("STORAGE_CORRUPT"))?,
    )
    .map_err(|_| Error::new("STORAGE_CORRUPT"))?;
    c.execute("UPDATE space SET history_dirty=1", [])
        .map_err(db)?;
    let seq = audit(
        c,
        &ctx,
        "PROVIDER_TERMINAL",
        id,
        "MAINTENANCE",
        "LOCAL_CONTROL",
        utc,
    )?;
    c.execute("UPDATE job SET state=?2,payload=json_set(payload,'$.terminal_audit_seq',cast(?3 AS TEXT)) WHERE job_id=?1",params![id,state,seq]).map_err(db)?;
    Ok(())
}
pub(super) fn interrupt_jobs(c: &Connection, permission: Option<&str>, state: &str, utc: &str) -> Result<()> {
    let mut q=c.prepare("SELECT job_id,kind FROM job WHERE kind IN ('PROVIDER_SYNC','PROVIDER_TOKEN') AND state='PENDING' AND (?1 IS NULL OR json_extract(payload,'$.plan.permission_id')=?1)").map_err(db)?;
    let ids = q
        .query_map([permission], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(db)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(db)?;
    for (id, kind) in ids {
        finish_job(
            c,
            &id,
            if kind == "PROVIDER_TOKEN" {
                "DELIVERY_UNKNOWN"
            } else {
                state
            },
            utc,
        )?;
    }
    Ok(())
}
pub(crate) fn interrupt(c: &Connection) -> Result<()> {
    let mut checks=c.prepare("SELECT job_id,context,payload FROM job WHERE kind='PROVIDER_CHECK' AND state='PENDING' AND json_extract(payload,'$.state')='HEALTH7_CHECK/1'").map_err(db)?;
    let pending=checks.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).map_err(db)?.collect::<std::result::Result<Vec<_>,_>>().map_err(db)?;drop(checks);
    for (id,context,payload) in pending {
        let ctx:Context=serde_json::from_str(&context).map_err(|_|Error::new("HEALTH7_HISTORY"))?;
        let mut payload=decode(&payload)?;
        let seq=audit(c,&ctx,"PROVIDER_TERMINAL",&id,"MAINTENANCE","LOCAL_CONTROL","UNKNOWN")?;
        payload["terminal_audit_seq"]=json!(seq.to_string());
        c.execute("UPDATE job SET state='CANCELLED',payload=?2 WHERE job_id=?1",params![id,text(&payload)?]).map_err(db)?;
    }
    interrupt_jobs(c, None, "INTERRUPTED", "UNKNOWN")?;
    let mut q=c.prepare("SELECT p.body FROM provider_permission p WHERE revision=(SELECT max(revision) FROM provider_permission x WHERE x.permission_id=p.permission_id) AND state IN ('ACTIVE','PAUSED')").map_err(db)?;
    let rows = q
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(db)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(db)?;
    for raw in rows {
        let b = decode(&raw)?;
        let scope: PermissionScope = serde_json::from_value(b["scope"].clone())
            .map_err(|_| Error::new("PROVIDER_HISTORY"))?;
        permission_record(
            c,
            &scope.context,
            b["permission_id"]
                .as_str()
                .ok_or_else(|| Error::new("PROVIDER_HISTORY"))?,
            u(&b, "revision")? + 1,
            "INTERRUPTED",
            &scope,
            None,
            (u(&b, "started_ms")?, u(&b, "deadline_ms")?),
            "PROVIDER_PERMISSION",
            "UNKNOWN",
        )?;
    }
    Ok(())
}

pub(crate) fn status(c: &Connection, id: &str, requester: &Context) -> Result<Option<Value>> {
    let Some((kind, state, p)) = job(c, id)? else {
        return Ok(None);
    };
    if !kind.starts_with("PROVIDER_") {
        return Ok(None);
    }
    let context = body(c, "SELECT context FROM job WHERE job_id=?1", id)?
        .ok_or_else(|| Error::new("STORAGE_CORRUPT"))?;
    if context["space"] != requester.space || context["principal"] != requester.principal {
        return Err(Error::new("BINDING_MISMATCH"));
    }
    let receipt = body(
        c,
        "SELECT body FROM provider_receipt WHERE request_id=?1",
        id,
    )?;
    if kind == "PROVIDER_SYNC" && (state == "COMMITTED") != receipt.is_some() {
        return Err(Error::new("PROVIDER_HISTORY"));
    }
    let mut result = json!({"request_id":id,"kind":kind,"state":if kind=="PROVIDER_CONTROL"&&state=="PUBLISHED"{"COMMITTED"}else{&state},"durability":"PERSISTED","operation":p["operation"],"permission_id":p["permission_id"],"revision":p["revision"],"connection_id":p["connection_id"],"connection_generation":p["connection_generation"],"receipt":receipt});
    let event = match (kind.as_str(), state.as_str()) {
        ("PROVIDER_TOKEN", "PUBLISHED") => Some("PROVIDER_TERMINAL"),
        ("PROVIDER_SYNC", "COMMITTED") => Some("PROVIDER_COMMIT"),
        _ => None,
    };
    if let Some(operation) = event {
        let recorded_at: Option<String> = c.query_row(
            "SELECT recorded_at FROM access_event WHERE seq=?1 AND scope=?2 AND operation=?3",
            params![p["terminal_audit_seq"].as_str(), id, operation], |row| row.get(0),
        ).optional().map_err(db)?;
        result["outcome_at"] = json!(recorded_at);
    }
    if let Some(diagnostic) = p.get("health7_fetch_failure") {
        verify_health7_failure(&kind, &state, &p)?;
        result["diagnostic"] = diagnostic.clone();
    }
    if p["state"]=="HEALTH7_CHECK/1" {
        result["provider"]=json!("OURA");result["health7_binding"]=p["health7_binding"].clone();
        result["diagnostic"]=p["diagnostic"].clone();result["window"]=p["plan"]["window"].clone();
        result["connection_id"]=p["plan"]["connection_id"].clone();result["connection_generation"]=p["plan"]["connection_generation"].clone();
    }
    if let Some(control)=p.get("health7") {
        result["operation"]=control["operation"].clone();
        result["health7"]=json!({"control_revision":control["control_revision"],"grant_digest":control["grant_digest"],"previous_request":control["previous_request"]});
    }
    if kind == "PROVIDER_TOKEN" {
        if !p["local_end_audit_seq"].is_null() {
            result["local_handling"]=json!("ENDED");
            result["local_end_audit_seq"]=p["local_end_audit_seq"].clone();
        }
        if !p["disconnected_audit_seq"].is_null() {
            result["connection_state"] = json!("DISCONNECTED");
            result["disconnected_audit_seq"] = p["disconnected_audit_seq"].clone();
        }
        // Historical outcome remains readable after restore. Its originating
        // authority is evidence, not a grant to the current restored branch.
        result["scope_evidence"] = p["scope_evidence"].clone();
        if let Some(scope)=p.get("whoop_standing_scope"){result["whoop_standing_scope"]=scope.clone();}
        if let Some(profile) = p.get("oauth_profile") {
            result["oauth_profile"] = profile.clone();
            result["oauth_diagnostic"] = p["oauth_diagnostic"].clone();
        }
        result["provider"] = json!(
            c.query_row(
                "SELECT provider FROM connect_connection WHERE token_request=?1",
                [id],
                |r| r.get::<_, String>(0)
            )
            .optional()
            .map_err(db)?
            .unwrap_or_else(|| "OURA".into())
        );
        result["authorization_context"] = json!({"space":context["space"],
            "principal":context["principal"],"branch":context["branch"],"epoch":context["epoch"]});
    }
    Ok(Some(result))
}

pub(crate) struct Verified {
    pub revision: i64,
    pub facts: Vec<(String, String)>,
    pub sources: Vec<String>,
}
/// Cross-check every provider record against original bytes and both directions of its owners.
fn verify_health7_failure(kind: &str, state: &str, payload: &Value) -> Result<()> {
    if let Some(raw) = payload.get("health7_fetch_failure") {
        let diagnostic: Health7Diagnostic = serde_json::from_value(raw.clone()).map_err(|_| Error::new("HEALTH7_HISTORY"))?;
        if kind != "PROVIDER_SYNC" || payload["health7_binding"].is_null()
            || !matches!(state, "CANCELLED" | "FAILED")
            || matches!(diagnostic, Health7Diagnostic::Started | Health7Diagnostic::Compatible)
            || (diagnostic == Health7Diagnostic::Cancelled) != (state == "CANCELLED") {
            return Err(Error::new("HEALTH7_HISTORY"));
        }
    }
    Ok(())
}

pub(crate) fn verify(
    c: &Connection,
    used: &mut BTreeSet<String>,
    claimed: &mut BTreeSet<i64>,
) -> Result<Vec<Verified>> {
    let err = || Error::new("PROVIDER_HISTORY");
    for (id,_,_) in health7_controls(c)? {
        if !used.insert(id) {return Err(Error::new("HEALTH7_HISTORY"));}
    }
    standing::verify_controls(c,used)?;
    let mut permissions = BTreeMap::new();
    let mut q=c.prepare("SELECT permission_id,revision,state,body,audit_seq FROM provider_permission ORDER BY permission_id,revision").map_err(db)?;
    let mut r = q.query([]).map_err(db)?;
    while let Some(row) = r.next().map_err(db)? {
        let id: String = row.get(0).map_err(db)?;
        let rev: i64 = row.get(1).map_err(db)?;
        let state: String = row.get(2).map_err(db)?;
        let b = decode(&row.get::<_, String>(3).map_err(db)?)?;
        let seq: i64 = row.get(4).map_err(db)?;
        let scope: PermissionScope =
            serde_json::from_value(b["scope"].clone()).map_err(|_| err())?;
        scope.validate()?;
        if scope.nature != crate::retirement::profile(c)?.nature
            || scope.admission_digest.as_deref()
                != Some(crate::retirement::profile(c)?.digest()?.as_str())
        {
            return Err(err());
        }
        if u(&b, "deadline_ms")?.checked_sub(u(&b, "started_ms")?)
            != Some(ptds_app::grants::uint(&scope.duration_ms)?)
        {
            return Err(err());
        }
        if b["permission_id"] != id
            || u(&b, "revision")? != rev as u64
            || b["state"] != state
            || u(&b, "audit_seq")? != seq as u64
            || rev < 1
        {
            return Err(err());
        }
        if rev == 1 && (scope.nature == "REAL" || crate::retirement::profile(c)?.is_connection_only()) {
            let (_, _, control) = job(c, &id)?.ok_or_else(err)?;
            let check = control["check_request"].as_str().ok_or_else(err)?;
            let (kind, state, p) = job(c, check)?.ok_or_else(err)?;
            if (state == "CANCELLED" && u(&p, "terminal_audit_seq")? <= seq as u64)
                || u(&b, "started_ms")?
                    .checked_sub(u(&p, "checked_ms")?)
                    .is_none_or(|n| n >= 600000)
            {
                return Err(err());
            }
            let plan: FetchPlan = serde_json::from_value(p["plan"].clone()).map_err(|_| err())?;
            if kind != "PROVIDER_CHECK"
                || !["COMMITTED", "CANCELLED"].contains(&state.as_str())
                || plan.context != scope.context
                || plan.connection_id != scope.connection_id
                || plan.connection_generation != scope.connection_generation
                || plan.window != scope.window
                || plan.nature != scope.nature
                || plan.admission_digest != scope.admission_digest
            {
                return Err(err());
            }
        }
        if rev == 1 {
            if state != "ACTIVE" || b["control_request"] != id {
                return Err(err());
            }
        } else {
            let prev: &Value = permissions.get(&(id.clone(), rev - 1)).ok_or_else(err)?;
            if prev["started_ms"] != b["started_ms"]
                || prev["deadline_ms"] != b["deadline_ms"]
                || prev["scope"] != b["scope"]
                || !["ACTIVE", "PAUSED"].contains(&prev["state"].as_str().unwrap_or(""))
            {
                return Err(err());
            }
        }
        verify_event(
            c,
            seq,
            "PROVIDER_PERMISSION",
            &id,
            &scope.context,
            None,
            claimed,
        )?;
        if let Some(request) = b["control_request"].as_str() {
            let (kind, st, p) = job(c, request)?.ok_or_else(err)?;
            let h = body(
                c,
                "SELECT body FROM confirmation WHERE request_id=?1",
                request,
            )?
            .ok_or_else(err)?;
            let op = h["operation"].as_str().ok_or_else(err)?;
            let expected = match op {
                "GRANT_START" | "GRANT_RESUME" => "ACTIVE",
                "GRANT_PAUSE" => "PAUSED",
                "GRANT_REVOKE" => "REVOKED",
                "GRANT_DISCONNECT" => "INTERRUPTED",
                _ => return Err(err()),
            };
            let payload = if rev == 1 {
                b["scope"].clone()
            } else {
                json!({"permission_id":id,"expected_revision":(rev-1).to_string()})
            };
            let digest = canonical::digest(
                "command/1",
                &json!({"operation":op,"payload":payload,"request":request,"space":scope.context.space,"principal":scope.context.principal,"branch":scope.context.branch}),
            )?;
            if kind != "PROVIDER_CONTROL"
                || st != "PUBLISHED"
                || p["permission_id"] != id
                || u(&p, "revision")? != rev as u64
                || p["operation"] != op
                || state != expected
                || h["payload"] != payload
                || h["context"] != b["scope"]["context"]
                || h["payload_digest"] != digest
                || p["command_digest"] != digest
                || !used.insert(request.to_owned())
            {
                return Err(err());
            }
        } else if state != "INTERRUPTED" {
            return Err(err());
        }
        permissions.insert((id, rev), b);
    }
    let mut usage: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut verified = Vec::new();
    let mut page_keys = BTreeSet::new();
    let mut version_keys = BTreeSet::new();
    let mut receipt_keys = BTreeSet::new();
    let mut q=c.prepare("SELECT job_id,kind,state,context,snapshot,payload,audit_seq FROM job WHERE kind LIKE 'PROVIDER_%'").map_err(db)?;
    let mut rows = q.query([]).map_err(db)?;
    while let Some(r) = rows.next().map_err(db)? {
        let id: String = r.get(0).map_err(db)?;
        let kind: String = r.get(1).map_err(db)?;
        let state: String = r.get(2).map_err(db)?;
        let ctx: Context = serde_json::from_value(decode(&r.get::<_, String>(3).map_err(db)?)?)
            .map_err(|_| err())?;
        let snapshot: i64 = r.get(4).map_err(db)?;
        let p = decode(&r.get::<_, String>(5).map_err(db)?)?;
        let seq: i64 = r.get(6).map_err(db)?;
        verify_health7_failure(&kind, &state, &p)?;
        let op = match kind.as_str() {
            "PROVIDER_CHECK" => "PROVIDER_CHECK",
            "PROVIDER_CONTROL" => "PROVIDER_CONTROL",
            "PROVIDER_SYNC" => "PROVIDER_INTENT",
            "PROVIDER_TOKEN" => "PROVIDER_TOKEN_INTENT",
            _ => return Err(err()),
        };
        verify_event(c, seq, op, &id, &ctx, Some(snapshot), claimed)?;
        if kind=="PROVIDER_CHECK" && p["state"]=="HEALTH7_CHECK/1" {
            verify_health7_check(c,&id,&ctx,&state,&p,seq,used,claimed)?;
            continue;
        }
        if kind == "PROVIDER_CHECK" {
            let raw: String = c
                .query_row(
                    "SELECT body FROM confirmation WHERE request_id=?1",
                    [&id],
                    |r| r.get(0),
                )
                .map_err(db)?;
            let h = decode(&raw)?;
            let plan: FetchPlan = serde_json::from_value(p["plan"].clone()).map_err(|_| err())?;
            plan.validate()?;
            if !["COMMITTED", "CANCELLED"].contains(&state.as_str())
                || plan.context != ctx
                || plan.request_id != id
                || plan.nature != crate::retirement::profile(c)?.nature
                || plan.admission_digest.as_deref()
                    != Some(crate::retirement::profile(c)?.digest()?.as_str())
                || p["state"] != "CHECK_PASSED_NO_SAVE_PERMISSION"
                || u(&p, "checked_ms").is_err()
                || h["operation"] != "PROVIDER_CHECK"
                || h["context"] != canonical::value(&ctx)?
                || h["payload"]["scope"] != plan.check_scope()
                || h["payload_digest"] != p["command_digest"]
                || h["payload_digest"]
                    != canonical::digest(
                        "command/1",
                        &json!({"operation":"PROVIDER_CHECK","payload":h["payload"],"request":id,"space":ctx.space,"principal":ctx.principal,"branch":ctx.branch}),
                    )?
                || h["payload"]["profile"] != canonical::value(&crate::retirement::profile(c)?)?
                || h["policy"] != crate::retirement::profile(c)?.policy()?
                || h["payload"]["profile_digest"] != crate::retirement::profile(c)?.digest()?
                || !used.insert(id.clone())
            {
                return Err(err());
            }
            if state == "CANCELLED" {
                verify_event(
                    c,
                    u(&p, "terminal_audit_seq")? as i64,
                    "PROVIDER_TERMINAL",
                    &id,
                    &ctx,
                    None,
                    claimed,
                )?;
            } else if !p["terminal_audit_seq"].is_null() {
                return Err(err());
            }
            continue;
        }
        if kind == "PROVIDER_CONTROL" {
            if !used.contains(&id) {
                return Err(err());
            }
            continue;
        }
        if state != "PENDING" {
            let seq = u(&p, "terminal_audit_seq")? as i64;
            verify_event(
                c,
                seq,
                if state == "COMMITTED" {
                    "PROVIDER_COMMIT"
                } else {
                    "PROVIDER_TERMINAL"
                },
                &id,
                &ctx,
                None,
                claimed,
            )?;
        } else if !p["terminal_audit_seq"].is_null() {
            return Err(err());
        }
        if kind == "PROVIDER_TOKEN" {
            if !p["local_end_audit_seq"].is_null() {
                let owner:Context=serde_json::from_value(p["local_end_context"].clone()).map_err(|_|err())?;
                if state!="DELIVERY_UNKNOWN" || owner.space!=ctx.space || owner.principal!=ctx.principal
                    || owner.epoch!=ctx.epoch || owner.branch!=ctx.branch
                    || !matches!(p["local_end_review"].as_str(),Some("ENGINEERING"|"INTERACTIVE_UNVERIFIED")){return Err(err());}
                verify_event(c,u(&p,"local_end_audit_seq")? as i64,"CONNECT_END_ATTEMPT",&id,&owner,None,claimed)?;
            }
            if let Some(profile) = p.get("oauth_profile") {
                if profile.as_str().and_then(OuraOAuthProfile::from_format).is_none() { return Err(err()); }
                serde_json::from_value::<OAuthDiagnostic>(p["oauth_diagnostic"].clone()).map_err(|_|err())?;
            } else if p.get("oauth_diagnostic").is_some() { return Err(err()); }
            let policy = crate::retirement::profile(c)?.connect;
            let companion = crate::local_whoop::has_companion(c)? && c.query_row(
                "SELECT EXISTS(SELECT 1 FROM connect_connection WHERE token_request=?1 AND provider='WHOOP')",[&id],|r|r.get::<_,bool>(0)).map_err(db)?;
            let standing = companion || policy.as_ref().is_some_and(|p| p.whoop_standing());
            if (p.get("whoop_standing_scope").is_some() != standing)
                || (standing && p["whoop_standing_scope"] != ptds_app::connect_contract::WHOOP_STANDING_SCOPE) {return Err(err());}
            if state == "PUBLISHED" && policy.is_some() {
                let provider: String = c
                    .query_row(
                        "SELECT provider FROM connect_connection WHERE token_request=?1",
                        [&id],
                        |r| r.get(0),
                    )
                    .map_err(db)?;
                if !scope_matches_provider(&provider, &p, p["scope_evidence"].as_str()) {
                    return Err(err());
                }
            }
            if let Some(evidence) = p.get("scope_evidence")
                && (state != "PUBLISHED"
                    || ![
                        Some("EXPLICIT_EXTAPI_DAILY"),
                        Some("EXPLICIT_DAILY"),
                        Some("REQUESTED_DAILY_RFC6749_5_1"),
                        Some("EXPLICIT_WHOOP_SLEEP"),
                        Some("EXPLICIT_WHOOP_CYCLES_SLEEP"),
                    ]
                    .contains(&evidence.as_str()))
            {
                return Err(err());
            }
            if !["PENDING", "PUBLISHED", "FAILED", "DELIVERY_UNKNOWN"].contains(&state.as_str()) {
                return Err(err());
            }
            continue;
        }
        let plan: FetchPlan = serde_json::from_value(p["plan"].clone()).map_err(|_| err())?;
        plan.validate()?;
        let standing = p.get("standing_request").is_some();
        let permission = permissions.get(&(plan.permission_id.clone(),ptds_app::grants::uint(&plan.permission_revision)? as i64));
        let scope: Option<PermissionScope> = if standing {
            if p["standing_request"]!=plan.permission_id || permission.is_some(){return Err(err());}
            standing::verify_sync(c,&plan,seq)?;
            None
        } else {
            Some(serde_json::from_value(permission.ok_or_else(err)?["scope"].clone()).map_err(|_|err())?)
        };
        let companion=crate::local_whoop::companion_connection(c,&plan.connection_id,&plan.connection_generation)?;
        if companion && !standing {return Err(err());}
        let health7 = if !companion && crate::retirement::profile(c)?.is_connection_only() {
            let binding:Health7Binding=serde_json::from_value(p["health7_binding"].clone()).map_err(|_|err())?;
            verify_health7_binding(c,&plan,&binding,seq)?;
            if standing {
                if standing::check_at(c,&plan,seq,&c.query_row("SELECT recorded_at FROM access_event WHERE seq=?1",[seq],|r|r.get::<_,String>(0)).map_err(db)?)?.health_grant.as_ref()!=Some(&binding) {return Err(err());}
                Some((binding,None))
            } else {
            let (_,_,control)=job(c,&plan.permission_id)?.ok_or_else(err)?;
            let check_id=control["check_request"].as_str().ok_or_else(err)?;
            let (k,st,check)=job(c,check_id)?.ok_or_else(err)?;
            if k!="PROVIDER_CHECK" || check["state"]!="HEALTH7_CHECK/1" || !["COMMITTED","CANCELLED"].contains(&st.as_str())
                || check["health7_binding"]!=p["health7_binding"] || u(&check,"result_audit_seq")? >= seq as u64
                || (st=="CANCELLED" && u(&check,"terminal_audit_seq")? <= seq as u64) {return Err(err());}
            Some((binding,Some(check)))
            }
        } else {
            if p.get("health7_binding").is_some(){return Err(err());}
            None
        };
        if plan.context != ctx
            || plan.request_id != id
            || p["command_digest"] != plan.digest()?
            || scope.as_ref().is_some_and(|scope| permission.is_none_or(|g|g["state"]!="ACTIVE")
                || scope.context!=ctx || scope.connection_id!=plan.connection_id
                || scope.connection_generation!=plan.connection_generation || scope.window!=plan.window
                || scope.admission_digest!=plan.admission_digest)
        {
            return Err(err());
        }
        let receipt = body(
            c,
            "SELECT body FROM provider_receipt WHERE request_id=?1",
            &id,
        )?;
        if state != "COMMITTED" {
            if receipt.is_some() {
                return Err(err());
            }
            continue;
        }
        let receipt = receipt.ok_or_else(err)?;
        receipt_keys.insert(id.clone());
        if receipt["request_id"] != id
            || receipt["plan"] != p["plan"]
            || receipt["command_digest"] != plan.digest()?
            || receipt["audit_seq"] != p["terminal_audit_seq"]
            || receipt["state"] != "COMMITTED"
            || receipt["space"] != ctx.space
            || receipt["principal"] != ctx.principal
            || receipt["branch_id"] != ctx.branch
        {
            return Err(err());
        }
        let terminal = u(&receipt, "audit_seq")?;
        if let Some((binding,check))=&health7 {
            verify_health7_binding(c,&plan,binding,terminal as i64)?;
            if receipt["health7_binding"]!=p["health7_binding"] {return Err(err());}
            if let Some(check)=check && (u(&receipt,"committed_monotonic_ms")?.checked_sub(u(check,"checked_ms")?).is_none_or(|n|n>=600000)
                || (!check["terminal_audit_seq"].is_null() && u(check,"terminal_audit_seq")? <= terminal)) {return Err(err());}
        } else if receipt.get("health7_binding").is_some(){return Err(err());}
        if let Some(permission)=permission {
        let latest = permissions
            .iter()
            .filter(|((id, _), b)| {
                id == &plan.permission_id && u(b, "audit_seq").is_ok_and(|n| n <= terminal)
            })
            .max_by_key(|((_, rev), _)| *rev)
            .ok_or_else(err)?;
        if latest.0.1.to_string() != plan.permission_revision
            || latest.1["state"] != "ACTIVE"
            || u(&receipt, "committed_monotonic_ms")? < u(permission, "started_ms")?
            || u(&receipt, "committed_monotonic_ms")? >= u(permission, "deadline_ms")?
        {
            return Err(err());
        }
        } else {
            standing::verify_sync(c,&plan,terminal as i64)?;
        }
        let version = u(&receipt, "data_revision")? as i64;
        verify_snapshot(c, u(&receipt, "audit_seq")? as i64, version)?;
        if standing && health7.is_some() {
            if receipt["storage_format"]!=metrics::FORMAT || receipt["source"]!="Oura API"{return Err(err());}
            verified.push(metrics::verify(c,&plan,&receipt,version,&mut page_keys,&mut version_keys)?);
            continue;
        }
        if receipt.get("storage_format").is_some(){return Err(err());}
        let mut pages = Vec::new();
        let mut facts = Vec::new();
        let mut sources = Vec::new();
        for sid in receipt["sources"].as_array().ok_or_else(err)? {
            let sid = sid.as_str().ok_or_else(err)?;
            if !page_keys.insert(sid.to_owned()) {
                return Err(err());
            }
            let b = body(c, "SELECT body FROM provider_page WHERE source_id=?1", sid)?
                .ok_or_else(err)?;
            if b["source_id"] != sid || b["request_id"] != id {
                return Err(err());
            }
            let (raw,sha,locations):(Vec<u8>,String,String)=c.query_row("SELECT original,content_sha256,locations FROM source WHERE source_id=?1 AND source_kind='PROVIDER_API'",[sid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(db)?;
            if b["sha256"] != sha {
                return Err(err());
            }
            let records: Vec<provider_api::Record> =
                serde_json::from_value(b["records"].clone()).map_err(|_| err())?;
            let page = provider_api::ResponsePage {
                provider: b["provider"].as_str().ok_or_else(err)?.into(),
                collection: serde_json::from_value(b["collection"].clone()).map_err(|_| err())?,
                page_index: b["page_index"].as_str().ok_or_else(err)?.into(),
                requested_cursor: serde_json::from_value(b["requested_cursor"].clone())
                    .map_err(|_| err())?,
                next_cursor: serde_json::from_value(b["next_cursor"].clone()).map_err(|_| err())?,
                sha256: sha,
                raw,
                records,
            };
            let refs = b["observations"].as_array().ok_or_else(err)?;
            let loc = decode(&locations)?;
            if refs.len() != page.records.len()
                || loc["ids"].as_array().map(Vec::len) != Some(refs.len())
                || loc["coordinates"].as_array().map(Vec::len) != Some(refs.len())
            {
                return Err(err());
            }
            for (i, (record, reference)) in page.records.iter().zip(refs).enumerate() {
                let oid = reference["observation_id"].as_str().ok_or_else(err)?;
                let rev = i64::try_from(u(reference, "revision")?).map_err(|_| err())?;
                let v = c
                    .query_row(
                        "SELECT body FROM provider_version WHERE observation_id=?1 AND revision=?2",
                        params![oid, rev],
                        |r| r.get::<_, String>(0),
                    )
                    .map_err(db)?;
                let v = decode(&v)?;
                if v["connection_id"] != plan.connection_id
                    || v["collection"] != b["collection"]
                    || v["vendor_id"] != record.vendor_id
                    || v["content_version"] != record.content_version
                    || v["observation_id"] != oid
                    || u(&v, "revision")? != rev as u64
                {
                    return Err(err());
                }
                let owner = body(
                    c,
                    "SELECT body FROM provider_receipt WHERE request_id=?1",
                    v["request_id"].as_str().ok_or_else(err)?,
                )?
                .ok_or_else(err)?;
                if u(&owner, "data_revision")? > version as u64 {
                    return Err(err());
                }
                let locator = loc["ids"][i].as_str().ok_or_else(err)?.to_owned();
                opaque(&locator)?;
                let expected = provider_api::observation(&plan, &page, record, i + 1, locator)?;
                if loc["coordinates"][i] != canonical::value(&expected.location)? {
                    return Err(err());
                }
                if v["request_id"] == id {
                    if !version_keys.insert((oid.to_owned(), rev.to_string()))
                        || v["source_id"] != sid
                        || u(&v, "ordinal")? != (i + 1) as u64
                        || v["record"] != canonical::value(record)?
                    {
                        return Err(err());
                    }
                    let (source,row):(String,String)=c.query_row("SELECT source_id,row_json FROM observation WHERE observation_id=?1 AND revision=?2",params![oid,rev],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
                    if source != sid || decode(&row)? != canonical::value(&expected)? {
                        return Err(err());
                    }
                    facts.push((oid.to_owned(), rev.to_string()));
                }
            }
            sources.push(sid.to_owned());
            pages.push(page);
        }
        let projected=pages.first().is_some_and(|p|p.provider=="WHOOP" && p.collection==provider_api::Collection::Cycle);
        if projected!=(companion || crate::retirement::profile(c)?.whoop_standing()) || projected && !standing {return Err(err());}
        // Dispatch by verified provenance before parsing the original pages.
        // A missing reservation never identifies the direct foreground path.
        let foreground = if !standing && health7.is_none()
            && pages.first().is_some_and(|p| p.provider == "WHOOP" && p.collection == provider_api::Collection::Sleep)
            && let Some(grant) = permission
            && let Some(policy) = crate::retirement::profile(c)?.connect
        {
            if policy.scoped_foreground_sleep() {
                reserved_foreground(c, &id)?.as_ref() == Some(&plan)
            } else {
                policy.app.app_id == "ptds.connect.synthetic" && policy.app.version == "1"
                    && policy.policy.policy_id == "ptds.synthetic.local-assets" && policy.policy.version == "1"
                    && policy.policy.foreground_only && plan.nature == "SYNTHETIC"
                    && plan.permission_revision == "1" && reserved_foreground(c, &id)?.is_none()
                    && direct_sleep_check(c, &plan, grant, seq, terminal)?
            }
        } else { false };
        if foreground {
            provider_api::verify_committed_foreground_sleep(&plan, &pages)?;
        } else {
            provider_api::validate_pages(&plan, &pages)?;
        }
        if health7.is_some() {
            for page in &pages {
                let (records,cursor)=ptds_app::oura::parse_health7_page(page.collection,&page.raw,&plan.window)?;
                if records!=page.records || cursor!=page.next_cursor {return Err(err());}
            }
        }
        let provider: String = c
            .query_row(
                "SELECT provider FROM connect_connection WHERE connection_id=?1 AND generation=?2",
                params![plan.connection_id, plan.connection_generation],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?
            .unwrap_or_else(|| "OURA".into());
        if pages.iter().any(|p| p.provider != provider) {
            return Err(err());
        }
        if let Some(scope)=scope {
        let total = usage.entry(plan.permission_id.clone()).or_default();
        total.0 += pages.iter().map(|p| p.records.len() as u64).sum::<u64>();
        total.1 += pages.iter().map(|p| p.raw.len() as u64).sum::<u64>();
        if total.0 > ptds_app::grants::uint(&scope.max_records)?
            || total.1 > ptds_app::grants::uint(&scope.max_raw_bytes)?
        {
            return Err(err());
        }
        }
        if receipt["window_digest"] != provider_api::window_digest(&plan, &pages)?
            || u(&receipt, "record_count")?
                != pages.iter().map(|p| p.records.len() as u64).sum::<u64>()
            || receipt["observations"]
                != json!(
                    facts
                        .iter()
                        .map(|(id, rev)| json!({"observation_id":id,"revision":rev}))
                        .collect::<Vec<_>>()
                )
        {
            return Err(err());
        }
        verified.push(Verified {
            revision: version,
            facts,
            sources,
        });
    }
    for (table, n) in [
        ("provider_page", page_keys.len()),
        ("provider_version", version_keys.len()),
        ("provider_receipt", receipt_keys.len()),
    ] {
        let actual: i64 = c
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .map_err(db)?;
        if actual != n as i64 {
            return Err(err());
        }
    }
    Ok(verified)
}
// The original direct flow confirmed a check and started a grant before
// admitting the sync. Its check may have been retired after the commit.
// The permission, confirmations, job events and receipt are verified in verify().
fn direct_sleep_check(c: &Connection, plan: &FetchPlan, grant: &Value, intent: i64, terminal: u64) -> Result<bool> {
    let err = || Error::new("PROVIDER_HISTORY");
    let (_, _, control) = job(c, &plan.permission_id)?.ok_or_else(err)?;
    if control.get("foreground_save").is_some() { return Err(err()); }
    let id = control["check_request"].as_str().ok_or_else(err)?;
    let (kind, state, check) = job(c, id)?.ok_or_else(err)?;
    let checked: FetchPlan = serde_json::from_value(check["plan"].clone()).map_err(|_| err())?;
    let ordered: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM job a JOIN job b ON a.audit_seq < b.audit_seq
         WHERE a.job_id=?1 AND b.job_id=?2 AND b.audit_seq < ?3 AND ?3 < ?4)",
        params![id, plan.permission_id, i64::try_from(u(grant, "audit_seq")?).map_err(|_| err())?, intent], |row| row.get(0),
    ).map_err(db)?;
    Ok(ordered && intent >= 0 && (intent as u64) < terminal
        && kind == "PROVIDER_CHECK" && (state == "COMMITTED"
            || state == "CANCELLED" && u(&check, "terminal_audit_seq")? > terminal)
        && checked.request_id == id && checked.permission_id == "0".repeat(32)
        && checked.permission_revision == "1" && checked.check_scope() == plan.check_scope()
        // Direct v1 checked freshness before sampling the grant start.
        // Only their order can be verified from these persisted times.
        && u(grant, "started_ms")? >= u(&check, "checked_ms")?)
}
fn verify_snapshot(c: &Connection, seq: i64, snapshot: i64) -> Result<()> {
    let actual: i64 = c
        .query_row(
            "SELECT snapshot FROM access_event WHERE seq=?1",
            [seq],
            |r| r.get(0),
        )
        .map_err(db)?;
    if actual != snapshot {
        return Err(Error::new("PROVIDER_HISTORY"));
    }
    Ok(())
}
fn verify_event(
    c: &Connection,
    seq: i64,
    op: &str,
    scope: &str,
    ctx: &Context,
    snapshot: Option<i64>,
    claimed: &mut BTreeSet<i64>,
) -> Result<()> {
    let (a,b,actor,session,epoch,branch,decision):(String,String,String,String,i64,String,String)=c.query_row("SELECT operation,scope,actor,session,epoch,branch_snapshot,decision FROM access_event WHERE seq=?1",[seq],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).map_err(db)?;
    if a != op
        || b != scope
        || actor != ctx.principal
        || session != ctx.session
        || epoch.to_string() != ctx.epoch
        || branch != ctx.branch
        || decision != "RELEASE_INTENT"
        || !claimed.insert(seq)
    {
        return Err(Error::new("PROVIDER_HISTORY"));
    }
    if let Some(n) = snapshot {
        verify_snapshot(c, seq, n)?;
    }
    Ok(())
}

pub(super) fn scope_matches_provider(provider: &str, payload: &Value, evidence: Option<&str>) -> bool {
    if let Some(profile) = payload.get("oauth_profile") {
        use ptds_app::connect_contract::{IssuerClass, OAuthStage, ScopeClass};
        let Some(expected) = profile.as_str().and_then(OuraOAuthProfile::from_format) else { return false; };
        let Ok(d) = serde_json::from_value::<OAuthDiagnostic>(payload["oauth_diagnostic"].clone()) else { return false; };
        return provider == "OURA" && evidence == Some("EXPLICIT_EXTAPI_DAILY")
            && d.stage == OAuthStage::TokenResponse && d.token_request_started == Some(true) && d.token_scope == ScopeClass::ExtapiDaily
            && match payload["operation"].as_str() {
                Some("EXCHANGE") => d.issuer == expected.issuer_class && matches!(d.callback_scope, ScopeClass::ExtapiDaily | ScopeClass::Missing),
                Some("REFRESH") => d.issuer == IssuerClass::Unobserved && d.callback_scope == ScopeClass::Unobserved,
                _ => false,
            };
    }
    match provider {
        "WHOOP" if payload.get("whoop_standing_scope").is_some() =>
            payload["whoop_standing_scope"] == ptds_app::connect_contract::WHOOP_STANDING_SCOPE
                && evidence == Some("EXPLICIT_WHOOP_CYCLES_SLEEP"),
        "WHOOP" => evidence == Some("EXPLICIT_WHOOP_SLEEP"),
        "OURA" => matches!(
            evidence,
            Some("EXPLICIT_DAILY" | "REQUESTED_DAILY_RFC6749_5_1")
        ),
        _ => false,
    }
}

fn verify_health7_binding(c:&Connection,plan:&FetchPlan,binding:&Health7Binding,seq:i64)->Result<()> {
    let err=||Error::new("HEALTH7_HISTORY");
    plan.window.validate()?;
    let controls=health7_controls(c)?;
    let (grant_ctx,control)=controls.iter().find(|(id,_,_)|id==&binding.grant_request).map(|(_,ctx,g)|(ctx,g)).ok_or_else(err)?;
    let (kind,state,p)=job(c,&binding.token_request)?.ok_or_else(err)?;
    let token:Context=serde_json::from_value(body(c,"SELECT context FROM job WHERE job_id=?1",&binding.token_request)?.ok_or_else(err)?).map_err(|_|err())?;
    let (provider,installation):(String,String)=c.query_row("SELECT provider,installation FROM connect_connection WHERE token_request=?1 AND connection_id=?2 AND generation=?3",params![binding.token_request,plan.connection_id,plan.connection_generation],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
    let latest:Option<String>=c.query_row("SELECT job_id FROM job WHERE kind='PROVIDER_CONTROL' AND json_extract(payload,'$.health7') IS NOT NULL AND json_extract(context,'$.branch')=?1 AND json_extract(context,'$.epoch')=?2 AND audit_seq<?3 ORDER BY audit_seq DESC LIMIT 1",params![plan.context.branch,plan.context.epoch,seq],|r|r.get(0)).optional().map_err(db)?;
    let grant=ptds_app::connect_contract::oura_policy::record_fields(&control.grant_file).map_err(|_|err())?;let g=&grant.grant;
    if latest.as_deref()!=Some(binding.grant_request.as_str()) || control.operation!="HEALTH7_INSTALL" || g.digest()?!=binding.grant_digest
        || binding.projection!=g.projection || binding.base_release_digest!=g.base_release_digest || binding.base_file_sha256!=g.base_file_sha256
        || binding.asset_profile_digest!=g.asset_profile_digest || binding.installation!=g.installation
        || grant_ctx.space!=plan.context.space || grant_ctx.principal!=plan.context.principal || grant_ctx.branch!=plan.context.branch || grant_ctx.epoch!=plan.context.epoch
        || kind!="PROVIDER_TOKEN" || state!="PUBLISHED" || provider!="OURA" || installation!=g.installation
        || token.space!=plan.context.space || token.principal!=plan.context.principal || token.branch!=plan.context.branch || token.epoch!=plan.context.epoch
        || p["connection_id"]!=plan.connection_id || p["connection_generation"]!=plan.connection_generation
        || p["oauth_profile"]!=ptds_app::connect_contract::OURA_MOI_PROFILE || u(&p,"terminal_audit_seq")? >= seq as u64
        || (!p["disconnected_audit_seq"].is_null() && u(&p,"disconnected_audit_seq")? <= seq as u64)
    {return Err(err());}
    Ok(())
}
fn verify_health7_check(c:&Connection,id:&str,ctx:&Context,state:&str,p:&Value,seq:i64,used:&mut BTreeSet<String>,claimed:&mut BTreeSet<i64>)->Result<()> {
    let err=||Error::new("HEALTH7_HISTORY");
    let plan:FetchPlan=serde_json::from_value(p["plan"].clone()).map_err(|_|err())?;plan.validate()?;
    let binding:Health7Binding=serde_json::from_value(p["health7_binding"].clone()).map_err(|_|err())?;
    verify_health7_binding(c,&plan,&binding,seq)?;
    let profile=crate::retirement::profile(c)?;
    let h=body(c,"SELECT body FROM confirmation WHERE request_id=?1",id)?.ok_or_else(err)?;
    let payload=json!({"profile":profile,"profile_digest":profile.digest()?,"scope":{"plan":plan.check_scope(),"health7":binding}});
    let digest=canonical::digest("command/1",&json!({"operation":"PROVIDER_CHECK","payload":payload,"request":id,"space":ctx.space,"principal":ctx.principal,"branch":ctx.branch}))?;
    let d:Health7Diagnostic=serde_json::from_value(p["diagnostic"].clone()).map_err(|_|err())?;
    let allowed=["plan","command_digest","health7_binding","checked_ms","state","diagnostic","terminal_audit_seq","result_audit_seq"];
    if !profile.is_connection_only() || !["PENDING","COMMITTED","FAILED","CANCELLED"].contains(&state)
        || p.as_object().ok_or_else(err)?.keys().any(|k|!allowed.contains(&k.as_str()))
        || &plan.context!=ctx || plan.request_id!=id || plan.nature!=profile.nature || plan.admission_digest.as_deref()!=Some(profile.digest()?.as_str())
        || h["operation"]!="PROVIDER_CHECK" || h["request"]!=id || h["context"]!=canonical::value(ctx)? || h["payload"]!=payload || h["policy"]!=profile.policy()?
        || h["payload_digest"]!=digest || p["command_digest"]!=digest || !used.insert(id.into())
    {return Err(err());}
    if !p["result_audit_seq"].is_null() {
        let result_seq=u(p,"result_audit_seq")? as i64;if result_seq<=seq{return Err(err());}
        verify_event(c,result_seq,"HEALTH7_CHECK_RESULT",id,ctx,None,claimed)?;
        if (d==Health7Diagnostic::Compatible)!=p["checked_ms"].is_string() || d==Health7Diagnostic::Started
            || (state=="COMMITTED" && d!=Health7Diagnostic::Compatible) || (state=="FAILED" && d==Health7Diagnostic::Compatible) || state=="PENDING" {return Err(err());}
        if d==Health7Diagnostic::Compatible {u(p,"checked_ms")?;verify_health7_binding(c,&plan,&binding,result_seq)?;}
    } else if d!=Health7Diagnostic::Started || !p["checked_ms"].is_null() || !["PENDING","CANCELLED"].contains(&state) {return Err(err());}
    if state=="CANCELLED" {
        let terminal=u(p,"terminal_audit_seq")? as i64;
        if terminal<=seq || (!p["result_audit_seq"].is_null() && terminal<=u(p,"result_audit_seq")? as i64){return Err(err());}
        verify_event(c,terminal,"PROVIDER_TERMINAL",id,ctx,None,claimed)?;
    } else if !p["terminal_audit_seq"].is_null(){return Err(err());}
    Ok(())
}
