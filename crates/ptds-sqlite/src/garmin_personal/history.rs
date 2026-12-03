use super::*;
use std::collections::BTreeSet;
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
    let mut q=c.prepare("SELECT request_id,body,recorded_at FROM confirmation WHERE json_extract(body,'$.operation')='GARMIN_PERSONAL_CONTROL'").map_err(db)?;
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
        || (r.observations.is_empty() && proof.get("source_sha256").is_none())
        || r.observations.len() > 28
        || canonical::digest("command/1", proof)? != digest
    {
        return Err(corrupt());
    }
    let (loc, original, hash, length, availability): (String, Option<Vec<u8>>, String, i64, String) =
        c.query_row("SELECT locations, original, content_sha256, byte_length, availability FROM source
            WHERE source_id=?1 AND source_kind='PROVIDER_API' AND recorded_at=?2", params![r.source_id, at],
            |q| Ok((q.get(0)?, q.get(1)?, q.get(2)?, q.get(3)?, q.get(4)?))).map_err(db)?;
    let page = match (proof.get("source_sha256"), original) {
        (None, None) if hash.is_empty() && length == 0 && availability == "UNAVAILABLE"
            && proof.get("source_days").is_none() => None,
        (Some(Value::String(expected)), Some(bytes)) if expected == &hash && availability == "AVAILABLE"
            && length == bytes.len() as i64 && canonical::sha256(&bytes) == hash => {
            let page = ptds_app::garmin_personal::daily_page(&bytes, &interval)?;
            if page.days().is_empty() || serde_json::to_vec(page.source()).map_err(|_| corrupt())? != bytes
                || canonical::value(&source_day_hashes(&page)?)? != proof["source_days"] { return Err(corrupt()); }
            Some(page)
        }
        _ => return Err(corrupt()),
    };
    let mut items = Vec::new();
    let mut dates = BTreeSet::new();
    let nature = crate::retirement::profile(c)?.nature;
    for (i, reference) in r.observations.iter().enumerate() {
        let rev: i64 = reference.revision.parse().map_err(|_| corrupt())?;
        let raw:String=c.query_row("SELECT row_json FROM observation WHERE observation_id=?1 AND revision=?2 AND source_id=?3
            AND status='ACTIVE' AND record_ordinal=?4 AND recorded_at=?5",params![reference.observation_id,rev,r.source_id,(i+1) as i64,at],|q|q.get(0)).map_err(db)?;
        let item: ObservationData = serde_json::from_str(&raw).map_err(|_| corrupt())?;
        let Locator::GarminPersonalDay {
            vendor_day,
            connection_id,
            fetch_request_id,
        } = &item.location
        else {
            return Err(corrupt());
        };
        if vendor_day < &interval.start
            || vendor_day > &interval.end
            || connection_id != &grant.connection
            || fetch_request_id != id
            || !dates.insert(vendor_day.clone())
        {
            return Err(corrupt());
        }
        let steps = item
            .canonical_value
            .as_ref()
            .map(|v| {
                v.parse::<i32>()
                    .ok()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(corrupt)
            })
            .transpose()?;
        if page.as_ref().is_some_and(|p| !p.days().iter().any(|d| &d.day == vendor_day && d.steps == steps)) {
            return Err(corrupt());
        }
        let expected = row(
            &Day {
                day: vendor_day.clone(),
                steps,
            },
            connection_id,
            id,
            item.locator_id.clone(),
            i + 1,
            &nature,
        )?;
        if item != expected {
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
            let prior: ObservationData = serde_json::from_str(&old).map_err(|_| corrupt())?;
            if !matches!(&prior.location,Locator::GarminPersonalDay{connection_id:a,vendor_day:d,..} if a==connection_id && d==vendor_day)
                || prior.canonical_value == item.canonical_value
            {
                return Err(corrupt());
            }
        }
        items.push(item);
    }
    if decode(&loc)?
        != json!({"format":PURPOSE,"coordinates":items.iter().map(|i|&i.location).collect::<Vec<_>>(),"ids":items.iter().map(|i|&i.locator_id).collect::<Vec<_>>()})
        || proof["entries_digest"] != canonical::digest("input/1", &canonical::value(&items)?)?
    {
        return Err(corrupt());
    }
    Ok((seq, version))
}
