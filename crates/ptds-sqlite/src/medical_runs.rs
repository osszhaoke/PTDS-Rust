use super::*;
use ptds_app::medical_adoption::digest;
use ptds_medical_rules::{self as rules, Fact};
use rusqlite::OptionalExtension;
use serde_json::{Value, json};

fn corrupt() -> Error {
    Error::new("MEDICAL_RUN_BINDING")
}
fn str_field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().ok_or_else(corrupt)
}
fn active_resource(c: &Connection, slot: &str) -> Result<String> {
    c.query_row(
        "SELECT resource_digest FROM clinical_active_resources WHERE resource_slot=?1",
        [slot],
        |r| r.get(0),
    )
    .map_err(db)
}
fn require_node(c: &Connection, session: &Session) -> Result<()> {
    if !crate::medical_schema::enabled(c)?
        || crate::retirement::profile(c)?.is_production()
        || session.release_channel()? != "LOCAL_HOST_UI"
    {
        return Err(Error::new("MEDICAL_SYNTHETIC_NODE_REQUIRED"));
    }
    Ok(())
}
// Compare the accepted row and its page's collection evidence with the current transcription.
// An edit to another row of the same report does not invalidate this row.
fn same_evidence(item: &Value, then: &Value, now: &Value) -> bool {
    let key = &item["item_key"];
    let row = |review: &Value| {
        review["rows"]
            .as_array()?
            .iter()
            .find(|r| &r["key"] == key)
            .cloned()
    };
    let page = item["row"]["location"]["page"].as_str().unwrap_or("");
    let times = |review: &Value| {
        review["texts"].as_object().map(|o| {
            o.iter()
                .filter(|(k, _)| k.starts_with(&format!("{page}.dates.")))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect::<std::collections::BTreeMap<_, _>>()
        })
    };
    row(then).is_some() && row(then) == row(now) && times(then) == times(now)
}

fn facts(c: &Connection, at: i64) -> Result<Vec<Fact>> {
    let mut latest = std::collections::BTreeMap::new();
    let mut q=c.prepare("SELECT json_extract(r.body,'$.source_id'),r.request_id,
        coalesce(json_extract(c.body,'$.payload.review'),json_extract(c.body,'$.medical_material.review'))
        FROM receipt r JOIN confirmation c USING(request_id) WHERE json_extract(c.body,'$.operation')
        IN ('IMPORT_REPORT','AMEND_REPORT','P0_IMPORT_AND_ADOPT') AND CAST(json_extract(r.body,'$.data_revision') AS INTEGER)<=?1
        AND EXISTS(SELECT 1 FROM clinical_report_revision cr WHERE cr.original_id=json_extract(r.body,'$.source_id')) ORDER BY CAST(json_extract(r.body,'$.data_revision') AS INTEGER)").map_err(db)?;
    let mut rows = q.query([at]).map_err(db)?;
    let mut reviews = std::collections::BTreeMap::new();
    while let Some(r) = rows.next().map_err(db)? {
        let (original, id, body): (String, String, String) = (
            r.get(0).map_err(db)?,
            r.get(1).map_err(db)?,
            r.get(2).map_err(db)?,
        );
        latest.insert(original, id.clone());
        reviews.insert(id, decode(&body)?);
    }
    let mut q=c.prepare("WITH visible AS MATERIALIZED (
        SELECT v.* FROM clinical_observation_version v JOIN receipt cr ON cr.request_id=v.confirmation_id
        WHERE CAST(json_extract(cr.body,'$.data_revision') AS INTEGER)<=?1)
        SELECT v.observation_id,v.revision,v.confirmation_id,v.original_id,v.transcription_id,v.item_key,v.body,
        v.status='ACTIVE' AND v.revision=max(v.revision) OVER (PARTITION BY v.observation_id)
        FROM visible v ORDER BY v.observation_id,v.revision LIMIT 100001").map_err(db)?;
    let mut rows = q.query([at]).map_err(db)?;
    let mut facts = Vec::new();
    while let Some(r) = rows.next().map_err(db)? {
        if facts.len() >= 100_000 {
            return Err(Error::new("RULE_INPUT_LIMIT"));
        }
        let original: Option<String> = r.get(3).map_err(db)?;
        let transcription: Option<String> = r.get(4).map_err(db)?;
        let body = decode(&r.get::<_, String>(6).map_err(db)?)?;
        let active: bool = r.get(7).map_err(db)?;
        let current = match (&original, &transcription) {
            (Some(o), Some(t)) => {
                let now = latest.get(o).ok_or_else(corrupt)?;
                now == t
                    || same_evidence(
                        &body,
                        reviews.get(t).ok_or_else(corrupt)?,
                        reviews.get(now).ok_or_else(corrupt)?,
                    )
            }
            (None, None) => true,
            _ => return Err(corrupt()),
        };
        facts.push(Fact {
            id: r.get(0).map_err(db)?,
            revision: r.get::<_, i64>(1).map_err(db)?.to_string(),
            confirmation: r.get(2).map_err(db)?,
            original,
            transcription,
            key: r.get(5).map_err(db)?,
            typed: serde_json::from_value(body["typed"].clone()).map_err(|_| corrupt())?,
            unit: body["unit"].as_str().map(str::to_owned),
            time: body["clinical_time"]["value"].as_str().map(str::to_owned),
            precision: str_field(&body["clinical_time"], "precision")?.into(),
            timezone: str_field(&body, "timezone")?.into(),
            active: active && current,
        });
    }
    Ok(facts)
}
pub struct MedicalSnapshot {
    job: String,
    context: Context,
    version: i64,
    day: String,
    zone: String,
    norm: String,
    resource: String,
    facts: Vec<Fact>,
    digest: String,
}
impl MedicalSnapshot {
    fn binding(&self) -> Value {
        json!({"schema":"P0-RUN/1","job":self.job,"context":self.context,"version":self.version.to_string(),
        "clinical_day":self.day,"timezone":self.zone,"normalization":self.norm,"resource":self.resource,"facts":self.facts})
    }
    pub fn job(&self) -> &str {
        &self.job
    }
}
impl Store {
    pub fn prepare_medical_run(
        &mut self,
        session: &Session,
        id: &str,
        day: &str,
        utc: &str,
    ) -> Result<MedicalSnapshot> {
        let ctx = self.context(session)?;
        opaque(id)?;
        ptds_app::provider_api::date(day)?;
        require_node(&self.conn, session)?;
        let read = self.conn.transaction().map_err(db)?;
        let version = revision(&read)?;
        let zone: String = read
            .query_row("SELECT timezone FROM space", [], |r| r.get(0))
            .map_err(db)?;
        let norm = active_resource(&read, "NORMALIZATION")?;
        let rule = rules::resources(&norm);
        let resource = digest("P0-RULES/1", &rule)?;
        let former = digest("P0-RULES/1", &rules::resources_for(&norm, rules::DailySelection::Candidate01))?;
        let inputs = facts(&read, version)?;
        read.commit().map_err(db)?;
        let mut snap = MedicalSnapshot {
            job: id.into(),
            context: ctx.clone(),
            version,
            day: day.into(),
            zone,
            norm,
            resource,
            facts: inputs,
            digest: String::new(),
        };
        snap.digest = digest("P0-RUN-INPUT/1", &snap.binding())?;
        self.transact(|tx|{
            check_context(tx,session,&ctx.space,&ctx.principal)?;business(tx)?;crate::grants::request_unused(tx,id)?;
            if revision(tx)?!=version || active_resource(tx,"NORMALIZATION")?!=snap.norm{return Err(Error::new("STALE"));}
            if tx.prepare("SELECT 1 FROM job WHERE state='PENDING'").map_err(db)?.exists([]).map_err(db)?{return Err(Error::new("BUSY"));}
            tx.execute("INSERT OR IGNORE INTO clinical_resource_set VALUES(?1,?2)",params![snap.resource,text(&rule)?]).map_err(db)?;
            tx.execute("INSERT OR IGNORE INTO clinical_active_resources VALUES('RULES',?1)",[&snap.resource]).map_err(db)?;
            tx.execute("UPDATE clinical_active_resources SET resource_digest=?1 WHERE resource_slot='RULES' AND resource_digest=?2",
                params![snap.resource, former]).map_err(db)?;
            if active_resource(tx,"RULES")?!=snap.resource{return Err(Error::new("RESOURCE_CHANGED"));}
            let seq=audit(tx,&ctx,"COMPUTE","ALL_CURRENT","BUSINESS","LOCAL_COMPUTE_TTY",utc)?;
            tx.execute("INSERT INTO job VALUES(?1,'COMPUTE','PENDING',?2,?3,?4,?5)",params![id,text(&canonical::value(&ctx)?)?,version,
                text(&json!({"schema":"P0-RUN/1","input_digest":snap.digest,"resource":snap.resource}))?,seq]).map_err(db)?;
            Ok(())
        })?;
        Ok(snap)
    }
    pub fn finish_medical_run(
        &mut self,
        session: &Session,
        snap: MedicalSnapshot,
        requested_day: &str,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let current = self.context(session);
        let computed = if cancel() {
            Err(Error::new("CANCELLED"))
        } else {
            rules::evaluate(&snap.facts, &snap.day, &snap.zone).map_err(|e| Error::new(e.code))
        };
        let binding = snap.binding();
        let id = &snap.job;
        let ctx = &snap.context;
        let current_matches = current.as_ref().is_ok_and(|c| c == ctx);
        let result=self.transact(|tx|{
            let job:Option<(String,String)>=tx.query_row("SELECT state,payload FROM job WHERE job_id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;
            let Some((state,payload))=job else{return Err(Error::new("REFERENCE_UNKNOWN"));};
            if decode(&payload)?["input_digest"]!=snap.digest{return Err(Error::new("BINDING_MISMATCH"));}
            if state=="CANCELLED"{return Ok("CANCELLED");}
            if state!="PENDING"{return Err(Error::new("VERSION_CONFLICT"));}
            let stale=!current_matches || requested_day!=snap.day || check_context(tx,session,&ctx.space,&ctx.principal).is_err() ||
                revision(tx)?!=snap.version || active_resource(tx,"NORMALIZATION")?!=snap.norm || active_resource(tx,"RULES")?!=snap.resource;
            let state=if cancel(){"CANCELLED"}else if stale{"STALE"}else if computed.is_err(){"FAILED"}else{"PUBLISHED"};
            if state=="PUBLISHED"{
                let output=computed.as_ref().map_err(|_|corrupt())?;
                let body=json!({"binding":binding,"result":output});
                tx.execute("INSERT INTO clinical_run VALUES(?1,?2,?3,?4,'SYNTHETIC',?5,?6,?7,?8,?9,?10)",
                    params![id,ctx.space,ctx.branch,ctx.principal,snap.day,snap.zone,rules::PACK_ID,snap.resource,snap.digest,text(&body)?]).map_err(db)?;
                let mut stmt=tx.prepare("INSERT INTO clinical_run_input VALUES(?1,?2,?3,?4,?5)").map_err(db)?;
                for input in output["inputs"].as_array().ok_or_else(corrupt)?{
                    stmt.execute(params![id,str_field(input,"id")?,str_field(input,"revision")?,str_field(input,"disposition")?,str_field(input,"reason")?]).map_err(db)?;
                }
                tx.execute("INSERT INTO clinical_current_run VALUES(?1,?2,?3,'SYNTHETIC',?4,?5,?6,?7)
                    ON CONFLICT(space_id,branch_id,principal_id,nature,clinical_day,timezone,rulepack) DO UPDATE SET run_id=excluded.run_id",
                    params![ctx.space,ctx.branch,ctx.principal,snap.day,snap.zone,rules::PACK_ID,id]).map_err(db)?;
            }
            tx.execute("UPDATE job SET state=?1 WHERE job_id=?2 AND state='PENDING'",params![state,id]).map_err(db)?;
            Ok(state)
        })?;
        if result != "PUBLISHED" {
            return Err(if result == "FAILED" {
                computed.err().unwrap_or_else(corrupt)
            } else {
                Error::new(result)
            });
        }
        Ok(json!({"id":id,"state":result,"view":computed?}))
    }
    pub fn medical_days(&mut self, session: &Session, utc: &str) -> Result<Vec<String>> {
        if !crate::medical_schema::enabled(&self.conn)? {
            return Ok(vec![]);
        }
        require_node(&self.conn, session)?;
        let ctx = self.context(session)?;
        self.audited(session,"RESULT","CURRENT",utc,|c|{
            let mut q=c.prepare("SELECT DISTINCT clinical_day FROM clinical_run WHERE space_id=?1 AND principal_id=?2 ORDER BY clinical_day DESC LIMIT 20").map_err(db)?;
            let rows=q.query_map(params![ctx.space,ctx.principal],|r|r.get(0)).map_err(db)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)
        })
    }
    pub fn medical_results(&mut self, session: &Session, day: &str, utc: &str) -> Result<Value> {
        require_node(&self.conn, session)?;
        ptds_app::provider_api::date(day)?;
        let ctx = self.context(session)?;
        self.audited(session,"RESULT","CURRENT",utc,|c|{
            let row:Option<(String,String,String,bool)>=c.query_row("SELECT r.run_id,r.body,r.resource_digest,
                EXISTS(SELECT 1 FROM clinical_current_run p WHERE p.run_id=r.run_id AND p.branch_id=?3) AS in_branch
                FROM clinical_run r WHERE r.space_id=?1 AND r.principal_id=?2 AND r.clinical_day=?4 AND r.timezone='UTC' AND r.rulepack=?5
                ORDER BY in_branch DESC,r.rowid DESC LIMIT 1",
                params![ctx.space,ctx.principal,ctx.branch,day,rules::PACK_ID],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(db)?;
            Ok(match row{
                None=>Value::Null,Some((id,body,resource,in_branch))=>{let run=decode(&body)?;
                    let norm=active_resource(c,"NORMALIZATION")?;
                    let valid=run["binding"]["version"]==revision(c)?.to_string() && run["binding"]["context"]["epoch"]==ctx.epoch &&
                        active_resource(c,"RULES")?==resource && run["binding"]["normalization"]==norm &&
                        digest("P0-RULES/1",&rules::resources(&norm))?==resource;
                    json!({"id":id,"state":if !in_branch{"HISTORICAL"}else if valid{"PUBLISHED"}else{"STALE"},"view":run["result"]})
                }
            })
        })
    }
}
pub(super) fn verify_job(
    c: &Connection,
    id: &str,
    status: &str,
    payload: &Value,
    ctx: &Value,
    version: i64,
) -> Result<()> {
    let row: Option<(String, String, String)> = c
        .query_row(
            "SELECT body,resource_digest,input_digest FROM clinical_run WHERE run_id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(db)?;
    if status != "PUBLISHED" {
        return if row.is_none()
            && matches!(
                status,
                "PENDING" | "STALE" | "FAILED" | "CANCELLED" | "INTERRUPTED"
            ) {
            Ok(())
        } else {
            Err(corrupt())
        };
    }
    let (raw, resource, input) = row.ok_or_else(corrupt)?;
    let body = decode(&raw)?;
    let b = &body["binding"];
    if b["job"] != id
        || b["context"] != *ctx
        || b["version"] != version.to_string()
        || b["resource"] != resource
        || digest("P0-RUN-INPUT/1", b)? != input
        || payload["input_digest"] != input
        || payload["resource"] != resource
    {
        return Err(corrupt());
    }
    let pack: String = c
        .query_row(
            "SELECT body FROM clinical_resource_set WHERE resource_digest=?1",
            [&resource],
            |r| r.get(0),
        )
        .map_err(db)?;
    let pack = decode(&pack)?;
    let selection = match pack["selection"].as_str() {
        Some(id) if id == rules::DailySelection::Candidate01.id() => rules::DailySelection::Candidate01,
        Some(id) if id == rules::DailySelection::Current.id() => rules::DailySelection::Current,
        _ => return Err(corrupt()),
    };
    if digest("P0-RULES/1", &pack)? != resource
        || pack != rules::resources_for(str_field(b, "normalization")?, selection)
    {
        return Err(corrupt());
    }
    let facts = facts(c, version)?;
    if canonical::value(&facts)? != b["facts"] {
        return Err(corrupt());
    }
    let recomputed = rules::replay(
        &facts,
        str_field(b, "clinical_day")?,
        str_field(b, "timezone")?,
        selection,
    )
    .map_err(|_| corrupt())?;
    if recomputed != body["result"] {
        return Err(corrupt());
    }
    let inputs = recomputed["inputs"].as_array().ok_or_else(corrupt)?;
    let count: i64 = c
        .query_row(
            "SELECT count(*) FROM clinical_run_input WHERE run_id=?1",
            [id],
            |r| r.get(0),
        )
        .map_err(db)?;
    if count as usize != inputs.len() {
        return Err(corrupt());
    }
    for input in inputs {
        let ok:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM clinical_run_input WHERE run_id=?1 AND observation_id=?2 AND revision=?3 AND disposition=?4 AND reason=?5)",
            params![id,str_field(input,"id")?,str_field(input,"revision")?,str_field(input,"disposition")?,str_field(input,"reason")?],|r|r.get(0)).map_err(db)?;
        if !ok {
            return Err(corrupt());
        }
    }
    Ok(())
}
