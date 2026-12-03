//! One read adapter for CLI, future GUI and non-CLI export consumers.
use crate::{Maintenance, Store};
use ptds_app::{Result, ports::PackageRead};
use serde_json::Value;
pub struct ExportRead<'a> {
    pub store: &'a Store,
    pub maintenance: &'a Maintenance,
}
impl PackageRead for ExportRead<'_> {
    fn metadata(&mut self) -> Result<Value> {
        self.store.maintenance_metadata(self.maintenance)
    }
    fn page(&mut self, table: &str, offset: u64) -> Result<Vec<Value>> {
        self.store.maintenance_page(self.maintenance, table, offset)
    }
    fn source(&mut self, id: &str) -> Result<(Value, Option<Vec<u8>>)> {
        let s = self.store.maintenance_original(self.maintenance, id)?;
        Ok((s.metadata, s.original))
    }
}

// The table names and columns below are product constants, never supplied by a caller.
pub(crate) const CLINICAL_TABLES: &[(&str,&str,&str)] = &[
    ("clinical_report_revision","original_id,transcription_id","transcription_id"),
    ("clinical_observation_version","observation_id,revision,previous_revision,confirmation_id,evidence_kind,original_id,transcription_id,item_key,metric_id,semantic_digest,status,body","observation_id,revision"),
    ("clinical_receipt_observation","request_id,observation_id,revision","request_id,observation_id"),
    ("clinical_resource_set","resource_digest,body","resource_digest"),
    ("clinical_active_resources","resource_slot,resource_digest","resource_slot"),
    ("clinical_run","run_id,space_id,branch_id,principal_id,nature,clinical_day,timezone,rulepack,resource_digest,input_digest,body","run_id"),
    ("clinical_run_input","run_id,observation_id,revision,disposition,reason","run_id,observation_id,revision"),
    ("clinical_current_run","space_id,branch_id,principal_id,nature,clinical_day,timezone,rulepack,run_id","space_id,branch_id,principal_id,nature,clinical_day,timezone,rulepack"),
];
pub(crate) fn medical_page(c:&rusqlite::Connection,name:&str,offset:u64)->Result<Vec<Value>>{
    let (_,cols,order)=CLINICAL_TABLES.iter().find(|(t,_,_)|*t==name).ok_or(ptds_app::Error::new("INVALID_INPUT"))?;
    let fields=cols.split(',').map(|col|if col=="body"{format!("'{col}',json({col})")}else{format!("'{col}',cast({col} as text)")}).collect::<Vec<_>>().join(",");
    let mut q=c.prepare(&format!("SELECT json_object({fields}) FROM {name} ORDER BY {order} LIMIT 200 OFFSET ?1")).map_err(super::db)?;
    let mut cur=q.query([i64::try_from(offset).map_err(|_|ptds_app::Error::new("LIMIT_EXCEEDED"))?]).map_err(super::db)?;
    let mut page=vec![];
    while let Some(r)=cur.next().map_err(super::db)?{page.push(super::decode(&r.get::<_,String>(0).map_err(super::db)?)?);}
    Ok(page)
}
