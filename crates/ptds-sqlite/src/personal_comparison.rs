//! Preview closed-node history beside the current authority, without opening the
//! donor for recovery, importing a permission, or mutating its business history.
use crate::{Store, HostStorageScope, db, encryption::DataKey, recovery};
use ptds_app::{Error, Result, canonical, commands::Session, ports::Clock};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

type Entries = BTreeMap<String,String>;

fn entries(c: &Connection) -> Result<Entries> {
    // Preserve revision and provenance. Equal observation values alone never
    // establish that two receipt chains describe the same saved event.
    let prefix = crate::catalog::directory_sql(c)?;
    let query = format!("{prefix} SELECT original,latest,kind,detail,source,retracted,
        coalesce((SELECT body FROM receipt WHERE request_id=a.latest),
                 (SELECT body FROM provider_receipt WHERE request_id=a.original),
                 (SELECT body FROM batch_receipt WHERE request_id=a.original)),
        (SELECT content_sha256 FROM source WHERE source_id=a.source)
        FROM assets a ORDER BY original");
    let mut q = c.prepare(&query).map_err(db)?;
    let mut cursor = q.query([]).map_err(db)?;
    let mut rows = Entries::new();
    while let Some(r) = cursor.next().map_err(db)? {
        let id:String = r.get(0).map_err(db)?;
        let row = json!([r.get::<_,String>(1).map_err(db)?,r.get::<_,String>(2).map_err(db)?,
            r.get::<_,String>(3).map_err(db)?,r.get::<_,String>(4).map_err(db)?,
            r.get::<_,bool>(5).map_err(db)?,r.get::<_,Option<String>>(6).map_err(db)?,
            r.get::<_,Option<String>>(7).map_err(db)?]);
        if rows.insert(id,canonical::digest("input/1",&row)?).is_some() {
            return Err(Error::new("AMBIGUOUS_ORIGINAL"));
        }
    }
    Ok(rows)
}

fn access_history(c: &Connection) -> Result<Vec<Value>> {
    // Show the last recorded operation explicitly. No credential-store access
    // and no inference that a historical connection currently has a valid token.
    let mut q = c.prepare("WITH controls(brand,id,generation,state,request,seq) AS (
        SELECT CASE a.operation WHEN 'GARMIN_PERSONAL_CONTROL' THEN 'GARMIN' ELSE 'EIGHT_SLEEP' END,
          json_extract(f.body,'$.payload.connection'),'',json_extract(f.body,'$.payload.operation'),f.request_id,a.seq
          FROM confirmation f JOIN access_event a ON a.scope=f.request_id
          WHERE a.operation IN ('EIGHT_SLEEP_CONTROL','GARMIN_PERSONAL_CONTROL')
        UNION ALL SELECT provider,connection_id,generation,'BOUND',token_request,j.audit_seq
          FROM connect_connection JOIN job j ON j.job_id=token_request
        UNION ALL SELECT 'STANDING',json_extract(payload,'$.standing_control.connection_id'),
          json_extract(payload,'$.standing_control.generation'),
          CASE json_extract(payload,'$.standing_control.enabled') WHEN 1 THEN 'ENABLED' ELSE 'STOPPED' END,job_id,audit_seq
          FROM job WHERE kind='PROVIDER_CONTROL' AND json_type(payload,'$.standing_control')='object'
        UNION ALL SELECT 'GRANT',grant_id,'',state,coalesce(control_request,grant_id),audit_seq FROM grant_history),
        ordered AS (SELECT *,row_number() OVER(PARTITION BY brand,id,generation ORDER BY seq DESC) n FROM controls)
        SELECT brand,id,generation,state,request FROM ordered WHERE n=1 ORDER BY brand,id,generation").map_err(db)?;
    let rows=q.query_map([],|r|Ok(json!({"kind":r.get::<_,String>(0)?,"id":r.get::<_,String>(1)?,
        "generation":r.get::<_,String>(2)?,"last_recorded":r.get::<_,String>(3)?,"request":r.get::<_,String>(4)?}))).map_err(db)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)
}

impl Store {
    pub fn compare_personal_node(&mut self, s:&Session, other_scope:&HostStorageScope, other:&Path,
        key:&DataKey, offset:usize, clock:&dyn Clock) -> Result<Value> {
        self.require_owner_access(s,clock)?;
        if !self.scope.is_connect() || !other_scope.is_connect() || self.scope.is_production()!=other_scope.is_production()
            || self.root==other || offset>1_000_000 { return Err(Error::new("BINDING_MISMATCH")); }
        other_scope.category(other,"spaces",false)?;
        let _guard=recovery::lease(other,false)?;
        let file=other.join("space.sqlite3");
        recovery::regular(&file)?;
        for name in ["CREATE_INCOMPLETE","RESTORE_INCOMPLETE"] {
            if other.join(name).try_exists().map_err(recovery::io)? {return Err(Error::new("SPACE_INCOMPLETE"));}
        }
        for name in ["space.sqlite3-wal","space.sqlite3-shm","space.sqlite3-journal"] {
            match std::fs::symlink_metadata(other.join(name)) {
                Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
                Ok(_)=>return Err(Error::new("PERSONAL_SPACE_CHECKPOINT_REQUIRED")),
                Err(e)=>return Err(recovery::io(e)),
            }
        }
        let donor=recovery::open_closed_immutable(&file)?;
        key.apply(&donor)?;
        donor.execute_batch("PRAGMA query_only=ON;BEGIN").map_err(db)?;
        recovery::storage_header(&donor)?;
        let identity:(String,String)=donor.query_row("SELECT space_id,principal_id FROM space WHERE singleton=1",[],
            |r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
        let target=self.context(s)?;
        if identity.1!=target.principal {return Err(Error::new("PERSONAL_SUBJECT_UNCONFIRMED"));}
        recovery::integrity(&donor)?;
        let theirs=entries(&donor)?;
        let donor_access=access_history(&donor)?;
        self.audited(s,"PAGE","PERSONAL_SPACE_COMPARISON",&clock.utc(),|c|{
            let ours=entries(c)?;
            let target_access=access_history(c)?;
            let keys=ours.keys().chain(theirs.keys()).collect::<std::collections::BTreeSet<_>>();
            let mut totals=[0_usize;4];
            let mut page=Vec::new();
            for (i,id) in keys.into_iter().enumerate() {
                let (status,index)=match(ours.get(id),theirs.get(id)){
                    (Some(a),Some(b)) if a==b=>("SAME",0),
                    (Some(_),Some(_))=>("CONFLICT",1),
                    (Some(_),None)=>("TARGET_ONLY",2),
                    (None,Some(_))=>("OTHER_ONLY",3),
                    _=>unreachable!(),
                };
                totals[index]+=1;
                if i>=offset && page.len()<40 {page.push(json!({"original":id,"status":status}));}
            }
            let total:usize=totals.iter().sum();
            Ok(json!({"target":target.space,"other":identity.0,"same":totals[0],"conflicts":totals[1],
                "target_only":totals[2],"other_only":totals[3],"rows":page,"more":total>offset+40,
                "target_access":target_access,"other_access":donor_access,"migration_performed":false}))
        })
    }
}
