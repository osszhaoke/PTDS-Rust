#![forbid(unsafe_code)]
mod backup;
mod batches;
mod commit;
pub mod catalog;
pub mod device_delivery;
mod day_receipts;
mod personal_comparison;
pub mod encryption;
pub mod export;
mod grants;
mod garmin_review;
pub mod garmin_personal;
pub mod eight_sleep;
mod provider_erasure;
mod local_whoop;
mod maintenance;
pub use local_whoop::LocalWhoopClient;
mod provider_ingest;
mod query;
#[cfg(feature="file-engineering")]
pub mod file_schema;
mod medical_observations;
mod medical_schema;
pub mod medical_runs;
mod recovery;
mod retirement;
pub mod scope;
use ptds_app::{
    Error, Result, canonical,
    commands::{Context, Session},
};
pub use query::{HistoryCursor, Maintenance, Source};
pub use retirement::Retirement;
pub use provider_ingest::Health7Access;
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
pub use scope::{HostStorageScope, SyntheticSlice};
use std::{fs::File, path::PathBuf};
pub const APPLICATION_ID: i64 = 0x50544453;
pub const SCHEMA: i64 = ptds_app::host_contract::STORAGE_SCHEMA;
// Public audit JSON: fixed syntax + nine strings (128 bytes, 6x escaping)
// + four decimal i64/u64 fields (at most 20 bytes each).
const C_AUDIT_RECORD_BOUND: i64 = r#"{"seq":"","class":"","actor":"","session":"","operation":"","scope":"","channel":"","epoch":"","snapshot":"","history_snapshot":"","branch_snapshot":"","decision":"","recorded_at":""}"#.len() as i64 + 9 * 128 * 6 + 4 * 20;
// One control: three bounded bodies (history/confirmation/receipt), two audits
// (status + operation). SQL accounting adds 4 delimiters to each 2x row.
// 32 queued commands + one priority slot + one pending-batch/close terminal path.
const C_CONTROL_RESERVE: i64 =
    (32 + 1 + 1) * (3 * (2 * 4096 + 4) + 2 * (2 * C_AUDIT_RECORD_BOUND + 4));
const BUSINESS_PACKAGE_LIMIT: i64 = 512 * 1024 * 1024 - 10 * 1024 * 1024 - C_CONTROL_RESERVE;
/// One host owns this connection and its physical-space lease until close completes.
pub struct Store {
    conn: Connection,
    lease: File,
    root: PathBuf,
    scope: HostStorageScope,
    db_identity: (u64, u64),
    space: String,
    principal: String,
    poisoned: bool,
    host_session: Option<(String, String)>,
    live_grant: Option<grants::LiveGrant>,
    device_grants: std::collections::BTreeMap<String,grants::LiveGrant>,
    provider_live: Option<provider_ingest::LivePermission>,
    owner_operation: Option<(ptds_app::provider_admission::OwnerOperation, Context)>,
    current_check: Option<(Context, String)>,
    pending_whoop_check: Option<provider_ingest::PendingWhoopCheck>,
    runtime_admission: Option<(ptds_app::connect_contract::RuntimeAdmission, Context)>,
    uncertain_controls: std::collections::BTreeSet<String>,
    health7_access: Option<provider_ingest::Health7Owner>,
}
pub(crate) fn db(e: rusqlite::Error) -> Error {
    let code = match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => "BUSY",
        Some(rusqlite::ErrorCode::DiskFull) => "STORAGE_FULL",
        Some(rusqlite::ErrorCode::ConstraintViolation) => "CONSTRAINT_REJECTED",
        Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase) => {
            "STORAGE_CORRUPT"
        }
        _ => "STORAGE_IO",
    };
    Error::new(code)
}
pub(crate) fn text(v: &serde_json::Value) -> Result<String> {
    String::from_utf8(canonical::bytes(v)?).map_err(|_| Error::new("INVALID_JSON"))
}
pub(crate) fn opaque(id: &str) -> Result<()> {
    if id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(Error::new("INVALID_ID"));
    }
    Ok(())
}
pub(crate) fn decode(s: &str) -> Result<serde_json::Value> {
    canonical::parse(s.as_bytes())
}
pub(crate) fn check_context(
    conn: &Connection,
    session: &Session,
    space: &str,
    principal: &str,
) -> Result<Context> {
    let c = session.context()?;
    let branch: String = conn
        .query_row("SELECT branch_id FROM space", [], |r| r.get(0))
        .map_err(db)?;
    let epoch: i64 = conn
        .query_row("SELECT policy_epoch FROM space", [], |r| r.get(0))
        .map_err(db)?;
    if c.branch != branch
        || c.space != space
        || c.principal != principal
        || c.epoch != epoch.to_string()
    {
        return Err(Error::new("SESSION_REVOKED"));
    }
    Ok(c.clone())
}
pub(crate) fn revision(conn: &Connection) -> Result<i64> {
    conn.query_row("SELECT data_revision FROM space", [], |r| r.get(0))
        .map_err(db)
}
pub(crate) fn bump_history(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE space SET history_revision=history_revision+history_dirty,history_dirty=0",
        [],
    )
    .map_err(db)?;
    Ok(())
}
pub(crate) fn history_revision(conn: &Connection) -> Result<i64> {
    conn.query_row("SELECT history_revision FROM space", [], |r| r.get(0))
        .map_err(db)
}
pub(crate) fn business(conn: &Connection) -> Result<()> {
    if conn
        .prepare("SELECT 1 FROM job WHERE kind='MAINTENANCE' AND state='PENDING'")
        .map_err(db)?
        .exists([])
        .map_err(db)?
    {
        return Err(Error::new("BUSY"));
    }
    let n: i64 = conn
        .query_row("SELECT business_events FROM space", [], |r| r.get(0))
        .map_err(db)?;
    if n >= 1_000_000 - 32 * 3 {
        return Err(Error::new("AUDIT_CAPACITY"));
    }
    Ok(())
}
pub(crate) fn audit(
    conn: &Connection,
    c: &Context,
    op: &str,
    scope: &str,
    class: &str,
    channel: &str,
    utc: &str,
) -> Result<i64> {
    // Bound every event independently of callers; controls may expand sixfold.
    if [
        c.space.as_str(),
        c.principal.as_str(),
        c.session.as_str(),
        c.branch.as_str(),
        op,
        scope,
        class,
        channel,
        utc,
    ]
    .iter()
    .any(|v| v.len() > 128)
    {
        return Err(Error::new("LIMIT_EXCEEDED"));
    }
    if class == "BUSINESS" {
        let n: i64 = conn
            .query_row("SELECT business_events FROM space", [], |r| r.get(0))
            .map_err(db)?;
        if !(ptds_core::model::AuditBudget {
            business_limit: 1_000_000,
            max_queued: 32,
        })
        .commit_business(u64::try_from(n).map_err(|_| Error::new("STORAGE_CORRUPT"))?)
        {
            return Err(Error::new("AUDIT_UNAVAILABLE"));
        }
    }
    conn.execute("INSERT INTO access_event(class,actor,session,operation,scope,channel,epoch,snapshot,history_snapshot,branch_snapshot,decision,recorded_at) VALUES(?1,?2,?3,?4,?5,?6,?7,(SELECT data_revision FROM space),(SELECT history_revision+CASE WHEN history_dirty=1 OR ?4 IN ('EXPORT_JSON','EXPORT_CSV','BACKUP') THEN 1 ELSE 0 END FROM space),(SELECT branch_id FROM space),CASE WHEN ?4 LIKE 'DENIED_%' THEN 'DENIED' ELSE 'RELEASE_INTENT' END,?8)",params![class,c.principal,c.session,op,scope,channel,c.epoch,utc]).map_err(|_|Error::new("AUDIT_UNAVAILABLE"))?;
    let seq = conn.last_insert_rowid();
    if class == "BUSINESS" {
        conn.execute("UPDATE space SET business_events=business_events+1", [])
            .map_err(db)?;
    }
    Ok(seq)
}
impl Store {
    pub fn activate_connect(
        &mut self,
        s: &Session,
        admission: &ptds_app::connect_contract::RuntimeAdmission,
        clock: &dyn ptds_app::ports::Clock,
    ) -> Result<()> {
        let context = self.context(s)?;
        let current = admission.current(ptds_app::connect_contract::unix(clock)?);
        if let Some((old, owner)) = &self.runtime_admission {
            if owner != &context {
                return Err(Error::new("BINDING_MISMATCH"));
            }
            if current.is_err() || old.digest() != admission.digest()
                || old.installation() != admission.installation()
            {
                self.deactivate_connect(s, clock)?;
            }
        }
        current?;
        if !self.scope.is_connect()
            || self.scope.is_production() != admission.is_production()
            || crate::retirement::profile(&self.conn)? != admission.profile()
        {
            return Err(Error::new("RUNTIME_PROFILE_MISMATCH"));
        }
        self.runtime_admission = Some((admission.clone(), context));
        Ok(())
    }
    pub(crate) fn require_connect(
        &self,
        s: &Session,
        clock: &dyn ptds_app::ports::Clock,
    ) -> Result<()> {
        if crate::retirement::profile(&self.conn)?.connect.is_some() {
            let (a, c) = self
                .runtime_admission
                .as_ref()
                .ok_or_else(|| Error::new("RUNTIME_ADMISSION_REQUIRED"))?;
            if c != &self.context(s)? {
                return Err(Error::new("BINDING_MISMATCH"));
            }
            a.current(ptds_app::connect_contract::unix(clock)?)?;
        }
        Ok(())
    }
    pub fn deactivate_connect(
        &mut self,
        s: &Session,
        clock: &dyn ptds_app::ports::Clock,
    ) -> Result<()> {
        self.context(s)?;
        self.runtime_admission = None;
        self.invalidate_checks(s, &clock.utc())
    }
    pub fn activate_owner(
        &mut self,
        s: &Session,
        operation: &ptds_app::provider_admission::OwnerOperation,
        clock: &dyn ptds_app::ports::Clock,
    ) -> Result<()> {
        let ctx = self.context(s)?;
        operation.current(clock)?;
        if !self.scope.is_production()
            || crate::retirement::profile(&self.conn)? != *operation.profile()
        {
            return Err(Error::new("OWNER_OPERATION_NOT_ADMITTED"));
        }
        self.owner_operation = Some((operation.clone(), ctx));
        Ok(())
    }
    pub fn current_owner(
        &self,
        s: &Session,
        clock: &dyn ptds_app::ports::Clock,
    ) -> Result<Option<ptds_app::provider_admission::OwnerOperation>> {
        self.require_owner_access(s, clock)?;
        Ok(self
            .owner_operation
            .as_ref()
            .map(|(owner, _)| owner.clone()))
    }
    pub fn require_owner_access(
        &self,
        s: &Session,
        clock: &dyn ptds_app::ports::Clock,
    ) -> Result<()> {
        self.require_connect(s, clock)?;
        if crate::retirement::profile(&self.conn)?.is_production() && !self.scope.is_connect() {
            let (owner, ctx) = self
                .owner_operation
                .as_ref()
                .ok_or_else(|| Error::new("OWNER_OPERATION_REQUIRED"))?;
            if &self.context(s)? != ctx {
                return Err(Error::new("BINDING_MISMATCH"));
            }
            owner.current(clock)?;
        }
        Ok(())
    }
    pub fn require_owner(
        &self,
        s: &Session,
        mode: ptds_app::provider_admission::Operation,
        window: Option<&ptds_app::provider_api::Window>,
        clock: &dyn ptds_app::ports::Clock,
    ) -> Result<()> {
        self.require_connect(s, clock)?;
        let profile = crate::retirement::profile(&self.conn)?;
        if profile.is_connection_only() {
            return self.require_health7_operation(s,mode,window,clock);
        }
        profile.require_health_access()?;
        if !profile.is_production() || self.scope.is_connect() {
            // Current CONNECT runtime was checked above; CHECK/SAVE still require their own Actions.
            return Ok(());
        }
        let (op, ctx) = self
            .owner_operation
            .as_ref()
            .ok_or_else(|| Error::new("OWNER_OPERATION_NOT_ADMITTED"))?;
        op.current(clock)?;
        if ctx != &self.context(s)?
            || op.mode() != mode
            || window.is_some_and(|w| w != op.window())
            || op.profile() != &profile
        {
            return Err(Error::new("OWNER_OPERATION_NOT_ADMITTED"));
        }
        Ok(())
    }
    /// Gate the outbound health credential before a Vault read. Connection
    /// status, delivery and disconnection have their own audited purposes.
    pub fn require_health_credential(
        &self,
        session: &Session,
        clock: &dyn ptds_app::ports::Clock,
    ) -> Result<()> {
        self.require_owner_access(session, clock)?;
        crate::retirement::profile(&self.conn)?.require_health_access()
    }
    pub fn scope(&self) -> &HostStorageScope {
        &self.scope
    }
    pub fn session(&mut self, ids: &dyn ptds_app::ports::Ids) -> Result<Session> {
        self.session_for_channel(ids, false)
    }
    pub fn local_host_ui_session(&mut self, ids: &dyn ptds_app::ports::Ids) -> Result<Session> {
        self.session_for_channel(ids, true)
    }
    fn session_for_channel(
        &mut self,
        ids: &dyn ptds_app::ports::Ids,
        local_ui: bool,
    ) -> Result<Session> {
        if self.host_session.is_some() {
            return Err(Error::new("SESSION_ALREADY_ACTIVE"));
        }
        let branch = self
            .conn
            .query_row("SELECT branch_id FROM space", [], |r| r.get(0))
            .map_err(db)?;
        let session = Session::new_in_branch(
            self.space.clone(),
            self.principal.clone(),
            branch,
            self.epoch()?,
            ids,
        )?;
        let session = if local_ui {
            session.into_local_host_ui(ids)?
        } else {
            session
        };
        let mut session = session;
        session.bind_asset_profile(&crate::retirement::profile(&self.conn)?)?;
        let c = session.context()?;
        self.host_session = Some((c.session.clone(), c.generation.clone()));
        Ok(session)
    }
    fn context(&self, session: &Session) -> Result<Context> {
        self.verify_physical()?;
        crate::retirement::require_active(&self.conn)?;
        let c = session.context()?;
        if self.host_session.as_ref() != Some(&(c.session.clone(), c.generation.clone())) {
            return Err(Error::new("SESSION_GENERATION"));
        }
        check_context(&self.conn, session, &self.space, &self.principal)
    }
    pub fn identity(&self) -> (&str, &str) {
        (&self.space, &self.principal)
    }
    pub fn epoch(&self) -> Result<u64> {
        self.conn
            .query_row("SELECT policy_epoch FROM space", [], |r| r.get::<_, i64>(0))
            .map_err(db)
            .and_then(|n| u64::try_from(n).map_err(|_| Error::new("STORAGE_CORRUPT")))
    }
    pub fn runtime_identity(&self) -> Result<(String, String)> {
        self.conn
            .query_row("SELECT sqlite_version(),sqlite_source_id()", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map_err(db)
    }
    fn transact<T>(&mut self, f: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        self.transact_capacity(false, f)
    }
    fn transact_reserved<T>(&mut self, f: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        self.transact_capacity(true, f)
    }
    fn transact_capacity<T>(
        &mut self,
        reserved: bool,
        f: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        self.verify_physical()?;
        if self.poisoned {
            return Err(Error::new("UNKNOWN"));
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)?;
        let outcome = f(&tx).and_then(|value| {
            bump_history(&tx)?;
            if !reserved {
                // Four <=1MiB records (intent confirmation/job/audit and terminal
                // job replacement), each accounted at 2x, plus <=1MiB fixed
                // package header and <=1MiB margin incl. array delimiters.
                let used: i64 = tx
                    .query_row("SELECT raw_bytes+metadata_bound FROM space", [], |r| {
                        r.get(0)
                    })
                    .map_err(db)?;
                let medical_over = if medical_schema::enabled(&tx)? {
                    let bytes:i64=tx.query_row("SELECT page_count*page_size FROM pragma_page_count,pragma_page_size",[],|r|r.get(0)).map_err(db)?;
                    bytes > BUSINESS_PACKAGE_LIMIT
                } else {false};
                if used > BUSINESS_PACKAGE_LIMIT || medical_over {
                    return Err(Error::new("SPACE_CAPACITY_RESERVED_FOR_EXPORT"));
                }
            }
            Ok(value)
        });
        match outcome {
            Ok(v) => match tx.commit() {
                Ok(()) => Ok(v),
                Err(_) => {
                    self.poisoned = true;
                    Err(Error::new("UNKNOWN"))
                }
            },
            Err(e) => match tx.rollback() {
                Ok(()) => Err(e),
                Err(_) => {
                    self.poisoned = true;
                    Err(Error::new("UNKNOWN"))
                }
            },
        }
    }
    pub(crate) fn rejection(
        &mut self,
        session: &Session,
        operation: &str,
        scope: &str,
        reason: &str,
        utc: &str,
    ) -> Result<()> {
        // Rejections never consume the maintenance capacity or recursively audit an audit failure.
        if self.poisoned
            || reason == "AUDIT_UNAVAILABLE"
            || reason == "AUDIT_CAPACITY"
            || matches!(reason, "BUSY" | "STORAGE_FULL" | "STORAGE_IO" | "UNKNOWN")
        {
            return Ok(());
        }
        if business(&self.conn).is_err() {
            return Ok(());
        }
        let claimed = session.context().ok();
        let sid = claimed
            .map(|c| c.session.as_str())
            .filter(|id| opaque(id).is_ok())
            .unwrap_or("UNKNOWN_SESSION");
        let c = Context {
            space: self.space.clone(),
            branch: self
                .conn
                .query_row("SELECT branch_id FROM space", [], |r| r.get(0))
                .map_err(db)?,
            principal: self.principal.clone(),
            session: sid.into(),
            generation: "NO_CAPABILITY".into(),
            epoch: self.epoch()?.to_string(),
        };
        self.transact(|tx| {
            let denial = format!("DENIED_{operation}_{reason}");
            let seq = audit(tx, &c, &denial, scope, "BUSINESS", "LOCAL_CONTROL", utc)?;
            // Decision must be immutable from insertion; an intent is not a successful delivery.
            let _ = seq;
            Ok(())
        })
    }
    pub fn revoke(&mut self, session: &mut Session, utc: &str) -> Result<()> {
        let c = self.context(session)?;
        if let Some(live) = self.live_grant.as_mut() {
            live.blocked = true;
        }
        for live in self.device_grants.values_mut() { live.blocked=true; }
        let outcome = self.transact_reserved(|tx| {
            crate::provider_ingest::interrupt(tx)?;
            crate::batches::interrupt(tx)?;
            crate::grants::interrupt_historical(tx, "GRANT_CLOSE")?;
            audit(
                tx,
                &c,
                "SESSION_REVOKE",
                "SESSION",
                "MAINTENANCE",
                "LOCAL_CONTROL",
                utc,
            )?;
            tx.execute(
                "UPDATE space SET policy_epoch=policy_epoch+1,history_dirty=1",
                [],
            )
            .map_err(db)?;
            tx.execute("UPDATE job SET state='CANCELLED' WHERE state='PENDING'", [])
                .map_err(db)?;
            Ok(())
        });
        session.revoke();
        if outcome.is_err() {
            self.poisoned = true;
        }
        outcome?;
        self.host_session = None;
        Ok(())
    }
}
#[cfg(test)]
#[path = "../tests/storage_contract.rs"]
mod storage_contract;
