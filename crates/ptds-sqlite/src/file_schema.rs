//! Opt-in file-origin schema in the synthetic engineering build only.
use crate::provider_erasure as health;
use crate::*;
use ptds_app::{access::Action, ports::Clock};
use serde_json::{Value, json};
use std::collections::BTreeSet;
const DDL: &str = include_str!("schema_v11.sql");
pub(crate) const APP: i64 = 0x50544642;
const UPGRADE: &str = "FILE_SCHEMA_UPGRADE";
fn invalid() -> Error {
    Error::new("FILE_SCHEMA_IDENTITY")
}
pub(crate) fn enabled(c: &Connection) -> Result<bool> {
    let header: i64 = c
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(db)?;
    let app: i64 = c
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(db)?;
    let app=crate::garmin_review::base_app(c,app)?;
    let marker:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='file11_migration')",[],|r|r.get(0)).map_err(db)?;
    if marker != (header == 11) || marker != (app == APP) {
        return Err(invalid());
    }
    Ok(marker)
}
pub(crate) fn underlying(c: &Connection) -> Result<i64> {
    if !enabled(c)? {
        return Err(invalid());
    }
    let base: i64 = c
        .query_row(
            "SELECT previous FROM file11_migration WHERE singleton=1",
            [],
            |r| r.get(0),
        )
        .map_err(db)?;
    if !matches!(base, 8..=10) {
        return Err(invalid());
    }
    Ok(base)
}
pub(crate) fn verify_history(
    c: &Connection,
    used: &mut BTreeSet<String>,
    claimed: &mut BTreeSet<i64>,
) -> Result<()> {
    if !enabled(c)? {
        return Ok(());
    }
    let (id,seq,base,raw):(String,i64,i64,String)=c.query_row("SELECT m.request_id,m.audit_seq,m.previous,f.body FROM file11_migration m JOIN confirmation f ON f.request_id=m.request_id WHERE m.singleton=1",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(|_|invalid())?;
    for (name, statement) in [
        ("source", "CREATE TABLE source_files11("),
        ("space", "CREATE TABLE space_files11("),
        ("file11_migration", "CREATE TABLE file11_migration("),
    ] {
        let actual: String = c
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE type='table' AND name=?1",
                [name],
                |r| r.get(0),
            )
            .map_err(|_| invalid())?;
        let wanted = DDL
            .split_once(statement)
            .ok_or_else(invalid)?
            .1
            .split_once(';')
            .ok_or_else(invalid)?
            .0;
        if actual.split_once('(').map(|(_, body)| body) != Some(wanted) {
            return Err(invalid());
        }
    }
    for name in ["file11_fixed", "file11_keep"] {
        let actual: String = c
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE type='trigger' AND name=?1",
                [name],
                |r| r.get(0),
            )
            .map_err(|_| invalid())?;
        if !actual.ends_with(" END") || !DDL.contains(&(actual + ";")) {
            return Err(invalid());
        }
    }
    let body = decode(&raw)?;
    health::check_action(c, &body, UPGRADE, &id)?;
    let scope = &body["payload"]["scope"];
    if scope["from"] != base.to_string()
        || scope["to"] != "11"
        || scope["contract"] != "0.12.0"
        || !used.insert(id.clone())
    {
        return Err(invalid());
    }
    health::claim_event(c, seq, UPGRADE, &id, claimed)
}
impl Store {
    pub fn prepare_file_upgrade(
        &mut self,
        s: &Session,
        review: &mut dyn ptds_app::ports::Review,
        ids: &dyn ptds_app::ports::Ids,
        clock: &dyn Clock,
    ) -> Result<Action> {
        let preview = self.file_upgrade_preview(s)?;
        s.prepare_profile_action(
            UPGRADE,
            preview,
            &crate::retirement::profile(&self.conn)?,
            review,
            ids,
            clock,
        )
    }
    pub fn file_schema_ready(&self) -> Result<bool> {
        enabled(&self.conn)
    }
    pub fn file_upgrade_preview(&mut self, s: &Session) -> Result<Value> {
        self.context(s)?;
        if self.scope.is_production()
            || crate::retirement::profile(&self.conn)?.nature != "SYNTHETIC"
        {
            return Err(Error::new("SOURCE_NOT_ADMITTED"));
        }
        if enabled(&self.conn)? {
            return Err(Error::new("FILE_SCHEMA_ALREADY_CURRENT"));
        }
        health::controlled_copies(&self.scope, &self.root)?;
        health::upgrade_capacity(&self.conn)?;
        crate::recovery::integrity(&self.conn)?;
        let from = recovery::storage_header(&self.conn)?;
        let required = self
            .conn
            .query_row(
                "SELECT page_count*page_size FROM pragma_page_count,pragma_page_size",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map_err(db)?;
        if fs2_space(&self.root)?
            < u64::try_from(required)
                .map_err(|_| invalid())?
                .saturating_mul(3)
                + 16 * 1024 * 1024
        {
            return Err(Error::new("FILE_UPGRADE_DISK_SPACE"));
        }
        Ok(
            json!({"from":from.to_string(),"to":"11","contract":"0.12.0","revision":revision(&self.conn)?.to_string()}),
        )
    }
    pub fn upgrade_files(
        &mut self,
        s: &Session,
        action: &mut Action,
        clock: &dyn Clock,
    ) -> Result<Value> {
        let _lock = Self::lock_configuration_file(self.scope.root())?;
        let scope = self.file_upgrade_preview(s)?;
        let ctx = self.context(s)?;
        action.verify_profile(&crate::retirement::profile(&self.conn)?)?;
        action.require_health_review(false)?;
        if action.operation() != UPGRADE || action.payload()["scope"] != scope {
            return Err(Error::new("FILE_UPGRADE_CHANGED"));
        }
        action.consume(s, clock)?;
        let request = action.request().to_owned();
        let at = clock.utc();
        // SQLite's documented table rebuild procedure. Only this leased Store has
        // this connection; restore and verify FK enforcement on every exit.
        self.conn
            .execute_batch("PRAGMA legacy_alter_table=ON; PRAGMA foreign_keys=OFF")
            .map_err(db)?;
        let result=self.transact_reserved(|tx|{
            check_context(tx,s,&ctx.space,&ctx.principal)?;crate::grants::request_unused(tx,&request)?;
            let prev=recovery::storage_header(tx)?;
            if scope["from"]!=prev.to_string()||scope["revision"]!=revision(tx)?.to_string(){return Err(Error::new("FILE_UPGRADE_CHANGED"))}
            let definitions={
                let mut q=tx.prepare("SELECT sql FROM sqlite_schema WHERE tbl_name IN ('source','space') AND type IN ('index','trigger') AND sql IS NOT NULL ORDER BY type,name").map_err(db)?;
                q.query_map([],|r|r.get::<_,String>(0)).map_err(db)?.collect::<std::result::Result<Vec<_>,_>>().map_err(db)?
            };
            tx.execute_batch(DDL).map_err(db)?;
            for definition in definitions{tx.execute_batch(&definition).map_err(db)?}
            let seq=audit(tx,&ctx,UPGRADE,&request,"MAINTENANCE",s.release_channel()?,&at)?;
            tx.execute("INSERT INTO confirmation VALUES(?1,?2,?3)",params![request,text(&action.history())?,at]).map_err(db)?;
            tx.execute("INSERT INTO file11_migration VALUES(1,?1,?2,?3)",params![prev,request,seq]).map_err(db)?;
            tx.pragma_update(None,"application_id",crate::garmin_review::header_for(tx,APP)?).map_err(db)?;tx.pragma_update(None,"user_version",11).map_err(db)?;
            if tx.query_row("SELECT count(*) FROM pragma_foreign_key_check",[],|r|r.get::<_,i64>(0)).map_err(db)?!=0{return Err(invalid())}
            recovery::integrity(tx)
        });
        if self
            .conn
            .execute_batch("PRAGMA foreign_keys=ON;PRAGMA legacy_alter_table=OFF")
            .is_err()
            || self
                .conn
                .pragma_query_value(None, "foreign_keys", |r| r.get::<_, i64>(0))
                .ok()
                != Some(1)
        {
            self.poisoned = true;
            return Err(Error::new("UNKNOWN"));
        }
        result?;
        Ok(json!({"request":request,"state":"COMMITTED","schema":"11"}))
    }
}
// Use the existing host filesystem facility. This checks only the volume of this synthetic space.
fn fs2_space(path: &std::path::Path) -> Result<u64> {
    let result = std::process::Command::new("/bin/df")
        .args(["-k", "-P"])
        .arg(path)
        .env_clear()
        .env("LC_ALL", "C")
        .output()
        .map_err(|_| Error::new("FILE_UPGRADE_DISK_SPACE"))?;
    if !result.status.success() {
        return Err(Error::new("FILE_UPGRADE_DISK_SPACE"));
    }
    String::from_utf8_lossy(&result.stdout)
        .lines()
        .last()
        .and_then(|l| l.split_whitespace().nth(3))
        .and_then(|s| s.parse::<u64>().ok())
        .and_then(|k| k.checked_mul(1024))
        .ok_or(Error::new("FILE_UPGRADE_DISK_SPACE"))
}
