//! Engineering only. No new tables, synthetic provider pages, or permission flags.
//! Both inputs, their actual revisions and coverage come from one audited read.
use super::*;
use ptds_app::{
    commands::Receipt as FileReceipt,
    device_comparison::export::{self, SleepPair},
    ingest::ObservationData, official_oura, single_batch::LocalDays, source::Locator,
};

struct File {
    receipt: FileReceipt,
    bytes: Vec<u8>,
    digest: String,
    rows: Vec<(String, ObservationData)>,
}

fn current_file(c: &Connection, ctx: &Context, request: &str, selection:&Value) -> Result<Option<File>> {
    let data = c.query_row("SELECT r.body,s.original,s.content_sha256
        FROM receipt r JOIN confirmation f USING(request_id)
        JOIN source s ON s.source_id=json_extract(r.body,'$.source_id')
        WHERE r.request_id=?1 AND json_extract(f.body,'$.candidate.origin_kind')=?2
        AND json_extract(f.body,'$.operation')='SAVE' AND json_extract(f.body,'$.origin')='ENGINEERING'
        AND json_extract(f.body,'$.release_channel')='LOCAL_HOST_UI'
        AND json_extract(f.body,'$.synthetic_sleep_selection')=?4
        AND s.source_kind='CSV' AND s.availability='AVAILABLE'
        AND s.byte_length BETWEEN 1 AND ?3 AND length(s.original)=s.byte_length",
        params![request,official_oura::ORIGIN,MAX_RAW,selection.to_string()],
        |r| Ok((r.get::<_,String>(0)?,r.get::<_,Vec<u8>>(1)?,r.get::<_,String>(2)?)))
        .optional().map_err(db)?;
    let Some((body,bytes,digest)) = data else { return Ok(None) };
    let receipt: FileReceipt = serde_json::from_str(&body).map_err(|_| Error::new("STORAGE_CORRUPT"))?;
    if receipt.status != "COMMITTED" || receipt.request_id != request || receipt.space != ctx.space
        || receipt.principal != ctx.principal || receipt.branch_id != ctx.branch
        || receipt.observations.is_empty() || receipt.observations.len() > MAX_ROWS { return Ok(None); }
    // Any retraction or local correction invalidates this exact fixture. Never
    // compare the old raw line under the label of a newer local observation.
    let mut q = c.prepare("SELECT o.observation_id,o.row_json FROM observation o
        WHERE o.source_id=?1 AND o.revision=1 AND o.status='ACTIVE'
          AND NOT EXISTS(SELECT 1 FROM observation v WHERE v.observation_id=o.observation_id
                         AND v.revision>o.revision)
        ORDER BY o.record_ordinal LIMIT ?2").map_err(db)?;
    let mut cursor = q.query(params![receipt.source_id,MAX_ROWS as i64+1]).map_err(db)?;
    let mut rows = Vec::new();
    while let Some(r) = cursor.next().map_err(db)? {
        let id: String = r.get(0).map_err(db)?;
        let row = serde_json::from_str(&r.get::<_,String>(1).map_err(db)?)
            .map_err(|_|Error::new("STORAGE_CORRUPT"))?;
        if !receipt.observations.get(rows.len()).is_some_and(|v|
            v.observation_id == id && v.revision == "1") { return Ok(None); }
        rows.push((id,row));
    }
    if rows.len()!=receipt.observations.len() { return Ok(None); }
    Ok(Some(File {receipt,bytes,digest,rows}))
}

impl File {
    fn project(self, p: &SleepPair, period: &LocalDays, checks: &mut Vec<Receipt>)
        -> Option<Vec<cmp::Reading>>
    {
        if canonical::sha256(&self.bytes) != self.digest
            || self.bytes.split(|&b| b==b'\n').next()? != export::HEADER.as_bytes() { return None; }
        let (parsed,summary) = official_oura::inspect(self.bytes,"SYNTHETIC",period).ok()?;
        if summary.retained_rows!=self.rows.len() || parsed.rows.len()!=self.rows.len() { return None; }
        let mut points = Vec::new();
        let mut counts = BTreeMap::<String,u32>::new();
        let source = self.receipt.source_id;
        for ((id,row),mut expected) in self.rows.into_iter().zip(parsed.rows) {
            expected.locator_id = row.locator_id.clone();
            if row != expected || row.metric_id != cmp::SLEEP || row.unit!="s" { return None; }
            let Locator::OuraExportRow {span,vendor_day} = &row.location else { return None };
            let link = Link {
                brand:"OURA".into(), origin:source.clone(), source:source.clone(),
                source_sha256:self.digest.clone(), original:p.file.clone(), id, revision:1,
                vendor_id:None, version:None, day:vendor_day.clone(), metric:row.metric_id, unit:row.unit,
            };
            points.push(export::export_row(link,&parsed.bytes,span,&row.value,period,p)?);
            *counts.entry(vendor_day.clone()).or_default() += 1;
        }
        // Derived coverage of this one fully retained file, not a vendor sync
        // receipt. Never infer vendor emptiness on a date missing from the CSV.
        for (day,n) in counts {
            checks.push(Receipt {
                brand:"OURA".into(), origin:source.clone(), metric:cmp::SLEEP.into(), day,
                request:p.file.clone(), outcome:"SAVED".into(), received:Some(n),
                originals:vec![p.file.clone()], skipped:vec![], sleep_pages_complete:None,
            });
        }
        Some(points)
    }
}

// A successful foreground save must cover the actual reviewed interval. An
// existing grant, an earlier CHECK, or an arbitrary same-day page cannot stand in.
fn foreground(c:&Connection, ctx:&Context, p:&SleepPair, days:usize)->Result<bool> {
    let count: i64 = c.query_row("SELECT count(*) FROM day_sync_receipt d
        JOIN provider_receipt r ON r.request_id=d.request
        JOIN job j ON j.job_id=r.request_id
        JOIN access_event t ON t.seq=json_extract(j.payload,'$.terminal_audit_seq')
            AND t.scope=j.job_id AND t.operation='PROVIDER_COMMIT'
        WHERE d.request=?1 AND d.space=?2 AND d.principal=?3 AND d.branch=?4
        AND d.brand='WHOOP' AND d.metric='SLEEP.PERIOD_DURATION' AND d.zone=?5
        AND d.first_day=?6 AND d.last_day=?7 AND d.day BETWEEN ?6 AND ?7
        AND d.outcome IN ('SAVED','VENDOR_EMPTY')
        AND j.kind='PROVIDER_SYNC' AND j.state='COMMITTED'
        AND json_extract(r.body,'$.plan.nature')='SYNTHETIC'
        AND json_extract(r.body,'$.plan.window.start_day')=?6
        AND json_extract(r.body,'$.plan.window.end_day')=?7
        AND EXISTS (SELECT 1 FROM job g WHERE g.kind='PROVIDER_CONTROL'
            AND json_extract(g.payload,'$.operation')='GRANT_START'
            AND json_extract(g.payload,'$.foreground_save.request_id')=?1
            AND json_extract(g.context,'$.space')=?2 AND json_extract(g.context,'$.principal')=?3
            AND json_extract(g.context,'$.branch')=?4)",
        params![p.foreground,ctx.space,ctx.principal,ctx.branch,p.zone,p.from,p.until],
        |r|r.get(0)).map_err(db)?;
    Ok(count == days as i64)
}

impl Store {
    pub fn synthetic_sleep_comparison(&mut self, s:&Session, p:&SleepPair, clock:&dyn Clock)
        -> Result<Option<Value>>
    {
        if !self.scope().is_connect() || self.scope().is_production() { return Ok(None); }
        let ctx = self.context(s)?;
        let utc = clock.utc();
        let Ok(period) = LocalDays::select(&p.from,&p.until,clock) else { return Ok(None) };
        let Some(owner) = p.owner(&ctx,&utc,&period) else { return Ok(None) };
        let mut days = Vec::new();
        let mut d = ptds_app::provider_api::date(&p.from)?;
        loop {
            days.push(d.to_string());
            if days.last()==Some(&p.until) {break;}
            d=d.next_day().ok_or_else(incomplete)?;
        }
        let selection=crate::commit::sleep_selection(&period)?;
        let generation = data_version(&self.conn)?;
        let snapshot = self.audited(s,"PAGE","DEVICE_COMPARISON",&utc,|c|{
            let profile = crate::retirement::profile(c)?;
            if !crate::commit::synthetic_pair_profile(&profile)
            { return Ok(None); }
            let Some(file) = current_file(c,&ctx,&p.file,&selection)? else {return Ok(None)};
            let mut pages = Pages { bytes:file.bytes.len() as i64, ..Pages::default() };
            let checks = receipts(c,&ctx,&p.from,&p.until,&mut pages,Some(&p.foreground))?;
            if checks.len()!=days.len() || checks.iter().zip(&days).any(|(r,d)|r.day!=*d)
                || !foreground(c,&ctx,p,days.len())? {
                return Ok(None);
            }
            let saved = readings(c,&p.from,&p.until,&mut pages,Some(&p.foreground))?;
            Ok(Some((revision(c)?.to_string(),history_revision(c)?.to_string(),checks,saved,pages,file)))
        })?;
        let Some((revision,history,mut checks,saved,pages,file))=snapshot else {return Ok(None)};
        let docs=pages.decode(&mut checks)?;
        if checks.iter().any(|x|x.sleep_pages_complete!=Some(true) || !x.skipped.is_empty()) {
            return Ok(None);
        }
        let Some(mut points)=file.project(p,&period,&mut checks) else {return Ok(None)};
        let mut count=0;
        for doc in docs.values() {
            let Some(rows)=doc["records"].as_array() else {return Ok(None)};
            if rows.iter().any(|r|r["user_id"].as_i64()!=Some(p.page_subject)) { return Ok(None); }
            count+=rows.len();
        }
        if count==0 || count!=saved.len() {return Ok(None)}
        for row in saved {
            if row.link.original!=p.foreground
                || row.started.as_deref().and_then(|v|period.local_date(v).ok()).is_none()
                || row.ended.as_deref().and_then(|v|period.local_date(v).ok())!=Some(&row.link.day)
            { return Ok(None); }
            let doc=docs.get(&row.link.source);
            points.push(cmp::project(row,doc,Some(&p.binding)));
        }
        let Some(panel) = export::night_panel(&days, &mut points, &checks, owner) else {
            return Ok(None);
        };
        let mut view=json!({
            "revision":revision, "history":history, "mode":"ENGINEERING_SYNTHETIC",
            "left_source":"OURA_EXPORT","right_source":"WHOOP_FOREGROUND","zone":p.zone,
            "binding":canonical::sha256(&serde_json::to_vec(p).map_err(|_|incomplete())?),
            "expires_at":owner.expires_at(), "from":p.from, "until":p.until,
            "min_overlap_ms":cmp::MIN_OVERLAP_MS,"min_each_denominator":2,
            "night_summary":export::night_summary(&panel),"panels":[panel],
        });
        let bytes=serde_json::to_vec(&view).map_err(|_|incomplete())?;
        if bytes.len()>MAX_OUTPUT {return Err(incomplete())}
        view["snapshot"]=json!(canonical::sha256(&bytes));
        if self.context(s)?!=ctx || self.revision_for_confirmation()?!=revision
            || self.history_for_confirmation()?!=history || data_version(&self.conn)?!=generation
            || period.recheck(clock).is_err() || p.owner(&ctx,&clock.utc(),&period).is_none()
        { return Err(Error::new("STALE")); }
        Ok(Some(view))
    }
}
