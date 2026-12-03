//! Raw data for the authorised account projection. Paths are JSON Pointers relative to each source record.
use super::compat::{Account, SleepScope, belongs, subject_id};
use super::{Interval, invalid};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceRecord {
    pub subject: String,
    pub kind: String,
    pub day: String,
    pub device: Option<String>,
    pub side: String,
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Field {
    pub path: String,
    pub value: Value,
}

impl SourceRecord {
    pub fn key(&self) -> Result<String> {
        crate::canonical::digest("input/1", &json!([self.subject,self.kind,self.day,self.device,self.side]))
    }
    /// Normalise only known source instants for comparison. Keep the original spelling in the archive.
    pub fn comparison_digest(&self) -> Result<String> {
        let mut fields = self.fields.clone();
        for field in &mut fields {
            if let Value::Number(n)=&field.value {
                // JSON numbers do not distinguish an integer from its decimal spelling.
                let spelling=n.to_string();
                if let Some(integer)=spelling.strip_suffix(".0")
                    && let Ok(normal)=integer.parse::<serde_json::Number>() {field.value=Value::Number(normal);}
            }
            let (parent, name) = field.path.rsplit_once('/').unwrap_or(("", ""));
            let is_point_time = name=="0" && parent.split('/').any(|k|
                matches!(k,"heartRate"|"hrv"|"respiratoryRate"|"stages"|"sleepStages"|"tempBedC"));
            if (is_point_time || matches!(name,"timestamp"|"tstamp"|"start"|"end"|"startTime"|"endTime"|"ts"))
                && let Ok(instant)=super::compat::instant(&field.value) {
                field.value=Value::String(instant);
            }
        }
        let bytes=serde_json::to_vec(&fields).map_err(|_|invalid())?;
        Ok(crate::canonical::sha256(&bytes))
    }
    pub fn permitted(&self, account: &Account, period: &Interval, kind: &str) -> bool {
        self.subject==account.subject && self.kind==kind && self.day>=period.start && self.day<=period.end
            && match &self.device {
                Some(id)=>account.beds.contains(&(id.clone(),self.side.clone())),
                None=>kind=="sleep" && self.side=="account",
            }
    }
}

fn sensitive(key: &str) -> bool {
    let key=key.to_ascii_lowercase().replace(['_', '-'], "");
    key.starts_with("partner") || key.starts_with("household") || key.starts_with("otherside") ||
    matches!(key.as_str(),"authorization"|"cookie"|"setcookie"|"password"|"clientsecret"|"accesstoken"|"refreshtoken"|"token"|"email"|"partner"|"household"|"partnerdata"|"otheruser"|"otherside")
}

fn segment(key:&str)->String { key.replace('~',"~0").replace('/',"~1") }

struct Projection<'a> {
    account: &'a Account,
    official: bool,
    fields: Vec<Field>,
}

impl Projection<'_> {
    fn walk(&mut self, value:&Value, scope:&SleepScope, path:&str, depth:usize) -> Result<()> {
        if depth>48 || self.fields.len()>=131072 || path.len()>4096 {return Err(Error::new("SOURCE_FIELD_LIMIT"))}
        if !belongs(value,self.account)? {return Ok(())}
        let local=if self.official {
            let assigned=["side","bedSide","bed_side","assignedSide","userSide"].iter().filter_map(|k|value.get(k));
            if assigned.into_iter().any(|v|v.as_str()!=scope.side.as_deref()){return Ok(())}
            if let Some(device)=value.get("deviceId") {
                let d=device.as_str().map(str::to_owned).or_else(||device.as_u64().map(|n|n.to_string()));
                if d.is_none() || d!=scope.device{return Ok(())}
            }
            scope.clone()
        }else{
            let Some(confirmed)=scope.child(value,self.account) else {return Ok(())};
            confirmed
        };
        let marker=match value {Value::Object(_)=>json!({}),Value::Array(_)=>json!([]),other=>other.clone()};
        self.fields.push(Field{path:path.into(),value:marker});
        match value {
            Value::Object(object)=>for (k,v) in object {
                if sensitive(k) || (self.official && matches!(k.as_str(),"users"|"members"|"devices"|"otherSide"|"accountEmail")) {continue}
                if let Some(side)=["left","right"].into_iter().find(|side|k.to_ascii_lowercase().starts_with(side)) {
                    if local.side.as_deref()!=Some(side) {continue}
                }
                self.walk(v,&local,&format!("{path}/{}",segment(k)),depth+1)?;
            },
            Value::Array(values)=>for (i,v) in values.iter().enumerate() {
                self.walk(v,&local,&format!("{path}/{i}"),depth+1)?;
            },
            _=>(),
        }
        Ok(())
    }
}

pub(super) fn envelope(account:&Account,scope:&SleepScope,range:&Interval,body:&Value)->Result<Option<SourceRecord>>{
    let mut selected=body.as_object().ok_or_else(invalid)?.clone();
    selected.retain(|k,_|k!="days" && !sensitive(k) && !matches!(k.as_str(),"cursor"|"nextCursor"|"nextPageToken"));
    // A bare identity or empty window has no additional returned data to store.
    if selected.keys().all(|k|matches!(k.as_str(),"userId"|"ownerId"|"ownerUserId"|"accountUserId")){return Ok(None)}
    let mut doc=day(account,scope,&range.end,&Value::Object(selected))?;
    for field in &mut doc.fields{field.path=format!("/response{}",field.path);}
    Ok(Some(doc))
}

pub(super) fn day(account:&Account, scope:&SleepScope, day:&str, doc:&Value) -> Result<SourceRecord> {
    let mut p=Projection{account,official:false,fields:Vec::new()};
    p.walk(doc,scope,"",0)?;
    Ok(SourceRecord{subject:account.subject.clone(),kind:"sleep".into(),day:day.into(),device:scope.device.clone(),side:scope.side().into(),fields:p.fields})
}

pub(super) fn device(account:&Account, day:&str, id:&str, side:&str, doc:&Value) -> Result<SourceRecord> {
    let scope=SleepScope{device:Some(id.into()),side:Some(side.into())};
    let mut selected=serde_json::Map::new();
    for (key,value) in doc.as_object().ok_or_else(invalid)? {
        // The device endpoint describes a shared bed. Only the confirmed side is in scope.
        if key=="deviceId" || key.starts_with(side) {selected.insert(key.clone(),value.clone());}
    }
    let mut p=Projection{account,official:false,fields:Vec::new()};
    p.walk(&Value::Object(selected),&scope,"",0)?;
    Ok(SourceRecord{subject:account.subject.clone(),kind:"device".into(),day:day.into(),device:Some(id.into()),side:side.into(),fields:p.fields})
}


/// Tie the public tool return to its confirmed connection. A second connection
/// is a distinct identity unless the provider establishes a stable subject.
pub fn official_documents(connection:&str,status:&Value,days:&Value,settings:&Value,
    bed:&super::Bed,period:&Interval,checked:&str)->Result<Vec<SourceRecord>> {
    let rows=days.as_array().or_else(||["days","sleepDays","sleep_days","data"].iter().find_map(|k|days[*k].as_array())).ok_or_else(invalid)?;
    let subject=status.get("userId").or_else(||status.pointer("/user/id")).map(subject_id).transpose()?.unwrap_or_default();
    let device=status.get("deviceId").or_else(||status.pointer("/device/id")).and_then(|v|v.as_str().map(str::to_owned).or_else(||v.as_u64().map(|n|n.to_string())));
    let account=Account{subject,beds:Default::default()};
    let scope=SleepScope{device:device.clone(),side:Some(bed.side.clone())};
    let mut docs=Vec::new();
    let mut add=|kind:&str,day:&str,value:&Value|->Result<()>{
        if day<period.start.as_str()||day>period.end.as_str(){return Err(invalid())}
        let mut p=Projection{account:&account,official:true,fields:Vec::new()};
        p.walk(value,&scope,"",0)?;
        if !p.fields.is_empty(){
            docs.push(SourceRecord{subject:connection.into(),kind:kind.into(),day:day.into(),device:device.clone(),side:bed.side.clone(),fields:p.fields});
        }
        Ok(())
    };
    for row in rows {
        let day=["date","day","localDate","local_date"].iter().find_map(|k|row[*k].as_str()).ok_or_else(invalid)?;
        add("mcp_sleep",day,row)?;
    }
    if let Some(object)=days.as_object(){
        let mut metadata=object.clone();
        metadata.retain(|key,_| !matches!(key.as_str(),"days"|"sleepDays"|"sleep_days"|"data"|"nextCursor"));
        if !metadata.is_empty(){add("mcp_window",&period.end,&Value::Object(metadata))?;}
    }
    if checked>=period.start.as_str() && checked<=period.end.as_str(){
        add("mcp_status",checked,status)?;
        if settings.as_object().is_some_and(|o|!o.is_empty()){add("mcp_settings",checked,settings)?}
    }
    Ok(docs)
}
