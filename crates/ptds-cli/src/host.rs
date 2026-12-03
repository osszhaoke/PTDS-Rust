use crate::{
    files,
    terminal::{self, Control, Envelope, Terminal},
};
use ptds_app::{
    Error, Result, canonical,
    commands::Session,
    ports::{Clock, Ids, PackageSink},
};
use ptds_sqlite::Store;
use serde_json::{Value, json};
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering, mpsc},
    time::{Duration, Instant},
};
pub(crate) struct HostClock(pub(crate) Instant);
impl Clock for HostClock {
    fn millis(&self) -> u64 {
        self.0.elapsed().as_millis().min(u64::MAX as u128) as u64
    }
    fn utc(&self) -> String {
        ptds_app::time_profile::utc_now()
    }
}
pub(crate) struct RandomIds;
impl Ids for RandomIds {
    fn next(&self) -> Result<String> {
        let mut b = [0u8; 16];
        getrandom::fill(&mut b).map_err(|_| Error::new("RANDOM_UNAVAILABLE"))?;
        Ok(b.iter().map(|x| format!("{x:02x}")).collect())
    }
}
use ptds_sqlite::export::ExportRead as View;
fn label_path(scope: &ptds_sqlite::HostStorageScope, kind: &str, label: &str) -> Result<PathBuf> {
    scope.target(kind, label)
}
fn space_path(scope: &ptds_sqlite::HostStorageScope, path: &Path) -> Result<()> {
    scope.category(path, "spaces", true)
}
fn emit_error(e: &Error, request: Option<&str>) -> Result<()> {
    let unknown = matches!(e.code, "UNKNOWN" | "DELIVERY_UNKNOWN");
    terminal::json(
        &json!({"event":"ERROR","code":e.code,"stage":"COMMAND","commit_status":if unknown{"UNKNOWN"}else{"NOT_COMMITTED_OR_READ_REJECTED"},"retry_action":if unknown{"QUERY_ORIGINAL_REQUEST_AFTER_REOPEN"}else{"REVIEW_AND_CONFIRM_AGAIN"},"request_id":request,"record":e.record.map(|n|n.to_string()),"byte_start":e.byte_start.map(|n|n.to_string()),"physical_line":e.physical_line.map(|n|n.to_string())}),
    )
}
fn preview(s: &Session, id: &str, offset: usize, clock: &dyn Clock) -> Result<()> {
    let p = s.get(id, clock)?;
    if offset > p.candidate.rows.len() {
        return Err(Error::new("INVALID_PAGE"));
    }
    let rows = p
        .candidate
        .rows
        .iter()
        .skip(offset)
        .take(200)
        .map(|row| {
            let mut v = canonical::value(row)?;
            let definitions = ptds_app::definitions()?;
            let def = definitions
                .iter()
                .find(|d| d.metric_id == row.metric_id)
                .ok_or_else(|| Error::new("UNKNOWN_METRIC"))?;
            let one = row.observation(row.ordinal.clone(), 1)?;
            let result =
                ptds_core::selection::calculate(&def.validate()?, &[one], None, &|| false)?;
            v["conversion_preview"] = match result.result {
                ptds_core::model::ResultValue::Exact { value, rounded } => {
                    json!({"value":value.canonical(),"unit":def.to_unit,"rounded":rounded})
                }
                _ => Value::Null,
            };
            Ok(v)
        })
        .collect::<Result<Vec<_>>>()?;
    terminal::json(
        &json!({"event":"PREVIEW","preview_id":id,"source_id":p.source,"request_id":p.request,"nature":"SYNTHETIC","total":p.candidate.rows.len().to_string(),"selected":p.selected.len().to_string(),"excluded":(p.candidate.rows.len()-p.selected.len()).to_string(),"gaps":p.candidate.locations.iter().filter(|l|matches!(l,ptds_app::source::Locator::CsvRecord{span} if span.kind=="GAP")).count().to_string(),"entire_original_retained":true,"offset":offset.to_string(),"next_offset":if offset+rows.len()<p.candidate.rows.len(){Some((offset+rows.len()).to_string())}else{None},"rows":rows,"digest":p.digest}),
    )
}
struct Host {
    store: Store,
    session: Session,
    last_preview: Option<String>,
    clock: HostClock,
    replay: crate::replay::Replay,
    oura: crate::oura::Ingest,
}
impl Host {
    fn command(
        &mut self,
        line: &str,
        input: &mpsc::Receiver<Envelope>,
        control: Arc<Control>,
        generation: u64,
    ) -> Result<()> {
        let (command, rest) = line.split_once(' ').unwrap_or((line, ""));
        let args: Vec<&str> = rest.split_whitespace().collect();
        let cancel = || control.cancelled(generation);
        let mut review = Terminal {
            input,
            control: control.clone(),
            generation,
        };
        match command {
            "oura-start" if args.len() == 3 => terminal::json(&self.oura.start(
                &mut self.store,
                &self.session,
                ptds_app::provider_api::Window {
                    start_day: args[0].into(),
                    end_day: args[1].into(),
                    last_completed_vendor_day: args[2].into(),
                },
                &mut review,
                &RandomIds,
                &self.clock,
            )?),
            "oura-status" => terminal::json(&self.oura.status()),
            "oura-query" => terminal::json(&self.oura.query(
                &mut self.store,
                &self.session,
                &self.clock,
            )?),
            "oura-pause" | "oura-resume" | "oura-revoke" | "oura-disconnect" if rest.is_empty() => {
                let op = match command {
                    "oura-pause" => "GRANT_PAUSE",
                    "oura-resume" => "GRANT_RESUME",
                    "oura-revoke" => "GRANT_REVOKE",
                    _ => "GRANT_DISCONNECT",
                };
                terminal::json(&self.oura.change(
                    &mut self.store,
                    &self.session,
                    op,
                    &mut review,
                    &RandomIds,
                    &self.clock,
                )?)
            }
            "oura-sync" => {
                let bytes = files::read_manifest(Path::new(rest), &cancel)?;
                let mut fixture = crate::oura::Fixture::parse(&bytes)?;
                terminal::json(&self.oura.sync(
                    &mut self.store,
                    &self.session,
                    &mut fixture,
                    &RandomIds,
                    &self.clock,
                    &cancel,
                )?)
            }

            "grant-start" => self.replay.start(
                &mut self.store,
                &self.session,
                &args,
                &mut review,
                &self.clock,
                &control,
            ),
            "grant-status" if args.len() <= 1 => self.replay.status(
                &mut self.store,
                &self.session,
                args.first().copied(),
                &self.clock,
            ),
            "grant-pause" | "grant-resume" | "grant-revoke" | "grant-disconnect"
                if rest.is_empty() =>
            {
                let op = match command {
                    "grant-pause" => "GRANT_PAUSE",
                    "grant-resume" => "GRANT_RESUME",
                    "grant-revoke" => "GRANT_REVOKE",
                    _ => "GRANT_DISCONNECT",
                };
                self.replay.change(
                    &mut self.store,
                    &self.session,
                    op,
                    &mut review,
                    &self.clock,
                    &control,
                )
            }
            "replay" => self.replay.run(
                &mut self.store,
                &self.session,
                Path::new(rest),
                &self.clock,
                control,
                generation,
            ),
            "help" => terminal::line(
                "oura-start <start-day> <end-day> <vendor-last-completed-day> | oura-sync <synthetic-fixture> | oura-query | oura-status | oura-pause | oura-resume | oura-revoke | oura-disconnect | grant-start <duration-ms> <max-events> <max-raw-bytes> | grant-status [id] | grant-pause | grant-resume | grant-revoke | grant-disconnect | replay <synthetic-event-lines> | import <absolute CSV path> | preview [offset] | select <ordinals comma separated> | save | page [offset] | source <id> | receipt <id> | compute [observation_id] | result | correct <id> <revision> <CSV path> | retract <id> <revision> | export-json <name> | export-csv <name> [complete-json-package] | backup <name> | revoke | cancel | quit",
            ),
            "status" => terminal::json(
                &json!({"event":"STATUS","state":"READY","scope":"SYNTHETIC_ONLY","human":"NOT_RUN"}),
            ),
            "import" => {
                let bytes = files::read_csv(Path::new(rest), &cancel)?;
                let id = self
                    .session
                    .preview(bytes, &RandomIds, &self.clock, &cancel)?;
                self.last_preview = Some(id.clone());
                preview(&self.session, &id, 0, &self.clock)
            }
            "preview" => {
                let offset = if rest.is_empty() {
                    0
                } else {
                    rest.parse().map_err(|_| Error::new("INVALID_PAGE"))?
                };
                preview(
                    &self.session,
                    self.last_preview
                        .as_deref()
                        .ok_or_else(|| Error::new("PREVIEW_UNKNOWN"))?,
                    offset,
                    &self.clock,
                )
            }
            "select" => {
                let selected = rest
                    .split(',')
                    .map(|s| {
                        s.parse::<u64>()
                            .map_err(|_| Error::new("INVALID_SELECTION"))
                    })
                    .collect::<Result<Vec<_>>>()?;
                let id = self
                    .last_preview
                    .as_deref()
                    .ok_or_else(|| Error::new("PREVIEW_UNKNOWN"))?;
                self.session.select(id, selected, &self.clock)?;
                preview(&self.session, id, 0, &self.clock)
            }
            "save" if rest.is_empty() => {
                let id = self
                    .last_preview
                    .clone()
                    .ok_or_else(|| Error::new("PREVIEW_UNKNOWN"))?;
                let mut save = self.session.prepare_save(&id, &mut review, &self.clock)?;
                let request = save.request().to_owned();
                match self
                    .store
                    .save(&self.session, &mut save, &self.clock, &cancel)
                {
                    Ok(receipt) => {
                        self.session.cancel_preview(&id)?;
                        self.last_preview = None;
                        terminal::json(
                            &json!({"event":"SAVED","receipt":receipt,"confirmation_origin":"INTERACTIVE_UNVERIFIED","human":"NOT_RUN"}),
                        )
                    }
                    Err(e) => emit_error(&e, Some(&request)),
                }
            }
            "page" => {
                let offset = if rest.is_empty() {
                    0
                } else {
                    rest.parse().map_err(|_| Error::new("INVALID_PAGE"))?
                };
                let rows = self.store.page(&self.session, offset, &self.clock.utc())?;
                terminal::json(&json!({"event":"PAGE","offset":offset.to_string(),"rows":rows}))
            }
            "source" if args.len() == 1 => {
                let source = self
                    .store
                    .source(&self.session, args[0], &self.clock.utc())?;
                let original = if source.metadata["source_kind"] == "IMAGE_OCR" {
                    None
                } else {
                    source
                        .original
                        .as_ref()
                        .map(|b| {
                            String::from_utf8(b.clone())
                                .map_err(|_| Error::new("SOURCE_INTEGRITY_ERROR"))
                        })
                        .transpose()?
                };
                let original_base64 = source.original.as_deref().map(crate::framing::base64);
                terminal::json(
                    &json!({"event":"SOURCE","metadata":source.metadata,"original_utf8":original,"original_base64":original_base64}),
                )
            }
            "receipt" if args.len() == 1 => {
                if args[0].len() != 32
                    || !args[0]
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    return Err(Error::new("INVALID_ID"));
                }
                match self
                    .store
                    .request_status(&self.session, args[0], &self.clock.utc())
                {
                    Ok(mut status) => {
                        status["event"] = json!("RECEIPT");
                        terminal::json(&status)
                    }
                    Err(e) => terminal::json(
                        &json!({"event":"ERROR","request_id":args[0],"state":"UNKNOWN","code":e.code,"retry_action":"QUERY_ORIGINAL_REQUEST_AFTER_REOPEN"}),
                    ),
                }
            }
            "compute" if args.len() <= 1 => {
                let snapshot = self.store.capture(
                    &self.session,
                    args.first().map(|s| (*s).to_owned()),
                    &RandomIds,
                    &self.clock,
                )?;
                let job = snapshot.job_id.clone();
                let worker_snapshot = snapshot.clone();
                let worker_control = control.clone();
                let started = Instant::now();
                let worker = std::thread::spawn(move || {
                    ptds_app::compute::calculate(&worker_snapshot, &|| {
                        worker_control.cancelled(generation)
                            || started.elapsed() > Duration::from_secs(2)
                    })
                });
                let computed = worker.join().map_err(|_| Error::new("WORKER_FAILED"))?;
                match computed {
                    Ok(run) => {
                        let run = self.store.publish(&self.session, &snapshot, run, &cancel)?;
                        terminal::json(
                            &json!({"event":"COMPUTED","status":run.status,"job_id":run.job_id,"groups":run.results.len().to_string()}),
                        )
                    }
                    Err(e) => {
                        self.store.finish_job(
                            &job,
                            if e.code == "CANCELLED" {
                                "CANCELLED"
                            } else {
                                "FAILED"
                            },
                        )?;
                        Err(e)
                    }
                }
            }
            "result" => {
                let offset = if rest.is_empty() {
                    0
                } else {
                    rest.parse().map_err(|_| Error::new("INVALID_PAGE"))?
                };
                let run = self
                    .store
                    .result_page(&self.session, offset, &self.clock.utc())?;
                terminal::json(&json!({"event":"RESULT","run":run}))
            }
            "retract" if args.len() == 2 => {
                let mut action = self.session.prepare_action(
                    "RETRACT",
                    json!({"observation_id":args[0],"expected_revision":args[1]}),
                    &mut review,
                    &RandomIds,
                    &self.clock,
                )?;
                let receipt = self
                    .store
                    .amend(&self.session, &mut action, &self.clock, &cancel)?;
                terminal::json(&json!({"event":"RETRACTED","receipt":receipt}))
            }
            "correct" if args.len() >= 3 => {
                let mut pieces = rest.splitn(3, ' ');
                let id = pieces.next().ok_or_else(|| Error::new("INVALID_COMMAND"))?;
                let revision = pieces.next().ok_or_else(|| Error::new("INVALID_COMMAND"))?;
                let path = pieces.next().ok_or_else(|| Error::new("INVALID_COMMAND"))?;
                let bytes = files::read_csv(Path::new(path), &cancel)?;
                let parsed =
                    ptds_app::csv_input::parse(bytes.clone(), &ptds_app::definitions()?, &cancel)?;
                if parsed.rows.len() != 1 {
                    return Err(Error::new("INVALID_INPUT"));
                }
                let mut action=self.session.prepare_action("CORRECT",json!({"observation_id":id,"expected_revision":revision,"replacement_csv":String::from_utf8(bytes).map_err(|_|Error::new("INVALID_UTF8"))?}),&mut review,&RandomIds,&self.clock)?;
                let receipt = self
                    .store
                    .amend(&self.session, &mut action, &self.clock, &cancel)?;
                terminal::json(&json!({"event":"CORRECTED","receipt":receipt}))
            }
            "export-json" | "export-csv" | "backup"
                if args.len() == 1 || (command == "export-csv" && args.len() == 2) =>
            {
                let format = match command {
                    "export-json" => "EXPORT_JSON",
                    "export-csv" => "EXPORT_CSV",
                    _ => "BACKUP",
                };
                let target = label_path(
                    self.store.scope(),
                    if command == "backup" {
                        "backups"
                    } else {
                        "exports"
                    },
                    args[0],
                )?;
                let revision = self.store.revision_for_confirmation()?;
                let related_json = if args.len() == 2 {
                    let package = label_path(self.store.scope(), "exports", args[1])?;
                    let bytes = files::read_manifest(&package.join("manifest.json"), &cancel)?;
                    let manifest = canonical::parse(&bytes)?;
                    if manifest["format"]
                        != ptds_app::export::format_label(
                            "EXPORT_JSON",
                            &ptds_app::host_contract::STORAGE_SCHEMA.to_string(),
                        )?
                        || manifest["space_id"] != self.store.identity().0
                        || manifest["data_revision"] != revision
                    {
                        return Err(Error::new("PACKAGE_SCOPE_MISMATCH"));
                    }
                    Some(canonical::digest("export/1", &manifest)?)
                } else {
                    None
                };
                let mut action=self.session.prepare_action(format,json!({"scope":"COMPLETE_SPACE","data_revision":revision,"history_revision":self.store.history_for_confirmation()?,"complete_json_manifest_digest":related_json,"target":target.to_str().ok_or_else(||Error::new("PATH_NOT_ADMITTED"))?,"disclosure":if command=="export-csv"{"LIMITED_PROJECTION_NOT_BACKUP"}else{"FULL_SPACE_WITH_ORIGINALS"}}),&mut review,&RandomIds,&self.clock)?;
                let m = match self
                    .store
                    .begin_maintenance(&self.session, &mut action, &self.clock)
                {
                    Ok(m) => m,
                    Err(e) => return emit_error(&e, Some(action.request())),
                };
                let outcome: Result<String> = (|| {
                    let mut sink =
                        files::Staging::new(self.store.scope().clone(), &target, m.id())?;
                    let manifest = if format == "BACKUP" {
                        let manifest = self.store.backup_encrypted(
                            &m,
                            &sink.directory,
                            &cancel,
                            &crate::oura_credentials::synthetic_recovery_key()?,
                        )?;
                        sink.start("manifest.json")?;
                        sink.write(&canonical::bytes(&manifest)?)?;
                        sink.finish()?;
                        manifest
                    } else {
                        let mut view = View {
                            store: &self.store,
                            maintenance: &m,
                        };
                        ptds_app::export::package(
                            &mut view,
                            &mut sink,
                            m.id(),
                            format,
                            related_json.as_deref(),
                            &cancel,
                        )?
                    };
                    self.store.maintenance_metadata(&m)?;
                    let hash = canonical::digest("export/1", &manifest)?;
                    sink.publish(&manifest, &cancel, &mut |rename| {
                        control.release(generation, || {
                            self.store.maintenance_metadata(&m)?;
                            rename()
                        })
                    })?;
                    Ok(hash)
                })();
                match outcome {
                    Ok(hash) => {
                        let id = m.id().to_owned();
                        if self
                            .store
                            .finish_maintenance(m, "PUBLISHED", Some(&hash))
                            .is_err()
                        {
                            return emit_error(&Error::new("DELIVERY_UNKNOWN"), Some(&id));
                        }
                        terminal::json(
                            &json!({"event":"EXPORTED","format":format,"package_id":id,"manifest_digest":hash,"state":"PUBLISHED"}),
                        )
                    }
                    Err(e) => {
                        let id = m.id().to_owned();
                        let state = if e.code == "DELIVERY_UNKNOWN" {
                            "DELIVERY_UNKNOWN"
                        } else {
                            "FAILED"
                        };
                        if self.store.finish_maintenance(m, state, None).is_err() {
                            return emit_error(&Error::new("DELIVERY_UNKNOWN"), Some(&id));
                        }
                        emit_error(&e, Some(&id))
                    }
                }
            }
            "revoke" => {
                self.store.revoke(&mut self.session, &self.clock.utc())?;
                control.quit.store(true, Ordering::SeqCst);
                terminal::line("SESSION_REVOKED")
            }
            "erase" | "grant" | "admit" | "explain" => Err(Error::new("NOT_SUPPORTED")),
            _ => Err(Error::new("INVALID_COMMAND")),
        }
    }
}
fn worker(
    mode: String,
    paths: Vec<String>,
    input: mpsc::Receiver<Envelope>,
    control: Arc<Control>,
) -> Result<()> {
    let clock = HostClock(Instant::now());
    let scope = ptds_sqlite::HostStorageScope::launch(Path::new(&paths[0]))?;
    if mode == "restore" {
        let backup = Path::new(&paths[0]);
        if backup.parent() != Some(scope.root().join("backups").as_path()) {
            return Err(Error::new("PATH_NOT_ADMITTED"));
        }
        let target = Path::new(&paths[1]);
        space_path(&scope, target)?;
        let bytes = files::read_manifest(&backup.join("manifest.json"), &|| {
            control.quit.load(Ordering::SeqCst)
        })?;
        let manifest = canonical::parse(&bytes)?;
        let session = Session::new(
            manifest["space_id"]
                .as_str()
                .ok_or_else(|| Error::new("INVALID_MANIFEST"))?
                .into(),
            manifest["principal_id"]
                .as_str()
                .ok_or_else(|| Error::new("INVALID_MANIFEST"))?
                .into(),
            1,
            &RandomIds,
        )?;
        let generation = control.generation.load(Ordering::SeqCst);
        let mut review = Terminal {
            input: &input,
            control: control.clone(),
            generation,
        };
        let mut action=session.prepare_action("RESTORE",json!({"target":target.to_str().ok_or_else(||Error::new("PATH_NOT_ADMITTED"))?,"manifest_sha256":canonical::sha256(&bytes),"scope":"COMPLETE_SPACE","isolated_branch":true}),&mut review,&RandomIds,&clock)?;
        let target_key = crate::oura_credentials::local_data_key(
            &mut crate::oura_credentials::PlatformVault,
            target,
            true,
        )?;
        Store::restore_encrypted(
            scope,
            backup,
            target,
            &session,
            &mut action,
            &clock,
            &|| control.cancelled(generation),
            &crate::oura_credentials::synthetic_recovery_key()?,
            &target_key,
        )?;
        terminal::json(&json!({"event":"RESTORED","state":"ISOLATED_BRANCH","human":"NOT_RUN"}))?;
        terminal::line("READY_TO_QUIT")?;
        loop {
            if control.quit.load(Ordering::SeqCst) {
                return Ok(());
            }
            match input.recv_timeout(Duration::from_millis(25)) {
                Ok(_) => terminal::line("RESTORE_COMPLETE_USE_QUIT")?,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                Err(_) => {}
            }
        }
    }
    let path = Path::new(&paths[0]);
    space_path(&scope, path)?;
    if mode == "create" && path.try_exists().map_err(|_| Error::new("STORAGE_IO"))? {
        return Err(Error::new("CREATE_INCOMPLETE_OR_EXISTS"));
    }
    let key = crate::oura_credentials::local_data_key(
        &mut crate::oura_credentials::PlatformVault,
        path,
        mode == "create",
    )?;
    let mut store = if mode == "create" {
        Store::create_encrypted(scope, path, &RandomIds, &key)?
    } else {
        Store::open_encrypted(scope, path, &key)?
    };
    let session = store.session(&RandomIds)?;
    let sqlite = store.runtime_identity()?;
    terminal::json(
        &json!({"event":"READY","pid":std::process::id().to_string(),"mode":mode,"space_id":store.identity().0,"sqlite_version":sqlite.0,"sqlite_source_id":sqlite.1,"scope":"SYNTHETIC_ONLY","schema":ptds_app::host_contract::STORAGE_SCHEMA.to_string(),"contract":ptds_app::host_contract::STORAGE_CONTRACT,"continuous_ingest":"PTDS-SYNTHETIC-EVENT/1","human":"NOT_RUN"}),
    )?;
    let mut host = Host {
        store,
        session,
        last_preview: None,
        clock,
        replay: crate::replay::Replay::default(),
        oura: crate::oura::Ingest::default(),
    };
    loop {
        if control.revoked.load(Ordering::SeqCst) {
            host.store.revoke(&mut host.session, &host.clock.utc())?;
            terminal::line("SESSION_REVOKED")?;
            break;
        }
        if control.quit.load(Ordering::SeqCst) {
            break;
        }
        let priority = control
            .ingest_control
            .lock()
            .map_err(|_| Error::new("HOST_FAILED"))?
            .take();
        if let Some(line) = priority {
            if let Err(e) = host.command(
                &line,
                &input,
                control.clone(),
                control.generation.load(Ordering::SeqCst),
            ) {
                emit_error(&e, None)?;
            }
            continue;
        }
        let envelope = match input.recv_timeout(Duration::from_millis(25)) {
            Ok(e) => e,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        };
        if control.cancelled(envelope.generation) {
            terminal::line("CANCELLED_QUEUED_COMMAND")?;
            continue;
        }
        if let Err(e) = host.command(&envelope.line, &input, control.clone(), envelope.generation) {
            emit_error(&e, None)?;
        }
    }
    host.session.revoke();
    host.store.close()?;
    terminal::line("EXIT_READY CLOSED_UNLOCKED")
}
pub fn run(mode: &str, paths: &[String]) -> Result<()> {
    terminal::require_tty()?;
    crate::lease::admit(&ptds_sqlite::HostStorageScope::launch(Path::new(
        &paths[0],
    ))?)?;
    let (tx, rx) = mpsc::sync_channel(32);
    let control = Arc::new(Control::new());
    let c = control.clone();
    let mode = mode.to_owned();
    let paths = paths.to_vec();
    let handle = std::thread::spawn(move || worker(mode, paths, rx, c));
    use std::os::fd::{AsFd, AsRawFd};
    let mut input = std::fs::File::from(
        io::stdin()
            .as_fd()
            .try_clone_to_owned()
            .map_err(|_| Error::new("INPUT_IO"))?,
    );
    let mut pending = Vec::new();
    let mut overlong = false;
    let mut buffer = [0u8; 4096];
    let input_result: Result<()> = (|| {
        'input: loop {
            if handle.is_finished() || control.quit.load(Ordering::SeqCst) {
                break;
            }
            if !terminal::input_ready(input.as_raw_fd())? {
                continue;
            }
            let n = input
                .read(&mut buffer)
                .map_err(|_| Error::new("INPUT_IO"))?;
            if n == 0 {
                let _gate = control
                    .release_gate
                    .lock()
                    .map_err(|_| Error::new("HOST_FAILED"))?;
                control.quit.store(true, Ordering::SeqCst);
                break;
            }
            for byte in &buffer[..n] {
                if *byte != b'\n' {
                    if pending.len() < 4096 {
                        pending.push(*byte)
                    } else {
                        overlong = true
                    }
                    continue;
                }
                if overlong {
                    terminal::line("COMMAND_LIMIT")?;
                    pending.clear();
                    overlong = false;
                    continue;
                }
                let line = match std::str::from_utf8(&pending) {
                    Ok(s) => s.trim_end_matches('\r').to_owned(),
                    Err(_) => {
                        terminal::line("INVALID_UTF8")?;
                        pending.clear();
                        continue;
                    }
                };
                pending.clear();
                if matches!(
                    line.as_str(),
                    "grant-pause"
                        | "grant-revoke"
                        | "grant-disconnect"
                        | "oura-pause"
                        | "oura-revoke"
                        | "oura-disconnect"
                ) {
                    match control.priority_ingest(&line) {
                        Ok(()) => terminal::line("INGEST_CONTROL_PENDING_DURABLE")?,
                        Err(e) => emit_error(&e, None)?,
                    };
                    continue;
                }
                if line == "revoke" {
                    let _gate = control
                        .release_gate
                        .lock()
                        .map_err(|_| Error::new("HOST_FAILED"))?;
                    control.revoked.store(true, Ordering::SeqCst);
                    control.generation.fetch_add(1, Ordering::SeqCst);
                    terminal::line("REVOKE_ACCEPTED_PENDING_DURABLE")?;
                    continue;
                }
                if line == "quit" {
                    let _gate = control
                        .release_gate
                        .lock()
                        .map_err(|_| Error::new("HOST_FAILED"))?;
                    control.quit.store(true, Ordering::SeqCst);
                    terminal::line("QUIT_ACK")?;
                    break 'input;
                }
                if line == "cancel" {
                    let _gate = control
                        .release_gate
                        .lock()
                        .map_err(|_| Error::new("HOST_FAILED"))?;
                    control.generation.fetch_add(1, Ordering::SeqCst);
                    terminal::line("CANCEL_ACK")?;
                    continue;
                }
                if line.is_empty() {
                    continue;
                }
                let envelope = Envelope {
                    line,
                    generation: control.generation.load(Ordering::SeqCst),
                };
                match tx.try_send(envelope) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Full(_)) => terminal::line("QUEUE_FULL")?,
                    Err(mpsc::TrySendError::Disconnected(_)) => break 'input,
                }
            }
        }
        Ok(())
    })();
    drop(tx);
    {
        let _gate = control
            .release_gate
            .lock()
            .map_err(|_| Error::new("HOST_FAILED"))?;
        control.quit.store(true, Ordering::SeqCst);
    }
    let worker_result = handle.join().map_err(|_| Error::new("HOST_FAILED"))?;
    input_result?;
    worker_result
}
