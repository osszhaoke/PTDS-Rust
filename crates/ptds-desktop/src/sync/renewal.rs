//! The remote exchange and acknowledgement run off the Store owner. The owner
//! publishes the bound token result before the broker may discard its delivery.
use super::*;
use ptds_app::{connect_contract::RuntimeAdmission, ports::Clock};
use ptds_cli::connect_auth_transport::AuthClient;
use ptds_cli::connect_service::{Authenticator,RefreshReceipt,StandingRefresh,TokenResponse};
use ptds_sqlite::HostStorageScope;
use std::sync::mpsc::{self,Receiver,SyncSender,TryRecvError};

use std::sync::atomic::AtomicU8;

const WAITING: u8 = 0;
const STOPPED: u8 = 1;
const COMMITTING: u8 = 2;

/// Only the matching stop or disconnect can cancel this particular decision.
#[derive(Debug)]
pub(crate) struct ResumeGate {
    companion: bool,
    state: AtomicU8,
}
impl ResumeGate {
    pub(crate) fn new(companion: bool) -> Arc<Self> {
        Arc::new(Self { companion, state: AtomicU8::new(WAITING) })
    }
    pub(crate) fn applies(&self, action: &str) -> bool {
        match action {
            "DISCONNECT_WHOOP" => true,
            "DISCONNECT" | "STANDING_STOP" => !self.companion,
            "WHOOP_STANDING_STOP" => self.companion,
            _ => false,
        }
    }
    pub(crate) fn stop(&self) {
        let _ = self.state.compare_exchange(WAITING, STOPPED, Ordering::AcqRel, Ordering::Acquire);
    }
    pub(crate) fn stopped(&self) -> bool { self.state.load(Ordering::Acquire) == STOPPED }

    // The Store calls this after the provisional writes, inside its transaction.
    fn claim(&self) -> Result<()> {
        self.state.compare_exchange(WAITING, COMMITTING, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ()).map_err(|_| Error::new("CANCELLED"))
    }
}

pub(crate) struct ConfirmedResume {
    action: ptds_app::access::Action,
    generation: u64,
    gate: Arc<ResumeGate>,
}
impl ConfirmedResume {
    pub(crate) fn remember(action: ptds_app::access::Action, generation: u64, companion: bool,
        view: &Mutex<crate::review::View>) -> Self {
        let gate = ResumeGate::new(companion);
        view.lock().unwrap().resume = Some(gate.clone());
        Self { action, generation, gate }
    }

    pub(crate) fn forget(&self, view: &mut crate::review::View) {
        if view.resume.as_ref().is_some_and(|pending| Arc::ptr_eq(pending, &self.gate)) {
            view.resume = None;
        }
    }

    pub(crate) fn finish(mut self, renewed: Result<bool>, refresh: &str, poller: &mut Poller,
        service: &mut ConnectService, view: &Mutex<crate::review::View>, key: &str, clock: &NativeClock) {
        let original = self.action.request().to_owned();
        let result = renewed.and_then(|_| {
            if self.generation != poller.control_generation || self.action.payload()["token_request"] != refresh {
                return Err(Error::new("STANDING_BINDING"));
            }
            service.flow.store.standing_apply_checked(&service.flow.session, &mut self.action, clock,
                || self.gate.claim())
        });
        // A readback error after COMMIT must be resolved by the same original
        // control. Never re-submit a human decision to recover its reply.
        let result = match result {
            Err(e) if self.gate.state.load(Ordering::Acquire) == COMMITTING =>
                service.flow.store.standing_state_for(&service.flow.session, "WHOOP", &clock.utc())
                    .and_then(|s| if s["control_request"]==original { Ok(s) } else { Err(e) }),
            other => other,
        };
        let mut ui = view.lock().unwrap();
        self.forget(&mut ui);
        ui.state[key]["resume_pending"] = json!(false);
        match result {
            Ok(status) if status["control_request"] == original && status["enabled"] == true => {
                poller.set(true);
                ui.state[key] = status;
            }
            Ok(_) => ui.error = Some("STANDING_BINDING".into()),
            Err(e) if e.code != "CANCELLED" => ui.error = Some(e.code.into()),
            Err(_) => {}
        }
    }
}

enum Notice {
    Delivery(RefreshReceipt,Result<TokenResponse>),
    Acknowledged(Result<()>),
}
pub struct Renewal {
    pub request:String,
    pub generation:u64,
    pub restart:Option<ConfirmedResume>,
    cancel:Arc<AtomicBool>,
    received:Receiver<Notice>,
    acknowledge:Option<SyncSender<()>>,
    worker:Option<JoinHandle<()>>,
}
impl Renewal {
    pub fn start(pending:StandingRefresh,scope:HostStorageScope,admission:RuntimeAdmission,generation:u64,local:Option<ptds_sqlite::LocalWhoopClient>,browser:fn(&RuntimeAdmission)->Box<dyn ptds_cli::connect_auth_transport::Browser>)->Self {
        let request=pending.request().to_owned();
        let original=request.clone();
        let cancel=Arc::new(AtomicBool::new(false));
        let signal=cancel.clone();
        let (sender,received)=mpsc::sync_channel(1);
        let (acknowledge,approval)=mpsc::sync_channel(1);
        let worker=thread::spawn(move||{
            let cancelled=||signal.load(Ordering::SeqCst);
            let mut broker:Result<Box<dyn Authenticator>>=crate::platform::auth_vault(&scope,signal.clone()).and_then(|mut vault| {
                if let Some(settings)=local {
                    let opener=ptds_cli::oura_browser::WhoopLocalBrowser(admission.clone(),settings.clone());
                    let auth=ptds_cli::connect_local::LocalOAuth::local_whoop(admission.clone(),settings,&mut *vault,false,Box::new(opener),&cancelled,
                        || Err(Error::new("CREDENTIAL_MISSING")))?;
                    Ok(Box::new(auth) as Box<dyn Authenticator>)
                }else{
                    Ok(Box::new(AuthClient::new(admission.clone(),vault,browser(&admission))?.select_provider("WHOOP")?) as Box<dyn Authenticator>)
                }
            });
            let (receipt,result)=pending.exchange(broker.as_mut().map(|a|a.as_mut() as &mut dyn Authenticator).map_err(|e|e.clone()),&cancelled);
            if sender.send(Notice::Delivery(receipt,result)).is_err() || approval.recv().is_err() || cancelled(){return;}
            let result=broker.and_then(|mut auth|auth.acknowledge(&original,&cancelled));
            let _=sender.send(Notice::Acknowledged(result));
        });
        Self{request,generation,restart:None,cancel,received,acknowledge:Some(acknowledge),worker:Some(worker)}
    }
    /// True only after the owner installed the token and the original was acknowledged.
    pub fn poll(&mut self,s:&mut ConnectService,vault:&mut dyn Vault,clock:&NativeClock)->Result<bool>{
        match self.received.try_recv(){
            Err(TryRecvError::Empty)=>Ok(false),
            Err(TryRecvError::Disconnected)=>Err(Error::new("AUTH_DELIVERY_UNKNOWN")),
            Ok(Notice::Delivery(receipt,token))=>{
                s.finish_standing_refresh(receipt,token,vault,clock)?;
                self.acknowledge.take().ok_or(Error::new("AUTH_DELIVERY_UNKNOWN"))?.send(())
                    .map_err(|_|Error::new("AUTH_DELIVERY_UNKNOWN"))?;
                Ok(false)
            }
            Ok(Notice::Acknowledged(result))=>{result?;s.acknowledge_standing_refresh(&self.request)?;Ok(true)}
        }
    }
}
impl Drop for Renewal {
    fn drop(&mut self){
        self.cancel.store(true,Ordering::SeqCst);
        self.acknowledge.take();
        if let Some(worker)=self.worker.take(){let _=worker.join();}
    }
}
