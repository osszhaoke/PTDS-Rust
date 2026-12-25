//! Fixed offline rehearsal for the engineering host. A lookup may specify only
//! its local request ID. No input or binding via IPC. Keep the release gates,
//! CHECK/SAVE challenge, two native transactions and audited catalog reads.
use super::{Bridge, ConnectService, NativeClock, NativeIds, Vault};
use ptds_app::{
    canonical::sha256, commands::{Context, Receipt, Session}, connect_contract::RuntimeAdmission,
    device_comparison::export::SleepPair, ports::{Clock, Review, ReviewKind},
    provider_api::{Collection, FetchService, PageRequest, Transport},
    single_batch::LocalDays, Error, Result,
};
use ptds_sqlite::Store;
use serde_json::{Value, json};

const FROM: &str = "2026-12-17";
const UNTIL: &str = "2026-12-23";
const SAMPLE: Option<&str> = option_env!("PTDS_OFFLINE_SLEEP_SAMPLE");
const DIGEST: &str = "fba62b632db8ef9b2ff4af96359c4b698117cdae2a203279799712d1d790848c";

pub(super) fn enabled() -> bool { SAMPLE.is_some() }
pub(super) fn known(op: &str) -> bool {
    enabled() && matches!(op, "SAMPLE_FILE_CHECK" | "SAMPLE_FILE_SAVE"
        | "SAMPLE_WHOOP_CHECK" | "SAMPLE_WHOOP_SAVE"
        | "SAMPLE_FILE_LOOKUP" | "SAMPLE_WHOOP_LOOKUP")
}

fn invalid() -> Error { Error::new("SOURCE_NOT_ADMITTED") }

fn load(store: &Store, session: &Session) -> Result<Value> {
    if (!cfg!(feature="offline-sleep-rehearsal") && option_env!("PTDS_SYNTHETIC_DUAL_STANDING") != Some("1"))
        || option_env!("PTDS_SYNTHETIC_SLEEP_PAIR").is_some()
        || store.scope().is_production() || !store.scope().is_connect()
        || crate::imports::root() != Some(store.scope().root())
        || session.release_channel()? != "LOCAL_HOST_UI"
    { return Err(invalid()); }
    let raw = SAMPLE.filter(|s| s.len() == 13_077 && sha256(s.as_bytes()) == DIGEST)
        .ok_or_else(invalid)?;
    serde_json::from_str(raw).map_err(|_| invalid())
}

fn dates(clock: &dyn Clock) -> Result<LocalDays> {
    let p = LocalDays::select(FROM, UNTIL, clock)?;
    if p.zone() != "Asia/Shanghai" || p.bounds()? != (
        "2026-12-17T00:00:00+08:00".into(), "2026-12-24T00:00:00+08:00".into()
    ) { return Err(Error::new("LOCAL_WINDOW_CHANGED")); }
    Ok(p)
}

// This restriction applies to a new input, not to looking up a prior result.
fn input_day(admission: &RuntimeAdmission, clock: &NativeClock) -> Result<String> {
    let now = clock.utc();
    admission.current(ptds_app::connect_contract::unix_at(&now)?)?;
    Ok(ptds_app::oura_calendar::vendor_today(&now, &clock.oura_zone()?)?.to_string())
}

// A scoped reservation is a recovery address, not a saved sleep. Require the
// exact WHOOP sleep receipt, not just a generic job labelled COMMITTED.
fn foreground_state(store: &mut Store, session: &Session, id: &str, utc: &str)
    -> Result<&'static str>
{
    let receipts = store.whoop_sleep_saves(session, Some(id), utc)?;
    if let Some(row) = receipts.get(0) {
        if row["request"] != id || row["state"] != "COMMITTED" { return Err(invalid()); }
        return Ok("COMMITTED");
    }
    let status = store.request_status(session, id, utc)?;
    if status["request_id"] != id || status["kind"] != "PROVIDER_SYNC" { return Err(invalid()); }
    Ok(match status["state"].as_str() {
        Some("CANCELLED") if status["outcome"] == "UNCHANGED" => "UNCHANGED",
        Some("FAILED") => "FAILED",
        Some("CANCELLED") => "CANCELLED",
        Some("PENDING") => "PENDING",
        Some("INTERRUPTED") => "INTERRUPTED",
        _ => "UNKNOWN",
    })
}

// Only the offline exercise exposes this pair. A grant confirms a scope;
// the distinct reserved request and its durable receipt identify a save.
#[cfg(feature = "offline-sleep-rehearsal")]
fn committed_sleep(status: &Value, ctx: &Context, id: &str) -> Option<Value> {
    let receipt = &status["receipt"];
    let plan: ptds_app::provider_api::FetchPlan =
        serde_json::from_value(receipt["plan"].clone()).ok()?;
    if status["request_id"] != id || status["kind"] != "PROVIDER_SYNC"
        || status["state"] != "COMMITTED" || status["durability"] != "PERSISTED"
        || receipt["request_id"] != id || receipt["state"] != "COMMITTED"
        || receipt["command_digest"] != plan.digest().ok()?
        || plan.context != *ctx || plan.nature != "SYNTHETIC"
        || plan.request_id != id || plan.permission_id == id || plan.permission_revision != "1"
    { return None; }
    Some(json!({"request":id, "permission_id":plan.permission_id, "state":"COMMITTED"}))
}

struct Pages<'a> {
    admission: &'a RuntimeAdmission,
    clock: &'a NativeClock,
    input: &'a Value,
    day: &'a str,
    index: usize,
}
impl Transport for Pages<'_> {
    fn provider(&self) -> &str { "WHOOP" }
    fn whoop_release(&self) -> Option<&RuntimeAdmission> { Some(self.admission) }
    fn uses_whoop_v2(&self) -> bool { true }
    fn page(&mut self, r: PageRequest<'_>, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        if cancel() { return Err(Error::new("CANCELLED")); }
        let key = match (self.index, r.next_token) {
            (0, None) => "whoop-1.json",
            (1, Some("synthetic-next")) => "whoop-2.json",
            _ => return Err(invalid()),
        };
        let p = dates(self.clock)?;
        if input_day(self.admission, self.clock)? != self.day {
            return Err(Error::new("LOCAL_WINDOW_CHANGED"));
        }
        if r.collection != Collection::Sleep ||
            p.sleep_query(&r.plan.window, self.clock)?.wire()? != p.bounds()?
        { return Err(invalid()); }
        self.index += 1;
        Ok(self.input[key].as_str().ok_or_else(invalid)?.as_bytes().to_vec())
    }
}

struct Prompt<'a> {
    bridge: &'a mut Bridge,
    operation: &'static str,
    check: &'a Check,
    admission: &'a RuntimeAdmission,
    clock: &'a NativeClock,
    approved: Option<String>,
}
impl Review for Prompt<'_> {
    fn confirm(&mut self, op: &str, id: &str, text: &str) -> Result<ReviewKind> {
        if op != self.operation { return Err(invalid()); }
        self.check.current(self.admission, self.clock)?;
        let mut detail: Value = serde_json::from_str(text).map_err(|_| invalid())?;
        detail["offline_sleep_sample"] = json!(true);
        let answer = self.bridge.confirm(op, id, &detail.to_string());
        eprintln!("R410_REVIEW {}", json!({"operation":op,"review_request":id,
            "decision":answer.as_ref().err().map_or("APPROVED", |e| e.code)}));
        let reply = answer?;
        if !matches!(reply, ReviewKind::InteractiveUnverified) { return Err(invalid()); }
        self.check.current(self.admission, self.clock)?;
        if op == "SYNTHETIC_SLEEP_FILE" { self.approved = Some(id.to_owned()); }
        // The engineering-only file port also demands an interactive approval.
        if op == "SYNTHETIC_SLEEP_FILE" { Ok(ReviewKind::Engineering) } else { Ok(reply) }
    }
}

#[derive(PartialEq, Eq)]
struct Check {
    file: bool,
    epoch: u64,
    context: Context,
    revision: String,
    period: LocalDays,
    day: String,
}

impl Check {
    fn current(&self, admission: &RuntimeAdmission, clock: &NativeClock) -> Result<()> {
        self.period.recheck(clock)?;
        if input_day(admission, clock)? != self.day { return Err(Error::new("LOCAL_WINDOW_CHANGED")); }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Demo {
    checked: Option<Check>,
    queried: Option<String>,
    // A file whose transaction result could not be determined in this process.
    // A declined prompt never supplies a save number.
    uncertain_file: Option<(Context, String)>,
}

impl Demo {
    pub(super) fn reset(&mut self) {
        self.checked = None;
        self.queried = None;
    }

    fn held(&self, ctx: &Context) -> Option<&str> {
        self.uncertain_file.as_ref().filter(|(c,_)| c == ctx).map(|(_,id)|id.as_str())
    }

    fn lookup(&mut self, file: bool, s: &mut ConnectService, id: &str, clock: &NativeClock) -> Result<Value> {
        let flow = &mut s.flow;
        let utc = clock.utc();
        let status = if file {
            match flow.store.official_file_lookup(&flow.session, Some(id), &utc)? {
                Some(r) if r.request_id == id => r.status,
                None if self.held(flow.session.context()?) == Some(id) => "UNKNOWN".to_owned(),
                _ => return Err(Error::new("QUERY_ORIGINAL_REQUEST")),
            }
        } else {
            if flow.store.foreground_sleep_request(&flow.session, Some(id), &utc)?.as_deref() != Some(id) {
                return Err(Error::new("QUERY_ORIGINAL_REQUEST"));
            }
            foreground_state(&mut flow.store, &flow.session, id, &utc)?.to_owned()
        };
        // Older sessions can still look up a receipt, without attributing
        // their grant to a prompt in the current session.
        #[cfg(feature = "offline-sleep-rehearsal")]
        let original = if !file && status == "COMMITTED" {
            let result = flow.store.request_status(&flow.session, id, &utc)?;
            committed_sleep(&result, flow.session.context()?, id)
        } else { None };
        let revision = flow.store.revision_for_confirmation()?;
        eprintln!("R410_LOOKUP {}", json!({"operation":if file {"SAMPLE_FILE_LOOKUP"} else {"SAMPLE_WHOOP_LOOKUP"},
            "request":id,"state":status,"revision":revision}));
        self.queried = Some(id.to_owned());
        let mut state = s.state();
        state["sample_request"] = json!({"request":id,"state":status});
        #[cfg(feature = "offline-sleep-rehearsal")]
        if let Some(receipt) = original { state["sample_request"] = receipt; }
        state["catalog_revision"] = json!(revision);
        Ok(state)
    }

    pub(super) fn act(&mut self, op: &str, args: &Value, s: &mut ConnectService, admission: &RuntimeAdmission,
        vault: &dyn Vault, bridge: &mut Bridge, clock: &NativeClock, epoch: u64,
        cancel: &dyn Fn() -> bool) -> Result<Value> {
        self.queried = None;
        if admission.is_production() || !admission.release().app_policy.dual_standing()
            || !known(op) || cancel()
        { return Err(invalid()); }
        let flow = &mut s.flow;
        let input = load(&flow.store, &flow.session)?;
        let file = op.starts_with("SAMPLE_FILE_");
        let q = args.as_object().ok_or_else(invalid)?;
        if op.ends_with("_LOOKUP") {
            let id = q.get("request").and_then(Value::as_str)
                .filter(|id| q.len()==1 && id.len()==32 && id.bytes().all(|c|c.is_ascii_hexdigit()))
                .ok_or_else(invalid)?;
            return self.lookup(file,s,id,clock);
        }
        if !q.is_empty() { return Err(invalid()); }
        let prev = self.checked.take();
        let context = flow.session.context()?.clone();
        let save = op.ends_with("_SAVE");
        let prior = if file {
            flow.store.official_file_lookup(&flow.session, None, &clock.utc())?.map(|r|r.request_id)
                .or_else(|| self.held(&context).map(str::to_owned))
        } else {
            flow.store.foreground_sleep_request(&flow.session, None, &clock.utc())?
        };
        if let Some(id) = prior {
            // An existing request, even if unresolved, is a lookup, never a second write.
            return self.lookup(file,s,&id,clock);
        }
        let check = Check {
            file, epoch, context, day: input_day(admission, clock)?,
            revision: flow.store.revision_for_confirmation()?, period: dates(clock)?,
        };
        if save && prev.as_ref() != Some(&check) { return Err(Error::new("CHECK_REQUIRED")); }
        let request;
        #[cfg(feature = "offline-sleep-rehearsal")]
        let mut committed = None;
        if check.file {
            let bytes = input["oura.csv"].as_str().ok_or_else(invalid)?.as_bytes().to_vec();
            if save {
                let mut prompt = Prompt { bridge, operation:"SYNTHETIC_SLEEP_FILE",
                    check:&check, admission, clock, approved:None };
                let result = flow.store.save_synthetic_sleep_file(
                    &mut flow.session, bytes, &check.period, &mut prompt, &NativeIds, clock, cancel);
                if let Err(e) = &result
                    && matches!(e.code, "UNKNOWN" | "DELIVERY_UNKNOWN" | "HOST_DELIVERY_UNKNOWN")
                    && let Some(id) = prompt.approved
                {
                    self.uncertain_file = Some((check.context.clone(), id));
                }
                request = Some(result?.request_id);
            } else {
                let (_, summary) = ptds_app::official_oura::inspect(bytes, "SYNTHETIC", &check.period)?;
                if summary.sleep_segments != 6 || summary.naps != 1 || summary.retained_rows != 7 {
                    return Err(invalid());
                }
                request = None;
            }
        } else {
            let op = if save { "GRANT_START" } else { "PROVIDER_CHECK" };
            let (batch, unused) = s.begin_sleep_batch(save, FROM, UNTIL, vault,
                &mut Prompt { bridge, operation:op, check:&check, admission, clock, approved:None },
                &NativeIds, clock, cancel)?;
            drop(unused);
            let plan = batch.plan().clone();
            // GRANT_START confirms the permission scope. Only the reserved
            // foreground plan supplies the durable save number.
            eprintln!("R410_PLAN {}", json!({"operation":op, "request":plan.request_id,
                "review_request":if save {&plan.permission_id} else {&plan.request_id}}));
            request = Some(plan.request_id.clone());
            #[cfg(feature = "offline-sleep-rehearsal")]
            let grant = plan.permission_id.clone();
            let mut local = Pages { admission, clock, input: &input, day:&check.day, index: 0 };
            let result = FetchService::default().fetch(plan, &mut local, cancel)
                .and_then(|r| if local.index == 2 { Ok(r) } else { Err(invalid()) });
            let state = s.finish_sleep_batch(batch, result, &NativeIds, clock, cancel)?;
            #[cfg(feature = "offline-sleep-rehearsal")]
            if save && state["providers"]["WHOOP"]["state"] == "COMMITTED" {
                committed = committed_sleep(&state["result"], &check.context, request.as_deref().ok_or_else(invalid)?)
                    .filter(|r| r["permission_id"] == grant);
            }
            if !save && state["providers"]["WHOOP"]["state"] != "CHECKED_NOT_SAVED" {
                return Err(Error::new("CHECK_REQUIRED"));
            }
        }
        if cancel() {
            // A late cancellation cannot undo a transaction. Resolve the exact
            // original. An unavailable receipt never authorizes a resend.
            if save {
                let id = request.as_deref().ok_or_else(invalid)?;
                return self.lookup(file, s, id, clock);
            }
            return Err(Error::new("CANCELLED"));
        }
        if !save {
            check.current(admission, clock)?;
            self.checked = Some(check);
        }
        let mut state = s.state();
        #[cfg(feature = "offline-sleep-rehearsal")]
        if let Some(receipt) = committed { state["sample_request"] = receipt; }
        state["catalog_revision"] = json!(s.flow.store.revision_for_confirmation()?);
        eprintln!("R410_ACTION {}", json!({"operation":op,"request":request,"revision":state["catalog_revision"]}));
        Ok(state)
    }

    pub(super) fn publish(&mut self, state: &mut Value, s: &ConnectService, epoch: u64,
                          admission: &RuntimeAdmission, clock: &NativeClock) -> Result<()> {
        let ctx = s.flow.session.context()?;
        let revision = state["catalog_revision"].clone();
        let info = &mut state["analysis_cards"]["sleep_sample"];
        if let Some(id) = self.held(ctx) {
            if info["file"] == id && info["file_state"] == "COMMITTED" {
                self.uncertain_file = None;
            } else if info["file"].is_null() {
                info["file"] = json!(id);
                info["file_state"] = json!("UNKNOWN");
            } else { return Err(invalid()); }
        }
        if let Some(id) = self.queried.take() {
            for (key, outcome) in [("file","file_state"), ("foreground","foreground_state")] {
                if info[key] == id {
                    info["queried"] = json!(id);
                    if info[outcome] == "COMMITTED" { info["verified"] = json!(id); }
                }
            }
        }
        info["new_input"] = json!(input_day(admission, clock).is_ok() && dates(clock).is_ok());
        info["input_until"] = json!(admission.release().expires_unix);
        if let Some(check) = &self.checked {
            let source = if check.file { "file" } else { "foreground" };
            if check.epoch != epoch || check.context != *ctx || revision != check.revision
                || !info[source].is_null() || check.current(admission, clock).is_err()
            {
                self.reset();
            } else {
                info["checked"] = json!(if check.file { "OURA_EXPORT" } else { "WHOOP" });
                // Correlate the live check only. No new Store read, save ID or grant.
                #[cfg(feature = "offline-sleep-rehearsal")]
                if !check.file {
                    let live = s.state();
                    let result = &live["result"];
                    if live["providers"]["WHOOP"]["state"] == "CHECKED_NOT_SAVED"
                        && result["kind"] == "PROVIDER_CHECK" && result["state"] == "COMMITTED"
                        && result["durability"] == "PERSISTED" && result["receipt"].is_null()
                        && let Some(id) = result["request_id"].as_str()
                    {
                        info["checked_request"] = json!(id);
                    }
                }
            }
        }
        eprintln!("R410_CARDS {}", state["analysis_cards"]);
        Ok(())
    }
}

// The declaration fixes the two synthetic accounts, principal, purpose, exact
// page and row digests, vendor IDs, versions and classifications BEFORE launch.
// Fill only local addresses created by these transactions. The Store checks all
// original bytes and active revisions again in its single comparison snapshot.
fn resolve(mut template: Value, file: &Receipt, request: &str, provider: &Value,
           sources: &std::collections::BTreeMap<String, String>) -> Option<SleepPair> {
    if file.status != "COMMITTED" || provider["more"] != false { return None; }
    let rows = provider["records"].as_array()?;
    let mut obs = file.observations.iter();
    let facts = template["binding"]["facts"].as_array_mut()?;
    if facts.len() != rows.len() + file.observations.len() { return None; }
    for f in facts {
        let link = &mut f["link"];
        match link["brand"].as_str()? {
            "OURA" => {
                let r = obs.next()?;
                if r.revision != "1" { return None; }
                link["id"] = json!(r.observation_id);
                link["source"] = json!(file.source_id);
                link["origin"] = json!(file.source_id);
                link["original"] = json!(file.request_id);
            }
            "WHOOP" => {
                let mut matches = rows.iter().filter(|r| {
                    let loc = &r["location"]["location"];
                    r["status"] == "ACTIVE" && r["revision"] == link["revision"]
                        && r["day"] == link["day"] && loc["fetch_request_id"] == request
                        && loc["connection_id"] == link["origin"] && loc["vendor_id"] == link["vendor_id"]
                        && loc["content_version"] == link["version"]
                        && loc["response_sha256"] == link["source_sha256"]
                });
                let id = matches.next()?["id"].as_str()?;
                if matches.next().is_some() { return None; }
                link["id"] = json!(id);
                link["source"] = json!(sources.get(link["source_sha256"].as_str()?)?);
                link["original"] = json!(request);
            }
            _ => return None,
        }
    }
    if obs.next().is_some() { return None; }
    template["file"] = json!(file.request_id);
    template["foreground"] = json!(request);
    serde_json::from_value(template).ok()
}

pub(super) fn selection(store: &mut Store, session: &Session, utc: &str, clock: &NativeClock,
                        selected: bool) -> Result<(Value, Option<SleepPair>)> {
    let input = load(store, session)?;
    let file = store.official_file_lookup(session, None, utc)?;
    let whoop = store.foreground_sleep_request(session, None, utc)?;
    let status = whoop.as_deref().map(|id| foreground_state(store, session, id, utc)).transpose()?;
    let ready = file.as_ref().is_some_and(|r| r.status == "COMMITTED") && status == Some("COMMITTED");
    let mut info = json!({"from":FROM,"until":UNTIL,"zone":"Asia/Shanghai",
        "file":file.as_ref().map(|r|&r.request_id),"foreground":whoop,
        "file_state":file.as_ref().map(|r|&r.status),"foreground_state":status,
        "both_committed":ready});
    let (Some(f), Some(w)) = (file, whoop) else { return Ok((info,None)); };
    if !ready { return Ok((info,None)); }
    let Ok(period)=dates(clock) else { return Ok((info,None)); };
    // A missing field page is not a missing receipt. Keep the audited per-source
    // results, but never infer a pairing. Storage and access failures still abort.
    let pair = match project(store, session, utc, &input, &f, &w) {
        Ok(p) => p,
        Err(e) if matches!(e.code, "NOT_FOUND" | "COMPARISON_LIMIT") => {
            info["fields_unavailable"] = json!(true);
            None
        }
        Err(e) => return Err(e),
    };
    // Two addresses are not a joint-use witness. Check even the receipt
    // card's jump against this exact pair. The selected view still requires
    // the Store's independent audited snapshot and raw-field verification.
    let Some(p)=pair else { return Ok((info,None)); };
    let Some(owner)=p.owner(session.context()?,&clock.utc(),&period) else {
        return Ok((info,None));
    };
    info["pair_binding"]=json!(sha256(&serde_json::to_vec(&p).map_err(|_|invalid())?));
    info["pair_until"]=json!(owner.expires_at());
    Ok((info,selected.then_some(p)))
}

fn project(store: &mut Store, session: &Session, utc: &str, input: &Value,
           file: &Receipt, request: &str) -> Result<Option<SleepPair>> {
    let mut offset = 0;
    let mut sources = std::collections::BTreeMap::new();
    loop {
        let fields = store.catalog_source_fields(session, request, offset, utc)?;
        for r in fields["rows"].as_array().ok_or_else(invalid)? {
            let h = r["source_sha256"].as_str().ok_or_else(invalid)?;
            let id = r["source"].as_str().ok_or_else(invalid)?;
            if sources.insert(h.to_owned(),id.to_owned()).is_some_and(|old|old != id) {
                return Ok(None);
            }
        }
        if fields["more"] == false { break; }
        let size = fields["page_size"].as_u64().filter(|n|(1..=2048).contains(n)).ok_or_else(invalid)?;
        offset += size;
        if offset >= 2048 { return Ok(None); }
    }
    let original = store.catalog_detail(session, request, 0, utc)?;
    let mut template: Value = serde_json::from_str(input["anchors.json"].as_str().ok_or_else(invalid)?)
        .map_err(|_|invalid())?;
    if option_env!("PTDS_OFFLINE_MISSING_BINDING").is_some() {
        // Keep the two legitimate source receipts, withhold the common purpose.
        // Test the same Store path instead of substituting a scripted response.
        template["binding"]["purpose"] = json!("");
    }
    Ok(resolve(template,file,request,&original,&sources))
}
