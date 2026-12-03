use crate::recovery::{configure, integrity, io, preflight, regular};
use crate::*;
use ptds_app::{access::Action, ports::Clock};
use std::{
    fs::{self, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};
fn copy(source: &Connection, target: &mut Connection, cancel: &dyn Fn() -> bool) -> Result<()> {
    let backup = rusqlite::backup::Backup::new(source, target).map_err(db)?;
    loop {
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        match backup.step(256).map_err(db)? {
            rusqlite::backup::StepResult::Done => break,
            rusqlite::backup::StepResult::More => {}
            _ => return Err(Error::new("BUSY")),
        }
    }
    Ok(())
}
impl Store {
    pub fn backup(
        &self,
        _m: &Maintenance,
        _directory: &Path,
        _cancel: &dyn Fn() -> bool,
    ) -> Result<serde_json::Value> {
        Err(Error::new("ENCRYPTION_KEY_REQUIRED"))
    }
    pub fn backup_encrypted(
        &self,
        m: &Maintenance,
        directory: &Path,
        cancel: &dyn Fn() -> bool,
        key: &crate::encryption::DataKey,
    ) -> Result<serde_json::Value> {
        self.check_maintenance(m)?;
        if m.format != "BACKUP" {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        self.scope.directory(directory, false)?;
        if directory.parent() != Some(self.scope.root().join("backups").as_path())
            || directory.file_name().and_then(|s| s.to_str()) != Some(&format!(".partial-{}", m.id))
        {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        let path = directory.join("space.sqlite3");
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(io)?;
        let mut target =
            Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
                .map_err(db)?;
        key.apply(&target)?;
        copy(&self.conn, &mut target, cancel)?;
        integrity(&target)?;
        let identity = backup_identity(&target)?;
        let expected_data = m.snapshot.to_string();
        let expected_history = m.history.to_string();
        if identity["space_id"] != self.space
            || identity["principal_id"] != self.principal
            || identity["data_revision"].as_str() != Some(expected_data.as_str())
            || identity["history_revision"].as_str() != Some(expected_history.as_str())
            || identity["branch_id"] != m.branch
        {
            return Err(Error::new("BACKUP_IDENTITY_MISMATCH"));
        }
        self.check_maintenance(m)?;
        target.close().map_err(|(_, e)| db(e))?;
        let mut file = File::open(&path).map_err(io)?;
        file.sync_all().map_err(io)?;
        let (hash, len) = canonical::reader_hash(&mut file, ptds_app::export::MAX_PACKAGE, cancel)?;
        Ok(
            serde_json::json!({"encryption":"SQLCipher4-KDF256000-HMAC-SHA512","key_transport":"INDEPENDENT_RECOVERY_SECRET","format":ptds_app::export::format_label("BACKUP",identity["schema"].as_str().ok_or(Error::new("UNSUPPORTED_SCHEMA"))?)?,"schema":identity["schema"],"contract":identity["contract"],"package_id":m.id,"space_id":self.space,"principal_id":self.principal,"data_revision":identity["data_revision"],"history_revision":identity["history_revision"],"branch_id":identity["branch_id"],"admission":identity["admission"],"admission_digest":identity["admission_digest"],"snapshot_protocol":"POST_INTENT_SNAPSHOT/1","snapshot_operation_state":"PENDING","audit_cutoff":m.cutoff.to_string(),"files":[{"path":"space.sqlite3","bytes":len.to_string(),"sha256":hash}]}),
        )
    }
    pub fn restore(
        _scope: HostStorageScope,
        _backup: &Path,
        _target: &Path,
        _session: &Session,
        _action: &mut Action,
        _clock: &dyn Clock,
        _cancel: &dyn Fn() -> bool,
    ) -> Result<()> {
        Err(Error::new("ENCRYPTION_KEY_REQUIRED"))
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "Independent backup and target keys are explicit restore capabilities"
    )]
    pub fn restore_encrypted(
        scope: HostStorageScope,
        backup: &Path,
        target: &Path,
        session: &Session,
        action: &mut Action,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
        backup_key: &crate::encryption::DataKey,
        target_key: &crate::encryption::DataKey,
    ) -> Result<()> {
        Self::restore_encrypted_inner(
            scope,
            backup,
            target,
            session,
            action,
            clock,
            cancel,
            backup_key,
            || Ok(target_key),
        )
    }
    /// Host-neutral, one-shot supplier: all preflight and confirmation precede
    /// persistence of a new target key. Never called inside a write transaction.
    #[allow(clippy::too_many_arguments)]
    pub fn restore_encrypted_with_key(
        scope: HostStorageScope,
        backup: &Path,
        target: &Path,
        session: &Session,
        action: &mut Action,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
        backup_key: &crate::encryption::DataKey,
        supply: impl FnOnce() -> Result<crate::encryption::DataKey>,
    ) -> Result<()> {
        Self::restore_encrypted_inner(
            scope, backup, target, session, action, clock, cancel, backup_key, supply,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn restore_encrypted_inner<K: std::borrow::Borrow<crate::encryption::DataKey>>(
        scope: HostStorageScope,
        backup: &Path,
        target: &Path,
        session: &Session,
        action: &mut Action,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
        backup_key: &crate::encryption::DataKey,
        supply: impl FnOnce() -> Result<K>,
    ) -> Result<()> {
        if action.operation() != "RESTORE" {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        if !scope.is_o3() {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        scope.directory(backup, false)?;
        scope.directory(target, true)?;
        if backup.parent() != Some(scope.root().join("backups").as_path())
            || target.parent() != Some(scope.root().join("spaces").as_path())
        {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        match fs::symlink_metadata(target) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Ok(_) => return Err(Error::new("CREATE_INCOMPLETE_OR_EXISTS")),
            Err(e) => return Err(io(e)),
        }
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        let manifest_path = backup.join("manifest.json");
        regular(&manifest_path)?;
        let bytes = fs::read(&manifest_path).map_err(io)?;
        if bytes.len() > 65536 {
            return Err(Error::new("LIMIT_EXCEEDED"));
        }
        let manifest = canonical::parse(&bytes)?;
        if manifest["encryption"] != "SQLCipher4-KDF256000-HMAC-SHA512"
            || manifest["key_transport"] != "INDEPENDENT_RECOVERY_SECRET"
            || manifest["format"] != ptds_app::export::format_label("BACKUP",manifest["schema"].as_str().ok_or(Error::new("UNSUPPORTED_SCHEMA"))?)?
            || !matches!(manifest["schema"].as_str(),Some("8"|"13"))
            || manifest["files"].as_array().map(Vec::len) != Some(1)
            || manifest["files"][0]["path"] != "space.sqlite3"
        {
            return Err(Error::new("UNSUPPORTED_SCHEMA"));
        }
        if action.payload()["manifest_sha256"] != canonical::sha256(&bytes)
            || action.payload()["target"]
                != target
                    .to_str()
                    .ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?
        {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        let path = backup.join("space.sqlite3");
        regular(&path)?;
        let mut held_file = File::open(&path).map_err(io)?;
        let held_metadata = held_file.metadata().map_err(io)?;
        let (hash, len) =
            canonical::reader_hash(&mut held_file, ptds_app::export::MAX_PACKAGE, cancel)?;
        let length_text = len.to_string();
        if manifest["files"][0]["sha256"] != hash
            || manifest["files"][0]["bytes"].as_str() != Some(length_text.as_str())
        {
            return Err(Error::new("BACKUP_INTEGRITY_ERROR"));
        }
        let source = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(db)?;
        backup_key.apply(&source)?;
        preflight(&source)?;
        integrity(&source)?;
        let source_profile = crate::retirement::profile(&source)?;
        if source_profile.is_production() != scope.is_production() {
            return Err(Error::new("PROFILE_ENVIRONMENT_MISMATCH"));
        }
        if source_profile.is_connection_only() {
            return Err(Error::new("ASSET_CAPABILITY_NOT_ADMITTED"));
        }
        if scope.is_connect() && session.asset_policy()? != source_profile.policy()? {
            return Err(Error::new("RESTORE_POLICY_MISMATCH"));
        }
        // The manifest is an assertion, not the database authority. Read the
        // authority independently before consuming confirmation or creating target.
        source.execute_batch("BEGIN").map_err(db)?;
        let identity = backup_identity(&source)?;
        for key in [
            "space_id",
            "principal_id",
            "data_revision",
            "history_revision",
            "contract",
            "schema",
            "branch_id",
            "admission",
            "admission_digest",
        ] {
            if manifest[key].is_null() || manifest[key] != identity[key] {
                return Err(Error::new("BACKUP_IDENTITY_MISMATCH"));
            }
        }
        let current = fs::symlink_metadata(&path).map_err(io)?;
        if !same_file(&held_metadata, &current) {
            return Err(Error::new("BACKUP_CHANGED"));
        }
        use std::io::{Seek, SeekFrom};
        held_file.seek(SeekFrom::Start(0)).map_err(io)?;
        if canonical::reader_hash(&mut held_file, ptds_app::export::MAX_PACKAGE, cancel)?.0 != hash
        {
            return Err(Error::new("BACKUP_CHANGED"));
        }
        let c = session.context()?.clone();
        if manifest["space_id"] != c.space || manifest["principal_id"] != c.principal {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        crate::grants::request_unused(&source, action.request())?;
        let history = text(&action.history())?;
        action.consume(session, clock)?;
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        let supplied = supply()?;
        let target_key = supplied.borrow();
        // Confirmation was consumed exactly once at execution admission above.
        // Supplier delay never reissues it; cancellation and physical scope are
        // checked again before the first target mutation.
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        scope.directory(target, true)?;
        if !same_file(&held_metadata, &fs::symlink_metadata(&path).map_err(io)?) {
            return Err(Error::new("BACKUP_CHANGED"));
        }
        fs::create_dir(target).map_err(|_| Error::new("CREATE_INCOMPLETE_OR_EXISTS"))?;
        fs::set_permissions(target, fs::Permissions::from_mode(0o700)).map_err(io)?;
        let marker = target.join("CREATE_INCOMPLETE");
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&marker)
            .map_err(io)?
            .sync_all()
            .map_err(io)?;
        let dbpath = target.join("space.sqlite3");
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&dbpath)
            .map_err(io)?;
        let mut dest =
            Connection::open_with_flags(&dbpath, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
                .map_err(db)?;
        target_key.apply(&dest)?;
        copy(&source, &mut dest, cancel)?;
        if backup_identity(&dest)? != identity
            || !same_file(&held_metadata, &fs::symlink_metadata(&path).map_err(io)?)
        {
            return Err(Error::new("BACKUP_CHANGED"));
        }
        held_file.seek(SeekFrom::Start(0)).map_err(io)?;
        if canonical::reader_hash(&mut held_file, ptds_app::export::MAX_PACKAGE, cancel)?.0 != hash
        {
            return Err(Error::new("BACKUP_CHANGED"));
        }
        configure(&dest)?;
        integrity(&dest)?;
        let tx = dest.transaction().map_err(db)?;
        crate::provider_ingest::interrupt(&tx)?;
        crate::batches::interrupt(&tx)?;
        crate::grants::interrupt_historical(&tx, "GRANT_RESTORE")?;
        tx.execute(
            "UPDATE job SET state='INTERRUPTED' WHERE state='PENDING'",
            [],
        )
        .map_err(db)?;
        if identity["branch_id"] == action.request() {
            return Err(Error::new("BRANCH_COLLISION"));
        }
        let origin = text(
            &serde_json::json!({"branch_id":identity["branch_id"],"data_revision":identity["data_revision"],"history_revision":identity["history_revision"],"manifest_sha256":canonical::sha256(&bytes)}),
        )?;
        tx.execute("UPDATE space SET policy_epoch=policy_epoch+1,history_dirty=1,branch_id=?1,origin_snapshot=?2",params![action.request(),origin])
            .map_err(db)?;
        let restore_seq = audit(
            &tx,
            &c,
            "RESTORE",
            "COMPLETE_SPACE",
            "MAINTENANCE",
            "ISOLATED_RESTORE",
            &clock.utc(),
        )?;
        tx.execute(
            "INSERT INTO confirmation VALUES(?1,?2,?3)",
            params![action.request(), history, clock.utc()],
        )
        .map_err(db)?;
        tx.execute("INSERT INTO job VALUES(?1,'MAINTENANCE','PUBLISHED',?2,?3,?4,?5)",params![action.request(),text(&canonical::value(&c)?)?,revision(&tx)?,text(&serde_json::json!({"format":"RESTORE","target_id":action.request(),"origin_snapshot":decode(&origin)?}))?,restore_seq]).map_err(db)?;
        bump_history(&tx)?;
        tx.commit().map_err(|_| Error::new("UNKNOWN"))?;
        dest.close().map_err(|(_, e)| db(e))?;
        source.execute_batch("ROLLBACK").map_err(db)?;
        source.close().map_err(|(_, e)| db(e))?;
        OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(target.join("host.lock"))
            .map_err(io)?
            .sync_all()
            .map_err(io)?;
        File::open(target).map_err(io)?.sync_all().map_err(io)?;
        fs::remove_file(marker).map_err(io)?;
        File::open(target).map_err(io)?.sync_all().map_err(io)?;
        Ok(())
    }
}

fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.len() == b.len()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
        && !b.file_type().is_symlink()
}
fn backup_identity(conn: &Connection) -> Result<serde_json::Value> {
    crate::recovery::version_identity(conn)?;
    let (space,principal,data,history,contract,marker,branch):(String,String,i64,i64,String,i64,String)=conn.query_row("SELECT space_id,principal_id,data_revision,history_revision,contract,schema_marker,branch_id FROM space WHERE singleton=1",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).map_err(db)?;
    let schema: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(db)?;
    if (schema != marker && !(marker==SCHEMA && crate::medical_schema::enabled(conn)?)) || contract != ptds_app::host_contract::STORAGE_CONTRACT {
        return Err(Error::new("UNSUPPORTED_SCHEMA"));
    }
    Ok(
        serde_json::json!({"space_id":space,"principal_id":principal,"data_revision":data.to_string(),"history_revision":history.to_string(),"contract":contract,"schema":schema.to_string(),"branch_id":branch,"admission":canonical::value(&crate::retirement::profile(conn)?)?,"admission_digest":crate::retirement::profile(conn)?.digest()?}),
    )
}
