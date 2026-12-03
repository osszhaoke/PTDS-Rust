//! Version-specific observation lookup and bounded historical pagination.
use super::*;

impl Store {
    pub fn page(
        &mut self,
        session: &Session,
        offset: u64,
        utc: &str,
    ) -> Result<Vec<StoredObservation>> {
        self.audited(
            session,
            "PAGE",
            &format!("ALL_VERSIONS:{offset}:200"),
            utc,
            |c| {
                let rows = load_page(c, offset, false, 200)?;
                if canonical::bytes(&canonical::value(&rows)?)?.len() > 1_048_576 {
                    return Err(Error::new("LIMIT_EXCEEDED"));
                }
                Ok(rows)
            },
        )
    }
    pub fn observation_page(
        &mut self,
        session: &Session,
        offset: u64,
        filters: &Value,
        effective_only: bool,
        utc: &str,
    ) -> Result<Value> {
        let object = filters.as_object().ok_or_else(|| Error::new("INVALID_QUERY"))?;
        if object.keys().any(|k| !["metric", "source", "date", "kind", "observation", "revision", "request"].contains(&k.as_str())) {
            return Err(Error::new("INVALID_QUERY"));
        }
        let text = |key: &str| -> Result<String> {
            match object.get(key) {
                None => Ok(String::new()),
                Some(Value::String(s)) if s.len() <= 128 => Ok(s.clone()),
                _ => Err(Error::new("INVALID_QUERY")),
            }
        };
        let metric = text("metric")?;
        let source = text("source")?;
        let date = text("date")?;
        let kind = text("kind")?;
        let observation_id = text("observation")?;
        let request = text("request")?;
        let revision_text = text("revision")?;
        let selected_revision = if revision_text.is_empty() { 0 } else {
            revision_text.parse::<i64>().ok().filter(|v| *v>0 && v.to_string()==revision_text && !observation_id.is_empty()).ok_or(Error::new("INVALID_QUERY"))?
        };
        if !["","PROVIDER_API","CSV","IMAGE_OCR","MANUAL_CORRECTION","SYNTHETIC_EVENT"].contains(&kind.as_str()) {
            return Err(Error::new("INVALID_QUERY"));
        }
        for id in [&observation_id,&request] { if !id.is_empty() { opaque(id)?; } }
        let scope = if ptds_app::host_contract::is_health_schema(crate::recovery::storage_header(&self.conn)?) {
            "HEALTH9_OBSERVATION_PAGE".to_owned()
        } else { canonical::digest("input/1", &serde_json::json!({
            "format":"observation-query/1","offset":offset.to_string(),"filters":filters,"effective_only":effective_only
        }))? };
        self.audited(session, "PAGE", &scope, utc, |c| {
            let latest = "(SELECT max(v.revision) FROM observation v WHERE v.observation_id=o.observation_id)";
            let from = "FROM observation o JOIN source s ON s.source_id=o.source_id
                LEFT JOIN observation base ON base.observation_id=o.observation_id AND base.revision=1
                LEFT JOIN source origin ON origin.source_id=base.source_id";
            let predicate = format!("WHERE (?1=0 OR (o.revision={latest} AND o.status='ACTIVE'))
                AND (?2='' OR json_extract(o.row_json,'$.metric_id')=?2)
                AND (?3='' OR instr(o.source_id,?3)>0)
                AND (?4='' OR coalesce(nullif(json_extract(o.row_json,'$.observed_date'),''),
                    json_extract(o.row_json,'$.location.location.vendor_day'),json_extract(o.row_json,'$.location.vendor_day'),
                    nullif(substr(json_extract(o.row_json,'$.observed_at'),1,10),''))=?4)
                AND (?5='' OR s.source_kind=?5 OR (?5 IN ('CSV','IMAGE_OCR') AND origin.source_kind=?5))
                AND (?6='' OR o.observation_id=?6)
                AND (?8=0 OR o.revision=?8) AND (?7='' OR EXISTS (SELECT 1 FROM provider_version p WHERE p.observation_id=o.observation_id AND p.revision=o.revision AND p.request_id=?7)
                    OR EXISTS(SELECT 1 FROM receipt r, json_each(r.body,'$.observations') ref WHERE r.request_id=?7
                        AND json_extract(ref.value,'$.observation_id')=o.observation_id
                        AND CAST(json_extract(ref.value,'$.revision') AS INTEGER)=o.revision))");
            let total: i64 = c.query_row(&format!("SELECT count(*) {from} {predicate}"),
                params![effective_only, metric, source, date, kind, observation_id, request, selected_revision], |r| r.get(0)).map_err(db)?;
            // A changed/filter-reduced dataset keeps the final real page, never a phantom page.
            let last = if total == 0 { 0 } else { ((total as u64 - 1) / 200) * 200 };
            let offset = offset.min(last);
            let mut statement = c.prepare(&format!("SELECT {OBS_COLUMNS},{latest},s.source_kind,origin.source_kind,
                CASE WHEN json_extract(base.row_json,'$.location.type')='OURA_EXPORT_ROW' THEN 'OURA_EXPORT'
                     WHEN json_extract(base.row_json,'$.location.type')='OURA_METRIC' THEN 'OURA_API'
                     WHEN origin.source_kind='PROVIDER_API' THEN (
                       SELECT CASE json_extract(pg.body,'$.provider') WHEN 'WHOOP' THEN 'WHOOP_API'
                                  WHEN 'OURA' THEN 'OURA_API' END FROM provider_page pg WHERE pg.source_id=base.source_id LIMIT 1)
                     WHEN origin.source_kind='SYNTHETIC_EVENT' THEN CASE json_extract(base.row_json,'$.note')
                                  WHEN 'GARMIN_DAILY_PUSH' THEN 'GARMIN_PUSH' WHEN 'SOMA_LOCAL_SDK' THEN 'SOMA_SDK' END
                END {from} {predicate}
                ORDER BY o.observation_id,o.revision LIMIT 200 OFFSET ?9")).map_err(db)?;
            let tuples = statement.query_map(params![effective_only, metric, source, date, kind, observation_id, request, selected_revision,
                i64::try_from(offset).map_err(|_| Error::new("LIMIT_EXCEEDED"))?],
                |r| Ok((observation(r)?, r.get::<_, i64>(7)?, r.get::<_,String>(8)?, r.get::<_,Option<String>>(9)?,r.get::<_,Option<String>>(10)?))).map_err(db)?;
            let mut rows = Vec::new();
            for tuple in tuples {
                let (tuple, current_revision, source_kind, origin, displayed_kind) = tuple.map_err(db)?;
                let row = unpack(tuple)?;
                let is_current = row.revision == current_revision.to_string();
                let is_effective = is_current && row.status == "ACTIVE";
                let mut value = canonical::value(&row)?;
                if let Some(kind @ ("CSV" | "IMAGE_OCR")) = origin.as_deref() {
                    value["file_origin_kind"] = Value::String(kind.to_owned());
                }
                value["source_kind"] = match value["row"]["location"]["type"].as_str(){Some("OURA_METRIC")=>serde_json::json!("OURA_API"),Some("OURA_EXPORT_ROW")=>serde_json::json!("OURA_EXPORT"),_=>Value::String(source_kind)};
                if let Some(displayed) = displayed_kind {value["display_source_kind"] = Value::String(displayed);}

                value["current_revision"] = Value::String(current_revision.to_string());
                value["is_current"] = Value::Bool(is_current);
                value["is_effective"] = Value::Bool(is_effective);
                rows.push(value);
            }
            let result = serde_json::json!({"rows":rows,"offset":offset.to_string(),"page_size":"200",
                "end":offset.saturating_add(200)>=total as u64,"total":total.to_string(),
                "data_revision":revision(c)?.to_string(),"filters":filters,"effective_only":effective_only});
            if canonical::bytes(&result)?.len() > 1_048_576 { return Err(Error::new("LIMIT_EXCEEDED")); }
            Ok(result)
        })
    }
    pub fn source(&mut self, session: &Session, id: &str, utc: &str) -> Result<Source> {
        opaque(id)?;
        self.audited(session, "SOURCE", id, utc, |c| source_for_review(c, id))
    }
}

/// Host-owned snapshot cursor, never a caller-declared row limit or capability.
/// Append-only rowids freeze membership without holding a SQLite write lock.
pub struct HistoryCursor {
    context: Context,
    upper_rowid: i64,
    data_revision: i64,
    last: Option<(String, i64)>,
    ended: bool,
}
impl Store {
    pub fn begin_history(&mut self, session: &Session, utc: &str) -> Result<HistoryCursor> {
        let context = self.context(session)?;
        self.transact_reserved(|tx| {
            let upper = tx
                .query_row("SELECT coalesce(max(rowid),0) FROM observation", [], |r| {
                    r.get(0)
                })
                .map_err(db)?;
            let data = revision(tx)?;
            audit(
                tx,
                &context,
                "HISTORY_BEGIN",
                "COMPLETE_SPACE",
                "MAINTENANCE",
                session.release_channel()?,
                utc,
            )?;
            Ok(HistoryCursor {
                context: context.clone(),
                upper_rowid: upper,
                data_revision: data,
                last: None,
                ended: false,
            })
        })
    }
    pub fn history_page(
        &mut self,
        session: &Session,
        cursor: &mut HistoryCursor,
        utc: &str,
    ) -> Result<Value> {
        let ctx = self.context(session)?;
        if ctx != cursor.context {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        let (id, rev) = cursor.last.clone().unwrap_or_default();
        let rows=self.transact_reserved(|tx|{
            check_context(tx,session,&ctx.space,&ctx.principal)?;
            let mut q=tx.prepare(&format!("SELECT {OBS_COLUMNS} FROM observation o WHERE rowid<=?1 AND (observation_id>?2 OR (observation_id=?2 AND revision>?3)) ORDER BY observation_id,revision LIMIT 200")).map_err(db)?;
            let rows=q.query_map(params![cursor.upper_rowid,id,rev],observation).map_err(db)?.map(|r|unpack(r.map_err(db)?)).collect::<Result<Vec<_>>>()?;
            audit(tx,&ctx,"HISTORY_PAGE","COMPLETE_SPACE","MAINTENANCE",session.release_channel()?,utc)?;
            Ok(rows)
        })?;
        if let Some(last) = rows.last() {
            cursor.last = Some((
                last.observation_id.clone(),
                last.revision
                    .parse()
                    .map_err(|_| Error::new("STORAGE_CORRUPT"))?,
            ));
        }
        cursor.ended = rows.len() < 200;
        Ok(
            serde_json::json!({"snapshot":cursor.data_revision.to_string(),"rows":canonical::value(&rows)?,"end":cursor.ended}),
        )
    }
}
