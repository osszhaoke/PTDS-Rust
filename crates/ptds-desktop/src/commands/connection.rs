//! Route each window action to the selected provider and admitted OAuth client.
use super::*;

/// At most one explicitly confirmed WHOOP foreground fetch can be in flight.
/// Only the Store owner may complete its check or publish its save.
pub(super) struct SleepFlight {
    pending: ptds_cli::connect_service::SleepBatch,
    cancel: Arc<AtomicBool>,
    epoch: Arc<AtomicU64>,
    pub started_epoch: u64,
    worker: std::thread::JoinHandle<Result<ptds_app::provider_api::CompleteWindow>>,
    pub save: bool,
    pub superseded_by_pause: bool,
}
impl SleepFlight {
    pub fn start(s: &mut ConnectService, save: bool, dates: (&str, &str), vault: &dyn Vault,
        review: &mut Bridge, ids: &NativeIds, clock: &NativeClock,
        epoch: Arc<AtomicU64>, started_epoch: u64) -> Result<Self> {
        let interrupted = review.cancel.clone();
        let (pending,mut source) = s.begin_sleep_batch(save, dates.0, dates.1, vault, review, ids, clock,
            &|| interrupted.load(Ordering::SeqCst) || epoch.load(Ordering::SeqCst) != started_epoch)?;
        let plan=pending.plan().clone();
        let cancel=Arc::new(AtomicBool::new(false));
        let flag=cancel.clone();
        let fetch_epoch=epoch.clone();
        let worker=std::thread::spawn(move ||ptds_app::provider_api::FetchService::default()
            .fetch(plan,&mut source,&||flag.load(Ordering::SeqCst) || fetch_epoch.load(Ordering::SeqCst)!=started_epoch));
        Ok(Self{pending,cancel,epoch,started_epoch,worker,save,superseded_by_pause:false})
    }
    pub fn cancel(&self) {self.cancel.store(true,Ordering::SeqCst);}
    pub fn ready(&self)->bool {self.worker.is_finished()}
    pub fn finish(self, s:&mut ConnectService, ids:&NativeIds, clock:&NativeClock)->Result<Value>{
        let result=self.worker.join().unwrap_or_else(|_|Err(Error::new("WORKER_EXIT")));
        s.finish_sleep_batch(self.pending,result,ids,clock,&||self.cancel.load(Ordering::SeqCst)
            || self.epoch.load(Ordering::SeqCst)!=self.started_epoch)
    }
}

/// A source-scoped, non-secret progress snapshot. The durable save identity comes from the Store.
pub(super) fn activity(action: &str) -> Option<(&'static str, &'static str)> {
    match action {
        "CONNECT_OURA" | "AUTHORIZE" => Some(("OURA", "AUTHORIZING")),
        "CONNECT_WHOOP" | "AUTHORIZE_WHOOP" => Some(("WHOOP", "AUTHORIZING")),
        "WHOOP_SLEEP_CHECK" | "WHOOP_SLEEP_SAVE" => Some(("WHOOP", "SYNCING")),
        _ => None,
    }
}

pub(super) fn finish_activity(state: &mut Value, provider: &str, code: &str, at: String) {
    state["connector_activity"][provider] = json!({"phase":"FINISHED","code":code,"at":at});
}

pub(super) fn dual_action_allowed(action:&str)->bool {
    matches!(action,"CREATE"|"WHOOP_SLEEP_CHECK"|"WHOOP_SLEEP_SAVE"|"WHOOP_SAVES"|"WHOOP_RECEIPT"|"WHOOP_SLEEP_PAUSE"|"WHOOP_SLEEP_RESUME") ||
        direct_action(action).is_some_and(|(op,_)|matches!(op,"CONNECT"|"QUERY"|"DISCONNECT"|"REFRESH"))
}

pub(super) fn direct_action(action: &str) -> Option<(&str, &str)> {
    let (operation, provider) = action.split_once('_')?;
    (matches!(provider, "OURA" | "WHOOP") && matches!(operation, "CONNECT" | "QUERY" | "REFRESH" | "DISCONNECT" | "CREDENTIAL" | "END"))
        .then_some((operation, provider))
}

pub(super) fn broker_browser(admission:&ptds_app::connect_contract::RuntimeAdmission)->Box<dyn ptds_cli::connect_auth_transport::Browser>{
    #[cfg(feature="engineering")]
    if option_env!("PTDS_WHOOP5_DEMO")==Some("1") && !admission.is_production(){
        return Box::new(ptds_cli::connect_auth_transport::SyntheticBrowser{admission:admission.clone()});
    }
    Box::new(ConnectBrowser{admission:admission.clone()})
}
pub(super) fn local_client(admission: &ptds_app::connect_contract::RuntimeAdmission, provider: &str,
    enroll: bool, vault: &mut dyn Vault, clock: &NativeClock, cancel: &dyn Fn() -> bool) -> Result<LocalOAuth> {
    let browser = || -> Box<dyn ptds_cli::connect_auth_transport::Browser> {
        #[cfg(feature="engineering")]
        if provider=="OURA" && !admission.is_production() && option_env!("PTDS_ISOLATED_WHOOP_CALLBACK")==Some("19581"){
            return Box::new(super::whoop_local::RehearsalBrowser{origin:admission.release().vendor_origin.clone(),provider:"OURA",child:None});
        }
        Box::new(ConnectBrowser { admission: admission.clone() })
    };
    let secret=LocalOAuth::application_secret(admission,provider,enroll,vault,clock,cancel,
        ||crate::secure_input::application_secret(provider,cancel))?;
    LocalOAuth::new(admission.clone(), provider, secret, browser())
}
