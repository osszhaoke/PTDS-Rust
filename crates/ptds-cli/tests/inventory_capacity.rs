//! Produce historical streams only in the registered, isolated Mac test space.
//! The Store creates each original and receipt through normal confirmation paths.
#![cfg(feature = "live-oura")]
use ptds_app::{canonical,connect_contract::{RuntimeAdmission,unix,unhex},device_delivery::{GARMIN,garmin_daily},ports::{Clock,Ids,Review,ReviewKind}};
use ptds_cli::{connect_service::{ConnectService,NativeClock,NativeIds},oura_credentials::{Vault,Secret,namespace}};
use ptds_sqlite::HostStorageScope;
use serde_json::{json,Value};
use std::{fs,path::{Path,PathBuf},os::unix::fs::OpenOptionsExt,io::Write};

struct TestSlots(PathBuf);
impl Vault for TestSlots{
    fn load(&self,key:&str)->ptds_app::Result<Secret>{
        assert!(key.len()==64 && key.bytes().all(|c|c.is_ascii_hexdigit()));
        Secret::new(fs::read(self.0.join(key)).map_err(|_|ptds_app::Error::new("CREDENTIAL_MISSING"))?)
    }
    fn save(&mut self,key:&str,value:&Secret)->ptds_app::Result<()>{
        assert!(key.len()==64 && key.bytes().all(|c|c.is_ascii_hexdigit()));
        fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(self.0.join(key)).unwrap().write_all(&value.0).unwrap();Ok(())
    }
    fn erase(&mut self,key:&str)->ptds_app::Result<()>{assert!(key.len()==64 && key.bytes().all(|c|c.is_ascii_hexdigit()));fs::remove_file(self.0.join(key)).unwrap();Ok(())}
}
struct Confirm;
impl Review for Confirm{
    fn confirm(&mut self,_:&str,_:&str,_:&str)->ptds_app::Result<ReviewKind>{Ok(ReviewKind::Engineering)}
}
fn put_stream(svc:&mut ConnectService,unit:&str,day:&str,n:usize,clock:&NativeClock)->String{
    let s=&svc.flow.session;let store=&mut svc.flow.store;
    store.start_device(s,GARMIN,unit,&mut Confirm,&NativeIds,clock).unwrap();
    let ticket=store.device_ticket(s,GARMIN,unit,clock).unwrap();
    let mut request=String::new();
    for i in 0..n{
        let body=json!({"summaryId":format!("day-{i}"),"calendarDate":day,"startTimeOffsetInSeconds":28800,"totalSteps":if n==1 {451} else {1500+i}});
        let row=garmin_daily(unit,&serde_json::to_vec(&body).unwrap()).unwrap().unwrap();
        let receipt=store.save_device_delivery(s,&ticket,row,&NativeIds,clock,&||false).unwrap();
        assert_eq!(receipt["state"],"COMMITTED");
        if i==0{request=receipt["request_id"].as_str().unwrap().to_owned();}
    }
    store.control_device(s,GARMIN,unit,"GRANT_DISCONNECT",&mut Confirm,&NativeIds,clock).unwrap();request
}
#[test]
#[ignore="native capacity and source lookup in an explicitly registered synthetic space"]
fn historical_inventory_capacity(){
    let phase=std::env::var("PTDS_CAPACITY_PHASE").unwrap();
    assert!(matches!(phase.as_str(),"256"|"257"|"overflow"));
    let root=PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap()).canonicalize().unwrap();
    assert_eq!(root.file_name().unwrap(),"isolated-space");
    assert!([option_env!("PTDS_CAPACITY_WRITER_ROOT"),option_env!("PTDS_CAPACITY_AUDITOR_ROOT")].into_iter().flatten().any(|x|Path::new(x)==root));
    let files=root.join("fixtures");
    for name in ["spaces","fixtures/demo-slots","fixtures/fixture-control","backups","exports","Example files"]{fs::create_dir_all(root.join(name)).unwrap();}
    let scope=HostStorageScope::connect_synthetic(&root).unwrap();
    let path=scope.target("spaces","local-assets").unwrap();
    let mut slots=TestSlots(files.join("demo-slots"));let clock=NativeClock::default();
    let reference:Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
    let raw=reference["signed"]["base_file"].as_str().unwrap().as_bytes();
    let installation="d".repeat(32);
    let release=RuntimeAdmission::engineering(raw,&unhex(reference["signed"]["public_key"].as_str().unwrap()).unwrap(),&installation,unix(&clock).unwrap()).unwrap();
    let mut service=if phase=="256"{
        assert!(!path.exists());fs::write(root.join("release.json"),raw).unwrap();fs::write(files.join("release.json"),raw).unwrap();
        slots.save(&namespace(root.to_str().unwrap(),"INSTALLATION","ID"),&Secret::new(installation.as_bytes().to_vec()).unwrap()).unwrap();
        ConnectService::create(scope,&path,release,&mut slots,&mut Confirm,&NativeIds,&clock).unwrap()
    }else{ConnectService::open(scope,&path,release,&mut slots,&NativeIds,&clock).unwrap()};
    let current=ptds_app::oura_calendar::vendor_today(&clock.utc(),"Asia/Shanghai").unwrap().to_string();
    let keyfile=root.join("capacity-ids.json");
    let mut ids=if phase=="256"{json!({})}else{serde_json::from_slice(&fs::read(&keyfile).unwrap()).unwrap()};
    if phase=="256"{
        for i in 0..256{
            let day=if i==0{&current}else{"2020-06-30"};
            let id=put_stream(&mut service,&format!("watch-{i:03}"),day,1,&clock);
            if i==0{ids["point"]=json!(id);}
        }
        let form=json!({"title":"Capacity manual","day":current,"time":null,"offset":"+08:00","note":"",
              "fields":[{"id":NativeIds.next().unwrap(),"name":"Capacity","value":"37","unit":"count","metric":"ACTIVITY.STEPS"}]});
        let payload=json!({"format":"PTDS-MANUAL/1","original":null,"previous":null,"form":form});
        let mut decision=service.flow.session.prepare_action("MANUAL_SAVE",payload,&mut Confirm,&NativeIds,&clock).unwrap();
        ids["manual"]=json!(service.flow.store.save_manual(&service.flow.session,&mut decision,&clock,&||false).unwrap().request_id);
        let csv=ptds_app::csv_input::HEADER.join(",")+&format!("\nEXAMPLE.LENGTH,EXACT,8,cm,DATE,,{current},+08:00,SYNTHETIC,UNASSESSED,,Exam: length\n");
        let preview=service.flow.session.preview(csv.into_bytes(),&NativeIds,&clock,&|| false).unwrap();
        let mut decision=service.flow.session.prepare_save(&preview,&mut Confirm,&clock).unwrap();
        ids["exam"]=json!(service.flow.store.save(&service.flow.session,&mut decision,&clock,&||false).unwrap().request_id);
    }else if phase=="257"{
        ids["late"]=json!(put_stream(&mut service,"watch-256","2020-06-30",1,&clock));
    }else{
        ids["overflow"]=json!(put_stream(&mut service,"watch-crowded",&current,280,&clock));
    }
    let store=&mut service.flow.store;let session=&service.flow.session;
    for n in [7,14,30]{
        let page=store.device_calendar_page(session,&current,n,0,&clock.utc()).unwrap();
        assert_eq!(page["more"],true);
        assert_eq!(page["groups"].as_array().unwrap().len(),12);
        assert_eq!(page["groups"][0]["days"].as_array().unwrap().len(),n as usize);
        assert_eq!(page["groups"].as_array().unwrap().iter().any(|g|g["overflow"]==true),phase=="overflow");
        let visible=page["groups"].as_array().unwrap().iter().flat_map(|g|g["points"].as_array().unwrap()).collect::<Vec<_>>();
        assert_eq!(visible.len(),1);
        assert_eq!(store.catalog_point(session,visible[0]["id"].as_str().unwrap(),1,&clock.utc()).unwrap(),ids["point"].as_str().unwrap());
        assert_eq!(store.manual_cards(session,&clock.utc()).unwrap()[0]["original"],ids["manual"]);
        assert_eq!(store.recent_report_checks(session,&clock.utc()).unwrap()[0]["records"][0]["original_request"],ids["exam"]);
    }
    let quiet=store.device_calendar_page(session,"2024-01-01",7,0,&clock.utc()).unwrap();
    assert!(quiet["groups"].as_array().unwrap().iter().all(|g|g["points"].as_array().unwrap().is_empty()));
    let old=store.catalog_device_series(session,&current,&clock.utc());
    if phase=="256"{assert_eq!(old.unwrap().len(),256);}else{assert_eq!(old.unwrap_err().code,"LIMIT_EXCEEDED");}
    service.close().unwrap();
    fs::write(keyfile,canonical::bytes(&ids).unwrap()).unwrap();
    println!("verified phase {phase}: same Store, original report, manual and active device reading");
}
