//! Asset admission is independently read from the same Store authority.
use crate::*;
use ptds_app::provider_admission::AssetProfile;
use rusqlite::OptionalExtension;
use serde_json::{Value, json};
pub(crate) fn profile(conn: &Connection) -> Result<AssetProfile> {
    let raw: String = conn
        .query_row("SELECT admission FROM space", [], |r| r.get(0))
        .map_err(db)?;
    let p: AssetProfile = serde_json::from_value(decode(&raw)?)
        .map_err(|_| Error::new("ASSET_PROFILE_NOT_ADMITTED"))?;
    p.validate()?;
    Ok(p)
}

// A small encrypted terminal journal belongs to this retired physical space.
// It has no observations, originals, tokens or ongoing data-store capability.
use crate::encryption::DataKey;
use crate::recovery::{io, regular};
use ptds_app::{access::Action, ports::Clock};
use std::{
    fs::{self, OpenOptions},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path},
};
fn created_ns(m: &fs::Metadata) -> Result<String> {
    Ok(m.created()
        .map_err(io)?
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| Error::new("RETIREMENT_ASSET_CHANGED"))?
        .as_nanos()
        .to_string())
}
fn identify(path: &Path, mutable: bool) -> Result<Value> {
    regular(path)?;
    let m = fs::symlink_metadata(path).map_err(io)?;
    let hash = if mutable {
        None
    } else {
        Some(
            canonical::reader_hash(
                &mut File::open(path).map_err(io)?,
                ptds_app::export::MAX_PACKAGE,
                &|| false,
            )?
            .0,
        )
    };
    Ok(
        json!({"path":path,"device":m.dev().to_string(),"inode":m.ino().to_string(),"birth_ns":created_ns(&m)?,"bytes":if mutable {Value::Null}else{json!(m.len().to_string())},"sha256":hash,"mutable_space_file":mutable}),
    )
}
fn present(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io(e)),
    }
}
fn matches_file(v: &Value, missing_ok: bool) -> Result<()> {
    let path = Path::new(
        v["path"]
            .as_str()
            .ok_or_else(|| Error::new("RETIREMENT_INTEGRITY"))?,
    );
    if !present(path)? {
        return if missing_ok {
            Ok(())
        } else {
            Err(Error::new("RETIREMENT_ASSET_CHANGED"))
        };
    }
    let actual = identify(path, v["mutable_space_file"] == true)?;
    if actual["device"] != v["device"]
        || actual["inode"] != v["inode"]
        || actual["sha256"] != v["sha256"]
        || actual["birth_ns"] != v["birth_ns"]
    {
        return Err(Error::new("RETIREMENT_ASSET_CHANGED"));
    }
    Ok(())
}
fn journal_path(root: &Path, id: &str) -> Result<PathBuf> {
    opaque(id)?;
    Ok(root.join(format!("retirement-{id}.sqlite3")))
}
fn pending(conn: &Connection) -> Result<bool> {
    conn.prepare("SELECT 1 FROM job WHERE kind='RETIREMENT'")
        .map_err(db)?
        .exists([])
        .map_err(db)
}
pub(crate) fn require_active(conn: &Connection) -> Result<()> {
    if pending(conn)? {
        Err(Error::new("ASSET_RETIREMENT_PENDING"))
    } else {
        Ok(())
    }
}
impl Store {
    fn retirement_inventory(&self, session: &Session, targets: &[PathBuf]) -> Result<Value> {
        let c = self.context(session)?;
        if targets.len() > 64 {
            return Err(Error::new("RETIREMENT_LIMIT"));
        }
        let mut files = Vec::new();
        let mut directories = std::collections::BTreeSet::new();
        let mut summaries = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for name in ["space.sqlite3", "space.sqlite3-wal", "space.sqlite3-shm"] {
            let p = self.root.join(name);
            if present(&p)? {
                files.push(identify(&p, true)?);
            }
        }
        for target in targets {
            if !seen.insert(target.clone()) {
                return Err(Error::new("DUPLICATE_TARGET"));
            }
            let kind = if target.parent() == Some(self.scope.root().join("exports").as_path()) {
                "exports"
            } else {
                "backups"
            };
            self.scope.category(target, kind, false)?;
            let manifest = target.join("manifest.json");
            self.scope.file(&manifest)?;
            let mut raw = Vec::new();
            File::open(&manifest)
                .map_err(io)?
                .take(16 * 1024 * 1024 + 1)
                .read_to_end(&mut raw)
                .map_err(io)?;
            if raw.len() > 16 * 1024 * 1024 {
                return Err(Error::new("RETIREMENT_LIMIT"));
            }
            let m = canonical::parse(&raw)?;
            let id = m["package_id"]
                .as_str()
                .ok_or_else(|| Error::new("RETIREMENT_ASSET_UNOWNED"))?;
            let (state,ctx,payload,confirmation):(String,String,String,String)=self.conn.query_row("SELECT j.state,j.context,j.payload,c.body FROM job j JOIN confirmation c ON c.request_id=j.job_id WHERE j.kind='MAINTENANCE' AND j.job_id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(|_|Error::new("RETIREMENT_ASSET_UNOWNED"))?;
            let ctx = decode(&ctx)?;
            let p = decode(&payload)?;
            let h = decode(&confirmation)?;
            if state != "PUBLISHED"
                || ctx["branch"] != c.branch
                || ctx["space"] != c.space
                || ctx["principal"] != c.principal
                || m["branch_id"] != c.branch
                || m["space_id"] != c.space
                || m["principal_id"] != c.principal
                || h["payload"]["target"] != target.to_str().unwrap_or("")
                || p["manifest_digest"] != canonical::digest("export/1", &m)?
            {
                return Err(Error::new("RETIREMENT_ASSET_UNOWNED"));
            }
            let rows = m["files"]
                .as_array()
                .ok_or_else(|| Error::new("RETIREMENT_INTEGRITY"))?;
            let mut names = std::collections::BTreeSet::new();
            for row in rows {
                let name = Path::new(
                    row["path"]
                        .as_str()
                        .ok_or_else(|| Error::new("RETIREMENT_INTEGRITY"))?,
                );
                if name.as_os_str().is_empty()
                    || name
                        .components()
                        .any(|v| !matches!(v, Component::Normal(_)))
                    || !names.insert(name.to_path_buf())
                    || name == Path::new("manifest.json")
                {
                    return Err(Error::new("PATH_NOT_ADMITTED"));
                }
                let file = target.join(name);
                self.scope.file(&file)?;
                let identity = identify(&file, false)?;
                if identity["sha256"] != row["sha256"] || identity["bytes"] != row["bytes"] {
                    return Err(Error::new("RETIREMENT_ASSET_CHANGED"));
                }
                files.push(identity);
                let mut parent = file.parent();
                while let Some(p) = parent {
                    if p == target {
                        break;
                    }
                    self.scope.directory(p, false)?;
                    directories.insert(p.to_path_buf());
                    parent = p.parent();
                }
            }
            files.push(identify(&manifest, false)?);
            // Staging creates this empty directory even for a backup/CSV projection.
            let originals = target.join("originals");
            if present(&originals)? {
                self.scope.directory(&originals, false)?;
                directories.insert(originals);
            }
            directories.insert(target.clone());
            summaries.push(json!({"target":target,"request_id":id,"manifest_digest":p["manifest_digest"],"files":rows.len().to_string()}));
        }
        let mut q=self.conn.prepare("SELECT context,payload FROM job WHERE kind='PROVIDER_TOKEN' AND json_extract(context,'$.branch')=?1 ORDER BY job_id").map_err(db)?;
        let hints=q.query_map([&c.branch],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).map_err(db)?.map(|r|{let (a,b)=r.map_err(db)?;let ctx=decode(&a)?;let p=decode(&b)?;Ok(json!({"context":ctx,"connection_id":p["connection_id"],"generation":p["connection_generation"]}))}).collect::<Result<Vec<_>>>()?;
        let mut dirs = Vec::new();
        for path in directories.iter().rev() {
            let m = fs::symlink_metadata(path).map_err(io)?;
            dirs.push(
                json!({"path":path,"device":m.dev().to_string(),"inode":m.ino().to_string(),"birth_ns":created_ns(&m)?}),
            );
        }
        let root_meta = fs::symlink_metadata(&self.root).map_err(io)?;
        let inv = json!({"format":"PTDS-RETIREMENT-INVENTORY/2","root_identity":{"device":root_meta.dev().to_string(),"inode":root_meta.ino().to_string(),"birth_ns":created_ns(&root_meta)?},"root":self.root,"space":c.space,"principal":c.principal,"branch":c.branch,"revision":revision(&self.conn)?.to_string(),"files":files,"directories":dirs,"targets":summaries,"credential_contexts":hints,"uncontrolled_copies":"NOT_ERASED_NO_PHYSICAL_ERASURE_CLAIM"});
        if canonical::bytes(&inv)?.len() > 16 * 1024 * 1024 || files.len() > 20000 {
            return Err(Error::new("RETIREMENT_LIMIT"));
        }
        Ok(inv)
    }
    pub fn retirement_preview(
        &mut self,
        session: &Session,
        targets: &[PathBuf],
        utc: &str,
    ) -> Result<Value> {
        let inv = self.retirement_inventory(session, targets)?;
        let c = self.context(session)?;
        self.transact_reserved(|tx| {
            audit(
                tx,
                &c,
                "RETIREMENT_PREVIEW",
                "EXPLICIT_ASSETS",
                "MAINTENANCE",
                "LOCAL_CONTROL",
                utc,
            )?;
            Ok(())
        })?;
        retirement_summary(&inv)
    }
    /// Consumes the Store. Failure after intent is recovered only via resume_retirement.
    pub fn begin_retirement(
        mut self,
        session: &Session,
        action: &mut Action,
        key: &DataKey,
        clock: &dyn Clock,
    ) -> Result<Retirement> {
        if action.operation() != "RETIRE_ASSETS" {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        action.verify_profile(&profile(&self.conn)?)?;
        let selected = action.payload()["scope"]["targets"]
            .as_array()
            .ok_or_else(|| Error::new("BINDING_MISMATCH"))?
            .iter()
            .map(|x| {
                x["target"]
                    .as_str()
                    .map(PathBuf::from)
                    .ok_or_else(|| Error::new("BINDING_MISMATCH"))
            })
            .collect::<Result<Vec<_>>>()?;
        let inv = self.retirement_inventory(session, &selected)?;
        if action.payload()["scope"] != retirement_summary(&inv)? {
            return Err(Error::new("STALE"));
        }
        let c = self.context(session)?;
        let id = action.request().to_owned();
        let history = text(&action.history())?;
        crate::grants::request_unused(&self.conn, &id)?;
        action.consume(session, clock)?;
        let mut journal = Retirement::prepare(self.scope.clone(), &self.root, &id, &inv, key)?;
        self.transact_reserved(|tx|{
   crate::grants::request_unused(tx,&id)?;
   crate::provider_ingest::interrupt(tx)?;crate::batches::interrupt(tx)?;crate::grants::interrupt_historical(tx,"GRANT_CLOSE")?;
   let seq=audit(tx,&c,"RETIRE_ASSETS","EXPLICIT_ASSETS","MAINTENANCE","LOCAL_CONTROL",&clock.utc())?;
   tx.execute("INSERT INTO confirmation VALUES(?1,?2,?3)",params![id,history,clock.utc()]).map_err(db)?;
   tx.execute("INSERT INTO job VALUES(?1,'RETIREMENT','PENDING',?2,?3,?4,?5)",params![id,text(&canonical::value(&c)?)?,revision(tx)?,text(&json!({"format":"RETIRE_ASSETS","inventory_digest":canonical::sha256(&canonical::bytes(&inv)?)}))?,seq]).map_err(db)?;
   Ok(())
  })?;
        journal.set("ARMED", &clock.utc())?;
        // SQLite may unlink its own sidecars on the last close. Persist that
        // authorized intent before closing; other missing files are not inferred.
        for name in ["space.sqlite3-wal", "space.sqlite3-shm"] {
            let p = self.root.join(name);
            if inv["files"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x["path"] == p.to_str().unwrap_or("")))
            {
                journal.step_intent(&p, "FILE")?;
            }
        }
        self.conn.close().map_err(|(_, e)| db(e))?;
        journal.lease = Some(self.lease);
        Ok(journal)
    }
}
fn retirement_summary(inv: &Value) -> Result<Value> {
    Ok(
        json!({"inventory_digest":canonical::sha256(&canonical::bytes(inv)?),"root":inv["root"],"space":inv["space"],"branch":inv["branch"],"data_revision":inv["revision"],"targets":inv["targets"],"file_count":inv["files"].as_array().ok_or_else(||Error::new("RETIREMENT_INTEGRITY"))?.len().to_string(),"outside_control":inv["uncontrolled_copies"]}),
    )
}

pub struct Retirement {
    conn: Connection,
    lease: Option<File>,
    root: PathBuf,
    scope: HostStorageScope,
    request: String,
}
impl Retirement {
    fn prepare(
        scope: HostStorageScope,
        root: &Path,
        id: &str,
        inv: &Value,
        key: &DataKey,
    ) -> Result<Self> {
        let path = journal_path(root, id)?;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(io)?
            .sync_all()
            .map_err(io)?;
        let mut conn =
            Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
                .map_err(db)?;
        key.apply(&conn)?;
        conn.execute_batch("PRAGMA journal_mode=DELETE;PRAGMA synchronous=FULL;CREATE TABLE terminal(request TEXT PRIMARY KEY,inventory TEXT NOT NULL,state TEXT NOT NULL,credentials_done INTEGER NOT NULL DEFAULT 0);CREATE TABLE removed(path TEXT PRIMARY KEY);CREATE TABLE step(path TEXT PRIMARY KEY,kind TEXT NOT NULL,state TEXT NOT NULL);CREATE TABLE credential_binding(body TEXT NOT NULL);CREATE TABLE close_intent(path TEXT PRIMARY KEY);PRAGMA user_version=3;CREATE TABLE event(seq INTEGER PRIMARY KEY,operation TEXT NOT NULL,recorded_at TEXT NOT NULL);").map_err(db)?;
        let tx = conn.transaction().map_err(db)?;
        tx.execute(
            "INSERT INTO terminal VALUES(?1,?2,'PREPARED',0)",
            params![id, text(inv)?],
        )
        .map_err(db)?;
        // Closing the source connection (including error unwinding) can remove
        // its sidecars. Persist this narrowly scoped possibility atomically with
        // PREPARED, before submitting the source intent. This is NOT authority
        // to execute retirement: PREPARED still needs the committed source job.
        for item in inv["files"]
            .as_array()
            .ok_or_else(|| Error::new("RETIREMENT_INTEGRITY"))?
        {
            let path = item["path"]
                .as_str()
                .ok_or_else(|| Error::new("RETIREMENT_INTEGRITY"))?;
            if [
                root.join("space.sqlite3-wal"),
                root.join("space.sqlite3-shm"),
            ]
            .iter()
            .any(|p| p == Path::new(path))
            {
                tx.execute("INSERT INTO close_intent VALUES(?1)", [path])
                    .map_err(db)?;
            }
        }
        tx.commit().map_err(db)?;
        File::open(root).map_err(io)?.sync_all().map_err(io)?;
        Ok(Self {
            conn,
            lease: None,
            root: root.to_owned(),
            scope,
            request: id.into(),
        })
    }
    pub fn resume(
        scope: HostStorageScope,
        root: &Path,
        id: &str,
        key: &DataKey,
        data_key: Option<&DataKey>,
    ) -> Result<Self> {
        scope.category(root, "spaces", false)?;
        let lease = crate::recovery::lease(root, false)?;
        let path = journal_path(root, id)?;
        scope.file(&path)?;
        let conn = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(db)?;
        key.apply(&conn)?;
        conn.execute_batch("PRAGMA synchronous=FULL;PRAGMA trusted_schema=OFF;")
            .map_err(db)?;
        let (request, raw, state): (String, String, String) = conn
            .query_row("SELECT request,inventory,state FROM terminal", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .map_err(db)?;
        let inv = decode(&raw)?;
        if request != id || inv["root"] != root.to_str().unwrap_or("") {
            return Err(Error::new("RETIREMENT_INTEGRITY"));
        }
        let mut out = Self {
            conn,
            lease: Some(lease),
            root: root.to_owned(),
            scope,
            request,
        };
        if state != "COMMITTED" {
            out.journal_current(&inv)?;
        }
        if state == "PREPARED" {
            // Before opening a source for verification, validate the exact
            // original main file and every surviving sidecar. Opening/closing
            // for verification has the same persisted close-intent coverage.
            for item in inv["files"]
                .as_array()
                .ok_or_else(|| Error::new("RETIREMENT_INTEGRITY"))?
            {
                out.validate_item(&inv, item, "FILE")?;
            }
            let source = root.join("space.sqlite3");
            regular(&source)?;
            // A verified last-close absence must not be undone by recovery's
            // read-only connection creating fresh sidecars at the old paths.
            // With both sidecars absent and validated above, read the closed
            // main file immutably. If either remains, SQLite must read its WAL.
            let read = if !present(&root.join("space.sqlite3-wal"))?
                && !present(&root.join("space.sqlite3-shm"))?
            {
                crate::recovery::open_closed_immutable(&source)?
            } else {
                Connection::open_with_flags(source, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .map_err(db)?
            };
            data_key
                .ok_or_else(|| Error::new("ENCRYPTION_KEY_REQUIRED"))?
                .apply(&read)?;
            let payload: String = read
                .query_row(
                    "SELECT payload FROM job WHERE job_id=?1 AND kind='RETIREMENT'",
                    [id],
                    |r| r.get(0),
                )
                .map_err(|_| Error::new("RETIREMENT_NOT_COMMITTED"))?;
            let (space, principal, branch): (String, String, String) = read
                .query_row(
                    "SELECT space_id,principal_id,branch_id FROM space",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .map_err(db)?;
            if inv["space"] != space || inv["principal"] != principal || inv["branch"] != branch {
                return Err(Error::new("RETIREMENT_INTEGRITY"));
            }
            if decode(&payload)?["inventory_digest"] != canonical::sha256(&canonical::bytes(&inv)?)
            {
                return Err(Error::new("RETIREMENT_INTEGRITY"));
            }
            out.set("ARMED", "RECOVERY")?;
        }
        Ok(out)
    }
    fn inventory(&self) -> Result<Value> {
        let raw: String = self
            .conn
            .query_row(
                "SELECT inventory FROM terminal WHERE request=?1",
                [&self.request],
                |r| r.get(0),
            )
            .map_err(db)?;
        decode(&raw)
    }
    fn set(&mut self, state: &str, utc: &str) -> Result<()> {
        let tx = self.conn.transaction().map_err(db)?;
        tx.execute(
            "INSERT INTO event(operation,recorded_at) VALUES(?1,?2)",
            params![state, utc],
        )
        .map_err(|_| Error::new("AUDIT_UNAVAILABLE"))?;
        tx.execute(
            "UPDATE terminal SET state=?1 WHERE request=?2",
            params![state, self.request],
        )
        .map_err(db)?;
        tx.commit().map_err(|_| Error::new("UNKNOWN"))
    }
    fn journal_current(&self, inv: &Value) -> Result<()> {
        let version: i64 = self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(db)?;
        if version != 3 || inv["format"] != "PTDS-RETIREMENT-INVENTORY/2" {
            return Err(Error::new("RETIREMENT_LEGACY_RECOVERY_REQUIRED"));
        }
        self.scope.directory(&self.root, false)?;
        Self::directory_identity(&self.root, &inv["root_identity"])
    }
    fn directory_identity(p: &Path, item: &Value) -> Result<()> {
        let m = fs::symlink_metadata(p).map_err(io)?;
        let device = m.dev().to_string();
        let inode = m.ino().to_string();
        if !m.is_dir()
            || m.file_type().is_symlink()
            || item["device"].as_str() != Some(device.as_str())
            || item["inode"].as_str() != Some(inode.as_str())
            || item["birth_ns"] != created_ns(&m)?
        {
            return Err(Error::new("RETIREMENT_ASSET_CHANGED"));
        }
        Ok(())
    }
    fn step_state(&self, p: &Path, kind: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT state FROM step WHERE path=?1 AND kind=?2",
                params![p.to_str(), kind],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)
    }
    fn validate_item(&self, inv: &Value, item: &Value, kind: &str) -> Result<()> {
        let p = Path::new(
            item["path"]
                .as_str()
                .ok_or_else(|| Error::new("RETIREMENT_INTEGRITY"))?,
        );
        if !p.is_absolute()
            || !p.starts_with(self.scope.root())
            || p.components()
                .any(|c| !matches!(c, Component::RootDir | Component::Normal(_)))
        {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        let mut parent = p.parent().ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?;
        while !present(parent)? {
            let known = inv["directories"]
                .as_array()
                .ok_or_else(|| Error::new("RETIREMENT_INTEGRITY"))?
                .iter()
                .any(|x| x["path"] == parent.to_str().unwrap_or(""));
            if !known || self.step_state(parent, "DIRECTORY")?.is_none() {
                return Err(Error::new("RETIREMENT_ASSET_CHANGED"));
            }
            parent = parent
                .parent()
                .ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?;
        }
        self.scope.directory(parent, false)?;
        let state = self.step_state(p, kind)?;
        if !present(p)? {
            let source_sidecar = kind == "FILE"
                && [
                    self.root.join("space.sqlite3-wal"),
                    self.root.join("space.sqlite3-shm"),
                ]
                .iter()
                .any(|v| v == p);
            let close_proof = source_sidecar
                && self
                    .conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM close_intent WHERE path=?1)",
                        [p.to_str()],
                        |r| r.get::<_, bool>(0),
                    )
                    .map_err(db)?;
            if state.is_none() && !close_proof {
                return Err(Error::new("RETIREMENT_ASSET_CHANGED"));
            }
            return Ok(());
        }
        if state.as_deref() == Some("DONE") {
            return Err(Error::new("RETIREMENT_ASSET_CHANGED"));
        }
        if kind == "FILE" {
            matches_file(item, false)
        } else {
            self.scope.directory(p, false)?;
            Self::directory_identity(p, item)
        }
    }
    fn step_intent(&self, p: &Path, kind: &str) -> Result<()> {
        self.conn
            .execute(
                "INSERT OR IGNORE INTO step VALUES(?1,?2,'INTENT')",
                params![p.to_str(), kind],
            )
            .map_err(db)?;
        Ok(())
    }
    fn step_done(&self, p: &Path) -> Result<()> {
        self.conn
            .execute("UPDATE step SET state='DONE' WHERE path=?1", [p.to_str()])
            .map_err(db)?;
        Ok(())
    }
    /// Snapshot slot identities once before erasure, outside any platform callback
    /// transaction. Persist hashes only, encrypted by the retirement recovery key.
    pub fn credential_bindings(
        &mut self,
        prepare: &mut dyn FnMut(&Value) -> Result<Value>,
    ) -> Result<Value> {
        let inv = self.inventory()?;
        self.journal_current(&inv)?;
        let state: String = self
            .conn
            .query_row("SELECT state FROM terminal", [], |r| r.get(0))
            .map_err(db)?;
        if state == "PREPARED" {
            return Err(Error::new("RETIREMENT_NOT_COMMITTED"));
        }
        if let Some(raw) = self
            .conn
            .query_row("SELECT body FROM credential_binding", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()
            .map_err(db)?
        {
            return decode(&raw);
        }
        let value = prepare(&inv)?;
        let raw = text(&value)?;
        if raw.len() > 1024 * 1024 {
            return Err(Error::new("RETIREMENT_LIMIT"));
        }
        self.conn
            .execute("INSERT INTO credential_binding VALUES(?1)", [raw])
            .map_err(db)?;
        Ok(value)
    }
    /// The host erases only the provided branch-owned credential contexts and local data-key slot.
    /// Repeated calls after uncertainty must verify absence, never erase a different binding.
    pub fn execute(
        &mut self,
        erase: &mut dyn FnMut(&Value) -> Result<()>,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let inv = self.inventory()?;
        if self.lease.is_none() {
            return Err(Error::new("SPACE_BUSY"));
        }
        let state: String = self
            .conn
            .query_row("SELECT state FROM terminal", [], |r| r.get(0))
            .map_err(db)?;
        if state == "PREPARED" {
            return Err(Error::new("RETIREMENT_NOT_COMMITTED"));
        }
        if state == "COMMITTED" {
            return self.status(&clock.utc());
        }
        self.journal_current(&inv)?;
        let outcome = (|| {
            if cancel() {
                return Err(Error::new("CANCELLED"));
            }
            let files = inv["files"]
                .as_array()
                .ok_or_else(|| Error::new("RETIREMENT_INTEGRITY"))?;
            let directories = inv["directories"]
                .as_array()
                .ok_or_else(|| Error::new("RETIREMENT_INTEGRITY"))?;
            // Validate all surviving directory identities before any destructive
            // callback; a recreated parent cannot be legitimized by old steps.
            for item in directories {
                self.validate_item(&inv, item, "DIRECTORY")?;
            }
            for item in files {
                self.validate_item(&inv, item, "FILE")?;
            }
            let done: bool = self
                .conn
                .query_row("SELECT credentials_done FROM terminal", [], |r| r.get(0))
                .map_err(db)?;
            if !done {
                erase(&inv)?;
                self.conn
                    .execute("UPDATE terminal SET credentials_done=1", [])
                    .map_err(db)?;
            }
            for item in files {
                if cancel() {
                    return Err(Error::new("CANCELLED"));
                }
                let path = Path::new(
                    item["path"]
                        .as_str()
                        .ok_or_else(|| Error::new("RETIREMENT_INTEGRITY"))?,
                );
                self.validate_item(&inv, item, "FILE")?;
                self.step_intent(path, "FILE")?;
                if present(path)? {
                    fs::remove_file(path).map_err(io)?;
                    File::open(
                        path.parent()
                            .ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?,
                    )
                    .map_err(io)?
                    .sync_all()
                    .map_err(io)?;
                }
                self.step_done(path)?;
                self.conn
                    .execute("INSERT OR IGNORE INTO removed VALUES(?1)", [path.to_str()])
                    .map_err(db)?;
            }
            for item in directories {
                if cancel() {
                    return Err(Error::new("CANCELLED"));
                }
                let p = Path::new(
                    item["path"]
                        .as_str()
                        .ok_or_else(|| Error::new("RETIREMENT_INTEGRITY"))?,
                );
                self.validate_item(&inv, item, "DIRECTORY")?;
                self.step_intent(p, "DIRECTORY")?;
                if present(p)? {
                    fs::remove_dir(p).map_err(|_| Error::new("RETIREMENT_UNCONTROLLED_REMAINS"))?;
                    File::open(p.parent().ok_or_else(|| Error::new("PATH_NOT_ADMITTED"))?)
                        .map_err(io)?
                        .sync_all()
                        .map_err(io)?;
                }
                self.step_done(p)?;
            }
            Ok(())
        })();
        match outcome {
            Ok(()) => self.set("COMMITTED", &clock.utc())?,
            Err(e) => {
                self.set(
                    if e.code == "CANCELLED" {
                        "INTERRUPTED"
                    } else {
                        "FAILED"
                    },
                    &clock.utc(),
                )?;
                return Err(e);
            }
        }
        self.status(&clock.utc())
    }
    pub fn status(&mut self, utc: &str) -> Result<Value> {
        let tx = self.conn.transaction().map_err(db)?;
        tx.execute(
            "INSERT INTO event(operation,recorded_at) VALUES('REQUEST_STATUS',?1)",
            [utc],
        )
        .map_err(|_| Error::new("AUDIT_UNAVAILABLE"))?;
        let (state, done): (String, bool) = tx
            .query_row(
                "SELECT state,credentials_done FROM terminal WHERE request=?1",
                [&self.request],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(db)?;
        tx.commit().map_err(|_| Error::new("UNKNOWN"))?;
        Ok(
            json!({"request_id":self.request,"kind":"RETIREMENT","state":state,"durability":"PERSISTED","credentials_erased":done,"outside_control":"NOT_ERASED_NO_PHYSICAL_ERASURE_CLAIM"}),
        )
    }
    pub fn close(self) -> Result<()> {
        self.conn.close().map_err(|(_, e)| db(e))?;
        if let Some(lease) = self.lease {
            lease.unlock().map_err(io)?;
        }
        File::open(&self.root).map_err(io)?.sync_all().map_err(io)
    }
}

pub(crate) fn verify_admission(conn: &Connection) -> Result<()> {
    let p = profile(conn)?;
    let (count,): (i64,) = conn
        .query_row("SELECT count(*) FROM job WHERE kind='ADMISSION'", [], |r| {
            Ok((r.get(0)?,))
        })
        .map_err(db)?;
    if count != 1 {
        return Err(Error::new("ADMISSION_CLOSURE"));
    }
    let (state,payload,body,context):(String,String,String,String)=conn.query_row("SELECT j.state,j.payload,c.body,j.context FROM job j JOIN confirmation c ON c.request_id=j.job_id WHERE j.kind='ADMISSION'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(db)?;
    let v = decode(&payload)?;
    let c = decode(&body)?;
    let ctx = decode(&context)?;
    let (space, principal): (String, String) = conn
        .query_row("SELECT space_id,principal_id FROM space", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(db)?;
    if state != "COMMITTED"
        || v["format"] != "CREATE_SPACE"
        || v["profile"] != canonical::value(&p)?
        || v["profile_digest"] != p.digest()?
        || c["operation"] != "CREATE_SPACE"
        || c["policy"] != p.policy()?
        || c["payload"]["profile"] != v["profile"]
        || c["payload"]["profile_digest"] != v["profile_digest"]
        || c["context"] != ctx
        || ctx["space"] != space
        || ctx["principal"] != principal
    {
        return Err(Error::new("ADMISSION_CLOSURE"));
    }
    let digest = canonical::digest(
        "command/1",
        &json!({"operation":"CREATE_SPACE","payload":c["payload"],"request":c["request"],"space":space,"principal":principal,"branch":ctx["branch"]}),
    )?;
    if c["payload_digest"] != digest {
        return Err(Error::new("ADMISSION_CLOSURE"));
    }
    Ok(())
}
impl Store {
    pub fn asset_profile(&mut self, session: &Session, utc: &str) -> Result<Value> {
        let c = self.context(session)?;
        self.transact_reserved(|tx| {
            let p = profile(tx)?;
            audit(
                tx,
                &c,
                "ASSET_PROFILE",
                "COMPLETE_SPACE",
                "MAINTENANCE",
                "LOCAL_CONTROL",
                utc,
            )?;
            Ok(json!({"profile":p,"profile_digest":p.digest()?}))
        })
    }
}
