//! Durable representation of member metrics. The resource pages exist only during validation.
use super::*;
use ptds_app::{ingest::ObservationData, provider_api::{Collection, Record},source::{Locator,OuraMetricLocation}};


pub(super) const FORMAT:&str="OURA-API-MINIMAL/1";

#[derive(Clone,PartialEq,Eq)]
pub(super) struct Metric { collection:Collection, vendor_id:String, vendor_day:String, value:String }

impl Metric {
    pub(super) fn from_record(r:&Record)->Result<Self>{
        let value=r.value.clone().ok_or_else(||Error::new("PROVIDER_VALUE_NOT_EXACT"))?;
        Ok(Self{collection:r.collection,vendor_id:r.vendor_id.clone(),vendor_day:r.vendor_day.clone(),value})
    }
    fn fields(&self)->Value{json!([self.collection,self.vendor_id,self.vendor_day,self.value])}
    fn digest(&self)->Result<String>{Ok(canonical::sha256(&canonical::bytes(&json!([FORMAT,self.fields()]))?))}
    fn row(&self,plan:&FetchPlan,locator_id:String)->Result<ObservationData>{
        let invalid=||Error::new("INVALID_PROVIDER_METRIC");
        let number=self.value.parse::<u64>().map_err(|_|invalid())?;
        if number.to_string()!=self.value || self.vendor_day<plan.window.start_day || self.vendor_day>plan.window.end_day{return Err(invalid());}
        let (metric,unit)=match self.collection{Collection::DailyActivity=>("ACTIVITY.STEPS","count"),Collection::Sleep=>("SLEEP.PERIOD_DURATION","s"),Collection::Cycle=>return Err(invalid())};
        let location=Locator::OuraMetric{location:OuraMetricLocation{connection_id:plan.connection_id.clone(),fetch_request_id:plan.request_id.clone(),collection:self.collection,vendor_id:self.vendor_id.clone(),vendor_day:self.vendor_day.clone()}};
        location.validate(0,None)?;
        let row=ObservationData{metric_id:metric.into(),value_state:"EXACT".into(),value:self.value.clone(),canonical_value:Some(self.value.clone()),unit:unit.into(),
            time_kind:"UNKNOWN".into(),observed_at:String::new(),observed_date:String::new(),utc_offset:String::new(),time_key:"UNKNOWN".into(),nature:plan.nature.clone(),
            trust_tier:"UNASSESSED".into(),trust_basis:String::new(),note:String::new(),location,ordinal:"1".into(),locator_id};
        row.observation("0".repeat(32),1)?;
        Ok(row)
    }
}
/// The whole window has passed provider and date validation. Accept only new or
/// previously identical metrics; a changed value stays out of durable storage.
#[derive(Default)]
pub(super) struct Selection {
    pub fresh: Vec<Metric>,
    pub accepted: Vec<Metric>,
    pub deferred: Vec<String>,
}
pub(super) fn select(c: &Connection, w: &CompleteWindow) -> Result<Selection> {
    let mut selected = Selection::default();
    let mut q = c.prepare("SELECT observation_id,content_version FROM provider_version
        WHERE connection_id=?1 AND collection=?2 AND vendor_id=?3 ORDER BY revision DESC LIMIT 1").map_err(db)?;
    for record in w.pages().iter().flat_map(|p| &p.records) {
        let metric = Metric::from_record(record)?;
        let prior: Option<(String, String)> = q.query_row(params![w.plan().connection_id, metric.collection.label(), metric.vendor_id],
            |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(db)?;
        match prior {
            Some((id, digest)) if digest != metric.digest()? => { selected.deferred.push(id); continue; }
            None => selected.fresh.push(metric.clone()),
            _ => {}
        }
        selected.accepted.push(metric);
    }
    Ok(selected)
}
impl Selection {
    pub fn digest(&self) -> Result<String> {
        Ok(canonical::sha256(&canonical::bytes(&json!([FORMAT,self.accepted.iter().map(Metric::fields).collect::<Vec<_>>()]))?))
    }
    pub fn refs(&self,c:&Connection, connection:&str)->Result<Vec<String>> {
        let mut q=c.prepare("SELECT observation_id FROM provider_version
            WHERE connection_id=?1 AND collection=?2 AND vendor_id=?3 AND revision=1").map_err(db)?;
        self.accepted.iter().map(|m| q.query_row(params![connection,m.collection.label(),m.vendor_id],|r|r.get(0)).map_err(db)).collect()
    }
}
fn index_body(plan:&FetchPlan,m:&Metric,source:&str,oid:&str)->Result<Value>{
    Ok(json!({"format":FORMAT,"connection_id":plan.connection_id,"collection":m.collection,"vendor_id":m.vendor_id,
        "content_version":m.digest()?,"observation_id":oid,"revision":"1","source_id":source,"ordinal":"1","request_id":plan.request_id}))
}
fn locations(row:&ObservationData)->Value{json!({"format":FORMAT,"coordinates":[row.location],"ids":[row.locator_id]})}
pub(super) fn commit(tx:&rusqlite::Transaction<'_>,plan:&FetchPlan,metrics:&[Metric],ids:&dyn Ids,utc:&str,cancel:&dyn Fn()->bool)->Result<(Vec<String>,Vec<Value>)>{
    let mut sources=Vec::new();let mut facts=Vec::new();
    for m in metrics {
        if cancel(){return Err(Error::new("CANCELLED"));}
        let source=ids.next()?;let oid=ids.next()?;let row=m.row(plan,ids.next()?)?;
        for id in [&source,&oid,&row.locator_id]{opaque(id)?;}
        tx.execute("INSERT INTO source VALUES(?1,'PROVIDER_API','',0,NULL,'UNAVAILABLE',?2,0,NULL,?3)",params![source,text(&locations(&row))?,utc]).map_err(db)?;
        tx.execute("INSERT INTO observation(observation_id,revision,source_id,record_ordinal,status,previous_revision,recorded_at,row_json) VALUES(?1,1,?2,1,'ACTIVE',NULL,?3,?4)",params![oid,source,utc,text(&canonical::value(&row)?)?]).map_err(db)?;
        let index=index_body(plan,m,&source,&oid)?;
        tx.execute("INSERT INTO provider_version VALUES(?1,?2,?3,?4,1,?5,?6,?7)",params![plan.connection_id,m.collection.label(),m.vendor_id,oid,m.digest()?,plan.request_id,text(&index)?]).map_err(db)?;
        let reference=json!({"observation_id":oid,"revision":"1"});
        // The erasure graph uses this relation to find every owned source, including no-original sources.
        let relation=json!({"format":FORMAT,"request_id":plan.request_id,"source_id":source,"observations":[reference]});
        tx.execute("INSERT INTO provider_page VALUES(?1,?2,?3)",params![source,plan.request_id,text(&relation)?]).map_err(db)?;
        sources.push(source);facts.push(reference);
    }
    Ok((sources,facts))
}
pub(super) fn verify(c:&Connection,plan:&FetchPlan,receipt:&Value,version:i64,page_keys:&mut BTreeSet<String>,versions:&mut BTreeSet<(String,String)>)->Result<Verified>{
    let err=||Error::new("PROVIDER_HISTORY");
    let sources:Vec<String>=serde_json::from_value(receipt["sources"].clone()).map_err(|_|err())?;
    let refs=receipt["observations"].as_array().ok_or_else(err)?;
    if sources.is_empty() || sources.len()!=refs.len() || u(receipt,"record_count")? < refs.len() as u64{return Err(err());}
    let mut facts=Vec::new();
    for (sid,r) in sources.iter().zip(refs){
        opaque(sid)?; let oid=r["observation_id"].as_str().ok_or_else(err)?;opaque(oid)?;
        if r!=&json!({"observation_id":oid,"revision":"1"}) || !page_keys.insert(sid.clone()) || !versions.insert((oid.into(),"1".into())){return Err(err());}
        let (raw,loc,idx,rel):(String,String,String,String)=c.query_row("SELECT o.row_json,s.locations,v.body,p.body FROM observation o JOIN source s ON s.source_id=o.source_id JOIN provider_version v ON v.observation_id=o.observation_id AND v.revision=o.revision JOIN provider_page p ON p.source_id=s.source_id AND p.request_id=v.request_id WHERE s.source_id=?1 AND o.observation_id=?2 AND o.revision=1 AND v.request_id=?3 AND s.original IS NULL AND s.byte_length=0 AND s.content_sha256='' AND s.availability='UNAVAILABLE' AND s.source_kind='PROVIDER_API' AND o.record_ordinal=1 AND o.status='ACTIVE' AND v.connection_id=?4 AND v.vendor_id=json_extract(v.body,'$.vendor_id') AND v.content_version=json_extract(v.body,'$.content_version') AND v.collection=json_extract(o.row_json,'$.location.location.collection')",params![sid,oid,plan.request_id,plan.connection_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(db)?;
        let row:ObservationData=serde_json::from_str(&raw).map_err(|_|err())?;
        let Locator::OuraMetric{location:l}=&row.location else{return Err(err())};
        let m=Metric{collection:l.collection,vendor_day:l.vendor_day.clone(),vendor_id:l.vendor_id.clone(),value:row.value.clone()};
        opaque(&row.locator_id)?;
        if canonical::value(&m.row(plan,row.locator_id.clone())?)?!=decode(&raw)? || locations(&row)!=decode(&loc)? || index_body(plan,&m,sid,oid)?!=decode(&idx)? || decode(&rel)?!=json!({"format":FORMAT,"request_id":plan.request_id,"source_id":sid,"observations":[r]}){return Err(err());}
        facts.push((oid.into(),"1".into()));
    }
    let inputs:Vec<String>=serde_json::from_value(receipt["input_observations"].clone()).map_err(|_|err())?;
    let mut seen=BTreeSet::new();
    let mut fields=Vec::new();
    if inputs.len() as u64!=u(receipt,"record_count")?{return Err(err());}
    for id in inputs{
        opaque(&id)?;
        if !seen.insert(id.clone()){return Err(err());}
        let (raw,owner,rev):(String,String,String)=c.query_row("SELECT o.row_json,v.connection_id,json_extract(r.body,'$.data_revision') FROM observation o JOIN provider_version v ON v.observation_id=o.observation_id AND v.revision=o.revision JOIN provider_receipt r ON r.request_id=v.request_id WHERE o.observation_id=?1 AND o.revision=1",[&id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(db)?;
        let row:ObservationData=serde_json::from_str(&raw).map_err(|_|err())?;
        let Locator::OuraMetric{location:l}=row.location else{return Err(err())};
        if owner!=plan.connection_id || l.connection_id!=owner || rev.parse::<i64>().map_err(|_|err())?>version || l.vendor_day<plan.window.start_day || l.vendor_day>plan.window.end_day{return Err(err());}
        fields.push(Metric{collection:l.collection,vendor_id:l.vendor_id,vendor_day:l.vendor_day,value:row.value}.fields());
    }
    if facts.iter().any(|(id,_)|!seen.contains(id)) || receipt["window_digest"]!=canonical::sha256(&canonical::bytes(&json!([FORMAT,fields]))?){return Err(err());}
    if let Some(value) = receipt.get("deferred_observations") {
        let deferred: Vec<String> = serde_json::from_value(value.clone()).map_err(|_|err())?;
        if deferred.is_empty() { return Err(err()); }
        for id in deferred {
            opaque(&id)?;
            if !seen.insert(id.clone()) { return Err(err()); }
            let prior: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM provider_version v
                JOIN provider_receipt r ON r.request_id=v.request_id WHERE v.observation_id=?1 AND v.revision=1
                AND v.connection_id=?2 AND CAST(json_extract(r.body,'$.data_revision') AS INTEGER)<?3)",
                params![id,plan.connection_id,version], |r|r.get(0)).map_err(db)?;
            if !prior { return Err(err()); }
        }
    }
    Ok(Verified{revision:version,facts,sources})
}
