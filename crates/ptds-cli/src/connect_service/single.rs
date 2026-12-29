//! Explicit local-host operations. An existing connection or a successful CHECK
//! alone is never a SAVE. No reconnection, timer, cursor advance or job retry.
use super::*;
use crate::connect_auth_transport::{WhoopCalendar, WhoopSleepPages};
use ptds_app::{
    commands::{Context, Receipt},
    connect_contract::{OURA_MOI_PROFILE, unix},
    ingest::Candidate,
    ports::ReviewKind,
    provider_api::CompleteWindow,
    single_batch::LocalDays,
};

#[derive(Default)]
pub(super) struct SingleBatch {
    // Recovery anchor only. An old number does not identify a new save.
    original: Option<String>,
    file_cancelled: bool,
    recovery_error: Option<&'static str>,
    input_error: Option<&'static str>,
    lookup_provider: Option<&'static str>,
    checked: Option<CheckedSleep>,
    lookup: Value,
}

struct CheckedSleep {
    period: LocalDays,
    context: Context,
    connection: String,
    generation: String,
    revision: i64,
    // Transient account binding only. No response, cursor, measurements or
    // content fingerprint in the CHECK receipt, view, or persisted state.
    account: Option<i64>,
}

pub struct SleepBatch {
    pending: WhoopForeground,
    binding: CheckedSleep,
    save: bool,
}

impl SleepBatch {
    pub fn plan(&self) -> &ptds_app::provider_api::FetchPlan { self.pending.plan() }
}

fn selection(period: &LocalDays) -> Value {
    json!({"start_day":period.window().start_day,"end_day":period.window().end_day,"zone":period.zone()})
}

fn file_receipt(r: Receipt) -> Value {
    json!({"source":"本人官方导出","request":r.request_id,"state":r.status,"count":r.observations.len()})
}

impl ConnectService {
    fn file_profile(&self) -> bool { self.admission.release().format == OURA_MOI_PROFILE }

    fn sleep_profile(&self) -> bool {
        let policy = &self.admission.release().app_policy;
        policy.scoped_foreground_sleep() && !self.health_schema10()
            && !self.admission.profile().whoop_standing()
            && (!policy.dual_standing() || !self.admission.is_production())
    }

    pub(super) fn forget_sleep_check(&mut self) { self.single.checked = None; }

    // Recovery does not require a live bearer, a live CHECK, or today's date.
    // Keep the durable number even if delivery of the first result was lost.
    fn original_request(&mut self, clock: &dyn Clock) -> Result<Option<String>> {
        let session = &self.flow.session;
        if self.file_profile() {
            Ok(self.flow.store.official_file_lookup(session, None, &clock.utc())?.map(|r| r.request_id))
        } else if self.sleep_profile() {
            self.flow.store.foreground_sleep_request(session, None, &clock.utc())
        } else {
            Ok(None)
        }
    }

    pub(super) fn recover_batch_requests(&mut self, clock: &dyn Clock) {
        self.single.input_error = self.local_input(clock).err().map(|e| e.code);
        match self.original_request(clock) {
            Ok(original) => {
                if original.is_some() { self.single.original = original; }
                self.single.recovery_error = None;
            }
            Err(error) => self.single.recovery_error = Some(error.code),
        }
    }

    fn local_input(&self, clock: &dyn Clock) -> Result<()> {
        if self.flow.session.release_channel()? != "LOCAL_HOST_UI" {
            return Err(Error::new("SOURCE_NOT_ADMITTED"));
        }
        self.admission.current(unix(clock)?)
    }

    // A previous official file or durable foreground SAVE in this branch is
    // recovery-only. No attempt to infer a fresh quota from a restart.
    fn unused(&mut self, clock: &dyn Clock) -> Result<()> {
        self.local_input(clock)?;
        self.recover_batch_requests(clock);
        if let Some(code) = self.single.recovery_error { return Err(Error::new(code)); }
        if self.single.original.is_some() { return Err(Error::new("QUERY_ORIGINAL_REQUEST")); }
        Ok(())
    }

    pub(super) fn add_batch_view(&self, state: &mut Value) {
        if self.flow.session.release_channel().ok() != Some("LOCAL_HOST_UI") { return; }
        let file = self.file_profile();
        let sleep = self.sleep_profile();
        let phase = &state["providers"]["WHOOP"]["state"];
        let checked = self.single.checked.as_ref().filter(|c| {
            phase == "CHECKED_NOT_SAVED" && self.binding_for("WHOOP").is_some_and(|b|
                b.connection_id == c.connection && b.generation == c.generation && b.context == c.context)
        });
        let reason = if !file && !sleep { "PROFILE_REQUIRED" }
            else if self.single.recovery_error.is_some() { "RECEIPT_UNAVAILABLE" }
            else if self.single.original.is_some() { "QUERY_ORIGINAL_REQUEST" }
            else if let Some(error) = self.single.input_error { error }
            else if file { "READY" }
            else if self.provider_access_ready("WHOOP").is_err() { "QUERY_ORIGINAL_AUTH_FIRST" }
            else if self.binding_for("WHOOP").is_none() { "REAUTH_REQUIRED" }
            else if matches!(phase.as_str(),Some("SYNCING"|"CHECKING")) { "BUSY" }
            else if phase == "PAUSED" { "WHOOP_SLEEP_PAUSED" }
            else { "READY" };
        state["single_batch"] = json!({
            "file":file,"sleep":sleep,"reason":reason,"original":self.single.original,
            "file_cancelled":self.single.file_cancelled,
            "checked":checked.map(|c|selection(&c.period)), "lookup":self.single.lookup,
            "lookup_provider":self.single.lookup_provider
        });
    }

    pub fn lookup_file(&mut self, request: Option<&str>, clock: &dyn Clock) -> Result<Value> {
        self.single.lookup = Value::Null;
        if !self.file_profile() { return Err(Error::new("SOURCE_NOT_ADMITTED")); }
        let stored = self.flow.store.official_file_lookup(&self.flow.session, request, &clock.utc())?;
        self.single.lookup_provider = Some("OURA");
        self.single.lookup = stored.map(file_receipt)
            .unwrap_or_else(|| json!({"request":request,"state":"NOT_FOUND"}));
        self.recover_batch_requests(clock);
        Ok(self.single.lookup.clone())
    }

    /// The exact path is independent of the 40-row history and of OAuth.
    pub fn lookup_sleep(&mut self, request: Option<&str>, clock: &dyn Clock) -> Result<Value> {
        self.single.lookup = Value::Null;
        if !self.whoop_sleep_enabled() { return Err(Error::new("PROVIDER_NOT_AVAILABLE")); }
        let session = &self.flow.session;
        let reserved = if self.sleep_profile() {
            self.flow.store.foreground_sleep_request(session, request, &clock.utc())?
        } else { None };
        let exact = request.or(reserved.as_deref());
        let saves = self.flow.store.whoop_sleep_saves(session, exact, &clock.utc())?;
        let result = if let Some(receipt) = saves.get(0) {
            receipt.clone()
        } else if let Some(id) = reserved.as_deref() {
            let status = self.flow.store.request_status(session, id, &clock.utc())?;
            if status["kind"] != "PROVIDER_SYNC" || status["request_id"] != id {
                return Err(Error::new("PROVIDER_HISTORY"));
            }
            json!({"request":id,"state":status["state"],"outcome":status["outcome"]})
        } else { json!({"request":request,"state":"NOT_FOUND"}) };
        self.single.lookup_provider = Some("WHOOP");
        self.single.lookup = result.clone();
        self.recover_batch_requests(clock);
        Ok(result)
    }

    /// Check before asking the host to open a file picker. Recheck the same
    /// selection after selection, before review and after the user responds.
    pub fn file_window(&mut self, start: &str, end: &str, clock: &dyn Clock) -> Result<LocalDays> {
        if !self.file_profile() { return Err(Error::new("SOURCE_NOT_ADMITTED")); }
        self.unused(clock)?;
        self.single.lookup = Value::Null;
        self.single.file_cancelled = false;
        LocalDays::select(start, end, clock)
    }

    pub fn member_export_in(&mut self, bytes: Vec<u8>, period: &LocalDays, review: &mut dyn Review,
        ids: &dyn Ids, clock: &dyn Clock, cancel: &dyn Fn() -> bool) -> Result<Value>
    {
        if !self.file_profile() { return Err(Error::new("SOURCE_NOT_ADMITTED")); }
        self.unused(clock)?;
        period.recheck(clock)?;
        if cancel() { return Err(Error::new("CANCELLED")); }
        let (candidate, file) = ptds_app::official_oura::inspect(bytes, &self.admission.profile().nature, period)?;
        // A receipt from outside this branch cannot silently become a new ingest.
        if self.flow.store.official_file_receipt(&self.flow.session, Some(&candidate.original.sha256),
            &clock.utc())?.is_some() { return Err(Error::new("QUERY_ORIGINAL_REQUEST")); }
        let summary = json!({"single":selection(period),"rows":file.retained_rows,"steps":file.steps,
            "segments":file.sleep_segments,"naps":file.naps,"summaries":file.summaries});
        self.save_official(candidate, summary, Some(period), review, ids, clock, cancel)
    }

    pub(super) fn save_official(&mut self, candidate: Candidate, summary: Value, period: Option<&LocalDays>,
        review: &mut dyn Review, ids: &dyn Ids, clock: &dyn Clock, cancel: &dyn Fn() -> bool) -> Result<Value>
    {
        struct FileReview<'a> { review: &'a mut dyn Review, summary: String }
        impl Review for FileReview<'_> {
            fn confirm(&mut self, op: &str, id: &str, _: &str) -> Result<ReviewKind> {
                if op != "SAVE" { return Err(Error::new("BINDING_MISMATCH")); }
                self.review.confirm("OFFICIAL_FILE_SAVE", id, &self.summary)
            }
        }
        let mut gate = FileReview { review, summary: summary.to_string() };
        let id = self.flow.session.ingest(candidate, ids, clock)?;
        let result = (|| {
            if cancel() { return Err(Error::new("CANCELLED")); }
            let mut save = self.flow.session.prepare_save(&id, &mut gate, clock)?;
            if let Some(period) = period {
                self.local_input(clock)?;
                period.recheck(clock)?;
                if cancel() { return Err(Error::new("CANCELLED")); }
                self.single.file_cancelled = false;
            }
            let outcome = self.flow.store.save(&self.flow.session, &mut save, clock, cancel);
            if period.is_some() {
                match &outcome {
                    Ok(r) => self.single.original = Some(r.request_id.clone()),
                    // Only an explicit rollback proves the number was not committed.
                    Err(e) if e.code == "CANCELLED_NOT_COMMITTED" => self.single.file_cancelled = true,
                    Err(_) => self.single.original = Some(save.request().to_owned()),
                }
            }
            outcome
        })();
        self.flow.session.cancel_preview(&id)?;
        let receipt = file_receipt(result?);
        if period.is_some() {
            self.single.lookup_provider = Some("OURA");
            self.single.lookup = receipt.clone();
        }
        Ok(receipt)
    }

    pub fn begin_sleep_batch(&mut self, save: bool, start: &str, end: &str, vault: &dyn Vault,
        review: &mut dyn Review, ids: &dyn Ids, clock: &dyn Clock, cancel: &dyn Fn() -> bool)
        -> Result<(SleepBatch, WhoopSleepPages)>
    {
        if !self.sleep_profile() { return Err(Error::new("PROVIDER_NOT_AVAILABLE")); }
        self.select_connection("WHOOP")?;
        if matches!(self.phase, "SYNCING" | "CHECKING") { return Err(Error::new("HOST_BUSY")); }
        let checked = self.single.checked.take();
        self.single.lookup = Value::Null;
        if !save { self.flow.cancel_check(clock)?; }
        let attempt = (|| {
            self.local_input(clock)?;
            self.access_ready()?;
            if cancel() { return Err(Error::new("CANCELLED")); }
            let period = LocalDays::select(start, end, clock)?;
            let active = self.connection.as_ref().ok_or_else(|| Error::new("REAUTH_REQUIRED"))?;
            let mut binding = CheckedSleep {
                period, context: self.flow.session.context()?.clone(),
                connection: active.connection_id.clone(), generation: active.generation.clone(),
                revision: self.flow.store.whoop_sleep_revision(&self.flow.session, &active.connection_id)?,
                account: None,
            };
            if save {
                let proof = checked.ok_or_else(|| Error::new("CHECK_REQUIRED"))?;
                if binding.period != proof.period { return Err(Error::new("LOCAL_WINDOW_CHANGED")); }
                if binding.context != proof.context || binding.connection != proof.connection
                    || binding.generation != proof.generation || binding.revision != proof.revision {
                    return Err(Error::new("PROVIDER_BINDING"));
                }
                binding.account = proof.account;
            }
            let last = self.flow.store.completed_provider_day(&self.flow.session, &binding.connection, &clock.utc())?;
            binding.period.check_progress(last.as_deref())?;
            self.unused(clock)?;
            let mut gate = WindowReview { review, clock, cancel, period: &binding.period };
            let (pending, mut pages) = self.begin_dual_whoop(save, binding.period.window().clone(),
                vault, &mut gate, ids, clock)?;
            if save { self.single.original = Some(pending.plan().request_id.clone()); }
            let valid = (|| {
                if cancel() { return Err(Error::new("CANCELLED")); }
                self.local_input(clock)?;
                binding.period.recheck(clock)?;
                if pending.plan().window != *binding.period.window()
                    || !matches!(&pages.calendar, WhoopCalendar::Iana(name) if name == binding.period.zone()) {
                    return Err(Error::new("LOCAL_WINDOW_CHANGED"));
                }
                Ok(())
            })();
            if let Err(e) = valid {
                self.finish_dual_whoop(pending, Err(e.clone()), ids, clock, cancel)?;
                return Err(e);
            }
            pages.calendar = WhoopCalendar::Reviewed(binding.period.clone());
            pages.account = binding.account;
            Ok((SleepBatch { pending, binding, save }, pages))
        })();
        if attempt.is_err() {
            // A declined/expired/mismatched SAVE never restores an earlier CHECK.
            if self.phase == "CHECKED_NOT_SAVED" { self.phase = "CHECK_REQUIRED"; }
            self.flow.cancel_check(clock)?;
            if save { self.recover_batch_requests(clock); }
        }
        attempt
    }

    pub fn finish_sleep_batch(&mut self, batch: SleepBatch, result: Result<CompleteWindow>,
        ids: &dyn Ids, clock: &dyn Clock, cancel: &dyn Fn() -> bool) -> Result<Value>
    {
        let SleepBatch { pending, mut binding, save } = batch;
        let validated = result.and_then(|complete| {
            if cancel() { return Err(Error::new("CANCELLED")); }
            self.local_input(clock)?;
            binding.period.recheck(clock)?;
            if complete.plan() != pending.plan() { return Err(Error::new("PROVIDER_BINDING")); }
            binding.account = Some(ptds_app::whoop::foreground_account(&complete, &binding.period, binding.account)?);
            Ok(complete)
        });
        // Settle failures through the original Store flow too, including a
        // post-fetch zone change, withdrawal, wrong subject or late response.
        if save { self.single.lookup = Value::Null; }
        self.finish_dual_whoop(pending, validated, ids, clock, cancel)?;
        if !save && self.state()["providers"]["WHOOP"]["state"] == "CHECKED_NOT_SAVED" {
            self.single.checked = Some(binding);
        }
        Ok(self.state())
    }
}

struct WindowReview<'a> {
    review: &'a mut dyn Review,
    period: &'a LocalDays,
    clock: &'a dyn Clock,
    cancel: &'a dyn Fn() -> bool,
}
impl Review for WindowReview<'_> {
    fn confirm(&mut self, op: &str, request: &str, summary: &str) -> Result<ReviewKind> {
        if (self.cancel)() { return Err(Error::new("CANCELLED")); }
        self.period.recheck(self.clock)?;
        let mut detail: Value = serde_json::from_str(summary).map_err(|_| Error::new("REVIEW_FORMAT"))?;
        if !detail.is_object() { return Err(Error::new("REVIEW_FORMAT")); }
        if matches!(op, "PROVIDER_CHECK" | "GRANT_START") {
            detail["single"] = selection(self.period);
        }
        let answer = self.review.confirm(op, request, &detail.to_string())?;
        if (self.cancel)() { return Err(Error::new("CANCELLED")); }
        self.period.recheck(self.clock)?;
        Ok(answer)
    }
}
