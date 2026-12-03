//! One Rust Store owner behind a private pipe. The Swift host owns the single OCR worker.
use crate::{
    framing,
    host::{HostClock, RandomIds},
    terminal::Control,
};
use ptds_app::{
    Error, Result, canonical,
    commands::Session,
    host_contract::ReviewResponse,
    ports::{Clock, Ids, ReviewKind},
};
use ptds_sqlite::{HostStorageScope, Store, SyntheticSlice};
use serde_json::{Value, json};
use std::{
    fs, io,
    os::fd::{AsFd, AsRawFd},
    path::Path,
    sync::{Arc, atomic::Ordering, mpsc},
    time::{Duration, Instant},
};
const SELECTED: &str = include_str!("../../../adapters/ocr/selected-engine.json");
fn string<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| Error::new("HOST_SCHEMA"))
}
fn keys(v: &Value, expected: &[&str]) -> Result<()> {
    let o = v.as_object().ok_or_else(|| Error::new("HOST_SCHEMA"))?;
    if o.len() != expected.len() || expected.iter().any(|k| !o.contains_key(*k)) {
        return Err(Error::new("HOST_SCHEMA"));
    }
    Ok(())
}
struct Pending {
    job: String,
    bytes: Vec<u8>,
    dimensions: [u32; 2],
}
struct Owner {
    store: Store,
    session: Session,
    clock: HostClock,
    selected: Value,
    pending: Option<Pending>,
    preview: Option<String>,
    committed: Option<String>,
    negotiated: bool,
}
impl Owner {
    fn preview(&self) -> Result<Value> {
        let id = self
            .preview
            .as_deref()
            .ok_or_else(|| Error::new("PREVIEW_UNKNOWN"))?;
        let p = self.session.get(id, &self.clock)?;
        Ok(
            json!({"event":"PREVIEW","preview_id":id,"request_id":p.request,"revision":p.revision.to_string(),"digest":p.digest,"candidate":canonical::value(&p.candidate)?,"selected":p.selected.iter().map(u64::to_string).collect::<Vec<_>>(),"entire_original_retained":true}),
        )
    }
    fn clear(&mut self) {
        self.pending = None;
        if let Some(id) = self.preview.take() {
            let _ = self.session.cancel_preview(&id);
        }
    }
    fn command(&mut self, v: &Value, control: &Control, g: u64) -> Result<Value> {
        let op = string(v, "op")?;
        if op == "hello" {
            keys(v, &["op", "protocol"])?;
            if v["protocol"] != "HOST/1" || self.negotiated {
                return Err(Error::new("PROTOCOL_VERSION"));
            }
            self.negotiated = true;
            return Ok(json!({"event":"HELLO","protocol":"HOST/1"}));
        }
        if !self.negotiated {
            return Err(Error::new("PROTOCOL_REQUIRED"));
        }
        match op {
            "begin" => {
                keys(v, &["op", "image_id", "decoded_dimensions"])?;
                self.clear();
                self.committed = None;
                let image = self.selected["images"]
                    .as_array()
                    .ok_or_else(|| Error::new("ENGINE_NOT_ADMITTED"))?
                    .iter()
                    .find(|i| i["id"] == v["image_id"])
                    .ok_or_else(|| Error::new("SYNTHETIC_INPUT_NOT_ADMITTED"))?;
                if image["page_count"] != "1" {
                    return Err(Error::new("MULTIPAGE_NOT_SUPPORTED"));
                }
                let path = Path::new(string(image, "path")?);
                let scope = HostStorageScope::synthetic(SyntheticSlice::B0)?;
                scope.file(path)?;
                if path.parent() != Some(scope.root().join("corpus").as_path()) {
                    return Err(Error::new("PATH_NOT_ADMITTED"));
                }
                let metadata = fs::metadata(path).map_err(|_| Error::new("INPUT_IO"))?;
                if metadata.len() > 10 * 1024 * 1024 {
                    return Err(Error::new("LIMIT_EXCEEDED"));
                }
                let bytes = fs::read(path).map_err(|_| Error::new("INPUT_IO"))?;
                if canonical::sha256(&bytes) != image["sha256"] || bytes.len() < 33 {
                    return Err(Error::new("SOURCE_INTEGRITY_ERROR"));
                }
                let dims = [
                    u32::from_be_bytes(
                        bytes[16..20]
                            .try_into()
                            .map_err(|_| Error::new("IMAGE_FORMAT"))?,
                    ),
                    u32::from_be_bytes(
                        bytes[20..24]
                            .try_into()
                            .map_err(|_| Error::new("IMAGE_FORMAT"))?,
                    ),
                ];
                if v["decoded_dimensions"] != json!(dims.map(|x| x.to_string())) {
                    return Err(Error::new("IMAGE_DIMENSION_MISMATCH"));
                }
                let job = RandomIds.next()?;
                self.pending = Some(Pending {
                    job: job.clone(),
                    bytes,
                    dimensions: dims,
                });
                Ok(
                    json!({"event":"OCR_PENDING","job_id":job,"state":"PENDING","durability":"VOLATILE","image_id":image["id"],"sha256":image["sha256"],"rotation":image["rotation"]}),
                )
            }
            "result" => {
                keys(v, &["op", "job_id", "worker_result"])?;
                let p = self
                    .pending
                    .as_ref()
                    .ok_or_else(|| Error::new("STALE_OCR_RESULT"))?;
                if v["job_id"] != p.job || v["worker_result"]["request_id"] != p.job {
                    return Err(Error::new("STALE_OCR_RESULT"));
                }
                let p = self
                    .pending
                    .take()
                    .ok_or_else(|| Error::new("STALE_OCR_RESULT"))?;
                let c = ptds_app::ocr_mapping::candidate(
                    p.bytes,
                    p.dimensions,
                    v["worker_result"].clone(),
                    &self.selected["identity"],
                )?;
                let id = self.session.ingest(c, &RandomIds, &self.clock)?;
                self.preview = Some(id);
                self.preview()
            }
            "edit" => {
                keys(v, &["op", "ordinal", "field", "value", "reason"])?;
                let id = self
                    .preview
                    .as_deref()
                    .ok_or_else(|| Error::new("PREVIEW_UNKNOWN"))?;
                self.session.edit(
                    id,
                    string(v, "ordinal")?
                        .parse()
                        .map_err(|_| Error::new("HOST_SCHEMA"))?,
                    string(v, "field")?,
                    string(v, "value")?,
                    string(v, "reason")?,
                    &self.clock,
                )?;
                self.preview()
            }
            "select" => {
                keys(v, &["op", "selected"])?;
                let ordinals = v["selected"]
                    .as_array()
                    .ok_or_else(|| Error::new("HOST_SCHEMA"))?
                    .iter()
                    .map(|n| {
                        n.as_str()
                            .ok_or_else(|| Error::new("HOST_SCHEMA"))?
                            .parse()
                            .map_err(|_| Error::new("HOST_SCHEMA"))
                    })
                    .collect::<Result<Vec<u64>>>()?;
                self.session.select(
                    self.preview
                        .as_deref()
                        .ok_or_else(|| Error::new("PREVIEW_UNKNOWN"))?,
                    ordinals,
                    &self.clock,
                )?;
                self.preview()
            }
            "review" => {
                keys(v, &["op"])?;
                let d = self.session.begin_review(
                    self.preview
                        .as_deref()
                        .ok_or_else(|| Error::new("PREVIEW_UNKNOWN"))?,
                    &RandomIds,
                    &self.clock,
                )?;
                Ok(json!({"event":"REVIEW","dto":canonical::value(&d)?}))
            }
            "confirm" => {
                keys(v, &["op", "response"])?;
                let response: ReviewResponse = serde_json::from_value(v["response"].clone())
                    .map_err(|_| Error::new("HOST_SCHEMA"))?;
                let mut save = self.session.respond_review(
                    response,
                    ReviewKind::InteractiveUnverified,
                    &self.clock,
                )?;
                let receipt = control.release(g, || {
                    self.store.save(&self.session, &mut save, &self.clock, &|| {
                        control.cancelled(g)
                    })
                })?;
                self.committed = Some(receipt.request_id.clone());
                Ok(
                    json!({"event":"COMMITTED","receipt":canonical::value(&receipt)?,"human":"NOT_RUN"}),
                )
            }
            "page" => {
                keys(v, &["op", "offset"])?;
                let n = string(v, "offset")?
                    .parse()
                    .map_err(|_| Error::new("HOST_SCHEMA"))?;
                let rows = self.store.page(&self.session, n, &self.clock.utc())?;
                Ok(json!({"event":"PAGE","rows":canonical::value(&rows)?}))
            }
            "source" => {
                keys(v, &["op", "source_id"])?;
                let s =
                    self.store
                        .source(&self.session, string(v, "source_id")?, &self.clock.utc())?;
                Ok(
                    json!({"event":"SOURCE","metadata":s.metadata,"original_base64":s.original.map(|b|framing::base64(&b))}),
                )
            }
            "request" => {
                keys(v, &["op", "request_id"])?;
                let id = string(v, "request_id")?;
                // The Store owns request truth and audits every release, including
                // preview-only states. A retained preview must never mask a
                // durable receipt or turn an audit/commit error into PENDING.
                let mut status = self
                    .store
                    .request_status(&self.session, id, &self.clock.utc())?;
                if status["state"] == "ABSENT_CONFIRMED"
                    && self.pending.as_ref().is_some_and(|p| p.job == id)
                {
                    // Before a candidate exists only the local worker job is known.
                    // This fallback is permitted only after audited absence.
                    status = json!({"state":"PENDING","durability":"VOLATILE","kind":"OCR_WORKER","stage":"OCR_PENDING","request_id":id,"receipt":null});
                }
                Ok(json!({"event":"REQUEST_STATUS","request":status}))
            }
            "cancel" => {
                keys(v, &["op"])?;
                self.clear();
                Ok(
                    json!({"event":"CANCELLED","state":if self.committed.is_some(){"TOO_LATE_COMMITTED"}else{"CANCELLED_NOT_COMMITTED"},"request_id":self.committed}),
                )
            }
            _ => Err(Error::new("NOT_SUPPORTED")),
        }
    }
}
pub fn run(mode: &str, space: &str) -> Result<()> {
    let scope = HostStorageScope::synthetic(SyntheticSlice::B1)?;
    scope.category(Path::new(space), "spaces", true)?;
    crate::lease::admit(&scope)?;
    let selected: Value =
        serde_json::from_str(SELECTED).map_err(|_| Error::new("ENGINE_NOT_ADMITTED"))?;
    if selected["engine"] != "PADDLEOCR" || selected["status"] != "B1_TEMPORARY_ENGINE" {
        return Err(Error::new("ENGINE_NOT_ADMITTED"));
    }
    let mut store = if mode == "create" {
        Store::create(scope, Path::new(space), &RandomIds)?
    } else {
        Store::open(scope, Path::new(space))?
    };
    let session = store.local_host_ui_session(&RandomIds)?;
    let mut owner = Owner {
        store,
        session,
        clock: HostClock(Instant::now()),
        selected,
        pending: None,
        preview: None,
        committed: None,
        negotiated: false,
    };
    let control = Arc::new(Control::new());
    let (tx, rx) = mpsc::sync_channel::<(Value, u64)>(4);
    let c = control.clone();
    let mut input = fs::File::from(
        io::stdin()
            .as_fd()
            .try_clone_to_owned()
            .map_err(|_| Error::new("PIPE_IO"))?,
    );
    framing::nonblocking(input.as_raw_fd())?;
    let mut output = fs::File::from(
        io::stdout()
            .as_fd()
            .try_clone_to_owned()
            .map_err(|_| Error::new("PIPE_IO"))?,
    );
    framing::nonblocking(output.as_raw_fd())?;
    let reader = std::thread::spawn(move || -> Result<()> {
        let result = (|| {
            while let Some(v) = framing::read(&mut input, &|| c.quit.load(Ordering::SeqCst))? {
                let op = string(&v, "op")?;
                if matches!(op, "cancel" | "quit" | "revoke") {
                    keys(&v, &["op"])?;
                    let _gate = c
                        .release_gate
                        .lock()
                        .map_err(|_| Error::new("HOST_FAILED"))?;
                    c.generation.fetch_add(1, Ordering::SeqCst);
                    if op == "quit" {
                        c.quit.store(true, Ordering::SeqCst);
                        break;
                    }
                    if op == "revoke" {
                        c.revoked.store(true, Ordering::SeqCst);
                        c.quit.store(true, Ordering::SeqCst);
                        break;
                    }
                }
                let g = c.generation.load(Ordering::SeqCst);
                tx.try_send((v, g))
                    .map_err(|_| Error::new("HOST_QUEUE_FULL"))?;
            }
            Ok(())
        })();
        c.quit.store(true, Ordering::SeqCst);
        result
    });
    let outcome = (|| {
        framing::write(
            &mut output,
            &json!({"event":"READY","protocol":"HOST/1","capabilities":ptds_app::host_contract::capabilities(),"pid":std::process::id().to_string(),"channel":"LOCAL_HOST_UI","human":"NOT_RUN"}),
        )?;
        while !control.quit.load(Ordering::SeqCst) {
            let (v, g) = match rx.recv_timeout(Duration::from_millis(20)) {
                Ok(x) => x,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            };
            let answer = if control.cancelled(g) {
                Err(Error::new("CANCELLED"))
            } else {
                owner.command(&v, &control, g)
            };
            match answer {
                Ok(v) => {
                    if let Err(e) = control.release(g, || framing::write(&mut output, &v))
                        && e.code != "CANCELLED"
                    {
                        return Err(e);
                    };
                }
                Err(e) => framing::write(
                    &mut output,
                    &json!({"event":"ERROR","code":e.code,"request_action":"QUERY_ORIGINAL_REQUEST_IF_OUTCOME_UNKNOWN"}),
                )?,
            }
        }
        Ok(())
    })();
    control.quit.store(true, Ordering::SeqCst);
    let input_result = reader
        .join()
        .map_err(|_| Error::new("HOST_THREAD_FAILED"))?;
    if control.revoked.load(Ordering::SeqCst) {
        owner.store.revoke(&mut owner.session, &owner.clock.utc())?;
    }
    owner.session.revoke();
    owner.store.close()?;
    outcome?;
    input_result?;
    framing::write(
        &mut output,
        &json!({"event":"EXIT_READY","state":"CLOSED_UNLOCKED","human":"NOT_RUN"}),
    )
}
