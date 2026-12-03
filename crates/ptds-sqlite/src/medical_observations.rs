use super::*;
use ptds_app::{commands::ObservationRef, medical_adoption as adoption};
use rusqlite::OptionalExtension;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn invalid() -> Error {
    Error::new("MEDICAL_EVIDENCE_INVALID")
}
fn string<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().ok_or_else(invalid)
}
pub(super) fn verify_material(doc: &Value, p: &Value, m: &Value) -> Result<()> {
    let check = adoption::payload(
        doc,
        string(p, "label")?,
        p["original"].as_str(),
        p["previous"].as_str(),
        m,
    )?;
    if check != *p || m["schema"] != "P0-OBS/1" || text(m)?.len() > 16 * 1024 * 1024 {
        return Err(invalid());
    }
    let resources: ptds_medical_contract::ResourceSet =
        serde_json::from_value(m["resources"].clone()).map_err(|_| invalid())?;
    if resources.fingerprint().map_err(|_| invalid())? != string(m, "resource_digest")? {
        return Err(invalid());
    }
    let review: ptds_app::report::Review =
        serde_json::from_value(m["review"].clone()).map_err(|_| invalid())?;
    ptds_app::report::validate_review(doc, &review)?;
    let mut keys = BTreeSet::new();
    let mut manual = 0;
    for item in m["observations"].as_array().ok_or_else(invalid)? {
        let key = string(item, "item_key")?;
        let value: ptds_medical_contract::TypedValue =
            serde_json::from_value(item["typed"].clone()).map_err(|_| invalid())?;
        value.validate().map_err(|_| invalid())?;
        let withdrawal = item["status"] == "RETRACTED";
        if !keys.insert((key, string(&item["typed"], "metric_id")?))
            || (!withdrawal && item["status"] != "ACTIVE")
        {
            return Err(invalid());
        }
        if withdrawal {
            if p["original"].as_str().is_none() || item["prior_revision"].as_str().is_none() {
                return Err(invalid());
            }
            if !value.metric_id.is_numeric() {
                manual += 1;
            }
            continue;
        }
        if value.metric_id.is_numeric() {
            let raw = doc["rows"]
                .as_array()
                .and_then(|rs| rs.iter().find(|r| r["key"] == key))
                .ok_or_else(invalid)?;
            let edited = review
                .rows
                .iter()
                .find(|r| r.key == key && r.included)
                .ok_or_else(invalid)?;
            let row = &item["row"];
            if item["kind"] != "REPORT_ROW"
                || row["row_key"] != key
                || row["review_status"] != "REVIEWED"
                || raw["fields"] != row["raw_fields"]
                || raw["box"] != row["location"]["box"]
                || raw["page"] != row["location"]["page"]
                || canonical::value(&edited.fields)? != row["reviewed_fields"]
                || row["clinical_time"] != item["clinical_time"]
                || item["typed"] != item["choice"]["typed_value"]
                || item["unit"] != item["choice"]["conversion"]["canonical_unit"]
            {
                return Err(invalid());
            }
        } else {
            manual += 1;
            let day = string(&item["clinical_time"], "value")?;
            ptds_app::provider_api::date(day)?;
            if item["kind"] != "MANUAL"
                || key != format!("{}:{day}", string(&item["typed"], "metric_id")?)
            {
                return Err(invalid());
            }
        }
    }
    if manual > 9 || keys.len() - manual > 256 {
        return Err(invalid());
    }
    Ok(())
}
fn semantics(item: &Value, resource: &Value) -> Result<String> {
    let mut stable = item.clone();
    stable
        .as_object_mut()
        .ok_or_else(invalid)?
        .remove("candidate_key");
    adoption::digest("P0-SEMANTICS/1", &json!([resource, stable]))
}
pub(super) fn insert(
    c: &Transaction,
    original: &str,
    transcript: &str,
    request: &str,
    m: &Value,
) -> Result<Vec<ObservationRef>> {
    c.execute(
        "INSERT OR IGNORE INTO clinical_report_revision VALUES(?1,?2)",
        params![original, transcript],
    )
    .map_err(db)?;
    let resource = string(m, "resource_digest")?;
    c.execute(
        "INSERT OR IGNORE INTO clinical_resource_set VALUES(?1,?2)",
        params![resource, text(&m["resources"])?],
    )
    .map_err(db)?;
    c.execute(
        "INSERT OR IGNORE INTO clinical_active_resources VALUES('NORMALIZATION',?1)",
        [resource],
    )
    .map_err(db)?;
    let active:String=c.query_row("SELECT resource_digest FROM clinical_active_resources WHERE resource_slot='NORMALIZATION'",[],|r|r.get(0)).map_err(db)?;
    if active != resource {
        return Err(Error::new("RESOURCE_CHANGED"));
    }
    let mut refs = vec![];
    for item in m["observations"].as_array().ok_or_else(invalid)? {
        let key = string(item, "item_key")?;
        let metric = string(&item["typed"], "metric_id")?;
        let kind = string(item, "kind")?;
        let report = kind == "REPORT_ROW";
        let id = adoption::digest("P0-OBS-ID/1", &json!([original, key, metric]))?[..32].to_owned();
        let semantic = semantics(item, &m["resource_digest"])?;
        let old:Option<(i64,String)>=c.query_row("SELECT revision,semantic_digest FROM clinical_observation_version WHERE observation_id=?1 ORDER BY revision DESC LIMIT 1",
            [&id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;
        if item["status"] == "RETRACTED" && old.as_ref().is_none_or(|(_, h)| h != &semantic) {
            let Some((prior, _)) = old.as_ref() else {
                return Err(invalid());
            };
            if item["prior_revision"] != prior.to_string() {
                return Err(Error::new("VERSION_CONFLICT"));
            }
            let (status,body):(String,String)=c.query_row("SELECT status,body FROM clinical_observation_version WHERE observation_id=?1 AND revision=?2",params![id,prior],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
            let mut previous = decode(&body)?;
            previous["status"] = json!("RETRACTED");
            previous["prior_revision"] = json!(prior.to_string());
            if status != "ACTIVE" || previous != *item {
                return Err(invalid());
            }
        }
        let rev = if let Some((n, _)) = old.as_ref().filter(|(_, hash)| hash == &semantic) {
            *n
        } else {
            let before = old.as_ref().map(|(n, _)| *n);
            if before.map(|n| n.to_string()).as_deref() != m["expected"][&id].as_str() {
                return Err(Error::new("VERSION_CONFLICT"));
            }
            let next = before.unwrap_or(0) + 1;
            c.execute("INSERT INTO clinical_observation_version VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                params![id,next,before,request,kind,report.then_some(original),report.then_some(transcript),key,metric,semantic,string(item,"status")?,text(item)?]).map_err(db)?;
            next
        };
        c.execute(
            "INSERT INTO clinical_receipt_observation VALUES(?1,?2,?3)",
            params![request, id, rev],
        )
        .map_err(db)?;
        refs.push(ObservationRef {
            observation_id: id,
            revision: rev.to_string(),
        });
    }
    Ok(refs)
}
pub(super) fn verify_refs(
    c: &Connection,
    r: &ptds_app::commands::Receipt,
    m: &Value,
) -> Result<()> {
    let items = m["observations"].as_array().ok_or_else(invalid)?;
    let count: i64 = c
        .query_row(
            "SELECT count(*) FROM clinical_receipt_observation WHERE request_id=?1",
            [&r.request_id],
            |row| row.get(0),
        )
        .map_err(db)?;
    if items.len() != r.observations.len() || count != items.len() as i64 {
        return Err(invalid());
    }
    for (item, link) in items.iter().zip(&r.observations) {
        let original = r.source_id.as_str();
        let expected = adoption::digest(
            "P0-OBS-ID/1",
            &json!([original, item["item_key"], item["typed"]["metric_id"]]),
        )?;
        if expected[..32] != link.observation_id {
            return Err(invalid());
        }
        let (body,hash):(String,String)=c.query_row("SELECT v.body,v.semantic_digest FROM clinical_receipt_observation l JOIN clinical_observation_version v USING(observation_id,revision)
            WHERE l.request_id=?1 AND l.observation_id=?2 AND l.revision=?3",params![r.request_id,link.observation_id,link.revision],|row|Ok((row.get(0)?,row.get(1)?))).map_err(db)?;
        if hash != semantics(item, &m["resource_digest"])?
            || hash != semantics(&decode(&body)?, &m["resource_digest"])?
        {
            return Err(invalid());
        }
    }
    Ok(())
}
pub(super) fn list(c: &Connection, original: &str) -> Result<Vec<Value>> {
    if !super::medical_schema::enabled(c)? {
        return Ok(vec![]);
    }
    let mut q=c.prepare("SELECT DISTINCT v.observation_id,v.revision,v.confirmation_id,v.transcription_id,v.body FROM clinical_observation_version v
      JOIN clinical_receipt_observation l USING(observation_id,revision) JOIN receipt r ON r.request_id=l.request_id
      WHERE json_extract(r.body,'$.source_id')=?1 ORDER BY v.observation_id,v.revision").map_err(db)?;
    let mut cursor = q.query([original]).map_err(db)?;
    let mut out = vec![];
    while let Some(row) = cursor.next().map_err(db)? {
        let body: String = row.get(4).map_err(db)?;
        out.push(json!({"id":row.get::<_,String>(0).map_err(db)?,"revision":row.get::<_,i64>(1).map_err(db)?.to_string(),
            "confirmation":row.get::<_,String>(2).map_err(db)?,"transcription":row.get::<_,Option<String>>(3).map_err(db)?,"item":decode(&body)?}));
    }
    Ok(out)
}
