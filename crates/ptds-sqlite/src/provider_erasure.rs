//! Local Health7 storage. Portable package 8 never carries these relations.
use crate::*;
use ptds_app::access::Action;
use ptds_app::connect_contract::{OURA_MOI_PROFILE, RuntimeAdmission, VerifiedHealth7Grant};
use ptds_app::host_contract::{HEALTH_STORAGE_CONTRACT, HEALTH_STORAGE_SCHEMA};
use ptds_app::ports::Clock;
use rusqlite::OptionalExtension;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

// A v9 header with an accidentally reset user_version is still rejected by v8.
pub(crate) const APPLICATION_ID: i64 = 0x50544839;
pub(super) const DDL: &str = include_str!("schema_v9.sql");

fn damaged() -> Error {
    Error::new("HEALTH9_HISTORY")
}
fn one(c: &Connection, sql: &str) -> Result<i64> {
    c.query_row(sql, [], |r| r.get(0)).map_err(db)
}
fn ensure_empty(c: &Connection, sql: &str) -> Result<()> {
    if c.prepare(sql).map_err(db)?.exists([]).map_err(db)? {
        return Err(damaged());
    }
    Ok(())
}
fn migration(c: &Connection) -> Result<(String, String, i64, Value, Value)> {
    let (id, grant, seq, history, job): (String,String,i64,String,String) = c.query_row(
        "SELECT m.request_id,m.grant_request,m.audit_seq,h.body,j.payload FROM health9_migration m
         JOIN confirmation h ON h.request_id=m.request_id JOIN job j ON j.job_id=m.grant_request
         WHERE m.singleton=1 AND j.kind='PROVIDER_CONTROL' AND j.state='PUBLISHED'",
        [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).map_err(|_|damaged())?;
    Ok((id, grant, seq, decode(&history)?, decode(&job)?))
}
pub(crate) fn check_action(c: &Connection, history: &Value, op: &str, id: &str) -> Result<()> {
    let profile = crate::retirement::profile(c)?;
    let ctx = &history["context"];
    let payload = &history["payload"];
    let (space, principal, branch): (String, String, String) = c
        .query_row(
            "SELECT space_id,principal_id,branch_id FROM space",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(db)?;
    if ctx["space"] != space
        || ctx["principal"] != principal
        || ctx["branch"] != branch
        || history["request"] != id
        || history["operation"] != op
        || payload["profile"] != canonical::value(&profile)?
        || payload["profile_digest"] != profile.digest()?
        || history["policy"] != profile.policy()?
        || history["payload_digest"]
            != canonical::digest(
                "command/1",
                &json!({"operation":op,"payload":payload,
        "request":id,"space":space,"principal":principal,"branch":branch}),
            )?
    {
        return Err(damaged());
    }
    Ok(())
}
pub(crate) fn open_authority(c: &Connection, a: &RuntimeAdmission) -> Result<()> {
    if a.release().format != OURA_MOI_PROFILE || crate::retirement::profile(c)? != a.profile() {
        return Err(Error::new("RUNTIME_PROFILE_MISMATCH"));
    }
    if recovery::storage_header(c)? == ptds_app::host_contract::WHOOP_FIRST_SCHEMA {
        ensure_empty(c, "SELECT 1 FROM health9_migration LIMIT 1")?;
        verify_ddl(c)?;
        return crate::local_whoop::verify_open(c, a);
    }
    let (id, grant, _, history, job) = migration(c)?;
    check_action(c, &history, "HEALTH7_UPGRADE", &id)?;
    let control = &job["health7"];
    let verified = VerifiedHealth7Grant::verify(
        control["grant_file"]
            .as_str()
            .ok_or_else(damaged)?
            .as_bytes(),
        a,
    )?;
    let scope = &history["payload"]["scope"];
    if control["operation"] != "HEALTH7_INSTALL"
        || scope["grant_request"] != grant
        || scope["grant_digest"] != verified.grant().digest()?
        || control["grant_file_sha256"] != verified.file_digest()
        || scope["installation"] != a.installation()
        || verified.grant().space != history["context"]["space"]
        || verified.grant().principal != history["context"]["principal"]
        || verified.grant().branch != history["context"]["branch"]
        || scope["base_file"] != a.file_digest()
        || scope["base_release"] != a.digest()
        || scope["from_schema"] != SCHEMA.to_string()
        || scope["schema"] != HEALTH_STORAGE_SCHEMA.to_string()
        || scope["contract"] != HEALTH_STORAGE_CONTRACT
    {
        return Err(damaged());
    }
    verify_ddl(c)?;
    crate::local_whoop::verify_open(c, a)
}

// SQLite stores canonical trigger definitions without the final semicolon.
fn guard_definitions() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (table, column, relation) in [
        ("source", "source_id", "source"),
        ("observation", "observation_id", "observation"),
        ("provider_page", "source_id", "source"),
        ("provider_version", "observation_id", "observation"),
        ("provider_receipt", "request_id", "request"),
        ("provider_permission", "permission_id", "permission"),
        ("confirmation", "request_id", "request"),
        ("job", "job_id", "request"),
    ] {
        let name = format!("health9_delete_{table}");
        out.push((name.clone(),format!("CREATE TRIGGER {name} BEFORE DELETE ON {table} WHEN NOT EXISTS (SELECT 1 FROM health9_work w JOIN health9_erasure e ON e.request_id=w.erasure_id WHERE e.state='APPLYING' AND w.relation='{relation}' AND w.object_id=OLD.{column}) BEGIN SELECT RAISE(ABORT,'APPEND_ONLY'); END")));
    }
    for table in [
        "health9_migration",
        "health9_erased_request",
        "health9_erasure",
    ] {
        for op in ["DELETE", "UPDATE"] {
            if table == "health9_erasure" && op == "UPDATE" {
                continue;
            }
            let name = format!("{table}_immutable_{op}");
            out.push((name.clone(),format!("CREATE TRIGGER {name} BEFORE {op} ON {table} BEGIN SELECT RAISE(ABORT,'APPEND_ONLY'); END")));
        }
    }
    let name = "health9_redact_audit";
    out.push((name.into(),format!("CREATE TRIGGER {name} BEFORE UPDATE ON access_event WHEN NEW.scope IS OLD.scope OR NOT EXISTS (SELECT 1 FROM health9_work w JOIN health9_erasure e ON e.request_id=w.erasure_id WHERE e.state='APPLYING' AND NEW.scope=e.request_id AND w.relation IN ('observation','source') AND w.object_id=OLD.scope) OR NEW.seq!=OLD.seq OR NEW.class!=OLD.class OR NEW.actor!=OLD.actor OR NEW.session!=OLD.session OR NEW.operation!=OLD.operation OR NEW.channel!=OLD.channel OR NEW.epoch!=OLD.epoch OR NEW.snapshot!=OLD.snapshot OR NEW.history_snapshot!=OLD.history_snapshot OR NEW.branch_snapshot!=OLD.branch_snapshot OR NEW.decision!=OLD.decision OR NEW.recorded_at!=OLD.recorded_at BEGIN SELECT RAISE(ABORT,'APPEND_ONLY'); END")));
    for (table, id) in [
        ("job", "job_id"),
        ("confirmation", "request_id"),
        ("receipt", "request_id"),
        ("grant_control", "request_id"),
        ("batch_intent", "request_id"),
        ("grant_history", "grant_id"),
    ] {
        let name = format!("health9_reserved_{table}");
        out.push((name.clone(),format!("CREATE TRIGGER {name} BEFORE INSERT ON {table} WHEN EXISTS (SELECT 1 FROM health9_erased_request WHERE old_id=NEW.{id}) OR EXISTS (SELECT 1 FROM health9_erasure WHERE request_id=NEW.{id}) OR EXISTS (SELECT 1 FROM health9_migration WHERE request_id=NEW.{id}) BEGIN SELECT RAISE(ABORT,'REQUEST_CONFLICT'); END")));
    }
    out
}
pub(super) fn install_erasure_guards(tx: &Transaction) -> Result<()> {
    for table in [
        "source",
        "observation",
        "provider_page",
        "provider_version",
        "provider_receipt",
        "provider_permission",
        "confirmation",
    ] {
        tx.execute_batch(&format!("DROP TRIGGER immutable_{table}_DELETE"))
            .map_err(db)?;
    }
    tx.execute_batch("DROP TRIGGER immutable_access_event_UPDATE")
        .map_err(db)?;
    for (_, sql) in guard_definitions() {
        tx.execute_batch(&sql).map_err(db)?;
    }
    tx.pragma_update(None, "application_id", crate::garmin_review::header_for(tx,APPLICATION_ID)?)
        .map_err(db)?;
    Ok(())
}
fn verify_ddl(c: &Connection) -> Result<()> {
    for (name, sql) in guard_definitions() {
        let found: Option<String> = c
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE type='trigger' AND name=?1",
                [name],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        if found.as_deref() != Some(sql.as_str()) {
            return Err(damaged());
        }
    }
    // Compare each named schema-9 object against the migration source, including constraints.
    for statement in DDL.split("CREATE ").skip(1) {
        let Some(name) = statement
            .split_whitespace()
            .nth(1)
            .map(|s| s.split('(').next().unwrap_or(s))
        else {
            continue;
        };
        let name = if statement.starts_with("UNIQUE INDEX ") {
            statement.split_whitespace().nth(2).unwrap_or("")
        } else {
            name
        };
        if !name.starts_with("health9_") {
            continue;
        }
        let found: String = c
            .query_row("SELECT sql FROM sqlite_schema WHERE name=?1", [name], |r| {
                r.get(0)
            })
            .map_err(|_| damaged())?;
        if !statement.starts_with(found.strip_prefix("CREATE ").ok_or_else(damaged)?)
            || statement.as_bytes().get(found.len() - 7) != Some(&b';')
        {
            return Err(damaged());
        }
    }
    Ok(())
}
pub(crate) fn controlled_copies(scope: &HostStorageScope, space: &Path) -> Result<()> {
    for name in ["exports", "backups"] {
        let p = scope.root().join(name);
        scope.directory(&p, false)?;
        if fs::read_dir(p).map_err(recovery::io)?.next().is_some() {
            return Err(Error::new("HEALTH9_CONTROLLED_COPY"));
        }
    }
    // The host owns only this space. An unclassified restored sibling could hold a
    // backup of the target. Do not inspect it or remove a mixed copy.
    for sibling in fs::read_dir(scope.root().join("spaces")).map_err(recovery::io)? {
        if sibling.map_err(recovery::io)?.path() != space {
            return Err(Error::new("HEALTH9_CONTROLLED_COPY"));
        }
    }
    for entry in fs::read_dir(space).map_err(recovery::io)? {
        let entry = entry.map_err(recovery::io)?;
        match entry.file_name().to_str() {
            Some(
                "space.sqlite3"
                | "space.sqlite3-wal"
                | "space.sqlite3-shm"
                | "host.lock"
                | "health9-view-0.lock"
                | "health9-view-1.lock",
            ) => recovery::regular(&entry.path())?,
            _ => return Err(Error::new("HEALTH9_CONTROLLED_COPY")),
        }
    }
    Ok(())
}
pub(crate) fn upgrade_capacity(c: &Connection) -> Result<()> {
    if one(
        c,
        "SELECT count(*) FROM job WHERE state IN ('PENDING','DELIVERY_UNKNOWN') AND (kind!='PROVIDER_TOKEN' OR json_extract(payload,'$.local_handling') IS NOT 'ENDED')",
    )? != 0
    {
        return Err(Error::new("HEALTH9_ACTIVE_JOB"));
    }
    let available = one(
        c,
        "SELECT m.max_page_count-p.page_count+f.freelist_count FROM pragma_max_page_count m, pragma_page_count p, pragma_freelist_count f",
    )?;
    if available < 40
        || one(c, "SELECT raw_bytes+metadata_bound FROM space")? > BUSINESS_PACKAGE_LIMIT - 262144
    {
        return Err(Error::new("STORAGE_FULL"));
    }
    Ok(())
}
impl Store {
    /// Shared with the configuration installer. The directory is selected by
    /// the native host. A Store mutation holds this lease through SQL commit.
    pub fn lock_configuration_file(root:&Path)->Result<fs::File>{
        if root.canonicalize().map_err(|_|Error::new("CONFIGURATION_PATH"))?!=root {
            return Err(Error::new("CONFIGURATION_PATH"));
        }
        let path=root.join("configuration.lock");
        match fs::symlink_metadata(&path) {
            Ok(_)=>recovery::regular(&path)?,
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
            Err(_)=>return Err(Error::new("CONFIGURATION_IO")),
        }
        let f=fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)
            .map_err(|_|Error::new("CONFIGURATION_IO"))?;
        f.try_lock().map_err(|_|Error::new("CONFIGURATION_BUSY"))?;
        Ok(f)
    }

    pub(crate) fn check_health_file(&self,base:&RuntimeAdmission,clock:&dyn Clock)->Result<()> {
        use std::io::Read;
        let p=self.scope.root().join("release.json");
        recovery::regular(&p)?;
        let f=fs::File::open(p).map_err(|_|Error::new("CONFIGURATION_IO"))?;
        let mut raw=Vec::new();
        f.take(32769).read_to_end(&mut raw).map_err(|_|Error::new("CONFIGURATION_IO"))?;
        base.check_health_base(&raw,ptds_app::connect_contract::unix(clock)?)
    }

    pub fn health9_migration_status(&mut self,s:&Session,utc:&str)->Result<Option<Value>> {
        if !ptds_app::host_contract::is_health_schema(recovery::storage_header(&self.conn)?) {return Ok(None);}
        let ctx=self.context(s)?;
        let id:Option<String>=self.audited_control(s,"HEALTH7_STATUS","HEALTH7_UPGRADE",utc,|c|{
            c.query_row("SELECT m.request_id FROM health9_migration m JOIN confirmation h ON h.request_id=m.request_id
                WHERE json_extract(h.body,'$.context.space')=?1 AND json_extract(h.body,'$.context.principal')=?2
                AND json_extract(h.body,'$.context.branch')=?3 AND json_extract(h.body,'$.context.epoch')=?4",
                params![ctx.space,ctx.principal,ctx.branch,ctx.epoch],|r|r.get(0)).optional().map_err(db)
        })?;
        id.map(|id|self.request_status(s,&id,utc)).transpose()
    }
    /// Only the live owner of this exact physical space may attest its storage format.
    pub fn configuration_space_identity(&self, target: &std::path::Path) -> Result<(String, i64)> {
        if target != self.root || !self.scope.is_connect() {
            return Err(Error::new("CONFIGURATION_SPACE_UNVERIFIED"));
        }
        self.verify_physical()?;
        let (schema, _, _) = recovery::version_identity(&self.conn)?;
        Ok((self.space.clone(), schema))
    }

    pub fn local_storage_version(&self) -> Result<Value> {
        let (schema, contract, policy) = recovery::version_identity(&self.conn)?;
        Ok(json!({"schema":schema,"contract":contract,"policy":policy}))
    }
    pub fn health9_upgrade_preview(&mut self, s: &Session, clock: &dyn Clock) -> Result<Value> {
        #[cfg(feature="file-engineering")]
        if crate::file_schema::enabled(&self.conn)?{return Err(Error::new("FILE_SCHEMA_UPGRADE_ORDER"))}
        if recovery::storage_header(&self.conn)? != SCHEMA {
            return Err(Error::new("HEALTH9_ALREADY_UPGRADED"));
        }
        self.verify_physical()?;
        let (request, verified) = self.health7_verified(s, clock)?;
        let (base, _) = self
            .runtime_admission
            .as_ref()
            .ok_or_else(|| Error::new("RUNTIME_ADMISSION_REQUIRED"))?;
        if self.scope.is_production() {
            if !base.is_production() { return Err(Error::new("HEALTH9_OWNER_UPGRADE_NOT_ADMITTED")); }
            base.check_health_profile()?;
            if verified.grant().standing.is_some(){ verified.grant().standing_connection()?; }
            else { verified.grant().check_only()?; }
        }
        controlled_copies(&self.scope, &self.root)?;
        upgrade_capacity(&self.conn)?;
        recovery::integrity(&self.conn)?;
        Ok(
            json!({"from_schema":SCHEMA.to_string(),"schema":HEALTH_STORAGE_SCHEMA.to_string(),"contract":HEALTH_STORAGE_CONTRACT,
            "data_revision":revision(&self.conn)?.to_string(),"grant_request":request,
            "grant_digest":verified.grant().digest()?,"base_file":base.file_digest(),"base_release":base.digest(),
            "installation":base.installation()}),
        )
    }
    pub fn health9_upgrade(
        &mut self,
        s: &Session,
        action: &mut Action,
        clock: &dyn Clock,
    ) -> Result<Value> {
        let _base_lock=Self::lock_configuration_file(self.scope.root())?;
        let preview = self.health9_upgrade_preview(s, clock)?;
        action.require_health_review(self.scope.is_production())?;
        let ctx = self.context(s)?;
        action.verify_profile(&crate::retirement::profile(&self.conn)?)?;
        if action.operation() != "HEALTH7_UPGRADE" || action.payload()["scope"] != preview {
            return Err(Error::new("HEALTH9_SNAPSHOT_CHANGED"));
        }
        action.consume(s, clock)?;
        let id = action.request();
        let base = self
            .runtime_admission
            .as_ref()
            .ok_or_else(damaged)?
            .0
            .clone();
        self.conn
            .execute_batch("PRAGMA legacy_alter_table=ON; PRAGMA secure_delete=ON")
            .map_err(db)?;
        let result = self.transact_reserved(|tx| {
            crate::grants::request_unused(tx, id)?;
            recovery::integrity(tx)?;
            upgrade_capacity(tx)?;
            if revision(tx)?.to_string() != preview["data_revision"] {
                return Err(Error::new("HEALTH9_SNAPSHOT_CHANGED"));
            }
            // The exclusive host lease covers every filesystem/in-memory step. legacy_alter_table
            // allows the pre-existing history triggers to refer to space during its atomic replacement.
            tx.execute_batch(
                "CREATE TABLE health9_reserve(bytes BLOB NOT NULL) STRICT;
                INSERT INTO health9_reserve VALUES(zeroblob(262144)); DROP TABLE health9_reserve",
            )
            .map_err(db)?;
            tx.execute_batch(DDL).map_err(db)?;
            let seq = audit(
                tx,
                &ctx,
                "HEALTH7_UPGRADE",
                id,
                "MAINTENANCE",
                s.release_channel()?,
                &clock.utc(),
            )?;
            tx.execute(
                "INSERT INTO confirmation VALUES(?1,?2,?3)",
                params![id, text(&action.history())?, clock.utc()],
            )
            .map_err(db)?;
            tx.execute(
                "INSERT INTO health9_migration VALUES(1,?1,?2,?3)",
                params![
                    id,
                    preview["grant_request"].as_str().ok_or_else(damaged)?,
                    seq
                ],
            )
            .map_err(db)?;
            install_erasure_guards(tx)?;
            tx.pragma_update(None, "user_version", HEALTH_STORAGE_SCHEMA)
                .map_err(db)?;
            open_authority(tx, &base)?;
            recovery::integrity(tx)
        });
        self.conn
            .execute_batch("PRAGMA legacy_alter_table=OFF")
            .map_err(db)?;
        result?;
        self.forget_health7();
        self.request_status(s, id, &clock.utc())
    }
}

type Members = BTreeMap<String, (String, Option<i64>)>;
#[derive(Default)]
struct Target {
    requests: Members,
    permissions: BTreeSet<String>,
    sources: BTreeSet<String>,
    observations: BTreeSet<String>,
}
fn ids(c: &Connection, sql: &str, key: &str) -> Result<BTreeSet<String>> {
    let mut q = c.prepare(sql).map_err(db)?;
    q.query_map([key], |r| r.get(0))
        .map_err(db)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db)
}
fn target(c: &Connection, connection: &str) -> Result<Target> {
    opaque(connection)?;
    let owned:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM connect_connection WHERE connection_id=?1 AND provider='OURA') AND NOT EXISTS(SELECT 1 FROM connect_connection WHERE connection_id=?1 AND provider!='OURA')",[connection],|r|r.get(0)).map_err(db)?;
    if !owned {
        return Err(Error::new("HEALTH9_CONNECTION"));
    }
    let mut target = Target::default();
    let mut q=c.prepare("SELECT j.job_id,j.kind,cast(json_extract(r.body,'$.data_revision') AS INTEGER),j.state,json_type(j.payload,'$.health7_binding') FROM job j LEFT JOIN provider_receipt r ON r.request_id=j.job_id WHERE j.kind IN ('PROVIDER_SYNC','PROVIDER_CHECK') AND json_extract(j.payload,'$.plan.connection_id')=?1").map_err(db)?;
    let mut rows = q.query([connection]).map_err(db)?;
    while let Some(r) = rows.next().map_err(db)? {
        let (req, kind, rev, state, binding): (
            String,
            String,
            Option<i64>,
            String,
            Option<String>,
        ) = (
            r.get(0).map_err(db)?,
            r.get(1).map_err(db)?,
            r.get(2).map_err(db)?,
            r.get(3).map_err(db)?,
            r.get(4).map_err(db)?,
        );
        if binding.as_deref() != Some("object")
            || state == "PENDING"
            || (kind == "PROVIDER_SYNC" && state == "COMMITTED") != rev.is_some()
        {
            return Err(Error::new("HEALTH9_TARGET_UNPROVEN"));
        }
        target.requests.insert(req, (kind, rev));
    }
    target.permissions = ids(
        c,
        "SELECT DISTINCT permission_id FROM provider_permission WHERE json_extract(body,'$.scope.connection_id')=?1",
        connection,
    )?;
    for p in &target.permissions {
        if !c.query_row("SELECT NOT EXISTS(SELECT 1 FROM provider_permission WHERE permission_id=?1 AND json_extract(body,'$.scope.connection_id')!=?2)",params![p,connection],|r|r.get::<_,bool>(0)).map_err(db)?{
            return Err(damaged());
        }
        for id in ids(
            c,
            "SELECT DISTINCT json_extract(body,'$.control_request') FROM provider_permission WHERE permission_id=?1 AND json_type(body,'$.control_request')='text'",
            p,
        )? {
            let (check,permission):(Option<String>,String)=c.query_row("SELECT json_extract(payload,'$.check_request'),json_extract(payload,'$.permission_id') FROM job WHERE job_id=?1 AND kind='PROVIDER_CONTROL'",[&id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
            if permission != *p || check.is_some_and(|k| !target.requests.contains_key(&k)) {
                return Err(damaged());
            }
            target
                .requests
                .insert(id, ("PROVIDER_CONTROL".into(), None));
        }
    }
    for (id, (kind, _)) in &target.requests {
        if kind == "PROVIDER_SYNC" {
            target.sources.extend(ids(
                c,
                "SELECT source_id FROM provider_page WHERE request_id=?1",
                id,
            )?);
        }
    }
    let mut q=c.prepare("SELECT DISTINCT observation_id,request_id,collection FROM provider_version WHERE connection_id=?1").map_err(db)?;
    let mut rows = q.query([connection]).map_err(db)?;
    while let Some(r) = rows.next().map_err(db)? {
        let (obs, req, collection): (String, String, String) = (
            r.get(0).map_err(db)?,
            r.get(1).map_err(db)?,
            r.get(2).map_err(db)?,
        );
        if !target.requests.contains_key(&req)
            || !matches!(collection.as_str(), "daily_activity" | "sleep")
        {
            return Err(damaged());
        }
        target.observations.insert(obs);
    }
    for obs in &target.observations {
        if !ids(
            c,
            "SELECT DISTINCT source_id FROM observation WHERE observation_id=?1",
            obs,
        )?
        .is_subset(&target.sources)
            || ids(
                c,
                "SELECT DISTINCT connection_id FROM provider_version WHERE observation_id=?1",
                obs,
            )? != BTreeSet::from([connection.to_owned()])
        {
            return Err(Error::new("HEALTH9_SHARED_RELATION"));
        }
    }
    for source in &target.sources {
        if !ids(
            c,
            "SELECT DISTINCT observation_id FROM observation WHERE source_id=?1",
            source,
        )?
        .is_subset(&target.observations)
            || !ids(
                c,
                "SELECT source_id FROM source WHERE replaces_source=?1",
                source,
            )?
            .is_empty()
        {
            return Err(Error::new("HEALTH9_SHARED_RELATION"));
        }
    }
    // Older mixed calculations and opaque filter scopes cannot be apportioned.
    if !target.sources.is_empty() {
        if one(c, "SELECT count(*) FROM job WHERE kind='COMPUTE'")? > 0 {
            return Err(Error::new("HEALTH9_SHARED_RELATION"));
        }
        let mut public_filters = BTreeSet::new();
        for (filter, effective) in [
            (json!({}), false),
            (json!({"metric":"ACTIVITY.STEPS"}), true),
            (json!({"metric":"SLEEP.PERIOD_DURATION"}), true),
        ] {
            public_filters.insert(canonical::digest("input/1",&json!({"format":"observation-query/1","offset":"0","filters":filter,"effective_only":effective}))?);
        }
        let mut q=c.prepare("SELECT DISTINCT scope FROM access_event WHERE operation='PAGE' AND length(scope)=64").map_err(db)?;
        for scope in q.query_map([], |r| r.get::<_, String>(0)).map_err(db)? {
            if !public_filters.contains(&scope.map_err(db)?) {
                return Err(Error::new("HEALTH9_SHARED_RELATION"));
            }
        }
    }
    Ok(target)
}
fn selection(c: &Connection, connection: &str, t: &Target) -> Result<Value> {
    let members = t
        .requests
        .iter()
        .map(|(id, (kind, rev))| json!([id, kind, rev.map(|r| r.to_string())]))
        .collect::<Vec<_>>();
    Ok(
        json!({"format":"PTDS-HEALTH7-ERASURE/1","connection":connection,"collections":["daily_activity","sleep"],
        "history":"ALL_WINDOWS_AND_REVISIONS","data_revision":revision(c)?.to_string(),
        "request_set":canonical::digest("input/1",&json!({"format":"HEALTH9-REQUEST-SET/1","members":members}))?}),
    )
}
fn work(
    c: &Connection,
    delete: &str,
    relation: &str,
    items: impl IntoIterator<Item = impl AsRef<str>>,
) -> Result<()> {
    let mut q = c
        .prepare("INSERT INTO health9_work VALUES(?1,?2,?3)")
        .map_err(db)?;
    for item in items {
        q.execute(params![delete, relation, item.as_ref()])
            .map_err(db)?;
    }
    Ok(())
}
pub(crate) fn check_available(c: &Connection, connection: &str) -> Result<()> {
    if ptds_app::host_contract::is_health_schema(recovery::storage_header(c)?) && c.query_row(
        "SELECT EXISTS(SELECT 1 FROM health9_erasure WHERE state!='ERASED' AND connection_id=?1)",
        [connection],|r|r.get::<_,bool>(0)).map_err(db)? {return Err(Error::new("HEALTH9_ERASURE_PENDING"));}
    Ok(())
}
fn secure_storage(c: &Connection) -> Result<()> {
    if one(c, "PRAGMA secure_delete")? != 1 || one(c, "PRAGMA temp_store")? != 2 {
        return Err(Error::new("HEALTH9_CLEANUP_UNAVAILABLE"));
    }
    Ok(())
}
fn view_path(root: &Path, generation: i64) -> PathBuf {
    root.join(format!("health9-view-{}.lock", generation.rem_euclid(2)))
}
fn view_lock(path: &Path, create: bool) -> Result<File> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    if create {
        match fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
        {
            Ok(f) => return Ok(f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(recovery::io(e)),
        }
    }
    recovery::regular(path)?;
    let f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(recovery::io)?;
    let before = fs::symlink_metadata(path).map_err(recovery::io)?;
    let held = f.metadata().map_err(recovery::io)?;
    if before.dev() != held.dev() || before.ino() != held.ino() {
        return Err(Error::new("HEALTH9_VIEW_BUSY"));
    }
    Ok(f)
}
// Cache-owning processes keep a shared lease for the generation they saw. A new
// reader after logical erasure uses the other slot; it cannot keep old pages alive.
pub(crate) fn view_generation(c: &Connection) -> Result<i64> {
    one(c, "SELECT count(*) FROM health9_erasure WHERE applied_seq IS NOT NULL")
}

type ViewerSlot = std::sync::Arc<std::sync::Mutex<Option<File>>>;
type ViewerMap = std::sync::Mutex<BTreeMap<PathBuf, ViewerSlot>>;

fn viewer_identity(path: &Path, registry: &ViewerMap, open: impl FnOnce(&Path) -> Result<File>) -> Result<(i64, i64)> {
    use std::os::unix::fs::MetadataExt;
    use std::sync::Arc;
    let busy = || Error::new("HEALTH9_VIEW_BUSY");
    let slot = registry.lock().map_err(|_| busy())?
        .entry(path.to_owned()).or_default().clone();
    let mut file = slot.lock().map_err(|_| busy())?;
    if file.is_none() {
        let initialize = || {
            let f = open(path)?;
            f.try_lock_shared().map_err(|_| busy())?;
            Ok(f)
        };
        match initialize() {
            Ok(f) => *file = Some(f),
            Err(e) => {
                // Keep the same slot for waiting readers. An unused failed initializer
                // must not accumulate entries for unrelated spaces.
                let mut map = registry.lock().map_err(|_| busy())?;
                if Arc::strong_count(&slot) == 2 && map.get(path).is_some_and(|s| Arc::ptr_eq(s, &slot)) {
                    map.remove(path);
                }
                return Err(e);
            }
        }
    }
    let held = file.as_ref().ok_or_else(busy)?.metadata().map_err(recovery::io)?;
    let current = fs::symlink_metadata(path).map_err(recovery::io)?;
    if current.dev() != held.dev() || current.ino() != held.ino() {
        return Err(busy());
    }
    Ok((held.dev() as i64, held.ino() as i64))
}
pub(crate) fn retain_viewer(c: &Connection, root: &Path) -> Result<(i64, i64)> {
    static VIEWERS: std::sync::OnceLock<ViewerMap> = std::sync::OnceLock::new();
    let path = view_path(root, view_generation(c)?);
    viewer_identity(&path, VIEWERS.get_or_init(Default::default), |path| view_lock(path, true))
}
impl Store {
    pub fn health9_erase_preview(&self, s: &Session, connection: &str) -> Result<Value> {
        crate::maintenance::VerifiedSnapshot::read(&self.conn, || self.erase_selection(s, connection))
            .map(|(selected, _)| selected)
    }
    fn erase_selection(&self, s: &Session, connection: &str) -> Result<Value> {
        let standing=self.standing_erasure_scope(s,connection)?;
        if self.scope.is_production() && !standing {
            return Err(Error::new("HEALTH9_OWNER_ERASURE_NOT_ADMITTED"));
        }
        self.context(s)?;
        if !ptds_app::host_contract::is_health_schema(recovery::storage_header(&self.conn)?) {
            return Err(Error::new("HEALTH9_UPGRADE_REQUIRED"));
        }
        self.verify_physical()?;
        secure_storage(&self.conn)?;
        controlled_copies(&self.scope, &self.root)?;
        check_available(&self.conn, connection)?;
        let t = target(&self.conn, connection)?;
        if t.requests.is_empty() {
            return Err(Error::new("HEALTH9_NO_HISTORY"));
        }
        selection(&self.conn, connection, &t)
    }
    pub fn health9_erase(
        &mut self,
        s: &Session,
        connection: &str,
        action: &mut Action,
        clock: &dyn Clock,
    ) -> Result<Value> {
        let scope = self.health9_erase_preview(s, connection)?;
        action.require_health_review(self.scope.is_production())?;
        action.verify_profile(&crate::retirement::profile(&self.conn)?)?;
        if action.operation() != "HEALTH7_ERASE" || action.payload()["scope"] != scope {
            return Err(Error::new("HEALTH9_SNAPSHOT_CHANGED"));
        }
        let ctx = self.context(s)?;
        action.consume(s, clock)?;
        let id = action.request();
        let members = target(&self.conn, connection)?
            .requests
            .into_keys()
            .collect();
        self.invalidate_health_selection(s, Some((connection, &members)), &clock.utc())?;
        self.transact_reserved(|tx|{
            check_context(tx,s,&ctx.space,&ctx.principal)?;
            check_available(tx,connection)?;
            crate::grants::request_unused(tx,id)?;
            if status(tx,id)?.is_some() {return Err(Error::new("REQUEST_CONFLICT"));}
            if selection(tx,connection,&target(tx,connection)?)?!=scope {return Err(Error::new("HEALTH9_SNAPSHOT_CHANGED"));}
            let seq=audit(tx,&ctx,"HEALTH7_ERASE_INTENT",id,"MAINTENANCE",s.release_channel()?,&clock.utc())?;
            tx.execute("INSERT INTO health9_erasure(request_id,recorded_at,state,connection_id,intent_seq,intent) VALUES(?1,?2,'INTENT',?3,?4,?5)",
                params![id,clock.utc(),connection,seq,text(&action.history())?]).map_err(db)?;
            Ok(())
        })?;
        self.health9_resume(s, id, clock)
    }
    pub fn health9_resume(&mut self, s: &Session, id: &str, clock: &dyn Clock) -> Result<Value> {
        opaque(id)?;
        let ctx = self.context(s)?;
        if !ptds_app::host_contract::is_health_schema(recovery::storage_header(&self.conn)?) {
            return Err(Error::new("HEALTH9_UPGRADE_REQUIRED"));
        }
        let state: Option<String> = self
            .conn
            .query_row(
                "SELECT state FROM health9_erasure WHERE request_id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        match state.as_deref() {
            Some("INTENT") => {
                let (lease, snapshot) = crate::maintenance::VerifiedSnapshot::read(&self.conn, || {
                    let connection: String = self.conn.query_row(
                        "SELECT connection_id FROM health9_erasure WHERE request_id=?1 AND state='INTENT'",
                        [id], |r| r.get(0)).map_err(db)?;
                    let standing = self.standing_erasure_scope(s, &connection)?;
                    if self.scope.is_production() && !standing {
                        return Err(Error::new("HEALTH9_OWNER_ERASURE_NOT_ADMITTED"));
                    }
                    controlled_copies(&self.scope, &self.root)?;
                    secure_storage(&self.conn)?;
                    retain_viewer(&self.conn, &self.root)
                })?;
                let scope = self.scope.clone();
                let root = self.root.clone();
                self.transact_reserved(|tx| {
                    check_context(tx, s, &ctx.space, &ctx.principal)?;
                    controlled_copies(&scope, &root)?;
                    secure_storage(tx)?;
                    if retain_viewer(tx, &root)? != lease { return Err(Error::new("HEALTH9_VIEW_BUSY")); }
                    let originals = snapshot.enter(tx, "HEALTH9_SNAPSHOT_CHANGED")?;
                    apply(tx, &ctx, id, &clock.utc(), lease)?;
                    originals.finish(tx)
                })?;
            }
            Some("CLEANUP_PENDING") => {
                self.verify_physical()?;
                secure_storage(&self.conn)?;
                // While the old view/reader or a controlled copy still exists the
                // durable state remains pending, even if the content query is empty.
                if controlled_copies(&self.scope, &self.root).is_ok() {
                    use std::os::unix::fs::MetadataExt;
                    let previous = one(
                        &self.conn,
                        "SELECT count(*)-1 FROM health9_erasure WHERE applied_seq IS NOT NULL",
                    )?;
                    let lease = view_lock(&view_path(&self.root, previous), false)?;
                    let held = lease.metadata().map_err(recovery::io)?;
                    let expected:(i64,i64)=self.conn.query_row("SELECT view_device,view_inode FROM health9_erasure WHERE request_id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
                    if expected == (held.dev() as i64, held.ino() as i64)
                        && lease.try_lock().is_ok()
                    {
                        let (busy, frames, done): (i64, i64, i64) = self
                            .conn
                            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
                                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                            })
                            .map_err(db)?;
                        let wal = self.root.join("space.sqlite3-wal");
                        let cleared = match fs::symlink_metadata(&wal) {
                            Ok(m) => m.is_file() && !m.file_type().is_symlink() && m.len() == 0,
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
                            _ => false,
                        };
                        if (busy, frames, done) == (0, 0, 0) && cleared {
                            self.transact_reserved(|tx|{
                                let seq=audit(tx,&ctx,"HEALTH7_ERASE_DONE",id,"MAINTENANCE",s.release_channel()?,&clock.utc())?;
                                if tx.execute("UPDATE health9_erasure SET state='ERASED',finished_seq=?2,connection_id=NULL,view_device=NULL,view_inode=NULL WHERE request_id=?1 AND state='CLEANUP_PENDING'",params![id,seq]).map_err(db)?!=1{return Err(damaged());}
                                Ok(())
                            })?;
                        }
                    }
                }
            }
            Some("ERASED") => {}
            _ => return Err(Error::new("REQUEST_UNKNOWN")),
        }
        self.request_status(s, id, &clock.utc())
    }
}

fn apply(
    tx: &Transaction<'_>,
    ctx: &Context,
    id: &str,
    utc: &str,
    lease: (i64, i64),
) -> Result<()> {
    let (connection,raw):(String,String)=tx.query_row("SELECT connection_id,intent FROM health9_erasure WHERE request_id=?1 AND state='INTENT'",[id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db)?;
    let history = decode(&raw)?;
    check_action(tx, &history, "HEALTH7_ERASE", id)?;
    let current = target(tx, &connection)?;
    let mut rebound = selection(tx, &connection, &current)?;
    // The snapshot was checked when this intent was committed. Unrelated later
    // revisions do not change the exact membership this request can erase.
    rebound["data_revision"] = history["payload"]["scope"]["data_revision"].clone();
    if rebound != history["payload"]["scope"] {
        return Err(Error::new("HEALTH9_SNAPSHOT_CHANGED"));
    }
    tx.execute(
        "UPDATE health9_erasure SET state='APPLYING' WHERE request_id=?1",
        [id],
    )
    .map_err(db)?;
    crate::day_receipts::erase_oura(tx,&connection)?;
    work(tx, id, "request", current.requests.keys())?;
    work(tx, id, "permission", &current.permissions)?;
    work(tx, id, "source", &current.sources)?;
    work(tx, id, "observation", &current.observations)?;
    for (old, (kind, rev)) in &current.requests {
        let seq = audit(
            tx,
            ctx,
            "HEALTH7_ERASE_LINK",
            &format!("{id}/{old}"),
            "MAINTENANCE",
            "LOCAL_CONTROL",
            utc,
        )?;
        tx.execute(
            "INSERT INTO health9_erased_request VALUES(?1,?2,?3,?4,?5)",
            params![old, id, kind, rev, seq],
        )
        .map_err(db)?;
    }
    // A single DELETE statement removes whole observation revision chains. Shared,
    // corrected, or otherwise unproven rows were rejected before entering APPLYING.
    for (table, key, relation) in [
        ("provider_version", "observation_id", "observation"),
        ("provider_page", "source_id", "source"),
        ("provider_receipt", "request_id", "request"),
        ("provider_permission", "permission_id", "permission"),
        ("observation", "observation_id", "observation"),
        ("source", "source_id", "source"),
        ("confirmation", "request_id", "request"),
        ("job", "job_id", "request"),
    ] {
        tx.execute(&format!("DELETE FROM {table} WHERE {key} IN (SELECT object_id FROM health9_work WHERE erasure_id=?1 AND relation=?2)"),params![id,relation]).map_err(db)?;
    }
    tx.execute("UPDATE access_event SET scope=?1 WHERE scope IN (SELECT object_id FROM health9_work WHERE erasure_id=?1 AND relation IN ('source','observation'))",[id]).map_err(db)?;
    tx.execute("UPDATE space SET version_count=(SELECT count(*) FROM observation),raw_bytes=(SELECT coalesce(sum(byte_length),0) FROM source),history_dirty=1",[]).map_err(db)?;
    tx.execute("DELETE FROM health9_work WHERE erasure_id=?1", [id])
        .map_err(db)?;
    let seq = audit(
        tx,
        ctx,
        "HEALTH7_ERASE_APPLIED",
        id,
        "MAINTENANCE",
        "LOCAL_CONTROL",
        utc,
    )?;
    tx.execute("UPDATE health9_erasure SET state='CLEANUP_PENDING',applied_seq=?2,intent=NULL,view_device=?3,view_inode=?4 WHERE request_id=?1 AND state='APPLYING'",params![id,seq,lease.0,lease.1]).map_err(db)?;
    Ok(())
}
pub(crate) fn status(c: &Connection, id: &str) -> Result<Option<Value>> {
    if !ptds_app::host_contract::is_health_schema(recovery::storage_header(c)?) {
        return Ok(None);
    }
    let guarded=c.prepare("SELECT 1 FROM health9_erasure WHERE request_id=?1
      UNION ALL SELECT 1 FROM health9_erased_request WHERE old_id=?1
      UNION ALL SELECT 1 FROM health9_migration WHERE request_id=?1
      UNION ALL SELECT 1 FROM access_event WHERE operation='HEALTH7_ERASE_LINK' AND substr(scope,34)=?1 LIMIT 1")
        .map_err(db)?.exists([id]).map_err(db)?;
    if !guarded {
        return Ok(None);
    }
    recovery::integrity(c)?;
    if let Some((delete, kind)) = c
        .query_row(
            "SELECT erasure_id,kind FROM health9_erased_request WHERE old_id=?1",
            [id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(db)?
    {
        return Ok(Some(
            json!({"request_id":id,"kind":kind,"state":"ERASED","erasure_request":delete,"durability":"PERSISTED"}),
        ));
    }
    if let Some(state) = c
        .query_row(
            "SELECT state FROM health9_erasure WHERE request_id=?1",
            [id],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db)?
    {
        return Ok(Some(
            json!({"request_id":id,"kind":"HEALTH7_ERASE","state":state,"durability":"PERSISTED"}),
        ));
    }
    if c.prepare("SELECT 1 FROM health9_migration WHERE request_id=?1")
        .map_err(db)?
        .exists([id])
        .map_err(db)?
    {
        return Ok(Some(
            json!({"request_id":id,"kind":"HEALTH7_UPGRADE","state":"COMMITTED","schema":HEALTH_STORAGE_SCHEMA}),
        ));
    }
    Ok(None)
}
impl Store {
    pub fn health9_connections(&mut self, s: &Session, utc: &str) -> Result<Vec<String>> {
        self.audited_control(s,"HEALTH9_CONNECTIONS","CURRENT_SPACE",utc,|c|{
            if !ptds_app::host_contract::is_health_schema(recovery::storage_header(c)?){return Ok(Vec::new());}
            let mut q=c.prepare("SELECT DISTINCT k.connection_id FROM connect_connection k JOIN job j
                ON json_extract(j.payload,'$.plan.connection_id')=k.connection_id WHERE k.provider='OURA'
                AND j.kind IN ('PROVIDER_CHECK','PROVIDER_SYNC') AND json_type(j.payload,'$.health7_binding')='object'
                ORDER BY k.connection_id").map_err(db)?;
            q.query_map([],|r|r.get(0)).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)
        })
    }
    pub fn health9_latest_erasure(&mut self, s: &Session, utc: &str) -> Result<Option<Value>> {
        self.audited_control(s,"HEALTH9_ERASE_STATUS","CURRENT_SPACE",utc,|c|{
            if !ptds_app::host_contract::is_health_schema(recovery::storage_header(c)?){return Ok(None);}
            let id:Option<String>=c.query_row("SELECT request_id FROM health9_erasure ORDER BY intent_seq DESC LIMIT 1",[],|r|r.get(0)).optional().map_err(db)?;
            let Some(id)=id else{return Ok(None)};
            let mut result=status(c,&id)?.ok_or_else(damaged)?;
            let old:Option<String>=c.query_row("SELECT old_id FROM health9_erased_request WHERE erasure_id=?1
                AND kind='PROVIDER_SYNC' AND data_revision IS NOT NULL ORDER BY data_revision DESC LIMIT 1",[&id],|r|r.get(0)).optional().map_err(db)?;
            if let Some(old)=old{result["last_erased_save"]=status(c,&old)?.ok_or_else(damaged)?;}
            Ok(Some(result))
        })
    }
}
pub(crate) fn claim_event(
    c: &Connection,
    seq: i64,
    op: &str,
    scope: &str,
    claimed: &mut BTreeSet<i64>,
) -> Result<()> {
    if !c.prepare("SELECT 1 FROM access_event WHERE seq=?1 AND operation=?2 AND scope=?3 AND class='MAINTENANCE'
        AND decision='RELEASE_INTENT' AND actor=(SELECT principal_id FROM space) AND branch_snapshot=(SELECT branch_id FROM space)").map_err(db)?
        .exists(params![seq,op,scope]).map_err(db)? || !claimed.insert(seq){return Err(damaged());}
    Ok(())
}
pub(crate) fn verify(
    c: &Connection,
    used: &mut BTreeSet<String>,
    claimed: &mut BTreeSet<i64>,
    revisions: &mut BTreeSet<i64>,
) -> Result<()> {
    if !ptds_app::host_contract::is_health_schema(recovery::storage_header(c)?) {
        return Ok(());
    }
    if recovery::storage_header(c)? == ptds_app::host_contract::WHOOP_FIRST_SCHEMA {
        ensure_empty(c, "SELECT 1 FROM health9_migration LIMIT 1")?;
    } else {
        let (upgrade, grant, seq, history, job) = migration(c)?;
        check_action(c, &history, "HEALTH7_UPGRADE", &upgrade)?;
        if history["payload"]["scope"]["grant_request"] != grant
            || job["health7"]["operation"] != "HEALTH7_INSTALL"
            || !used.insert(upgrade.clone())
        {
            return Err(damaged());
        }
        claim_event(c, seq, "HEALTH7_UPGRADE", &upgrade, claimed)?;
    }
    ensure_empty(c, "SELECT 1 FROM health9_work LIMIT 1")?;
    ensure_empty(c,"SELECT 1 FROM health9_erased_request t WHERE EXISTS(SELECT 1 FROM job WHERE job_id=t.old_id)
        OR EXISTS(SELECT 1 FROM confirmation WHERE request_id=t.old_id) OR EXISTS(SELECT 1 FROM provider_receipt WHERE request_id=t.old_id)
        OR EXISTS(SELECT 1 FROM provider_permission WHERE permission_id=t.old_id)")?;
    let mut q=c.prepare("SELECT request_id,state,intent,intent_seq,applied_seq,finished_seq FROM health9_erasure").map_err(db)?;
    let mut rows = q.query([]).map_err(db)?;
    while let Some(r) = rows.next().map_err(db)? {
        let (id, state, intent, seq, applied, done): (
            String,
            String,
            Option<String>,
            i64,
            Option<i64>,
            Option<i64>,
        ) = (
            r.get(0).map_err(db)?,
            r.get(1).map_err(db)?,
            r.get(2).map_err(db)?,
            r.get(3).map_err(db)?,
            r.get(4).map_err(db)?,
            r.get(5).map_err(db)?,
        );
        opaque(&id)?;
        claim_event(c, seq, "HEALTH7_ERASE_INTENT", &id, claimed)?;
        if state == "INTENT" {
            let h = decode(&intent.ok_or_else(damaged)?)?;
            check_action(c, &h, "HEALTH7_ERASE", &id)?;
            if c.prepare("SELECT 1 FROM health9_erased_request WHERE erasure_id=?1")
                .map_err(db)?
                .exists([&id])
                .map_err(db)?
            {
                return Err(damaged());
            }
            continue;
        }
        if !matches!(state.as_str(), "CLEANUP_PENDING" | "ERASED") {
            return Err(damaged());
        }
        let applied = applied.ok_or_else(damaged)?;
        if applied <= seq {
            return Err(damaged());
        }
        claim_event(c, applied, "HEALTH7_ERASE_APPLIED", &id, claimed)?;
        if let Some(done) = done {
            if done <= applied {
                return Err(damaged());
            }
            claim_event(c, done, "HEALTH7_ERASE_DONE", &id, claimed)?;
        }
        if !c
            .prepare("SELECT 1 FROM health9_erased_request WHERE erasure_id=?1")
            .map_err(db)?
            .exists([&id])
            .map_err(db)?
        {
            return Err(damaged());
        }
        let mut q=c.prepare("SELECT old_id,kind,data_revision,link_seq FROM health9_erased_request WHERE erasure_id=?1").map_err(db)?;
        let mut members = q.query([&id]).map_err(db)?;
        while let Some(m) = members.next().map_err(db)? {
            let (old, kind, rev, link): (String, String, Option<i64>, i64) = (
                m.get(0).map_err(db)?,
                m.get(1).map_err(db)?,
                m.get(2).map_err(db)?,
                m.get(3).map_err(db)?,
            );
            opaque(&old)?;
            if !(seq < link && link < applied) {
                return Err(damaged());
            }
            claim_event(
                c,
                link,
                "HEALTH7_ERASE_LINK",
                &format!("{id}/{old}"),
                claimed,
            )?;
            let primary = match kind.as_str() {
                "PROVIDER_SYNC" => "PROVIDER_INTENT",
                "PROVIDER_CHECK" => "PROVIDER_CHECK",
                "PROVIDER_CONTROL" => "PROVIDER_CONTROL",
                _ => return Err(damaged()),
            };
            let mut audit=c.prepare("SELECT seq,operation,snapshot FROM access_event WHERE scope=?1 AND operation IN
                ('PROVIDER_INTENT','PROVIDER_COMMIT','PROVIDER_TERMINAL','PROVIDER_CONTROL','PROVIDER_PERMISSION','PROVIDER_CHECK','HEALTH7_CHECK_RESULT')").map_err(db)?;
            let mut events = audit.query([&old]).map_err(db)?;
            let (mut primaries, mut commits) = (0, 0);
            while let Some(e) = events.next().map_err(db)? {
                let (n, op, snapshot): (i64, String, i64) = (
                    e.get(0).map_err(db)?,
                    e.get(1).map_err(db)?,
                    e.get(2).map_err(db)?,
                );
                if n >= link || !claimed.insert(n) {
                    return Err(damaged());
                }
                if op == primary {
                    primaries += 1;
                    continue;
                }
                match (kind.as_str(), op.as_str()) {
                    ("PROVIDER_SYNC", "PROVIDER_COMMIT")
                        if rev == Some(snapshot) && revisions.insert(snapshot) =>
                    {
                        commits += 1
                    }
                    ("PROVIDER_SYNC" | "PROVIDER_CHECK", "PROVIDER_TERMINAL")
                    | ("PROVIDER_CHECK", "HEALTH7_CHECK_RESULT")
                    | ("PROVIDER_CONTROL", "PROVIDER_PERMISSION") => {}
                    _ => return Err(damaged()),
                }
            }
            if primaries != 1 || commits != i32::from(rev.is_some()) {
                return Err(damaged());
            }
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod viewer_tests {
    use super::*;
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    #[test]
    fn failed_slot_initialization_allows_waiter_and_independent_space() {
        let root = PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap());
        let slots = Arc::new(ViewerMap::default());
        let a = root.join("viewer-a");
        let b = root.join("viewer-b");
        let (entered, started) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        std::thread::scope(|scope| {
            let (held_path, held_slots) = (&a, &slots);
            let holder = scope.spawn(move || viewer_identity(held_path, held_slots, |_| {
                entered.send(()).unwrap();
                resume.recv_timeout(Duration::from_secs(5)).unwrap();
                Err(Error::new("HEALTH9_VIEW_BUSY"))
            }));
            started.recv_timeout(Duration::from_secs(5)).unwrap();
            let waiting = scope.spawn(|| viewer_identity(&a, &slots, |p| view_lock(p,true)));
            assert!(viewer_identity(&b, &slots, |p| view_lock(p,true)).is_ok());
            release.send(()).unwrap();
            assert_eq!(holder.join().unwrap().unwrap_err().code, "HEALTH9_VIEW_BUSY");
            let first = waiting.join().unwrap().unwrap();
            assert_eq!(first, viewer_identity(&a, &slots, |_| panic!("must reuse valid slot")).unwrap());
            std::fs::rename(&a, root.join("previous-inode")).unwrap();
            drop(view_lock(&a,true).unwrap());
            assert_eq!(viewer_identity(&a, &slots, |_| panic!("must retain the old lease")).unwrap_err().code,
                       "HEALTH9_VIEW_BUSY");
        });
    }
}
