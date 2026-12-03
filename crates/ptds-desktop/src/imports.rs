//! Isolated desktop imports. The chooser supplies a digest. Rust opens only bound
//! synthetic fixtures, constructs the preview and owns the one-time SAVE challenge.
use ptds_app::{Error, Result, canonical, ports::{Clock, Ids, Review, ReviewKind}};
use ptds_cli::connect_service::ConnectService;
use serde_json::{Value, json};
use std::{io::Read, path::Path};
mod original;
pub mod work;
pub use original::saved_original;
#[cfg(target_os = "macos")]
use std::{io::Write, process::{Command, Stdio}, time::{Duration, Instant}};

pub fn root() -> Option<&'static Path> {
    #[cfg(all(feature="owner-acceptance",feature="engineering"))]
    { return crate::joint::sample_root(); }
    #[cfg(feature="engineering")]
    if let (Some(owner), Some(auditor), Some(author)) = (
        option_env!("PTDS_UNIFIED_OWNER_ROOT"), option_env!("PTDS_UNIFIED_AUDITOR_ROOT"),
        option_env!("PTDS_REGULAR_SYNTHETIC_ROOT"),
    ) {
        let requested = std::env::var_os("PTDS_CONNECT_RUNTIME_ROOT");
        return match requested {
            None => Some(Path::new(owner)),
            Some(value) => [Some(author), Some(owner), Some(auditor),
                option_env!("PTDS_REPORT_UPGRADE_AUTHOR_ROOT"), option_env!("PTDS_REPORT_UPGRADE_AUDITOR_ROOT")]
                .into_iter().flatten().map(Path::new)
                .find(|path| path.as_os_str() == value),
        };
    }
    option_env!("PTDS_REGULAR_SYNTHETIC_ROOT").map(Path::new)
}

fn exam_png(digest: &str) -> Option<&'static str> {
    option_env!("PTDS_EXAM_PNGS").unwrap_or_default().split(';')
        .filter_map(|entry| entry.split_once('=')).find_map(|(name, hash)| (hash == digest).then_some(name))
}

fn fixed_read(dir: &Path, name: &str, digest: &str, max: u64) -> Result<Vec<u8>> {
    let path = dir.join(name);
    if path.canonicalize().ok().as_ref() != Some(&path) {
        return Err(Error::new("IMPORT_BINDING"));
    }
    let file = std::fs::File::open(path).map_err(|_| Error::new("IMPORT_BINDING"))?;
    let mut data = Vec::new();
    file.take(max + 1).read_to_end(&mut data).map_err(|_| Error::new("IMPORT_READ"))?;
    if data.len() as u64 > max || canonical::sha256(&data) != digest {
        return Err(Error::new("IMPORT_BINDING"));
    }
    Ok(data)
}

#[cfg(not(target_os = "macos"))]
fn recognize(_: &[u8], _: &dyn Fn() -> bool) -> Result<Value> {
    Err(Error::new("OCR_UNAVAILABLE"))
}

#[cfg(target_os = "macos")]
fn recognize(bytes: &[u8], cancel: &dyn Fn() -> bool) -> Result<Value> {
    let resources = Path::new(option_env!("PTDS_REGULAR_OCR_DIR").ok_or(Error::new("OCR_UNAVAILABLE"))?);
    for (name, hash) in [
        ("screenshot_worker.py",option_env!("PTDS_REGULAR_SCREEN_WORKER")),
        ("paddle_worker.py",option_env!("PTDS_REGULAR_PADDLE_WORKER")),
        ("models-manifest.json",option_env!("PTDS_REGULAR_MODELS")),
    ] {
        fixed_read(resources, name, hash.ok_or(Error::new("OCR_UNAVAILABLE"))?, 1024 * 1024)?;
    }
    let python = option_env!("PTDS_REGULAR_PYTHON").ok_or(Error::new("OCR_UNAVAILABLE"))?;
    let mut command = Command::new("/usr/bin/sandbox-exec");
    command.args(["-p", "(version 1) (allow default) (deny network*)", python]);
    let cache = root().ok_or(Error::new("IMPORT_BINDING"))?.join("ocr-cache");
    std::fs::create_dir_all(&cache).map_err(|_| Error::new("OCR_UNAVAILABLE"))?;
    command.env_clear().env("PATH","/usr/bin:/bin").env("HOME",&cache).env("TMPDIR",&cache)
        .env("PADDLE_PDX_DISABLE_MODEL_SOURCE_CHECK","True").env("HF_HUB_OFFLINE","1")
        .env("HF_HUB_DISABLE_TELEMETRY","1").env("PYTHONNOUSERSITE","1")
        .env("OMP_NUM_THREADS","1").env("OPENBLAS_NUM_THREADS","1").env("MKL_NUM_THREADS","1");
    for name in ["PADDLE_PDX_CACHE_HOME","PADDLE_HOME","AISTUDIO_CACHE_HOME","MODELSCOPE_HOME","HF_HOME","XDG_CACHE_HOME","XDG_CONFIG_HOME","MPLCONFIGDIR"] {
        command.env(name,cache.join(name));
    }
    let mut child = command.arg("-B").arg(resources.join("screenshot_worker.py"))
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|_| Error::new("OCR_UNAVAILABLE"))?;
    let mut pipe = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    std::thread::scope(|scope| {
        let write = scope.spawn(move || pipe.write_all(bytes));
        let read = std::thread::spawn(move || {
            let mut buffer = Vec::new();
            stdout.take(1_048_577).read_to_end(&mut buffer).map(|_|buffer)
        });
        let start = Instant::now();
        let status = loop {
            if cancel() {break Err(Error::new("CANCELLED"))}
            if start.elapsed() >= Duration::from_secs(90) {break Err(Error::new("OCR_TIMEOUT"))}
            match child.try_wait() {
                Ok(Some(exit)) => break Ok(exit),
                Ok(None) => std::thread::sleep(Duration::from_millis(40)),
                Err(_) => break Err(Error::new("OCR_UNAVAILABLE")),
            }
        };
        if status.is_err() {let _ = child.kill();}
        let _ = child.wait();
        let written = write.join();
        let output = read.join();
        if !status?.success() || !matches!(written, Ok(Ok(()))) {return Err(Error::new("OCR_UNAVAILABLE"))}
        let raw = output.ok().and_then(|r|r.ok()).filter(|s|s.len()<=1_048_576).ok_or(Error::new("OCR_LIMIT"))?;
        serde_json::from_slice(&raw).map_err(|_|Error::new("OCR_SCHEMA"))
    })
}

/// Corrections use the selected effective revision. Only the fixed engineering exams are editable here.
pub fn amend_exam(s:&mut ConnectService, op:&str, query:&Value, review:&mut dyn Review,
    ids:&dyn Ids, clock:&dyn Clock, cancel:&dyn Fn()->bool,ticket:Option<&str>)->Result<Value>{
    let correct=op=="REPORT_CORRECT";
    let selected=query.get("original").map(|v|v.as_str().ok_or(Error::new("INVALID_QUERY"))).transpose()?;
    let required=if correct {3} else {2};
    let fields=query.as_object().filter(|q|q.len()==required+usize::from(selected.is_some())).ok_or(Error::new("INVALID_QUERY"))?;
    let id=fields.get("id").and_then(Value::as_str).ok_or(Error::new("INVALID_QUERY"))?;
    let revision=fields.get("revision").and_then(Value::as_str).ok_or(Error::new("INVALID_QUERY"))?;
    let mut filters=json!({"observation":id,"revision":revision});
    if let Some(original)=selected {
        ptds_app::grants::id(original)?;
        let rev=revision.parse::<u32>().map_err(|_|Error::new("INVALID_QUERY"))?;
        let owner=s.flow.store.catalog_point(&s.flow.session,id,rev,&clock.utc())?;
        if owner!=original { return Err(Error::new("CATALOG_ORIGIN_CHANGED")); }
        if option_env!("PTDS_REPORT_FIXTURES").is_none() { filters["kind"]=json!("CSV"); }
    }
    let page=s.flow.store.observation_page(&s.flow.session,0,&filters,true,&clock.utc())?;
    if page["total"]!="1"{return Err(Error::new("VERSION_CONFLICT"));}
    let effective=&page["rows"][0];
    if selected.is_some() && effective["file_origin_kind"]!="CSV" &&
        !(option_env!("PTDS_REPORT_FIXTURES").is_some() && effective["file_origin_kind"]=="IMAGE_OCR") {
        return Err(Error::new("ACTION_NOT_AVAILABLE"));
    }
    let row=&effective["row"];
    if !ptds_sqlite::catalog::editable_exam(row) {return Err(Error::new("ACTION_NOT_AVAILABLE"));}
    let mut data=json!({"observation_id":id,"expected_revision":revision});
    if correct {
        let value=fields.get("value").and_then(Value::as_str).filter(|v|!v.is_empty() && v.len()<=20 &&
            v.bytes().all(|c| c.is_ascii_digit() || c==b'.')).ok_or(Error::new("INVALID_VALUE"))?;
        let replacement=format!(
            "metric_id,value_state,value,unit,time_kind,observed_at,observed_date,utc_offset,nature,trust_tier,trust_basis,note\n{},EXACT,{},{},DATE,,{},{},SYNTHETIC,UNASSESSED,,{}\n",
            row["metric_id"].as_str().unwrap_or_default(),value,row["unit"].as_str().unwrap_or_default(),
            row["observed_date"].as_str().unwrap_or_default(),row["utc_offset"].as_str().unwrap_or_default(),row["note"].as_str().unwrap_or_default());
        // Use the importer's exact decimal and unit rules before asking for consent or creating a receipt pointer.
        let definitions=ptds_app::definitions()?;
        ptds_app::csv_input::parse(replacement.as_bytes().to_vec(),&definitions,cancel)
            .map_err(|e|if e.code=="CANCELLED"{e}else{Error::new("INVALID_VALUE")})?;
        data["replacement_csv"]=json!(replacement);
        data["reason"]=json!("User correction");
    }
    let mut action=s.flow.session.prepare_action(if correct{"CORRECT"}else{"RETRACT"},data,review,ids,clock)?;
    if ticket.is_some() {
        let original=match selected {
            Some(original)=>original.to_owned(),
            None=>s.flow.store.catalog_point(&s.flow.session,id,revision.parse().map_err(|_|Error::new("INVALID_QUERY"))?,&clock.utc())?,
        };
        s.flow.store.track_catalog_delivery(&s.flow.session,ticket,op,action.request(),&original)?;
    }
    let receipt=s.flow.store.amend(&s.flow.session,&mut action,clock,cancel)?;
    let mut state=s.state();
    state["report_change"]=json!({"request":receipt.request_id,"state":receipt.status});
    Ok(state)
}

struct FileReview<'a> {
    bridge: &'a mut dyn Review,
    rows: usize,
}
impl Review for FileReview<'_> {
    fn confirm(&mut self, operation:&str, request:&str, _detail:&str)->Result<ReviewKind>{
        if operation!="SAVE" {return Err(Error::new("BINDING_MISMATCH"))}
        self.bridge.confirm("FILE_SAVE",request,&json!({"rows":self.rows,"entire_original_retained":true}).to_string())
    }
}

/// File reads, parsing and recognition can run without owning an open Store.
pub fn read_candidate(hash: &str, cancel: &dyn Fn() -> bool) -> Result<ptds_app::ingest::Candidate> {
    let root = root().ok_or(Error::new("ACTION_NOT_AVAILABLE"))?;
    let csv_name = if Some(hash) == option_env!("PTDS_REGULAR_CSV") {
        Some("measurements.csv")
    } else {
        option_env!("PTDS_REPORT_FIXTURES").unwrap_or_default().split(';')
            .filter_map(|item| item.split_once('=')).find_map(|(name, digest)| (digest == hash).then_some(name))
    };
    if let Some(name) = csv_name {
        let raw = fixed_read(root, name, hash, 10_485_760)?;
        return Ok(ptds_app::csv_input::parse(raw, &ptds_app::definitions()?, cancel)?.into_candidate());
    }
    let exam = exam_png(hash);
    if exam.is_none() && Some(hash) != option_env!("PTDS_REGULAR_PNG") {
        return Err(Error::new("IMPORT_BINDING"));
    }
    let raw = fixed_read(root, exam.unwrap_or("device.png"), hash, 10_485_760)?;
    let output = recognize(&raw, cancel)?;
    if cancel() { return Err(Error::new("CANCELLED")); }
    let identity = json!({"engine_version":"3.7.0","runtime_identity":"PaddlePaddle-3.3.0-CPU",
        "model_identity":option_env!("PTDS_REGULAR_MODELS"),"config_identity":option_env!("PTDS_REGULAR_SCREEN_WORKER")});
    if exam.is_some() { ptds_app::ocr_mapping::exam_screen(raw, output, &identity) }
    else { ptds_app::ocr_mapping::device_screen(raw, output, &identity) }
}

/// The native picker authenticates the selection; parsing still enforces the ordinary source contract.
pub enum ImageReview {
    Mapped(ptds_app::ingest::Candidate),
    NeedsReview(serde_json::Value),
}
pub fn inspect_selected_png(raw: Vec<u8>, cancel:&dyn Fn()->bool)->Result<ImageReview>{
    let output=recognize(&raw,cancel)?;
    if cancel(){return Err(Error::new("CANCELLED"));}
    let identity=json!({"engine_version":"3.7.0","runtime_identity":"PaddlePaddle-3.3.0-CPU",
        "model_identity":option_env!("PTDS_REGULAR_MODELS"),"config_identity":option_env!("PTDS_REGULAR_SCREEN_WORKER")});
    let exam=output["boxes"].as_array().is_some_and(|boxes|boxes.iter().any(|b|
        matches!(b["text"].as_str(),Some("Length"|"长度"|"Time"|"时长"))));
    if !exam {return ptds_app::ocr_mapping::device_screen(raw, output, &identity).map(ImageReview::Mapped);}
    let dimensions=output["dimensions"].clone();
    let boxes:Vec<_>=output["boxes"].as_array().into_iter().flatten().map(|b|b["rect"].clone()).collect();
    match ptds_app::ocr_mapping::exam_screen(raw,output,&identity) {
        Ok(candidate)=>Ok(ImageReview::Mapped(candidate)),
        Err(e) if e.code=="SCREEN_MAPPING_REQUIRED"=>{
            let location=e.record.and_then(|n|n.checked_sub(1)).and_then(|i|boxes.get(i)).map(|rect|
                json!({"type":"IMAGE_REGION","width":dimensions[0],"height":dimensions[1],"rect":rect}));
            Ok(ImageReview::NeedsReview(json!(location)))
        }
        Err(e)=>Err(e)
    }
}
fn editable(candidate:&ptds_app::ingest::Candidate)->bool{
    candidate.rows.iter().all(|r|r.nature=="SYNTHETIC") &&
    (candidate.source_kind==ptds_app::source::SourceKind::Csv || candidate.extraction.is_some())
}

const PREVIEW_PAGE_ROWS: usize = 20;

/// Bound the WebView projection. The session retains every original byte and every
/// parsed row for correction, confirmation and the atomic save.
pub fn preview_page(session: &ptds_app::commands::Session, id: &str, offset: usize, clock: &dyn Clock) -> Result<Value> {
    let preview = session.get(id, clock)?;
    let candidate = &preview.candidate;
    let total = candidate.rows.len();
    if !offset.is_multiple_of(PREVIEW_PAGE_ROWS) || (offset > 0 && offset >= total) {
        return Err(Error::new("INVALID_QUERY"));
    }
    let rows: Vec<_> = candidate.rows.iter().skip(offset).take(PREVIEW_PAGE_ROWS).map(|r| {
        json!({"metric_id":r.metric_id,"value":r.value,"value_state":r.value_state,"unit":r.unit,
               "observed_date":r.observed_date,"utc_offset":r.utc_offset,"location":r.location})
    }).collect();
    Ok(json!({"id":id,"request":preview.request,"revision":preview.revision.to_string(),
              "editable":editable(candidate),"length":candidate.bytes.len(),"kind":candidate.source_kind,
              "offset":offset,"total_rows":total,"page_size":PREVIEW_PAGE_ROWS,"rows":rows}))
}

pub fn preview_details(session: &ptds_app::commands::Session, id: &str, clock: &dyn Clock) -> Result<Value> {
    if option_env!("PTDS_CATALOG_SAMPLE") == Some("1") {
        return preview_page(session, id, 0, clock);
    }
    let preview = session.get(id, clock)?;
    let candidate = &preview.candidate;
    Ok(json!({"id":id,"request":preview.request,"digest":candidate.original.sha256,"rows":candidate.rows,
        "revision":preview.revision.to_string(),"editable":editable(candidate),"length":candidate.bytes.len(),"kind":candidate.source_kind,
        "raw_values":candidate.base_rows.iter().map(|row|&row.value).collect::<Vec<_>>(),
        "regions":candidate.extraction.as_ref().map(|e|&e.raw_output["boxes"])}))
}

pub fn execute(s:&mut ConnectService, action:&str, query:&Value, review:&mut dyn Review,
    clock:&dyn Clock, cancel:&dyn Fn()->bool, location:Option<&ptds_sqlite::catalog::FileLocation>,ticket:Option<&str>) -> Result<Value> {
    let fields=query.as_object().filter(|o|o.len()==if action=="FILE_EDIT"{3}else{1}).ok_or(Error::new("INVALID_QUERY"))?;
    let mut state=s.state();
    let session=&mut s.flow.session;
    if action=="FILE_EDIT" {
        let id=fields.get("preview").and_then(Value::as_str).ok_or(Error::new("INVALID_QUERY"))?;
        let p=session.get(id,clock)?;
        if !editable(&p.candidate){return Err(Error::new("IMPORT_BINDING"));}
        let ordinal=fields.get("ordinal").and_then(Value::as_u64).and_then(|v|usize::try_from(v).ok()).ok_or(Error::new("INVALID_QUERY"))?;
        let value=fields.get("value").and_then(Value::as_str).filter(|v|!v.is_empty()&&v.len()<=20&&v.bytes().all(|c|c.is_ascii_digit()||c==b'.')).ok_or(Error::new("INVALID_VALUE"))?;
        session.edit(id,ordinal,"value",value,"User verified the value against the report",clock)?;
        state["file_preview"] = if option_env!("PTDS_CATALOG_SAMPLE")==Some("1") {
            preview_page(session, id, (ordinal.saturating_sub(1)/PREVIEW_PAGE_ROWS)*PREVIEW_PAGE_ROWS, clock)?
        } else {preview_details(session,id,clock)?};
    } else if action=="FILE_QUERY" {
        let id=fields.get("request").and_then(Value::as_str).ok_or(Error::new("INVALID_QUERY"))?;
        ptds_app::grants::id(id)?;
        let receipt=s.flow.store.request_status(session,id,&clock.utc())?;
        state["file_result"]=json!({"request":id,"state":receipt["state"]});
        state["report_receipt"] = state["file_result"].clone();
    } else {
        let id=fields.get("preview").and_then(Value::as_str).ok_or(Error::new("INVALID_QUERY"))?;
        ptds_app::grants::id(id)?;
        if action=="FILE_CANCEL" {session.cancel_preview(id)?;return Ok(state)}
        if action!="FILE_SAVE"{return Err(Error::new("ACTION_NOT_AVAILABLE"))}
        let p=session.get(id,clock)?;
        if p.candidate.extraction.is_some() && p.candidate.rows.iter().any(|row|row.value_state!="EXACT"){
            return Err(Error::new("REPORT_REVIEW_REQUIRED"));
        }
        let req=p.request.clone();
        let mut confirmation=FileReview{bridge:review,rows:p.selected.len()};
        let mut save=session.prepare_save(id,&mut confirmation,clock)?;
        s.flow.store.track_catalog_delivery(session,ticket,action,&req,&req)?;
        let receipt=s.flow.store.save_located(session,&mut save,clock,cancel,location)?;
        session.cancel_preview(id)?;
        state["state"]=json!("COMMITTED");
        state["file_result"]=json!({"request":req,"state":receipt.status});
        state["result"]=json!({"kind":"FILE_SAVE","receipt":receipt});
    }
    Ok(state)
}
