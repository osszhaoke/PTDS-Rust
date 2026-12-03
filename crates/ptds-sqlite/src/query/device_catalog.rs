//! Read projections scoped to the active encrypted space. The durable observation
//! and revision are used for navigation, independent of translation or display units.
use super::*;
use super::trends::CURRENT_POINTS;

const DEVICE: &str = "kind IN ('GARMIN_PUSH','EIGHT_SLEEP_API','GARMIN_PERSONAL_API','SOMA_SDK','WHOOP_API','OURA_API','PROVIDER_API','SYNTHETIC_EVENT')";
const GROUP_PAGE: usize = 12;
const READING_PAGE: usize = 64;
const GROUP_BYTES: usize = 60_000;
const POINT_COLS: &str = "kind,origin,metric,unit,id,revision,day,value_state,value,episode,started,ended,observed_at,device_name";

fn point(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let text = |c| row.get::<_, String>(c);
    let opt = |c| row.get::<_, Option<String>>(c);
    Ok(serde_json::json!({
        "kind":text(0)?,"origin":text(1)?,"metric":text(2)?,"unit":text(3)?,
        "id":text(4)?,"revision":row.get::<_,i64>(5)?.to_string(),"day":text(6)?,
        "state":text(7)?,"value":opt(8)?,"episode":opt(9)?,"started":opt(10)?,
        "ended":opt(11)?,"observed_at":opt(12)?,"device_name":opt(13)?
    }))
}

impl Store {
    pub fn device_calendar_page(&mut self, session:&Session, day:&str, span:u64, offset:u64, utc:&str) -> Result<Value> {
        if !matches!(span,7|14|30) || offset>1_000_000 {return Err(Error::new("INVALID_QUERY"));}
        let mut date=ptds_app::provider_api::date(day)?;
        let mut days=vec![date.to_string()];
        for _ in 1..span {
            date=date.previous_day().ok_or(Error::new("INVALID_DATE"))?;
            days.push(date.to_string());
        }
        days.reverse();
        self.audited(session,"PAGE","DEVICE_CALENDAR_PAGE",utc,|c| {
            let sql=format!("{CURRENT_POINTS} SELECT kind,origin,metric,unit FROM current_points
                WHERE {DEVICE} AND record_kind!='SNAPSHOT' AND day IS NOT NULL GROUP BY kind,origin,metric,unit
                ORDER BY max(day BETWEEN ?3 AND ?4) DESC,kind,origin,metric,unit LIMIT ?1 OFFSET ?2");
            let mut stmt=c.prepare(&sql).map_err(db)?;
            let groups=stmt.query_map(params![(GROUP_PAGE+1) as i64,offset as i64,days[0],day],|r| Ok((
                r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?
            ))).map_err(db)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?;
            let more=groups.len()>GROUP_PAGE;
            let mut cards=Vec::new();
            let sql=format!("{CURRENT_POINTS} SELECT {POINT_COLS} FROM current_points WHERE record_kind!='SNAPSHOT' AND kind=?1 AND origin=?2
                AND metric=?3 AND unit=?4 AND day BETWEEN ?5 AND ?6 ORDER BY day,id");
            let mut query=c.prepare(&sql).map_err(db)?;
            for (kind,origin,metric,unit) in groups.into_iter().take(GROUP_PAGE) {
                let rows=query.query_map(params![kind,origin,metric,unit,days[0],day],point).map_err(db)?;
                let mut readings=Vec::new();
                let mut bytes=0;
                let mut oversized=false;
                for entry in rows {
                    let p=entry.map_err(db)?;
                    bytes+=canonical::bytes(&p)?.len();
                    if bytes>GROUP_BYTES {oversized=true;readings.clear();break;}
                    readings.push(p);
                }
                cards.push(serde_json::json!({"kind":kind,"origin":origin,"metric":metric,"unit":unit,
                    "days":days,"points":readings,"overflow":oversized}));
            }
            Ok(serde_json::json!({"groups":cards,"more":more,"offset":offset,"page_size":GROUP_PAGE}))
        })
    }

    /// A timed reading sorts by its measured instant, independent of arrival and
    /// vendor offset. A date-only observation keeps its own day and no invented time.
    pub fn device_timeline(&mut self, session:&Session, kind:&str, unit:&str, offset:u64, utc:&str)->Result<Value>{
        if !matches!(kind,"OURA_API"|"WHOOP_API"|"SOMA_SDK"|"GARMIN_PUSH") || offset>1_000_000 {
            return Err(Error::new("INVALID_QUERY"));
        }
        self.audited(session,"PAGE","DEVICE_OBSERVATION_TIMELINE",utc,|c|{
            let sql=format!("{CURRENT_POINTS}, readings AS (
                SELECT *,julianday(coalesce(ended,started,observed_at)) AS instant
                FROM current_points WHERE (kind=?1 OR (?1='GARMIN_PUSH' AND kind='GARMIN_PERSONAL_API')) AND day IS NOT NULL AND (?2='' OR device_name=?2)
            ) SELECT {POINT_COLS} FROM readings
              ORDER BY coalesce(date(instant,'localtime'),day) DESC,instant DESC,id,revision DESC LIMIT ?3 OFFSET ?4");
            let mut stmt=c.prepare(&sql).map_err(db)?;
            let mut rows=stmt.query_map(params![kind,unit,(READING_PAGE+1) as i64,offset as i64],point)
                .map_err(db)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?;
            let more=rows.len()>READING_PAGE;
            rows.truncate(READING_PAGE);
            Ok(serde_json::json!({"rows":rows,"more":more,"page_size":READING_PAGE,"offset":offset,
                                  "revision":revision(c)?.to_string()}))
        })
    }
    /// Without a series filter return the latest observed day for each series.
    /// A date-only episode cannot be ordered against a timed episode on that day.
    pub fn device_readings(&mut self, session:&Session, kind:&str, series:Option<(&str,&str,&str)>, offset:u64, utc:&str) -> Result<Value> {
        if !matches!(kind,"EIGHT_SLEEP_API"|"GARMIN_PUSH"|"SOMA_SDK"|"OURA_API"|"WHOOP_API"|"PROVIDER_API"|"SYNTHETIC_EVENT") || offset>1_000_000 {
            return Err(Error::new("INVALID_QUERY"));
        }
        let (origin,metric,unit)=series.unwrap_or(("","",""));
        if series.is_some() && ([origin,metric,unit].iter().any(|s|s.is_empty()||s.len()>256)) {return Err(Error::new("INVALID_QUERY"));}
        self.audited(session,"PAGE","DEVICE_READING_LIST",utc,|c|{
            let sql=format!("{CURRENT_POINTS}, readings AS (
                SELECT *, julianday(coalesce(ended,started,observed_at)) AS instant FROM current_points
                WHERE kind=?1 AND day IS NOT NULL AND (?2='' OR (origin=?2 AND metric=?3 AND unit=?4))
            ), ranked AS (SELECT *,max(day) OVER (PARTITION BY origin,metric,unit) AS last_day,
                max(instant) OVER (PARTITION BY origin,metric,unit,day) AS last_instant FROM readings)
                SELECT {POINT_COLS} FROM ranked WHERE ?2<>'' OR (day=last_day AND (instant IS NULL OR instant=last_instant))
                ORDER BY day DESC,instant DESC,origin,metric,unit,id LIMIT ?5 OFFSET ?6");
            let mut stmt=c.prepare(&sql).map_err(db)?;
            let mut rows=stmt.query_map(params![kind,origin,metric,unit,(READING_PAGE+1) as i64,offset as i64],point)
                .map_err(db)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?;
            let more=rows.len()>READING_PAGE;
            rows.truncate(READING_PAGE);
            // The cards below the first page describe the entire device. Use
            // current observations from this same audited read, across all pages.
            let present_metrics = if series.is_none() && offset == 0 {
                let sql = format!("{CURRENT_POINTS} SELECT DISTINCT metric FROM current_points
                    WHERE kind=?1 AND day IS NOT NULL ORDER BY metric");
                let mut metrics = c.prepare(&sql).map_err(db)?;
                metrics.query_map([kind], |r| r.get::<_,String>(0)).map_err(db)?
                    .collect::<rusqlite::Result<Vec<_>>>().map_err(db)?
            } else { Vec::new() };
            Ok(serde_json::json!({"rows":rows,"more":more,"offset":offset,"page_size":READING_PAGE,
                "present_metrics":present_metrics,"revision":revision(c)?.to_string()}))
        })
    }
}
