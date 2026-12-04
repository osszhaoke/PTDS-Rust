use super::*;
use catalog_files::Book;
use ptds_app::medical_adoption as medical;
use ptds_app::{commands::Context, report};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

type DraftSlot = Option<Draft>;
#[derive(Default)]
pub struct Reader {
    window_epoch: Option<u64>,
    draft: DraftSlot,
    job: Option<Job>,
}
struct Job {
    id: String,
    context: Context,
    stop: Arc<AtomicBool>,
    progress: Arc<Mutex<(u32, u32, bool)>>,
    handle: std::thread::JoinHandle<Result<Draft>>,
}
impl Reader {
    pub fn enter_epoch(&mut self, epoch:u64){
        if self.window_epoch.is_some_and(|prior| prior!=epoch){self.clear();}
        self.window_epoch=Some(epoch);
    }
    pub fn clear(&mut self) {
        self.draft = None;
        if let Some(job) = self.job.take() {
            job.stop.store(true, Ordering::Release);
            let _ = job.handle.join();
        }
    }
}
impl Drop for Reader {
    fn drop(&mut self) { self.clear(); }
}
fn note_progress(path: &Path, progress: &Mutex<(u32,u32,bool)>) {
    let mut msg=String::new();
    let Ok(file)=fs::File::open(path) else {return};
    if file.take(32).read_to_string(&mut msg).is_err(){return;}
    let mut fields=msg.split_whitespace();
    let (Some(stage),Some(page),Some(total),None)=(fields.next(),fields.next(),fields.next(),fields.next()) else {return};
    let (Ok(page),Ok(total))=(page.parse::<u32>(),total.parse::<u32>()) else {return};
    if (1..=32).contains(&total) && (1..=total).contains(&page) && matches!(stage,"PAGE"|"ORGANIZING") {
        if let Ok(mut p)=progress.lock(){*p=(page,total,stage=="ORGANIZING");}
    }
}
pub struct Draft {
    context: Context,
    id: String,
    name: String,
    bytes: Vec<u8>,
    document: Value,
}
pub fn known(op: &str) -> bool {
    matches!(
        op,
        "REPORT_MEDICAL_RUN" | "REPORT_MEDICAL_RESULTS" | "REPORT_MEDICAL_PREVIEW" | "REPORT_READ" | "REPORT_PROGRESS" | "REPORT_CANCEL" | "REPORT_PAGE" | "REPORT_DISMISS" | medical::IMPORT | medical::APPEND | report::IMPORT | report::AMEND
    )
}
fn invalid() -> Error {
    Error::new("REPORT_INVALID")
}
fn failed() -> Error {
    Error::new("REPORT_READER_FAILED")
}
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn scratch() -> Result<Temp> {
    let dir = std::env::temp_dir()
        .canonicalize()
        .map_err(|_| failed())?
        .join(format!("ptds-report-{}", NativeIds.next()?));
    let mut b = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(&dir).map_err(|_| failed())?;
    Ok(Temp(dir))
}
fn runtime() -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|_| failed())?;
    let contents=exe.parent().and_then(Path::parent).ok_or_else(failed)?;
    // The embedded sample uses the same sealed models as its enclosing product.
    #[cfg(all(feature="engineering",feature="owner-acceptance"))]
    let contents=if contents.ends_with("Helpers/PTDS Sample.app/Contents") {
        contents.ancestors().nth(3).ok_or_else(failed)?
    }else{contents};
    let path=contents.join("Resources/report-runtime");
    path.canonicalize()
        .map_err(|_| Error::new("REPORT_MODEL_UNAVAILABLE"))
}
fn worker(data: &[u8], cancel: &dyn Fn() -> bool, progress:&Mutex<(u32,u32,bool)>) -> Result<Vec<u8>> {
    if !super::PREVIEW_REPORT_IMPORT_ENABLED {
        return Err(Error::new("REPORT_IMPORT_PAUSED"));
    }
    let rt = runtime()?;
    let temp = scratch()?;
    let literal =
        |p: &Path| serde_json::to_string(p.to_str().ok_or_else(failed)?).map_err(|_| failed());
    let base = literal(&rt)?;
    let dir = literal(&temp.0)?;
    let policy = format!(
        r#"(version 1)(allow default)(deny network*)(deny file-write*)(allow file-write* (subpath {dir}) (literal "/dev/null"))
       (deny file-read-data)(allow file-read-data (literal "/")(subpath {base})(subpath {dir})(subpath "/System")(subpath "/usr")(subpath "/bin")
       (subpath "/sbin")(subpath "/Library/Apple")(subpath "/dev")(subpath "/private/etc")(subpath "/private/var/db/timezone")
       (subpath "/Library/Preferences")(subpath "/private/var/select"))"#
    );
    let mut cmd = Command::new("/usr/bin/sandbox-exec");
    cmd.args(["-p", &policy])
        .arg(rt.join("bin/python3"))
        .args(["-s", "-B"])
        .arg(rt.join("worker/report_worker.py"))
        .arg(rt.join("models"));
    cmd.env_clear()
        .env("LANG", "en_US.UTF-8")
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env("PYTHONHOME", &rt)
        .env("PADDLE_PDX_DISABLE_MODEL_SOURCE_CHECK", "True")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("PYTHONNOUSERSITE", "1")
        .env("PTDS_REPORT_PROGRESS", "1");
    for key in [
        "TMPDIR",
        "XDG_CACHE_HOME",
        "PADDLE_HOME",
        "PADDLE_PDX_CACHE_HOME",
        "MPLCONFIGDIR",
        "PYTHONPYCACHEPREFIX",
    ] {
        cmd.env(key, &temp.0);
    }
    let mut child = cmd
        .current_dir(&temp.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| failed())?;
    let mut input = child.stdin.take().ok_or_else(failed)?;
    let output = child.stdout.take().ok_or_else(failed)?;
    let cutoff = Instant::now() + Duration::from_secs(600);
    let progress_path=temp.0.join("progress");
    std::thread::scope(|scope| {
        let writer = scope.spawn(move || input.write_all(data));
        let reader = scope.spawn(move || {
            let mut b = Vec::new();
            output.take(2_000_001).read_to_end(&mut b).map(|_| b)
        });
        let status = loop {
            note_progress(&progress_path,progress);
            if let Some(status) = child.try_wait().map_err(|_| failed())? {
                break status;
            }
            if cancel() || Instant::now() >= cutoff {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::new(if cancel() {
                    "CANCELLED"
                } else {
                    "REPORT_TIMEOUT"
                }));
            }
            std::thread::sleep(Duration::from_millis(45));
        };
        let bytes = reader.join().map_err(|_| failed())?.map_err(|_| failed())?;
        if bytes.len() > 2_000_000 {
            return Err(Error::new("REPORT_TEXT_LIMIT"));
        }
        if !status.success() {
            let result = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
            let allowed = [
                "REPORT_MIXED_PAGE",
                "REPORT_ENCRYPTED",
                "REPORT_PAGE_LIMIT",
                "REPORT_IMAGE_LIMIT",
                "REPORT_TEXT_LIMIT",
                "REPORT_FORMAT_UNSUPPORTED",
                "REPORT_NO_TEXT",
                "REPORT_MODEL_UNAVAILABLE",
                "REPORT_UNREADABLE",
            ];
            return Err(Error::new(
                allowed
                    .into_iter()
                    .find(|code| result["error"] == *code)
                    .unwrap_or("REPORT_READER_FAILED"),
            ));
        }
        writer.join().map_err(|_| failed())?.map_err(|_| failed())?;
        Ok(bytes)
    })
}
fn key<'a>(q: &'a Value, k: &str) -> Result<&'a str> {
    let s = q[k].as_str().ok_or_else(invalid)?;
    ptds_app::grants::id(s)?;
    Ok(s)
}

#[cfg(target_os = "macos")]
pub(super) fn render_original(raw: &[u8], page: u32) -> Result<Vec<u8>> {
    unsafe extern "C" {
        fn ptds_report_page(
            bytes: *const u8,
            count: usize,
            page: u32,
            target: *mut u8,
            capacity: usize,
        ) -> usize;
    }
    let mut pixels = vec![0; 2_000_000];
    // Only the current Store/draft supplies bytes. The native renderer borrows both buffers for this call.
    let len = unsafe {
        ptds_report_page(
            raw.as_ptr(),
            raw.len(),
            page,
            pixels.as_mut_ptr(),
            pixels.len(),
        )
    };
    if len == 0 || len > pixels.len() {
        return Err(failed());
    }
    pixels.truncate(len);
    Ok(pixels)
}
#[cfg(not(target_os = "macos"))]
pub(super) fn render_original(_raw: &[u8], _page: u32) -> Result<Vec<u8>> {
    Err(Error::new("REPORT_MODEL_UNAVAILABLE"))
}

pub fn execute(
    service: &mut ConnectService,
    op: &str,
    q: &Value,
    chosen: &Mutex<Book>,
    reader: &mut Reader,
    bridge: &mut Bridge,
    clock: &NativeClock,
    cancel: &dyn Fn() -> bool,
    ticket: Option<&str>,
) -> Result<Value> {
    // The experimental reader never issues a durable draft or a medical adoption.
    if matches!(op, report::IMPORT | medical::IMPORT) {
        return Err(Error::new("REPORT_IMPORT_PAUSED"));
    }
    let mut state = service.state();
    let session = &service.flow.session;
    let store = &mut service.flow.store;
    let ctx = session.context()?.clone();
    if reader.draft.as_ref().is_some_and(|d| d.context != ctx) || reader.job.as_ref().is_some_and(|j| j.context != ctx) { reader.clear(); }
    let slot=&mut reader.draft;
    if !cfg!(target_os = "macos") {
        return Err(Error::new("REPORT_MODEL_UNAVAILABLE"));
    }
    let current = |slot: &DraftSlot, id: &str| {
        slot.as_ref()
            .is_some_and(|d| d.context == ctx && d.id == id)
    };
    match op {
        "REPORT_MEDICAL_RUN" | "REPORT_MEDICAL_RESULTS" => {
            if !cfg!(feature="engineering") || store.scope().is_production(){return Err(Error::new("SOURCE_NOT_ADMITTED"));}
            let day=q["day"].as_str().ok_or_else(invalid)?;
            state["medical_result"]=if op=="REPORT_MEDICAL_RESULTS"{store.medical_results(session,day,&clock.utc())?}else{
                let snapshot=store.prepare_medical_run(session,&NativeIds.next()?,day,&clock.utc())?;
                store.finish_medical_run(session,snapshot,day,cancel)?
            };
        }
        "REPORT_MEDICAL_PREVIEW" => {
            if store.scope().is_production() || !cfg!(feature = "engineering") {
                return Err(Error::new("SOURCE_NOT_ADMITTED"));
            }
            if cancel() {return Err(Error::new("CANCELLED"));}
            let review:report::Review=serde_json::from_value(q["review"].clone()).map_err(|_|invalid())?;
            let verified:Vec<String>=serde_json::from_value(q["verified"].clone()).map_err(|_|invalid())?;
            if verified.len()>256{return Err(invalid());}
            let evidence:super::medical_preview::RowEvidence=q.get("evidence").cloned()
                .map(serde_json::from_value).transpose().map_err(|_|invalid())?.unwrap_or_default();
            let output=if let Some(id)=q["draft"].as_str(){
                let d=slot.as_ref().filter(|d|d.id==id && d.context==ctx).ok_or_else(||Error::new("PREVIEW_EXPIRED"))?;
                super::medical_preview::run(&d.document,&review,ptds_medical_contract::ReportAnchor::Draft{draft_id:id.into()},&verified,&evidence,cancel)?
            }else{
                let original=key(q,"original")?;let revision=key(q,"previous")?;
                let detail=store.catalog_detail(session,original,0,&clock.utc())?;
                if detail["latest"]!=revision{return Err(Error::new("VERSION_CONFLICT"));}
                super::medical_preview::run(&detail["report"]["document"],&review,ptds_medical_contract::ReportAnchor::Saved{
                    original_id:original.into(),transcription_revision:revision.into()
                },&verified,&evidence,cancel)?
            };
            if cancel(){return Err(Error::new("CANCELLED"));}
            state["medical_preview"]=output;
        }
        "REPORT_DISMISS" => {
            if current(slot, key(q, "draft")?) {
                *slot = None;
            }
        }
        "REPORT_READ" | "REPORT_PROGRESS" => {
            let id=key(q,"id")?;
            if op=="REPORT_READ" && reader.job.is_none() && !current(slot,id) {
                let selected=chosen.lock().map_err(|_| failed())?.get(id)?;
                *slot=None;
                let stop=Arc::new(AtomicBool::new(false));
                let progress=Arc::new(Mutex::new((0,0,false)));
                let flag=Arc::clone(&stop);
                let status=Arc::clone(&progress);
                let context=ctx.clone();
                let source_id=id.to_owned();
                let handle=std::thread::Builder::new().name("report-reader".into()).spawn(move || {
                    let cancelled=|| flag.load(Ordering::Acquire);
                    let (bytes,location)=selected.contents(&cancelled)?;
                    report::checked_media(&bytes)?;
                    let document=ptds_app::canonical::parse(&worker(&bytes,&cancelled,&status)?)?;
                    report::validate_draft(&document)?;
                    if document["sha256"]!=location.digest {return Err(Error::new("IMPORT_BINDING"));}
                    if cancelled(){return Err(Error::new("CANCELLED"));}
                    Ok(Draft{context,id:source_id,name:selected.label().into(),bytes,document})
                }).map_err(|_|failed())?;
                reader.job=Some(Job{id:id.into(),context:ctx.clone(),stop,progress,handle});
            }
            if let Some(job)=reader.job.as_ref() {
                if job.id!=id {return Err(Error::new("HOST_BUSY"));}
                if job.handle.is_finished(){
                    let done=reader.job.take().unwrap().handle.join().map_err(|_|failed())??;
                    *slot=Some(done);
                }else{
                    let (page,total,organizing)=*job.progress.lock().map_err(|_|failed())?;
                    let stage=if organizing{"ORGANIZING"}else if total>0{"PAGE"}else{"READING"};
                    state["report_progress"]=json!({"id":id,"stage":stage,"page":page,"total":total});
                }
            }
            if let Some(d)=slot.as_ref().filter(|d| d.id==id){
                let existing=store.prior_report(session,d.document["sha256"].as_str().ok_or_else(invalid)?,&clock.utc())?;
                state["report_draft"]=json!({"id":id,"label":d.name,"document":d.document,"existing_original":existing});
            }else if reader.job.is_none(){return Err(Error::new("PREVIEW_EXPIRED"));}
        }
        "REPORT_CANCEL" => {
            let id=key(q,"id")?;
            if reader.job.as_ref().is_some_and(|j|j.id==id) || current(slot,id){reader.clear();}
        }
        "REPORT_PAGE" => {
            let page = q["page"]
                .as_u64()
                .filter(|i| (1..=32).contains(i))
                .ok_or_else(invalid)? as u32;
            let saved;
            let raw = if let Some(id) = q["draft"].as_str() {
                if !current(slot, id) {
                    return Err(Error::new("PREVIEW_EXPIRED"));
                }
                &slot.as_ref().unwrap().bytes
            } else {
                saved = store.report_media(session, key(q, "original")?, &clock.utc())?;
                &saved
            };
            if cancel() {
                return Err(Error::new("CANCELLED"));
            }
            let pixels = render_original(raw, page)?;
            if cancel() {
                return Err(Error::new("CANCELLED"));
            }
            if !pixels.starts_with(&[255, 216, 255]) {
                return Err(failed());
            }
            state["report_page"] =
                json!({"page":page,"image":ptds_app::canonical::base64(&pixels)});
        }
        report::IMPORT | report::AMEND | medical::IMPORT | medical::APPEND => {
            let ticket=ticket.ok_or_else(invalid)?;
            let is_new=matches!(op,report::IMPORT|medical::IMPORT);
            let mut saved=Value::Null;
            let (doc,label,original_id,previous,anchor)=if is_new{
                let id=key(q,"draft")?;
                let d=slot.as_ref().filter(|d|d.id==id && d.context==ctx).ok_or(Error::new("PREVIEW_EXPIRED"))?;
                (&d.document,d.name.as_str(),None,None,ptds_medical_contract::ReportAnchor::Draft{draft_id:id.into()})
            }else{
                let id=key(q,"original")?;let prev=key(q,"previous")?;
                saved=store.catalog_detail(session,id,0,&clock.utc())?;
                if saved["latest"]!=prev{return Err(Error::new("VERSION_CONFLICT"));}
                (&saved["report"]["document"],saved["title"].as_str().ok_or_else(invalid)?,Some(id),Some(prev),
                    ptds_medical_contract::ReportAnchor::Saved{original_id:id.into(),transcription_revision:prev.into()})
            };
            let material=if medical::is_action(op){
                if store.scope().is_production() || !cfg!(feature="engineering"){return Err(Error::new("SOURCE_NOT_ADMITTED"));}
                Some(if q.get("withdraw").is_some(){
                    if op!=medical::APPEND{return Err(invalid());}super::medical_adoption::withdrawal(&saved,q)?
                }else{super::medical_adoption::material(doc,anchor,q,cancel)?})
            }else{None};
            let p=if let Some(m)=material.as_ref(){medical::payload(doc,label,original_id,previous,m)?}
                else{ptds_sqlite::catalog::reports::payload(doc,label,&q["review"],original_id,previous)?};
            let mut action = session.prepare_action(op, p, bridge, &NativeIds, clock)?;
            let request = action.request().to_owned();
            let original = action.payload()["original"]
                .as_str()
                .unwrap_or(&request)
                .to_owned();
            store.track_catalog_delivery(session, Some(ticket), op, &request, &original)?;
            let input = if is_new {
                slot.as_ref().map(|d| (d.bytes.as_slice(), &d.document))
            } else {
                None
            };
            let receipt = store.commit_reviewed(session, &mut action, input, material.as_ref(), clock, cancel)?;
            *slot = None;
            #[cfg(feature = "engineering")]
            super::catalog::after_manual_commit(&request)?;
            state["report_saved"] =
                json!({"original":receipt.source_id,"request":receipt.request_id});
            state["catalog_revision"] = json!(receipt.data_revision);
        }
        _ => return Err(invalid()),
    }
    Ok(state)
}
