use crate::*;
use ptds_app::ports::Ids;
use std::{
    fs::{self, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    time::Duration,
};
pub(crate) fn io(_: std::io::Error) -> Error {
    Error::new("STORAGE_IO")
}
pub(crate) fn regular(path: &Path) -> Result<()> {
    let m = fs::symlink_metadata(path).map_err(io)?;
    if !m.is_file() || m.file_type().is_symlink() || m.nlink() != 1 {
        return Err(Error::new("PATH_NOT_ADMITTED"));
    }
    Ok(())
}
/// Call only after taking the host lease and verifying that no journal is outstanding.
pub(crate) fn open_closed_immutable(path:&Path)->Result<Connection>{
    let name=path.to_str().ok_or(Error::new("PATH_NOT_ADMITTED"))?;
    let encoded:String=name.bytes().map(|byte|format!("%{byte:02X}")).collect();
    Connection::open_with_flags(format!("file:{encoded}?immutable=1"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI).map_err(db)
}
pub(crate) fn lease(root: &Path, create: bool) -> Result<File> {
    let p = root.join("host.lock");
    if !create {
        regular(&p)?
    }
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(create)
        .mode(0o600)
        .open(&p)
        .map_err(io)?;
    f.try_lock().map_err(|_| Error::new("SPACE_BUSY"))?;
    Ok(f)
}
pub(crate) fn preflight(conn: &Connection) -> Result<()> {
    #[cfg(feature="file-engineering")]
    if crate::file_schema::enabled(conn)?{return Err(Error::new("FILE_PACKAGE_NOT_SUPPORTED"))}
    preflight_for_runtime(conn, None)
}
fn preflight_for_runtime(conn: &Connection, admission: Option<&ptds_app::connect_contract::RuntimeAdmission>) -> Result<()> {
    if storage_header(conn)? != SCHEMA {
        return Err(Error::new("UNSUPPORTED_SCHEMA"));
    }
    version_identity(conn)?;
    let profile=crate::retirement::profile(conn)?;
    if profile.whoop_standing() && !admission.is_some_and(|a| a.profile()==profile && a.release().app_policy.whoop_standing()) {
        return Err(Error::new("STANDING_PROFILE_REQUIRED"));
    }
    if profile.is_standing() && !admission.is_some_and(|a| !a.is_production() && a.profile()==profile) {
        return Err(Error::new("STANDING_PROFILE_REQUIRED"));
    }
    Ok(())
}
pub(crate) fn storage_header(conn: &Connection) -> Result<i64> {
    let app: i64 = conn
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(db)?;
    let app = crate::garmin_review::base_app(conn, app)?;
    let schema: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(db)?;
    #[cfg(feature="file-engineering")]
    if app==crate::file_schema::APP && schema==11{return crate::file_schema::underlying(conn)}
    if crate::medical_schema::enabled(conn)? {return Ok(SCHEMA);}
    if (app, schema) != (APPLICATION_ID, SCHEMA)
        && !(app == crate::provider_erasure::APPLICATION_ID && ptds_app::host_contract::is_health_schema(schema)) {
        return Err(Error::new("UNSUPPORTED_SCHEMA"));
    }
    Ok(schema)
}
pub(crate) fn configure(conn: &Connection) -> Result<()> {
    conn.busy_timeout(Duration::from_millis(250)).map_err(db)?;
    conn.execute_batch("PRAGMA foreign_keys=ON;PRAGMA journal_mode=WAL;PRAGMA synchronous=FULL;PRAGMA trusted_schema=OFF;").map_err(db)?;
    let fk: i64 = conn
        .pragma_query_value(None, "foreign_keys", |r| r.get(0))
        .map_err(db)?;
    let sync: i64 = conn
        .pragma_query_value(None, "synchronous", |r| r.get(0))
        .map_err(db)?;
    let wal: String = conn
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .map_err(db)?;
    if (fk, sync, wal.as_str()) != (1, 2, "wal") {
        return Err(Error::new("SQLITE_CONFIGURATION"));
    }
    if rusqlite::version_number() < 3_054_001 {
        return Err(Error::new("SQLITE_NOT_ADMITTED"));
    }
    Ok(())
}
pub(crate) fn integrity(conn: &Connection) -> Result<()> {
    verify_database(conn, None)
}
pub(super) fn verify_after_maintenance(conn: &Connection, proof: &crate::maintenance::VerifiedOriginals) -> Result<()> {
    verify_database(conn, Some(proof))
}
fn verify_originals(conn: &Connection) -> Result<()> {
    let mut q = conn
        .prepare("SELECT content_sha256,original FROM source WHERE availability='AVAILABLE'")
        .map_err(db)?;
    let rows = q
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
        })
        .map_err(db)?;
    for row in rows {
        let (hash, bytes) = row.map_err(db)?;
        if canonical::sha256(&bytes) != hash {
            return Err(Error::new("SOURCE_INTEGRITY_ERROR"));
        }
    }
    Ok(())
}
fn verify_database(conn: &Connection, verified: Option<&crate::maintenance::VerifiedOriginals>) -> Result<()> {
    version_identity(conn)?;
    crate::retirement::require_active(conn)?;
    crate::encryption::envelope(conn)?;
    let check: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .map_err(db)?;
    if check != "ok" {
        return Err(Error::new("STORAGE_CORRUPT"));
    }
    let foreign = conn
        .prepare("PRAGMA foreign_key_check")
        .map_err(db)?
        .exists([])
        .map_err(db)?;
    if foreign {
        return Err(Error::new("STORAGE_CORRUPT"));
    }
    if verified.is_none() { verify_originals(conn)?; }
    for def in ptds_app::definitions()? {
        let body: String = conn
            .query_row(
                "SELECT body FROM definition WHERE definition_id=?1 AND version=?2",
                params![def.id, def.version],
                |r| r.get(0),
            )
            .map_err(db)?;
        if decode(&body)? != canonical::value(&def)? {
            return Err(Error::new("DEFINITION_MISMATCH"));
        }
    }
    crate::retirement::verify_admission(conn)?;
    verify_connect(conn)?;
    crate::medical_schema::verify(conn)?;
    verify_budget(conn)?;
    verify_history(conn, verified)?;
    Ok(())
}
fn file_identity(path: &Path) -> Result<(u64, u64)> {
    let m = fs::symlink_metadata(path).map_err(io)?;
    Ok((m.dev(), m.ino()))
}
impl Store {
    pub(crate) fn verify_physical(&self) -> Result<()> {
        self.scope.directory(&self.root, false)?;
        let dbpath = self.root.join("space.sqlite3");
        regular(&dbpath)?;
        let lockpath = self.root.join("host.lock");
        regular(&lockpath)?;
        let held = self.lease.metadata().map_err(io)?;
        if file_identity(&dbpath)? != self.db_identity
            || file_identity(&lockpath)? != (held.dev(), held.ino())
        {
            return Err(Error::new("SPACE_IDENTITY_CHANGED"));
        }
        Ok(())
    }

    pub fn create(_scope: HostStorageScope, _root: &Path, _ids: &dyn Ids) -> Result<Self> {
        Err(Error::new("ENCRYPTION_KEY_REQUIRED"))
    }
    pub fn create_encrypted(
        _scope: HostStorageScope,
        _root: &Path,
        _ids: &dyn Ids,
        _key: &crate::encryption::DataKey,
    ) -> Result<Self> {
        Err(Error::new("SPACE_ADMISSION_REQUIRED"))
    }
    pub fn create_admitted(
        scope: HostStorageScope,
        root: &Path,
        _ids: &dyn Ids,
        key: &crate::encryption::DataKey,
        session: &Session,
        action: &mut ptds_app::access::Action,
        clock: &dyn ptds_app::ports::Clock,
    ) -> Result<Self> {
        Self::create_with_owner(scope, root, _ids, key, session, action, None, clock)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn create_with_owner(
        scope: HostStorageScope,
        root: &Path,
        _ids: &dyn Ids,
        key: &crate::encryption::DataKey,
        session: &Session,
        action: &mut ptds_app::access::Action,
        owner: Option<&ptds_app::provider_admission::OwnerOperation>,
        clock: &dyn ptds_app::ports::Clock,
    ) -> Result<Self> {
        if !scope.is_o3() || action.operation() != "CREATE_SPACE" {
            return Err(Error::new("SPACE_ADMISSION_REQUIRED"));
        }
        let profile: ptds_app::provider_admission::AssetProfile =
            serde_json::from_value(action.payload()["profile"].clone())
                .map_err(|_| Error::new("ASSET_PROFILE_NOT_ADMITTED"))?;
        action.verify_profile(&profile)?;
        scope.validate_profile_creation(&profile, clock)?;
        if profile.is_production() && !scope.is_connect() {
            let owner = owner.ok_or_else(|| Error::new("PRODUCTION_ADMISSION_REQUIRED"))?;
            owner.current(clock)?;
            if !scope.is_production() || owner.profile() != &profile {
                return Err(Error::new("PRODUCTION_ADMISSION_REQUIRED"));
            }
        } else if scope.is_production() != profile.is_production() {
            return Err(Error::new("PRODUCTION_ADMISSION_REQUIRED"));
        }
        if action.payload()["scope"]["target"]
            != root
                .to_str()
                .ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?
        {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        let c = session.context()?.clone();
        if c.epoch != "1" {
            return Err(Error::new("POLICY_EPOCH"));
        }
        for id in [&c.space, &c.principal, &c.branch] {
            opaque(id)?;
        }
        let admission = text(&canonical::value(&profile)?)?;
        let history = text(&action.history())?;
        action.consume(session, clock)?;
        scope.category(root, "spaces", true)?;
        fs::create_dir(root).map_err(|_| Error::new("CREATE_INCOMPLETE_OR_EXISTS"))?;
        fs::set_permissions(root, fs::Permissions::from_mode(0o700)).map_err(io)?;
        let marker = root.join("CREATE_INCOMPLETE");
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&marker)
            .map_err(io)?
            .sync_all()
            .map_err(io)?;
        let lease = lease(root, true)?;
        let dbpath = root.join("space.sqlite3");
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&dbpath)
            .map_err(io)?;
        let mut conn = Connection::open_with_flags(
            &dbpath,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(db)?;
        key.apply(&conn)?;
        configure(&conn)?;
        let space = c.space.clone();
        let principal = c.principal.clone();
        let tx = conn.transaction().map_err(db)?;
        tx.execute_batch(include_str!("schema_v8.sql"))
            .map_err(db)?;
        tx.execute(
            "INSERT INTO space VALUES(1,?1,?2,?5,?6,'UTC',0,1,0,0,0,0,0,0,?7,?3,NULL,?4)",
            params![
                space,
                principal,
                c.branch,
                admission,
                ptds_app::host_contract::STORAGE_CONTRACT,
                ptds_app::host_contract::STORAGE_POLICY,
                SCHEMA
            ],
        )
        .map_err(db)?;
        install_budget_triggers(&tx)?;
        if let Some(p) = &profile.connect {
            tx.execute(
                "INSERT INTO connect_app VALUES(?1,?2,?3)",
                params![
                    p.app.app_id,
                    p.app.version,
                    text(&canonical::value(&p.app)?)?
                ],
            )
            .map_err(db)?;
            tx.execute(
                "INSERT INTO connect_policy VALUES(?1,?2,?3)",
                params![
                    p.policy.policy_id,
                    p.policy.version,
                    text(&canonical::value(&p.policy)?)?
                ],
            )
            .map_err(db)?;
        }
        for def in ptds_app::definitions()? {
            tx.execute(
                "INSERT INTO definition VALUES(?1,?2,?3)",
                params![def.id, def.version, text(&canonical::value(&def)?)?],
            )
            .map_err(db)?;
        }
        for table in [
            "source",
            "observation",
            "definition",
            "confirmation",
            "receipt",
            "access_event",
            "calculation",
            "grant_history",
            "grant_control",
            "batch_receipt",
            "ingest_event",
            "provider_permission",
            "provider_page",
            "provider_version",
            "provider_receipt",
            "connect_app",
            "connect_policy",
            "connect_connection",
        ] {
            for event in ["UPDATE", "DELETE"] {
                tx.execute_batch(&format!("CREATE TRIGGER immutable_{table}_{event} BEFORE {event} ON {table} BEGIN SELECT RAISE(ABORT,'APPEND_ONLY'); END;")).map_err(db)?;
            }
        }
        let seq = audit(
            &tx,
            &c,
            "CREATE_SPACE",
            "COMPLETE_SPACE",
            "MAINTENANCE",
            "LOCAL_CONTROL",
            &clock.utc(),
        )?;
        tx.execute(
            "INSERT INTO confirmation VALUES(?1,?2,?3)",
            params![action.request(), history, clock.utc()],
        )
        .map_err(db)?;
        tx.execute("INSERT INTO job VALUES(?1,'ADMISSION','COMMITTED',?2,0,?3,?4)",params![action.request(),text(&canonical::value(&c)?)?,text(&serde_json::json!({"format":"CREATE_SPACE","profile":profile,"profile_digest":profile.digest()?}))?,seq]).map_err(db)?;
        bump_history(&tx)?;
        tx.commit().map_err(db)?;
        File::open(root).map_err(io)?.sync_all().map_err(io)?;
        fs::remove_file(&marker).map_err(io)?;
        File::open(root).map_err(io)?.sync_all().map_err(io)?;
        Ok(Self {
            conn,
            lease,
            root: root.to_path_buf(),
            scope,
            db_identity: file_identity(&dbpath)?,
            space,
            principal,
            poisoned: false,
            host_session: None,
            live_grant: None,
            device_grants: Default::default(),
            provider_live: None,
            owner_operation: None,
            runtime_admission: None,
            current_check: None,
            pending_whoop_check: None,
            uncertain_controls: Default::default(),
            health7_access: None,
        })
    }
    pub fn open(_scope: HostStorageScope, _root: &Path) -> Result<Self> {
        Err(Error::new("ENCRYPTION_KEY_REQUIRED"))
    }
    pub fn open_encrypted(
        scope: HostStorageScope,
        root: &Path,
        key: &crate::encryption::DataKey,
    ) -> Result<Self> {
        Self::open_local(scope, root, key, None)
    }
    pub fn open_connect_health(
        scope: HostStorageScope,
        root: &Path,
        key: &crate::encryption::DataKey,
        admission: &ptds_app::connect_contract::RuntimeAdmission,
    ) -> Result<Self> {
        Self::open_local(scope, root, key, Some(admission))
    }
    fn open_local(
        scope: HostStorageScope,
        root: &Path,
        key: &crate::encryption::DataKey,
        admission: Option<&ptds_app::connect_contract::RuntimeAdmission>,
    ) -> Result<Self> {
        if !scope.is_o3() {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        scope.category(root, "spaces", false)?;
        if root.join("CREATE_INCOMPLETE").try_exists().map_err(io)? {
            return Err(Error::new("CREATE_INCOMPLETE"));
        }
        let lease = lease(root, false)?;
        let dbpath = root.join("space.sqlite3");
        regular(&dbpath)?;
        for suffix in ["space.sqlite3-wal", "space.sqlite3-shm"] {
            let p = root.join(suffix);
            if p.try_exists().map_err(io)? {
                regular(&p)?
            }
        }
        // No writable connection or mutating PRAGMA until known schema is identified.
        {
            let read = Connection::open_with_flags(
                &dbpath,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                    | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )
            .map_err(db)?;
            key.apply(&read)?;
            let header = storage_header(&read)?;
            if header == SCHEMA {
                preflight_for_runtime(&read,admission)?;
            } else {
                let a = admission.ok_or_else(|| Error::new("UNSUPPORTED_SCHEMA"))?;
                if !scope.is_connect() || scope.is_production() != a.is_production() {
                    return Err(Error::new("RUNTIME_PROFILE_MISMATCH"));
                }
                // No interruption, WAL reconfiguration or release before verification.
                crate::provider_erasure::open_authority(&read, a)?;
                integrity(&read)?;
            }
            if crate::retirement::profile(&read)?.is_production() != scope.is_production() {
                return Err(Error::new("PROFILE_ENVIRONMENT_MISMATCH"));
            }
            read.close().map_err(|(_, e)| db(e))?;
        }
        let mut conn = Connection::open_with_flags(
            &dbpath,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(db)?;
        key.apply(&conn)?;
        if storage_header(&conn)? != SCHEMA {
            crate::provider_erasure::open_authority(&conn, admission.ok_or_else(||Error::new("UNSUPPORTED_SCHEMA"))?)?;
            conn.execute_batch("PRAGMA secure_delete=ON").map_err(db)?;
        }
        configure(&conn)?;
        integrity(&conn)?;
        let (space, principal) = conn
            .query_row("SELECT space_id,principal_id FROM space", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map_err(db)?;
        let tx = conn.transaction().map_err(db)?;
        crate::provider_ingest::interrupt(&tx)?;
        crate::batches::interrupt(&tx)?;
        crate::grants::interrupt_historical(&tx, "GRANT_RESTART")?;
        tx.execute(
            "UPDATE job SET state='INTERRUPTED' WHERE state='PENDING'",
            [],
        )
        .map_err(db)?;
        bump_history(&tx)?;
        tx.commit().map_err(db)?;
        Ok(Self {
            conn,
            lease,
            root: root.to_path_buf(),
            scope,
            db_identity: file_identity(&dbpath)?,
            space,
            principal,
            poisoned: false,
            host_session: None,
            live_grant: None,
            device_grants: Default::default(),
            provider_live: None,
            owner_operation: None,
            runtime_admission: None,
            current_check: None,
            pending_whoop_check: None,
            uncertain_controls: Default::default(),
            health7_access: None,
        })
    }
    pub fn close(mut self) -> Result<()> {
        self.health7_access.take();
        let Self {
            mut conn,
            lease,
            root: _,
            scope: _,
            db_identity: _,
            space: _,
            principal: _,
            poisoned,
            host_session: _,
            live_grant: _,
            device_grants: _,
            provider_live: _,
            owner_operation: _,
            runtime_admission: _,
            current_check: _,
            pending_whoop_check: _,
            uncertain_controls: _,
            health7_access: _,
        } = self;
        let job_result = (|| -> Result<()> {
            let tx = conn.transaction().map_err(db)?;
            crate::provider_ingest::interrupt(&tx)?;
            crate::batches::interrupt(&tx)?;
            crate::grants::interrupt_historical(&tx, "GRANT_CLOSE")?;
            tx.execute("UPDATE job SET state='CANCELLED' WHERE state='PENDING'", [])
                .map_err(db)?;
            bump_history(&tx)?;
            tx.commit().map_err(db)?;
            Ok(())
        })();
        let close = conn.close().map_err(|(_, e)| db(e));
        let unlock = lease.unlock().map_err(io);
        job_result?;
        close?;
        unlock?;
        if poisoned {
            return Err(Error::new("UNKNOWN"));
        }
        Ok(())
    }
}

/// Closed record sets and independently recomputed derived results for open/restore.
/// This proves internal consistency, not authenticity against a self-rewritten backup.
fn verify_history(conn: &Connection, verified: Option<&crate::maintenance::VerifiedOriginals>) -> Result<()> {
    use ptds_app::commands::{Receipt, StoredObservation};
    use std::collections::{BTreeMap, BTreeSet};
    let corrupt = || Error::new("HISTORY_CLOSURE_ERROR");
    let (space, principal): (String, String) = conn
        .query_row("SELECT space_id,principal_id FROM space", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(db)?;
    let mut events = BTreeMap::new();
    let mut event_query=conn.prepare("SELECT seq,operation,scope,cast(snapshot AS TEXT),session,actor,cast(epoch AS TEXT),class,decision FROM access_event").map_err(db)?;
    let mut cursor = event_query.query([]).map_err(db)?;
    while let Some(row) = cursor.next().map_err(db)? {
        let seq: i64 = row.get(0).map_err(db)?;
        let values = (1..9)
            .map(|i| row.get::<_, String>(i).map_err(db))
            .collect::<Result<Vec<_>>>()?;
        events.insert(seq, values);
    }
    let mut claimed = BTreeSet::new();
    let mut observations: BTreeMap<(String, String), StoredObservation> = BTreeMap::new();
    let mut q=conn.prepare("SELECT observation_id,revision,source_id,status,previous_revision,recorded_at,row_json FROM observation ORDER BY observation_id,revision").map_err(db)?;
    let mut rows = q.query([]).map_err(db)?;
    while let Some(row) = rows.next().map_err(db)? {
        let id: String = row.get(0).map_err(db)?;
        let revision: i64 = row.get(1).map_err(db)?;
        let previous: Option<i64> = row.get(4).map_err(db)?;
        if revision < 1
            || previous
                != if revision == 1 {
                    None
                } else {
                    Some(revision - 1)
                }
        {
            return Err(corrupt());
        }
        let body: String = row.get(6).map_err(db)?;
        let item = StoredObservation {
            observation_id: id.clone(),
            revision: revision.to_string(),
            source_id: row.get(2).map_err(db)?,
            status: row.get(3).map_err(db)?,
            previous_revision: previous.map(|v| v.to_string()),
            recorded_at: row.get(5).map_err(db)?,
            row: serde_json::from_value(decode(&body)?).map_err(|_| corrupt())?,
        };
        item.row.validate_for_profile(
            &ptds_app::definitions()?,
            &crate::retirement::profile(conn)?,
        )?;
        if let Some(prev) = previous {
            let old = observations
                .get(&(id.clone(), prev.to_string()))
                .ok_or_else(corrupt)?;
            if old.status != "ACTIVE"
                || old.row.nature != item.row.nature
                || (item.status == "RETRACTED" && item.row != old.row)
            {
                return Err(corrupt());
            }
        }
        observations.insert((id, revision.to_string()), item);
    }
    let mut confirmations = BTreeMap::new();
    let mut q = conn
        .prepare("SELECT request_id,body FROM confirmation")
        .map_err(db)?;
    for row in q
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(db)?
    {
        let (id, body) = row.map_err(db)?;
        let value = decode(&body)?;
        if value["request"] != id {
            return Err(corrupt());
        }
        confirmations.insert(id, value);
    }
    let mut commits = BTreeMap::new();
    let mut used = BTreeSet::new();
    let mut sources = BTreeSet::new();
    let mut revisions = BTreeSet::new();
    let mut q = conn
        .prepare("SELECT request_id,body,digest FROM receipt")
        .map_err(db)?;
    for row in q
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(db)?
    {
        let (id, body, digest) = row.map_err(db)?;
        let receipt: Receipt = serde_json::from_value(decode(&body)?).map_err(|_| corrupt())?;
        let c = confirmations.get(&id).ok_or_else(corrupt)?;
        used.insert(id.clone());
        if matches!(c["operation"].as_str(),Some(crate::garmin_personal::SAVE|crate::eight_sleep::SAVE)) {
            let verify=if c["operation"]==crate::eight_sleep::SAVE{crate::eight_sleep::verify_save}else{crate::garmin_personal::verify_save};
            let (seq,version)=verify(conn,&receipt,c,&id,&digest,&space,&principal)?;
            if !claimed.insert(seq) || !revisions.insert(version) || !sources.insert(receipt.source_id.clone()){return Err(corrupt());}
            for r in &receipt.observations {
                let key=(r.observation_id.clone(),r.revision.clone());
                if !observations.contains_key(&key) || commits.insert(key,version).is_some(){return Err(corrupt());}
            }
            continue;
        }
        if c["operation"].as_str().is_some_and(|op|ptds_app::report::is_action(op)||ptds_app::medical_adoption::is_action(op)) {
            if receipt.request_id!=id {return Err(corrupt());}
            crate::catalog::reports::verify(conn,&receipt,c,&digest,&space,&principal,&mut claimed,&mut revisions,&mut sources)?;
            continue;
        }
        if matches!(c["operation"].as_str(), Some("GARMIN_ACCEPT" | "GARMIN_KEEP")) {
            let (seq, version) = crate::garmin_review::verify_decision(conn,&receipt,c,&id,&digest,&space,&principal)?;
            if !claimed.insert(seq) {return Err(corrupt());}
            if c["operation"]=="GARMIN_ACCEPT" {
                let r=&receipt.observations[0];
                let key=(r.observation_id.clone(),r.revision.clone());
                if !revisions.insert(version) || !sources.insert(receipt.source_id.clone())
                    || !observations.contains_key(&key) || commits.insert(key,version).is_some() {return Err(corrupt());}
            }
            continue;
        }
        if c["operation"].as_str().is_some_and(ptds_app::manual::is_action) {
            if receipt.request_id != id { return Err(corrupt()); }
            crate::catalog::manual::verify(conn, &receipt, c, &digest, &space, &principal, &mut claimed, &mut revisions)?;
            continue;
        }
        if receipt.space != space
            || receipt.principal != principal
            || receipt.request_id != id
            || receipt.command_digest != digest
            || receipt.status != "COMMITTED"
            || receipt.observations.is_empty()
        {
            return Err(corrupt());
        }
        let version = receipt
            .data_revision
            .parse::<i64>()
            .map_err(|_| corrupt())?;
        if !revisions.insert(version) {
            return Err(corrupt());
        }
        for r in &receipt.observations {
            let key = (r.observation_id.clone(), r.revision.clone());
            let obs = observations.get(&key).ok_or_else(corrupt)?;
            if obs.source_id != receipt.source_id || commits.insert(key, version).is_some() {
                return Err(corrupt());
            }
        }
        let op = c["operation"].as_str().ok_or_else(corrupt)?;
        let (actor, session, epoch) = if op == "SAVE" {
            (&c["principal"], &c["session"], &c["policy_epoch"])
        } else {
            (
                &c["context"]["principal"],
                &c["context"]["session"],
                &c["context"]["epoch"],
            )
        };
        let audit_scope = if op == "SAVE" {
            receipt.source_id.as_str()
        } else {
            c["payload"]["observation_id"]
                .as_str()
                .ok_or_else(corrupt)?
        };
        let matches = events
            .iter()
            .filter(|(_, e)| {
                e[0] == op
                    && e[1] == audit_scope
                    && e[2] == receipt.data_revision
                    && e[3] == *session
                    && e[4] == *actor
                    && e[5] == *epoch
                    && e[6] == "BUSINESS"
                    && e[7] == "RELEASE_INTENT"
            })
            .map(|(seq, _)| *seq)
            .collect::<Vec<_>>();
        if matches.len() != 1
            || matches[0].to_string() != receipt.audit_seq
            || !claimed.insert(matches[0])
        {
            return Err(corrupt());
        }
        if c["operation"] == "SAVE" {
            let mut candidate: ptds_app::ingest::Candidate =
                serde_json::from_value(c["candidate"].clone()).map_err(|_| corrupt())?;
            let expected_digest = canonical::digest(
                "command/1",
                &serde_json::json!({"request":id,"source":receipt.source_id,"preview":c["preview_digest"],"operation":"SAVE","space":space,"principal":principal}),
            )?;
            if expected_digest != receipt.command_digest {
                return Err(corrupt());
            }
            if verified.is_none() {
                candidate.bytes = conn
                    .query_row(
                        "SELECT original FROM source WHERE source_id=?1",
                        [&receipt.source_id],
                        |r| r.get(0),
                    )
                    .map_err(db)?;
                candidate.validate()?;
            }
            if candidate.origin_kind==ptds_app::official_oura::ORIGIN {
                let profile=crate::retirement::profile(conn)?;
                let fixture = crate::commit::synthetic_pair_profile(&profile)
                    && c["origin"]=="ENGINEERING"
                    && c["synthetic_sleep_selection"]["format"]=="SYNTHETIC_SLEEP_CSV/1";
                if !(profile.is_connection_only() || fixture)
                    || candidate.rows.iter().any(|r|r.nature!=profile.nature)
                    || c["release_channel"]!="LOCAL_HOST_UI"
                    || (profile.is_production() && c["origin"]!="INTERACTIVE_UNVERIFIED")
                {return Err(corrupt());}
            }
            let selected = c["selected"].as_array().ok_or_else(corrupt)?;
            let excluded = c["excluded"].as_array().ok_or_else(corrupt)?;
            let mut union = BTreeSet::new();
            for n in selected.iter().chain(excluded) {
                let n = n
                    .as_str()
                    .and_then(|x| x.parse::<usize>().ok())
                    .ok_or_else(corrupt)?;
                if n == 0 || n > candidate.rows.len() || !union.insert(n) {
                    return Err(corrupt());
                }
            }
            if union.len() != candidate.rows.len() || selected.len() != receipt.observations.len() {
                return Err(corrupt());
            }
            for (r, n) in receipt.observations.iter().zip(selected) {
                let n = n
                    .as_str()
                    .and_then(|x| x.parse::<usize>().ok())
                    .ok_or_else(corrupt)?;
                let obs = &observations[&(r.observation_id.clone(), r.revision.clone())];
                if obs.revision != "1" || obs.row != candidate.rows[n - 1] {
                    return Err(corrupt());
                }
            }
        } else if c["operation"] != "CORRECT" && c["operation"] != "RETRACT" {
            return Err(corrupt());
        }
        if c["operation"] != "RETRACT" && !sources.insert(receipt.source_id.clone()) {
            return Err(corrupt());
        }
    }
    for batch in crate::batches::verify(conn, &mut claimed)?
        .into_iter()
        .map(|x| crate::provider_ingest::Verified {
            revision: x.revision,
            facts: x.facts,
            sources: x.sources,
        })
        .chain(crate::provider_ingest::verify(
            conn,
            &mut used,
            &mut claimed,
        )?)
    {
        if !revisions.insert(batch.revision) {
            return Err(corrupt());
        }
        for key in batch.facts {
            if !observations.contains_key(&key) || commits.insert(key, batch.revision).is_some() {
                return Err(corrupt());
            }
        }
        for source in batch.sources {
            if !sources.insert(source) {
                return Err(corrupt());
            }
        }
    }
    #[cfg(feature="file-engineering")]
    crate::file_schema::verify_history(conn,&mut used,&mut claimed)?;
    crate::local_whoop::verify_history(conn, &mut used, &mut claimed)?;
    crate::provider_erasure::verify(conn, &mut used, &mut claimed, &mut revisions)?;
    if commits.len() != observations.len() || revisions.iter().copied().ne(1..=revision(conn)?) {
        return Err(corrupt());
    }
    let mut q = conn.prepare("SELECT source_id FROM source").map_err(db)?;
    let actual_sources = q
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(db)?
        .map(|r| r.map_err(db))
        .collect::<Result<BTreeSet<_>>>()?;
    if sources != actual_sources {
        return Err(corrupt());
    }
    let max: i64 = conn
        .query_row("SELECT coalesce(max(seq),0) FROM access_event", [], |r| {
            r.get(0)
        })
        .map_err(db)?;
    let count: i64 = conn
        .query_row("SELECT count(*) FROM access_event", [], |r| r.get(0))
        .map_err(db)?;
    if max != count {
        return Err(corrupt());
    }
    let mut q = conn
        .prepare("SELECT job_id,kind,state,context,snapshot,payload,audit_seq FROM job")
        .map_err(db)?;
    let mut rows = q.query([]).map_err(db)?;
    while let Some(row) = rows.next().map_err(db)? {
        let id: String = row.get(0).map_err(db)?;
        let kind: String = row.get(1).map_err(db)?;
        let state: String = row.get(2).map_err(db)?;
        let context: String = row.get(3).map_err(db)?;
        let version: i64 = row.get(4).map_err(db)?;
        let payload: String = row.get(5).map_err(db)?;
        let seq: i64 = row.get(6).map_err(db)?;
        if seq < 1 || seq > max {
            return Err(corrupt());
        }
        if kind.starts_with("PROVIDER_") {
            continue;
        } // fully checked by provider closure above
        let ctx = decode(&context)?;
        let op = if kind == "COMPUTE" {
            "COMPUTE".to_owned()
        } else {
            decode(&payload)?["format"]
                .as_str()
                .ok_or_else(corrupt)?
                .to_owned()
        };
        let e = events.get(&seq).ok_or_else(corrupt)?;
        if e[0] != op
            || e[1]
                != if kind == "COMPUTE" {
                    "ALL_CURRENT"
                } else {
                    "COMPLETE_SPACE"
                }
            || e[2] != version.to_string()
            || e[3] != ctx["session"]
            || e[4] != ctx["principal"]
            || e[5] != ctx["epoch"]
            || e[6]
                != if kind == "COMPUTE" {
                    "BUSINESS"
                } else {
                    "MAINTENANCE"
                }
            || e[7] != "RELEASE_INTENT"
            || !claimed.insert(seq)
        {
            return Err(corrupt());
        }
        if kind == "MAINTENANCE" || kind == "ADMISSION" || kind == "RETIREMENT" {
            let c = confirmations.get(&id).ok_or_else(corrupt)?;
            if c["context"] != decode(&context)? || c["operation"] != decode(&payload)?["format"] {
                return Err(corrupt());
            }
            used.insert(id);
            continue;
        }
        if kind=="COMPUTE" && decode(&payload)?["schema"]=="P0-RUN/1" {
            if !crate::medical_schema::enabled(conn)? {return Err(corrupt());}
            crate::medical_runs::verify_job(conn,&id,&state,&decode(&payload)?,&ctx,version)?;
            continue;
        }
        let bodies = conn
            .prepare("SELECT body FROM calculation WHERE run_id=?1")
            .map_err(db)?
            .query_map([&id], |r| r.get::<_, String>(0))
            .map_err(db)?
            .map(|r| r.map_err(db))
            .collect::<Result<Vec<_>>>()?;
        if bodies.is_empty() {
            if state == "PUBLISHED" || state == "STALE" {
                return Err(corrupt());
            }
            continue;
        }
        if bodies.len() != 1 || !["PUBLISHED", "STALE", "CANCELLED"].contains(&state.as_str()) {
            return Err(corrupt());
        }
        let run: ptds_app::compute::Run =
            serde_json::from_value(decode(&bodies[0])?).map_err(|_| corrupt())?;
        let mut latest: BTreeMap<String, StoredObservation> = BTreeMap::new();
        for (key, obs) in &observations {
            if commits[key] <= version
                && latest.get(&obs.observation_id).is_none_or(|old| {
                    old.revision.parse::<u64>().unwrap_or(0)
                        < obs.revision.parse::<u64>().unwrap_or(0)
                })
            {
                latest.insert(obs.observation_id.clone(), obs.clone());
            }
        }
        let snapshot = ptds_app::compute::Snapshot {
            job_id: id.clone(),
            context: serde_json::from_value(decode(&context)?).map_err(|_| corrupt())?,
            data_revision: version.to_string(),
            definitions_digest: canonical::digest(
                "definition/1",
                &canonical::value(&ptds_app::definitions()?)?,
            )?,
            observations: latest.into_values().collect(),
            explicit_ref: run.explicit_ref.clone(),
        };
        let mut expected = ptds_app::compute::calculate(&snapshot, &|| false)?;
        expected.status = state;
        if expected != run || decode(&payload)?["input_digest"] != run.input_digest {
            return Err(corrupt());
        }
    }
    crate::garmin_review::verify_proposals(conn,&mut claimed)?;
    crate::eight_sleep::verify_control_history(conn,&space,&principal,&mut used,&mut claimed)?;
    crate::garmin_personal::verify_control_history(conn,&space,&principal,&mut used,&mut claimed)?;
    crate::grants::verify(conn, &mut used, &mut claimed)?;
    if used.len() != confirmations.len() {
        return Err(corrupt());
    }
    let producer_events = events
        .iter()
        .filter(|(_, e)| {
            [
                "CREATE_SPACE",
                "RETIRE_ASSETS",
                "PROVIDER_CHECK",
                "HEALTH7_CHECK_RESULT",
                "HEALTH7_UPGRADE",
                "WHOOP_LOCAL_UPGRADE",
                "FILE_SCHEMA_UPGRADE",
                "HEALTH7_ERASE_INTENT",
                "HEALTH7_ERASE_LINK",
                "HEALTH7_ERASE_APPLIED",
                "HEALTH7_ERASE_DONE",
                "PROVIDER_CONTROL",
                "PROVIDER_PERMISSION",
                "PROVIDER_INTENT",
                "PROVIDER_COMMIT",
                "PROVIDER_TERMINAL",
                "PROVIDER_TOKEN_INTENT",
                "CONNECT_END_ATTEMPT",
                "SAVE",
                "CORRECT",
                "RETRACT",
                "COMPUTE",
                "EXPORT_JSON",
                "EXPORT_CSV",
                "BACKUP",
                "RESTORE",
                "MANUAL_SAVE",
                "MANUAL_CORRECT",
                "MANUAL_RETRACT",
                "P0_IMPORT_AND_ADOPT",
                "P0_ADOPT_REPORT",
                "IMPORT_REPORT",
                "AMEND_REPORT",
                "GARMIN_PROPOSE",
                "EIGHT_SLEEP_CONTROL",
                "EIGHT_SLEEP_SAVE",
                "GARMIN_PERSONAL_CONTROL",
                "GARMIN_PERSONAL_SAVE",
                "GARMIN_ACCEPT",
                "GARMIN_KEEP",
                "INGEST_INTENT",
                "INGEST_COMMIT",
                "INGEST_TERMINAL",
                "GRANT_START",
                "GRANT_PAUSE",
                "GRANT_RESUME",
                "GRANT_REVOKE",
                "GRANT_DISCONNECT",
                "GRANT_EXPIRE",
                "GRANT_RESTART",
                "GRANT_CLOSE",
                "GRANT_RESTORE",
            ]
            .contains(&e[0].as_str())
                && e[7] == "RELEASE_INTENT"
        })
        .map(|(seq, _)| *seq)
        .collect::<BTreeSet<_>>();
    if producer_events != claimed {
        return Err(corrupt());
    }
    Ok(())
}

/// Bound the public package, including nested entity keys and original-file entries.
/// Canonical JSON bodies are already escaped; outer string controls add at most
/// four bytes for each of JSON's five short control escapes.
fn budget_shapes() -> Vec<(&'static str, String, Vec<&'static str>)> {
    vec![
        ("source","json_object('source_id',X.source_id,'original_id',X.source_id,'source_kind',X.source_kind,'content_sha256',X.content_sha256,'byte_length',cast(X.byte_length AS TEXT),'availability',X.availability,'unavailable_reason',CASE WHEN X.availability='AVAILABLE' THEN NULL ELSE 'ORIGINAL_UNAVAILABLE' END,'locations',json_extract(X.locations,'$.coordinates'),'locator_ids',json_extract(X.locations,'$.ids'),'bom',json(CASE WHEN X.bom THEN 'true' ELSE 'false' END),'replaces_source',X.replaces_source,'recorded_at',X.recorded_at)".into(),vec!["source_id","source_kind","content_sha256","availability","replaces_source","recorded_at"]),
        ("observation","json_object('observation_id',X.observation_id,'revision',cast(X.revision AS TEXT),'source_id',X.source_id,'status',X.status,'previous_revision',CASE WHEN X.previous_revision IS NULL THEN NULL ELSE cast(X.previous_revision AS TEXT) END,'recorded_at',X.recorded_at,'row',json(X.row_json))".into(),vec!["observation_id","source_id","status","recorded_at"]),
        ("connect_app","X.body".into(),vec![]),("connect_policy","X.body".into(),vec![]),("connect_connection","X.body".into(),vec![]),
        ("provider_permission","X.body".into(),vec![]),("provider_page","X.body".into(),vec![]),("provider_version","X.body".into(),vec![]),("provider_receipt","X.body".into(),vec![]),
        ("grant_history","X.body".into(),vec![]),("grant_control","X.body".into(),vec![]),("batch_intent","X.body".into(),vec![]),("batch_receipt","X.body".into(),vec![]),("ingest_event","X.body".into(),vec![]),
        ("definition","X.body".into(),vec![]),("confirmation","X.body".into(),vec![]),("receipt","X.body".into(),vec![]),("calculation","X.body".into(),vec![]),
        ("job","json_object('job_id',X.job_id,'kind',X.kind,'state',X.state,'snapshot',cast(X.snapshot AS TEXT),'context',json(X.context),'payload',json(X.payload),'audit_seq',cast(X.audit_seq AS TEXT))".into(),vec!["job_id","kind","state"]),
        ("access_event","json_object('seq',cast(X.seq AS TEXT),'class',X.class,'actor',X.actor,'session',X.session,'operation',X.operation,'scope',X.scope,'channel',X.channel,'epoch',cast(X.epoch AS TEXT),'snapshot',cast(X.snapshot AS TEXT),'history_snapshot',cast(X.history_snapshot AS TEXT),'branch_snapshot',X.branch_snapshot,'decision',X.decision,'recorded_at',X.recorded_at)".into(),vec!["class","actor","session","operation","scope","channel","branch_snapshot","decision","recorded_at"]),
    ]
}
fn row_budget(table: &str, shape: &str, strings: &[&str], alias: &str) -> String {
    let mut size = format!("length(CAST(({shape}) AS BLOB))");
    for field in strings {
        for code in [8, 9, 10, 12, 13] {
            size.push_str(&format!("+4*(length(coalesce(X.{field},''))-length(replace(coalesce(X.{field},''),char({code}),'')))"));
        }
    }
    // A second copy bounds all ID lists/keys derived from the row (including
    // originals/locators/extraction/edit keys). Source file manifest entries
    // contain source ID, hash and size, each already present in its metadata.
    let multiplier = if table == "source" { 3 } else { 2 };
    format!("({multiplier}*({size})+4)").replace("X.", &format!("{alias}."))
}
fn install_budget_triggers(conn: &Connection) -> Result<()> {
    for (table, shape, strings) in budget_shapes() {
        let new = row_budget(table, &shape, &strings, "new");
        let old = row_budget(table, &shape, &strings, "old");
        for (event, delta) in [
            ("INSERT", new.clone()),
            ("DELETE", format!("-({old})")),
            ("UPDATE", format!("({new})-({old})")),
        ] {
            conn.execute_batch(&format!("CREATE TRIGGER budget_{table}_{event} AFTER {event} ON {table} BEGIN UPDATE space SET metadata_bound=metadata_bound+({delta}); END;")).map_err(db)?;
        }
    }
    Ok(())
}
fn verify_budget(conn: &Connection) -> Result<()> {
    let mut total = crate::garmin_review::metadata(conn)?;
    for (table, shape, strings) in budget_shapes() {
        let expr = row_budget(table, &shape, &strings, "item");
        let size: i64 = conn
            .query_row(
                &format!("SELECT coalesce(sum({expr}),0) FROM {table} item"),
                [],
                |r| r.get(0),
            )
            .map_err(db)?;
        total = total
            .checked_add(size)
            .ok_or_else(|| Error::new("OVERFLOW"))?;
    }
    let (stored, raw, count): (i64, i64, i64) = conn
        .query_row(
            "SELECT metadata_bound,raw_bytes,version_count FROM space",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(db)?;
    let actual_raw: i64 = conn
        .query_row("SELECT coalesce(sum(byte_length),0) FROM source", [], |r| {
            r.get(0)
        })
        .map_err(db)?;
    let actual_count: i64 = conn
        .query_row("SELECT count(*) FROM observation", [], |r| r.get(0))
        .map_err(db)?;
    if total != stored || raw != actual_raw || count != actual_count {
        return Err(Error::new("SPACE_ACCOUNTING_MISMATCH"));
    }
    Ok(())
}

/// Record-set closure, independent of any current release/installation capability.
fn verify_connect(conn: &Connection) -> Result<()> {
    let p = crate::retirement::profile(conn)?;
    let count = |table: &str| -> Result<i64> {
        conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .map_err(db)
    };
    let Some(p) = p.connect else {
        if count("connect_app")? + count("connect_policy")? + count("connect_connection")? != 0 {
            return Err(Error::new("CONNECT_INTEGRITY"));
        }
        return Ok(());
    };
    p.validate()?;
    let dual = ptds_app::host_contract::is_dual_schema(storage_header(conn)?);
    let authorities = if dual { 2 } else { 1 };
    if count("connect_app")? != authorities
        || count("connect_policy")? != authorities
        || count("connect_connection")?
            != conn
                .query_row(
                    "SELECT count(*) FROM job WHERE kind='PROVIDER_TOKEN'",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .map_err(db)?
    {
        return Err(Error::new("CONNECT_INTEGRITY"));
    }
    for (table, key, id, version, expected) in [
        (
            "connect_app",
            "app_id",
            &p.app.app_id,
            &p.app.version,
            canonical::value(&p.app)?,
        ),
        (
            "connect_policy",
            "policy_id",
            &p.policy.policy_id,
            &p.policy.version,
            canonical::value(&p.policy)?,
        ),
    ] {
        let raw: String = conn
            .query_row(
                &format!("SELECT body FROM {table} WHERE {key}=?1 AND version=?2"),
                params![id, version],
                |r| r.get(0),
            )
            .map_err(db)?;
        if decode(&raw)? != expected {
            return Err(Error::new("CONNECT_INTEGRITY"));
        }
    }
    let mut q=conn.prepare("SELECT c.body,c.token_request,c.connection_id,c.generation,c.provider,c.app_id,c.app_version,c.policy_id,c.policy_version,c.installation,j.kind,j.payload FROM connect_connection c JOIN job j ON j.job_id=c.token_request ORDER BY c.connection_id,cast(c.generation AS INTEGER)").map_err(db)?;
    let mut rows = q.query([]).map_err(db)?;
    let mut generations = std::collections::BTreeMap::<String, (u64, String, String)>::new();
    while let Some(r) = rows.next().map_err(db)? {
        let raw: String = r.get(0).map_err(db)?;
        let b: ptds_app::connect_contract::Connection =
            serde_json::from_str(&raw).map_err(|_| Error::new("CONNECT_INTEGRITY"))?;
        let columns = [
            &b.token_request,
            &b.connection_id,
            &b.generation,
            &b.provider,
            &b.app_id,
            &b.app_version,
            &b.policy_id,
            &b.policy_version,
            &b.installation,
        ];
        for (i, value) in columns.iter().enumerate() {
            if &r.get::<_, String>(i + 1).map_err(db)? != *value {
                return Err(Error::new("CONNECT_INTEGRITY"));
            }
        }
        let payload = decode(&r.get::<_, String>(11).map_err(db)?)?;
        let g = ptds_app::grants::uint(&b.generation)?;
        let old = generations.entry(b.connection_id.clone()).or_insert((
            0,
            b.provider.clone(),
            b.installation.clone(),
        ));
        let ids = if dual && b.provider == "WHOOP" {
            use ptds_app::connect_contract::whoop_local::{LOCAL_APP, LOCAL_POLICY, LOCAL_VERSION};
            (LOCAL_APP, LOCAL_VERSION, LOCAL_POLICY, LOCAL_VERSION)
        } else {
            (p.app.app_id.as_str(), p.app.version.as_str(), p.policy.policy_id.as_str(), p.policy.version.as_str())
        };
        if g != old.0 + 1
            || b.provider != old.1
            || b.installation != old.2
            || !["OURA", "WHOOP"].contains(&b.provider.as_str())
            || b.app_id != ids.0
            || b.app_version != ids.1
            || b.policy_id != ids.2
            || b.policy_version != ids.3
            || r.get::<_, String>(10).map_err(db)? != "PROVIDER_TOKEN"
            || payload["connection_id"] != b.connection_id
            || payload["connection_generation"] != b.generation
            || (if g == 1 {
                payload["operation"] != "EXCHANGE"
            } else {
                payload["operation"] != "REFRESH"
                    && !(b.provider == "WHOOP" && payload["operation"] == "REAUTHORIZE")
            })
        {
            return Err(Error::new("CONNECT_INTEGRITY"));
        }
        opaque(&b.installation)?;
        old.0 = g;
    }
    let missing:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM job j WHERE j.kind IN ('PROVIDER_CHECK','PROVIDER_SYNC') AND NOT EXISTS(SELECT 1 FROM connect_connection c JOIN job t ON t.job_id=c.token_request WHERE c.connection_id=json_extract(j.payload,'$.plan.connection_id') AND c.generation=json_extract(j.payload,'$.plan.connection_generation') AND t.state='PUBLISHED'))",[],|r|r.get(0)).map_err(db)?;
    if missing {
        return Err(Error::new("CONNECT_INTEGRITY"));
    }
    Ok(())
}

/// Verify the current space authority, never relabel a historical database.
pub(crate) fn version_identity(conn: &Connection) -> Result<(i64, String, String)> {
    let header = storage_header(conn)?;
    let (schema, contract, policy): (i64, String, String) = conn
        .query_row(
            "SELECT schema_marker,contract,policy FROM space WHERE singleton=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(db)?;
    let profile = crate::retirement::profile(conn)?;
    let required_contract = if header == SCHEMA { ptds_app::host_contract::STORAGE_CONTRACT }
        else if header == ptds_app::host_contract::WHOOP_FIRST_SCHEMA { ptds_app::host_contract::WHOOP_FIRST_CONTRACT }
        else if header == ptds_app::host_contract::DUAL_STORAGE_SCHEMA { ptds_app::host_contract::DUAL_STORAGE_CONTRACT }
        else { ptds_app::host_contract::HEALTH_STORAGE_CONTRACT };
    let health_objects:i64=conn.query_row("SELECT count(*) FROM sqlite_schema WHERE name GLOB 'health9_*'",[],|r|r.get(0)).map_err(db)?;
    let companion: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name GLOB 'whoop10_*')", [], |r| r.get(0)).map_err(db)?;
    #[cfg(feature="file-engineering")]
    let version_matches=if crate::file_schema::enabled(conn)?{schema==11 && contract=="0.12.0"}else{schema==header && contract==required_contract};
    #[cfg(not(feature="file-engineering"))]
    let version_matches=schema==header && contract==required_contract;
    if companion != ptds_app::host_contract::is_dual_schema(header) || !version_matches || (header == SCHEMA) != (health_objects == 0)
        || policy != ptds_app::host_contract::STORAGE_POLICY
        || profile.format != ptds_app::host_contract::ASSET_PROFILE
    {
        return Err(Error::new("SPACE_IDENTITY_MISMATCH"));
    }
    Ok((schema, contract, policy))
}
