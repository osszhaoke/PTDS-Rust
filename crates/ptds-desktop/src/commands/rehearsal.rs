//! Local-only controller for the explicit offline exercise. It owns exactly one
//! pre-provisioned space. No connect/setup, device worker, timer or standby loop.
use super::*;
use crate::platform::rehearsal::Launch;
use std::sync::mpsc::Receiver;

pub(super) fn allowed(op:&str) -> bool {
    sleep_sample::known(op) || matches!(op, "CANCEL" | "CATALOG_ANALYSIS" |
        "CATALOG_DETAIL" | "CATALOG_SOURCE_FIELDS" | "CATALOG_POINT" | "CATALOG_CHUNK")
}

// Do not publish the generic connector's provider actions, tokens or preferences.
fn display(s:&ConnectService, mut value:Value) -> Result<Value> {
    let mut state=json!({"state":"REOPENED_NO_SAVE_PERMISSION", "synthetic":true,
        "allowed_actions":["QUIT"],"view_context":s.flow.session.context()?.session});
    for key in ["catalog_revision","analysis_cards","asset","source_fields","original_chunk","sample_request"] {
        if let Some(item)=value.get_mut(key){ state[key]=item.take(); }
    }
    Ok(state)
}

pub(super) fn run(launch:Launch, rx:Receiver<HostAction>, bridge:&mut Bridge, clock:&NativeClock,
                  epoch:&AtomicU64, closing:&AtomicBool) -> bool {
    let view=bridge.view.clone();
    let cancel=bridge.cancel.clone();
    let (mut service,admission,slots)=match launch.open(clock) {
        Ok(value)=>value,
        Err(err)=>{
            eprintln!("OFFLINE_OPEN_REFUSED {}",err.code);
            let mut v=view.lock().unwrap();
            v.busy=false;
            v.error=Some(err.code.into());
            v.state=json!({"state":"OFFLINE_UNAVAILABLE","allowed_actions":["QUIT"]});
            return false;
        }
    };
    let mut sample=sleep_sample::Demo::default();
    let mut initial=match service.flow.store.revision_for_confirmation() {
        Ok(revision)=>json!({"catalog_revision":revision}),
        Err(_)=>{ let _=service.close();return false; }
    };
    {
        let mut v=view.lock().unwrap();
        v.state=display(&service,initial.take()).unwrap_or(Value::Null);
        v.environment=Some("SYNTHETIC_TEST".into());
        v.busy=false;
    }
    eprintln!("OFFLINE_HOST local foreground_only");
    while let Ok(message)=rx.recv() {
        let op=message.name.as_str();
        if closing.load(Ordering::SeqCst) || op=="QUIT" { break; }
        cancel.store(false,Ordering::SeqCst);
        let cancelled=||cancel.load(Ordering::SeqCst) || closing.load(Ordering::SeqCst)
            || message.epoch != epoch.load(Ordering::SeqCst);
        let result=(|| {
            if !allowed(op) { return Err(Error::new("ACTION_NOT_AVAILABLE")); }
            if op=="CANCEL" { sample.reset();return Ok(json!({})); }
            if cancelled(){ return Err(Error::new("CANCELLED")); }
            let q=message.query.as_ref().ok_or(Error::new("INVALID_QUERY"))?;
            if sleep_sample::known(op) {
                return sample.act(op,q,&mut service,&admission,&slots,bridge,clock,message.epoch,&cancelled);
            }
            // These catalog reads cannot enter a delivery/review loop. Use
            // empty, short-lived arguments, never poll or start a receiver.
            let mut idle=soma_bridge::DeliveryLoop {
                receiver:&mut soma_bridge::Receiver::default(),epoch,closing,view:&view,
                analysis:&mut analysis::AnalysisQueue::default()
            };
            let mut state=catalog::execute(&mut service,op,q,bridge,clock,&cancelled,None,&mut idle)?;
            if cancelled() { return Err(Error::new("CANCELLED")); }
            if op=="CATALOG_ANALYSIS" {
                sample.publish(&mut state,&service,message.epoch,&admission,clock)?;
            }
            Ok(state)
        })().and_then(|x|display(&service,x));
        let mut v=view.lock().unwrap();
        v.busy=false;
        v.error=None;
        match result {
            Ok(state)=>{
                eprintln!("OFFLINE_RESULT {op} {}",state["catalog_revision"]);
                v.state=state;
            }
            Err(err)=>{
                eprintln!("OFFLINE_REFUSED {op} {}",err.code);
                sample.reset();
                v.error=Some(err.code.into());
                v.state=display(&service,json!({})).unwrap_or(Value::Null);
            }
        }
    }
    service.close().is_ok()
}
