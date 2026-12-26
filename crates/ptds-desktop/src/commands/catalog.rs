//! Ordinary user actions over one open space. No caller-supplied filesystem path or database handle.
use super::*;
#[path = "catalog_analysis.rs"]
mod catalog_analysis;
const READ:&[&str]=&["CATALOG_DAY_RECEIPTS","CATALOG_DEVICE_SAVES","DEVICE_REGION_GET","DEVICE_REGION_SET","CATALOG_DEVICE_TIMELINE","CATALOG_DEVICE_READINGS","CATALOG_LIST","CATALOG_SOURCE_FIELDS","CATALOG_DETAIL","CATALOG_ANALYSIS","CATALOG_POINT","CATALOG_CHUNK","CATALOG_PREVIEW_CHUNK","CATALOG_REVEAL","CATALOG_DELIVERY","CATALOG_ACK"];
pub(super) fn file_change(action: &str) -> bool {
    matches!(action, "REPORT_CORRECT" | "REPORT_RETRACT")
}
pub fn known(action:&str)->bool{
    #[cfg(all(feature="engineering",not(feature="owner-acceptance"),any(target_os="linux",all(target_os="macos",feature="offline-sleep-rehearsal"))))]
    if super::sleep_sample::known(action) { return true; }
    if action == "EXPORT_SAVED_SAMPLE_CSV" { return super::bundled_sample_csv_enabled(); }
    #[cfg(all(target_os="macos",not(feature="engineering")))]
    if action=="CATALOG_COMPARE_PERSONAL_NODES"{return true;}
    if matches!(action,"CATALOG_GARMIN_PERSONAL_CONNECTION"|"DEVICE_HISTORY_START"|"DEVICE_SYNC_NOW"){return true;}
    if super::reports::known(action) || super::garmin_personal::known(action) || super::eight_sleep::known(action){return true;}
    #[cfg(feature="engineering")]
    if file_change(action) && option_env!("PTDS_CATALOG_SAMPLE") == Some("1") && crate::imports::root().is_some() { return true; }
    #[cfg(feature="engineering")]
    if matches!(action,"GARMIN_ACCEPT"|"GARMIN_KEEP") || device_sources::known(action)||matches!(action,"CATALOG_DEVICE_CONNECTIONS"|"CATALOG_FILE_CAPABILITIES"|"CATALOG_FILE_UPGRADE"|"CATALOG_WORKBOOK"|"CATALOG_PREVIEW_WORKBOOK"){return true;}
    READ.contains(&action)||ptds_app::manual::is_action(action)
}
pub(super) fn preview_chunk(bytes:&[u8],offset:u64,kind:Value)->Result<Value> {
    let off=usize::try_from(offset).map_err(|_|invalid())?;
    if off>bytes.len(){return Err(invalid());}
    // A 768 KiB PNG block encodes to 1 MiB, within the owner's 4 MiB IPC frame.
    // Each block still resolves the selected preview and checks its lifetime.
    let limit = if kind.as_str() == Some("IMAGE_OCR") { 768 * 1024 } else { 192 * 1024 };
    let end = bytes.len().min(off + limit);
    Ok(json!({"base64":ptds_app::canonical::base64(&bytes[off..end]),"length":bytes.len(),"offset":off,"kind":kind}))
}

// Engineering rehearsal only. A one-shot marker in the verified fictional space
// suppresses a committed manual save's first result, before the UI can receive it.
#[cfg(feature="engineering")]
pub(super) fn after_manual_commit(request: &str) -> Result<()> {
    let Some(dir)=loss_probe_directory() else {return Ok(())};
    if std::fs::remove_file(dir.join("lose-next-catalog-save")).is_ok() {
        std::fs::write(dir.join("lost-catalog-save-id"),request).map_err(|_|Error::new("HOST_DELIVERY_UNKNOWN"))?;
        if std::fs::remove_file(dir.join("hold-lookup-after-loss")).is_ok() {
            std::fs::write(dir.join("catalog-lookup-held"),b"1").map_err(|_|Error::new("HOST_DELIVERY_UNKNOWN"))?;
        }
        return Err(Error::new("HOST_DELIVERY_UNKNOWN"));
    }
    Ok(())
}

#[cfg(feature="engineering")]
fn loss_probe_directory() -> Option<std::path::PathBuf> {
    if option_env!("PTDS_CATALOG_LOSS_PROBE")!=Some("1") {return None;}
    let dir=crate::imports::root()?.join("fixtures/fixture-control");
    (dir.canonicalize().ok().as_deref()==Some(dir.as_path())).then_some(dir)
}

fn invalid()->Error { Error::new("INVALID_QUERY") }
fn id<'a>(v:&'a Value,field:&str)->Result<&'a str>{
    let id=v[field].as_str().ok_or_else(invalid)?;ptds_app::grants::id(id)?;Ok(id)
}
pub fn execute(s:&mut ConnectService,op:&str,q:&Value,bridge:&mut Bridge,clock:&NativeClock,cancel:&dyn Fn()->bool,ticket:Option<&str>,
    #[cfg(feature="engineering")] deliveries:&mut soma_bridge::DeliveryLoop)->Result<Value>{
    let args=q.as_object().ok_or_else(invalid)?;
    let keys:&[&str]=match op{
        "CATALOG_GARMIN_PERSONAL_CONNECTION"=>&[],
        #[cfg(feature="engineering")] "CATALOG_FILE_UPGRADE"|"CATALOG_FILE_CAPABILITIES"|"CATALOG_DEVICE_CONNECTIONS"=>&[],
        #[cfg(feature="engineering")] "CATALOG_WORKBOOK"=>&["original","sheet","cell"],
        #[cfg(feature="engineering")] "CATALOG_PREVIEW_WORKBOOK"=>&["preview","sheet","cell"],
        "CATALOG_DAY_RECEIPTS"=>&["brand","metric","connection","day","offset"],
        "CATALOG_LIST"=>&["kind","term","offset"],"CATALOG_DETAIL"|"CATALOG_SOURCE_FIELDS"|"CATALOG_CHUNK"=>&["original","offset"],
                "CATALOG_DEVICE_READINGS" if args.contains_key("origin")=>&["kind","origin","metric","unit","offset"],
        "CATALOG_DEVICE_READINGS"=>&["kind","offset"],
        "DEVICE_REGION_GET"=>&["brand"],
        "CATALOG_DEVICE_SAVES"=>&["brand","offset"],
        "DEVICE_REGION_SET"=>&["brand","expected","choice"],
        "CATALOG_DEVICE_TIMELINE"=>&["brand","unit","offset"],
        "CATALOG_ANALYSIS" if args.contains_key("span")=>&["display_day","span","offset"],
        "CATALOG_POINT"=>&["observation","revision"],"CATALOG_ANALYSIS" if args.contains_key("display_day")=>&["display_day"],
        "CATALOG_ANALYSIS"|"CATALOG_DELIVERY"=>&[],"CATALOG_ACK"=>&["request","ticket"],"CATALOG_REVEAL" | "EXPORT_SAVED_SAMPLE_CSV"=>&["original"],
        "CATALOG_PREVIEW_CHUNK"=>&["preview","offset"],"MANUAL_SAVE"=>&["form"],
        #[cfg(feature="engineering")] "GARMIN_ACCEPT"|"GARMIN_KEEP"=>&["original","proposal","revision"],
        "MANUAL_CORRECT"=>&["original","previous","form"],"MANUAL_RETRACT"=>&["original","previous"],_=>return Err(invalid())
    };
    if args.len()!=keys.len() || keys.iter().any(|key|!args.contains_key(*key)){return Err(invalid());}
    let offset=if keys.contains(&"offset"){q["offset"].as_u64().ok_or_else(invalid)?}else{0};
    
    let utc=clock.utc();let mut state=s.state();let session=&s.flow.session;let store=&mut s.flow.store;
    if matches!(op,"CATALOG_GARMIN_PERSONAL_CONNECTION"|"CATALOG_DEVICE_CONNECTIONS"){
        state["saved_device_sources"]=json!(store.saved_device_sources(session,&utc)?);
        state["eight_connected"]=json!(store.eight_authority(session,clock)?.is_some_and(|a|a.1.connected()));
    }
    match op{
        "CATALOG_GARMIN_PERSONAL_CONNECTION"=>{
            state["garmin_connected"]=json!(store.garmin_personal_authority(session,clock)?.is_some_and(|a|a.1.connected()));
        }
        #[cfg(feature="engineering")] "CATALOG_DEVICE_CONNECTIONS"=>{
            state["garmin_connected"]=json!(store.garmin_personal_authority(session,clock)?.is_some_and(|a|a.1.connected()));
            if option_env!("PTDS_DEVICE_EXERCISE")!=Some("1") || crate::imports::root()!=Some(store.scope().root()){
                return Err(Error::new("SOURCE_NOT_ADMITTED"));
            }
            use ptds_app::device_delivery::{GARMIN,SOMA};
            let mut units=serde_json::Map::new();
            for (adapter,unit) in [(GARMIN,"garmin-demo"),(GARMIN,"garmin-cn"),(GARMIN,"garmin-global"),(SOMA,"band-a"),(SOMA,"band-b")] {
                let view=store.device_view(session,adapter,unit,clock)?;
                units.insert(unit.to_owned(),view["state"].clone());
            }
            state["device_connections"]=Value::Object(units);
        }
        #[cfg(feature="engineering")] "CATALOG_FILE_CAPABILITIES"=>{
            state["workbook_storage_ready"]=json!(store.file_schema_ready()?);
        }
        #[cfg(feature="engineering")] "CATALOG_FILE_UPGRADE"=>{
            if store.file_schema_ready()?{state["file_schema"]=json!("11")}else{
                let mut action=store.prepare_file_upgrade(session,bridge,&NativeIds,clock)?;
                state["file_upgrade"]=store.upgrade_files(session,&mut action,clock)?;state["file_schema"]=json!("11");
            }
        }
        #[cfg(feature="engineering")] "CATALOG_WORKBOOK"=>state["workbook_grid"]=store.catalog_workbook_grid(session,id(q,"original")?,q["sheet"].as_str().ok_or_else(invalid)?,q["cell"].as_str().ok_or_else(invalid)?,&utc)?,
        #[cfg(feature="engineering")] "CATALOG_PREVIEW_WORKBOOK"=>{
            let p=session.get(id(q,"preview")?,clock)?;
            let sheet=q["sheet"].as_str().ok_or_else(invalid)?;let cell=q["cell"].as_str().ok_or_else(invalid)?;
            if !p.candidate.locations.iter().any(|l|matches!(l,ptds_app::source::Locator::WorkbookCell{location} if location.sheet==sheet && location.value==cell)){return Err(invalid())}
            state["workbook_grid"]=ptds_app::workbook::grid(&p.candidate.bytes,sheet,cell)?;
        }
        "CATALOG_DELIVERY"=>{
            #[cfg(feature="engineering")]
            if loss_probe_directory().is_some_and(|dir| dir.join("catalog-lookup-held").is_file()) { return Err(Error::new("HOST_DELIVERY_UNKNOWN")); }
            state["catalog_delivery"]=store.catalog_delivery(session,&utc)?;
        }
        #[cfg(feature="engineering")]
        "GARMIN_ACCEPT"|"GARMIN_KEEP"=>{
            if option_env!("PTDS_DEVICE_EXERCISE")!=Some("1") || crate::imports::root()!=Some(store.scope().root()) {
                return Err(Error::new("SOURCE_NOT_ADMITTED"));
            }
            let ticket=ticket.ok_or_else(invalid)?;
            let original=id(q,"original")?;
            let payload=store.garmin_decision_payload(session,original,id(q,"proposal")?,q["revision"].as_str().ok_or_else(invalid)?,clock)?;
            let mut action=deliveries.during_review(store,session,clock,None,|| session.prepare_action(op,payload,bridge,&NativeIds,clock))?;
            store.track_catalog_delivery(session,Some(ticket),op,action.request(),original)?;
            let resolved=store.resolve_garmin(session,&mut action,clock,cancel)?;
            after_manual_commit(&resolved.request_id)?;
            state["garmin_result"]=json!({"original":original,"request":resolved.request_id,"state":resolved.status});
        },
        "CATALOG_ACK"=>{store.acknowledge_catalog_delivery(session,id(q,"request")?,id(q,"ticket")?,&utc)?;state["catalog_delivery"]=Value::Null;},
        "CATALOG_DAY_RECEIPTS"=>state["day_receipts"]=store.day_receipts(session,
            q["brand"].as_str().ok_or_else(invalid)?,q["metric"].as_str().ok_or_else(invalid)?,
            id(q,"connection")?,q["day"].as_str().ok_or_else(invalid)?,offset,&utc)?,
        "CATALOG_LIST"=>state["catalog"]=store.catalog_list(session,q["kind"].as_str().ok_or_else(invalid)?,q["term"].as_str().ok_or_else(invalid)?,offset,&utc)?,
        "CATALOG_DETAIL"=>state["asset"]=store.catalog_detail(session,id(q,"original")?,offset,&utc)?,
        "CATALOG_SOURCE_FIELDS"=>state["source_fields"]=store.catalog_source_fields(session,id(q,"original")?,offset,&utc)?,
        "CATALOG_POINT"=>{let original=store.catalog_point(session,id(q,"observation")?,q["revision"].as_str().and_then(|v|v.parse::<u32>().ok()).filter(|v|*v>0).ok_or_else(invalid)?,&utc)?;state["asset"]=store.catalog_detail(session,&original,0,&utc)?;},
        "DEVICE_REGION_GET"|"DEVICE_REGION_SET" => {
            let brand=q["brand"].as_str().ok_or_else(invalid)?;
            let scope=store.scope().clone();
            let ctx=session.context()?.clone();
            let mut choice=crate::regions::read(&scope,&ctx,brand)?;
            if op=="DEVICE_REGION_SET" {
                let next=crate::regions::decode(&q["choice"],brand)?;
                if choice.as_ref()!=Some(&next) {
                    if serde_json::to_value(&choice).map_err(|_|invalid())?!=q["expected"] {
                        return Err(Error::new("REGION_CHANGED"));
                    }
                    if brand=="GARMIN" && choice.as_ref().is_some_and(|c|c.service=="CN") && next.service!="CN"
                        && store.garmin_personal_authority(session,clock)?.is_some_and(|a|a.1.connected()){
                        return Err(Error::new("GARMIN_PERSONAL_DISCONNECT_FIRST"));
                    }
                    #[cfg(feature="engineering")]
                    if brand=="GARMIN" && !scope.is_production() && crate::imports::root()==Some(scope.root())
                        && choice.as_ref().map(|c|c.service.as_str())!=Some(next.service.as_str()) {
                        let old=choice.as_ref().map(|c|crate::regions::unit(&c.service)).transpose()?.unwrap_or("garmin-demo");
                        device_sources::end_garmin_route(store,session,old,bridge,clock,deliveries)?;
                    }
                    crate::regions::store(&scope,&ctx,brand,&next)?;
                    choice=Some(next);
                }
            }
            state["region_view"]=json!({"brand":brand,"choice":choice,"places":crate::regions::places()});
        }
        "CATALOG_DEVICE_SAVES"=>{
            state["device_saves"]=store.device_saves(session,q["brand"].as_str().ok_or_else(invalid)?,offset,&utc)?;
        }
        "CATALOG_DEVICE_TIMELINE"=>{
            let brand=q["brand"].as_str().ok_or_else(invalid)?;
            let unit=q["unit"].as_str().ok_or_else(invalid)?;
            let kind=match (brand,unit) {
                ("OURA","")=>"OURA_API", ("WHOOP","")=>"WHOOP_API",
                ("SOMA","band-a"|"band-b")=>"SOMA_SDK",
                ("GARMIN","garmin-cn"|"garmin-global"|"garmin-demo")=>"GARMIN_PUSH",
                _=>return Err(invalid())
            };
            state["device_readings"]=store.device_timeline(session,kind,unit,offset,&utc)?;
        }
        "CATALOG_DEVICE_READINGS"=>{
            let arg=|n:&str| q[n].as_str().ok_or_else(invalid);
            let series=if args.contains_key("origin"){Some((arg("origin")?,arg("metric")?,arg("unit")?))}else{None};
            state["device_readings"]=store.device_readings(session,arg("kind")?,series,offset,&utc)?;
        }
        "CATALOG_ANALYSIS"=>{
            let display_day = match q.get("display_day") {
                Some(value) => value.as_str().ok_or_else(invalid)?.to_owned(),
                None => ptds_app::oura_calendar::vendor_today(&utc,&ptds_app::oura_calendar::mac_zone()?)?.to_string(),
            };
            let span=if args.contains_key("span"){q["span"].as_u64().ok_or_else(invalid)?}else{7};
            if cfg!(feature="engineering") && !cfg!(feature="offline-sleep-rehearsal") && !store.scope().is_production(){state["medical_days"]=json!(store.medical_days(session,&utc)?);}
            #[cfg(all(feature="engineering",not(feature="owner-acceptance"),any(target_os="linux",all(target_os="macos",feature="offline-sleep-rehearsal"))))]
            if super::sleep_sample::enabled() {
                let selected = display_day=="2026-12-23" && span==7 && offset==0;
                let (info,pair)=super::sleep_sample::selection(store,session,&utc,clock,selected)?;
                let mut cards=json!({});
                if let Some(p)=&pair {
                    cards=catalog_analysis::paired(store,session,p,&display_day,span,clock)?;
                } else if info["pair_binding"].is_string() {
                    cards=json!({"device_comparison_fixture_day":info["until"],"device_comparison_fixture_span":7});
                } else if info["both_committed"] == true {
                    cards["device_comparison_unavailable"]=json!("PAIR_EVIDENCE");
                }
                if cards["device_comparison_unavailable"].is_string() {
                    // No jump to a pair the Store could not reproduce.
                    cards=json!({"device_comparison_unavailable":cards["device_comparison_unavailable"]});
                }
                cards["sleep_sample"]=info;
                state["analysis_cards"]=cards;
                state["catalog_revision"]=json!(store.revision_for_confirmation()?);
                return Ok(state);
            }
            state["analysis_cards"]=catalog_analysis::cards(store,session,&display_day,span,offset,&utc,clock)?;

        }
        "EXPORT_SAVED_SAMPLE_CSV" => {
            use ptds_app::ports::{Ids, Review};
            if !super::bundled_sample_csv_enabled() {
                return Err(Error::new("ACTION_NOT_AVAILABLE"));
            }
            let original = id(q, "original")?;
            let location = store.catalog_file(session, original, &utc)?;
            if location.length != 104 || location.digest != super::PREVIEW_CSV_SHA256 {
                return Err(Error::new("SAMPLE_ORIGINAL_MISMATCH"));
            }
            let request = NativeIds.next()?;
            bridge.confirm("EXPORT_SAVED_SAMPLE_CSV", &request, &json!({
                "original": original, "bytes": location.length, "digest": location.digest
            }).to_string())?;
            let chunk = store.catalog_original(session, original, 0, &clock.utc())?;
            let bytes: Vec<u8> = serde_json::from_value(chunk["bytes"].clone())
                .map_err(|_| Error::new("SAMPLE_ORIGINAL_MISMATCH"))?;
            if chunk["length"].as_u64() != Some(104) || bytes.len() != 104 ||
                ptds_app::canonical::sha256(&bytes) != super::PREVIEW_CSV_SHA256 {
                return Err(Error::new("SAMPLE_ORIGINAL_MISMATCH"));
            }
            let path = publish_saved_sample_csv(store.scope(), &request, &bytes, cancel)?;
            state["sample_csv_export"] = json!({
                "state": "PUBLISHED", "request": request, "target": path,
                "bytes": bytes.len(), "original": original
            });
        }
        "CATALOG_CHUNK"=>state["original_chunk"]=store.catalog_original(session,id(q,"original")?,offset,&utc)?,
        "CATALOG_PREVIEW_CHUNK"=>{
            let p=session.get(id(q,"preview")?,clock)?;let bytes=&p.candidate.bytes;
            state["original_chunk"] = preview_chunk(bytes,offset,json!(p.candidate.source_kind))?;
        }
        "CATALOG_REVEAL"=>{
            #[cfg(feature="engineering")]
            catalog_files::reveal(&store.catalog_file(session,id(q,"original")?,&utc)?)?;
            #[cfg(not(feature="engineering"))]
            return Err(Error::new("ACTION_NOT_AVAILABLE"));
        }
        _=>{
            if op!="MANUAL_SAVE"{id(q,"original")?;id(q,"previous")?;}
            if op!="MANUAL_RETRACT"{
                let form:ptds_app::manual::Form=serde_json::from_value(q["form"].clone()).map_err(|_|Error::new("MANUAL_INPUT_INVALID"))?;
                form.validate()?;
            }
            let payload=json!({"format":"PTDS-MANUAL/1","original":q["original"],"previous":q["previous"],"form":q["form"]});
            let prepare = || session.prepare_action(op, payload, bridge, &NativeIds, clock);
            #[cfg(feature="engineering")]
            let mut action = deliveries.during_review(store, session, clock, None, prepare)?;
            #[cfg(not(feature="engineering"))]
            let mut action = prepare()?;
            let request=action.request();
            store.track_catalog_delivery(session,ticket,op,request,q["original"].as_str().unwrap_or(request))?;
            let receipt=store.save_manual(session,&mut action,clock,cancel)?;
            #[cfg(feature="engineering")]
            if receipt.status=="COMMITTED" {after_manual_commit(&receipt.request_id)?;}
            state["manual_result"]=json!({"original":receipt.source_id,"request":receipt.request_id,"state":receipt.status});
        }
    }
    state["catalog_revision"]=json!(store.revision_for_confirmation()?);
    if op=="DEVICE_REGION_SET" {
        state["garmin_background"]=json!(super::garmin_personal::background_authority(s,clock).is_some());
    }
    Ok(state)
}


fn publish_saved_sample_csv(
    scope: &ptds_sqlite::HostStorageScope,
    request: &str,
    bytes: &[u8],
    cancel: &dyn Fn() -> bool,
) -> Result<std::path::PathBuf> {
    use std::{fs, io::Write};
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;

    let target = scope.target("exports", &format!("preview-steps-{request}"))?.with_extension("csv");
    scope.category(&target, "exports", true)?;
    let staging = scope.target("exports", &format!("pending-sample-{request}"))?;
    let io_error = |_| Error::new("EXPORT_WRITE_FAILED");
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(&staging).map_err(io_error)?;
    let result = (|| {
        file.write_all(bytes).map_err(io_error)?;
        file.sync_all().map_err(io_error)?;
        if cancel() { return Err(Error::new("CANCELLED")); }
        fs::hard_link(&staging, &target).map_err(io_error)?;
        Ok(target)
    })();
    drop(file);
    let _ = fs::remove_file(staging);
    result
}
