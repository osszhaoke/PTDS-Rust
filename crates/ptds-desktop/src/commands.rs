mod assets;
mod whoop_local;
mod catalog;
#[cfg(all(feature="engineering",not(feature="owner-acceptance"),any(target_os="linux",all(target_os="macos",feature="offline-sleep-rehearsal"))))]
mod sleep_sample;
#[cfg(feature="offline-sleep-rehearsal")]
mod rehearsal;
mod garmin_personal;
pub(crate) mod eight_sleep;
/// A submitted history-year form is an explicit decision about this connection's existing metrics.
struct HistoryChoice;
impl ptds_app::ports::Review for HistoryChoice {
    fn confirm(&mut self, op:&str, _: &str, _: &str)->ptds_app::Result<ptds_app::ports::ReviewKind>{
        if op!="GRANT_START" {return Err(ptds_app::Error::new("ACTION_NOT_AVAILABLE"));}
        Ok(ptds_app::ports::ReviewKind::InteractiveUnverified)
    }
}
mod reports;
pub(crate) mod ocr_preview;
mod medical_preview;
mod medical_adoption;
#[cfg(feature="engineering")]
mod device_sources;
#[cfg(feature="engineering")]
mod soma_bridge;
pub(crate) mod catalog_files;
mod connection;
#[path = "sync/analysis.rs"]
mod analysis;
use assets::{refresh_local, retain_local};
use connection::{broker_browser, direct_action, local_client};
use crate::review::{Bridge, Response, View};
use ptds_app::{Error, Result, ports::{Clock,Ids}, provider_api::Window};
use ptds_cli::{
    connect_auth_transport::AuthClient,
    connect_service::{ConnectService, NativeClock, NativeIds},
    oura_browser::ConnectBrowser,
    connect_local::LocalOAuth,
    oura_credentials::Vault,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::{SyncSender, sync_channel},
};
// A client can propose two civil dates only. The Rust host resolves the
// actual zone, both midnights, the prior cursor and current authorisation.
fn batch_dates(input: Option<&Value>) -> Result<(&str, &str)> {
    let bad=||Error::new("INVALID_QUERY");
    let fields=input.and_then(Value::as_object).filter(|o|o.len()==2).ok_or_else(bad)?;
    let day=|name:&str| fields.get(name).and_then(Value::as_str)
        .filter(|s|s.len()==10 && ptds_app::provider_api::date(s).is_ok()).ok_or_else(bad);
    Ok((day("start_day")?,day("end_day")?))
}

#[derive(Debug)]
struct HostAction {
    name: String, query: Option<Value>, epoch: u64,
    #[cfg(target_os="macos")]
    resume: Option<Arc<crate::sync::renewal::ResumeGate>>,
}
impl From<&str> for HostAction {
    fn from(name: &str) -> Self { Self { name: name.into(), query: None, epoch: 0, #[cfg(target_os="macos")] resume: None } }
}
pub struct Controller {
    file_selection: Arc<Mutex<String>>,
    chosen: Arc<Mutex<catalog_files::Book>>,
    tx: SyncSender<HostAction>,
    pub view: Arc<Mutex<View>>,
    cancel: Arc<AtomicBool>,
    foreground_epoch: Arc<AtomicU64>,
    closing: Arc<AtomicBool>,
    join: Mutex<Option<std::thread::JoinHandle<bool>>>,
    close_result: std::sync::OnceLock<bool>,
}
impl Controller {
    pub fn start() -> Self {
        let file_selection = Arc::new(Mutex::new(String::new()));
        let selected = file_selection.clone();
        let chosen = Arc::new(Mutex::new(catalog_files::Book::default()));
        let file_book=chosen.clone();
        let (tx, rx) = sync_channel::<HostAction>(8);
        let view = Arc::new(Mutex::new(View::default()));
        let cancel = Arc::new(AtomicBool::new(false));
        let v = view.clone();
        let c = cancel.clone();
        let foreground_epoch=Arc::new(AtomicU64::new(0));
        let window_epoch=foreground_epoch.clone();
        let closing = Arc::new(AtomicBool::new(false));
        let closing_worker = closing.clone();
        #[cfg(feature="offline-sleep-rehearsal")]
        let launch = crate::platform::rehearsal::prepare().unwrap_or_else(|e| {
            eprintln!("{}",e.code);
            std::process::exit(2);
        });
        let join = std::thread::spawn(move || {
            let clock = NativeClock::default();
            let ids = NativeIds;
            let mut bridge = Bridge {
                view: v.clone(),
                cancel: c.clone(),
                provider: None,
            };
            #[cfg(feature="offline-sleep-rehearsal")]
            if cfg!(feature="offline-sleep-rehearsal") {
                return rehearsal::run(launch,rx,&mut bridge,&clock,&window_epoch,&closing_worker);
            }
            let (scope, target, admission, mut vault) = loop {
                match crate::platform::launch(&clock, c.clone()) {
                    Ok(x) => break x,
                    Err(e) => {
                        #[cfg(feature = "engineering")]
                        eprintln!("CONNECT_BOOTSTRAP_REFUSED {}", e.code);
                        {
                            let mut view = v.lock().unwrap();
                            view.error = Some(e.code.into());
                            view.busy = false;
                            view.environment = Some(
                                if cfg!(feature = "engineering") {
                                    "SYNTHETIC_TEST"
                                } else {
                                    "PRODUCTION"
                                }
                                .into(),
                            );
                            view.state = match e.code {
                                "PERSONAL_NODE_CHOICE" => json!({"state":e.code,"allowed_actions":["OPEN_STANDARD_NODE","OPEN_070_NODE","QUIT"]}),
                                "PERSONAL_NODE_PATH_INVALID" | "PERSONAL_NODE_UNAVAILABLE" | "PERSONAL_NODE_CREDENTIAL_MISSING"
                                | "CONFIGURATION_SPACE_UNVERIFIED" | "CONFIGURATION_HEALTH_BASE_PINNED" =>
                                    json!({"state":e.code,"allowed_actions":["RETRY_SPACE","QUIT"]}),
                                _ => json!({"state":"CONFIGURATION_REQUIRED","allowed_actions":["CONFIGURE","QUIT"]}),
                            };
                        }
                        loop {
                            let Ok(action) = rx.recv() else {
                                return true;
                            };
                            if action.name == "QUIT" || closing_worker.load(Ordering::SeqCst) {
                                return true;
                            }
                            c.store(false, Ordering::SeqCst);
                            if action.name == "RETRY_SPACE" { break; }
                            #[cfg(all(target_os="macos",not(feature="engineering")))]
                            if e.code == "PERSONAL_NODE_CHOICE" {
                                let choice = crate::platform::personal_base()
                                    .and_then(|base| crate::personal_node::select(&base, &action.name));
                                match choice {
                                    Ok(()) => break,
                                    Err(e) if e.code == "PERSONAL_NODE_ALREADY_SELECTED" => break,
                                    Err(e) => {
                                        let mut view = v.lock().unwrap();
                                        view.busy = false; view.error = Some(e.code.into());
                                        continue;
                                    }
                                }
                            }
                            let result = if action.name == "CONFIGURE" {
                                crate::platform::install_configuration(&mut bridge, &clock, None)
                            } else {
                                Err(Error::new("PRODUCTION_CONFIGURATION_REQUIRED"))
                            };
                            let mut view = v.lock().unwrap();
                            view.busy = false;
                            match result {
                                Ok(()) => {
                                    view.error = None;
                                    break;
                                }
                                Err(e) => view.error = Some(e.code.into()),
                            }
                        }
                    }
                }
            };
            #[cfg(feature="engineering")]
            let selected_csv = option_env!("PTDS_ENGINEERING_SELECTED_CSV")==Some("1")
                && option_env!("PTDS_CATALOG_SAMPLE")==Some("1")
                && option_env!("PTDS_UNIFIED_OWNER_ROOT").is_some() && option_env!("PTDS_UNIFIED_AUDITOR_ROOT").is_some()
                && admission.release().format==ptds_app::connect_contract::OURA_MOI_PROFILE
                && option_env!("PTDS_WHOOP_STANDING_FIXTURE_SHA256")==Some(admission.file_digest());
            #[cfg(feature="engineering")]
            let file_import_allowed = crate::imports::root()==Some(scope.root()) && !scope.is_production()
                && !admission.is_production() && (!admission.profile().is_connection_only() || selected_csv);
            {
                let mut view = v.lock().unwrap();
                view.environment = Some(admission.release().environment.clone());
                view.error = None;
            }
            let mut owner: Option<ConnectService> = None;
            let mut report_reader=reports::Reader::default();
            let mut garmin=garmin_personal::Lane::new();
            let mut eight=eight_sleep::Lane::new();
            let mut selected_window: Option<Window> = None;
            #[cfg(all(feature="engineering",not(feature="owner-acceptance"),any(target_os="linux",all(target_os="macos",feature="offline-sleep-rehearsal"))))]
            let mut sample = sleep_sample::Demo::default();
            let mut sleep_check_epoch: Option<u64> = None;
            #[cfg(target_os="macos")]
            let mut renewal: Option<crate::sync::renewal::Renewal> = None;
            #[cfg(feature="engineering")]
            let mut soma = soma_bridge::Receiver::default();
            let mut whoop_flight: Option<connection::SleepFlight> = None;
            #[cfg(feature="engineering")]
            let mut file_preview:Option<(String,String)>=None;
            #[cfg(feature="engineering")] let mut file_place=None;
            #[cfg(feature="engineering")] let mut rejected_image:Option<(String,Vec<u8>)>=None;
            #[cfg(feature="engineering")]
            let mut file_work=crate::imports::work::FileWork::new(Arc::clone(&selected));
            let mut analysis=analysis::AnalysisQueue::default();
            let pin_opened = || -> Result<()> {
                #[cfg(all(target_os="macos",not(feature="engineering")))]
                crate::personal_node::remember(scope.root())?;
                Ok(())
            };
            let existing = std::fs::symlink_metadata(&target);
            if existing.as_ref().is_ok_and(|m| m.is_dir()) {
                match ConnectService::open_desktop(
                    scope.clone(),
                    &target,
                    admission.clone(),
                    &mut vault,
                    &ids,
                    &clock,
                ).and_then(|service| {pin_opened()?; Ok(service)}) {
                    Ok(mut s) => {
                        // Audited public supplemental state only; does not read Vault or network.
                        if admission.release().format==ptds_app::connect_contract::OURA_MOI_PROFILE {let _=s.health7_query(&clock);}
                        let mut state = s.state();
                        refresh_local(&mut s, &mut state, &clock);
                        v.lock().unwrap().state = state;
                        owner = Some(s)
                    }
                    Err(e) => {
                        let mut view = v.lock().unwrap();
                        view.error = Some(e.code.into());
                        view.state = json!({"state":"EXISTING_SPACE_UNAVAILABLE","allowed_actions":["RETRY_SPACE","QUIT"]});
                    }
                }
            } else if !existing.is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
                let mut view = v.lock().unwrap();
                view.error = Some("PERSONAL_NODE_PATH_INVALID".into());
                view.state = json!({"state":"EXISTING_SPACE_UNAVAILABLE","allowed_actions":["RETRY_SPACE","QUIT"]});
            } else {
                v.lock().unwrap().state =
                    json!({"state":"SPACE_NOT_CREATED","allowed_actions":["CREATE","QUIT"]});
            }
            // An initial space selection can have entered launch through an in-flight UI action.
            v.lock().unwrap().busy = false;
            #[cfg(target_os="macos")]
            let mut poller=crate::sync::Poller::new();
            #[cfg(target_os="macos")]
            let mut whoop_setup_draft: Option<whoop_local::Draft> = None;
            #[cfg(target_os="macos")]
            let mut local_poller=crate::sync::Poller::companion();
            #[cfg(target_os="macos")]
            let mut local_renewal:Option<crate::sync::renewal::Renewal>=None;
            let standing_host=!cfg!(feature="owner-acceptance") && cfg!(target_os="macos") && option_env!("PTDS_STANDING_SYNC")==Some("1")
                && (admission.profile().whoop_standing() || admission.profile().is_standing() || admission.release().format==ptds_app::connect_contract::OURA_MOI_PROFILE);
            #[cfg(target_os="macos")]
            if standing_host && let Some(s)=owner.as_mut() {
                if s.flow.store.local_storage_version().is_ok_and(|v|v["schema"].as_i64().is_some_and(ptds_app::host_contract::is_dual_schema)){
                    match s.flow.store.standing_state_for(&s.flow.session,"WHOOP",&clock.utc()){
                        Ok(status)=>{local_poller.set(status["enabled"]==true);v.lock().unwrap().state["whoop_standing"]=status;}
                        Err(e)=>{v.lock().unwrap().error=Some(e.code.into());}
                    }
                }
                match s.flow.store.standing_state(&s.flow.session,&clock.utc()){
                    Ok(status)=>{poller.set(status["enabled"]==true);v.lock().unwrap().state["standing"]=status;}
                    Err(e)=>{v.lock().unwrap().error=Some(e.code.into());}
                }
            }
            let cadence = std::time::Duration::from_millis(120);
            let mut next_poll = std::time::Instant::now() + cadence;
            loop {
                if closing_worker.load(Ordering::SeqCst) { break; }
                report_reader.enter_epoch(window_epoch.load(Ordering::SeqCst));
                #[cfg(target_os="macos")]
                if whoop_setup_draft.as_ref().is_some_and(|d| d.obsolete(window_epoch.load(Ordering::SeqCst))) {
                    whoop_setup_draft = None;
                }
                #[cfg(feature="engineering")]
                if rejected_image.as_ref().is_some_and(|(epoch,_)|!selected.lock().is_ok_and(|s|*s==*epoch)){rejected_image=None;}
                #[cfg(feature="engineering")]
                if let Some(service) = owner.as_mut() {
                    soma_bridge::DeliveryLoop { receiver: &mut soma, epoch: &window_epoch, closing: &closing_worker, view: &v, analysis: &mut analysis }
                        .advance(&mut service.flow.store, &service.flow.session, &clock, None);
                }
                if whoop_flight.as_ref().is_some_and(connection::SleepFlight::ready) && let Some(s)=owner.as_mut() {
                    let flight=whoop_flight.take().unwrap();
                    let checked=(!flight.save).then_some(flight.started_epoch);
                    let saved=flight.save;
                    let superseded = flight.superseded_by_pause;
                    let result=flight.finish(s,&ids,&clock);
                    if superseded && matches!(result.as_ref().err().map(|e| e.code), Some("CANCELLED" | "WHOOP_SLEEP_PAUSED")) {
                        // The Store settled the original. The pause/resume command already updated the card.
                        continue;
                    }
                    let code=result.as_ref().map(|state| if state["providers"]["WHOOP"]["state"]=="UNCHANGED" {"UNCHANGED"}
                        else if saved {"COMMITTED"} else {"CHECKED"}).unwrap_or_else(|e| e.code);
                    let mut state=s.state();
                    if let Err(error)=s.record_sleep_attempt(code,&clock) {state["read_errors"]["whoop_attempt"]=json!(error.code);}
                    if result.is_ok(){
                        sleep_check_epoch=if code=="UNCHANGED"{None}else{checked};
                        refresh_local(s,&mut state,&clock);
                        if code=="COMMITTED" {analysis.schedule();state["trend"]=Value::Null;}
                    } else { sleep_check_epoch=None; }
                    let mut view=v.lock().unwrap();
                    retain_local(&mut state,&view.state);
                    connection::finish_activity(&mut state,"WHOOP",code,clock.utc());
                    view.state=state;view.error=result.err().map(|e|e.code.into());
                }
                #[cfg(feature="engineering")]
                if let Some((epoch, result)) = file_work.poll()
                    && let Some(service) = owner.as_mut()
                    && selected.lock().is_ok_and(|active| *active == epoch) {
                    let result = result.and_then(|loaded|match loaded{
                        crate::imports::work::Loaded::Preview(candidate,place)=>{
                            let id=service.flow.session.ingest(candidate,&ids,&clock)?;
                            file_place=place;
                            crate::imports::preview_details(&service.flow.session,&id,&clock)
                        }
                        crate::imports::work::Loaded::UnmappedImage{bytes,hint}=>{
                            let length=bytes.len();
                            rejected_image=Some((epoch.clone(),bytes));
                            Ok(json!({"unmapped_image":true,"hint":hint,"length":length}))
                        }
                        crate::imports::work::Loaded::Columns(_) if selected_csv => Err(Error::new("STANDARD_CSV_REQUIRED")),
                        crate::imports::work::Loaded::Columns(mut options)=>{
                            if options["options"][0].get("sheet").is_none() && options.get("options").is_some(){
                                options["templates"]=service.flow.store.catalog_mapping_templates(&service.flow.session,&clock.utc())?;
                            }
                            Ok(options)
                        }
                    });
                    let mut view = v.lock().unwrap();
                    if selected.lock().is_ok_and(|active| *active == epoch) {
                        view.state["file_preparing"] = Value::Null;
                        match result {
                            Ok(mut preview) => {
                                file_preview = preview["id"].as_str().map(|id|(epoch.clone(),id.to_owned()));
                                preview["selection"] = json!(epoch);
                                view.state["file_preview"] = preview;
                                view.error = None;
                            }
                            Err(error) => {
                                view.state["file_diagnostic"]=json!({"selection":epoch,"row":error.physical_line.or(error.record),"column":if error.code.starts_with("WORKBOOK")||error.code=="INVALID_EXCEL_DATE"{error.byte_start}else{None}});
                                view.error = Some(error.code.into());
                            }
                        }
                    } else if let Ok(preview)=result && let Some(id)=preview["id"].as_str() {
                        let _=service.flow.session.cancel_preview(id);
                    }
                }
                if let Some(service)=owner.as_mut(){eight.poll(service,&mut vault,&clock);}
                if standing_host && let Some(service)=owner.as_mut(){garmin.poll(service,&mut vault,&clock);}
                if standing_host && std::time::Instant::now() >= next_poll {
                    next_poll = std::time::Instant::now() + cadence;
                    #[cfg(target_os="macos")]
                    if let Some(s)=owner.as_mut() {
                    for (companion,poller,renewal) in [(false,&mut poller,&mut renewal),(true,&mut local_poller,&mut local_renewal)] {
                    let provider=if companion{"WHOOP"}else{s.standing_provider()};
                    let key=if companion{"whoop_standing"}else{"standing"};
                    let was_fetching=poller.fetching();
                    let poll=if let Some(job)=renewal.as_mut() {
                        let generation=job.generation;
                        match job.poll(s,&mut vault,&clock){
                            Ok(false)=>Ok(None),
                            result=>{
                                let restart=job.restart.take();
                                let refresh=job.request.clone();
                                renewal.take();
                                if generation!=poller.control_generation {
                                    if let Some(resume)=restart {
                                        resume.finish(result, &refresh, poller, s, &v, key, &clock);
                                    }
                                    poller.defer_fresh_cycle();
                                    Ok(None)
                                } else {
                                    result.map(|_|{poller.renewed();None})
                                }
                            }
                        }
                    } else {
                        let step=poller.tick(s,&vault,&ids,&clock);
                        if step.as_ref().is_err_and(|e|e.code=="WHOOP_RESOURCE_TOKEN_EXPIRED") {
                            (if companion{whoop_local::client_settings(s,&admission,&vault,&clock).map(Some)}else{Ok(None)}).and_then(|settings|
                            s.prepare_standing_refresh(&vault,&ids,&clock).map(|pending|{
                                *renewal=Some(crate::sync::renewal::Renewal::start(pending,scope.clone(),admission.clone(),poller.control_generation,settings,broker_browser));
                                None
                            }))
                        }else{step}
                    };
                    if provider=="WHOOP" {
                        let outcome=match &poll {Ok(Some(code))=>Some(*code),Err(e)=>Some(e.code),_=>None};
                        if let Some(code)=outcome && let Err(e)=s.record_sleep_attempt(code,&clock) {v.lock().unwrap().state["read_errors"]["whoop_attempt"]=json!(e.code);}
                    }
                    match poll{
                        Ok(Some(outcome))=>{
                            let mut state=s.state();
                            if outcome=="COMMITTED"{analysis.schedule();refresh_local(s,&mut state,&clock);state["trend"]=Value::Null;}
                            let status=s.flow.store.standing_state_for(&s.flow.session,provider,&clock.utc());
                            let mut view=v.lock().unwrap();retain_local(&mut state,&view.state);
                            if let Ok(status)=status{state[key]=status;}
                            state[key]["last_poll"]=json!(outcome);
                            state[key]["last_poll_page"]=Value::Null;
                            state[key]["last_poll_at"]=json!(clock.utc());
                            connection::finish_activity(&mut state,provider,outcome,clock.utc());
                            view.state=state;eprintln!("STANDING_POLL {outcome}");
                        }
                        Ok(None) if !was_fetching && poller.fetching() => {
                            v.lock().unwrap().state["connector_activity"][provider]=json!({"phase":"SYNCING"});
                        }
                        Ok(None)=>(),
                        Err(e)=>{
                            let mut view=v.lock().unwrap();
                            connection::finish_activity(&mut view.state,provider,e.code,clock.utc());
                            view.state[key]["last_poll"]=json!(e.code);
                            view.state[key]["last_poll_page"]=json!(e.provider_page);
                            view.state[key]["last_poll_at"]=json!(clock.utc());
                            eprintln!("STANDING_POLL {}",e.code);
                        }
                    }
                    }
                    }
                }
                if analysis.pending() && let Some(s)=owner.as_mut() && let Err(e)=analysis.poll(s,&ids,&clock) {
                    v.lock().unwrap().state["read_errors"]["analysis"] = json!(e.code);
                }
                #[cfg(feature="engineering")]
                let preparing = file_work.pending() || soma.pending();
                #[cfg(not(feature="engineering"))]
                let preparing = false;
                let action = if standing_host || preparing || analysis.pending() || whoop_flight.is_some() || garmin.running() || eight.running() {
                    if !standing_host && let Some(service)=owner.as_mut(){garmin.poll(service,&mut vault,&clock);}
                    let wait = if preparing || analysis.pending() || garmin.running() || eight.running() { std::time::Duration::from_millis(25) } else { cadence };
                    match rx.recv_timeout(wait) {
                        Ok(action) => action,
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    }
                } else { let Ok(action) = rx.recv() else { break }; action };
                if action.name == "QUIT" || closing_worker.load(Ordering::SeqCst) { break; }
                let mut query = action.query;
                let epoch_at_submit = action.epoch;
                #[cfg(target_os="macos")]
                let stopped_resume = action.resume.as_ref().is_some_and(|gate| gate.stopped());
                let action = action.name;
                if matches!(action.as_str(),"CANCEL"|"DISCONNECT_WHOOP") && let Some(flight)=whoop_flight.as_ref() {
                    flight.cancel();selected_window=None;
                }
                c.store(false, Ordering::SeqCst);
                {
                    let mut view = v.lock().unwrap();
                    view.error = None;
                    if let Some((provider,phase))=connection::activity(&action) {view.state["connector_activity"][provider]=json!({"phase":phase});}
                    view.state["state"] = json!(match action.as_str() {
                        "AUTHORIZE" | "AUTHORIZE_WHOOP" | "REAUTHORIZE_WHOOP" => "AUTHORIZING",
                        "CHECK" => "CHECKING",
                        "SAVE" => "SYNCING",
                        "REFRESH" => "REFRESHING",
                        _ => "PROCESSING",
                    });
                }
                let result: Result<Value> = (|| {
                    if matches!(action.as_str(), "CANCEL"|"CONNECT_WHOOP"|"DISCONNECT_WHOOP"|"REFRESH_WHOOP"|"WHOOP_SLEEP_PAUSE"|"WHOOP_SLEEP_RESUME") {
                        sleep_check_epoch = None;
                    }
                    #[cfg(all(feature="engineering",not(feature="owner-acceptance"),any(target_os="linux",all(target_os="macos",feature="offline-sleep-rehearsal"))))]
                    if sleep_sample::enabled() {
                        if action == "CANCEL" { sample.reset(); }
                        if !sleep_sample::known(&action) && !matches!(action.as_str(),
                            "CANCEL"|"RETRY_SPACE"|"CATALOG_LIST"|"CATALOG_DETAIL"|"CATALOG_ANALYSIS"
                            |"CATALOG_POINT"|"CATALOG_SOURCE_FIELDS"|"CATALOG_CHUNK"|"CATALOG_FILE_CAPABILITIES"
                            |"CATALOG_DEVICE_READINGS"|"CATALOG_DEVICE_TIMELINE"|"CATALOG_DEVICE_SAVES"
                            |"CATALOG_DAY_RECEIPTS"|"CATALOG_DELIVERY"|"CATALOG_ACK")
                        { return Err(Error::new("ACTION_NOT_AVAILABLE")); }
                    }
                    // Opening an existing Store is independent of the device actions enabled by its release.
                    if action == "RETRY_SPACE" {
                        if owner.is_some() { return Err(Error::new("SPACE_ALREADY_OPEN")); }
                        if !std::fs::symlink_metadata(&target).is_ok_and(|m| m.is_dir()) {
                            return Err(Error::new("PERSONAL_NODE_PATH_INVALID"));
                        }
                        let mut opened = ConnectService::open_desktop(scope.clone(), &target, admission.clone(), &mut vault, &ids, &clock)?;
                        pin_opened()?;
                        if admission.release().format == ptds_app::connect_contract::OURA_MOI_PROFILE {
                            let _ = opened.health7_query(&clock);
                        }
                        let mut state = opened.state();
                        refresh_local(&mut opened, &mut state, &clock);
                        owner = Some(opened);
                        return Ok(state);
                    }
                    #[cfg(feature = "engineering")]
                    if option_env!("PTDS_HEALTH7_NATIVE_REVIEW_ROOT").is_some()
                        && !(standing_host && matches!(action.as_str(),"OURA_EXPORT_PICK"|"OURA_EXPORT_QUERY"|"STANDING_START"|"STANDING_STOP"|"STANDING_QUERY"|"STANDING_HISTORY"|"STANDING_MORE"|"STANDING_RECEIPT"|"HISTORY"|"HISTORY_NEXT"|"HISTORY_PREVIOUS"|"OBSERVATIONS"|"SEVEN_DAY_TREND"|"HEALTH7_STANDING_BINDINGS"))
                        && !(synth_companion_action(&action) && owner.as_ref().is_some_and(|s|s.health_schema10()))
                        && !matches!(action.as_str(), "OURA_SETUP_CHECK"|"WHOOP_SETUP_PREPARE"|"WHOOP_SETUP_SECRET"|"WHOOP_SETUP_SECRET_STATUS"|"WHOOP_SETUP_CONNECT"|"WHOOP_LOCAL_BIND"|"WHOOP_LOCAL_INSTALL"|"WHOOP_LOCAL_UPGRADE"|"WHOOP_LOCAL_STATUS"|"HEALTH7_PERSONAL_ENABLE" | "HEALTH7_BINDINGS" | "HEALTH7_INSTALL" | "HEALTH7_WITHDRAW" | "HEALTH7_UPGRADE" | "HEALTH7_CHECK" | "HEALTH7_SAVE" | "HEALTH7_QUERY" | "HEALTH7_ERASE" | "HEALTH7_RESUME_ERASURE" | "CANCEL") {
                        return Err(Error::new("ACTION_NOT_AVAILABLE"));
                    }
                    #[cfg(feature="engineering")]
                    if crate::imports::root().is_some() && !catalog::known(&action)
                        && !(option_env!("PTDS_LOCAL_WHOOP_REHEARSAL")==Some("1") && admission.release().format==ptds_app::connect_contract::OURA_MOI_PROFILE
                            && (matches!(action.as_str(),"CONNECT_OURA"|"REFRESH_OURA"|"DISCONNECT_OURA"|"AUTHORIZE"|"OURA_SETUP_CHECK"|"WHOOP_SETUP_PREPARE"|"WHOOP_SETUP_SECRET"|"WHOOP_SETUP_SECRET_STATUS"|"WHOOP_SETUP_CONNECT"|"WHOOP_LOCAL_BIND"|"WHOOP_LOCAL_INSTALL"|"WHOOP_LOCAL_UPGRADE"|"WHOOP_LOCAL_STATUS"|"QUERY_OURA"|"HEALTH7_QUERY") ||
                                owner.as_ref().is_some_and(|s|s.health_schema10()) && synth_companion_action(&action))) && !((admission.release().app_policy.dual_standing() || admission.profile().whoop_standing()) && connection::dual_action_allowed(&action)) && !(option_env!("PTDS_WHOOP5_DEMO")==Some("1") &&
                        matches!(action.as_str(),"CREATE"|"AUTHORIZE_WHOOP"|"WHOOP_SLEEP_CHECK"|"WHOOP_SLEEP_SAVE"|"WHOOP_SAVES"|"WHOOP_RECEIPT"|"DISCONNECT"|"REPORT_CORRECT"|"REPORT_RETRACT"|"REPORT_ORIGINAL")) &&
                       !matches!(action.as_str(), "STANDING_START"|"STANDING_STOP"|"STANDING_QUERY"|"STANDING_HISTORY"|"STANDING_MORE"|"STANDING_RECEIPT"|"FILE_PREVIEW"|"FILE_PREVIEW_PAGE"|"FILE_EDIT"|"FILE_CANCEL"|"FILE_SAVE"|"FILE_QUERY"|"HISTORY"|"HISTORY_NEXT"|"HISTORY_PREVIOUS"|"OBSERVATIONS"|"OBSERVATIONS_NEXT"|"OBSERVATIONS_PREVIOUS"|"SEVEN_DAY_TREND"|"CHECK"|"SAVE"|"QUERY"|"CANCEL"|"PAUSE") {
                        return Err(Error::new("ACTION_NOT_AVAILABLE"));
                    }
                    if admission.profile().is_standing() && !catalog::known(&action) && !((admission.release().app_policy.dual_standing() || admission.profile().whoop_standing()) && connection::dual_action_allowed(&action)) && !matches!(action.as_str(),
                        "STANDING_START"|"STANDING_STOP"|"STANDING_QUERY"|"STANDING_HISTORY"|"STANDING_MORE"|"STANDING_RECEIPT"|"FILE_PREVIEW"|"FILE_PREVIEW_PAGE"|"FILE_EDIT"|"FILE_CANCEL"|"FILE_SAVE"|"FILE_QUERY"|
                        "HISTORY"|"HISTORY_NEXT"|"HISTORY_PREVIOUS"|"OBSERVATIONS"|"OBSERVATIONS_NEXT"|"OBSERVATIONS_PREVIOUS"|"SEVEN_DAY_TREND"|"CANCEL"){
                        return Err(Error::new("ACTION_NOT_AVAILABLE"));
                    }
                    if action == "CONFIGURE" {
                        crate::platform::install_configuration(&mut bridge, &clock, owner.as_ref().map(|s| &s.flow.store))?;
                        report_reader.clear();
                        if let Some(s) = owner.take()
                            && s.close().is_err()
                        {
                            return Ok(
                                json!({"state":"CONFIGURATION_INSTALLED_RESTART_REQUIRED","close_status":"UNKNOWN","allowed_actions":["QUIT"]}),
                            );
                        }
                        return Ok(
                            json!({"state":"CONFIGURATION_INSTALLED_RESTART_REQUIRED","allowed_actions":["QUIT"]}),
                        );
                    }
                    if action == "CREATE" {
                        if target.try_exists().map_err(|_| Error::new("STORAGE_IO"))? || target.is_symlink() {
                            return Err(Error::new("SPACE_ALREADY_EXISTS"));
                        }
                        if owner.is_some() {
                            return Err(Error::new("SPACE_ALREADY_OPEN"));
                        }
                        let mut s = ConnectService::create_desktop(
                            scope.clone(),
                            &target,
                            admission.clone(),
                            &mut vault,
                            &mut bridge,
                            &ids,
                            &clock,
                        )?;
                        pin_opened()?;
                        let mut state = s.state();
                        refresh_local(&mut s, &mut state, &clock);
                        if standing_host {
                            state["standing"]=s.flow.store.standing_state(&s.flow.session,&clock.utc())?;
                        }
                        owner = Some(s);
                        return Ok(state);
                    }
                    let s = owner
                        .as_mut()
                        .ok_or_else(|| Error::new("CREATE_SPACE_FIRST"))?;
                    #[cfg(target_os="macos")]
                    if matches!(action.as_str(),"OURA_SETUP_CHECK"|"WHOOP_SETUP_PREPARE"|"WHOOP_SETUP_SECRET"|"WHOOP_SETUP_SECRET_STATUS"|"WHOOP_SETUP_CONNECT") {
                        if !standing_host || admission.release().format!=ptds_app::connect_contract::OURA_MOI_PROFILE {
                            return Err(Error::new("ACTION_NOT_AVAILABLE"));
                        }
                        let cancelled=||c.load(Ordering::SeqCst);
                        if action=="OURA_SETUP_CHECK" {
                            let now=ptds_app::connect_contract::unix(&clock)?;
                            let check=crate::platform::check_health_bytes(scope.root(), &admission, now)
                                .and_then(|_| admission.provider("OURA", now).map(|_| ()));
                            let mut state=s.state();
                            state["oura_setup_check"]=json!(check.as_ref().err().map_or("READY", |err| err.code));
                            return Ok(state);
                        }
                        if action=="WHOOP_SETUP_PREPARE" {
                            let availability = whoop_local::check_setup(s,&admission,&mut vault,scope.root(),&target,&clock);
                            let mut status = s.state();
                            status["whoop_setup_check"] = json!({
                                "code": availability.as_ref().err().map_or("READY", |err| err.code),
                                "redirect": availability.as_ref().ok().map(|s|s.redirect_uri()),
                                "client_id": availability.as_ref().ok().map(|s|s.client_id()),
                            });
                            return Ok(status);
                        }
                        if matches!(action.as_str(),"WHOOP_SETUP_SECRET"|"WHOOP_SETUP_SECRET_STATUS") {
                            let request = query.as_ref().and_then(|q|q["request"].as_str()).ok_or(Error::new("INVALID_QUERY"))?;
                            if epoch_at_submit != window_epoch.load(Ordering::SeqCst) { return Err(Error::new("CANCELLED")); }
                            if action == "WHOOP_SETUP_SECRET" && !whoop_setup_draft.as_ref().is_some_and(|d|d.requested(request)) {
                                whoop_local::check_setup(s,&admission,&mut vault,scope.root(),&target,&clock)?;
                                whoop_setup_draft.take();
                                whoop_setup_draft=Some(whoop_local::Draft::open(s,&admission,&ids,request,epoch_at_submit,&cancelled)?);
                            }
                            return whoop_setup_draft.as_ref().ok_or(Error::new("WHOOP_SETUP_EXPIRED"))?
                                .status(s, request, window_epoch.load(Ordering::SeqCst));
                        }
                        if local_renewal.is_some(){return Err(Error::new("QUERY_ORIGINAL_AUTH_FIRST"));}
                        let settings=whoop_local::check_setup(s,&admission,&mut vault,scope.root(),&target,&clock)?;
                        if query.as_ref().and_then(|q|q["client_id"].as_str())!=Some(settings.client_id()){return Err(Error::new("WHOOP_CLIENT_ID"));}
                        if cancelled(){return Err(Error::new("CANCELLED"));}
                        whoop_setup_draft.as_ref().ok_or(Error::new("WHOOP_SETUP_EXPIRED"))?
                            .validate_ticket(s,query.as_ref().ok_or(Error::new("INVALID_QUERY"))?,window_epoch.load(Ordering::SeqCst))?;
                        whoop_local::admit_setup(s,&admission,&mut vault,scope.root(),&target,&mut bridge,&clock,&ids,&cancelled)?;
                        let visible=v.clone();
                        let notify=Box::new(move || { if let Ok(mut view)=visible.lock(){view.state["whoop_setup_phase"]=json!("CALLBACK");} });
                        let next=whoop_local::connect_setup(&mut whoop_setup_draft,query.as_ref().ok_or(Error::new("INVALID_QUERY"))?,
                            s,&admission,&mut vault,&ids,&clock,window_epoch.load(Ordering::SeqCst),&cancelled,notify)?;
                        local_poller.set(next["whoop_standing"]["enabled"]==true);
                        return Ok(next);
                    }
                    if matches!(action.as_str(),"WHOOP_LOCAL_BIND"|"WHOOP_LOCAL_INSTALL"|"WHOOP_LOCAL_UPGRADE"|"WHOOP_LOCAL_STATUS") {
                        return whoop_local::execute(&action,scope.root(),&target,&admission,s,&mut vault,&mut bridge,&clock,&ids,&|| c.load(Ordering::SeqCst));
                    }
                    if matches!(action.as_str(), ptds_app::report::IMPORT | ptds_app::medical_adoption::IMPORT) {
                        return Err(Error::new("REPORT_IMPORT_PAUSED"));
                    }
                    let writes_catalog=ptds_app::report::is_action(&action)||ptds_app::medical_adoption::is_action(&action)||ptds_app::manual::is_action(&action)||matches!(action.as_str(),"FILE_SAVE"|"REPORT_CORRECT"|"REPORT_RETRACT"|"GARMIN_ACCEPT"|"GARMIN_KEEP");
                    let ticket=if writes_catalog {
                        s.flow.store.require_catalog_delivery_ready(&s.flow.session)?;
                        query.as_mut().and_then(Value::as_object_mut).and_then(|o|o.remove("catalog_ticket"))
                            .map(|v|v.as_str().filter(|id|ptds_app::grants::id(id).is_ok()).map(str::to_owned).ok_or(Error::new("INVALID_QUERY"))).transpose()?
                    }else{None};
                    #[cfg(target_os="macos")]
                    if renewal.is_some() && matches!(action.as_str(),"REFRESH"|"REFRESH_WHOOP"|"CONNECT_WHOOP"|"QUERY_WHOOP"|"AUTHORIZE_WHOOP"){
                        return Err(Error::new("QUERY_ORIGINAL_AUTH_FIRST"));
                    }
                    #[cfg(target_os="macos")]
                    if action=="DEVICE_SYNC_NOW" {
                        if !standing_host {return Err(Error::new("ACTION_NOT_AVAILABLE"));}
                        let q=query.as_ref().and_then(Value::as_object).filter(|o|o.len()==1).ok_or(Error::new("INVALID_QUERY"))?;
                        let provider=q.get("brand").and_then(Value::as_str).filter(|v|matches!(*v,"WHOOP"|"OURA")).ok_or(Error::new("INVALID_QUERY"))?;
                        let companion=provider=="WHOOP" && s.standing_provider()!="WHOOP";
                        if !companion && provider!=s.standing_provider(){return Err(Error::new("ACTION_NOT_AVAILABLE"));}
                        let (worker,refresh)=if companion{(&mut local_poller,&local_renewal)}else{(&mut poller,&renewal)};
                        if refresh.is_some(){return Err(Error::new("HOST_BUSY"));}
                        worker.request_now()?;
                        return Ok(s.state());
                    }
                    #[cfg(target_os="macos")]
                    if action=="DEVICE_HISTORY_START" {
                        if !standing_host {return Err(Error::new("ACTION_NOT_AVAILABLE"));}
                        let q=query.as_ref().and_then(Value::as_object).filter(|o|o.len()==2).ok_or(Error::new("INVALID_QUERY"))?;
                        let provider=q.get("brand").and_then(Value::as_str).filter(|v|matches!(*v,"WHOOP"|"OURA")).ok_or(Error::new("INVALID_QUERY"))?;
                        let choice=match (q.get("year").and_then(Value::as_u64),q.get("days").and_then(Value::as_u64)){
                            (Some(y @ 1900..=9999),None)=>format!("{y:04}-01-01"),
                            (None,Some(d @ (7|14|30)))=>format!("LAST_{d}"),_=>return Err(Error::new("INVALID_QUERY"))};
                        let companion=provider=="WHOOP" && s.standing_provider()!="WHOOP";
                        let (worker,refresh)=if companion{(&mut local_poller,&local_renewal)}else{(&mut poller,&renewal)};
                        if refresh.is_some() {return Err(Error::new("HOST_BUSY"));}
                        let status=s.standing_range(provider,&choice,&mut HistoryChoice,&ids,&clock)?;
                        worker.set(false);worker.set(true);
                        let mut state=s.state();state[if companion{"whoop_standing"}else{"standing"}]=status;return Ok(state);
                    }
                    if eight_sleep::known(&action){return eight.action(s,&mut vault,&clock,&action,query.as_ref().ok_or(Error::new("INVALID_QUERY"))?);}
                    if garmin_personal::known(&action){
                        let args=query.as_ref().ok_or(Error::new("INVALID_QUERY"))?;
                        return garmin.action(s,&mut vault,&clock,&action,args,&||c.load(Ordering::SeqCst));
                    }
                    if reports::known(&action) {
                        if epoch_at_submit!=window_epoch.load(Ordering::SeqCst) {return Err(Error::new("CANCELLED"));}
                        report_reader.enter_epoch(epoch_at_submit);
                        let args=query.as_ref().ok_or(Error::new("INVALID_QUERY"))?;
                        return reports::execute(s,&action,args,&file_book,&mut report_reader,&mut bridge,&clock,&||c.load(Ordering::SeqCst)||window_epoch.load(Ordering::SeqCst)!=epoch_at_submit,ticket.as_deref());
                    }
                    #[cfg(all(feature="engineering",not(feature="owner-acceptance"),any(target_os="linux",all(target_os="macos",feature="offline-sleep-rehearsal"))))]
                    if sleep_sample::known(&action) {
                        if whoop_flight.is_some() { return Err(Error::new("HOST_BUSY")); }
                        let args = query.as_ref().ok_or(Error::new("INVALID_QUERY"))?;
                        let cancel = || c.load(Ordering::SeqCst) || closing_worker.load(Ordering::SeqCst)
                            || window_epoch.load(Ordering::SeqCst) != epoch_at_submit;
                        let done = sample.act(&action,args,s,&admission,&vault,&mut bridge,&clock,epoch_at_submit,&cancel);
                        if let Err(e) = &done { eprintln!("R410_ERROR {} {}", action, e.code); }
                        return done;
                    }
                    if catalog::known(&action) {
                        #[cfg(all(target_os="macos",not(feature="engineering")))]
                        if action=="CATALOG_COMPARE_PERSONAL_NODES" {
                            let q=query.as_ref().and_then(Value::as_object).filter(|m|m.len()==1)
                                .ok_or(Error::new("INVALID_QUERY"))?;
                            let offset=q.get("offset").and_then(Value::as_u64).filter(|v|*v<=1_000_000)
                                .ok_or(Error::new("INVALID_QUERY"))? as usize;
                            let other=crate::personal_node::other_root(&crate::platform::personal_base()?,scope.root())?;
                            let other_scope=ptds_sqlite::HostStorageScope::connect_production(&other)?;
                            let other_path=other_scope.target("spaces","local-assets")?;
                            let mut other_vault=crate::platform::auth_vault(&other_scope,Arc::clone(&c))?;
                            let key=ptds_cli::oura_credentials::local_data_key(other_vault.as_mut(),&other_path,false)?;
                            let mut state=s.state();
                            let mut preview=s.flow.store.compare_personal_node(&s.flow.session,&other_scope,&other_path,&key,offset,&clock)?;
                            if epoch_at_submit!=window_epoch.load(Ordering::SeqCst){return Err(Error::new("CANCELLED"));}
                            preview["target_name"]=json!(scope.root().file_name().and_then(|n|n.to_str()));
                            preview["other_name"]=json!(other.file_name().and_then(|n|n.to_str()));
                            state["personal_comparison"]=preview;
                            return Ok(state);
                        }
                        #[cfg(feature="engineering")]
                        let file_space = crate::imports::root() == Some(scope.root()) &&
                            !admission.is_production() && !admission.profile().is_connection_only();
                        #[cfg(not(feature="engineering"))]
                        let file_space = false;
                        let catalog_edits = file_space && option_env!("PTDS_CATALOG_SAMPLE")==Some("1");
                        let fixture_edits = file_space && option_env!("PTDS_REPORT_FIXTURES").is_some();
                        #[cfg(feature="engineering")]
                        if catalog::file_change(&action) {
                            if !catalog_edits { return Err(Error::new("ACTION_NOT_AVAILABLE")); }
                            let args=query.as_ref().ok_or(Error::new("INVALID_QUERY"))?;
                            // Fixed-fixture tools predate the ticketed directory. New directory edits must bind both identities.
                            if (ticket.is_none() || args.get("original").is_none()) &&
                                !(option_env!("PTDS_REPORT_FIXTURES").is_some() && ticket.is_none() && args.get("original").is_none()) {
                                return Err(Error::new("INVALID_QUERY"));
                            }
                            return crate::imports::amend_exam(s,&action,args,&mut bridge,&ids,&clock,&||c.load(Ordering::SeqCst),ticket.as_deref());
                        }
                        #[cfg(feature="engineering")]
                        if action=="CATALOG_PREVIEW_CHUNK" && let Some((epoch,bytes))=&rejected_image
                            && query.as_ref().is_some_and(|q|q["preview"].as_str()==Some(epoch.as_str())) {
                            let q=query.as_ref().ok_or(Error::new("INVALID_QUERY"))?;
                            if q.as_object().is_none_or(|m|m.len()!=2) || !selected.lock().is_ok_and(|id|*id==*epoch) {
                                return Err(Error::new("PREVIEW_EXPIRED"))
                            }
                            let offset=q["offset"].as_u64().ok_or(Error::new("INVALID_QUERY"))?;
                            let mut state=s.state();
                            state["original_chunk"]=catalog::preview_chunk(bytes,offset,json!("IMAGE_OCR"))?;
                            return Ok(state);
                        }
                        #[cfg(feature="engineering")]
                        if device_sources::known(&action) {
                            let q = query.as_ref().ok_or(Error::new("INVALID_QUERY"))?;
                            if matches!(action.as_str(), "SOMA_VALID" | "SOMA_INVALID") && epoch_at_submit != window_epoch.load(Ordering::SeqCst) { return Err(Error::new("CANCELLED")); }
                            let mut deliveries = soma_bridge::DeliveryLoop { receiver: &mut soma, epoch: &window_epoch, closing: &closing_worker, view: &v, analysis: &mut analysis };
                            return device_sources::execute(s, &action, q, &mut bridge, &clock, &|| c.load(Ordering::SeqCst), &mut deliveries, epoch_at_submit);
                        }
                        #[cfg(feature="engineering")]
                        let mut deliveries = soma_bridge::DeliveryLoop { receiver: &mut soma, epoch: &window_epoch, closing: &closing_worker, view: &v, analysis: &mut analysis };
                        let mut result=catalog::execute(s,&action,query.as_ref().ok_or(Error::new("INVALID_QUERY"))?,&mut bridge,&clock,&||c.load(Ordering::SeqCst),ticket.as_deref(),
                            #[cfg(feature="engineering")] &mut deliveries)?;
                        #[cfg(feature="engineering")]
                        if action=="CATALOG_FILE_CAPABILITIES" {
                            result["file_import_available"]=json!(file_import_allowed);
                            result["standard_csv_only"]=json!(selected_csv);
                        }
                        #[cfg(all(feature="engineering",not(feature="owner-acceptance"),any(target_os="linux",all(target_os="macos",feature="offline-sleep-rehearsal"))))]
                        if sleep_sample::enabled() && action == "CATALOG_ANALYSIS" {
                            if window_epoch.load(Ordering::SeqCst) != epoch_at_submit { return Err(Error::new("CANCELLED")); }
                            sample.publish(&mut result, s, epoch_at_submit, &admission, &clock)?;
                        }
                        if let Some(asset)=result.get_mut("asset").filter(|a|a["kind"]=="FILE") {
                            asset["csv_edits_available"]=json!(catalog_edits || fixture_edits);
                            asset["fixture_edits_available"]=json!(fixture_edits);
                        }
                        return Ok(result);
                    }
                    #[cfg(feature="engineering")]
                    if matches!(action.as_str(),"REPORT_CORRECT"|"REPORT_RETRACT"|"REPORT_ORIGINAL") {
                        if option_env!("PTDS_REPORT_FIXTURES").is_none() || admission.is_production(){return Err(Error::new("ACTION_NOT_AVAILABLE"));}
                        if action == "REPORT_ORIGINAL" {
                            if crate::imports::root()!=Some(scope.root()) || admission.profile().is_connection_only(){return Err(Error::new("ACTION_NOT_AVAILABLE"));}
                            return crate::imports::saved_original(s,query.as_ref().ok_or(Error::new("INVALID_QUERY"))?,&clock);
                        }
                        return crate::imports::amend_exam(s,&action,query.as_ref().ok_or(Error::new("INVALID_QUERY"))?,&mut bridge,&ids,&clock,&||c.load(Ordering::SeqCst),ticket.as_deref());
                    }
                    if matches!(action.as_str(),"OURA_EXPORT_PICK"|"OURA_EXPORT_QUERY"){
                        if admission.release().format!=ptds_app::connect_contract::OURA_MOI_PROFILE{return Err(Error::new("ACTION_NOT_AVAILABLE"));}
                        let outcome=if action=="OURA_EXPORT_PICK" {
                            let cancelled=||c.load(Ordering::SeqCst) || window_epoch.load(Ordering::SeqCst)!=epoch_at_submit;
                            if cancelled() { return Err(Error::new("CANCELLED")); }
                            let (start,end)=batch_dates(query.as_ref())?;
                            let period=s.file_window(start,end,&clock)?;
                            bridge.provider=Some("OURA".into());
                            let bytes=crate::secure_input::member_csv(&cancelled)?;
                            s.member_export_in(bytes,&period,&mut bridge,&ids,&clock,&cancelled)?
                        }else{s.lookup_file(query.as_ref().and_then(|q|q["request"].as_str()),&clock)?};
                        let mut state=s.state();
                        if action=="OURA_EXPORT_PICK" {
                            refresh_local(s,&mut state,&clock);
                            state["trend"]=Value::Null;
                            analysis.schedule();
                        }
                        state["official_export"]=outcome;
                        return Ok(state);
                    }
                    #[cfg(target_os="macos")]
                    if matches!(action.as_str(),"STANDING_HISTORY"|"STANDING_MORE"|"STANDING_RECEIPT") {
                        if !standing_host || !s.standing_needs_supplement() {return Err(Error::new("ACTION_NOT_AVAILABLE"));}
                        let mut state=s.state();
                        let args=query.as_ref().unwrap_or(&Value::Null);
                        let request=args["request"].as_str();
                        if action=="STANDING_RECEIPT" {
                            let id=request.ok_or_else(||Error::new("INVALID_QUERY"))?;
                            state["standing_selected"]=s.flow.store.standing_saved_records(&s.flow.session,id,
                                args["offset"].as_u64().unwrap_or(0) as usize,&clock.utc())?;
                        } else {
                            state["standing_history"]=s.flow.store.standing_history(&s.flow.session,request,&clock.utc())?;
                            state["standing_selected"]=Value::Null;
                        }
                        return Ok(state);
                    }
                    #[cfg(target_os="macos")]
                    if matches!(action.as_str(),"STANDING_START"|"STANDING_STOP"|"STANDING_QUERY"|"WHOOP_STANDING_START"|"WHOOP_STANDING_STOP"|"WHOOP_STANDING_QUERY"){
                        let companion=action.starts_with("WHOOP_");
                        if companion && !s.flow.store.local_storage_version()?["schema"].as_i64().is_some_and(ptds_app::host_contract::is_dual_schema){return Err(Error::new("WHOOP_LOCAL_SCHEMA_REQUIRED"));}
                        let (poller,renewal)=if companion{(&mut local_poller,&mut local_renewal)}else{(&mut poller,&mut renewal)};
                        let provider=if companion{"WHOOP"}else{s.standing_provider()};
                        let command=action.strip_prefix("WHOOP_").unwrap_or(&action);
                        if !standing_host{return Err(Error::new("ACTION_NOT_AVAILABLE"));}
                        let mut status=if command=="STANDING_QUERY" {s.flow.store.standing_state_for(&s.flow.session,provider,&clock.utc())?}
                            else if command=="STANDING_START" && let Some(job)=renewal.as_mut() {
                                if job.restart.is_some(){return Err(Error::new("ACTION_NOT_AVAILABLE"));}
                                let consent=s.prepare_restart_during_standing_refresh(&job.request,&mut bridge,&ids,&clock)?;
                                let status=s.flow.store.standing_state_for(&s.flow.session,provider,&clock.utc())?;
                                job.restart=Some(crate::sync::renewal::ConfirmedResume::remember(consent,poller.control_generation,companion,&v));status
                            }else if command=="STANDING_STOP" && let Some(resume)=renewal.as_mut().and_then(|job|job.restart.take()) {
                                resume.forget(&mut v.lock().unwrap());
                                s.flow.store.standing_state_for(&s.flow.session,provider,&clock.utc())?
                            }else if command=="STANDING_STOP" && stopped_resume {
                                // The matching restart rolled back, so the existing stop remains in force.
                                s.flow.store.standing_state_for(&s.flow.session,provider,&clock.utc())?
                            }
                            else if companion{s.local_whoop_control(command=="STANDING_START",&mut bridge,&ids,&clock)?}
                            else {s.standing_control(command=="STANDING_START",&mut bridge,&ids,&clock)?};
                        status["resume_pending"]=json!(renewal.as_ref().is_some_and(|r|r.restart.is_some()));
                        poller.set(status["enabled"]==true);
                        let mut state=s.state();
                        if command=="STANDING_QUERY" && let Some(id)=status["save_request"].as_str() {
                            state["standing_receipt"]=s.flow.store.request_status(&s.flow.session,id,&clock.utc())?;
                        }
                        state[if companion{"whoop_standing"}else{"standing"}]=status;
                        return Ok(state);
                    }
                    #[cfg(feature="engineering")]
                    if action.starts_with("FILE_") {
                        if !file_import_allowed {
                            return Err(Error::new("ACTION_NOT_AVAILABLE"));
                        }
                        bridge.provider=None;
                        let mut args=query.clone().ok_or(Error::new("INVALID_QUERY"))?;
                        let selection=args.as_object_mut().and_then(|o|o.remove("selection")).and_then(|v|v.as_str().map(str::to_owned));
                        let matches_selection=|| selection.as_deref().is_some_and(|id| selected.lock().is_ok_and(|s| !s.is_empty() && id==s.as_str()));
                        if action!="FILE_QUERY" && !matches_selection(){return Err(Error::new("PREVIEW_EXPIRED"));}
                        if matches!(action.as_str(),"FILE_SAVE"|"FILE_CANCEL"|"FILE_EDIT"|"FILE_PREVIEW_PAGE") && !file_preview.as_ref().is_some_and(|(epoch,id)| Some(epoch)==selection.as_ref() && args["preview"].as_str()==Some(id.as_str())){return Err(Error::new("PREVIEW_EXPIRED"));}
                        if action=="FILE_PREVIEW_PAGE" {
                            if option_env!("PTDS_CATALOG_SAMPLE")!=Some("1") || args.as_object().is_none_or(|a|a.len()!=2) {return Err(Error::new("INVALID_QUERY"));}
                            let id=args["preview"].as_str().ok_or(Error::new("INVALID_QUERY"))?;
                            let offset=args["offset"].as_u64().and_then(|v|usize::try_from(v).ok()).ok_or(Error::new("INVALID_QUERY"))?;
                            let mut page=crate::imports::preview_page(&s.flow.session,id,offset,&clock)?;
                            if !matches_selection(){return Err(Error::new("PREVIEW_EXPIRED"));}
                            page["selection"]=json!(selection);
                            let mut state=s.state();state["file_preview"]=page;
                            return Ok(state);
                        }
                        if action=="FILE_PREVIEW" {
                            use crate::imports::work::ChosenMapping;
                            if selected_csv && (args.as_object().is_none_or(|o|o.len()!=1) || !args["file"].is_string()){
                                return Err(Error::new("STANDARD_CSV_REQUIRED"));
                            }
                            let mapping=if ["mapping","workbook","worksheet"].iter().any(|k|args.get(k).is_some()){
                                let edits=args.as_object_mut().and_then(|o|o.remove("date_edits"));
                                if edits.is_some() && args.get("mapping").is_none(){return Err(Error::new("INVALID_QUERY"))}
                                if args.as_object().is_none_or(|o|o.len()!=3) || !args["file"].is_string(){return Err(Error::new("INVALID_QUERY"))}
                                let id=args["original_digest"].as_str().filter(|x|x.len()==64).ok_or(Error::new("INVALID_QUERY"))?;
                                Some(if let Some(sheet)=args.get("worksheet"){
                                    ChosenMapping::Sheet(id.into(),sheet.as_str().ok_or(Error::new("INVALID_QUERY"))?.into())
                                }else if let Some(m)=args.get("workbook"){
                                    ChosenMapping::Workbook(id.into(),serde_json::from_value(m.clone()).map_err(|_|Error::new("INVALID_QUERY"))?)
                                }else{ChosenMapping::Csv(id.into(),serde_json::from_value(args["mapping"].clone()).map_err(|_|Error::new("INVALID_QUERY"))?,edits.map(serde_json::from_value).transpose().map_err(|_|Error::new("INVALID_QUERY"))?.unwrap_or_default())})
                            }else{
                                if args.as_object().is_none_or(|o|o.len()!=1){return Err(Error::new("INVALID_QUERY"))}
                                None
                            };
                            let digest=args["digest"].as_str().filter(|hash|hash.len()==64 && hash.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
                            let epoch=selection.ok_or_else(||Error::new("PREVIEW_EXPIRED"))?;
                            if let Some((_, id))=file_preview.take() { let _=s.flow.session.cancel_preview(&id); }
                            file_place=None;
                            if let Some(key)=args["file"].as_str(){
                                let chosen=file_book.lock().map_err(|_|Error::new("HOST_UNAVAILABLE"))?.get(key)?;
                                file_work.submit_chosen(epoch.clone(),chosen,mapping);
                            } else {file_work.submit(epoch.clone(),digest.ok_or(Error::new("IMPORT_BINDING"))?.to_owned());}
                            let mut state=s.state();
                            state["file_preview"]=Value::Null;
                            state["file_preparing"]=json!(epoch);
                            return Ok(state);
                        }
                        let mut state=crate::imports::execute(s,&action,&args,&mut bridge,&clock,&||(c.load(Ordering::SeqCst) || (action!="FILE_QUERY" && !matches_selection())),file_place.as_ref(),ticket.as_deref())?;
                        if action=="FILE_EDIT" {
                            state["file_preview"]["selection"]=json!(selection);
                        }
                        if action=="FILE_CANCEL" || action=="FILE_SAVE" {
                            file_preview=None;
                            state["file_preview"]=Value::Null;
                            state["file_preparing"]=Value::Null;
                        }
                        return Ok(state);
                    }
                    if admission.release().app_policy.scoped_foreground_sleep()
                        && matches!(action.as_str(),"CHECK"|"SAVE") {
                        return Err(Error::new("PROVIDER_BINDING"));
                    }
                    if admission.profile().is_connection_only() {
                        match action.as_str() {
                            "CHECK" | "SAVE" => return Err(Error::new("HEALTH_CAPABILITY_NOT_ADMITTED")),
                            "EXPORT" | "BACKUP" | "RESTORE" => return Err(Error::new("ASSET_CAPABILITY_NOT_ADMITTED")),
                            _ => (),
                        }
                    }
                    if action.starts_with("HEALTH7_") {
                        bridge.provider=Some("OURA".into());
                        let cancel=||c.load(Ordering::SeqCst);
                        return match action.as_str(){
                            "HEALTH7_PERSONAL_ENABLE" => {
                                let raw = crate::platform::product_settings("oura-personal-policy.json")?
                                    .ok_or_else(|| Error::new("OURA_POLICY_NOT_CONFIGURED"))?;
                                let session = &s.flow.session;
                                let binding = ptds_app::connect_contract::StandingDeviceBinding {
                                    device: s.flow.store.personal_oura_binding(session, &target, &clock)?,
                                    connection: s.flow.store.standing_connection(session, &clock)?,
                                };
                                let record = ptds_app::connect_contract::oura_policy::bind(
                                    &raw, &admission, binding, ptds_app::connect_contract::unix(&clock)?)?;
                                if cancel() { return Err(Error::new("CANCELLED")); }
                                s.health7_install(&record, false, &mut bridge, &ids, &clock)?;
                                Ok(s.state())
                            }
                            "HEALTH7_BINDINGS"|"HEALTH7_STANDING_BINDINGS"=>{
                                let root=scope.root();
                                let _lock=crate::platform::checked_health_base(root,&admission,ptds_app::connect_contract::unix(&clock)?)?;
                                let flow=&mut s.flow;
                                let snapshot=flow.store.health7_binding_snapshot(&flow.session,&target,&clock)?;
                                let connection=if action=="HEALTH7_STANDING_BINDINGS"{Some(flow.store.standing_connection(&flow.session,&clock)?)}else{None};
                                let mut summary=json!({"snapshot":snapshot});
                                if let Some(conn)=&connection{summary["standing_connection"]=json!(conn);}
                                let mut a=flow.session.prepare_profile_action("HEALTH7_BINDINGS",summary,&admission.profile(),&mut bridge,&ids,&clock)?;
                                crate::platform::check_health_bytes(root,&admission,ptds_app::connect_contract::unix(&clock)?)?;
                                if cancel(){return Err(Error::new("CANCELLED"));}
                                let binding=flow.store.health7_device_binding(&flow.session,&target,&mut a,&clock)?;
                                let path=if let Some(connection)=connection{
                                    let record=ptds_app::connect_contract::StandingDeviceBinding{device:binding.clone(),connection};
                                    crate::platform::deliver_standing_binding(root,a.request(),&record)?
                                }else{crate::platform::deliver_health_binding(root,a.request(),&binding)?};
                                let mut state=s.state();
                                state["health7"]["device_delivery"]=json!({"fields":binding,"path":path});
                                Ok(state)
                            },
                            "HEALTH7_INSTALL"=>{
                                let raw=crate::platform::health7_file(&mut bridge)?;
                                s.health7_install(&raw,false,&mut bridge,&ids,&clock)?;Ok(s.state())
                            },
                            "HEALTH7_WITHDRAW"=>{s.health7_withdraw(&mut bridge,&ids,&clock)?;Ok(s.state())},
                            "HEALTH7_QUERY"=>{
                                let mut state=s.health7_query(&clock)?;
                                let last=bridge.view.lock().map_err(|_|Error::new("HOST_UNAVAILABLE"))?.last_health_confirmation.clone();
                                if let Some((op,id))=last {
                                    use ptds_app::ports::Clock;
                                    let receipt=s.flow.store.request_status(&s.flow.session,&id,&clock.utc())?;
                                    state["health7"]["original"]=json!({"operation":op,"request_id":id,"state":receipt["state"]});
                                }
                                Ok(state)
                            },
                            "HEALTH7_UPGRADE"=>{
                                s.health9_upgrade(&mut bridge,&ids,&clock)?;
                                Ok(s.state())
                            },
                            "HEALTH7_ERASE"=>{
                                let connection=query.as_ref().and_then(|v|v.get("connection")).and_then(Value::as_str).ok_or_else(||Error::new("HEALTH9_CONNECTION"))?;
                                s.health9_erase(connection,&mut bridge,&ids,&clock)?;Ok(s.state())
                            },
                            "HEALTH7_RESUME_ERASURE"=>{
                                let request=query.as_ref().and_then(|v|v.get("request")).and_then(Value::as_str).ok_or_else(||Error::new("REQUEST_UNKNOWN"))?;
                                s.health9_resume(request,&clock)?;Ok(s.state())
                            },
                            "HEALTH7_CHECK"=>{
                                s.health7_cancel(&clock)?;
                                let _lock=crate::platform::checked_health_base(scope.root(),&admission,ptds_app::connect_contract::unix(&clock)?)?;
                                let day=bridge.completed_day()?;
                                let window=ptds_app::connect_contract::foreground_window(&day,None)?;
                                s.health7_direct(window,false,&vault,&mut bridge,&ids,&clock,&cancel)
                            },
                            "HEALTH7_SAVE"=>s.health7_direct(s.health7_window()?,true,&vault,&mut bridge,&ids,&clock,&cancel),
                            _=>Err(Error::new("ACTION_NOT_AVAILABLE")),
                        };
                    }
                    if let Some((operation, provider)) = direct_action(&action) {
                        s.select_connection(provider)?;
                        let cancelled = || c.load(Ordering::SeqCst);
                        if admission.release().app_policy.scoped_foreground_sleep() || admission.profile().whoop_standing() {
                            if operation=="QUERY" {return s.query_direct(&vault,&clock);}
                            let mut auth=AuthClient::new(admission.clone(),crate::platform::auth_vault(&scope,c.clone())?,
                                broker_browser(&admission))?.select_provider(provider)?;
                            return match operation {
                                "CONNECT"=>s.authorize(&mut auth,&mut vault,&ids,&clock,&cancelled),
                                "DISCONNECT"=>s.disconnect(&mut auth,&mut vault,&mut bridge,&ids,&clock,&cancelled),
                                "REFRESH"=>s.refresh(&mut auth,&mut vault,&ids,&clock,&cancelled),
                                _=>Err(Error::new("ACTION_NOT_AVAILABLE")),
                            };
                        }
                        return match operation {
                            "QUERY" => s.query_direct(&vault,&clock),
                            "END" => s.end_direct(&mut bridge,&clock,&cancelled),
                            "CREDENTIAL" => s.replace_local_secret(&mut vault,&mut bridge,&ids,&clock,&cancelled,
                                ||crate::secure_input::application_secret(provider,&cancelled)),
                            "DISCONNECT" => s.disconnect_with(|_| Err(Error::new("VENDOR_REVOCATION_NOT_PERFORMED")),
                                &mut vault, &mut bridge, &ids, &clock, &cancelled),
                            "CONNECT" | "REFRESH" => {
                                let mut client = if provider=="WHOOP" && s.flow.store.local_whoop_available(&s.flow.session,&clock)? {
                                    whoop_local::oauth(s,&admission,&mut vault,operation=="CONNECT",&clock,&cancelled)?
                                }else{local_client(&admission, provider, operation == "CONNECT",&mut vault, &clock, &cancelled)?};
                                if operation == "CONNECT" { s.authorize(&mut client, &mut vault, &ids, &clock, &cancelled) }
                                else { s.refresh(&mut client, &mut vault, &ids, &clock, &cancelled) }
                            }
                            _ => Err(Error::new("ACTION_NOT_AVAILABLE")),
                        };
                    }
                    if (admission.release().app_policy.policy.version == "4" || admission.release().app_policy.whoop_broker()) &&
                        matches!(action.as_str(),"AUTHORIZE"|"AUTHORIZE_WHOOP"|"REAUTHORIZE_WHOOP"|"REFRESH"|"DISCONNECT"|"QUERY"|"PAUSE") {
                        return Err(Error::new("PROVIDER_BINDING"));
                    }
                    match action.as_str() {
                        "AUTHORIZE" | "AUTHORIZE_WHOOP" | "REFRESH" | "REAUTHORIZE_WHOOP"
                        | "DISCONNECT" => {
                            let provider =
                                if action == "AUTHORIZE_WHOOP" || action == "REAUTHORIZE_WHOOP" {
                                    "WHOOP".into()
                                } else if action == "REFRESH" || action == "DISCONNECT" {
                                    s.provider(&clock)?
                                } else {
                                    "OURA".into()
                                };
                            let make_auth = || {
                                AuthClient::new(
                                    admission.clone(),
                                    crate::platform::auth_vault(&scope,c.clone())?,
                                    broker_browser(&admission),
                                )?
                                .select_provider(&provider)
                            };
                            if action == "DISCONNECT" {
                                return s.disconnect_with(
                                    |request| make_auth()?.revoke(request, &|| c.load(Ordering::SeqCst)),
                                    &mut vault, &mut bridge, &ids, &clock, &|| c.load(Ordering::SeqCst));
                            }
                            let mut auth = make_auth()?;
                            match action.as_str() {
                                "REAUTHORIZE_WHOOP" => s.reauthorize_same_subject(
                                    &mut auth,
                                    &mut vault,
                                    &ids,
                                    &clock,
                                    &|| c.load(Ordering::SeqCst),
                                ),
                                "REFRESH" => {
                                    s.refresh(&mut auth, &mut vault, &ids, &clock, &|| {
                                        c.load(Ordering::SeqCst)
                                    })
                                }
                                _ => s.authorize(&mut auth, &mut vault, &ids, &clock, &|| {
                                    c.load(Ordering::SeqCst)
                                }),
                            }
                        }
                        "WHOOP_SLEEP_PAUSE" | "WHOOP_SLEEP_RESUME" => {
                            let pause=action=="WHOOP_SLEEP_PAUSE";
                            let mut result=s.set_sleep_pause(pause,&mut bridge,&ids,&clock)?;
                            if let Some(flight)=&mut whoop_flight {
                                if !flight.superseded_by_pause {
                                    if let Err(error)=s.record_sleep_attempt("CANCELLED",&clock) {
                                        result["read_errors"]["whoop_attempt"]=json!(error.code);
                                    }
                                    flight.superseded_by_pause=true;
                                }
                                flight.cancel();
                            }
                            selected_window=None;
                            Ok(result)
                        }
                        "WHOOP_SAVES" | "WHOOP_RECEIPT" => {
                            let request=query.as_ref().and_then(|q|q["request"].as_str());
                            if action=="WHOOP_RECEIPT" && request.is_none(){return Err(Error::new("INVALID_QUERY"));}
                            s.lookup_sleep(request,&clock)?;
                            let mut state=s.state();
                            if action=="WHOOP_RECEIPT" {
                                state["whoop_selected"]=s.whoop_sleep_info(request,&clock)?;
                            } else {
                                state["whoop_sleep"]=s.whoop_sleep_info(None,&clock)?;
                            }
                            Ok(state)
                        }
                        "WHOOP_SLEEP_CHECK" | "WHOOP_SLEEP_SAVE" => {
                            if !admission.release().app_policy.scoped_foreground_sleep()
                                || admission.profile().whoop_standing() || s.health_schema10(){
                                return Err(Error::new("PROVIDER_NOT_AVAILABLE"));
                            }
                            if whoop_flight.is_some(){return Err(Error::new("HOST_BUSY"));}
                            let save=action=="WHOOP_SLEEP_SAVE";
                            if save && sleep_check_epoch!=Some(epoch_at_submit) {
                                s.cancel(&clock)?;
                                return Err(Error::new("CHECK_REQUIRED"));
                            }
                            sleep_check_epoch=None;
                            bridge.provider=Some("WHOOP".into());
                            let dates=batch_dates(query.as_ref())?;
                            whoop_flight=Some(connection::SleepFlight::start(s,save,dates,&vault,&mut bridge,&ids,&clock,
                                window_epoch.clone(),epoch_at_submit)?);
                            Ok(s.state())
                        }
                        "CHECK" => {
                            s.flow.cancel_check(&clock)?;
                            bridge.provider = Some(s.provider(&clock)?);
                            selected_window = None;
                            let day = bridge.completed_day()?;
                            let window = s.next_window(&day, &clock)?;
                            selected_window = Some(window.clone());
                            s.check_direct(window, &vault, &mut bridge, &ids, &clock, &|| {
                                c.load(Ordering::SeqCst)
                            })
                        }
                        "SAVE" => {
                            bridge.provider = Some(s.provider(&clock)?);
                            let window = selected_window
                                .clone()
                                .ok_or_else(|| Error::new("CHECK_REQUIRED"))?;
                            s.save_direct(window, &vault, &mut bridge, &ids, &clock, &|| {
                                c.load(Ordering::SeqCst)
                            })
                        }
                        "CANCEL" => s.cancel(&clock),
                        "QUERY" => {
                            if s.auth_query_needs_client(&clock)? {
                                #[cfg(feature="engineering")]
                                if crate::imports::root().is_some() && option_env!("PTDS_WHOOP5_DEMO")!=Some("1") {
                                    return Err(Error::new("QUERY_ORIGINAL_AUTH_FIRST"));
                                }
                                let mut auth = AuthClient::new(
                                    admission.clone(),
                                    crate::platform::auth_vault(&scope,c.clone())?,
                                    broker_browser(&admission),
                                )?;
                                s.query_auth(&mut auth, &mut vault, &clock, &|| {
                                    c.load(Ordering::SeqCst)
                                })
                            } else {
                                s.query(&clock)
                            }
                        }
                        "HISTORY" | "HISTORY_NEXT" | "HISTORY_PREVIOUS" | "SEVEN_DAY_TREND"
                        | "OBSERVATIONS" | "OBSERVATIONS_NEXT" | "OBSERVATIONS_PREVIOUS" => {
                            assets::read(s, &action, query, &clock)
                        }
                        "EXPORT" => {
                            let name = format!("package-{}", ids.next()?);
                            let target = scope.target("exports", &name)?;
                            let mut r = ptds_cli::oura_assets::deliver(
                                &mut s.flow.store,
                                &s.flow.session,
                                "EXPORT_JSON",
                                &target,
                                None,
                                &mut bridge,
                                &ids,
                                &clock,
                                &|| c.load(Ordering::SeqCst),
                            )?;
                            r["target"] = json!(target);
                            Ok(json!({"state":"PUBLISHED","result":r}))
                        }
                        "BACKUP" => {
                            let target =
                                scope.target("backups", &format!("backup-{}", ids.next()?))?;
                            let key =
                                crate::secure_input::recovery(true, &|| c.load(Ordering::SeqCst))?;
                            let mut r = ptds_cli::oura_assets::deliver(
                                &mut s.flow.store,
                                &s.flow.session,
                                "BACKUP",
                                &target,
                                Some(&key),
                                &mut bridge,
                                &ids,
                                &clock,
                                &|| c.load(Ordering::SeqCst),
                            )?;

                            r["target"] = json!(target);
                            Ok(json!({"state":"BACKED_UP","result":r}))
                        }
                        "RESTORE" => {
                            report_reader.clear();
                            let backup =
                                crate::secure_input::backup(&scope, &|| c.load(Ordering::SeqCst))?;
                            let key =
                                crate::secure_input::recovery(false, &|| c.load(Ordering::SeqCst))?;
                            let target =
                                scope.target("spaces", &format!("restored-{}", ids.next()?))?;
                            s.restore_with_key(
                                &backup,
                                &target,
                                &key,
                                &mut vault,
                                &mut bridge,
                                &ids,
                                &clock,
                                &|| c.load(Ordering::SeqCst),
                            )
                        }
                        "PAUSE" => s.pause(&mut bridge, &ids, &clock),
                        _ => Err(Error::new("ACTION_NOT_AVAILABLE")),
                    }
                })();
                // Store reads happen on the worker, outside the view mutex. State
                // polling only clones the published DTO and cannot cause audit growth.
                let result = result.map(|mut state| {
                    if action == "RESTORE" && let Some(object) = state.as_object_mut()
                        && let Some(restored) = object.remove("data") {
                        object.insert("isolated_restore".into(), restored);
                    }
                    if matches!(action.as_str(), "SAVE" | "FILE_SAVE" | "QUERY" | "HEALTH7_SAVE" | "HEALTH7_ERASE" | "HEALTH7_RESUME_ERASURE" | "AUTHORIZE_WHOOP" | "WHOOP_SLEEP_SAVE" | "DISCONNECT" | "CREATE" | "REPORT_CORRECT" | "REPORT_RETRACT" | "MANUAL_SAVE" | "MANUAL_CORRECT" | "MANUAL_RETRACT") && let Some(s) = &mut owner {
                        refresh_local(s, &mut state, &clock);
                        state["trend"] = Value::Null;
                        if matches!(action.as_str(),"SAVE"|"FILE_SAVE"|"HEALTH7_SAVE"|"WHOOP_SLEEP_SAVE"|"REPORT_CORRECT"|"REPORT_RETRACT"|"MANUAL_SAVE"|"MANUAL_CORRECT"|"MANUAL_RETRACT")
                            && state["state"]!="CANCELLED" { analysis.schedule(); }
                    }
                    if direct_action(&action).is_some_and(|(_, provider)| provider == "WHOOP")
                        && let Some(s) = &mut owner {
                        // This device can still have history from a disconnected account.
                        // Re-read the current connection before publishing its source card.
                        assets::refresh_sleep(s, &mut state, &clock);
                    }
                    if state["allowed_actions"].is_null() && let Some(s) = &owner {
                        let service = s.state();
                        for key in ["providers", "active_provider", "health7", "single_batch"] {
                            if let Some(value) = service.get(key) { state[key] = value.clone(); }
                        }
                        state["allowed_actions"] = service["allowed_actions"].clone();
                        state["connected"] = service["connected"].clone();
                        if let Some(capability) = service.get("health_capability") {
                            state["health_capability"] = capability.clone();
                        }
                        if state.get("result").is_none() { state["result"] = service["result"].clone(); }
                    }
                    state
                });
                let mut view = v.lock().unwrap();
                view.busy = false;
                match result {
                    Ok(mut state) => {
                        let verified_sleep = state.get("whoop_sleep").is_some_and(Value::is_object);
                        retain_local(&mut state, &view.state);
                        if matches!(action.as_str(),"WHOOP_SLEEP_PAUSE" | "WHOOP_SLEEP_RESUME")
                            && state["connector_activity"]["WHOOP"]["phase"] == "SYNCING" {
                            connection::finish_activity(&mut state,"WHOOP","CANCELLED",clock.utc());
                        }
                        if verified_sleep { state["read_errors"]["whoop_sleep"] = Value::Null; }
                        if matches!(action.as_str(),"HEALTH7_ERASE"|"HEALTH7_RESUME_ERASURE"|"RESTORE"|"CONFIGURE") {
                            state["standing_history"]=Value::Null;state["standing_selected"]=Value::Null;
                            state["report_receipt"] = Value::Null;
                        }
                        // Successful explicit reads clear only their own stale error.
                        if action.starts_with("HISTORY") { state["read_errors"]["data"] = Value::Null; }
                        if action.starts_with("OBSERVATIONS") { state["read_errors"]["observations"] = Value::Null; }
                        if action == "SEVEN_DAY_TREND" { state["read_errors"]["trend"] = Value::Null; }
                        if let Some((provider,kind))=connection::activity(&action) {
                            if kind=="AUTHORIZING" {state["connector_activity"][provider]=Value::Null;}
                            else if whoop_flight.is_none() {
                                connection::finish_activity(&mut state,provider,if action=="WHOOP_SLEEP_SAVE" {"COMMITTED"} else {"CHECKED"},clock.utc());
                            }
                        }
                        if action=="STANDING_STOP" {let provider=state["standing"]["provider"].as_str().unwrap_or("OURA").to_owned();state["connector_activity"][provider]=Value::Null;}
                        if let Some(("DISCONNECT",provider))=direct_action(&action) {state["connector_activity"][provider]=Value::Null;}
                        let restart = state["state"] == "CONFIGURATION_INSTALLED_RESTART_REQUIRED";
                        view.state = state;
                        view.error = None;
                        if restart { return view.state["close_status"] != "UNKNOWN"; }
                    }
                    Err(e) => {
                        let mut state = owner.as_ref().map(|s| s.state()).unwrap_or_else(|| view.state.clone());
                        if matches!(action.as_str(),"HEALTH7_ERASE"|"HEALTH7_RESUME_ERASURE"){
                            state["data"]=Value::Null; state["observations"]=Value::Null; state["trend"]=Value::Null;
                            state["health7"]["results"]=Value::Null; state["read_errors"]=Value::Null;
                        } else {retain_local(&mut state, &view.state);}
                        if matches!(action.as_str(),"STANDING_HISTORY"|"STANDING_MORE"|"STANDING_RECEIPT") {
                            state["standing_history"]=Value::Null;state["standing_selected"]=Value::Null;
                        }
                        if let Some((provider,kind))=connection::activity(&action) {
                            if kind=="AUTHORIZING" {state["connector_activity"][provider]=Value::Null;}
                            else {connection::finish_activity(&mut state,provider,e.code,clock.utc());}
                        }
                        if action == "FILE_QUERY" { state["report_receipt"] = Value::Null; }
                        let key = if action.starts_with("HISTORY") { Some("data") }
                            else if action.starts_with("OBSERVATIONS") { Some("observations") }
                            else if action == "SEVEN_DAY_TREND" { Some("trend") } else { None };
                        if let Some(key) = key {
                            state[key] = Value::Null;
                            state["read_errors"][key] = json!(e.code);
                        }
                        view.state = state;
                        view.error = Some(e.code.into());
                    }
                }
            }
            #[cfg(feature="engineering")]
            drop(soma);
            report_reader.clear();
            if let Some(mut service)=owner.take() {
                if let Some(flight)=whoop_flight.take(){ flight.cancel(); let _=flight.finish(&mut service,&ids,&clock); }
                let completed=analysis.close(&mut service).is_ok();
                service.close().is_ok() && completed
            } else { true }
        });
        Self {
            chosen,
            file_selection, tx,
            view,
            cancel,
            foreground_epoch,
            closing,
            join: Mutex::new(Some(join)),
            close_result: std::sync::OnceLock::new(),
        }
    }
    #[cfg(feature="engineering")]
    pub fn register_native_files(&self, paths:&[String])->std::result::Result<Value,String>{
        if crate::imports::root().is_none() || option_env!("PTDS_CATALOG_SAMPLE")!=Some("1"){return Err("ACTION_NOT_AVAILABLE".into());}
        let epoch=NativeIds.next().map_err(|e|e.code.to_owned())?;
        self.action_query("FILE_SELECTION",Some(json!({"selection":epoch})))?;
        let mut book=self.chosen.lock().map_err(|_|"HOST_UNAVAILABLE")?;
        // A completed picker selection replaces the previous selection, even if a new file is refused.
        *book=Default::default();
        if option_env!("PTDS_ENGINEERING_SELECTED_CSV")==Some("1") && paths.iter().any(|p|
            std::path::Path::new(p).extension().and_then(|x|x.to_str()).is_none_or(|x|!x.eq_ignore_ascii_case("csv"))) {
            return Err("STANDARD_CSV_REQUIRED".into());
        }
        book.replace(paths,&NativeIds,false).map_err(|e|e.code.into())
    }
    pub fn register_report(&self,paths:&[String])->std::result::Result<Value,String>{
        let mut book=self.chosen.lock().map_err(|_|"HOST_UNAVAILABLE")?;
        *book=Default::default();
        book.replace(paths,&NativeIds,true).map_err(|e|e.code.into())
    }
    pub fn action(&self, action: &str) -> std::result::Result<(), String> {
        self.action_query(action, None)
    }
    pub fn action_query(&self, action: &str, query: Option<Value>) -> std::result::Result<(), String> {
        #[cfg(feature="offline-sleep-rehearsal")]
        if !rehearsal::allowed(action) { return Err("ACTION_NOT_AVAILABLE".into()); }
        #[cfg(feature="engineering")]
        if action=="FILE_SELECTION" && crate::imports::root().is_some() {
            let fields=query.as_ref().and_then(Value::as_object).filter(|m|m.len()==1).ok_or("INVALID_QUERY")?;
            let id=fields.get("selection").and_then(Value::as_str).ok_or("INVALID_QUERY")?;
            ptds_app::grants::id(id).map_err(|_|"INVALID_QUERY")?;
            *self.file_selection.lock().map_err(|_|"HOST_UNAVAILABLE")?=id.to_owned();
            let mut view=self.view.lock().map_err(|_|"HOST_UNAVAILABLE")?;
            view.state["file_preview"]=Value::Null;
            view.state["file_preparing"]=Value::Null;
            return Ok(());
        }
        #[cfg(feature="engineering")]
        let files=crate::imports::root().is_some() && (matches!(action,"FILE_PREVIEW"|"FILE_PREVIEW_PAGE"|"FILE_EDIT"|"FILE_SAVE"|"FILE_CANCEL"|"FILE_QUERY")
            || (option_env!("PTDS_REPORT_FIXTURES").is_some() && matches!(action,"REPORT_CORRECT"|"REPORT_RETRACT"|"REPORT_ORIGINAL")));
        #[cfg(not(feature="engineering"))]
        let files=false;
        let argument = match action {
            "HEALTH7_ERASE" => Some("connection"),
            "HEALTH7_RESUME_ERASURE" | "STANDING_MORE" | "WHOOP_SETUP_SECRET" | "WHOOP_SETUP_SECRET_STATUS" => Some("request"),
            _ => None,
        };
        if action=="WHOOP_SETUP_CONNECT" {
            let o=query.as_ref().and_then(Value::as_object).filter(|o|o.len()==2).ok_or("INVALID_QUERY")?;
            let id=o.get("client_id").and_then(Value::as_str).filter(|s|!s.is_empty() && s.len()<=128 && s.is_ascii()).ok_or("INVALID_QUERY")?;
            let _=id;
            ptds_app::grants::id(o.get("ticket").and_then(Value::as_str).ok_or("INVALID_QUERY")?).map_err(|_|"INVALID_QUERY")?;
        } else if let Some(name) = argument {
            let fields = query.as_ref().and_then(Value::as_object).ok_or("INVALID_QUERY")?;
            let id = fields.get(name).and_then(Value::as_str).ok_or("INVALID_QUERY")?;
            if fields.len() != 1 || ptds_app::grants::id(id).is_err() {
                return Err("INVALID_QUERY".into());
            }
        } else if matches!(action, "OURA_EXPORT_PICK"|"WHOOP_SLEEP_CHECK"|"WHOOP_SLEEP_SAVE") {
            batch_dates(query.as_ref()).map_err(|_|"INVALID_QUERY")?;
        } else if action=="WHOOP_RECEIPT" || (action=="OURA_EXPORT_QUERY" && query.is_some()) {
            let fields=query.as_ref().and_then(Value::as_object).filter(|o|o.len()==1).ok_or("INVALID_QUERY")?;
            let id=fields.get("request").and_then(Value::as_str).ok_or("INVALID_QUERY")?;
            ptds_app::grants::id(id).map_err(|_|"INVALID_QUERY")?;
        } else if action == "STANDING_RECEIPT" {
            let obj=query.as_ref().and_then(Value::as_object).ok_or("INVALID_QUERY")?;
            let id=obj.get("request").and_then(Value::as_str).ok_or("INVALID_QUERY")?;
            if ptds_app::grants::id(id).is_err() || obj.keys().any(|k|k!="request" && k!="offset") ||
                obj.get("offset").is_some_and(|v|v.as_u64().is_none_or(|n| n>1_000_000 || n%50!=0)) {
                return Err("INVALID_QUERY".into());
            }
        } else if action == "SEVEN_DAY_TREND" {
            if let Some(q) = &query {
                let o=q.as_object().ok_or("INVALID_QUERY")?;
                let day=q["end_day"].as_str().ok_or("INVALID_QUERY")?;
                if o.len()!=1 || ptds_app::provider_api::date(day).is_err() {return Err("INVALID_QUERY".into());}
            }
        } else if query.is_some() && !files && !catalog::known(action) && !["HISTORY", "OBSERVATIONS_NEXT", "OBSERVATIONS_PREVIOUS"].contains(&action) {
            return Err("INVALID_QUERY".into());
        }
        if action == "CANCEL" {
            #[cfg(feature="engineering")]
            if self.view.lock().is_ok_and(|v|v.state["file_preparing"].is_string()) {
                self.file_selection.lock().map_err(|_|"HOST_UNAVAILABLE")?.clear();
                let mut view=self.view.lock().map_err(|_|"HOST_UNAVAILABLE")?;
                view.state["file_preparing"]=Value::Null;
                view.state["file_preview"]=Value::Null;
                return Ok(());
            }
            self.cancel.store(true, Ordering::SeqCst);
            self.foreground_epoch.fetch_add(1,Ordering::SeqCst);
            let v = self.view.lock().map_err(|_| "HOST_UNAVAILABLE")?;
            if v.busy || v.pending.is_some() {
                return Ok(());
            }
        }
        if ![
            "CANCEL",
            "CONFIGURE", "RETRY_SPACE", "OPEN_STANDARD_NODE", "OPEN_070_NODE",
            "OURA_EXPORT_PICK","OURA_EXPORT_QUERY","STANDING_START","STANDING_STOP","STANDING_QUERY","STANDING_HISTORY","STANDING_MORE","STANDING_RECEIPT",
            "CREATE",
            "AUTHORIZE",
            "AUTHORIZE_WHOOP",
            "WHOOP_STANDING_START","WHOOP_STANDING_STOP","WHOOP_STANDING_QUERY",
            "OURA_SETUP_CHECK","WHOOP_SETUP_PREPARE","WHOOP_SETUP_SECRET","WHOOP_SETUP_SECRET_STATUS","WHOOP_SETUP_CONNECT","WHOOP_LOCAL_BIND", "WHOOP_LOCAL_INSTALL", "WHOOP_LOCAL_UPGRADE", "WHOOP_LOCAL_STATUS",
            "WHOOP_SLEEP_CHECK","WHOOP_SLEEP_SAVE","WHOOP_SAVES","WHOOP_RECEIPT","WHOOP_SLEEP_PAUSE","WHOOP_SLEEP_RESUME",
            "REAUTHORIZE_WHOOP",
            "REFRESH",
            "DISCONNECT",
            "CHECK",
            "SAVE",
            "QUERY",
            "HEALTH7_INSTALL",
            "HEALTH7_BINDINGS",
            "HEALTH7_STANDING_BINDINGS",
            "HEALTH7_WITHDRAW",
            "HEALTH7_ERASE",
            "HEALTH7_UPGRADE",
            "HEALTH7_RESUME_ERASURE",
            "HEALTH7_CHECK",
            "HEALTH7_SAVE",
            "HEALTH7_QUERY",
            "HISTORY",
            "SEVEN_DAY_TREND",
            "HISTORY_NEXT",
            "HISTORY_PREVIOUS",
            "OBSERVATIONS",
            "OBSERVATIONS_NEXT",
            "OBSERVATIONS_PREVIOUS",
            "EXPORT",
            "BACKUP",
            "RESTORE",
            "PAUSE",
        ]
        .contains(&action) && !files && !catalog::known(action) && direct_action(action).is_none()
        {
            return Err("ACTION_NOT_AVAILABLE".into());
        }
        let mut v = self.view.lock().map_err(|_| "HOST_UNAVAILABLE")?;
        if v.pending.is_some() || v.busy || self.closing.load(Ordering::SeqCst) {
            return Err("HOST_BUSY".into());
        }
        #[cfg(target_os="macos")]
        let resume = v.resume.as_ref().filter(|gate|gate.applies(action)).cloned();
        self.tx.try_send(HostAction { name: action.into(), query, epoch: self.foreground_epoch.load(Ordering::SeqCst),
            #[cfg(target_os="macos")] resume: resume.clone() }).map_err(|_| "HOST_BUSY")?;
        #[cfg(target_os="macos")]
        if let Some(gate)=resume { gate.stop(); }
        v.busy = true;
        Ok(())
    }
    pub fn respond(&self, r: Response) -> std::result::Result<(), String> {
        if !["approve", "decline"].contains(&r.decision.as_str()) {
            return Err("INVALID_DECISION".into());
        }
        if r.operation != "INPUT_COMPLETED_DAY" && r.value.is_some() {
            return Err("BINDING_MISMATCH".into());
        }
        if r.value.as_ref().is_some_and(|v| v.len() > 10) {
            return Err("INVALID_DATE".into());
        }
        let mut v = self.view.lock().map_err(|_| "HOST_UNAVAILABLE")?;
        let p = v.pending.as_ref().ok_or("REVIEW_ABSENT")?;
        if p.response.challenge != r.challenge
            || p.response.request != r.request
            || p.response.operation != r.operation
        {
            return Err("BINDING_MISMATCH".into());
        }
        let p = v.pending.take().unwrap();
        p.sender.try_send(r).map_err(|_| "REVIEW_EXPIRED".into())
    }
    pub fn snapshot(&self) -> std::result::Result<Value, String> {
        let v = self.view.lock().map_err(|_| "HOST_UNAVAILABLE")?;
        #[cfg(feature="offline-sleep-rehearsal")]
        if cfg!(feature="offline-sleep-rehearsal") {
            return Ok(json!({"offline_rehearsal":true,"state":v.state,"review":v.review,"error":v.error,
                "busy":v.busy,"environment":"SYNTHETIC_TEST","file_imports":false,"bundled_csv":false}));
        }
        // The official picker is a native, bounded selection, not generic FILE_IMPORTS.
        let mut state = v.state.clone();
        if state["single_batch"].is_object() {
            state["single_batch"]["native_picker"] = json!(cfg!(target_os="macos"));
            #[cfg(feature="engineering")]
            {
                let limited = option_env!("PTDS_HEALTH7_NATIVE_REVIEW_ROOT").is_some();
                let file = state["single_batch"]["file"] == true;
                if (file && (crate::imports::root().is_some() ||
                    (limited && !(cfg!(target_os="macos") && option_env!("PTDS_STANDING_SYNC")==Some("1")
                        && !cfg!(feature="owner-acceptance"))))) ||
                    (!file && limited && state["single_batch"]["sleep"] == true) {
                    state["single_batch"]["host_restricted"]=json!(true);
                }
            }
        }
        Ok(
            json!({"soma_exercise":cfg!(feature="engineering") && option_env!("PTDS_DEVICE_EXERCISE")==Some("1"),"device_exercise":cfg!(feature="engineering") && option_env!("PTDS_DEVICE_EXERCISE")==Some("1"),"png_imports":cfg!(feature="engineering") && option_env!("PTDS_REGULAR_OCR_DIR").is_some() && option_env!("PTDS_REGULAR_PYTHON").is_some(),"bundled_csv":bundled_sample_csv_enabled(),"file_imports":!cfg!(feature="owner-acceptance") && cfg!(feature="engineering") && option_env!("PTDS_REGULAR_SYNTHETIC_ROOT").is_some(),"state":state,"review":v.review,"error":v.error,"busy":v.busy,"environment":v.environment}),
        )
    }
    #[cfg(target_os="macos")]
    pub fn detach_window(&self){
        self.foreground_epoch.fetch_add(1,Ordering::SeqCst);
        self.cancel.store(true,Ordering::SeqCst);
        if let Ok(mut selected)=self.file_selection.lock(){selected.clear();}
    }
    pub fn close(&self) -> bool {
        self.closing.store(true, Ordering::SeqCst);
        #[cfg(target_os="macos")]
        if let Ok(view)=self.view.lock() && let Some(gate)=&view.resume { gate.stop(); }
        self.foreground_epoch.fetch_add(1,Ordering::SeqCst);
        self.cancel.store(true, Ordering::SeqCst);
        *self.close_result.get_or_init(|| {
            let Some(worker) = self.join.lock().ok().and_then(|mut handle| handle.take()) else {
                return false;
            };
            let _ = self.tx.try_send("QUIT".into());
            worker.join().unwrap_or(false)
        })
    }
}
pub enum Host{
    #[cfg(target_os="macos")] Unavailable,
    Local(Controller),
    #[cfg(target_os="macos")]
    Attached(crate::sync::Remote),
}
impl Host{
    pub fn start()->Self{
        if cfg!(feature="offline-sleep-rehearsal") {return Self::Local(Controller::start());}
        #[cfg(target_os="macos")]
        if crate::sync::enabled() && crate::sync::use_remote(){
            return match crate::sync::Remote::open(){Ok(remote)=>Self::Attached(remote),Err(_)=>Self::Unavailable};
        }
        Self::Local(Controller::start())
    }
    fn background_capable(&self)->bool {
        #[cfg(target_os="macos")] {matches!(self,Self::Attached(_))}
        #[cfg(not(target_os="macos"))] {false}
    }
    fn snapshot(&self)->std::result::Result<Value,String>{
        let mut view=match self{Self::Local(c)=>c.snapshot(),
        #[cfg(target_os="macos")] Self::Unavailable=>Ok(json!({"environment":"PRODUCTION","state":{"state":"HOST_UNAVAILABLE","allowed_actions":["QUIT"]},"error":"STANDING_OWNER_UNAVAILABLE"})),
        #[cfg(target_os="macos")] Self::Attached(c)=>c.call(json!({"method":"snapshot"}))}?;
        view["background_capable"]=json!(self.background_capable());
        Ok(view)
    }
    fn action_query(&self,action:&str,query:Option<Value>)->std::result::Result<(),String>{match self{
        Self::Local(c)=>c.action_query(action,query),
        #[cfg(target_os="macos")] Self::Unavailable=>Err("STANDING_OWNER_UNAVAILABLE".into()),
        #[cfg(target_os="macos")] Self::Attached(c)=>c.call(json!({"method":"action","action":action,"query":query})).map(|_|())}}
    fn respond(&self,response:Response)->std::result::Result<(),String>{match self{Self::Local(c)=>c.respond(response),
        #[cfg(target_os="macos")] Self::Unavailable=>Err("STANDING_OWNER_UNAVAILABLE".into()),
        #[cfg(target_os="macos")] Self::Attached(c)=>c.call(json!({"method":"review","response":response})).map(|_|())}}
    pub fn close(&self)->bool{
        match self{Self::Local(c)=>c.close(),
        #[cfg(target_os="macos")] Self::Unavailable=>true,
        #[cfg(target_os="macos")] Self::Attached(c)=>c.call(json!({"method":"detach"})).is_ok()}}
    pub fn close_label(&self)->&'static str{match self{Self::Local(_)=>"CLOSED_UNLOCKED",
        #[cfg(target_os="macos")] Self::Unavailable=>"NO_STORE_OPENED",
        #[cfg(target_os="macos")] Self::Attached(_)=>"WINDOW_DETACHED"}}
}
#[tauri::command]
pub fn connect_state(
    window: tauri::WebviewWindow,
    c: tauri::State<'_, Host>,
) -> std::result::Result<Value, String> {
    if window.label() != "main" {
        return Err("WINDOW_DENIED".into());
    }
    c.snapshot()
}
#[tauri::command]
pub fn connect_action(
    window: tauri::WebviewWindow,
    c: tauri::State<'_, Host>,
    action: String,
    query: Option<Value>,
) -> std::result::Result<(), String> {
    if window.label() != "main" {
        return Err("WINDOW_DENIED".into());
    }
    c.action_query(&action, query)
}
#[tauri::command]
pub fn connect_review(
    window: tauri::WebviewWindow,
    c: tauri::State<'_, Host>,
    response: Response,
) -> std::result::Result<(), String> {
    if window.label() != "main" {
        return Err("WINDOW_DENIED".into());
    }
    c.respond(response)
}
pub(crate) const PREVIEW_CSV_SHA256: &str = "c78ea8356e922be0285fe17367a7ca20d486addc21bac36d20f095c8f6b07d8e";

fn bundled_sample_csv_enabled() -> bool {
    cfg!(all(feature = "owner-acceptance", feature = "engineering"))
        && option_env!("PTDS_CATALOG_SAMPLE") == Some("1")
}

#[tauri::command]
pub async fn catalog_choose(window:tauri::WebviewWindow,c:tauri::State<'_,Host>)->std::result::Result<Value,String>{
    if window.label()!="main" {return Err("WINDOW_DENIED".into());}
    #[cfg(feature="engineering")]
    {
        if option_env!("PTDS_CATALOG_SAMPLE")!=Some("1"){return Err("ACTION_NOT_AVAILABLE".into());}
        #[cfg(feature = "owner-acceptance")]
        let paths = vec![crate::joint::sample_csv()?];
        #[cfg(not(feature = "owner-acceptance"))]
        let paths=catalog_files::pick(&window,false).await.map_err(|e|e.code.to_owned())?;
        if paths.is_empty(){return Ok(json!([]));}
        return match c.inner(){Host::Local(h)=>h.register_native_files(&paths),
            #[cfg(target_os="macos")] Host::Attached(r)=>r.call(json!({"method":"native_selection","paths":paths})),
            #[cfg(target_os="macos")] Host::Unavailable=>Err("HOST_UNAVAILABLE".into())};
    }
    #[cfg(not(feature="engineering"))]
    {let _=c;Err("ACTION_NOT_AVAILABLE".into())}
}
// Re-enable new file selection when this preview's save and reopen path is verified.
const PREVIEW_REPORT_IMPORT_ENABLED: bool = false;

#[tauri::command]
pub async fn report_choose(window:tauri::WebviewWindow,c:tauri::State<'_,Host>)->std::result::Result<Value,String>{
    if window.label()!="main"{return Err("WINDOW_DENIED".into());}
    if !PREVIEW_REPORT_IMPORT_ENABLED {
        return Err("REPORT_IMPORT_PAUSED".into());
    }
    #[cfg(all(feature="owner-acceptance",feature="engineering"))]
    let paths=vec![crate::joint::sample_report()?];
    #[cfg(not(all(feature="owner-acceptance",feature="engineering")))]
    let paths=catalog_files::pick(&window,true).await.map_err(|e|e.code.to_owned())?;
    if paths.is_empty(){return Ok(json!([]));}
    match c.inner(){Host::Local(h)=>h.register_report(&paths),
        #[cfg(target_os="macos")] Host::Attached(r)=>r.call(json!({"method":"native_report_selection","paths":paths})),
        #[cfg(target_os="macos")] Host::Unavailable=>Err("HOST_UNAVAILABLE".into())}
}
#[tauri::command]
pub fn catalog_quit(app:tauri::AppHandle,h:tauri::State<'_,Host>,keep_sync:bool)->std::result::Result<(),String>{
    if keep_sync && (!h.background_capable() || {let snapshot=h.snapshot()?;snapshot["state"]["standing"]["enabled"]!=true && snapshot["state"]["whoop_standing"]["enabled"]!=true && snapshot["state"]["garmin_background"]!=true}){
        return Err("SYNC_NOT_ENABLED".into());
    }
    let ok=match h.inner(){
        #[cfg(target_os="macos")]
        Host::Attached(r) if !keep_sync=>r.call(json!({"method":"quit_all"})).is_ok(),
        _=>h.close(),
    };
    if !ok{return Err("STORE_CLOSE_UNKNOWN".into());}
    app.exit(0);Ok(())
}
#[tauri::command]
pub fn normal_exit(app: tauri::AppHandle, c: tauri::State<'_, Host>) {
    let ok = c.close();
    println!(
        "CONNECT_EXIT {}",
        if ok { c.close_label() } else { "FAILED" }
    );
    app.exit(if ok { 0 } else { 2 })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn isolated_controller() -> (Controller, std::sync::mpsc::Receiver<HostAction>) {
        let (tx, rx) = sync_channel(8);
        (Controller { chosen: Default::default(), file_selection: Default::default(), tx, view: Arc::new(Mutex::new(View::default())),
            foreground_epoch: Arc::new(AtomicU64::new(0)),
            cancel: Arc::new(AtomicBool::new(false)), closing: Arc::new(AtomicBool::new(false)),
            join: Mutex::new(None), close_result: std::sync::OnceLock::new() }, rx)
    }
    #[test]
    fn simultaneous_close_waiters_share_the_worker_terminal_result() {
        for terminal in [Some(true), Some(false), None] {
            let (mut host, rx) = isolated_controller();
            *host.join.get_mut().unwrap() = Some(std::thread::spawn(move || {
                assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(4)).unwrap().name, "QUIT");
                terminal.expect("synthetic worker interruption")
            }));
            let gate = std::sync::Barrier::new(3);
            std::thread::scope(|scope| {
                let left = scope.spawn(|| {gate.wait();host.close()});
                let right = scope.spawn(|| {gate.wait();host.close()});
                gate.wait();
                assert_eq!(left.join().unwrap(), terminal.unwrap_or(false));
                assert_eq!(right.join().unwrap(), terminal.unwrap_or(false));
            });
        }
    }
    #[test]
    fn health9_ipc_binds_one_connection_or_original_request() {
        let id="a".repeat(32);
        for (action, field, other) in [("HEALTH7_ERASE","connection","request"),("HEALTH7_RESUME_ERASURE","request","connection")] {
            let (c,rx)=isolated_controller();
            for bad in [None,Some(json!({other:&id})),Some(json!({field:"x"})),Some(json!({field:&id,"confirmed":true}))] {
                assert_eq!(c.action_query(action,bad).unwrap_err(),"INVALID_QUERY");
                assert!(rx.try_recv().is_err());
            }
            c.action_query(action,Some(json!({field:&id}))).unwrap();
            let q=rx.try_recv().unwrap();
            assert_eq!(q.name,action);
            assert_eq!(q.query,Some(json!({field:&id})));
        }
        let (c,_)=isolated_controller();
        assert_eq!(c.action_query("HEALTH7_SAVE",Some(json!({"connection":id}))).unwrap_err(),"INVALID_QUERY");
    }
    #[test]
    fn query_transport_snapshot_polling_and_busy_rejection() {
        let (c, rx) = isolated_controller();
        let filters = json!({"metric":"ACTIVITY.STEPS","source":"source","date":"2026-11-12"});
        c.action_query("HISTORY", Some(filters.clone())).unwrap();
        let received = rx.recv().unwrap();
        assert_eq!(received.name, "HISTORY"); assert_eq!(received.query, Some(filters));
        assert_eq!(c.action("OBSERVATIONS").unwrap_err(), "HOST_BUSY");
        c.view.lock().unwrap().busy = false;
        c.view.lock().unwrap().state = json!({"data":{"offset":"200","end":true},"observations":{"ACTIVITY.STEPS":{"total":"1"}}});
        let snapshot = c.snapshot().unwrap();
        for _ in 0..20 { assert_eq!(c.snapshot().unwrap(), snapshot); }
        assert!(rx.try_recv().is_err(), "state polls must not enqueue business reads");
        c.action_query("OBSERVATIONS_NEXT", Some(json!({"metric":"SLEEP.PERIOD_DURATION"}))).unwrap();
        assert_eq!(rx.recv().unwrap().query.unwrap()["metric"], "SLEEP.PERIOD_DURATION");
        assert_eq!(c.action_query("SAVE", Some(json!({"confirmed":true}))).unwrap_err(), "INVALID_QUERY");
    }
    #[test]
    fn snapshots_retain_queries_but_explicit_failed_read_invalidates_results() {
        let previous = json!({"data":{"offset":"200","end":true,"filters":{"date":"2026-11-12"}},"observations":{"ACTIVITY.STEPS":{"total":"1"}},"read_errors":{}});
        let mut next = json!({"state":"CHECKED_NOT_SAVED"}); retain_local(&mut next, &previous);
        assert_eq!(next["data"], previous["data"]); assert_eq!(next["observations"], previous["observations"]);
        let mut failed = json!({"state":"REOPENED_NO_SAVE_PERMISSION","observations":null,"read_errors":{"observations":"AUDIT_UNAVAILABLE"}});
        retain_local(&mut failed, &previous);
        assert!(failed["observations"].is_null()); assert_eq!(failed["read_errors"]["observations"], "AUDIT_UNAVAILABLE");
        assert_eq!(failed["data"], previous["data"]);
    }
    #[test]
    fn expired_confirmation_is_consumed_without_reviving_a_replacement() {
        let (c, _) = isolated_controller();
        let response = Response { challenge:"old".into(), request:"r1".into(), operation:"GRANT_START".into(), decision:"approve".into(), value:None };
        let (tx, rx) = sync_channel(1); drop(rx);
        c.view.lock().unwrap().pending = Some(crate::review::Pending { response: response.clone(), sender:tx });
        assert_eq!(c.respond(response.clone()).unwrap_err(), "REVIEW_EXPIRED");
        assert_eq!(c.respond(response.clone()).unwrap_err(), "REVIEW_ABSENT");
        let (tx, rx) = sync_channel(1); let mut replacement=response.clone(); replacement.challenge="new".into(); replacement.request="r2".into();
        c.view.lock().unwrap().pending=Some(crate::review::Pending { response:replacement.clone(),sender:tx });
        assert_eq!(c.respond(response).unwrap_err(), "BINDING_MISMATCH"); assert!(rx.try_recv().is_err());
        c.respond(replacement).unwrap(); assert_eq!(rx.recv().unwrap().request,"r2");
    }
    #[test]
    fn review_challenge_binding_and_single_consumption() {
        let (tx, _rx) = sync_channel(8);
        let view = Arc::new(Mutex::new(View::default()));
        let c = Controller {
            chosen: Default::default(), file_selection: Default::default(),
            tx,
            view: view.clone(),
            foreground_epoch: Arc::new(AtomicU64::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
            closing: Arc::new(AtomicBool::new(false)),
            close_result: Default::default(),
            join: Mutex::new(None),
        };
        let (sender, receiver) = sync_channel(1);
        let r = Response {
            challenge: "challenge".into(),
            request: "request".into(),
            operation: "GRANT_START".into(),
            decision: "approve".into(),
            value: None,
        };
        view.lock().unwrap().pending = Some(crate::review::Pending {
            response: r.clone(),
            sender,
        });
        let mut bad = r.clone();
        bad.request = "other".into();
        assert_eq!(c.respond(bad).unwrap_err(), "BINDING_MISMATCH");
        assert!(receiver.try_recv().is_err());
        let mut bad = r.clone();
        bad.challenge = "other".into();
        assert_eq!(c.respond(bad).unwrap_err(), "BINDING_MISMATCH");
        c.respond(r.clone()).unwrap();
        assert_eq!(receiver.recv().unwrap().request, "request");
        assert_eq!(c.respond(r).unwrap_err(), "REVIEW_ABSENT");
        assert!(serde_json::from_value::<Response>(json!({"confirmed":true,"challenge":"challenge","request":"request","operation":"GRANT_START","decision":"approve"})).is_err());
        assert_eq!(
            c.action("RUN_ARBITRARY_COMMAND").unwrap_err(),
            "ACTION_NOT_AVAILABLE"
        );
    }
    #[test]
    fn idle_cancel_is_an_owned_command_and_busy_cancel_is_priority() {
        let (tx, rx) = sync_channel(8);
        let view = Arc::new(Mutex::new(View::default()));
        let c = Controller {
            chosen: Default::default(), file_selection: Default::default(),
            tx,
            view: view.clone(),
            foreground_epoch: Arc::new(AtomicU64::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
            closing: Arc::new(AtomicBool::new(false)),
            close_result: Default::default(),
            join: Mutex::new(None),
        };
        c.action("CANCEL").unwrap();
        assert_eq!(rx.recv().unwrap().name, "CANCEL");
        assert!(c.cancel.load(Ordering::SeqCst));
        view.lock().unwrap().busy = true;
        c.action("CANCEL").unwrap();
        assert!(rx.try_recv().is_err());
        assert_eq!(c.action("SAVE").unwrap_err(), "HOST_BUSY");
    }
}

/// A user click opens this one system pane; no peripheral is accessed here.
#[tauri::command]
pub fn open_bluetooth_settings()->std::result::Result<(),String> {
    #[cfg(target_os="macos")]
    if std::process::Command::new("/usr/bin/open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Bluetooth")
        .status().is_ok_and(|status|status.success()) {return Ok(());}
    Err("SETTINGS_UNAVAILABLE".into())
}

#[cfg(feature="engineering")]
fn synth_companion_action(action:&str)->bool{
    matches!(action,"CONNECT_WHOOP"|"REFRESH_WHOOP"|"DISCONNECT_WHOOP"|"QUERY_WHOOP"|"WHOOP_SAVES"|"WHOOP_RECEIPT"|"WHOOP_STANDING_START"|"WHOOP_STANDING_STOP"|"WHOOP_STANDING_QUERY")
}
