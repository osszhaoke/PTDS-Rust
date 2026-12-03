//! User-facing directory. All content and provenance reads go through this space's audited snapshot.
use super::*;
use rusqlite::OptionalExtension;
use serde_json::{Value, json};

pub(crate) mod manual;
pub mod reports;
mod delivery;
mod device_saves;
mod source_fields;

#[derive(Clone)]
pub struct FileLocation {
    pub path: String,
    pub device: u64,
    pub inode: u64,
    pub length: u64,
    pub digest: String,
}
impl FileLocation {
    pub(crate) fn check(&self, digest: &str, length: usize) -> Result<()> {
        let path = std::path::Path::new(&self.path);
        if !path.is_absolute() || path.file_name().is_none() || self.path.len() > 4096
            || self.path.chars().any(char::is_control) || self.inode == 0
            || length == 0 || length > 10 * 1024 * 1024 || self.length != length as u64
            || self.digest != digest {
            return Err(Error::new("IMPORT_BINDING"));
        }
        Ok(())
    }
    pub(crate) fn record(&self, conn: &Connection, source: &str) -> Result<()> {
        conn.execute_batch("CREATE TABLE IF NOT EXISTS catalog_file_location(
            source_id TEXT PRIMARY KEY REFERENCES source(source_id), label TEXT NOT NULL,
            path TEXT NOT NULL, device TEXT NOT NULL, inode TEXT NOT NULL) STRICT;").map_err(db)?;
        let label = std::path::Path::new(&self.path).file_name().and_then(|v| v.to_str())
            .ok_or(Error::new("IMPORT_BINDING"))?;
        conn.execute("INSERT INTO catalog_file_location VALUES(?1,?2,?3,?4,?5)",
            params![source,label,self.path,self.device.to_string(),self.inode.to_string()]).map_err(db)?;
        Ok(())
    }
}
pub(crate) fn has_manual(conn: &Connection) -> Result<bool> {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM confirmation WHERE json_extract(body,'$.operation')='MANUAL_SAVE')", [], |r|r.get(0)).map_err(db)
}
fn has_locations(conn: &Connection) -> Result<bool> {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='catalog_file_location' AND type='table')", [], |r|r.get(0)).map_err(db)
}
const DEVICE_ROWS:&str="SELECT 'DEVICE',r.request_id,r.request_id,c.recorded_at,CASE json_extract(c.body,'$.operation') WHEN 'EIGHT_SLEEP_SAVE' THEN 'Eight Sleep API' ELSE 'Garmin Personal API' END,
            json_extract(r.body,'$.source_id'),'API',NULL,0 FROM receipt r JOIN confirmation c USING(request_id)
            JOIN source src ON src.source_id=json_extract(r.body,'$.source_id')
          WHERE CASE WHEN src.source_kind='PROVIDER_API' THEN json_extract(c.body,'$.operation') END IN ('GARMIN_PERSONAL_SAVE','EIGHT_SLEEP_SAVE')
        UNION ALL
        SELECT 'DEVICE',r.request_id,r.request_id,t.recorded_at,coalesce(json_extract(r.body,'$.source'),
           (SELECT json_extract(pg.body,'$.provider') FROM provider_page pg WHERE pg.request_id=r.request_id LIMIT 1),'Device'),
           r.request_id,'API',NULL,0 FROM provider_receipt r JOIN job j ON j.job_id=r.request_id
           JOIN access_event t ON t.seq=CAST(json_extract(j.payload,'$.terminal_audit_seq') AS INTEGER)
           WHERE j.kind='PROVIDER_SYNC' AND j.state='COMMITTED' AND t.operation='PROVIDER_COMMIT'
        UNION ALL
        SELECT 'DEVICE',r.request_id,r.request_id,t.recorded_at,
           coalesce(CASE json_extract(i.body,'$.command.members[0].row.note')
                      WHEN 'GARMIN_DAILY_PUSH' THEN 'Garmin' WHEN 'SOMA_LOCAL_SDK' THEN 'Soma Loop' END,
                    json_extract(i.body,'$.command.events[0].original.provider'),
                    json_extract(i.body,'$.command.binding.device'),'Device'),r.request_id,'EVENT',NULL,0
           FROM batch_receipt r JOIN batch_intent i USING(request_id)
           JOIN access_event t ON t.seq=i.terminal_audit_seq WHERE i.state='COMMITTED'";
const ASSET_VIEW:&str="assets AS (
        SELECT kind,original,latest,at,
          CASE WHEN detail='API' THEN CASE upper(title)
            WHEN 'WHOOP' THEN 'WHOOP API' WHEN 'OURA' THEN 'Oura API'
            ELSE title END ELSE title END AS title,
          source,detail,form,retracted FROM raw_assets
      )";
const ASSET_COLUMNS:&str="raw_assets(kind,original,latest,at,title,source,detail,form,retracted)";
fn device_directory_sql()->String {
    format!("WITH {ASSET_COLUMNS} AS ({DEVICE_ROWS}), {ASSET_VIEW}")
}
pub(crate) fn directory_sql(conn: &Connection) -> Result<String> {
    directory_with_reports(conn, true)
}
fn directory_with_reports(conn: &Connection, include_review: bool) -> Result<String> {
    let review = if include_review { "coalesce(json_extract(c.body,'$.payload.review'),json_extract(c.body,'$.medical_material.review'))" } else { "NULL" };
    let locations = if has_locations(conn)? { "SELECT source_id,label FROM catalog_file_location" }
        else { "SELECT NULL AS source_id,NULL AS label WHERE 0" };
    Ok(format!("WITH places AS ({locations}),
      manual_entries AS (
        SELECT c.request_id, c.recorded_at, json_extract(c.body,'$.operation') AS op,
          json_extract(c.body,'$.payload.form') AS form, json_extract(r.body,'$.source_id') AS original,
          row_number() OVER(PARTITION BY json_extract(r.body,'$.source_id') ORDER BY
                            CAST(json_extract(r.body,'$.data_revision') AS INTEGER) DESC) AS rank
        FROM receipt r JOIN confirmation c USING(request_id)
        WHERE json_extract(c.body,'$.payload.format')='PTDS-MANUAL/1'),
      reports AS (SELECT r.request_id AS latest,json_extract(r.body,'$.source_id') AS original,c.recorded_at,
        json_extract(c.body,'$.payload.label') AS label,{review} AS form,
        row_number() OVER (PARTITION BY json_extract(r.body,'$.source_id') ORDER BY CAST(json_extract(r.body,'$.data_revision') AS INTEGER) DESC) AS rank
        FROM receipt r JOIN confirmation c USING(request_id) WHERE json_extract(c.body,'$.operation') IN ('IMPORT_REPORT','AMEND_REPORT','P0_IMPORT_AND_ADOPT')),
      {ASSET_COLUMNS} AS (
        SELECT 'FILE',c.request_id,c.request_id,c.recorded_at,coalesce(p.label,s.source_kind),s.source_id,s.source_kind,NULL,0
          FROM confirmation c JOIN receipt r USING(request_id) JOIN source s ON s.source_id=json_extract(r.body,'$.source_id')
          LEFT JOIN places p ON p.source_id=s.source_id
          WHERE json_extract(c.body,'$.operation')='SAVE' AND s.source_kind IN ('CSV','IMAGE_OCR','XLSX')
        UNION ALL SELECT 'FILE',original,latest,recorded_at,label,original,'REPORT',form,0 FROM reports WHERE rank=1
        UNION ALL
        SELECT 'MANUAL',m.original,m.request_id,m.recorded_at,
               json_extract(shown.form,'$.title'),m.original,'MANUAL',shown.form,m.op='MANUAL_RETRACT'
          FROM manual_entries m JOIN manual_entries shown ON shown.original=m.original
            AND shown.rank=CASE WHEN m.op='MANUAL_RETRACT' THEN 2 ELSE 1 END WHERE m.rank=1
        UNION ALL
        {DEVICE_ROWS}
      ), {ASSET_VIEW}"))
}

fn metric_search(term: &str) -> &str {
    match term.trim().to_lowercase().as_str() {
        "逐段睡眠时长"|"sleep duration per episode"|"睡眠"|"时长"|"sleep"|"sleep duration" => "SLEEP.PERIOD_DURATION",
        "每日步数"|"生理周期步数"|"daily steps"|"cycle steps"|"steps per physiological cycle"|"步数"|"运动"|"steps"|"activity" => "ACTIVITY.STEPS",
        "室内空气温度"|"room air temperature" => "ROOM.AIR_TEMPERATURE",
        "床面实测温度"|"measured bed surface temperature" => "BED.SURFACE_TEMPERATURE",
        "床温设定值"|"target bed temperature" => "BED.TARGET_TEMPERATURE",
        "温控档位"|"temperature level" => "BED.THERMAL_LEVEL",
        "皮肤温度"|"skin temperature" => "BODY.SKIN_TEMPERATURE",
        "皮温变化量"|"skin temperature change" => "BODY.SKIN_TEMPERATURE_DELTA",
        "当晚睡眠时长"|"nightly sleep duration" => "SLEEP.NIGHT_DURATION",
        "睡眠平均心率"|"mean sleeping heart rate" => "SLEEP.HEART_RATE",
        "待分类"|"unclassified" => "UNCLASSIFIED",
        "长度"|"身高"|"长度检查"|"height"|"length" => "EXAMPLE.LENGTH",
        "检查时长"|"duration"|"elapsed time" => "EXAMPLE.DURATION",
        _ => ""
    }
}
/// The bounded file editor uses the same eligibility rule for display and dispatch.
pub fn editable_exam(row: &Value) -> bool {
    row["nature"] == "SYNTHETIC" && row["time_kind"] == "DATE" &&
        matches!((row["metric_id"].as_str(), row["unit"].as_str(), row["note"].as_str()),
            (Some("EXAMPLE.LENGTH"), Some("cm"), Some("Exam: length")) |
            (Some("EXAMPLE.DURATION"), Some("ms"), Some("Exam: elapsed time")))
}

// Identity across later edits comes from revision 1, while the searchable content comes from the latest revision.
const LINKS: &str = " (base.source_id=a.source OR (a.kind='DEVICE' AND a.title IN ('Garmin Personal API','Eight Sleep API') AND o.source_id=a.source) OR EXISTS(SELECT 1 FROM provider_version pv
    WHERE pv.request_id=a.original AND pv.observation_id=o.observation_id)
    OR EXISTS(SELECT 1 FROM batch_receipt br,json_each(br.body,'$.observations') ref
    WHERE br.request_id=a.original AND json_extract(ref.value,'$.observation_id')=o.observation_id)) ";
const CURRENT: &str = "o.revision=(SELECT max(v.revision) FROM observation v WHERE v.observation_id=o.observation_id)";
const QUERY_MATCH: &str = "(json_extract(o.row_json,'$.metric_id')=?3 OR
    instr(lower(json_extract(o.row_json,'$.metric_id')),lower(?2))>0 OR instr(lower(coalesce(json_extract(o.row_json,'$.note'),'')),lower(?2))>0)";
impl Store {
    /// Read only previously confirmed column choices from the current space.
    pub fn catalog_mapping_templates(&mut self,session:&Session,utc:&str)->Result<Value>{
        self.audited(session,"PAGE","CATALOG_MAPPING_TEMPLATES",utc,|c|{
            let mut q=c.prepare("SELECT json_extract(f.body,'$.candidate.base_rows[0].location.template_key'),
                json_extract(f.body,'$.candidate.base_rows[0].location.mapping') FROM confirmation f
                JOIN receipt r USING(request_id) JOIN source s ON s.source_id=json_extract(r.body,'$.source_id')
                WHERE s.source_kind='CSV' AND s.availability='AVAILABLE' AND json_extract(f.body,'$.operation')='SAVE'
                AND json_type(f.body,'$.candidate.base_rows[0].location.template_key')='text' ORDER BY f.rowid DESC LIMIT 8").map_err(db)?;
            let mut templates=serde_json::Map::new();let mut rows=q.query([]).map_err(db)?;
            while let Some(row)=rows.next().map_err(db)?{let key:String=row.get(0).map_err(db)?;
                let map:String=row.get(1).map_err(db)?;templates.entry(key).or_insert(decode(&map)?);
            }
            Ok(Value::Object(templates))
        })
    }
    pub fn catalog_list(&mut self, session: &Session, kind: &str, term:&str, offset: u64, utc:&str)->Result<Value>{
        if !["","FILE","DEVICE","MANUAL"].contains(&kind) || term.chars().count()>128 || offset>1_000_000 {
            return Err(Error::new("INVALID_QUERY"));
        }
        self.audited(session,"PAGE","CATALOG_LIST",utc,|c|{
            let aliases=metric_search(term);
            let refs=device_saves::RECEIPT_REFS;
            let order=device_saves::COMMIT_ORDER;
            let step_source=match term.trim().to_lowercase().as_str(){
                "生理周期步数"|"cycle steps"|"steps per physiological cycle"=>"WHOOP API",
                "每日步数"|"daily steps"=>"DAILY",_=>""};
            let directory=if kind=="DEVICE" {device_directory_sql()} else {directory_with_reports(c, !term.is_empty())?};
            let sql=format!("{}, matches AS (SELECT a.*,CASE WHEN ?2='' THEN NULL
                WHEN kind='DEVICE' THEN (WITH page AS (SELECT a.original,a.source,a.title), {refs}
                   SELECT json_extract(o.row_json,'$.metric_id') FROM refs JOIN observation o
                   ON o.observation_id=refs.id AND o.revision=refs.rev WHERE {QUERY_MATCH} AND
                   (?5='' OR (?5='DAILY' AND a.title IN ('Oura API','Garmin Personal API','Garmin')) OR a.title=?5) LIMIT 1)
                ELSE coalesce((SELECT json_extract(f.value,'$.name') FROM json_each(a.form,'$.fields') f
                  WHERE json_extract(f.value,'$.metric')=?3 OR instr(lower(json_extract(f.value,'$.name')),lower(?2))>0 LIMIT 1),
                 (SELECT json_extract(o.row_json,'$.metric_id') FROM observation o JOIN observation base ON base.observation_id=o.observation_id AND base.revision=1
                  WHERE {LINKS} AND {CURRENT} AND o.status='ACTIVE' AND {QUERY_MATCH} LIMIT 1)) END AS matched
               FROM assets a WHERE (?1='' OR kind=?1))
               SELECT kind,original,latest,at,title,detail,retracted,matched,source FROM matches AS assets
               WHERE ?2='' OR instr(lower(title),lower(?2))>0 OR instr(lower(coalesce(json_extract(form,'$.note'),'')),lower(?2))>0
                    OR matched IS NOT NULL OR original=?2
               ORDER BY {order} LIMIT 21 OFFSET ?4",directory);
            let mut stmt=c.prepare(&sql).map_err(db)?;
            let cursor=stmt.query_map(params![kind,term,aliases,offset as i64,step_source],|r|Ok(json!({
                "kind":r.get::<_,String>(0)?,"original":r.get::<_,String>(1)?,"latest":r.get::<_,String>(2)?,
                "at":r.get::<_,String>(3)?,"title":r.get::<_,String>(4)?,"detail":r.get::<_,String>(5)?,
                "retracted":r.get::<_,bool>(6)?,"matched":r.get::<_,Option<String>>(7)?,"source":r.get::<_,String>(8)?
            }))).map_err(db)?;
            let mut rows=cursor.collect::<std::result::Result<Vec<_>,_>>().map_err(db)?;
            let more=rows.len()>20;rows.truncate(20);
            device_saves::attach_device_metrics(c,&mut rows)?;
            Ok(json!({"rows":rows,"more":more,"offset":offset,"revision":revision(c)?.to_string()}))
        })
    }
    pub fn catalog_detail(&mut self, session:&Session, original:&str, offset:u64, utc:&str)->Result<Value>{
        opaque(original)?;
        if offset>1_000_000{return Err(Error::new("INVALID_QUERY"));}
        self.audited(session,"PAGE","CATALOG_DETAIL",utc,|c|{
            let prefix=directory_sql(c)?;
            let mut detail=c.query_row(&format!("{prefix} SELECT kind,latest,at,title,source,detail,form,retracted FROM assets WHERE original=?1"),[original],|r|{
                let form=r.get::<_,Option<String>>(6)?;
                Ok(json!({"original":original,"kind":r.get::<_,String>(0)?,"latest":r.get::<_,String>(1)?,"at":r.get::<_,String>(2)?,
                    "title":r.get::<_,String>(3)?,"source":r.get::<_,String>(4)?,"detail":r.get::<_,String>(5)?,
                    "form":form,"retracted":r.get::<_,bool>(7)?}))
            }).optional().map_err(db)?.ok_or(Error::new("NOT_FOUND"))?;
            detail["offset"]=json!(offset);
            if detail["detail"]=="REPORT" {
                detail["report"]=reports::detail(c,original,offset)?;
                return Ok(detail);
            }
            if detail["kind"]=="DEVICE" && (detail["title"]=="Soma Loop" || detail["title"]=="Garmin") {
                let info:Option<(String,Option<String>)>=c.query_row("SELECT json_extract(CAST(src.original AS TEXT),'$.origin.device'),
                    json_extract(CAST(src.original AS TEXT),'$.origin.instant')
                    FROM ingest_event e JOIN source src ON src.source_id=e.source_id
                    WHERE e.batch_id=?1 AND src.source_kind='SYNTHETIC_EVENT' LIMIT 1",[original],
                    |r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;
                if let Some((device,received))=info {detail["device_origin"]=json!({"device":device,"host_received":received});}
            }
            if detail["kind"]=="DEVICE" && detail["title"]=="Garmin" {
                detail["garmin_reviews"]=json!(crate::garmin_review::detail(c,original)?);
            }
            if detail["kind"]=="MANUAL" {
                if let Some(raw)=detail["form"].as_str(){detail["form"]=decode(raw)?;}
                let mut q=c.prepare(&format!("{prefix} SELECT request_id,at_time,op,form FROM
                   (SELECT request_id,recorded_at AS at_time,op,form,rank FROM manual_entries WHERE original=?1) ORDER BY rank LIMIT 21 OFFSET ?2")).map_err(db)?;
                let mut cursor=q.query(params![original,offset as i64]).map_err(db)?;let mut items=Vec::new();
                while let Some(r)=cursor.next().map_err(db)? {
                    let form=r.get::<_,Option<String>>(3).map_err(db)?.map(|s|decode(&s)).transpose()?;
                    items.push(json!({"request":r.get::<_,String>(0).map_err(db)?,"at":r.get::<_,String>(1).map_err(db)?,
                        "operation":r.get::<_,String>(2).map_err(db)?,"form":form}));
                }
                detail["more"]=json!(items.len()>20);items.truncate(20);detail["history"]=json!(items);
            } else {
                // Minimal Oura receipts list input IDs as strings. The revision saved by
                // this request is recorded in provider_version. Only object references carry a revision.
                let mut prefix=prefix;
                let detail_links=if detail["kind"]=="DEVICE" && detail["title"]!="Garmin" {
                    prefix.push_str(", page AS (SELECT original,source,title FROM assets WHERE original=?1), ");
                    prefix.push_str(device_saves::RECEIPT_REFS);
                    "(o.observation_id,o.revision) IN (SELECT id,rev FROM refs)"
                }else if detail["kind"]=="DEVICE" {
                    "EXISTS(SELECT 1 FROM ingest_event e WHERE e.batch_id=a.original AND e.observation_id=o.observation_id AND e.source_id=base.source_id)"
                }else{"base.source_id=a.source"};
                let mut q=c.prepare(&format!("{prefix} SELECT o.observation_id,o.revision,o.status,o.row_json,
                           CASE WHEN a.kind='FILE' AND a.detail='CSV' AND o.revision>1 THEN json_extract(base.row_json,'$.location') END,
                           CASE WHEN a.kind='FILE' AND o.status='ACTIVE' THEN ({CURRENT}) ELSE 0 END
                    FROM assets a JOIN observation o JOIN observation base ON base.observation_id=o.observation_id AND base.revision=1
                    WHERE a.original=?1 AND {detail_links} ORDER BY base.record_ordinal,o.observation_id,o.revision DESC LIMIT 51 OFFSET ?2")).map_err(db)?;
                let mut cursor=q.query(params![original,offset as i64]).map_err(db)?;let mut rows=Vec::new();
                while let Some(r)=cursor.next().map_err(db)?{
                    let row=decode(&r.get::<_,String>(3).map_err(db)?)?;
                    // A correction CSV has its own byte offsets. This view opens the originally imported CSV.
                    let imported_location=r.get::<_,Option<String>>(4).map_err(db)?
                        .map(|raw|decode(&raw)).transpose()?;
                    rows.push(json!({"account_zone":row.pointer("/location/account_zone"),"vendor_field":row.pointer("/location/field"),"side":row.pointer("/location/side"),"source_tool":row.pointer("/location/tool"),"dictionary_version":row.pointer("/location/dictionary"),"id":r.get::<_,String>(0).map_err(db)?,"revision":r.get::<_,i64>(1).map_err(db)?,
                       "status":r.get::<_,String>(2).map_err(db)?,
                       "editable_exam":detail["kind"]=="FILE" && editable_exam(&row) && r.get::<_,bool>(5).map_err(db)?,
                       "metric":row["metric_id"],"value":row["canonical_value"],"unit":row["unit"],
                       "location":imported_location.as_ref().unwrap_or(&row["location"]),"raw":row["value"],"input_unit":row["from_unit"],"note":row["note"],
                       "cycle":row.pointer("/location/location/cycle_interval").or(row.pointer("/location/cycle_interval")),
                       "episode":row.pointer("/location/location/sleep_type").or(row.pointer("/location/sleep_type")).and_then(Value::as_str),
                       "day":row.pointer("/location/location/vendor_day").or(row.pointer("/location/vendor_day")).and_then(Value::as_str).filter(|s|!s.is_empty())
                         .or(row["observed_date"].as_str().filter(|s|!s.is_empty())).or_else(||row["observed_at"].as_str().and_then(|s|s.get(..10))),
                       "observed_at":row["observed_at"].as_str().filter(|s|!s.is_empty()),"utc_offset":row["utc_offset"].as_str().filter(|s|!s.is_empty())}));
                }
                detail["more"]=json!(rows.len()>50);rows.truncate(50);detail["records"]=json!(rows);
                if detail["kind"]=="FILE" {
                    let (length,encoding)=c.query_row(
                        "SELECT byte_length, CASE WHEN source_kind='CSV' THEN
                         CASE json_extract(locations,'$.coordinates[0].type')
                           WHEN 'MAPPED_CSV_RECORD' THEN json_extract(locations,'$.coordinates[0].mapping.encoding')
                           WHEN 'CSV_RECORD' THEN 'Utf8' WHEN 'OURA_EXPORT_ROW' THEN 'Utf8'
                         END END FROM source WHERE source_id=?1",
                        [detail["source"].as_str()],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,Option<String>>(1)?)))
                        .map_err(db)?;
                    detail["bytes"]=json!(length);
                    if detail["detail"]=="CSV" {detail["csv_encoding"]=json!(encoding);}
                    if has_locations(c)? {
                        detail["path"]=json!(c.query_row("SELECT path FROM catalog_file_location WHERE source_id=?1",[detail["source"].as_str()],|r|r.get::<_,String>(0)).optional().map_err(db)?);
                    }
                }
            }
            Ok(detail)
        })
    }
    pub fn catalog_file(&mut self,session:&Session,original:&str,utc:&str)->Result<FileLocation>{
        opaque(original)?;
        self.audited(session,"PAGE","CATALOG_FILE_LOCATION",utc,|c|{
            if !has_locations(c)? { return Err(Error::new("ORIGINAL_LOCATION_UNAVAILABLE")); }
            c.query_row("SELECT l.path,l.device,l.inode,s.byte_length,s.content_sha256 FROM receipt r JOIN source s
                ON s.source_id=json_extract(r.body,'$.source_id') JOIN catalog_file_location l USING(source_id)
                JOIN confirmation cf USING(request_id) WHERE r.request_id=?1 AND json_extract(cf.body,'$.operation')='SAVE'",[original],|r|{
                Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,u32>(3)? as u64,r.get::<_,String>(4)?))
            }).optional().map_err(db)?.map(|(path,device,inode,length,digest)|Ok(FileLocation{path,device:device.parse().map_err(|_|Error::new("STORAGE_CORRUPT"))?,
                inode:inode.parse().map_err(|_|Error::new("STORAGE_CORRUPT"))?,length,digest})).unwrap_or(Err(Error::new("ORIGINAL_LOCATION_UNAVAILABLE")))
        })
    }
    #[cfg(feature="file-engineering")]
    pub fn catalog_workbook_grid(&mut self,session:&Session,original:&str,sheet:&str,cell:&str,utc:&str)->Result<Value>{
        opaque(original)?;
        // Bind the selected sheet and address to the saved occurrence before reading its source.
        let bytes=self.audited(session,"PAGE","CATALOG_WORKBOOK_ORIGINAL",utc,|c|{
            c.query_row("SELECT s.original FROM receipt r JOIN confirmation f USING(request_id)
                JOIN source s ON s.source_id=json_extract(r.body,'$.source_id') WHERE r.request_id=?1
                AND json_extract(f.body,'$.operation')='SAVE' AND s.source_kind='XLSX' AND s.availability='AVAILABLE'
                AND EXISTS(SELECT 1 FROM json_each(s.locations,'$.coordinates') l WHERE json_extract(l.value,'$.location.sheet')=?2
                             AND json_extract(l.value,'$.location.value')=?3)",params![original,sheet,cell],|r|r.get::<_,Vec<u8>>(0)).optional().map_err(db)?.ok_or(Error::new("NOT_FOUND"))
        })?;
        ptds_app::workbook::grid(&bytes,sheet,cell)
    }
    pub fn catalog_original(&mut self,session:&Session,original:&str,offset:u64,utc:&str)->Result<Value>{
        opaque(original)?;
        if offset>10_485_760{return Err(Error::new("INVALID_QUERY"));}
        self.audited(session,"PAGE","CATALOG_ORIGINAL_CHUNK",utc,|c|{
            let (length,mime,bytes)=c.query_row("SELECT s.byte_length,s.source_kind,substr(s.original,?2+1,65536) FROM receipt r
                JOIN confirmation cf USING(request_id) JOIN source s ON s.source_id=json_extract(r.body,'$.source_id')
                WHERE r.request_id=?1 AND json_extract(cf.body,'$.operation')='SAVE' AND s.source_kind IN ('CSV','IMAGE_OCR') AND s.availability='AVAILABLE'",
                params![original,offset as i64],|r|Ok((r.get::<_,u32>(0)?,r.get::<_,String>(1)?,r.get::<_,Vec<u8>>(2)?))).optional().map_err(db)?.ok_or(Error::new("NOT_FOUND"))?;
            Ok(json!({"offset":offset,"length":length,"kind":mime,"bytes":bytes}))
        })
    }
}

impl Store {
    pub fn catalog_point(&mut self,s:&Session,observation:&str,point_revision:u32,utc:&str)->Result<String>{
        opaque(observation)?;if point_revision==0{return Err(Error::new("INVALID_QUERY"));}
        self.audited(s,"PAGE","CATALOG_POINT",utc,|c|{
            c.query_row("SELECT coalesce(
                (SELECT json_extract(v.row_json,'$.location.fetch_request_id') FROM observation v
                 WHERE v.observation_id=?1 AND v.revision=?2 AND json_extract(v.row_json,'$.location.type') IN ('GARMIN_PERSONAL_DAY','EIGHT_SLEEP_READING')),
                (SELECT r.request_id FROM receipt r JOIN confirmation cf USING(request_id)
                    WHERE json_extract(r.body,'$.source_id')=base.source_id AND json_extract(cf.body,'$.operation')='SAVE' LIMIT 1),
                (SELECT p.request_id FROM provider_version p WHERE p.observation_id=base.observation_id AND p.revision=?2),
                (SELECT e.batch_id FROM ingest_event e WHERE e.event_id=base.source_id))
                FROM observation base WHERE base.observation_id=?1 AND base.revision=1
                 AND EXISTS(SELECT 1 FROM observation requested WHERE requested.observation_id=base.observation_id AND requested.revision=?2)",params![observation,point_revision],
                |r|r.get::<_,Option<String>>(0)).optional().map_err(db)?.flatten().ok_or(Error::new("NOT_FOUND"))
        })
    }
    /// Read existence flags from the same directory and current observation revisions.
    /// Filenames, note text and measurements stay in the Store.
    pub fn analysis_availability(&mut self, session: &Session, utc: &str) -> Result<Value> {
        self.audited(session, "PAGE", "CATALOG_ANALYSIS_AVAILABILITY", utc, |c| {
            let sql = format!("{}, flags AS (
                SELECT EXISTS(SELECT 1 FROM assets) AS has_assets,
                       EXISTS(SELECT 1 FROM observation o WHERE o.status='ACTIVE'
                         AND {CURRENT} AND json_extract(o.row_json,'$.metric_id') IN
                         ('ACTIVITY.STEPS','SLEEP.PERIOD_DURATION','OXYGEN.SATURATION')) AS has_trend
            ) SELECT has_assets,has_trend FROM flags", directory_sql(c)?);
            c.query_row(&sql, [], |row| Ok(json!({
                "has_assets": row.get::<_,bool>(0)?,
                "has_trend_measure": row.get::<_,bool>(1)?
            }))).map_err(db)
        })
    }
    pub fn manual_cards(&mut self,s:&Session,utc:&str)->Result<Value>{
        self.audited(s,"PAGE","CATALOG_MANUAL_CARDS",utc,|c|{
            // Compare observation times only when every point on that day has one.
            // The original commit revision remains stable through a value-only correction.
            let sql = format!("{}, points AS (
                SELECT a.original, a.title, json_extract(a.form,'$.day') AS day,
                       json_extract(a.form,'$.time') AS observed_time,
                       json_extract(f.value,'$.name') AS name, json_extract(f.value,'$.value') AS value,
                       json_extract(f.value,'$.unit') AS unit, json_extract(f.value,'$.metric') AS metric,
                       json_extract(a.form,'$.offset') AS zone, f.key AS field_index,
                       CAST(json_extract(initial.body,'$.data_revision') AS INTEGER) AS first_revision
                FROM assets a JOIN receipt initial ON initial.request_id=a.original
                     JOIN json_each(a.form,'$.fields') f
                WHERE a.kind='MANUAL' AND a.retracted=0 AND json_type(f.value,'$.metric')='text'
            ), daily_precision AS (
                SELECT *, min(observed_time IS NOT NULL) OVER (PARTITION BY metric,unit,zone,day) AS fully_timed
                FROM points
            ), ranked AS (
                SELECT *, row_number() OVER (
                    PARTITION BY metric,unit,zone
                    ORDER BY day DESC, CASE WHEN fully_timed THEN observed_time END DESC,
                             first_revision DESC, field_index ASC
                ) AS n FROM daily_precision
            )
            SELECT original,title,day,name,value,unit,metric,zone FROM ranked
            WHERE n<=2 ORDER BY metric,unit,zone,n LIMIT 257", directory_sql(c)?);
            let mut q=c.prepare(&sql).map_err(db)?;
            let items=q.query_map([],|r|Ok(json!({"original":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,
                "day":r.get::<_,String>(2)?,"name":r.get::<_,String>(3)?,"value":r.get::<_,String>(4)?,
                "unit":r.get::<_,String>(5)?,"metric":r.get::<_,String>(6)?,"offset":r.get::<_,String>(7)?}))).map_err(db)?
                .collect::<std::result::Result<Vec<_>,_>>().map_err(db)?;
            if items.len()>256{return Err(Error::new("LIMIT_EXCEEDED"));}
            Ok(Value::Array(items))
        })
    }
}
