//! Read comparable saved report results and seven-day observation windows.
use super::*;

pub(super) const CURRENT_POINTS: &str = "WITH current_points AS (
                SELECT o.observation_id AS id, o.revision, CASE WHEN json_extract(first.row_json,'$.location.type')='OURA_METRIC' THEN 'OURA_API'
                  WHEN json_extract(first.row_json,'$.location.type')='OURA_EXPORT_ROW' THEN 'OURA_EXPORT'
                  WHEN json_extract(first.row_json,'$.location.type')='GARMIN_PERSONAL_DAY' THEN 'GARMIN_PERSONAL_API'
                  WHEN json_extract(first.row_json,'$.location.type')='EIGHT_SLEEP_READING' THEN 'EIGHT_SLEEP_API'
                  WHEN s.source_kind='PROVIDER_API' THEN COALESCE((
                    SELECT CASE json_extract(pg.body,'$.provider') WHEN 'WHOOP' THEN 'WHOOP_API' WHEN 'OURA' THEN 'OURA_API' END
                    FROM provider_page pg WHERE pg.source_id=first.source_id LIMIT 1),s.source_kind)
                  WHEN s.source_kind='SYNTHETIC_EVENT' AND json_extract(first.row_json,'$.note')='GARMIN_DAILY_PUSH' THEN 'GARMIN_PUSH'
                  WHEN s.source_kind='SYNTHETIC_EVENT' AND json_extract(first.row_json,'$.note')='SOMA_LOCAL_SDK' THEN 'SOMA_SDK'
                  ELSE s.source_kind END AS kind,
                  coalesce(CASE WHEN json_extract(first.row_json,'$.location.type')='EIGHT_SLEEP_READING' THEN json_extract(first.row_json,'$.location.connection_id')||':'||json_extract(first.row_json,'$.location.side') END,json_extract(first.row_json,'$.location.location.connection_id'),json_extract(first.row_json,'$.location.connection_id'),json_extract(first.row_json,'$.location.stream_id'),first.source_id) AS origin,
                  coalesce(json_extract(o.row_json,'$.location.location.vendor_day'),json_extract(o.row_json,'$.location.vendor_day'),
                    nullif(json_extract(o.row_json,'$.observed_date'),''),
                    nullif(substr(json_extract(o.row_json,'$.observed_at'),1,10),'')) AS day,
                  coalesce(json_extract(o.row_json,'$.location.evidence.kind'),'') AS record_kind,
                  json_extract(o.row_json,'$.metric_id') AS metric,
                  json_extract(o.row_json,'$.value_state') AS value_state,
                  json_extract(o.row_json,'$.canonical_value') AS value,
                  json_extract(o.row_json,'$.unit') AS unit,
                  coalesce(json_extract(o.row_json,'$.location.location.sleep_type'),json_extract(o.row_json,'$.location.sleep_type')) AS episode,
                  coalesce(json_extract(o.row_json,'$.location.location.cycle_interval.start'),json_extract(o.row_json,'$.location.location.bedtime_start'),json_extract(o.row_json,'$.location.bedtime_start')) AS started,
                  coalesce(json_extract(o.row_json,'$.location.location.cycle_interval.end'),json_extract(o.row_json,'$.location.location.bedtime_end'),json_extract(o.row_json,'$.location.bedtime_end')) AS ended,
                  nullif(json_extract(o.row_json,'$.observed_at'),'') AS observed_at,
                  CASE WHEN json_extract(first.row_json,'$.location.type')='GARMIN_PERSONAL_DAY' THEN 'garmin-cn'
                       WHEN s.source_kind='SYNTHETIC_EVENT' THEN json_extract(CAST(s.original AS TEXT),'$.origin.device') END AS device_name
                FROM observation o JOIN observation first ON first.observation_id=o.observation_id AND first.revision=1
                JOIN source s ON s.source_id=first.source_id
                WHERE o.status='ACTIVE' AND o.revision=(
                  SELECT max(v.revision) FROM observation v WHERE v.observation_id=o.observation_id))";

impl Store {

    /// Device panels share the selected local date. The inventory includes streams
    /// with older observations, so a quiet week still has seven visible slots.
    pub fn catalog_device_series(&mut self, session: &Session, day: &str, utc: &str) -> Result<Vec<Value>> {
        let last = ptds_app::provider_api::date(day)?;
        let mut dates = vec![last];
        for _ in 1..7 {
            dates.push(dates.last().unwrap().previous_day().ok_or(Error::new("INVALID_DATE"))?);
        }
        let days: Vec<String> = dates.iter().rev().map(ToString::to_string).collect();
        self.audited(session, "PAGE", "CATALOG_DEVICE_SERIES", utc, |c| {
            let query = format!("{CURRENT_POINTS}, device AS (
                SELECT * FROM current_points WHERE record_kind!='SNAPSHOT' AND kind IN
                  ('OURA_API','WHOOP_API','PROVIDER_API','GARMIN_PUSH','EIGHT_SLEEP_API','GARMIN_PERSONAL_API','SOMA_SDK','SYNTHETIC_EVENT')
            ), streams AS (
                SELECT kind,origin,metric,unit,min(day) first_day FROM device
                WHERE day IS NOT NULL GROUP BY kind,origin,metric,unit
            ) SELECT s.kind,s.origin,s.metric,s.unit,s.first_day,p.id,p.revision,p.day,
                   p.value_state,p.value,p.episode,p.started,p.ended
              FROM streams s LEFT JOIN device p ON p.kind=s.kind AND p.origin=s.origin
                AND p.metric=s.metric AND p.unit=s.unit AND p.day BETWEEN ?1 AND ?2
              ORDER BY s.kind,s.origin,s.metric,s.unit,p.day,p.id");
            let mut stmt=c.prepare(&query).map_err(db)?;
            let mut cursor=stmt.query(params![days[0],day]).map_err(db)?;
            let mut series=std::collections::BTreeMap::new();
            let mut bytes=0;
            while let Some(row)=cursor.next().map_err(db)? {
                let text=|i| row.get::<_,String>(i).map_err(db);
                let key=(text(0)?,text(1)?,text(2)?,text(3)?);
                let group=series.entry(key.clone()).or_insert_with(Vec::new);
                if let Some(id)=row.get::<_,Option<String>>(5).map_err(db)? {
                    let point=serde_json::json!({"kind":key.0,"origin":key.1,"metric":key.2,"unit":key.3,
                        "id":id,"revision":row.get::<_,i64>(6).map_err(db)?.to_string(),"day":text(7)?,
                        "state":text(8)?,"value":row.get::<_,Option<String>>(9).map_err(db)?,
                        "episode":row.get::<_,Option<String>>(10).map_err(db)?,
                        "started":row.get::<_,Option<String>>(11).map_err(db)?,
                        "ended":row.get::<_,Option<String>>(12).map_err(db)?});
                    bytes+=canonical::bytes(&point)?.len();
                    group.push(point);
                }
                if series.len()>256 || bytes>1_040_000 {return Err(Error::new("LIMIT_EXCEEDED"));}
            }
            Ok(series.into_iter().map(|((kind,origin,metric,unit),points)|serde_json::json!({
                "kind":kind,"origin":origin,"metric":metric,"unit":unit,"days":days,"points":points
            })).collect())
        })
    }

    /// Push days and local SDK measurements use the offset reported by their own
    /// stream. A stopped stream continues to show the present seven-day window.
    pub fn device_trend_series(&mut self,s:&Session,utc:&str)->Result<Vec<Value>> {
        let sources=self.audited(s,"PAGE","DEVICE_TREND_WINDOWS",utc,|c|{
            let mut q=c.prepare("WITH ordered AS (
                SELECT json_extract(row_json,'$.location.stream_id') stream,
                       coalesce(nullif(json_extract(row_json,'$.observed_date'),''),substr(json_extract(row_json,'$.observed_at'),1,10)) day,
                       CASE WHEN json_extract(row_json,'$.time_kind')='DATE' THEN json_extract(row_json,'$.utc_offset')
                            WHEN substr(json_extract(row_json,'$.observed_at'),-1)='Z' THEN '+00:00'
                            ELSE substr(json_extract(row_json,'$.observed_at'),-6) END zone,
                       json_extract(row_json,'$.metric_id') metric,json_extract(row_json,'$.unit') unit,
                       json_extract(row_json,'$.note') adapter,rowid rid
                FROM observation o WHERE status='ACTIVE' AND revision=(SELECT max(v.revision) FROM observation v WHERE v.observation_id=o.observation_id)
                AND EXISTS(SELECT 1 FROM ingest_event ie WHERE ie.observation_id=o.observation_id) AND json_extract(row_json,'$.note') IN ('GARMIN_DAILY_PUSH','SOMA_LOCAL_SDK')),
                windows AS (SELECT *,row_number() OVER(PARTITION BY stream ORDER BY day DESC,rid DESC) rank,
                            min(day) OVER(PARTITION BY stream) first_day FROM ordered)
                SELECT stream,metric,unit,adapter,zone,first_day,date(?1,zone) FROM windows WHERE rank=1 ORDER BY stream LIMIT 33").map_err(db)?;
            let rows=q.query_map([utc],|r|Ok(serde_json::json!({"origin":r.get::<_,String>(0)?,"metric":r.get::<_,String>(1)?,
                "unit":r.get::<_,String>(2)?,"kind":if r.get::<_,String>(3)?=="GARMIN_DAILY_PUSH"{"GARMIN_PUSH"}else{"SOMA_SDK"},
                "offset":r.get::<_,String>(4)?,"first_day":r.get::<_,String>(5)?,"end":r.get::<_,String>(6)?}))).map_err(db)?
                .collect::<std::result::Result<Vec<_>,_>>().map_err(db)?;
            if rows.len()>32{return Err(Error::new("LIMIT_EXCEEDED"));}
            Ok(rows)
        })?;
        let mut cache=std::collections::BTreeMap::new();
        let mut result=Vec::new();
        for mut source in sources {
            let day=source["end"].as_str().ok_or(Error::new("INVALID_DATE"))?;
            if !cache.contains_key(day){cache.insert(day.to_owned(),self.seven_day_trend(s,Some(day),utc)?);}
            let trend=cache.get(day).ok_or(Error::new("STORAGE_CORRUPT"))?;
            source["points"]=Value::Array(trend["points"].as_array().ok_or(Error::new("STORAGE_CORRUPT"))?.iter()
                .filter(|p|p["origin"]==source["origin"]&&p["kind"]==source["kind"]).cloned().collect());
            source["days"]=trend["days"].clone();result.push(source);
        }
        Ok(result)
    }
    /// A companion WHOOP connection includes the current day, even in a space
    /// whose original Oura connection ends its window on the previous day.
    pub fn companion_whoop_trend(&mut self, session: &Session, utc: &str) -> Result<Option<Value>> {
        let owner = session.context()?;
        let zone = self.audited(session, "PAGE", "WHOOP_TREND_CALENDAR", utc, |c| Self::whoop_trend_zone(c, owner))?;
        let Some(zone) = zone else { return Ok(None) };
        let today = ptds_app::oura_calendar::vendor_today(utc, &zone)?.to_string();
        let mut trend = self.trend_for_source(session, Some(&today), Some("WHOOP_API"), utc)?;
        trend["zone"] = Value::String(zone);
        Ok(Some(trend))
    }
    /// Return effective points for one complete calendar window and one Store revision.
    /// A read that exceeds the IPC bound fails as a whole, never as a partial trend.
    pub fn seven_day_trend(
        &mut self, session: &Session, end_day: Option<&str>, utc: &str,
    ) -> Result<Value> {
        self.trend_for_source(session, end_day, None, utc)
    }
    pub fn catalog_non_device_trend(&mut self,session:&Session,utc:&str)->Result<Value> {
        self.trend_for_source(session,None,Some("NON_DEVICE"),utc)
    }
    fn trend_for_source(
        &mut self, session: &Session, end_day: Option<&str>, source_kind: Option<&str>, utc: &str,
    ) -> Result<Value> {
        if let Some(day) = end_day { ptds_app::provider_api::date(day)?; }
        let owner = session.context()?;
        self.audited(session, "PAGE", "SEVEN_DAY_TREND", utc, |c| {
            let points = CURRENT_POINTS;
            let end: Option<String> = match end_day {
                Some(day) => Some(day.to_owned()),
                None => Some(Self::trend_end(c, owner, utc)?),
            };
            let mut days = Vec::new();
            let mut rows = Vec::new();
            if let Some(end) = end {
                let mut day = ptds_app::provider_api::date(&end)?;
                for i in 0..7 {
                    days.push(day.to_string());
                    if i != 6 { day = day.previous_day().ok_or_else(|| Error::new("INVALID_DATE"))?; }
                }
                days.reverse();
                let mut stmt = c.prepare(&format!("{points} SELECT id,revision,kind,origin,day,metric,value_state,value,unit,episode,started,ended FROM current_points
                    WHERE record_kind!='SNAPSHOT' AND day BETWEEN ?1 AND ?2 AND metric IN ('ACTIVITY.STEPS','SLEEP.PERIOD_DURATION','OXYGEN.SATURATION')
                    AND (?3 IS NULL OR kind=?3 OR (?3='NON_DEVICE' AND kind NOT IN
                    ('OURA_API','WHOOP_API','PROVIDER_API','GARMIN_PUSH','SOMA_SDK','SYNTHETIC_EVENT'))) ORDER BY day,metric,origin,id")).map_err(db)?;
                let mut cursor = stmt.query(params![days[0],end,source_kind]).map_err(db)?;
                let mut size = 0;
                while let Some(row) = cursor.next().map_err(db)? {
                    let text = |idx| row.get::<_, String>(idx).map_err(db);
                    let point = serde_json::json!({"id":text(0)?,"revision":row.get::<_,i64>(1).map_err(db)?.to_string(),
                        "kind":text(2)?,"origin":text(3)?,"day":text(4)?,"metric":text(5)?,
                        "state":text(6)?,"value":row.get::<_,Option<String>>(7).map_err(db)?,"unit":text(8)?,
                        "episode":row.get::<_,Option<String>>(9).map_err(db)?,
                        "started":row.get::<_,Option<String>>(10).map_err(db)?,"ended":row.get::<_,Option<String>>(11).map_err(db)?});
                    size += canonical::bytes(&point)?.len() + 1;
                    if size > 1_040_000 { return Err(Error::new("LIMIT_EXCEEDED")); }
                    rows.push(point);
                }
            }
            Ok(serde_json::json!({"days":days,"points":rows,"data_revision":revision(c)?.to_string()}))
        })
    }
    /// Bounded READ_WITH_AUDIT browser snapshot. Currentness is determined against
    /// the entire Store, before filtering/paging. Retraction never revives an older row.
    /// The Store interprets structural filters only; metric meaning belongs to consumers.
    /// Rank distinct report rows by exam date. A reimport keeps its own receipt. Among copies,
    /// an explicit edit or retraction wins; otherwise preserve the first ingested observation.
    pub fn recent_report_checks(&mut self, session: &Session, utc: &str) -> Result<Value> {
        let rows = self.audited(session, "PAGE", "RECENT_REPORT_CHECKS_V1", utc, |c| {
            let mut query = c.prepare("WITH copies AS (
                SELECT o.observation_id AS id,o.revision AS rev,o.source_id AS source,o.status,
                    row_number() OVER (
                        PARTITION BY s.source_kind,s.content_sha256,s.byte_length,base.record_ordinal,
                            CASE WHEN json_extract(base.row_json,'$.location.type') IN ('MAPPED_CSV_RECORD','WORKBOOK_CELL')
                                 THEN json_extract(base.row_json,'$.location') END,
                            json_extract(base.row_json,'$.metric_id'),json_extract(base.row_json,'$.note')
                        ORDER BY (o.revision>1) DESC,
                            CASE WHEN o.revision>1 THEN o.rowid END DESC,base.rowid
                    ) AS copy_rank,
                    json_extract(base.row_json,'$.note') AS original_method,
                    json_extract(o.row_json,'$.time_kind') AS effective_time_kind,
                    json_extract(o.row_json,'$.value_state') AS value_state,
                    json_extract(o.row_json,'$.metric_id') AS metric,json_extract(o.row_json,'$.unit') AS unit,
                    json_extract(o.row_json,'$.observed_date') AS day,json_extract(o.row_json,'$.utc_offset') AS offset,
                    json_extract(o.row_json,'$.note') AS method,json_extract(o.row_json,'$.canonical_value') AS value,
                    (SELECT r.request_id FROM receipt r WHERE json_extract(r.body,'$.source_id')=base.source_id LIMIT 1) AS original_request
                FROM observation o JOIN observation base ON base.observation_id=o.observation_id AND base.revision=1
                JOIN source s ON s.source_id=base.source_id
                WHERE s.source_kind IN ('CSV','IMAGE_OCR','XLSX')
                  AND o.revision=(SELECT max(v.revision) FROM observation v WHERE v.observation_id=o.observation_id)
                  AND json_extract(base.row_json,'$.value_state')='EXACT' AND json_extract(base.row_json,'$.time_kind')='DATE'
                  AND json_extract(base.row_json,'$.note') IN ('Exam: length','Exam: elapsed time')),
                ranked AS (SELECT *,row_number() OVER (PARTITION BY metric,unit,method,offset ORDER BY day DESC,id) AS rank
                    FROM copies WHERE copy_rank=1 AND status='ACTIVE' AND value_state='EXACT'
                      AND effective_time_kind='DATE' AND method=original_method AND value IS NOT NULL)
                SELECT id,rev,source,metric,unit,day,offset,method,value,original_request
                FROM ranked WHERE rank<=2 ORDER BY metric,unit,method,offset,rank LIMIT 257").map_err(db)?;
            let mut cursor = query.query([]).map_err(db)?;
            let mut result = Vec::new();
            while let Some(row) = cursor.next().map_err(db)? {
                if result.len()==256 {return Err(Error::new("LIMIT_EXCEEDED"));}
                let text=|column| row.get::<_,String>(column).map_err(db);
                result.push(serde_json::json!({"id":text(0)?,"revision":row.get::<_,i64>(1).map_err(db)?.to_string(),
                    "source":text(2)?,"metric":text(3)?,"unit":text(4)?,"day":text(5)?,"offset":text(6)?,
                    "method":text(7)?,"value":text(8)?,"original_request":text(9)?}));
            }
            Ok(result)
        })?;
        let mut groups=Vec::new();
        for pair in rows.chunk_by(|a,b| ["metric","unit","method","offset"].iter().all(|key| a[key]==b[key])) {
            let change=if let [recent,prior]=pair {
                if recent["day"]==prior["day"] {None} else {
                    use ptds_core::numeric::Decimal;
                    let read=|v:&Value| Decimal::parse(v["value"].as_str().unwrap_or_default());
                    Some(Decimal::from_coefficient(read(recent)?.coefficient()-read(prior)?.coefficient())?.canonical())
                }
            }else{None};
            groups.push(serde_json::json!({"records":pair,"change":change}));
        }
        Ok(Value::Array(groups))
    }
}
