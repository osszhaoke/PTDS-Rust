use super::*;
use std::collections::BTreeMap;
pub(crate) const APP: i64 = 0x50544d44;
pub(crate) const VERSION: i64 = 13;
const SQL: &str = include_str!("schema_v13.sql");
pub(crate) fn enabled(c: &Connection) -> Result<bool> {
    let (app, version): (i64, i64) = c
        .query_row(
            "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db)?;
    let marker: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='clinical_report_revision')",
            [],
            |r| r.get(0),
        )
        .map_err(db)?;
    if marker != (app == APP && version == VERSION) || (app == APP) != (version == VERSION) {
        return Err(Error::new("UNSUPPORTED_SCHEMA"));
    }
    Ok(marker)
}
pub(super) fn enable(c: &Transaction) -> Result<()> {
    if enabled(c)? {
        return Ok(());
    }
    let raw: i64 = c
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(db)?;
    if raw != APPLICATION_ID
        || crate::recovery::storage_header(c)? != SCHEMA
        || crate::retirement::profile(c)?.is_production()
    {
        return Err(Error::new("MEDICAL_SYNTHETIC_V8_REQUIRED"));
    }
    c.execute_batch(SQL).map_err(db)?;
    c.pragma_update(None, "application_id", APP).map_err(db)?;
    c.pragma_update(None, "user_version", VERSION).map_err(db)
}
fn definitions(c: &Connection) -> Result<BTreeMap<String, String>> {
    let mut q=c.prepare("SELECT name,sql FROM sqlite_schema WHERE name LIKE 'clinical_%' OR name LIKE 'immutable_clinical_%'").map_err(db)?;
    q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(db)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db)
}
pub(super) fn verify(c: &Connection) -> Result<()> {
    if !enabled(c)? {
        return Ok(());
    }
    let spec = Connection::open_in_memory().map_err(db)?;
    spec.execute_batch(SQL).map_err(db)?;
    if crate::retirement::profile(c)?.is_production() || definitions(&spec)? != definitions(c)? {
        return Err(Error::new("MEDICAL_SCHEMA_MISMATCH"));
    }
    let unlinked:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM clinical_observation_version v WHERE NOT EXISTS
       (SELECT 1 FROM clinical_receipt_observation l WHERE l.request_id=v.confirmation_id AND l.observation_id=v.observation_id AND l.revision=v.revision))",[],|r|r.get(0)).map_err(db)?;
    let orphan_run:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM clinical_run r WHERE NOT EXISTS(SELECT 1 FROM job j WHERE j.job_id=r.run_id AND j.state='PUBLISHED' AND json_extract(j.payload,'$.schema')='P0-RUN/1'))",[],|r|r.get(0)).map_err(db)?;
    if orphan_run || unlinked {
        return Err(Error::new("HISTORY_CLOSURE_ERROR"));
    }
    Ok(())
}
