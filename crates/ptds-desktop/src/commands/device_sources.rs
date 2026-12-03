//! Engineering-only local ingress for push and paired-device exercises. Production
//! never compiles this module. The Store rechecks the exact grant on every delivery.
use super::*;
use ptds_app::ports::Review;
use ptds_app::device_delivery::{self as device,DeliveryTicket};
use std::path::{Path,PathBuf};
use std::io::{Read,Write};

pub fn known(op:&str)->bool {
    matches!(op,"DEVICE_PAIR"|"DEVICE_STATE"|"DEVICE_CONNECT"|"DEVICE_PAUSE"|"DEVICE_RESUME"|"DEVICE_DISCONNECT"|"DEVICE_SAMPLE"|"DEVICE_SYNC"|"SOMA_VALID"|"SOMA_INVALID"|"SOMA_CANCEL")
}
fn invalid()->Error { Error::new("DEVICE_INPUT_INVALID") }
fn io()->Error {Error::new("DEVICE_INBOX_UNAVAILABLE")}
fn read_file(dir:&Path,p:&Path,limit:u64)->Result<Vec<u8>> {
    if p.parent()!=Some(dir) {return Err(invalid());}
    let metadata=p.symlink_metadata().map_err(|_|io())?;
    if !metadata.is_file()||metadata.len()>limit||p.canonicalize().map_err(|_|io())?!=p {return Err(invalid());}
    let mut bytes=Vec::new();
    std::fs::File::open(p).map_err(|_|io())?.take(limit+1).read_to_end(&mut bytes).map_err(|_|io())?;
    if bytes.len() as u64>limit{return Err(invalid());}
    Ok(bytes)
}
fn verified_dir(scope:&ptds_sqlite::HostStorageScope,parent:&Path,name:&str)->Result<PathBuf>{
    let path=parent.join(name);
    scope.directory(&path,true)?;
    if !path.exists(){std::fs::create_dir(&path).map_err(|_|io())?;}
    scope.directory(&path,false)?;
    Ok(path)
}
fn write_registered(dir:&Path,target:&str,bytes:&[u8],ids:&NativeIds)->Result<()>{
    let tmp=dir.join(format!(".{}-pending",ids.next()?));
    let mut f=std::fs::OpenOptions::new().create_new(true).write(true).open(&tmp).map_err(|_|io())?;
    f.write_all(bytes).and_then(|_|f.sync_all()).map_err(|_|io())?;
    std::fs::rename(tmp,dir.join(target)).map_err(|_|io())?;
    Ok(())
}
fn queue(dir:&Path)->Result<Vec<PathBuf>>{
    let mut entries=Vec::new();
    for e in std::fs::read_dir(dir).map_err(|_|io())? {
        let p=e.map_err(|_|io())?.path();
        if p.extension().is_some_and(|ext|ext=="json") {
            if !p.file_stem().and_then(|s|s.to_str()).is_some_and(|s|ptds_app::grants::id(s).is_ok()){return Err(invalid());}
            entries.push(p);if entries.len()>64{return Err(Error::new("DEVICE_QUEUE_FULL"));}
        }
    }
    entries.sort();
    Ok(entries)
}
fn drain(s:&mut ConnectService,path:&Path,unit:&str,clock:&NativeClock,cancel:&dyn Fn()->bool)->Result<&'static str>{
    let generation=crate::regions::generation(s.flow.store.scope(),s.flow.session.context()?)?;
    let entries=queue(path)?;
    let mut result="WAITING";
    for p in entries.iter().take(8) {
        let bytes=read_file(path,p,65536)?;
        let notice:Value=serde_json::from_slice(&bytes).map_err(|_|invalid())?;
        let ticket:DeliveryTicket=serde_json::from_value(notice["ticket"].clone()).map_err(|_|invalid())?;
        if notice["format"]!="PTDS-FICTIONAL-GARMIN-DELIVERY/2" || notice["unit"]!=unit || notice.as_object().is_none_or(|v|v.len()!=5){return Err(invalid());}
        if notice["region_generation"].as_str()!=Some(&generation){
            std::fs::remove_file(p).map_err(|_|io())?;
            if result=="WAITING"{result="LATE_REJECTED";}
            continue;
        }
        let st=&mut s.flow.store;let session=&s.flow.session;
        let current=match st.ticket_for_offline_push(session,unit,&ticket,clock) {
            Ok(current)=>current,
            Err(err) if err.code=="GRANT_BINDING_MISMATCH"=>{
                std::fs::remove_file(p).map_err(|_|io())?;
                if result=="WAITING" {result="LATE_REJECTED";}
                continue;
            }
            Err(err)=>return Err(err),
        };
        if let Some(raw)=device::garmin_daily(unit,&serde_json::to_vec(&notice["summary"]).map_err(|_|invalid())?)? {
            check_capability(st,session,"GARMIN",clock)?;
            let receipt=st.save_device_delivery(session,&current,raw,&NativeIds,clock,cancel)?;
            match receipt["state"].as_str() {
                Some("COMMITTED") => result="COMMITTED",
                Some("PENDING_REVIEW") if result!="COMMITTED" => result="PENDING_REVIEW",
                Some("PENDING_REVIEW") => {},
                _ => return Err(Error::new("UNKNOWN")),
            }
        } else if result!="COMMITTED" {result="MISSING";}
        std::fs::remove_file(p).map_err(|_|io())?;
    }
    Ok(result)
}

fn capability_request(store:&ptds_sqlite::Store, session:&ptds_app::commands::Session, brand:&str)->Result<(PathBuf,Value)> {
    let scope=store.scope();
    if scope.is_production() || crate::imports::root()!=Some(scope.root()) {return Err(Error::new("SOURCE_NOT_ADMITTED"));}
    let dir=verified_dir(scope,scope.root(),"fixtures")?;
    let target=scope.root().to_str().ok_or_else(invalid)?;
    let mut request=ptds_app::connect_contract::rehearsal_access::request(brand,target,session.context()?)?;
    if brand=="GARMIN" {
        let choice=crate::regions::read(scope,session.context()?,brand)?.ok_or(Error::new("REGION_REQUIRED"))?;
        request["region"]=json!(choice);
    }
    Ok((dir,request))
}

fn capability_suffix(brand:&str, request:&Value)->String{
    match (request["region"]["place"].as_str(),request["region"]["service"].as_str()) {
        (Some(place), Some(service)) => format!("{brand}-{place}-{service}"),
        _ => brand.to_owned(),
    }
}
pub(super) fn check_capability(store:&ptds_sqlite::Store, session:&ptds_app::commands::Session,
    brand:&str, clock:&NativeClock)->Result<()> {
    let (dir, request)=capability_request(store,session,brand)?;
    let path=dir.join(format!("access-{}.json",capability_suffix(brand,&request)));
    if !path.try_exists().map_err(|_|io())? {return Err(Error::new("DEVICE_CAPABILITY_REQUIRED"));}
    let raw=read_file(&dir,&path,8192)?;
    let key=option_env!("PTDS_WHOOP_STANDING_FIXTURE_KEY").ok_or_else(invalid)?;
    ptds_app::connect_contract::rehearsal_access::check(&raw,&request,key,ptds_app::connect_contract::unix(clock)?)?;
    if brand=="SOMA" {
        let exe=std::env::current_exe().map_err(|_|io())?;
        let helper=exe.parent().and_then(Path::parent).ok_or_else(io)?.join("Helpers/ptds-soma-fixture");
        if !helper.is_file() { return Err(Error::new("DEVICE_BRIDGE_UNAVAILABLE")); }
    }
    Ok(())
}

pub fn execute(s:&mut ConnectService,op:&str,q:&Value,bridge:&mut Bridge,clock:&NativeClock,cancel:&dyn Fn()->bool,deliveries:&mut soma_bridge::DeliveryLoop,epoch:u64)->Result<Value>{
    let scope = s.flow.store.scope().clone();
    if option_env!("PTDS_DEVICE_EXERCISE") != Some("1") || scope.is_production() || crate::imports::root() != Some(scope.root()) {
        return Err(Error::new("SOURCE_NOT_ADMITTED"));
    }
    let brand=q["brand"].as_str().filter(|brand| matches!(*brand,"SOMA"|"GARMIN")).ok_or_else(invalid)?;
    if q.as_object().is_none_or(|o|o.len()!=2) {return Err(invalid());}
    if op=="DEVICE_STATE" {
        let (dir, request)=capability_request(&s.flow.store,&s.flow.session,brand)?;
        let file=format!("request-{}.json",capability_suffix(brand,&request));
        let bytes=serde_json::to_vec(&request).map_err(|_|invalid())?;
        if !dir.join(&file).try_exists().map_err(|_|io())? {
            write_registered(&dir,&file,&bytes,&NativeIds)?;
        } else if read_file(&dir,&dir.join(&file),8192)?!=bytes {return Err(Error::new("DEVICE_CAPABILITY_BINDING"));}
    } else if !matches!(op,"DEVICE_PAUSE"|"DEVICE_DISCONNECT"|"SOMA_CANCEL") {
        check_capability(&s.flow.store,&s.flow.session,brand,clock)?;
    }
    let unit=if brand=="GARMIN" {
        let choice=crate::regions::read(&scope,s.flow.session.context()?,brand)?.ok_or(Error::new("REGION_REQUIRED"))?;
        let unit=crate::regions::unit(&choice.service)?;
        if q["unit"]!=unit {return Err(Error::new("REGION_CHANGED"));}
        Some(unit)
    } else {None};
    let previous=bridge.provider.replace(brand.to_owned());
    let result=match unit {
        Some(unit)=>garmin(s,op,unit,bridge,clock,cancel,deliveries),
        None=>soma(s,op,q,bridge,clock,deliveries,epoch),
    };
    bridge.provider=previous;
    let mut state=result?;
    let check=check_capability(&s.flow.store,&s.flow.session,brand,clock);
    state["device_setup"]["view"]["readiness"]=json!(check.as_ref().err().map_or("READY",|e|e.code));
    Ok(state)
}

// The native review owns the existing challenge. The single Store owner remains
// free to process another device. A decision on this very unit takes precedence
// over a measurement that finished while its pause/disconnect was on screen.
fn change_device(store: &mut ptds_sqlite::Store, session: &ptds_app::commands::Session,
                 adapter: &str, unit: &str, operation: &str, bridge: &mut Bridge,
                 clock: &NativeClock, deliveries: &mut soma_bridge::DeliveryLoop) -> Result<()> {
    let change = store.device_change(session, adapter, unit, operation, clock)?;
    let held = (adapter == device::SOMA).then_some(unit);
    let approval = deliveries.during_review(store, session, clock, held,
        || change.confirm(session, bridge, &NativeIds, clock))?;
    if matches!(operation,"GRANT_START"|"GRANT_RESUME") {
        check_capability(store,session,if adapter==device::SOMA {"SOMA"} else {"GARMIN"},clock)?;
    }
    store.apply_device_change(session, approval, clock)?;
    Ok(())
}

pub(super) fn end_garmin_route(store:&mut ptds_sqlite::Store,session:&ptds_app::commands::Session,unit:&str,
    bridge:&mut Bridge,clock:&NativeClock,deliveries:&mut soma_bridge::DeliveryLoop)->Result<()>{
    let view=store.device_view(session,device::GARMIN,unit,clock)?;
    if matches!(view["state"].as_str(),Some("ACTIVE"|"PAUSED")){
        let prior=bridge.provider.replace("GARMIN".to_string());
        let result=change_device(store,session,device::GARMIN,unit,"GRANT_DISCONNECT",bridge,clock,deliveries);
        bridge.provider=prior;
        result?;
    }
    Ok(())
}
fn garmin(s:&mut ConnectService,op:&str,unit:&str,bridge:&mut Bridge,clock:&NativeClock,cancel:&dyn Fn()->bool,deliveries:&mut soma_bridge::DeliveryLoop)->Result<Value>{
    let scope=s.flow.store.scope().clone();
    let generation=crate::regions::generation(&scope,s.flow.session.context()?)?;
    let fixtures=verified_dir(&scope,scope.root(),"fixtures")?;
    let transport=verified_dir(&scope,&fixtures,"device-delivery")?;
    let receiver=verified_dir(&scope,&transport,unit)?;
    let inbox=verified_dir(&scope,&receiver,"inbox")?;
    let session=&s.flow.session;
    let st=&mut s.flow.store;
    let mut outcome=None;
    match op {
        "DEVICE_STATE"=>{},
        "DEVICE_CONNECT"|"DEVICE_RESUME"=>{
            let view=st.device_view(session,device::GARMIN,unit,clock)?;
            if op=="DEVICE_RESUME" && view["state"]=="PAUSED"{
                change_device(st, session, device::GARMIN, unit, "GRANT_RESUME", bridge, clock, deliveries)?;
            } else {
                if view["state"]=="ACTIVE" || view["state"]=="PAUSED"{return Err(Error::new("GRANT_NOT_ACTIVE"));}
                change_device(st, session, device::GARMIN, unit, "GRANT_START", bridge, clock, deliveries)?;
            }
            let ticket=st.device_ticket(session,device::GARMIN,unit,clock)?;
            write_registered(&receiver,"registration.json",&serde_json::to_vec(&json!({"ticket":ticket,"region_generation":generation})).map_err(|_|invalid())?,&NativeIds)?;
        }
        "DEVICE_PAUSE"|"DEVICE_DISCONNECT"=>{
            change_device(st, session, device::GARMIN, unit, if op=="DEVICE_PAUSE"{"GRANT_PAUSE"}else{"GRANT_DISCONNECT"}, bridge, clock, deliveries)?;
        }
        "DEVICE_SAMPLE"=>{
            let ticket=st.device_ticket(session,device::GARMIN,unit,clock)?;
            let zone=clock.oura_zone()?;
            let day=ptds_app::oura_calendar::vendor_today(&clock.utc(),&zone)?.to_string();
            if queue(&inbox)?.len()>=64{return Err(Error::new("DEVICE_QUEUE_FULL"));}
            let sample=json!({"format":"PTDS-FICTIONAL-GARMIN-DELIVERY/2","region_generation":generation,"unit":unit,"ticket":ticket,
                "summary":{"summaryId":format!("fixture-{day}"),"startTimeOffsetInSeconds":28800,"calendarDate":day,"steps":1200}});
            let id=NativeIds.next()?;
            write_registered(&inbox,&format!("{id}.json"),&serde_json::to_vec(&sample).map_err(|_|invalid())?,&NativeIds)?;
            outcome=Some("RECEIVED");
        }
        "DEVICE_SYNC"=>{outcome=Some(drain(s,&inbox,unit,clock,cancel)?);}
        _=>return Err(invalid()),
    }
    let mut view=s.flow.store.device_view(&s.flow.session,device::GARMIN,unit,clock)?;
    if let Some(status)=outcome{view["outcome"]=json!(status);view["attempt_at"]=json!(clock.utc());}
    view["queued"]=json!(queue(&inbox)?.len());
    let mut state=s.state();state["device_setup"]=json!({"brand":"GARMIN","unit":unit,"view":view});
    state["catalog_revision"]=json!(s.flow.store.revision_for_confirmation()?);
    Ok(state)
}


fn soma(s:&mut ConnectService,op:&str,q:&Value,bridge:&mut Bridge,clock:&NativeClock,deliveries:&mut soma_bridge::DeliveryLoop,epoch:u64)->Result<Value>{
    let unit=q["unit"].as_str().filter(|u|matches!(*u,"band-a"|"band-b")).ok_or_else(invalid)?;
    if q.as_object().is_none_or(|o|o.len()!=2) {return Err(invalid());}
    let (dir,context)=capability_request(&s.flow.store,&s.flow.session,"SOMA")?;
    let name=format!("paired-{unit}.json");
    let mark=serde_json::to_vec(&json!({"unit":unit,"target":context})).map_err(|_|invalid())?;
    let paired=|| ->Result<bool> {
        if !dir.join(&name).try_exists().map_err(|_|io())?{return Ok(false);}
        Ok(read_file(&dir,&dir.join(&name),8192)?==mark)
    };
    let st=&mut s.flow.store;
    let session=&s.flow.session;
    match op {
        "DEVICE_STATE"=>{},
        "DEVICE_PAIR"=>{
            bridge.confirm("SOMA_PAIR",&NativeIds.next()?,&json!({"unit":unit}).to_string())?;
            check_capability(st,session,"SOMA",clock)?;
            write_registered(&dir,&name,&mark,&NativeIds)?;
        }
        "DEVICE_CONNECT"|"DEVICE_RESUME"=>{
            let view=st.device_view(session,device::SOMA,unit,clock)?;
            if !paired()? && matches!(view["state"].as_str(),Some("UNCONNECTED"|"DISCONNECTED"|"EXPIRED")){
                return Err(Error::new("DEVICE_PAIRING_REQUIRED"));
            }
            if op=="DEVICE_RESUME" && view["state"]=="PAUSED" {
                change_device(st, session, device::SOMA, unit, "GRANT_RESUME", bridge, clock, deliveries)?;
            } else {
                if view["state"]=="ACTIVE" || view["state"]=="PAUSED" {return Err(Error::new("GRANT_NOT_ACTIVE"));}
                change_device(st, session, device::SOMA, unit, "GRANT_START", bridge, clock, deliveries)?;
            }
            deliveries.receiver.forget(unit);
        }
        "DEVICE_PAUSE"|"DEVICE_DISCONNECT"=>{
            let control=if op=="DEVICE_PAUSE" {"GRANT_PAUSE"} else {"GRANT_DISCONNECT"};
            change_device(st, session, device::SOMA, unit, control, bridge, clock, deliveries)?;
            deliveries.receiver.forget(unit);
            if op=="DEVICE_DISCONNECT" && paired()? {std::fs::remove_file(dir.join(&name)).map_err(|_|io())?;}
        }
        "SOMA_VALID"|"SOMA_INVALID"=>{
            let ticket=st.device_ticket(session,device::SOMA,unit,clock)?;
            deliveries.receiver.start(unit,ticket,if op=="SOMA_VALID" {"valid"} else {"invalid"},epoch,clock)?;
        }
        "SOMA_CANCEL"=>deliveries.receiver.cancel(unit,clock)?,
        _=>return Err(invalid()),
    }
    let mut view=st.device_view(session,device::SOMA,unit,clock)?;
    view["paired"]=json!(paired()? || matches!(view["state"].as_str(),Some("ACTIVE"|"PAUSED"|"INTERRUPTED")));
    deliveries.receiver.decorate(unit,&mut view);
    let revision=st.revision_for_confirmation()?;
    let mut state=s.state();
    state["device_setup"]=json!({"brand":"SOMA","unit":unit,"view":view});
    state["catalog_revision"]=json!(revision);
    Ok(state)
}
