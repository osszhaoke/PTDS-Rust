//! Read back the fields saved under one device receipt in the current audited space.
use super::*;
use ptds_app::eight_sleep::owned_fields::SourceRecord;
use std::collections::BTreeMap;

const PAGE:usize=64;

struct Fields {
    offset:usize, total:usize, rows:Vec<Value>, endpoint:String, brand:String, array_depths:Vec<usize>,
}
impl Fields {
    fn record(&mut self,source:&str,record:&str,path:&str,v:&Value){
        if self.total>=self.offset && self.rows.len()<PAGE {
            let kind=match v {Value::Object(_)=>"object",Value::Array(_)=>"array",Value::Number(_)=>"number",
                Value::String(_)=>"string",Value::Bool(_)=>"boolean",Value::Null=>"null"};
            let display=match v {Value::String(s)=>s.clone(),Value::Object(_)=>"{}".into(),Value::Array(_)=>"[]".into(),_=>v.to_string()};
            self.rows.push(json!({"source":source,"record":record,"path":path,"type":kind,"value":display,"endpoint":self.endpoint,"brand":self.brand,"array_depths":self.array_depths}));
        }
        self.total+=1;
    }
    fn json(&mut self,source:&str,record:&str,path:&str,value:&Value,depth:usize)->Result<()> {
        if depth>64{return Err(Error::new("SOURCE_FIELD_LIMIT"))}
        self.record(source,record,path,value);
        match value {
            Value::Object(map)=>for(k,v)in map {
                let key=k.to_ascii_lowercase().replace(['_','-'],"");
                if matches!(key.as_str(),"email"|"password"|"authorization"|"token"|"refreshtoken"|"accesstoken"|"clientsecret"|"cookie"|"setcookie"|"nextcursor"|"requestedcursor"|"nexttoken"|"nextpagetoken"|"partner"|"household"){continue}
                let part=k.replace('~',"~0").replace('/',"~1");
                self.json(source,record,&format!("{path}/{part}"),v,depth+1)?;
            },
            Value::Array(values)=>{
                self.array_depths.push(depth);
                for(i,v)in values.iter().enumerate(){self.json(source,record,&format!("{path}/{i}"),v,depth+1)?;}
                self.array_depths.pop();
            },
            _=>(),
        }
        Ok(())
    }
}
impl Store {
    pub fn catalog_source_fields(&mut self,session:&Session,original:&str,offset:u64,utc:&str)->Result<Value>{
        opaque(original)?;
        if offset>10_000_000{return Err(Error::new("INVALID_QUERY"))}
        let synthetic = self.scope().is_connect() && !self.scope().is_production();
        self.audited(session,"PAGE","CATALOG_SOURCE_FIELDS",utc,|c|{
            let directory=device_directory_sql();
            let source:String=c.query_row(&format!("{directory} SELECT source FROM assets WHERE kind='DEVICE' AND original=?1"),[original],|r|r.get(0))
                .optional().map_err(db)?.ok_or_else(||Error::new("NOT_FOUND"))?;
            let mut query=c.prepare("WITH ids(id) AS (
                SELECT ?2 UNION SELECT source_id FROM provider_page WHERE request_id=?1
                UNION SELECT x.value FROM provider_receipt r,json_each(r.body,'$.sources') x WHERE r.request_id=?1
                UNION SELECT source_id FROM ingest_event WHERE batch_id=?1)
                SELECT s.source_id,s.original,s.content_sha256,
                   coalesce(json_extract(pg.body,'$.provider'),''),coalesce(json_extract(pg.body,'$.collection'),''),coalesce(json_extract(s.locations,'$.format'),'')
                   FROM source s JOIN ids ON ids.id=s.source_id LEFT JOIN provider_page pg ON pg.source_id=s.source_id
                WHERE s.availability='AVAILABLE' AND s.original IS NOT NULL ORDER BY s.source_id").map_err(db)?;
            let mut cursor=query.query(params![original,source]).map_err(db)?;
            let mut page=Fields{offset:offset as usize,total:0,rows:Vec::new(),endpoint:String::new(),brand:String::new(),array_depths:Vec::new()};
            while let Some(row)=cursor.next().map_err(db)? {
                let id:String=row.get(0).map_err(db)?;
                let provider:String=row.get(3).map_err(db)?;
                let collection:String=row.get(4).map_err(db)?;
                let format:String=row.get(5).map_err(db)?;
                (page.brand,page.endpoint)=match (provider.as_str(),collection.as_str()){
                    ("OURA","daily_activity")=>("Oura".into(),"/v2/usercollection/daily_activity".into()),
                    ("OURA","sleep")=>("Oura".into(),"/v2/usercollection/sleep".into()),
                    ("WHOOP","cycle")=>("WHOOP".into(),"/v2/cycle".into()),
                    ("WHOOP","sleep")=>("WHOOP".into(),"/v2/activity/sleep".into()),
                    _ if format==crate::garmin_personal::PURPOSE=>("Garmin".into(),format!("{}/{{startDate}}/{{endDate}}",ptds_app::garmin_personal::DAILY_PATH)),
                    _=>(String::new(),String::new()),
                };
                let bytes:Vec<u8>=row.get(1).map_err(db)?;
                let digest:String=row.get(2).map_err(db)?;
                if canonical::sha256(&bytes)!=digest{return Err(Error::new("SOURCE_INTEGRITY"))}
                let doc:Value=serde_json::from_slice(&bytes).map_err(|_|Error::new("SOURCE_FIELD_FORMAT"))?;
                if doc["format"]=="EIGHT_PERSONAL_OWN_FIELDS_2" {
                    let groups:BTreeMap<String,Vec<SourceRecord>>=serde_json::from_value(doc["documents"].clone()).map_err(|_|Error::new("SOURCE_FIELD_FORMAT"))?;
                    for group in groups.values() {
                        for (n,r) in group.iter().enumerate(){
                            let record=format!("{} · {} · {} · {} · {}",r.kind,r.day,r.device.as_deref().unwrap_or("account"),r.side,n+1);
                            for field in &r.fields{page.record(&id,&record,&field.path,&field.value)}
                        }
                    }
                }else{
                    let first = page.rows.len();
                    page.json(&id,"","",&doc,0)?;
                    // The calendar date and the steps may straddle two field pages.
                    // Bind each returned Garmin row to its verified retained bytes.
                    if synthetic && (page.brand == "Garmin"
                        || (cfg!(feature="file-engineering") && page.brand=="WHOOP" && collection=="sleep")) {
                        for field in &mut page.rows[first..] { field["source_sha256"]=json!(digest); }
                    }
                }
            }
            Ok(json!({"original":original,"rows":page.rows,"total":page.total,"offset":offset,
                "more":page.offset.saturating_add(PAGE)<page.total,"page_size":PAGE}))
        })
    }
}
