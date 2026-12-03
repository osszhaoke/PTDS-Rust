//! One owned fixture process. Only the Store worker can publish a completed reading.
use super::*;
use ptds_app::device_delivery::{self as device, DeliveryTicket};
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const LIMIT: usize = 4096;
const DEADLINE: Duration = Duration::from_secs(10);

struct Transport {
    until: Instant,
    child: Child,
    #[cfg(unix)]
    pipe: std::os::unix::net::UnixStream,
    bytes: Vec<u8>,
}

impl Drop for Transport {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

impl Transport {
    #[cfg(unix)]
    fn read(&mut self) -> Option<Result<Vec<u8>>> {
        if Instant::now() >= self.until { return Some(Err(Error::new("DEVICE_BRIDGE_TIMEOUT"))); }
        let mut chunk = [0; 1024];
        loop {
            match self.pipe.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) if self.bytes.len() + n <= LIMIT => self.bytes.extend_from_slice(&chunk[..n]),
                Ok(_) => return Some(Err(Error::new("DEVICE_INPUT_INVALID"))),
                Err(e) if e.kind() == ErrorKind::WouldBlock => return None,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return Some(Err(Error::new("DEVICE_BRIDGE_UNAVAILABLE"))),
            }
        }
        match self.child.try_wait() {
            Ok(Some(status)) if status.success() => Some(Ok(std::mem::take(&mut self.bytes))),
            Ok(None) => None,
            _ => Some(Err(Error::new("DEVICE_BRIDGE_UNAVAILABLE"))),
        }
    }
    #[cfg(not(unix))]
    fn read(&mut self) -> Option<Result<Vec<u8>>> { Some(Err(Error::new("SOURCE_NOT_ADMITTED"))) }
}

// The transport owns its deadline and reaps its exact helper. At most one
// bounded completion can wait for the Store owner or for a same-unit decision.
struct Capture {
    unit: String,
    ticket: DeliveryTicket,
    epoch: u64,
    stop: Arc<AtomicBool>,
    reader: Option<std::thread::JoinHandle<Result<Vec<u8>>>>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(reader) = self.reader.take() { let _ = reader.join(); }
    }
}

#[derive(Default)]
pub(super) struct Receiver {
    pending: Option<Capture>,
    attempts: BTreeMap<String, (&'static str, String)>,
}

impl Receiver {
    pub fn pending(&self) -> bool { self.pending.is_some() }
    pub fn has_other_unit(&self, held: Option<&str>) -> bool {
        self.pending.as_ref().is_some_and(|capture| Some(capture.unit.as_str()) != held)
    }
    pub fn forget(&mut self, unit: &str) {
        if self.pending.as_ref().is_some_and(|job| job.unit == unit) {
            self.pending.take();
        }
        self.attempts.remove(unit);
    }
    pub fn cancel(&mut self, unit: &str, clock: &NativeClock) -> Result<()> {
        if self.pending.as_ref().is_none_or(|job| job.unit != unit) {return Err(Error::new("DEVICE_CAPTURE_NOT_PENDING"));}
        self.forget(unit);
        self.attempts.insert(unit.to_owned(), ("CANCELLED", clock.utc()));
        Ok(())
    }
    pub fn decorate(&self, unit: &str, view: &mut Value) {
        if let Some((outcome, at)) = self.attempts.get(unit) {
            view["outcome"] = json!(outcome);
            view["attempt_at"] = json!(at);
        }
    }
    #[cfg(unix)]
    pub fn start(&mut self, unit: &str, ticket: DeliveryTicket, mode: &str, epoch: u64, clock: &NativeClock) -> Result<()> {
        use std::os::fd::OwnedFd;
        use std::os::unix::net::UnixStream;
        if self.pending.is_some() {return Err(Error::new("DEVICE_BRIDGE_BUSY"));}
        let unavailable = |_| Error::new("DEVICE_BRIDGE_UNAVAILABLE");
        let exe = std::env::current_exe().map_err(unavailable)?;
        let helper = exe.parent().and_then(std::path::Path::parent)
            .ok_or(Error::new("DEVICE_BRIDGE_UNAVAILABLE"))?.join("Helpers/ptds-soma-fixture");
        let (pipe, writer) = UnixStream::pair().map_err(unavailable)?;
        pipe.set_nonblocking(true).map_err(unavailable)?;
        let timestamp = clock.utc();
        let capture = NativeIds.next()?;
        let mut command = Command::new(helper);
        if cfg!(feature = "engineering") && option_env!("PTDS_UNIFIED_OWNER_ROOT").is_some() {
            let root = crate::imports::root().ok_or(Error::new("ENGINEERING_FIXTURE_REQUIRED"))?;
            let controls = root.join("fixtures/fixture-control");
            if controls.canonicalize().ok().as_ref() != Some(&controls) { return Err(Error::new("ENGINEERING_FIXTURE_REQUIRED")); }
            command.current_dir(controls);
        }
        command.env_clear().args([unit, mode, &capture, &timestamp]);
        if option_env!("PTDS_UNIFIED_OWNER_ROOT").is_some() {
            command.arg(&ticket.grant).arg(ticket.generation.to_string());
        }
        let child = command
            .stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::from(OwnedFd::from(writer)))
            .spawn().map_err(unavailable)?;
        let mut transport = Transport { until: Instant::now() + DEADLINE, child, pipe, bytes: Vec::new() };
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let reader = std::thread::Builder::new().name("soma-fixture-reader".into()).spawn(move || {
            loop {
                if stopped.load(Ordering::Acquire) { return Err(Error::new("CANCELLED")); }
                if let Some(bytes) = transport.read() { return bytes; }
                std::thread::sleep(Duration::from_millis(10));
            }
        }).map_err(unavailable)?;
        self.pending = Some(Capture { unit: unit.to_owned(), ticket, epoch, stop, reader: Some(reader) });
        self.attempts.insert(unit.to_owned(), ("RECEIVING", timestamp));
        Ok(())
    }
    #[cfg(not(unix))]
    pub fn start(&mut self, _: &str, _: DeliveryTicket, _: &str, _: u64, _: &NativeClock) -> Result<()> {
        Err(Error::new("SOURCE_NOT_ADMITTED"))
    }

    // A held unit can finish transport, but only its Store owner can publish.
    fn poll(&mut self, store: &mut ptds_sqlite::Store, session: &ptds_app::commands::Session,
            epoch: &AtomicU64, closing: &AtomicBool, clock: &NativeClock, held: Option<&str>) -> Option<(String, Result<Value>)> {
        let job = self.pending.as_mut()?;
        let expected = job.epoch;
        let cancelled = || closing.load(Ordering::SeqCst) || epoch.load(Ordering::SeqCst) != expected;
        if !cancelled() && (held == Some(job.unit.as_str()) || !job.reader.as_ref()?.is_finished()) { return None; }
        let mut job = self.pending.take()?;
        let bytes = if cancelled() { Err(Error::new("CANCELLED")) } else {
            job.reader.take()?.join().unwrap_or(Err(Error::new("DEVICE_BRIDGE_UNAVAILABLE")))
        };
        let unit = job.unit.clone();
        let result = bytes.and_then(|buf| {
            if cancelled() {return Err(Error::new("CANCELLED"));}
            if option_env!("PTDS_UNIFIED_OWNER_ROOT").is_some() && buf == b"PTDS-SOMA-STALE/1" {
                return Err(Error::new("DEVICE_PREVIOUS_PAIRING"));
            }
            let Some(raw) = device::soma_spo2(&unit, &buf)? else { return Ok(None); };
            super::device_sources::check_capability(store,session,"SOMA",clock)?;
            let receipt = store.save_device_delivery(session, &job.ticket, raw, &NativeIds, clock, &cancelled)?;
            if receipt["state"] != "COMMITTED" {return Err(Error::new("UNKNOWN"));}
            receipt["request_id"].as_str().map(|id| Some(id.to_owned())).ok_or(Error::new("UNKNOWN"))
        });
        drop(job);
        let (status, request) = match result { Ok(Some(id)) => ("COMMITTED", Some(id)), Ok(None) => ("INVALID_READING", None), Err(e) => (e.code, None) };
        self.attempts.insert(unit.clone(), (status, clock.utc()));
        let view = store.device_view(session, device::SOMA, &unit, clock).map(|mut view| {
            self.decorate(&unit, &mut view);
            json!({"brand":"SOMA","unit":unit,"view":view,"committed_request":request})
        });
        Some((unit, view))
    }
}

pub(super) struct DeliveryLoop<'a> {
    pub receiver: &'a mut Receiver,
    pub epoch: &'a AtomicU64,
    pub closing: &'a AtomicBool,
    pub view: &'a Mutex<View>,
    pub analysis: &'a mut analysis::AnalysisQueue,
}
impl DeliveryLoop<'_> {
    /// The reviewer borrows only the session. The current worker remains the sole Store owner.
    pub fn during_review<T: Send>(&mut self, store: &mut ptds_sqlite::Store,
        session: &ptds_app::commands::Session, clock: &NativeClock, held: Option<&str>,
        confirm: impl FnOnce() -> Result<T> + Send) -> Result<T> {
        let epoch = self.epoch.load(Ordering::SeqCst);
        let decision = if self.receiver.has_other_unit(held) {
            std::thread::scope(|scope| {
                let review = std::thread::Builder::new().name("interactive-confirmation".into())
                    .spawn_scoped(scope, confirm).map_err(|_| Error::new("HOST_UNAVAILABLE"))?;
                while self.receiver.pending() && !review.is_finished() {
                    self.advance(store, session, clock, held);
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                review.join().map_err(|_| Error::new("HOST_UNAVAILABLE"))?
            })?
        } else {
            confirm()?
        };
        if self.closing.load(Ordering::SeqCst) || self.epoch.load(Ordering::SeqCst) != epoch {
            return Err(Error::new("CANCELLED"));
        }
        Ok(decision)
    }

    pub fn advance(&mut self, store: &mut ptds_sqlite::Store, session: &ptds_app::commands::Session, clock: &NativeClock, held: Option<&str>) {
        let Some((unit, result)) = self.receiver.poll(store, session, self.epoch, self.closing, clock, held) else { return };
        let result = result.map(|device| {
            let revision = if device["view"]["outcome"] == "COMMITTED" {
                self.analysis.schedule();
                store.revision_for_confirmation().ok()
            } else { None };
            (device, revision)
        });
        let mut view = self.view.lock().unwrap();
        match result {
            Ok((device, revision)) => {
                if let Some(revision) = revision { view.state["catalog_revision"] = json!(revision); }
                if device["view"]["outcome"] == "COMMITTED" && view.pending.is_some()
                    && let Some(id) = device["committed_request"].as_str()
                    && let Some(receipt) = device["view"]["receipts"].as_array().and_then(|rs| rs.iter().find(|r| r["request"] == id))
                {
                    view.review["device_save"] = json!({"unit":unit,"request":receipt["request"],"at":receipt["at"]});
                }
                if view.state["device_setup"]["unit"] == unit { view.state["device_setup"] = device.clone(); }
                view.state["device_activity"][&unit] = device;
            }
            Err(error) => {
                view.state["device_activity"][&unit] = Value::Null;
                view.error = Some(error.code.into());
            }
        }
    }
}
