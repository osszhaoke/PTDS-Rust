use super::*;

pub(super) const COMMIT_ORDER:&str="julianday(at) DESC,
    coalesce((SELECT CAST(json_extract(r.body,'$.data_revision') AS INTEGER) FROM receipt r WHERE r.request_id=assets.original),
             (SELECT max(snapshot) FROM access_event e WHERE e.scope=assets.original AND e.class='BUSINESS'),0) DESC,
    at DESC,original DESC";

// All callers supply a bounded page of receipt identities. String-only references
// in older provider receipts get their revision from provider_version.
pub(super) const RECEIPT_REFS:&str="refs(original,id,rev) AS (
    SELECT p.original,v.observation_id,v.revision FROM page p JOIN provider_version v ON v.request_id=p.original
    UNION SELECT p.original,o.observation_id,o.revision FROM page p JOIN observation o ON o.source_id=p.source
        WHERE p.title IN ('Garmin Personal API','Eight Sleep API')
    UNION SELECT p.original,json_extract(j.value,'$.observation_id'),json_extract(j.value,'$.revision')
        FROM page p JOIN batch_receipt r ON r.request_id=p.original JOIN json_each(r.body,'$.observations') j
    UNION SELECT p.original,json_extract(j.value,'$.observation_id'),json_extract(j.value,'$.revision')
        FROM page p JOIN provider_receipt r ON r.request_id=p.original JOIN json_each(r.body,'$.input_observations') j
        WHERE j.type='object')";

pub(super) fn attach_device_metrics(c:&Connection,rows:&mut [Value])->Result<()> {
    let mut devices=Vec::new();
    let mut positions=std::collections::HashMap::new();
    for (index,row) in rows.iter_mut().enumerate() {
        let source=row.as_object_mut().and_then(|r|r.remove("source"));
        if row["kind"]!="DEVICE" {continue;}
        positions.insert(row["original"].as_str().ok_or(Error::new("INVALID_QUERY"))?.to_owned(),index);
        devices.push(json!([row["original"],source,row["title"]]));
        row["metrics"]=json!([]);row["first"]=Value::Null;row["last"]=Value::Null;
    }
    if devices.is_empty(){return Ok(());}
    let sql=format!("WITH page(original,source,title) AS MATERIALIZED (
        SELECT json_extract(value,'$[0]'),json_extract(value,'$[1]'),json_extract(value,'$[2]') FROM json_each(?1)
        ), {RECEIPT_REFS}, measures AS (
        SELECT refs.original,json_extract(o.row_json,'$.metric_id') metric,
           coalesce(nullif(json_extract(o.row_json,'$.location.location.vendor_day'),''),
                    nullif(json_extract(o.row_json,'$.location.vendor_day'),''),
                    nullif(json_extract(o.row_json,'$.observed_date'),''),
                    nullif(substr(json_extract(o.row_json,'$.observed_at'),1,10),'')) day
        FROM refs JOIN observation o ON o.observation_id=refs.id AND o.revision=refs.rev)
        SELECT original,metric,min(day),max(day) FROM measures GROUP BY original,metric ORDER BY original,metric");
    let mut stmt=c.prepare(&sql).map_err(db)?;
    let mut cursor=stmt.query([json!(devices).to_string()]).map_err(db)?;
    while let Some(record)=cursor.next().map_err(db)? {
        let original:String=record.get(0).map_err(db)?;
        let row=&mut rows[positions[&original]];
        let metric:String=record.get(1).map_err(db)?;
        row["metrics"].as_array_mut().expect("initialized metrics").push(json!(metric));
        for (column,key,first) in [(2,"first",true),(3,"last",false)] {
            if let Some(day)=record.get::<_,Option<String>>(column).map_err(db)? {
                if row[key].as_str().is_none_or(|old| if first{day.as_str()<old}else{day.as_str()>old}){row[key]=json!(day);}
            }
        }
    }
    Ok(())
}

/// Committed device assets in the same directory and snapshot used for point-back.
/// Dates describe measurements in the saved receipt; sorting uses commit time.
impl Store {
    pub fn saved_device_sources(&mut self,s:&Session,utc:&str)->Result<Vec<String>>{
        self.audited(s,"PAGE","DEVICE_SAVED_ASSETS",utc,|c|{
            let sql=format!("{} SELECT DISTINCT title FROM assets WHERE kind='DEVICE'",device_directory_sql());
            let mut q=c.prepare(&sql).map_err(db)?;
            q.query_map([],|r|r.get(0)).map_err(db)?.collect::<std::result::Result<Vec<_>,_>>().map_err(db)
        })
    }
    pub fn device_saves(&mut self, session: &Session, brand: &str, offset: u64, utc: &str) -> Result<Value> {
        let titles = match brand {
            "GARMIN" => ("Garmin Personal API", "Garmin"),
            "OURA" => ("Oura API", "Oura API"),
            "WHOOP" => ("WHOOP API", "WHOOP API"),
            "EIGHT_SLEEP" => ("Eight Sleep API", "Eight Sleep API"),
            _ => return Err(Error::new("INVALID_QUERY")),
        };
        if offset > 1_000_000 { return Err(Error::new("INVALID_QUERY")); }
        self.audited(session, "PAGE", "DEVICE_SAVED_ASSETS", utc, |c| {
            let sql = format!("{} SELECT original,at,title,source FROM assets
                WHERE kind='DEVICE' AND title IN (?1,?2)
                ORDER BY {COMMIT_ORDER} LIMIT 13 OFFSET ?3", device_directory_sql());
            let mut query = c.prepare(&sql).map_err(db)?;
            let mut rows = query.query_map(params![titles.0,titles.1,offset as i64], |row| Ok(json!({
                "kind":"DEVICE","original":row.get::<_,String>(0)?,"at":row.get::<_,String>(1)?,
                "title":row.get::<_,String>(2)?,"source":row.get::<_,String>(3)?
            }))).map_err(db)?.collect::<std::result::Result<Vec<_>,_>>().map_err(db)?;
            let more=rows.len()>12;
            rows.truncate(12);
            attach_device_metrics(c,&mut rows)?;
            Ok(json!({"rows":rows,"more":more,"page_size":12,"offset":offset,"revision":crate::revision(c)?.to_string()}))
        })
    }
}
