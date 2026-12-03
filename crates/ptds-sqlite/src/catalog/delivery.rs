//! A window may lose the reply to an approved operation. Keep one unresolved
//! receipt pointer per space, principal and branch; the normal Store receipt is
//! the sole authority on what was committed. No form or file contents live here.
use super::*;

const PENDING: &str = "CREATE TABLE IF NOT EXISTS catalog_pending_delivery (
    space TEXT NOT NULL, principal TEXT NOT NULL, branch TEXT NOT NULL,
    ticket TEXT NOT NULL, request TEXT NOT NULL, operation TEXT NOT NULL, original TEXT NOT NULL,
    PRIMARY KEY(space,principal,branch), UNIQUE(request)) STRICT";

impl Store {
    fn catalog_pending(&self, session: &Session) -> Result<Option<Value>> {
        let ctx = self.context(session)?;
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='catalog_pending_delivery')",
            [], |r| r.get(0)).map_err(db)?;
        if !exists { return Ok(None); }
        self.conn.query_row("SELECT ticket,request,operation,original FROM catalog_pending_delivery
            WHERE space=?1 AND principal=?2 AND branch=?3",params![ctx.space,ctx.principal,ctx.branch],|r| {
            Ok(json!({"ticket":r.get::<_,String>(0)?,"request":r.get::<_,String>(1)?,
                "operation":r.get::<_,String>(2)?,"original":r.get::<_,String>(3)?}))
        }).optional().map_err(db)
    }

    pub fn require_catalog_delivery_ready(&self, session: &Session) -> Result<()> {
        if self.catalog_pending(session)?.is_some() { return Err(Error::new("CATALOG_RECOVERY_REQUIRED")); }
        Ok(())
    }

    pub fn track_catalog_delivery(&mut self, session: &Session, ticket: Option<&str>,
                                  operation: &str, request: &str, original: &str) -> Result<()> {
        let Some(ticket) = ticket else { return Ok(()); };
        for id in [ticket,request,original] { opaque(id)?; }
        if !ptds_app::report::is_action(operation) && (self.scope.is_production() || !matches!(operation,"P0_IMPORT_AND_ADOPT"|"P0_ADOPT_REPORT"|"MANUAL_SAVE"|"MANUAL_CORRECT"|"MANUAL_RETRACT"|
            "FILE_SAVE"|"REPORT_CORRECT"|"REPORT_RETRACT"|"GARMIN_ACCEPT"|"GARMIN_KEEP")) { return Err(Error::new("SOURCE_NOT_ADMITTED")); }
        let ctx = self.context(session)?;
        self.transact(|tx| {
            check_context(tx,session,&ctx.space,&ctx.principal)?;
            tx.execute_batch(PENDING).map_err(db)?;
            let linked = tx.execute("INSERT INTO catalog_pending_delivery
                (space,principal,branch,ticket,request,operation,original) VALUES (?1,?2,?3,?4,?5,?6,?7)
                ON CONFLICT(space,principal,branch) DO NOTHING",
                params![ctx.space,ctx.principal,ctx.branch,ticket,request,operation,original]).map_err(db)?;
            if linked != 1 { return Err(Error::new("CATALOG_RECOVERY_REQUIRED")); }
            Ok(())
        })
    }

    pub fn catalog_delivery(&mut self, session: &Session, utc: &str) -> Result<Value> {
        let Some(mut pointer) = self.catalog_pending(session)? else { return Ok(Value::Null); };
        let request = pointer["request"].as_str().ok_or(Error::new("STORAGE_CORRUPT"))?;
        let status = self.request_status(session,request,utc)?;
        pointer["state"] = match status["state"].as_str() {
            Some("COMMITTED") if status["kind"]=="SAVE_OR_AMEND" && status["receipt"]["request_id"]==request => json!("COMMITTED"),
            Some("ABSENT_CONFIRMED") if status["kind"]=="NONE" => json!("ABSENT_CONFIRMED"),
            _ => json!("UNKNOWN")
        };
        Ok(pointer)
    }

    pub fn acknowledge_catalog_delivery(&mut self, session: &Session, request: &str, ticket: &str, utc: &str) -> Result<()> {
        opaque(request)?;opaque(ticket)?;
        let pointer = self.catalog_delivery(session,utc)?;
        if pointer.is_null() { return Ok(()); } // A repeated acknowledgement is harmless.
        if pointer["request"]!=request || pointer["ticket"]!=ticket ||
            !matches!(pointer["state"].as_str(),Some("COMMITTED"|"ABSENT_CONFIRMED")) {
            return Err(Error::new("CATALOG_RECOVERY_REQUIRED"));
        }
        let ctx=self.context(session)?;
        self.transact(|tx|{
            check_context(tx,session,&ctx.space,&ctx.principal)?;
            let cleared=tx.execute("DELETE FROM catalog_pending_delivery WHERE space=?1 AND principal=?2
                AND branch=?3 AND request=?4 AND ticket=?5",params![ctx.space,ctx.principal,ctx.branch,request,ticket]).map_err(db)?;
            if cleared!=1 {return Err(Error::new("CATALOG_RECOVERY_REQUIRED"));}
            Ok(())
        })
    }
}
