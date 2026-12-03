//! In-place local upgrade. The original Oura admission and its token jobs stay intact.
use crate::*;
use crate::provider_erasure as health;
use ptds_app::access::Action;
use ptds_app::connect_contract::{RuntimeAdmission, unix, unix_at, whoop_local::*};
use ptds_app::host_contract::{DUAL_STORAGE_CONTRACT, DUAL_STORAGE_SCHEMA, HEALTH_STORAGE_SCHEMA, WHOOP_FIRST_SCHEMA, WHOOP_FIRST_CONTRACT, is_dual_schema};
use ptds_app::ports::Clock;
use rusqlite::OptionalExtension;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const DDL: &str = include_str!("whoop_migration.sql");

/// Distinct lineage prevents an old reader from accepting a space without its expected Oura receipt.
fn upgrade_target(from: i64) -> Result<(i64, &'static str)> {
    match from {
        SCHEMA => Ok((WHOOP_FIRST_SCHEMA, WHOOP_FIRST_CONTRACT)),
        HEALTH_STORAGE_SCHEMA => Ok((DUAL_STORAGE_SCHEMA, DUAL_STORAGE_CONTRACT)),
        _ => Err(Error::new("WHOOP_LOCAL_SCHEMA_REQUIRED")),
    }
}
const UPGRADE: &str = "WHOOP_LOCAL_UPGRADE";
fn invalid() -> Error { Error::new("WHOOP_LOCAL_HISTORY") }

struct Migration {
    request: String,
    seq: i64,
    raw: String,
    confirmation: Value,
    at: String,
}

fn migration(c: &Connection) -> Result<Migration> {
    let (request,seq,raw,body,at): (String,i64,String,String,String) = c.query_row(
        "SELECT m.request_id,m.audit_seq,m.grant_file,h.body,h.recorded_at
         FROM whoop10_migration m JOIN confirmation h ON h.request_id=m.request_id
         JOIN access_event e ON e.seq=m.audit_seq AND e.recorded_at=h.recorded_at
         WHERE m.singleton=1", [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))
        .map_err(|_| invalid())?;
    Ok(Migration {request,seq,raw,confirmation:decode(&body)?,at})
}

fn check_receipt(c: &Connection, m: &Migration) -> Result<()> {
    health::check_action(c, &m.confirmation, UPGRADE, &m.request)?;
    let scope = &m.confirmation["payload"]["scope"];
    let target = recovery::storage_header(c)?;
    let from = if target == WHOOP_FIRST_SCHEMA { SCHEMA } else { HEALTH_STORAGE_SCHEMA };
    let (to, contract) = upgrade_target(from)?;
    if target != to || scope["file_sha256"] != canonical::sha256(m.raw.as_bytes())
        || scope["from_schema"] != from.to_string() || scope["to_schema"] != to.to_string()
        || scope["contract"] != contract {
        return Err(invalid());
    }
    Ok(())
}

fn verify_rows(c: &Connection, grant: &LocalWhoopGrant) -> Result<()> {
    for (sql, id, expected) in [
        ("SELECT body FROM connect_app WHERE app_id=?1 AND version=?2", LOCAL_APP, grant.application_record()),
        ("SELECT body FROM connect_policy WHERE policy_id=?1 AND version=?2", LOCAL_POLICY, grant.policy_record()),
    ] {
        let raw: String = c.query_row(sql, params![id, LOCAL_VERSION], |r| r.get(0)).map_err(|_| invalid())?;
        if decode(&raw)? != expected {return Err(invalid());}
    }
    Ok(())
}

fn verified(c: &Connection, base: &RuntimeAdmission, when: Option<u64>) -> Result<LocalWhoopGrant> {
    let m = migration(c)?;
    check_receipt(c, &m)?;
    let context: Context = serde_json::from_value(m.confirmation["context"].clone()).map_err(|_|invalid())?;
    let proof = m.confirmation["payload"]["scope"]["installation_public_key"].as_str().ok_or_else(invalid)?;
    let binding = LocalWhoopBinding::from_session(base, &context, proof.to_owned());
    let grant = LocalWhoopGrant::verify(m.raw.as_bytes(), base, &binding, when.unwrap_or(unix_at(&m.at)?))?;
    verify_rows(c, &grant)?;
    Ok(grant)
}

pub(crate) fn has_companion(c:&Connection)->Result<bool> {
    Ok(is_dual_schema(recovery::storage_header(c)?))
}

pub(crate) fn companion_connection(c:&Connection,id:&str,generation:&str)->Result<bool> {
    if !has_companion(c)? {return Ok(false);}
    c.query_row("SELECT EXISTS(SELECT 1 FROM connect_connection WHERE connection_id=?1 AND generation=?2
        AND provider='WHOOP' AND app_id=?3 AND app_version=?4 AND policy_id=?5 AND policy_version=?4)",
        params![id,generation,LOCAL_APP,LOCAL_VERSION,LOCAL_POLICY],|r|r.get(0)).map_err(db)
}

pub(crate) fn verified_now(c:&Connection,base:&RuntimeAdmission,clock:&dyn Clock)->Result<()> {
    verified(c,base,Some(unix(clock)?)).map(|_|())
}

pub(crate) fn admitted_at(c:&Connection,seq:i64,utc:&str)->Result<bool> {
    if !has_companion(c)? {return Ok(false);}
    let now=i64::try_from(unix_at(utc)?).map_err(|_|invalid())?;
    c.query_row("SELECT EXISTS(SELECT 1 FROM whoop10_migration WHERE audit_seq<?1
        AND CAST(json_extract(grant_file,'$.grant.issued_unix') AS INTEGER)<=?2
        AND CAST(json_extract(grant_file,'$.grant.expires_unix') AS INTEGER)>?2)", params![seq,now], |r|r.get(0)).map_err(db)
}

pub(crate) fn verify_open(c: &Connection, base: &RuntimeAdmission) -> Result<()> {
    if !has_companion(c)? { return Ok(()); }
    for name in ["whoop10_migration","whoop10_migration_no_delete","whoop10_migration_no_update"] {
        let sql: String = c.query_row("SELECT sql FROM sqlite_schema WHERE name=?1",[name],|r|r.get(0)).map_err(|_|invalid())?;
        if !DDL.lines().any(|line| line.trim_start().starts_with(&format!("CREATE TABLE {name}("))
            || line.trim_start().starts_with(&format!("CREATE TRIGGER {name} "))) || !DDL.contains(&(sql+";")) {
            return Err(invalid());
        }
    }
    verified(c, base, None).map(|_| ())
}

pub(crate) fn verify_history(c: &Connection, used: &mut BTreeSet<String>, claimed: &mut BTreeSet<i64>) -> Result<()> {
    if !has_companion(c)? { return Ok(()); }
    let m=migration(c)?;
    check_receipt(c,&m)?;
    if !used.insert(m.request.clone()) {return Err(invalid());}
    health::claim_event(c,m.seq,UPGRADE,&m.request,claimed)
}

pub(crate) fn status(c: &Connection, id: &str) -> Result<Option<Value>> {
    if !has_companion(c)? { return Ok(None); }
    let at: Option<String> = c.query_row("SELECT h.recorded_at FROM whoop10_migration m
        JOIN confirmation h ON h.request_id=m.request_id WHERE m.request_id=?1",
        [id], |r|r.get(0)).optional().map_err(db)?;
    let schema = recovery::storage_header(c)?;
    Ok(at.map(|time| json!({"request_id":id,"kind":UPGRADE,"state":"COMMITTED","schema":schema,"recorded_at":time})))
}

/// A live session and the public half of its vault-held installation key must
/// match the administrator signature and the committed migration.
#[derive(Clone)]
pub struct LocalWhoopClient {
    base_file: String,
    binding: LocalWhoopBinding,
    grant: LocalWhoopGrant,
    file_digest: String,
}
impl LocalWhoopClient {
    pub fn redirect_uri(&self) -> &str { self.grant.redirect_uri() }
    pub fn client_id(&self) -> &str { self.grant.client_id() }
    pub fn secret_purpose(&self) -> String { format!("WHOOP_LOCAL_ADMIN_SECRET/1/{}", self.file_digest) }
    pub fn space(&self) -> &str { &self.binding.space }
    pub fn current(&self, base: &RuntimeAdmission, now: u64) -> Result<()> {
        base.current(now)?;
        if base.file_digest() != self.base_file || base.installation() != self.binding.installation {
            return Err(invalid());
        }
        self.grant.valid_at(now)
    }
}
impl Store {
    pub fn local_whoop_available(&self, s:&Session, clock:&dyn Clock)->Result<bool>{
        if !has_companion(&self.conn)? {return Ok(false);}
        self.require_connect(s,clock)?;
        verified_now(&self.conn,&self.runtime_admission.as_ref().ok_or_else(invalid)?.0,clock)?;
        Ok(true)
    }
    pub fn local_whoop_client(&self,s:&Session,proof:String,clock:&dyn Clock)->Result<LocalWhoopClient>{
        self.require_connect(s,clock)?;
        if !has_companion(&self.conn)? {return Err(Error::new("WHOOP_LOCAL_SCHEMA_REQUIRED"));}
        let base=&self.runtime_admission.as_ref().ok_or_else(invalid)?.0;
        let m=migration(&self.conn)?;
        check_receipt(&self.conn,&m)?;
        let binding=LocalWhoopBinding::from_session(base,s.context()?,proof);
        let captured: Context = serde_json::from_value(m.confirmation["context"].clone()).map_err(|_| invalid())?;
        let proof = m.confirmation["payload"]["scope"]["installation_public_key"].as_str().ok_or_else(invalid)?;
        if LocalWhoopBinding::from_session(base, &captured, proof.into()) != binding {
            return Err(Error::new("WHOOP_SUPPLEMENT_BINDING"));
        }
        let grant=LocalWhoopGrant::verify(m.raw.as_bytes(),base,&binding,unix(clock)?)?;
        verify_rows(&self.conn,&grant)?;
        Ok(LocalWhoopClient{base_file:base.file_digest().into(),binding,grant,file_digest:canonical::sha256(m.raw.as_bytes())})
    }

    pub fn local_whoop_projection(&self,s:&Session,plan:&ptds_app::provider_api::FetchPlan,clock:&dyn Clock)->Result<LocalWhoopProjection>{
        if !companion_connection(&self.conn,&plan.connection_id,&plan.connection_generation)? {return Err(Error::new("PROVIDER_BINDING"));}
        self.standing_current(s,plan,clock)?;
        let base=&self.runtime_admission.as_ref().ok_or_else(invalid)?.0;
        let m=migration(&self.conn)?;
        let proof=m.confirmation["payload"]["scope"]["installation_public_key"].as_str().ok_or_else(invalid)?;
        let binding=LocalWhoopBinding::from_session(base,s.context()?,proof.to_owned());
        let grant=LocalWhoopGrant::verify(m.raw.as_bytes(),base,&binding,unix(clock)?)?;
        verify_rows(&self.conn,&grant)?;
        LocalWhoopProjection::verify(m.raw.as_bytes(),base,&binding,plan,unix(clock)?)
    }
    pub fn local_whoop_upgrade_preview(&self,s:&Session,raw:&[u8],proof:&str,clock:&dyn Clock)->Result<Value>{
        self.verified_whoop_upgrade(s, raw, proof, clock).map(|(preview, _)| preview)
    }

    fn verified_whoop_upgrade(&self, s:&Session, raw:&[u8], proof:&str, clock:&dyn Clock)
        -> Result<(Value, crate::maintenance::VerifiedSnapshot)> {
        crate::maintenance::VerifiedSnapshot::read(&self.conn, || self.whoop_upgrade_scope(s, raw, proof, clock))
    }

    fn whoop_upgrade_scope(&self, s:&Session, raw:&[u8], proof:&str, clock:&dyn Clock) -> Result<Value> {
        let base=&self.runtime_admission.as_ref().ok_or_else(invalid)?.0;
        if self.scope.is_production() != base.is_production() {
            return Err(Error::new("WHOOP_LOCAL_UPGRADE_NOT_ADMITTED"));
        }
        base.check_local_whoop_upgrade()?;
        #[cfg(feature="file-engineering")]
        if crate::file_schema::enabled(&self.conn)?{return Err(Error::new("FILE_SCHEMA_UPGRADE_ORDER"))}
        let from = recovery::storage_header(&self.conn)?;
        let (to, contract) = upgrade_target(from)?;
        self.verify_physical()?;
        self.require_connect(s,clock)?;
        let ctx=self.context(s)?;
        let binding=LocalWhoopBinding::from_session(base,&ctx,proof.to_owned());
        LocalWhoopGrant::verify(raw,base,&binding,unix(clock)?)?;
        health::controlled_copies(&self.scope,&self.root)?;
        health::upgrade_capacity(&self.conn)?;
        if from == HEALTH_STORAGE_SCHEMA { health::open_authority(&self.conn,base)?; }
        Ok(json!({"from_schema":from.to_string(),"to_schema":to.to_string(),"contract":contract,
            "file_sha256":canonical::sha256(raw),"installation_public_key":proof,"base_file":base.file_digest(),
            "revision":revision(&self.conn)?.to_string()}))
    }

    pub fn upgrade_local_whoop(&mut self, s:&Session, raw:&[u8], proof:&str, action:&mut Action, clock:&dyn Clock)->Result<Value>{
        let _lease=Self::lock_configuration_file(self.scope.root())?;
        let (preview, snapshot)=self.verified_whoop_upgrade(s,raw,proof,clock)?;
        let ctx=self.context(s)?;
        let base=self.runtime_admission.as_ref().ok_or_else(invalid)?.0.clone();
        let binding=LocalWhoopBinding::from_session(&base,&ctx,proof.to_owned());
        action.require_health_review(self.scope.is_production())?;
        action.verify_profile(&base.profile())?;
        if action.operation()!=UPGRADE || action.payload()["scope"]!=preview {return Err(Error::new("WHOOP_LOCAL_SNAPSHOT_CHANGED"));}
        action.consume(s,clock)?;
        let id=action.request();
        let from = recovery::storage_header(&self.conn)?;
        let (to, _) = upgrade_target(from)?;
        self.conn.execute_batch("PRAGMA legacy_alter_table=ON; PRAGMA secure_delete=ON").map_err(db)?;
        let scope = self.scope.clone();
        let root = self.root.clone();
        let result=self.transact_reserved(|tx|{
            check_context(tx,s,&ctx.space,&ctx.principal)?;
            crate::grants::request_unused(tx,id)?;
            if recovery::storage_header(tx)? != from || preview["revision"]!=revision(tx)?.to_string() {
                return Err(Error::new("WHOOP_LOCAL_SNAPSHOT_CHANGED"));
            }
            base.current(unix(clock)?)?;
            health::controlled_copies(&scope,&root)?;
            health::upgrade_capacity(tx)?;
            let originals=snapshot.enter(tx, "WHOOP_LOCAL_SNAPSHOT_CHANGED")?;
            let grant=LocalWhoopGrant::verify(raw,&base,&binding,unix(clock)?)?;
            if from == SCHEMA {
                tx.execute_batch(health::DDL).map_err(db)?;
                health::install_erasure_guards(tx)?;
                tx.execute_batch(include_str!("schema_v12.sql")).map_err(db)?;
            } else {
                tx.execute_batch(include_str!("schema_v10.sql")).map_err(db)?;
            }
            tx.execute_batch(DDL).map_err(db)?;
            let at=clock.utc();
            let seq=audit(tx,&ctx,UPGRADE,id,"MAINTENANCE",s.release_channel()?,&at)?;
            tx.execute("INSERT INTO confirmation VALUES(?1,?2,?3)",params![id,text(&action.history())?,at]).map_err(db)?;
            tx.execute("INSERT INTO whoop10_migration VALUES(1,?1,?2,?3)",params![id,seq,std::str::from_utf8(raw).map_err(|_|invalid())?]).map_err(db)?;
            tx.execute("INSERT INTO connect_app VALUES(?1,?2,?3)",params![LOCAL_APP,LOCAL_VERSION,text(&grant.application_record())?]).map_err(db)?;
            tx.execute("INSERT INTO connect_policy VALUES(?1,?2,?3)",params![LOCAL_POLICY,LOCAL_VERSION,text(&grant.policy_record())?]).map_err(db)?;
            tx.pragma_update(None,"user_version",to).map_err(db)?;
            health::open_authority(tx,&base)?;
            originals.finish(tx)
        });
        self.conn.execute_batch("PRAGMA legacy_alter_table=OFF").map_err(db)?;
        result?;
        self.forget_health7();
        self.request_status(s,id,&clock.utc())
    }
}
