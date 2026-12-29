use crate::*;
use ptds_app::{
    access::Action,
    commands::{ObservationRef, PreparedSave, Receipt},
    ports::Clock,
};
use rusqlite::OptionalExtension;
// No host switch, path or user input can opt a regular save into a lab import.
enum SavePath {
    Regular,
    #[cfg(feature = "file-engineering")]
    SyntheticSleep(serde_json::Value),
}

pub(crate) fn synthetic_pair_profile(profile: &ptds_app::provider_admission::AssetProfile) -> bool {
    cfg!(feature = "file-engineering") && !profile.is_connection_only()
        && profile.nature == "SYNTHETIC" && profile.environment.as_deref() == Some("SYNTHETIC_TEST")
        && profile.connect.as_ref().is_some_and(|p| p.dual_standing())
}

#[cfg(feature = "file-engineering")]
pub(crate) fn sleep_selection(period: &ptds_app::single_batch::LocalDays) -> Result<serde_json::Value> {
    Ok(serde_json::json!({"format":"SYNTHETIC_SLEEP_CSV/1", "from":period.window().start_day,
        "until":period.window().end_day, "zone":period.zone(), "bounds":period.bounds()?}))
}

pub(crate) fn original_receipt(conn: &Connection, request: &str, digest: &str) -> Result<Option<Receipt>> {
    let old: Option<(String, String)> = conn
        .query_row(
            "SELECT digest,body FROM receipt WHERE request_id=?1",
            [request],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db)?;
    old.map(|(d, b)| {
        if d != digest {
            return Err(Error::new("REQUEST_CONFLICT"));
        }
        serde_json::from_value(decode(&b)?).map_err(|_| Error::new("STORAGE_CORRUPT"))
    })
    .transpose()
}
pub(crate) fn finish(
    conn: &Connection,
    request: &str,
    digest: &str,
    confirmation: &str,
    receipt_body: &str,
    utc: &str,
) -> Result<()> {
    write_receipt(conn, request, digest, confirmation, receipt_body, utc)?;
    conn.execute("DELETE FROM current_projection", []).map_err(db)?;
    Ok(())
}

pub(crate) fn write_receipt(
    conn: &Connection, request: &str, digest: &str, confirmation: &str, receipt_body: &str, utc: &str,
) -> Result<()> {
    crate::grants::request_unused(conn, request)?;
    conn.execute(
        "INSERT INTO confirmation VALUES(?1,?2,?3)",
        params![request, confirmation, utc],
    )
    .map_err(db)?;
    conn.execute(
        "INSERT INTO receipt VALUES(?1,?2,?3)",
        params![request, digest, receipt_body],
    )
    .map_err(db)?;
    Ok(())
}
impl Store {
    pub fn save(
        &mut self,
        session: &Session,
        save: &mut PreparedSave,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Receipt> {
        self.save_located(session, save, clock, cancel, None)
    }
    pub fn save_located(
        &mut self, session: &Session, save: &mut PreparedSave, clock: &dyn Clock,
        cancel: &dyn Fn() -> bool, place: Option<&crate::catalog::FileLocation>,
    ) -> Result<Receipt> {
        if let Some(place) = place {
            if self.scope.is_production() { return Err(Error::new("SOURCE_NOT_ADMITTED")); }
            place.check(&save.candidate().original.sha256, save.candidate().bytes.len())?;
        }
        let result = self.save_inner(session, save, clock, cancel, place, SavePath::Regular);
        if let Err(e) = &result {
            let _ = self.rejection(session, "SAVE", save.request(), e.code, &clock.utc());
        }
        result
    }
    pub fn official_file_receipt(&mut self,s:&Session,digest:Option<&str>,utc:&str)->Result<Option<Receipt>>{
        self.audited(s,"RECEIPT","OWNER_OURA_EXPORT",utc,|c|{
            let row:Option<String>=c.query_row("SELECT r.body FROM receipt r JOIN confirmation f ON r.request_id=f.request_id JOIN source s ON s.source_id=json_extract(f.body,'$.source') WHERE json_extract(f.body,'$.candidate.origin_kind')=?1 AND (?2 IS NULL OR s.content_sha256=?2) ORDER BY CAST(json_extract(r.body,'$.data_revision') AS INTEGER) DESC LIMIT 1",params![ptds_app::official_oura::ORIGIN,digest],|r|r.get(0)).optional().map_err(db)?;
            row.map(|v|serde_json::from_str(&v).map_err(|_|Error::new("STORAGE_CORRUPT"))).transpose()
        })
    }
    pub fn amend(
        &mut self,
        session: &Session,
        action: &mut Action,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Receipt> {
        let result = self.amend_inner(session, action, clock, cancel);
        if let Err(e) = &result {
            let _ = self.rejection(session, "CHANGE", action.request(), e.code, &clock.utc());
        }
        result
    }

    /// Isolated test host only. The same reviewed instant bounds are retained in
    /// the engineering confirmation. Neither the CSV nor a later chart can supply them.
    #[cfg(feature = "file-engineering")]
    pub fn save_synthetic_sleep_file(
        &mut self, session: &mut Session, bytes: Vec<u8>, period: &ptds_app::single_batch::LocalDays,
        review: &mut dyn ptds_app::ports::Review, ids: &dyn ptds_app::ports::Ids,
        clock: &dyn Clock, cancel: &dyn Fn() -> bool,
    ) -> Result<Receipt> {
        use ptds_app::ports::{Review,ReviewKind};
        struct Gate<'a> { host: &'a mut dyn Review, summary: serde_json::Value }
        impl Review for Gate<'_> {
            fn confirm(&mut self, op:&str, id:&str, standard:&str) -> Result<ReviewKind> {
                if op!="SAVE" {return Err(Error::new("BINDING_MISMATCH"));}
                self.summary["preview"]=serde_json::json!(standard);
                match self.host.confirm("SYNTHETIC_SLEEP_FILE",id,&self.summary.to_string())? {
                    ReviewKind::Engineering => Ok(ReviewKind::Engineering),
                    _ => Err(Error::new("SOURCE_NOT_ADMITTED")),
                }
            }
        }
        let profile = crate::retirement::profile(&self.conn)?;
        if !self.scope.is_connect() || self.scope.is_production() || !synthetic_pair_profile(&profile)
            || session.release_channel()? != "LOCAL_HOST_UI"
        { return Err(Error::new("SOURCE_NOT_ADMITTED")); }
        self.require_connect(session, clock)?;
        period.recheck(clock)?;
        if cancel() {return Err(Error::new("CANCELLED"));}
        if self.official_file_lookup(session, None, &clock.utc())?.is_some() {
            return Err(Error::new("QUERY_ORIGINAL_REQUEST"));
        }
        let (input, summary) = ptds_app::official_oura::inspect(bytes, "SYNTHETIC", period)?;
        if summary.steps != 0 || summary.sleep_segments == 0
            || summary.sleep_segments + summary.naps != summary.retained_rows
        { return Err(Error::new("SLEEP_FILE_REQUIRED")); }
        let selection = sleep_selection(period)?;
        let mut gate = Gate { host:review, summary:serde_json::json!({
            "selection":selection,"source_kind":"OURA_EXPORT","sha256":input.original.sha256,
            "rows":summary.retained_rows,"segments":summary.sleep_segments,"naps":summary.naps
        }) };
        let id=session.ingest(input,ids,clock)?;
        let result=(|| {
            period.recheck(clock)?;
            let mut save=session.prepare_save(&id,&mut gate,clock)?;
            self.require_connect(session,clock)?;
            period.recheck(clock)?;
            if cancel() {return Err(Error::new("CANCELLED"));}
            let result=self.save_inner(session,&mut save,clock,cancel,None,SavePath::SyntheticSleep(selection));
            if let Err(e)=&result {
                let _=self.rejection(session,"SAVE",save.request(),e.code,&clock.utc());
            }
            result
        })();
        session.cancel_preview(&id)?;
        result
    }

    fn save_inner(
        &mut self,
        session: &Session,
        save: &mut PreparedSave,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
        place: Option<&crate::catalog::FileLocation>,
        path: SavePath,
    ) -> Result<Receipt> {
        let c = self.context(session)?;
        let profile=crate::retirement::profile(&self.conn)?;
        if save.candidate().extraction.as_ref().is_some_and(|e|e.mapping_version=="EXAM-SCREEN/2") || matches!(save.candidate().locations.first(),Some(ptds_app::source::Locator::WorkbookCell{..}|ptds_app::source::Locator::MappedCsvRecord{..})) {
            #[cfg(feature="file-engineering")]
            if self.scope.is_production() || !crate::file_schema::enabled(&self.conn)? {return Err(Error::new("FILE_SCHEMA_REQUIRED"))}
            #[cfg(not(feature="file-engineering"))]
            return Err(Error::new("FILE_SCHEMA_REQUIRED"));
        }
        if save.candidate().origin_kind==ptds_app::official_oura::ORIGIN {
            let admitted = match path {
                SavePath::Regular => profile.is_connection_only(),
                #[cfg(feature = "file-engineering")]
                SavePath::SyntheticSleep(_) => synthetic_pair_profile(&profile) && save.origin()=="ENGINEERING",
            };
            if !admitted || save.candidate().rows.iter().any(|r|r.nature!=profile.nature)
                || session.release_channel()? !="LOCAL_HOST_UI" || (self.scope.is_production() && save.origin()!="INTERACTIVE_UNVERIFIED")
                || save.selected().len()!=save.candidate().rows.len() || !save.candidate().edits.is_empty() {
                return Err(Error::new("SOURCE_NOT_ADMITTED"));
            }
            if let Some(old)=self.official_file_receipt(session,Some(&save.candidate().original.sha256),&clock.utc())? {
                return Ok(old);
            }
        } else if profile.nature == "REAL" {
            return Err(Error::new("SOURCE_NOT_ADMITTED"));
        }
        let digest = save.command_digest()?;
        if let Some(r) = original_receipt(&self.conn, save.request(), &digest)? {
            self.transact(|tx| {
                check_context(tx, session, &c.space, &c.principal)?;
                audit(
                    tx,
                    &c,
                    "RECEIPT",
                    save.request(),
                    "BUSINESS",
                    session.release_channel()?,
                    &clock.utc(),
                )?;
                Ok(())
            })?;
            return Ok(r);
        }
        crate::grants::request_unused(&self.conn, save.request())?;
        session.validate(save, clock)?;
        if save.candidate().source_kind == ptds_app::source::SourceKind::SyntheticEvent {
            return Err(Error::new("CONTINUOUS_GRANT_REQUIRED"));
        }
        business(&self.conn)?;
        if cancel() {
            return Err(Error::new("CANCELLED_NOT_COMMITTED"));
        }
        // All decoding, canonicalization and wall-clock acquisition precede the write transaction.
        let confirmation = match path {
            SavePath::Regular => text(&save.confirmation_record())?,
            #[cfg(feature="file-engineering")]
            SavePath::SyntheticSleep(selection) => {
                let mut record=save.confirmation_record();
                record["synthetic_sleep_selection"]=selection;
                text(&record)?
            }
        };
        let parsed = save.candidate().clone();
        let source = save.source().to_owned();
        let request = save.request().to_owned();
        let utc = clock.utc();
        let mut rows = Vec::new();
        let mut refs = Vec::new();
        for n in save.selected() {
            let index = (*n - 1) as usize;
            let row = &parsed.rows[index];
            let id = save.observation_ids()[index].clone();
            rows.push((id.clone(), *n, text(&canonical::value(row)?)?));
            refs.push(ObservationRef {
                observation_id: id,
                revision: "1".into(),
            });
        }
        let locations =
            text(&serde_json::json!({"coordinates":parsed.locations,"ids":parsed.locator_ids}))?;
        let current = revision(&self.conn)?;
        let next = current
            .checked_add(1)
            .ok_or_else(|| Error::new("OVERFLOW"))?;
        let expected_history = (history_revision(&self.conn)? + 1).to_string();
        let expected_audit: i64 = self
            .conn
            .query_row("SELECT coalesce(max(seq),0)+1 FROM access_event", [], |r| {
                r.get(0)
            })
            .map_err(db)?;
        let receipt = Receipt {
            space: c.space.clone(),
            principal: c.principal.clone(),
            request_id: request.clone(),
            command_digest: digest.clone(),
            status: "COMMITTED".into(),
            source_id: source.clone(),
            observations: refs,
            data_revision: next.to_string(),
            history_revision: expected_history.clone(),
            audit_seq: expected_audit.to_string(),
            branch_id: c.branch.clone(),
        };
        let receipt_body = text(&canonical::value(&receipt)?)?;
        self.transact(|tx|{check_context(tx,session,&c.space,&c.principal)?;business(tx)?;if revision(tx)?!=current{return Err(Error::new("VERSION_CONFLICT"))}save.consume(session,clock)?;
 tx.execute("UPDATE space SET raw_bytes=raw_bytes+?1,version_count=version_count+?2,data_revision=?3",params![parsed.bytes.len() as i64,rows.len() as i64,next]).map_err(db)?;
 tx.execute("INSERT INTO source VALUES(?1,?8,?2,?3,?4,'AVAILABLE',?5,?6,NULL,?7)",params![source,parsed.original.sha256,parsed.bytes.len() as i64,parsed.bytes,locations,parsed.csv_bom.unwrap_or(false),utc,serde_json::to_value(&parsed.source_kind).map_err(|_|Error::new("INVALID_SOURCE"))?.as_str().ok_or_else(||Error::new("INVALID_SOURCE"))?]).map_err(db)?;
 if let Some(place)=place { place.record(tx,&source)?; }
 for (i,(id,ordinal,body)) in rows.iter().enumerate(){if i%256==0&&cancel(){return Err(Error::new("CANCELLED_NOT_COMMITTED"))}tx.execute("INSERT INTO observation(observation_id,revision,source_id,record_ordinal,status,previous_revision,recorded_at,row_json) VALUES(?1,1,?2,?3,'ACTIVE',NULL,?4,?5)",params![id,source,*ordinal as i64,utc,body]).map_err(db)?;}

 if audit(tx,&c,"SAVE",&source,"BUSINESS",session.release_channel()?,&utc)?!=expected_audit || (history_revision(tx)?+1).to_string()!=expected_history{return Err(Error::new("VERSION_CONFLICT"))};finish(tx,&request,&digest,&confirmation,&receipt_body,&utc)?;
 if cancel(){return Err(Error::new("CANCELLED_NOT_COMMITTED"))}Ok(receipt)})
    }
    fn amend_inner(
        &mut self,
        session: &Session,
        action: &mut Action,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Receipt> {
        let c = self.context(session)?;
        let op = action.operation().to_owned();
        if !["CORRECT", "RETRACT"].contains(&op.as_str()) {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        let payload = action.payload();
        let id = payload["observation_id"]
            .as_str()
            .ok_or_else(|| Error::new("INVALID_INPUT"))?
            .to_owned();
        let expected = payload["expected_revision"]
            .as_str()
            .ok_or_else(|| Error::new("INVALID_INPUT"))?
            .parse::<i64>()
            .map_err(|_| Error::new("INVALID_INPUT"))?;
        let request = action.request().to_owned();
        let digest = action.digest().to_owned();
        if let Some(r) = original_receipt(&self.conn, &request, &digest)? {
            self.transact(|tx| {
                audit(
                    tx,
                    &c,
                    "RECEIPT",
                    &request,
                    "BUSINESS",
                    session.release_channel()?,
                    &clock.utc(),
                )?;
                Ok(())
            })?;
            return Ok(r);
        }
        crate::grants::request_unused(&self.conn, &request)?;
        let replacement = if op == "CORRECT" {
            let raw = payload["replacement_csv"]
                .as_str()
                .ok_or_else(|| Error::new("INVALID_INPUT"))?;
            let parsed = ptds_app::csv_input::parse_correction(
                raw.as_bytes().to_vec(),
                &ptds_app::definitions()?,
                &crate::retirement::profile(&self.conn)?,
                cancel,
            )?;
            if parsed.rows.len() != 1 {
                return Err(Error::new("INVALID_INPUT"));
            }
            {
                let mut candidate = parsed.into_candidate();
                candidate.original.original_id = request.clone();
                candidate.locator_ids = (0..candidate.locations.len())
                    .map(|i| format!("{request}:locator:{i}"))
                    .collect();
                for row in candidate
                    .rows
                    .iter_mut()
                    .chain(candidate.base_rows.iter_mut())
                {
                    let i = candidate
                        .locations
                        .iter()
                        .position(|l| l == &row.location)
                        .ok_or_else(|| Error::new("LOCATOR_MISSING"))?;
                    row.locator_id = candidate.locator_ids[i].clone();
                }
                candidate.validate_correction(&crate::retirement::profile(&self.conn)?)?;
                Some(candidate)
            }
        } else {
            None
        };
        let old = crate::query::load_one(&self.conn, &id)?
            .ok_or_else(|| Error::new("REFERENCE_UNKNOWN"))?;
        if old.revision != expected.to_string() || old.status != "ACTIVE" {
            return Err(Error::new("VERSION_CONFLICT"));
        }
        if replacement
            .as_ref()
            .is_some_and(|r| r.rows[0].nature != old.row.nature)
        {
            return Err(Error::new("NATURE_MISMATCH"));
        }
        let utc = clock.utc();
        let next = expected
            .checked_add(1)
            .ok_or_else(|| Error::new("OVERFLOW"))?;
        let (source, row, locations, kind) = if let Some(ref p) = replacement {
            (
                request.clone(),
                p.rows[0].clone(),
                text(&serde_json::json!({"coordinates":p.locations,"ids":p.locator_ids}))?,
                "ACTIVE",
            )
        } else {
            (
                old.source_id.clone(),
                old.row.clone(),
                String::new(),
                "RETRACTED",
            )
        };
        let body = text(&canonical::value(&row)?)?;
        let history = text(&action.history())?;
        let old_version = revision(&self.conn)?;
        let revision = old_version
            .checked_add(1)
            .ok_or_else(|| Error::new("OVERFLOW"))?;
        let expected_history = (history_revision(&self.conn)? + 1).to_string();
        let expected_audit: i64 = self
            .conn
            .query_row("SELECT coalesce(max(seq),0)+1 FROM access_event", [], |r| {
                r.get(0)
            })
            .map_err(db)?;
        let receipt = Receipt {
            space: c.space.clone(),
            principal: c.principal.clone(),
            request_id: request.clone(),
            command_digest: digest.clone(),
            status: "COMMITTED".into(),
            source_id: source.clone(),
            observations: vec![ObservationRef {
                observation_id: id.clone(),
                revision: next.to_string(),
            }],
            data_revision: revision.to_string(),
            history_revision: expected_history.clone(),
            audit_seq: expected_audit.to_string(),
            branch_id: c.branch.clone(),
        };
        let receipt_body = text(&canonical::value(&receipt)?)?;
        self.transact(|tx|{check_context(tx,session,&c.space,&c.principal)?;business(tx)?;if crate::revision(tx)?!=old_version{return Err(Error::new("VERSION_CONFLICT"))}let now:i64=tx.query_row("SELECT max(revision) FROM observation WHERE observation_id=?1",[&id],|r|r.get(0)).map_err(db)?;if now!=expected{return Err(Error::new("VERSION_CONFLICT"))}action.consume(session,clock)?;if cancel(){return Err(Error::new("CANCELLED_NOT_COMMITTED"))}
 if let Some(p)=replacement{tx.execute("INSERT INTO source VALUES(?1,'MANUAL_CORRECTION',?2,?3,?4,'AVAILABLE',?5,?6,?7,?8)",params![source,p.original.sha256,p.bytes.len() as i64,p.bytes,locations,p.csv_bom.unwrap_or(false),old.source_id,utc]).map_err(db)?;tx.execute("UPDATE space SET raw_bytes=raw_bytes+?1",[p.bytes.len() as i64]).map_err(db)?;}
 tx.execute("INSERT INTO observation(observation_id,revision,source_id,record_ordinal,status,previous_revision,recorded_at,row_json) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![id,next,source,row.ordinal,kind,expected,utc,body]).map_err(db)?;
 tx.execute("UPDATE space SET version_count=version_count+1,data_revision=?1",[revision]).map_err(db)?;

 if audit(tx,&c,&op,&id,"BUSINESS",session.release_channel()?,&utc)?!=expected_audit || (history_revision(tx)?+1).to_string()!=expected_history{return Err(Error::new("VERSION_CONFLICT"))};finish(tx,&request,&digest,&history,&receipt_body,&utc)?;Ok(receipt)})
    }
}
