mod history;
mod device_catalog;
mod device_comparison;
mod trends;
pub use history::HistoryCursor;
use crate::*;
use ptds_app::{
    access::Action,
    commands::{Receipt, StoredObservation},
    compute::{Run, Snapshot},
    ports::{Clock, Ids},
};
use rusqlite::OptionalExtension;
use serde_json::Value;
#[derive(Debug)]
pub struct Source {
    pub metadata: serde_json::Value,
    pub original: Option<Vec<u8>>,
}
pub struct Maintenance {
    pub(crate) id: String,
    pub(crate) context: Context,
    pub(crate) snapshot: i64,
    pub(crate) cutoff: i64,
    pub(crate) history: i64,
    pub(crate) branch: String,
    pub(crate) sets: Value,
    pub(crate) format: String,
    pub(crate) target: String,
}
impl Maintenance {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn snapshot(&self) -> String {
        self.snapshot.to_string()
    }
    pub fn cutoff(&self) -> String {
        self.cutoff.to_string()
    }
    pub fn format(&self) -> &str {
        &self.format
    }
    pub fn target(&self) -> &str {
        &self.target
    }
}
const OBS_COLUMNS: &str =
    "o.observation_id,o.revision,o.source_id,o.status,o.previous_revision,o.recorded_at,o.row_json";
// Only observe the confirmed exact target. Do not execute/retry an operation or
// trust a caller-supplied path. A matching manifest is evidence of a possible
// release, never proof that the final durable job update succeeded.
fn maintenance_target(
    scope: &HostStorageScope,
    target: &str,
    id: &str,
    format: &Value,
    context: &Value,
) -> &'static str {
    let inspect = || -> Result<&'static str> {
        let path = std::path::Path::new(target);
        let kind = if format == "BACKUP" {
            "backups"
        } else {
            "exports"
        };
        if path.parent() != Some(scope.root().join(kind).as_path()) {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        scope.directory(path, true)?;
        match std::fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok("ABSENT"),
            Err(_) => return Err(Error::new("STORAGE_IO")),
            Ok(m) if !m.is_dir() || m.file_type().is_symlink() => return Ok("UNVERIFIED_TARGET"),
            Ok(_) => {}
        }
        scope.directory(path, false)?;
        let manifest = path.join("manifest.json");
        recovery::regular(&manifest)?;
        if std::fs::metadata(&manifest).map_err(recovery::io)?.len() > ptds_app::export::MAX_PACKAGE
        {
            return Ok("UNVERIFIED_TARGET");
        }
        let m = canonical::parse(&std::fs::read(manifest).map_err(recovery::io)?)?;
        let expected =
            ptds_app::export::format_label(format.as_str().unwrap_or(""), &SCHEMA.to_string())?;
        Ok(
            if m["package_id"] == id
                && m["space_id"] == context["space"]
                && m["principal_id"] == context["principal"]
                && m["format"] == expected
            {
                "MATCHING_MANIFEST"
            } else {
                "UNVERIFIED_TARGET"
            },
        )
    };
    inspect().unwrap_or("UNVERIFIED_TARGET")
}
type ObservationTuple = (String, i64, String, String, Option<i64>, String, String);
fn observation(r: &rusqlite::Row<'_>) -> rusqlite::Result<ObservationTuple> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
    ))
}
fn unpack(row: ObservationTuple) -> Result<StoredObservation> {
    let (id, revision, source, status, previous, utc, body) = row;
    Ok(StoredObservation {
        observation_id: id,
        revision: revision.to_string(),
        source_id: source,
        status,
        previous_revision: previous.map(|x| x.to_string()),
        recorded_at: utc,
        row: serde_json::from_value(decode(&body)?).map_err(|_| Error::new("STORAGE_CORRUPT"))?,
    })
}
pub(crate) fn load_one(conn: &Connection, id: &str) -> Result<Option<StoredObservation>> {
    conn.query_row(&format!("SELECT {OBS_COLUMNS} FROM observation o WHERE observation_id=?1 ORDER BY revision DESC LIMIT 1"),[id],observation).optional().map_err(db)?.map(unpack).transpose()
}
fn load_page(
    conn: &Connection,
    offset: u64,
    current: bool,
    limit: usize,
) -> Result<Vec<StoredObservation>> {
    let filter = if current {
        "WHERE o.revision=(SELECT max(v.revision) FROM observation v WHERE v.observation_id=o.observation_id)"
    } else {
        ""
    };
    let mut q=conn.prepare(&format!("SELECT {OBS_COLUMNS} FROM observation o {filter} ORDER BY o.observation_id,o.revision LIMIT ?1 OFFSET ?2")).map_err(db)?;
    q.query_map(
        params![
            limit as i64,
            i64::try_from(offset).map_err(|_| Error::new("LIMIT_EXCEEDED"))?
        ],
        observation,
    )
    .map_err(db)?
    .map(|r| unpack(r.map_err(db)?))
    .collect()
}
fn original_id(conn: &Connection, id: &str) -> Result<String> {
    conn.query_row("SELECT coalesce((SELECT json_extract(body,'$.candidate.original.original_id') FROM confirmation WHERE json_extract(body,'$.source')=?1),?1)",[id],|r|r.get(0)).map_err(db)
}
fn source(conn: &Connection, id: &str) -> Result<Source> {
    opaque(id)?;
    let data=conn.query_row("SELECT source_kind,content_sha256,byte_length,original,availability,locations,bom,replaces_source,recorded_at FROM source WHERE source_id=?1",[id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?,r.get::<_,Option<Vec<u8>>>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?,r.get::<_,bool>(6)?,r.get::<_,Option<String>>(7)?,r.get::<_,String>(8)?))).optional().map_err(db)?.ok_or_else(||Error::new("SOURCE_UNAVAILABLE"))?;
    let (kind, hash, len, bytes, availability, loc, bom, replaces, utc) = data;
    if let Some(ref b) = bytes
        && (b.len() as i64 != len || canonical::sha256(b) != hash)
    {
        return Err(Error::new("SOURCE_INTEGRITY_ERROR"));
    }
    let original_id = original_id(conn, id)?;
    let location=decode(&loc)?;
    let mut metadata=serde_json::json!({"source_id":id,"original_id":original_id,"source_kind":kind,"content_sha256":hash,"byte_length":len.to_string(),"availability":availability,"unavailable_reason":if availability=="UNAVAILABLE"{Some("ORIGINAL_UNAVAILABLE")}else{None},"locations":location["coordinates"],"locator_ids":location["ids"],"bom":bom,"replaces_source":replaces,"recorded_at":utc});
    if location["format"]==ptds_app::report::FORMAT {
        ptds_app::report::validate_draft(&location)?;
        metadata["report"]=location;
    }
    Ok(Source {metadata,original:bytes})
}
fn source_for_review(conn: &Connection, id: &str) -> Result<Source> {
    let mut result = source(conn, id)?;
    // Full source commit trace is released under the same SOURCE audit, never an unaudited UI query.
    let mut statement=conn.prepare("SELECT r.body,c.body FROM receipt r JOIN confirmation c USING(request_id) WHERE json_extract(r.body,'$.source_id')=?1 ORDER BY r.request_id").map_err(db)?;
    let mut commits = Vec::new();
    let mut size = 0usize;
    for row in statement
        .query_map([id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(db)?
    {
        let (receipt, confirmation) = row.map_err(db)?;
        size = size
            .checked_add(receipt.len() + confirmation.len())
            .ok_or_else(|| Error::new("LIMIT_EXCEEDED"))?;
        if size > 8 * 1024 * 1024 {
            return Err(Error::new("LIMIT_EXCEEDED"));
        }
        commits.push(
            serde_json::json!({"receipt":decode(&receipt)?,"confirmation":decode(&confirmation)?}),
        );
    }
    result.metadata["commits"] = Value::Array(commits);
    let trace:Option<(String,String,String,String)>=conn.query_row("SELECT e.body,i.body,r.body,h.body FROM ingest_event e JOIN batch_intent i ON e.batch_id=i.request_id JOIN batch_receipt r ON r.request_id=i.request_id JOIN grant_history h ON h.grant_id=i.grant_id AND h.revision=i.grant_revision WHERE e.source_id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(db)?;
    if let Some((event, intent, receipt, grant)) = trace {
        result.metadata["continuous_ingest"] = serde_json::json!({"event":decode(&event)?,"intent":decode(&intent)?,"receipt":decode(&receipt)?,"grant_revision":decode(&grant)?});
    }
    if let Some(page) = conn
        .query_row(
            "SELECT body FROM provider_page WHERE source_id=?1",
            [id],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db)?
    {
        let page = decode(&page)?;
        let request = page["request_id"]
            .as_str()
            .ok_or_else(|| Error::new("PROVIDER_HISTORY"))?;
        let receipt: String = conn
            .query_row(
                "SELECT body FROM provider_receipt WHERE request_id=?1",
                [request],
                |r| r.get(0),
            )
            .map_err(db)?;
        result.metadata["provider_ingest"] =
            serde_json::json!({"page":page,"receipt":decode(&receipt)?});
    }
    Ok(result)
}

impl Store {
    /// The exact request and "latest" share one local, scoped and audited read.
    /// Never use the most recent file as a fallback for an unknown number.
    pub fn official_file_lookup(&mut self, s: &Session, request: Option<&str>, utc: &str)
        -> Result<Option<Receipt>>
    {
        if let Some(id) = request { opaque(id)?; }
        let ctx = s.context()?;
        self.audited(s, "RECEIPT", "OWNER_OURA_EXPORT", utc, |c| {
            let row: Option<String> = c.query_row(
                "SELECT r.body FROM receipt r JOIN confirmation f ON f.request_id=r.request_id
                 WHERE json_extract(f.body,'$.candidate.origin_kind')=?1
                   AND json_extract(r.body,'$.space')=?2 AND json_extract(r.body,'$.principal')=?3
                   AND json_extract(r.body,'$.branch_id')=?4 AND (?5 IS NULL OR r.request_id=?5)
                 ORDER BY CAST(json_extract(r.body,'$.data_revision') AS INTEGER) DESC LIMIT 1",
                params![ptds_app::official_oura::ORIGIN,ctx.space,ctx.principal,ctx.branch,request],
                |r| r.get(0)).optional().map_err(db)?;
            row.map(|v| serde_json::from_str(&v).map_err(|_| Error::new("STORAGE_CORRUPT"))).transpose()
        })
    }

    /// A foreground SAVE already has its own durable number before the first
    /// page. It need not have a receipt yet. Never substitute a grant/token ID.
    pub fn foreground_sleep_request(&mut self, s: &Session, request: Option<&str>, utc: &str)
        -> Result<Option<String>>
    {
        if let Some(id) = request { opaque(id)?; }
        let ctx = s.context()?;
        self.audited(s, "PAGE", "WHOOP_SLEEP_RECEIPTS", utc, |c| {
            c.query_row(
                "SELECT json_extract(payload,'$.foreground_save.request_id') FROM job
                 WHERE kind='PROVIDER_CONTROL' AND json_extract(payload,'$.operation')='GRANT_START'
                   AND json_extract(context,'$.space')=?1 AND json_extract(context,'$.principal')=?2
                   AND json_extract(context,'$.branch')=?3
                   AND json_type(payload,'$.foreground_save.request_id')='text'
                   AND (?4 IS NULL OR json_extract(payload,'$.foreground_save.request_id')=?4)
                 ORDER BY audit_seq DESC LIMIT 1",
                params![ctx.space,ctx.principal,ctx.branch,request], |r| r.get(0)).optional().map_err(db)
        })
    }

    /// Offline source navigation. A TOKEN receipt or a save from a different provider cannot enter this list.
    pub fn whoop_sleep_saves(&mut self, session: &Session, request: Option<&str>, utc: &str) -> Result<Value> {
        let mut result = self.whoop_sleep_history_view(session, request, None, utc)?;
        Ok(result["receipts"].take())
    }

    /// Space history can include disconnected accounts. The card's last success
    /// belongs only to its current connection. Read both from one audited snapshot.
    pub fn whoop_sleep_history_view(&mut self, session: &Session, request: Option<&str>,
        current_connection: Option<&str>, utc: &str) -> Result<Value> {
        if let Some(id) = request { opaque(id)?; }
        if let Some(id) = current_connection { opaque(id)?; }
        let ctx = session.context()?;
        self.audited(session, "PAGE", "WHOOP_SLEEP_RECEIPTS", utc, |conn| {
            let mut stmt = conn.prepare("SELECT j.job_id,t.recorded_at,json_array_length(r.body,'$.observations')
                FROM job j JOIN provider_receipt r ON r.request_id=j.job_id
                JOIN access_event t ON t.seq=json_extract(j.payload,'$.terminal_audit_seq') AND t.scope=j.job_id AND t.operation='PROVIDER_COMMIT'
                WHERE j.kind='PROVIDER_SYNC' AND j.state='COMMITTED' AND json_extract(j.context,'$.space')=?1
                AND json_extract(j.context,'$.principal')=?2 AND json_extract(j.context,'$.branch')=?3
                AND (?4 IS NULL OR j.job_id=?4)
                AND (?5 IS NULL OR json_extract(j.payload,'$.plan.connection_id')=?5)
                AND EXISTS(SELECT 1 FROM provider_page p WHERE p.request_id=j.job_id
                    AND json_extract(p.body,'$.provider')='WHOOP' AND json_extract(p.body,'$.collection')='sleep')
                ORDER BY t.seq DESC LIMIT ?6").map_err(db)?;
            let mut read = |original: Option<&str>, connection: Option<&str>, limit: i64| -> Result<Vec<Value>> {
                stmt.query_map(params![ctx.space,ctx.principal,ctx.branch,original,connection,limit], |row| {
                    Ok(serde_json::json!({"request":row.get::<_,String>(0)?,"committed_at":row.get::<_,String>(1)?,
                        "count":row.get::<_,i64>(2)?,"source":"WHOOP API","state":"COMMITTED"}))
                }).map_err(db)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db)
            };
            let history = read(request, None, 40)?;
            let current = match current_connection {
                Some(id) => read(None, Some(id), 1)?.into_iter().next(),
                None => None,
            };
            Ok(serde_json::json!({"receipts":history,"current_save":current}))
        })
    }

    /// Typed, audited, branch-local health request navigation. Never obtains a bearer.
    pub fn health7_latest(&mut self,s:&Session,kind:&str,connection:Option<&str>,utc:&str)->Result<Option<Value>> {
        if !["PROVIDER_CHECK","PROVIDER_SYNC"].contains(&kind){return Err(Error::new("REQUEST_KIND"));}
        if let Some(c)=connection{opaque(c)?;}
        let ctx=self.context(s)?;
        let id=self.transact(|tx| {
            check_context(tx,s,&ctx.space,&ctx.principal)?;
            let id:Option<String>=tx.query_row("SELECT job_id FROM job WHERE kind=?1 AND json_extract(payload,'$.health7_binding') IS NOT NULL AND json_extract(context,'$.space')=?2 AND json_extract(context,'$.principal')=?3 AND json_extract(context,'$.branch')=?4 AND json_extract(context,'$.epoch')=?5 AND (?6 IS NULL OR json_extract(payload,'$.plan.connection_id')=?6) ORDER BY audit_seq DESC LIMIT 1",params![kind,ctx.space,ctx.principal,ctx.branch,ctx.epoch,connection],|r|r.get(0)).optional().map_err(db)?;
            audit(tx,&ctx,"HEALTH7_QUERY",kind,"MAINTENANCE",s.release_channel()?,utc)?;
            Ok(id)
        })?;
        id.map(|id|self.request_status(s,&id,utc)).transpose()
    }

    pub fn history_for_confirmation(&self) -> Result<String> {
        self.verify_physical()?;
        Ok(history_revision(&self.conn)?.to_string())
    }
    pub fn revision_for_confirmation(&self) -> Result<String> {
        self.verify_physical()?;
        Ok(revision(&self.conn)?.to_string())
    }

    pub(crate) fn audited<T>(
        &mut self,
        session: &Session,
        op: &str,
        scope: &str,
        utc: &str,
        read: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        self.audited_class(session, op, scope, utc, "BUSINESS", read)
    }
    pub(crate) fn audited_control<T>(
        &mut self,
        session: &Session,
        op: &str,
        scope: &str,
        utc: &str,
        read: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        self.audited_class(session, op, scope, utc, "MAINTENANCE", read)
    }
    fn audited_class<T>(
        &mut self,
        session: &Session,
        op: &str,
        scope: &str,
        utc: &str,
        class: &str,
        read: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        let c = self.context(session)?;
        let read_tx = self.conn.transaction().map_err(db)?;
        let version = revision(&read_tx)?;
        let history = history_revision(&read_tx)?;
        let lease = if ptds_app::host_contract::is_health_schema(crate::recovery::storage_header(&read_tx)?)
            && read_tx.prepare("SELECT 1 FROM job WHERE kind IN ('PROVIDER_CHECK','PROVIDER_SYNC') AND json_type(payload,'$.health7_binding')='object' LIMIT 1")
                .map_err(db)?.exists([]).map_err(db)? {
            Some((crate::provider_erasure::view_generation(&read_tx)?,
                  crate::provider_erasure::retain_viewer(&read_tx, &self.root)?))
        } else { None };
        let root = self.root.clone();
        let outcome = read(&read_tx);
        let data = match outcome {
            Ok(data) => data,
            Err(e) => {
                read_tx.rollback().map_err(db)?;
                self.rejection(session, "READ", scope, e.code, utc)?;
                return Err(e);
            }
        };
        read_tx.commit().map_err(db)?;
        self.transact_capacity(class == "MAINTENANCE", |tx| {
            check_context(tx, session, &c.space, &c.principal)?;
            if revision(tx)? != version || history_revision(tx)? != history {
                return Err(Error::new("STALE"));
            }
            if let Some((generation, identity)) = lease {
                if crate::provider_erasure::view_generation(tx)? != generation {
                    return Err(Error::new("STALE"));
                }
                if crate::provider_erasure::retain_viewer(tx, &root)? != identity {
                    return Err(Error::new("HEALTH9_VIEW_BUSY"));
                }
            }
            audit(tx, &c, op, scope, class, session.release_channel()?, utc)?;
            Ok(())
        })?;
        Ok(data)
    }
    pub fn receipt(&mut self, session: &Session, id: &str, utc: &str) -> Result<Option<Receipt>> {
        opaque(id)?;
        if self.poisoned {
            return Err(Error::new("UNKNOWN"));
        }
        self.audited(session, "RECEIPT", id, utc, |c| {
            if c.prepare("SELECT 1 FROM job WHERE job_id=?1 UNION ALL SELECT 1 FROM grant_control WHERE request_id=?1 UNION ALL SELECT 1 FROM batch_intent WHERE request_id=?1 UNION ALL SELECT 1 FROM confirmation WHERE request_id=?1 AND NOT EXISTS(SELECT 1 FROM receipt WHERE request_id=?1)")
                .map_err(db)?.exists([id]).map_err(db)? {
                return Err(Error::new("REQUEST_KIND_REQUIRES_STATUS"));
            }
            let body: Option<String> = c
                .query_row("SELECT body FROM receipt WHERE request_id=?1", [id], |r| {
                    r.get(0)
                })
                .optional()
                .map_err(db)?;
            body.map(|b| {
                serde_json::from_value(decode(&b)?).map_err(|_| Error::new("STORAGE_CORRUPT"))
            })
            .transpose()
        })
    }
    /// Unified READ_WITH_AUDIT query. An absent ordinary receipt alone is never
    /// evidence of absence. Errors release no DTO and mean UNKNOWN to the caller.
    /// Current host can recover the last provider request without a UI-owned ID cache.
    pub fn latest_provider_status(&mut self, session: &Session, utc: &str) -> Result<Value> {
        let requester = session.context()?.clone();
        self.audited_control(session,"PROVIDER_LATEST_STATUS","LOCAL_SPACE",utc,|c| {
            crate::grants::verify_request_namespace(c)?;
            let id:Option<String>=c.query_row("SELECT job_id FROM job WHERE kind='PROVIDER_SYNC' ORDER BY audit_seq DESC LIMIT 1",[],|r|r.get(0)).optional().map_err(db)?;
            match id {Some(id)=>crate::provider_ingest::status(c,&id,&requester)?.ok_or_else(||Error::new("PROVIDER_HISTORY")),None=>Ok(serde_json::json!({"request_id":null,"kind":"PROVIDER_SYNC","state":"ABSENT_CONFIRMED","receipt":null}))}
        })
    }
    /// A connection-only account query can report local asset presence without releasing bodies.
    pub fn connection_asset_presence(&mut self, session: &Session, utc: &str) -> Result<Value> {
        self.audited_control(session, "CONNECT_ASSET_PRESENCE", "LOCAL_SPACE", utc, |conn| {
            if !crate::retirement::profile(conn)?.is_connection_only() {
                return Err(Error::new("RUNTIME_PROFILE_MISMATCH"));
            }
            let (observations, originals): (bool, bool) = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM observation),
                        EXISTS(SELECT 1 FROM source WHERE original IS NOT NULL)",
                [], |row| Ok((row.get(0)?, row.get(1)?))
            ).map_err(db)?;
            Ok(serde_json::json!({"observations_present":observations,"originals_present":originals}))
        })
    }
    /// The restored branch id is the durable restore request, never a caller's guessed id.
    pub fn restoration_status(&mut self, session: &Session, utc: &str) -> Result<Value> {
        let branch = self.context(session)?.branch;
        self.request_status(session, &branch, utc)
    }
    pub fn request_status(&mut self, session: &Session, id: &str, utc: &str) -> Result<Value> {
        opaque(id)?;
        if self.poisoned {
            return Err(Error::new("UNKNOWN"));
        }
        let requester = session.context()?.clone();
        let host_scope = self.scope.clone();
        let volatile = session.has_volatile_request(id);
        let uncertain_control = self.uncertain_controls.contains(id);
        self.audited_control(session, "REQUEST_STATUS", id, utc, |c| {
            crate::grants::verify_request_namespace(c)?;
            #[cfg(feature="file-engineering")]
            if crate::file_schema::enabled(c)? && c.query_row("SELECT EXISTS(SELECT 1 FROM file11_migration WHERE request_id=?1)",[id],|r|r.get::<_,bool>(0)).map_err(db)?{
                return Ok(serde_json::json!({"request_id":id,"kind":"FILE_SCHEMA_UPGRADE","schema":"11","state":"COMMITTED"}))
            }
            if let Some(status)=crate::local_whoop::status(c,id)? {return Ok(status);}
            if let Some(status)=crate::provider_erasure::status(c,id)? {return Ok(status);}
            if let Some(status)=crate::provider_ingest::status(c,id,&requester)? {return Ok(status);}
            let grant: Option<String> = c.query_row("SELECT body FROM grant_control WHERE request_id=?1",[id],|r|r.get(0)).optional().map_err(db)?;
            if let Some(body)=grant { let receipt=decode(&body)?; if receipt["request_id"]!=id || receipt["space"]!=requester.space || receipt["principal"]!=requester.principal || receipt["state"]!="COMMITTED" {return Err(Error::new("STORAGE_CORRUPT"));} return Ok(serde_json::json!({"request_id":id,"kind":"GRANT_CONTROL","state":"COMMITTED","receipt":receipt})); }
            let batch: Option<(String,String)> = c.query_row("SELECT state,body FROM batch_intent WHERE request_id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;
            if let Some((state,body))=batch {let body=decode(&body)?;let receipt:Option<String>=c.query_row("SELECT body FROM batch_receipt WHERE request_id=?1",[id],|r|r.get(0)).optional().map_err(db)?; if (state=="COMMITTED")!=receipt.is_some(){return Err(Error::new("STORAGE_CORRUPT"));}return Ok(serde_json::json!({"request_id":id,"kind":"INGEST_BATCH","state":state,"durability":"PERSISTED","grant_id":body["grant_id"],"receipt":receipt.map(|b|decode(&b)).transpose()?})); }
            if uncertain_control {return Ok(serde_json::json!({"request_id":id,"kind":"GRANT_CONTROL","state":"UNKNOWN","receipt":null}));}
            let receipt: Option<String> = c.query_row("SELECT body FROM receipt WHERE request_id=?1", [id], |r| r.get(0)).optional().map_err(db)?;
            let confirmation: Option<String> = c.query_row("SELECT body FROM confirmation WHERE request_id=?1", [id], |r| r.get(0)).optional().map_err(db)?;
            let job: Option<(String,String,String,String)> = c.query_row("SELECT kind,state,context,payload FROM job WHERE job_id=?1", [id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(db)?;
            if let Some(body) = receipt {
                if job.is_some() || confirmation.is_none() { return Err(Error::new("STORAGE_CORRUPT")); }
                let receipt = decode(&body)?;
                if receipt["status"] != "COMMITTED" || receipt["request_id"] != id || receipt["space"] != requester.space || receipt["principal"] != requester.principal { return Err(Error::new("STORAGE_CORRUPT")); }
                let mut status=serde_json::json!({"request_id":id,"kind":"SAVE_OR_AMEND","state":"COMMITTED","receipt":receipt});
                if let Some(raw)=confirmation.as_deref() && decode(raw)?["candidate"]["origin_kind"]==ptds_app::official_oura::ORIGIN {status["source"]=serde_json::json!("本人官方导出");}
                return Ok(status);
            }
            if let Some((kind,state,context,payload)) = job {
                if kind == "ADMISSION" || kind == "RETIREMENT" {
                    let history=decode(&confirmation.ok_or_else(||Error::new("STORAGE_CORRUPT"))?)?;
                    let context=decode(&context)?;let payload=decode(&payload)?;
                    if history["request"]!=id || history["context"]!=context || context["space"]!=requester.space || context["principal"]!=requester.principal || history["operation"]!=payload["format"] {return Err(Error::new("STORAGE_CORRUPT"));}
                    return Ok(serde_json::json!({"request_id":id,"kind":kind,"state":state,"durability":"PERSISTED","receipt":payload}));
                }
                if kind != "MAINTENANCE" {
                    return Ok(serde_json::json!({"request_id":id,"kind":kind,"state":"UNKNOWN","job_state":state,"receipt":null}));
                }
                let history = decode(&confirmation.ok_or_else(||Error::new("STORAGE_CORRUPT"))?)?;
                let payload = decode(&payload)?;
                let context = decode(&context)?;
                if history["request"] != id || history["context"] != context || context["space"] != requester.space || context["principal"] != requester.principal || history["operation"] != payload["format"] || payload["target_id"] != id {
                    return Err(Error::new("STORAGE_CORRUPT"));
                }
                let target = history["payload"]["target"].as_str().ok_or_else(||Error::new("STORAGE_CORRUPT"))?;
                let target_state = maintenance_target(&host_scope,target, id, &payload["format"], &context);
                let effective = if state == "PUBLISHED" || state == "DELIVERY_UNKNOWN" {
                    state.as_str()
                } else if target_state == "MATCHING_MANIFEST" {
                    "DELIVERY_UNKNOWN"
                } else if target_state != "ABSENT" {
                    "UNKNOWN"
                } else { state.as_str() };
                return Ok(serde_json::json!({"request_id":id,"kind":"MAINTENANCE","operation":payload["format"],"state":effective,"job_state":state,"target_id":id,"target_state":target_state,"manifest_digest":payload["manifest_digest"],"receipt":null}));
            }
            if confirmation.is_some() {
                return Ok(serde_json::json!({"request_id":id,"kind":"CONFIRMATION_ONLY","state":"UNKNOWN","receipt":null}));
            }
            if volatile{return Ok(serde_json::json!({"request_id":id,"kind":"SAVE_OR_AMEND","state":"PENDING","durability":"VOLATILE","stage":"PREVIEW_UNCOMMITTED","receipt":null}))}
            Ok(serde_json::json!({"request_id":id,"kind":"NONE","state":"ABSENT_CONFIRMED","receipt":null}))
        })
    }
    pub fn result_page(&mut self, session: &Session, offset: u64, utc: &str) -> Result<Value> {
        self.audited(session,"RESULT_PAGE",&format!("CURRENT:{offset}:200"),utc,|c|{
            let header:Option<String>=c.query_row("SELECT json_object('job_id',calculation.run_id,'status',json_extract(body,'$.status'),'data_revision',json_extract(body,'$.data_revision'),'input_digest',json_extract(body,'$.input_digest')) FROM calculation JOIN current_projection ON current_projection.run_id=calculation.run_id",[],|r|r.get(0)).optional().map_err(db)?;
            let Some(header)=header else{return Ok(Value::Null)};let mut result=decode(&header)?;
            let mut q=c.prepare("SELECT value FROM calculation JOIN current_projection ON current_projection.run_id=calculation.run_id, json_each(calculation.body,'$.results') ORDER BY key LIMIT 200 OFFSET ?1").map_err(db)?;
            let rows=q.query_map([i64::try_from(offset).map_err(|_|Error::new("LIMIT_EXCEEDED"))?],|r|r.get::<_,String>(0)).map_err(db)?.map(|r|decode(&r.map_err(db)?)).collect::<Result<Vec<_>>>()?;
            result["offset"]=Value::String(offset.to_string());result["results"]=Value::Array(rows);if canonical::bytes(&result)?.len()>1_048_576{return Err(Error::new("LIMIT_EXCEEDED"))}Ok(result)
        })
    }
    #[cfg(test)]
    pub fn current(&mut self, session: &Session, utc: &str) -> Result<Option<Run>> {
        self.audited(session,"RESULT","CURRENT",utc,|c|{let body:Option<String>=c.query_row("SELECT body FROM calculation JOIN current_projection ON current_projection.run_id=calculation.run_id",[],|r|r.get(0)).optional().map_err(db)?;body.map(|b|serde_json::from_value(decode(&b)?).map_err(|_|Error::new("STORAGE_CORRUPT"))).transpose()})
    }
    pub fn capture(
        &mut self,
        session: &Session,
        explicit: Option<String>,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Snapshot> {
        let c = self.context(session)?;
        business(&self.conn)?;
        let id = ids.next()?;
        let read_tx = self.conn.transaction().map_err(db)?;
        let version = revision(&read_tx)?;
        let observations = load_page(&read_tx, 0, true, 100_001)?;
        read_tx.commit().map_err(db)?;
        if observations.len() > 100_000 {
            return Err(Error::new("LIMIT_EXCEEDED"));
        }
        let snapshot = Snapshot {
            job_id: id.clone(),
            context: c.clone(),
            data_revision: version.to_string(),
            definitions_digest: canonical::digest(
                "definition/1",
                &canonical::value(&ptds_app::definitions()?)?,
            )?,
            observations,
            explicit_ref: explicit,
        };
        let input_digest = canonical::digest("input/1", &canonical::value(&snapshot)?)?;
        let context = text(&canonical::value(&c)?)?;
        let payload = text(
            &serde_json::json!({"input_digest":input_digest,"definitions_digest":snapshot.definitions_digest}),
        )?;
        self.transact(|tx| {
            check_context(tx, session, &c.space, &c.principal)?;
            business(tx)?;
            crate::grants::request_unused(tx, &id)?;
            if revision(tx)? != version {
                return Err(Error::new("STALE"));
            }
            if tx
                .prepare("SELECT 1 FROM job WHERE state='PENDING'")
                .map_err(db)?
                .exists([])
                .map_err(db)?
            {
                return Err(Error::new("BUSY"));
            }
            let seq = audit(
                tx,
                &c,
                "COMPUTE",
                "ALL_CURRENT",
                "BUSINESS",
                "LOCAL_COMPUTE_TTY",
                &clock.utc(),
            )?;
            tx.execute(
                "INSERT INTO job VALUES(?1,'COMPUTE','PENDING',?2,?3,?4,?5)",
                params![id, context, version, payload, seq],
            )
            .map_err(db)?;
            Ok(())
        })?;
        Ok(snapshot)
    }
    pub fn publish(
        &mut self,
        session: &Session,
        snapshot: &Snapshot,
        mut run: Run,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Run> {
        let c = self.context(session)?;
        let expected_digest = canonical::digest("input/1", &canonical::value(snapshot)?)?;
        if run.job_id != snapshot.job_id
            || run.input_digest != expected_digest
            || run.data_revision != snapshot.data_revision
            || run.definitions_digest != snapshot.definitions_digest
        {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        // Computing and encoding the run occur outside the publishing transaction.
        let still_current = check_context(&self.conn, session, &self.space, &self.principal)
            .is_ok()
            && revision(&self.conn)?.to_string() == snapshot.data_revision
            && c == snapshot.context;
        run.status = if cancel() {
            "CANCELLED"
        } else if still_current {
            "PUBLISHED"
        } else {
            "STALE"
        }
        .into();
        let body = text(&canonical::value(&run)?)?;
        self.transact(|tx|{let saved:Option<(String,String)>=tx.query_row("SELECT state,payload FROM job WHERE job_id=?1",[&snapshot.job_id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;let(state,payload)=saved.ok_or_else(||Error::new("REFERENCE_UNKNOWN"))?;
 if state!="PENDING"||decode(&payload)?["input_digest"].as_str()!=Some(&expected_digest){return Err(Error::new("JOB_TERMINAL"))}
 if run.status=="PUBLISHED"&&(revision(tx)?.to_string()!=snapshot.data_revision||check_context(tx,session,&c.space,&c.principal).is_err()){return Err(Error::new("STALE"))}
 tx.execute("INSERT INTO calculation VALUES(?1,?2)",params![run.job_id,body]).map_err(db)?;tx.execute("UPDATE job SET state=?1 WHERE job_id=?2",params![run.status,run.job_id]).map_err(db)?;
 if run.status=="PUBLISHED"{tx.execute("INSERT INTO current_projection VALUES(1,?1) ON CONFLICT(slot) DO UPDATE SET run_id=excluded.run_id",[&run.job_id]).map_err(db)?;}Ok(())})?;
        Ok(run)
    }
    pub fn finish_job(&mut self, id: &str, state: &str) -> Result<()> {
        if !["CANCELLED", "FAILED"].contains(&state) {
            return Err(Error::new("INVALID_INPUT"));
        }
        self.transact(|tx| {
            tx.execute(
                "UPDATE job SET state=?1 WHERE job_id=?2 AND state='PENDING'",
                params![state, id],
            )
            .map_err(db)?;
            Ok(())
        })?;
        Ok(())
    }
    pub fn begin_maintenance(
        &mut self,
        session: &Session,
        action: &mut Action,
        clock: &dyn Clock,
    ) -> Result<Maintenance> {
        let c = self.context(session)?;
        let format = action.operation().to_owned();
        #[cfg(feature="file-engineering")]
        if crate::file_schema::enabled(&self.conn)? {return Err(Error::new("FILE_PACKAGE_NOT_SUPPORTED"))}
        if !["EXPORT_JSON", "EXPORT_CSV", "BACKUP"].contains(&format.as_str()) {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        if format != "BACKUP" && (crate::catalog::has_manual(&self.conn)? || crate::garmin_review::present(&self.conn)?) {
            // Portable packages have no representation for a typed manual form.
            return Err(Error::new("ASSET_CAPABILITY_NOT_ADMITTED"));
        }
        // A signed connection-only release has no authority to export or back up
        // health assets. Enforce the profile at the Store boundary before the
        // confirmation is consumed or an audit intent is written.
        let profile=crate::retirement::profile(&self.conn)?;
        if (format=="BACKUP" && !profile.encrypted_backup) || (format!="BACKUP" && !profile.portable_export) {
            return Err(Error::new("ASSET_CAPABILITY_NOT_ADMITTED"));
        }
        let expected_revision = action.payload()["data_revision"]
            .as_str()
            .ok_or_else(|| Error::new("BINDING_MISMATCH"))?
            .to_owned();
        let target = action.payload()["target"]
            .as_str()
            .ok_or_else(|| Error::new("INVALID_INPUT"))?
            .to_owned();
        if action.payload()["scope"] != "COMPLETE_SPACE" {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        let id = action.request().to_owned();
        let context = text(&canonical::value(&c)?)?;
        let history = text(&action.history())?;
        if history.len() > 1_048_576 || context.len() > 4096 {
            return Err(Error::new("LIMIT_EXCEEDED"));
        }
        let expected_history = action.payload()["history_revision"]
            .as_str()
            .ok_or_else(|| Error::new("BINDING_MISMATCH"))?
            .to_owned();
        self.scope.category(
            std::path::Path::new(&target),
            if format == "BACKUP" {
                "backups"
            } else {
                "exports"
            },
            true,
        )?;
        let (snapshot,expected_post,seq)=self.transact_reserved(|tx|{
            check_context(tx,session,&c.space,&c.principal)?;
            crate::grants::request_unused(tx, &id)?;
            if tx.prepare("SELECT 1 FROM job WHERE state='PENDING'").map_err(db)?.exists([]).map_err(db)?{return Err(Error::new("BUSY"))}
            let snapshot=revision(tx)?;let h=history_revision(tx)?;
            if snapshot.to_string()!=expected_revision || h.to_string()!=expected_history{return Err(Error::new("STALE"))}
            action.consume(session,clock)?;
            let seq=audit(tx,&c,&format,"COMPLETE_SPACE","MAINTENANCE","CONFIRMED_FILE_SINK",&clock.utc())?;
            tx.execute("INSERT INTO confirmation VALUES(?1,?2,?3)",params![id,history,clock.utc()]).map_err(db)?;
            let payload=text(&serde_json::json!({"format":format,"target_id":id,"cutoff":seq.to_string(),"history_revision":(h+1).to_string(),"branch_id":c.branch}))?;
            tx.execute("INSERT INTO job VALUES(?1,'MAINTENANCE','PENDING',?2,?3,?4,?5)",params![id,context,snapshot,payload,seq]).map_err(db)?;
            Ok((snapshot,h+1,seq))
        })?;
        // One consistent post-intent snapshot, including this operation's own records.
        let tx = self.conn.transaction().map_err(db)?;
        if revision(&tx)? != snapshot || history_revision(&tx)? != expected_post {
            return Err(Error::new("STALE"));
        }
        let cutoff: i64 = tx
            .query_row("SELECT coalesce(max(seq),0) FROM access_event", [], |r| {
                r.get(0)
            })
            .map_err(db)?;
        if cutoff != seq {
            return Err(Error::new("STALE"));
        }
        let sets = entity_sets(&tx, cutoff)?;
        tx.commit().map_err(db)?;
        Ok(Maintenance {
            id,
            context: c.clone(),
            snapshot,
            cutoff,
            format,
            target,
            history: expected_post,
            branch: c.branch,
            sets,
        })
    }
    pub(crate) fn check_maintenance(&self, m: &Maintenance) -> Result<()> {
        self.verify_physical()?;
        crate::recovery::preflight(&self.conn)?;
        let (state,epoch,snapshot,history,branch):(String,i64,i64,i64,String)=self.conn.query_row("SELECT job.state,space.policy_epoch,space.data_revision,space.history_revision,space.branch_id FROM job,space WHERE job_id=?1",[&m.id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).map_err(db)?;
        if state != "PENDING"
            || epoch.to_string() != m.context.epoch
            || snapshot != m.snapshot
            || history != m.history
            || branch != m.branch
            || self.host_session.as_ref()
                != Some(&(m.context.session.clone(), m.context.generation.clone()))
        {
            return Err(Error::new("MAINTENANCE_INVALIDATED"));
        }
        Ok(())
    }
    pub fn maintenance_metadata(&self, m: &Maintenance) -> Result<Value> {
        let tx = self.conn.unchecked_transaction().map_err(db)?;
        self.check_maintenance(m)?;
        let (schema, contract, policy) = crate::recovery::version_identity(&tx)?;
        let schema=if crate::medical_schema::enabled(&tx)?{crate::medical_schema::VERSION}else{schema};
        let profile = crate::retirement::profile(&tx)?;
        let metadata = serde_json::json!({"space_id":self.space,"principal_id":self.principal,"branch_id":m.branch,"schema":schema.to_string(),"contract":contract,"policy":policy,"timezone":"UTC","data_revision":m.snapshot.to_string(),"history_revision":m.history.to_string(),"policy_epoch":m.context.epoch,"audit_cutoff":m.cutoff.to_string(),"snapshot_protocol":"POST_INTENT_SNAPSHOT/1","snapshot_operation":m.id,"snapshot_operation_state":"PENDING","entity_sets":m.sets,"explanations":[],"admission":canonical::value(&profile)?,"admission_digest":profile.digest()?});
        tx.commit().map_err(db)?;
        Ok(metadata)
    }
    pub fn maintenance_page(
        &self,
        m: &Maintenance,
        table: &str,
        offset: u64,
    ) -> Result<Vec<serde_json::Value>> {
        self.check_maintenance(m)?;
        let tx = self.conn.unchecked_transaction().map_err(db)?;
        if revision(&tx)? != m.snapshot || history_revision(&tx)? != m.history {
            return Err(Error::new("MAINTENANCE_INVALIDATED"));
        }
        let outcome = (|| -> Result<Vec<Value>> {
            if table.starts_with("clinical_") && crate::medical_schema::enabled(&tx)?{return crate::export::medical_page(&tx,table,offset);}
            if table == "observations" {
                return load_page(&tx, offset, false, 200)?
                    .iter()
                    .map(canonical::value)
                    .collect();
            }
            if let Some(id) = table.strip_prefix("run_results:") {
                opaque(id)?;
                let mut q=tx.prepare("SELECT value FROM calculation,json_each(calculation.body,'$.results') WHERE run_id=?1 ORDER BY key LIMIT 200 OFFSET ?2").map_err(db)?;
                let mut cursor = q
                    .query(params![
                        id,
                        i64::try_from(offset).map_err(|_| Error::new("LIMIT_EXCEEDED"))?
                    ])
                    .map_err(db)?;
                return bounded_values(&mut cursor);
            }
            let sql = match table {
                "provider_permissions" => {
                    "SELECT body FROM provider_permission ORDER BY permission_id,revision LIMIT 200 OFFSET ?1"
                }
                "provider_pages" => {
                    "SELECT body FROM provider_page ORDER BY source_id LIMIT 200 OFFSET ?1"
                }
                "provider_versions" => {
                    "SELECT body FROM provider_version ORDER BY observation_id,revision LIMIT 200 OFFSET ?1"
                }
                "connect_apps" => {
                    "SELECT body FROM connect_app ORDER BY app_id,version LIMIT 200 OFFSET ?1"
                }
                "connect_policies" => {
                    "SELECT body FROM connect_policy ORDER BY policy_id,version LIMIT 200 OFFSET ?1"
                }
                "connect_connections" => {
                    "SELECT body FROM connect_connection ORDER BY token_request LIMIT 200 OFFSET ?1"
                }
                "provider_receipts" => {
                    "SELECT body FROM provider_receipt ORDER BY request_id LIMIT 200 OFFSET ?1"
                }

                "grant_history" => {
                    "SELECT body FROM grant_history ORDER BY grant_id,revision LIMIT 200 OFFSET ?1"
                }
                "grant_controls" => {
                    "SELECT body FROM grant_control ORDER BY request_id LIMIT 200 OFFSET ?1"
                }
                "batch_intents" => {
                    "SELECT body FROM batch_intent ORDER BY request_id LIMIT 200 OFFSET ?1"
                }
                "batch_receipts" => {
                    "SELECT body FROM batch_receipt ORDER BY request_id LIMIT 200 OFFSET ?1"
                }
                "ingest_events" => {
                    "SELECT body FROM ingest_event ORDER BY event_id LIMIT 200 OFFSET ?1"
                }
                "source_ids" => {
                    "SELECT json_object('source_id',source_id) FROM source ORDER BY source_id LIMIT 200 OFFSET ?1"
                }
                "definitions" => {
                    "SELECT body FROM definition ORDER BY definition_id,version LIMIT 200 OFFSET ?1"
                }
                "confirmations" => {
                    "SELECT body FROM confirmation ORDER BY request_id LIMIT 200 OFFSET ?1"
                }
                "receipts" => "SELECT body FROM receipt ORDER BY request_id LIMIT 200 OFFSET ?1",
                "run_headers" => {
                    "SELECT json_remove(body,'$.results') FROM calculation ORDER BY run_id LIMIT 200 OFFSET ?1"
                }
                "jobs" => {
                    "SELECT json_object('job_id',job_id,'kind',kind,'state',state,'snapshot',cast(snapshot AS TEXT),'context',json(context),'payload',json(payload),'audit_seq',cast(audit_seq AS TEXT)) FROM job ORDER BY job_id LIMIT 200 OFFSET ?1"
                }
                "access_events" => {
                    "SELECT json_object('seq',cast(seq AS TEXT),'class',class,'actor',actor,'session',session,'operation',operation,'scope',scope,'channel',channel,'epoch',cast(epoch AS TEXT),'snapshot',cast(snapshot AS TEXT),'history_snapshot',cast(history_snapshot AS TEXT),'branch_snapshot',branch_snapshot,'decision',decision,'recorded_at',recorded_at) FROM access_event WHERE seq<=?2 ORDER BY seq LIMIT 200 OFFSET ?1"
                }
                _ => return Err(Error::new("INVALID_INPUT")),
            };
            let mut q = tx.prepare(sql).map_err(db)?;
            let second = if table == "access_events" {
                m.cutoff.to_string()
            } else {
                m.id.clone()
            };
            let mut cursor = if sql.contains("?2") {
                q.query(params![
                    i64::try_from(offset).map_err(|_| Error::new("LIMIT_EXCEEDED"))?,
                    second
                ])
            } else {
                q.query([i64::try_from(offset).map_err(|_| Error::new("LIMIT_EXCEEDED"))?])
            }
            .map_err(db)?;
            bounded_values(&mut cursor)
        })();
        tx.commit().map_err(db)?;
        self.check_maintenance(m)?;
        outcome
    }
    pub fn maintenance_original(&self, m: &Maintenance, id: &str) -> Result<Source> {
        self.check_maintenance(m)?;
        source(&self.conn, id)
    }
    pub fn finish_maintenance(
        &mut self,
        m: Maintenance,
        state: &str,
        manifest_digest: Option<&str>,
    ) -> Result<()> {
        if !["PUBLISHED", "FAILED", "INTERRUPTED", "DELIVERY_UNKNOWN"].contains(&state)
            || (state == "PUBLISHED" && manifest_digest.is_none())
        {
            return Err(Error::new("INVALID_INPUT"));
        }
        if manifest_digest.is_some_and(|v| v.len() > 128) {
            return Err(Error::new("LIMIT_EXCEEDED"));
        }
        if state == "PUBLISHED" {
            self.check_maintenance(&m)?;
        }
        self.transact_reserved(|tx|{
            let n=tx.execute("UPDATE job SET state=?1,payload=json_set(payload,'$.manifest_digest',?3) WHERE job_id=?2 AND state='PENDING'",params![state,m.id,manifest_digest]).map_err(|_|Error::new("DELIVERY_UNKNOWN"))?;
            if n!=1{return Err(Error::new("JOB_TERMINAL"))}Ok(())
        })
    }
}

fn bounded_values(cursor: &mut rusqlite::Rows<'_>) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    let mut bytes = 2usize;
    while let Some(r) = cursor.next().map_err(db)? {
        let body: String = r.get(0).map_err(db)?;
        let v = decode(&body)?;
        let size = canonical::bytes(&v)?.len() + usize::from(!out.is_empty());
        if bytes + size > 16_777_216 {
            if out.is_empty() {
                return Err(Error::new("LIMIT_EXCEEDED"));
            }
            break;
        }
        bytes += size;
        out.push(v);
    }
    Ok(out)
}

fn entity_sets(conn: &Connection, cutoff: i64) -> Result<Value> {
    let mut out = serde_json::Map::new();
    for (name, sql) in [
        (
            "connect_apps",
            "SELECT app_id||'@'||version FROM connect_app ORDER BY app_id,version",
        ),
        (
            "connect_policies",
            "SELECT policy_id||'@'||version FROM connect_policy ORDER BY policy_id,version",
        ),
        (
            "connect_connections",
            "SELECT token_request FROM connect_connection ORDER BY token_request",
        ),
        (
            "provider_permissions",
            "SELECT permission_id||'@'||revision FROM provider_permission ORDER BY permission_id,revision",
        ),
        (
            "provider_pages",
            "SELECT source_id FROM provider_page ORDER BY source_id",
        ),
        (
            "provider_versions",
            "SELECT observation_id||'@'||revision FROM provider_version ORDER BY observation_id,revision",
        ),
        (
            "provider_receipts",
            "SELECT request_id FROM provider_receipt ORDER BY request_id",
        ),
        (
            "grant_history",
            "SELECT grant_id||'@'||revision FROM grant_history ORDER BY grant_id,revision",
        ),
        (
            "grant_controls",
            "SELECT request_id FROM grant_control ORDER BY request_id",
        ),
        (
            "batch_intents",
            "SELECT request_id FROM batch_intent ORDER BY request_id",
        ),
        (
            "batch_receipts",
            "SELECT request_id FROM batch_receipt ORDER BY request_id",
        ),
        (
            "ingest_events",
            "SELECT event_id FROM ingest_event ORDER BY event_id",
        ),
        ("sources", "SELECT source_id FROM source ORDER BY source_id"),
        (
            "originals",
            "SELECT source_id FROM source ORDER BY source_id",
        ),
        (
            "locators",
            "SELECT value FROM source,json_each(source.locations,'$.ids') ORDER BY source_id,key",
        ),
        (
            "extractions",
            "SELECT json_extract(body,'$.candidate.extraction.extraction_id') FROM confirmation WHERE json_extract(body,'$.candidate.extraction.extraction_id') IS NOT NULL ORDER BY request_id",
        ),
        (
            "edits",
            "SELECT json_extract(value,'$.edit_id') FROM confirmation,json_each(confirmation.body,'$.candidate.edits') ORDER BY request_id,key",
        ),
        (
            "observations",
            "SELECT observation_id||'@'||revision FROM observation ORDER BY observation_id,revision",
        ),
        (
            "definitions",
            "SELECT definition_id||'@'||version FROM definition ORDER BY definition_id,version",
        ),
        (
            "confirmations",
            "SELECT request_id FROM confirmation ORDER BY request_id",
        ),
        (
            "receipts",
            "SELECT request_id FROM receipt ORDER BY request_id",
        ),
        ("jobs", "SELECT job_id FROM job ORDER BY job_id"),
        ("runs", "SELECT run_id FROM calculation ORDER BY run_id"),
        (
            "access_events",
            "SELECT cast(seq AS TEXT) FROM access_event WHERE seq<=?1 ORDER BY seq",
        ),
    ] {
        let mut q = conn.prepare(sql).map_err(db)?;
        let mut r = if name == "access_events" {
            q.query([cutoff])
        } else {
            q.query([])
        }
        .map_err(db)?;
        let mut keys = Vec::new();
        while let Some(row) = r.next().map_err(db)? {
            let id: String = row.get(0).map_err(db)?;
            keys.push(Value::String(if name == "originals" {
                original_id(conn, &id)?
            } else {
                id
            }));
        }
        out.insert(
            name.into(),
            serde_json::json!({"count":keys.len().to_string(),"keys":keys}),
        );
    }
    if crate::medical_schema::enabled(conn)? {
        for (name,_,keys) in crate::export::CLINICAL_TABLES {
            let identity=keys.split(',').map(|col|format!("cast({col} as text)")).collect::<Vec<_>>().join("||'@'||");
            let mut q=conn.prepare(&format!("SELECT {identity} FROM {name} ORDER BY {keys}")).map_err(db)?;
            let ids=q.query_map([],|r|r.get::<_,String>(0)).map_err(db)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?;
            out.insert((*name).into(),serde_json::json!(ids));
        }
    }
    Ok(Value::Object(out))
}

impl Store {
    /// Live operation progress, distinct from immutable history snapshots.
    /// Only a committed receipt proves a complete window; neither a cursor nor a date does.
    pub fn sync_progress(
        &mut self,
        session: &Session,
        connection: &str,
        offset: u64,
        utc: &str,
    ) -> Result<Value> {
        opaque(connection)?;
        let ctx = session.context()?.clone();
        self.audited_control(session,"SYNC_PROGRESS",connection,utc,|c|{
            let mut q=c.prepare("SELECT job_id,state,payload FROM job WHERE kind='PROVIDER_SYNC' AND json_extract(payload,'$.plan.connection_id')=?1 ORDER BY audit_seq LIMIT 200 OFFSET ?2").map_err(db)?;
            let mut cursor=q.query(params![connection,i64::try_from(offset).map_err(|_|Error::new("LIMIT_EXCEEDED"))?]).map_err(db)?;let mut rows=Vec::new();
            while let Some(r)=cursor.next().map_err(db)?{
                let id:String=r.get(0).map_err(db)?;let state:String=r.get(1).map_err(db)?;let p=decode(&r.get::<_,String>(2).map_err(db)?)?;
                let status=crate::provider_ingest::status(c,&id,&ctx)?.ok_or_else(||Error::new("PROVIDER_HISTORY"))?;
                let complete=state=="COMMITTED";
                if complete && (status["receipt"]["plan"]!=p["plan"] || status["state"]!="COMMITTED"){return Err(Error::new("PROVIDER_HISTORY"));}
                rows.push(serde_json::json!({"request_id":id,"state":status["state"],"window":p["plan"]["window"],"complete":complete,"data_revision":status["receipt"]["data_revision"],"receipt_digest":if complete{Some(canonical::digest("command/1",&status["receipt"]) ?)}else{None}}));
            }
            Ok(serde_json::json!({"view":"LIVE_OPERATION_STATES","offset":offset.to_string(),"end":rows.len()<200,"windows":rows,"coverage":"ONLY_LISTED_COMMITTED_WINDOWS; NO_INFERRED_MISSING_DATES"}))
        })
    }
}
