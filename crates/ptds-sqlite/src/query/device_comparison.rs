//! One audited snapshot for eligibility, selected version, raw links and denominators.
//! No schema, permission, connection or source mutation. The normal read audit is retained.
use super::{trends::CURRENT_POINTS, *};
use ptds_app::device_comparison::{self as cmp, Binding, Link, Receipt, Saved};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

#[cfg(feature = "file-engineering")]
mod export;

const MAX_ROWS: usize = 2048;
const MAX_RAW: i64 = 24 * 1024 * 1024;
const MAX_OUTPUT: usize = 800 * 1024;

fn incomplete() -> Error { Error::new("COMPARISON_LIMIT") }
fn data_version(c: &Connection) -> Result<i64> {
    c.query_row("PRAGMA data_version", [], |r| r.get(0)).map_err(db)
}

#[derive(Default)]
struct Pages {
    saved: BTreeMap<String,(String,Vec<u8>)>,
    sleep_sources: BTreeMap<String,Option<Vec<String>>>,
    bytes: i64,
}
impl Pages {
    fn load<'a>(&'a mut self, c: &Connection, id: &str) -> Result<Option<&'a str>> {
        if !self.saved.contains_key(id) {
            let n: Option<i64> = c.query_row("SELECT length(original) FROM source WHERE source_id=?1
                AND source_kind='PROVIDER_API' AND availability='AVAILABLE' AND original IS NOT NULL",
                [id], |r| r.get(0)).optional().map_err(db)?;
            let Some(n) = n else { return Ok(None) };
            self.bytes += n;
            if self.bytes > MAX_RAW || self.saved.len() >= MAX_ROWS { return Err(incomplete()); }
            let row=c.query_row(
                "SELECT content_sha256,original FROM source WHERE source_id=?1", [id],
                |r| Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
            self.saved.insert(id.into(), row);
        }
        Ok(self.saved.get(id).map(|(hash,_)| hash.as_str()))
    }

    fn retain_sleep(&mut self, c:&Connection, r:&Receipt) -> Result<()> {
        if self.sleep_sources.contains_key(&r.request) { return Ok(()); }
        // Follow the committed page list, including pages where no observation
        // was projected. An inner join could silently drop an unavailable page.
        let mut query=c.prepare("SELECT j.value,json_extract(p.body,'$.provider'),
            json_extract(p.body,'$.collection'),json_extract(p.body,'$.sha256')
            FROM provider_receipt x, json_each(x.body,'$.sources') j
            LEFT JOIN provider_page p ON p.source_id=j.value AND p.request_id=x.request_id
            WHERE x.request_id=?1 AND json_extract(x.body,'$.state')='COMMITTED'
            AND json_extract(x.body,'$.plan.connection_id')=?2 ORDER BY j.key LIMIT ?3").map_err(db)?;
        let mut rows=query.query(params![r.request,r.origin,MAX_ROWS as i64+1]).map_err(db)?;
        let mut seen=BTreeSet::new();
        let mut ids=Vec::new();
        let mut complete=true;
        while let Some(row)=rows.next().map_err(db)? {
            if seen.len()==MAX_ROWS { return Err(incomplete()); }
            let id:String=row.get(0).map_err(db)?;
            let opt=|n:usize|row.get::<_,Option<String>>(n).map_err(db);
            if !seen.insert(id.clone()) || opt(1)?.as_deref()!=Some("WHOOP") {
                complete=false;
                break;
            }
            if opt(2)?.as_deref()!=Some("sleep") { continue; }
            let Some(digest)=self.load(c,&id)? else { complete=false;break };
            if opt(3)?.as_deref()!=Some(digest) { return Err(Error::new("SOURCE_INTEGRITY")); }
            ids.push(id);
        }
        let entry=(complete && !ids.is_empty()).then_some(ids);
        self.sleep_sources.insert(r.request.clone(),entry);
        Ok(())
    }

    fn decode(self, checks:&mut [Receipt])->Result<BTreeMap<String,Value>> {
        let mut docs=BTreeMap::new();
        let mut digests=BTreeMap::new();
        for (id,(hash,raw)) in self.saved {
            if canonical::sha256(&raw)!=hash {return Err(Error::new("SOURCE_INTEGRITY"));}
            let doc=serde_json::from_slice(&raw).map_err(|_|Error::new("SOURCE_FIELD_FORMAT"))?;
            digests.insert(id.clone(),hash);
            docs.insert(id,doc);
        }
        let mut skipped = BTreeMap::new();
        let mut complete = BTreeSet::new();
        for (request, sources) in self.sleep_sources {
            let Some(ids)=sources else {continue};
            let mut valid=true;
            // Old saves may predate the fetch-side check. Scope to this exact request.
            let mut seen=BTreeSet::new();
            for id in ids {
                let Some(rows)=docs.get(&id).and_then(|doc|cmp::skipped(doc,&id)) else {
                    valid=false;
                    continue;
                };
                if let Some(records)=docs[&id]["records"].as_array() {
                    for r in records {
                        if !r["id"].as_str().is_some_and(|s| seen.insert(s.to_ascii_lowercase())) {
                            valid=false;
                        }
                    }
                }
                for mut row in rows {
                    row.source_sha256=digests[&id].clone();
                    skipped.entry((request.clone(),row.day.clone())).or_insert_with(Vec::new).push(row);
                }
            }
            if valid {complete.insert(request);}
        }
        for r in checks.iter_mut().filter(|r|r.brand=="WHOOP") {
            r.sleep_pages_complete=Some(complete.contains(&r.request));
            r.skipped=skipped.remove(&(r.request.clone(),r.day.clone())).unwrap_or_default();
        }
        Ok(docs)
    }
}

fn receipts(c: &Connection, ctx: &Context, start: &str, end: &str, pages: &mut Pages, foreground: Option<&str>)
    -> Result<Vec<Receipt>>
{
    let mut out = Vec::new();
    if !c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema
        WHERE name='day_sync_receipt' AND type='table')", [], |r| r.get::<_,bool>(0)).map_err(db)? {
        return Ok(out);
    }
    // Same ordering as day_receipts, including equal-clock attempts.
    let mut stmt = c.prepare("WITH ranked AS (
        SELECT brand,connection,metric,day,request,outcome,received,originals,
          row_number() OVER (PARTITION BY brand,connection,metric,day ORDER BY attempted DESC,rowid DESC) AS rn
        FROM day_sync_receipt WHERE space=?1 AND principal=?2 AND branch=?3 AND day BETWEEN ?4 AND ?5
          AND ((brand IN ('OURA','WHOOP') AND metric='SLEEP.PERIOD_DURATION')
            OR (brand IN ('OURA','GARMIN') AND metric='ACTIVITY.STEPS')))
        SELECT brand,connection,metric,day,request,outcome,received,originals FROM ranked
        WHERE rn=1 AND (?7 IS NULL OR (brand='WHOOP' AND request=?7)) ORDER BY day,brand,connection,metric LIMIT ?6").map_err(db)?;
    let mut rows = stmt.query(params![ctx.space,ctx.principal,ctx.branch,start,end,MAX_ROWS as i64+1,foreground]).map_err(db)?;
    while let Some(row) = rows.next().map_err(db)? {
        if out.len() == MAX_ROWS { return Err(incomplete()); }
        let r = Receipt {
            brand: row.get(0).map_err(db)?, origin: row.get(1).map_err(db)?,
            metric: row.get(2).map_err(db)?, day: row.get(3).map_err(db)?,
            request: row.get(4).map_err(db)?, outcome: row.get(5).map_err(db)?,
            received: row.get(6).map_err(db)?,
            originals: serde_json::from_str(&row.get::<_,String>(7).map_err(db)?)
                .map_err(|_| Error::new("STORAGE_CORRUPT"))?,
            skipped: Vec::new(), sleep_pages_complete: None,
        };
        if r.brand == "WHOOP" { pages.retain_sleep(c,&r)?; }
        out.push(r);
    }
    Ok(out)
}

fn readings(c: &Connection, start: &str, end: &str, pages: &mut Pages, foreground: Option<&str>)
    -> Result<Vec<Saved>>
{
    let sql = format!("{CURRENT_POINTS}
        SELECT p.kind,p.origin,p.metric,p.unit,p.id,p.revision,p.day,p.value_state,p.value,
               p.episode,p.started,p.ended,o.source_id,
               coalesce(json_extract(o.row_json,'$.location.fetch_request_id'),v.request_id),
               v.vendor_id,v.content_version,json_extract(o.row_json,'$.location.location.json_pointer'),
               json_extract(o.row_json,'$.nature'),json_extract(o.row_json,'$.location.type'),
               json_extract(o.row_json,'$.location.location.response_sha256')
        FROM current_points p JOIN observation o ON p.id=o.observation_id AND p.revision=o.revision
        LEFT JOIN provider_version v ON p.id=v.observation_id AND p.revision=v.revision AND p.origin=v.connection_id
        WHERE p.day BETWEEN ?1 AND ?2 AND p.record_kind!='SNAPSHOT'
          AND ((p.kind IN ('OURA_API','WHOOP_API') AND p.metric='SLEEP.PERIOD_DURATION')
            OR (p.kind IN ('OURA_API','GARMIN_PERSONAL_API') AND p.metric='ACTIVITY.STEPS'))
          AND (?4 IS NULL OR (p.kind='WHOOP_API' AND v.request_id=?4))
        ORDER BY p.day,p.kind,p.origin,p.metric,p.id LIMIT ?3");
    let mut stmt = c.prepare(&sql).map_err(db)?;
    let mut rows = stmt.query(params![start,end,MAX_ROWS as i64+1,foreground]).map_err(db)?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().map_err(db)? {
        if out.len() == MAX_ROWS { return Err(incomplete()); }
        let string = |i: usize| row.get::<_,String>(i).map_err(db);
        let optional = |i: usize| row.get::<_,Option<String>>(i).map_err(db);
        if string(17)? != "SYNTHETIC" { return Err(Error::new("SOURCE_NOT_ADMITTED")); }
        let brand = match string(0)?.as_str() {
            "OURA_API" => "OURA", "WHOOP_API" => "WHOOP", "GARMIN_PERSONAL_API" => "GARMIN",
            _ => return Err(Error::new("SOURCE_NOT_ADMITTED")),
        };
        let source = string(12)?;
        let retained = match string(18)?.as_str() {
            "PROVIDER_JSON" | "GARMIN_PERSONAL_DAY" => pages.load(c,&source)?,
            _ => None, // a minimal Oura measurement is not complete sleep evidence
        };
        let sha = retained.unwrap_or_default().to_owned();
        if retained.is_some() && brand != "GARMIN" && optional(19)?.as_deref() != Some(&sha) {
            return Err(Error::new("SOURCE_INTEGRITY"));
        }
        let link = Link {
            brand: brand.into(), origin: string(1)?, source, source_sha256: sha,
            original: optional(13)?.ok_or(Error::new("NOT_FOUND"))?,
            vendor_id: optional(14)?, version: optional(15)?,
            id: string(4)?, revision: row.get(5).map_err(db)?, day: string(6)?,
            metric: string(2)?, unit: string(3)?,
        };
        opaque(&link.id)?;
        opaque(&link.original)?;
        if link.revision == 0 { return Err(Error::new("STORAGE_CORRUPT")); }
        out.push(Saved {
            link, exact: string(7)? == "EXACT", value: optional(8)?, episode: optional(9)?,
            started: optional(10)?, ended: optional(11)?, path: optional(16)?,
        });
    }
    Ok(out)
}

impl Store {
    /// This read is intentionally unavailable to production and non-Connect spaces.
    /// An optional engineering fixture identifies synthetic records, never grants a read.
    pub fn device_comparison(&mut self, s: &Session, day: &str, span: u64,
                             proof: Option<&Binding>, utc: &str) -> Result<Option<Value>> {
        if self.scope().is_production() || !self.scope().is_connect() { return Ok(None); }
        let context = self.context(s)?;
        if !matches!(span, 7 | 14 | 30) { return Err(Error::new("INVALID_QUERY")); }
        let mut last = ptds_app::provider_api::date(day)?;
        let mut days = vec![last.to_string()];
        for _ in 1..span {
            last = last.previous_day().ok_or(Error::new("INVALID_DATE"))?;
            days.push(last.to_string());
        }
        days.reverse();
        let owner = proof.and_then(|p| p.current(&context,utc));
        let witness = owner.as_ref().map(|o| o.binding());
        let generation = data_version(&self.conn)?;
        let snapshot = self.audited(s,"PAGE","DEVICE_COMPARISON",utc,|c| {
            let profile = crate::retirement::profile(c)?;
            if profile.is_production() || profile.nature != "SYNTHETIC" || profile.is_connection_only() {
                return Ok(None);
            }
            let mut pages = Pages::default();
            let checks = receipts(c,&context,&days[0],day,&mut pages,None)?;
            let saved = readings(c,&days[0],day,&mut pages,None)?;
            if saved.is_empty() && checks.is_empty() { return Ok(None); }
            Ok(Some((revision(c)?.to_string(),history_revision(c)?.to_string(),checks,saved,pages)))
        })?;
        let Some((revision, history, mut checks, saved, pages)) = snapshot else { return Ok(None) };

        // The read and mandatory audit have finished. No SQLite lock during
        // unit conversion, matching, aggregation or serialization.
        let docs = pages.decode(&mut checks)?;
        let points: Vec<_> = saved.into_iter().map(|item| {
            let page = docs.get(&item.link.source);
            cmp::project(item,page,witness)
        }).collect();
        let panels = cmp::compare(&days,&points,&checks,owner).ok_or_else(incomplete)?;
        let mut view = json!({
            "revision": revision, "history": history,
            "binding": owner.and_then(|o|o.fingerprint()),
            "expires_at": owner.as_ref().map(|o|o.expires_at()),
            "mode": "ENGINEERING_SYNTHETIC", "from": days[0], "until": day,
            "min_overlap_ms": cmp::MIN_OVERLAP_MS, "min_each_denominator": 2, "panels": panels,
        });
        let bytes = serde_json::to_vec(&view).map_err(|_| incomplete())?;
        if bytes.len() > MAX_OUTPUT { return Err(incomplete()); }
        view["snapshot"] = json!(canonical::sha256(&bytes));
        // Recheck the exact read before publishing. The exclusive owner cannot
        // write through &mut self mid-computation. data_version also covers
        // receipt-only commits from a different connection.
        if self.context(s)? != context || self.revision_for_confirmation()? != revision
            || self.history_for_confirmation()? != history || data_version(&self.conn)? != generation {
            return Err(Error::new("STALE"));
        }
        Ok(Some(view))
    }
}
