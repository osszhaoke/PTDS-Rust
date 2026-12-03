use ptds_app::device_delivery::{GARMIN,garmin_daily};
use serde_json::json;
include!("cases/garmin_summary_review.rs");
include!("cases/device_calendar_display.rs");

fn daily(target:&str,id:&str,steps:Option<u64>)->Option<Vec<u8>> {
    garmin_daily(target,&serde_json::to_vec(&json!({"summaryId":id,"calendarDate":"2026-11-12",
        "startTimeOffsetInSeconds":28800,"steps":steps})).unwrap()).unwrap()
}

#[test]
fn garmin_duplicate_late_reopen_and_source_point() {
    let (scope,path,ids)=setup("garmin-inbox");
    let key=DataKey::local(vec![71;32]).unwrap();
    let mut store=create(scope.clone(),&path,&ids,&key).unwrap();
    let s=store.session(&ids).unwrap();
    store.activate_connect(&s,&admission(),&C).unwrap();
    let unit="subscription-a";
    store.start_device(&s,GARMIN,unit,&mut R,&ids,&C).unwrap();
    let ticket=store.device_ticket(&s,GARMIN,unit,&C).unwrap();
    assert!(daily(unit,"missing",None).is_none());
    let raw=daily(unit,"day-first",Some(0)).unwrap();
    let saved=store.save_device_delivery(&s,&ticket,raw.clone(),&ids,&C,&||false).unwrap();
    let a=saved["request_id"].as_str().unwrap().to_owned();
    assert_eq!(saved["state"],"COMMITTED");
    assert_eq!(store.save_device_delivery(&s,&ticket,raw,&ids,&C,&||false).unwrap()["request_id"],a);
    assert_eq!(store.device_view(&s,GARMIN,unit,&C).unwrap()["receipts"].as_array().unwrap().len(),1);
    let changed=daily(unit,"day-first",Some(21)).unwrap();
    assert_eq!(store.save_device_delivery(&s,&ticket,changed,&ids,&C,&||false).unwrap()["state"],"PENDING_REVIEW");
    store.control_device(&s,GARMIN,unit,"GRANT_PAUSE",&mut R,&ids,&C).unwrap();
    let late=daily(unit,"after-pause",Some(100)).unwrap();
    assert!(store.save_device_delivery(&s,&ticket,late.clone(),&ids,&C,&||false).is_err());
    store.control_device(&s,GARMIN,unit,"GRANT_RESUME",&mut R,&ids,&C).unwrap();
    assert_eq!(store.save_device_delivery(&s,&ticket,late.clone(),&ids,&C,&||false).unwrap_err().code,"GRANT_BINDING_MISMATCH");
    store.control_device(&s,GARMIN,unit,"GRANT_DISCONNECT",&mut R,&ids,&C).unwrap();
    assert!(store.save_device_delivery(&s,&ticket,late,&ids,&C,&||false).is_err());
    store.close().unwrap();
    let mut reopened=Store::open_encrypted(scope,&path,&key).unwrap();
    let s=reopened.session(&ids).unwrap();
    reopened.activate_connect(&s,&admission(),&C).unwrap();
    assert_eq!(reopened.request_status(&s,&a,&C.utc()).unwrap()["state"],"COMMITTED");
    let view=reopened.device_view(&s,GARMIN,unit,&C).unwrap();
    assert_eq!(view["receipts"][0]["request"],a);
    assert_eq!(view["state"],"DISCONNECTED");
    let asset=reopened.catalog_detail(&s,&a,0,&C.utc()).unwrap();
    assert_eq!(asset["title"],"Garmin");
    assert_eq!(asset["records"].as_array().unwrap().len(),1);
    assert_eq!(asset["records"][0]["value"],"0");
    let trend=reopened.seven_day_trend(&s,Some("2026-11-12"),&C.utc()).unwrap();
    let p=&trend["points"][0];assert_eq!(p["kind"],"GARMIN_PUSH");
    assert_eq!(reopened.catalog_point(&s,p["id"].as_str().unwrap(),1,&C.utc()).unwrap(),a);
    reopened.close().unwrap();
    println!("Garmin isolated SQLCipher save {a} COMMITTED. Duplicate kept one record. Original receipt and analysis point verified after reopen.");
}

#[test]
fn garmin_offline_redelivery_and_other_user_are_scoped() {
    let (scope,path,ids)=setup("garmin-offline");
    let key=DataKey::local(vec![77;32]).unwrap();
    let mut st=create(scope.clone(),&path,&ids,&key).unwrap();
    let s=st.session(&ids).unwrap();st.activate_connect(&s,&admission(),&C).unwrap();
    let device="subscription-a";st.start_device(&s,GARMIN,device,&mut R,&ids,&C).unwrap();
    let old=st.device_ticket(&s,GARMIN,device,&C).unwrap();
    st.close().unwrap();
    let mut st=Store::open_encrypted(scope,&path,&key).unwrap();let s=st.session(&ids).unwrap();
    st.activate_connect(&s,&admission(),&C).unwrap();
    assert!(st.ticket_for_offline_push(&s,device,&old,&C).is_err());
    st.start_device(&s,GARMIN,device,&mut R,&ids,&C).unwrap();
    let fresh=st.ticket_for_offline_push(&s,device,&old,&C).unwrap();
    let raw=daily(device,"offline-01",Some(120)).unwrap();
    let a=st.save_device_delivery(&s,&fresh,raw.clone(),&ids,&C,&||false).unwrap();
    assert_eq!(a["state"],"COMMITTED");
    assert_eq!(st.save_device_delivery(&s,&fresh,raw.clone(),&ids,&C,&||false).unwrap()["request_id"],a["request_id"]);
    st.control_device(&s,GARMIN,device,"GRANT_PAUSE",&mut R,&ids,&C).unwrap();
    st.control_device(&s,GARMIN,device,"GRANT_RESUME",&mut R,&ids,&C).unwrap();
    assert!(st.ticket_for_offline_push(&s,device,&old,&C).is_err());
    let (scope2,path2,_)=setup("garmin-other");
    let ids2=I(AtomicU64::new(900));let other_key=DataKey::local(vec![69;32]).unwrap();
    let mut other=create(scope2,&path2,&ids2,&other_key).unwrap();
    let person=other.session(&ids2).unwrap();other.activate_connect(&person,&admission(),&C).unwrap();
    other.start_device(&person,GARMIN,device,&mut R,&ids2,&C).unwrap();
    assert!(other.ticket_for_offline_push(&person,device,&old,&C).is_err());
    assert!(other.save_device_delivery(&person,&fresh,raw,&ids2,&C,&||false).is_err());
    assert!(other.device_view(&person,GARMIN,device,&C).unwrap()["receipts"].as_array().unwrap().is_empty());
    other.close().unwrap();st.close().unwrap();
}

#[test]
fn soma_valid_invalid_reconnect_two_bands_and_reopen() {
    use ptds_app::device_delivery::{soma_spo2,SOMA,SPO2};
    let (scope,path,ids)=setup("soma-bands");
    let key=DataKey::local(vec![59;32]).unwrap();
    let mut st=create(scope.clone(),&path,&ids,&key).unwrap();
    let s=st.session(&ids).unwrap();st.activate_connect(&s,&admission(),&C).unwrap();
    let frame=|band:&str,id:&str,quality:&str,value:Option<u64>| serde_json::to_vec(&json!({
        "format":"PTDS-SOMA-REALTIME/1","device":band,"capture":id,"received_at":"2026-11-13T00:03:00+08:00",
        "packet_kind":"realtime","quality":quality,"unit":"percent","value":value})).unwrap();
    for b in ["band-a","band-b"] {st.start_device(&s,SOMA,b,&mut R,&ids,&C).unwrap();}
    let ta=st.device_ticket(&s,SOMA,"band-a",&C).unwrap();
    let tb=st.device_ticket(&s,SOMA,"band-b",&C).unwrap();
    for flag in ["outsideNominalRange","zeroUnclassified"] {
        assert!(soma_spo2("band-a",&frame("band-a","acq-1",flag,None)).unwrap().is_none());
    }
    assert!(soma_spo2("band-a",&frame("band-a","acq-1","raw",Some(0))).is_err());
    assert!(soma_spo2("band-a",&frame("band-a","acq-1","raw",Some(101))).is_err());
    assert!(soma_spo2("band-a",&frame("band-b","acq-1","raw",Some(97))).is_err());
    let raw=soma_spo2("band-a",&frame("band-a","acq-1","raw",Some(97))).unwrap().unwrap();
    let saved=st.save_device_delivery(&s,&ta,raw.clone(),&ids,&C,&||false).unwrap();
    let a=saved["request_id"].as_str().unwrap().to_owned();
    assert_eq!(saved["state"],"COMMITTED");
    assert_eq!(st.save_device_delivery(&s,&ta,raw.clone(),&ids,&C,&||false).unwrap()["request_id"],a);
    assert!(st.save_device_delivery(&s,&tb,raw.clone(),&ids,&C,&||false).is_err());
    st.control_device(&s,SOMA,"band-a","GRANT_DISCONNECT",&mut R,&ids,&C).unwrap();
    st.start_device(&s,SOMA,"band-a",&mut R,&ids,&C).unwrap();
    assert!(st.save_device_delivery(&s,&ta,raw,&ids,&C,&||false).is_err());
    let raw_b=soma_spo2("band-b",&frame("band-b","acq-1","raw",Some(97))).unwrap().unwrap();
    let b=st.save_device_delivery(&s,&tb,raw_b,&ids,&C,&||false).unwrap();
    assert_ne!(b["request_id"],a);
    st.close().unwrap();
    let mut st=Store::open_encrypted(scope,&path,&key).unwrap();let s=st.session(&ids).unwrap();
    st.activate_connect(&s,&admission(),&C).unwrap();
    assert_eq!(st.request_status(&s,&a,&C.utc()).unwrap()["state"],"COMMITTED");
    assert_eq!(st.device_view(&s,SOMA,"band-a",&C).unwrap()["receipts"].as_array().unwrap().len(),1);
    let asset=st.catalog_detail(&s,&a,0,&C.utc()).unwrap();assert_eq!(asset["title"],"Soma Loop");
    let trends=st.device_trend_series(&s,"2026-11-12T17:00:00Z").unwrap();
    assert_eq!(trends.len(),2);
    let series=trends.iter().find(|r|r["origin"]==ta.stream).unwrap();
    assert_eq!(series["end"],"2026-11-13");
    let point=&series["points"][0];assert_eq!(point["metric"],SPO2);assert_eq!(point["kind"],"SOMA_SDK");
    assert_eq!(st.catalog_point(&s,point["id"].as_str().unwrap(),1,&C.utc()).unwrap(),a);
    st.close().unwrap();println!("Two synthetic wristbands, SQLCipher original {a}, source-local midnight and analysis link verified");
}
