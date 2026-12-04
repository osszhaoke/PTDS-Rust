#![cfg(feature = "live-oura")]
#[path = "../../ptds-desktop/src/config_install.rs"]
mod desktop_config;
use ptds_app::{
    Error, Result,
    connect_contract::{RuntimeAdmission, unhex},
    ports::{Clock, Ids, Review, ReviewKind},
    provider_api::{PageRequest, Transport, Window},
};
use ptds_cli::{
    connect_service::{Authenticator, ConnectService},
    oura::Binding,
    oura_credentials::{Secret, Vault},
};
use ptds_sqlite::HostStorageScope;
use std::{cell::Cell, collections::BTreeMap, path::PathBuf};
struct Host(Cell<u64>);
impl Ids for Host {
    fn next(&self) -> Result<String> {
        let n = self.0.get() + 1;
        self.0.set(n);
        Ok(format!("{n:032x}"))
    }
}
impl Clock for Host {
    fn oura_zone(&self) -> Result<String> { Ok("Asia/Shanghai".into()) }
    fn millis(&self) -> u64 {
        100
    }
    fn utc(&self) -> String {
        "2026-11-13T00:00:00Z".into()
    }
}
struct Yes;
impl Review for Yes {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Ok(ReviewKind::Engineering)
    }
}
#[derive(Default, Clone)]
struct MemoryVault(std::rc::Rc<std::cell::RefCell<BTreeMap<String, Vec<u8>>>>);
impl Vault for MemoryVault {
    fn load(&self, k: &str) -> Result<Secret> {
        Secret::new(
            self.0
                .borrow()
                .get(k)
                .ok_or_else(|| Error::new("CREDENTIAL_MISSING"))?
                .clone(),
        )
    }
    fn save(&mut self, k: &str, v: &Secret) -> Result<()> {
        self.0.borrow_mut().insert(k.into(), v.0.to_vec());
        Ok(())
    }
    fn erase(&mut self, k: &str) -> Result<()> {
        self.0.borrow_mut().remove(k);
        Ok(())
    }
}
struct Auth;
impl Authenticator for Auth {
    fn exchange(
        &mut self,
        _: &RuntimeAdmission,
        _: &Binding,
        _: &str,
        _: &dyn Fn() -> bool,
    ) -> Result<oauth2::basic::BasicTokenResponse> {
        serde_json::from_str(r#"{"access_token":"SYNTHETIC-ACCESS","refresh_token":"SYNTHETIC-REFRESH","token_type":"Bearer","scope":"daily"}"#).map_err(|_|Error::new("FIXTURE"))
    }
    fn acknowledge(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<()> {
        Ok(())
    }
}
struct Pages;
impl Transport for Pages {
    fn page(&mut self, r: PageRequest<'_>, _: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        let f: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura.json"))
                .unwrap();
        Ok(serde_json::to_vec(&f[r.collection.label()]).unwrap())
    }
}
fn window() -> Window {
    Window {
        start_day: "2026-11-06".into(),
        end_day: "2026-11-12".into(),
        last_completed_vendor_day: "2026-11-12".into(),
    }
}
#[test]
#[ignore = "requires specifically bound isolated desktop and owner of both window lifetimes"]
fn regular_three_window_owner(){
    use ptds_cli::{connect_service::{NativeClock,NativeIds},oura_credentials::namespace};
    use std::{fs,io::Write,process::{Command,Stdio},time::{Duration,Instant}};
    let runtime=PathBuf::from(std::env::var_os("PTDS_REGULAR_TEST_RUNTIME").unwrap()).canonicalize().unwrap();
    let root=PathBuf::from(std::env::var_os("PTDS_REGULAR_TEST_SPACE").unwrap());
    assert_eq!(root.parent(),Some(runtime.as_path()));
    let dest=PathBuf::from(std::env::var_os("PTDS_REGULAR_TEST_OUTPUT").unwrap()).canonicalize().unwrap();
    assert!(dest.starts_with(runtime.join("native")));
    let exe=dest.join("PTDSConnect.app/Contents/MacOS/ptds-desktop").canonicalize().unwrap();
    assert!(exe.starts_with(&dest));
    fs::create_dir(&root).unwrap();
    for name in ["spaces","fixtures","exports","backups"] {fs::create_dir(root.join(name)).unwrap()}
    fs::copy(runtime.join("ocr-test/device.png"),root.join("device.png")).unwrap();
    fs::copy(runtime.parent().unwrap().join("measurements.csv"),root.join("measurements.csv")).unwrap();
    let pk=unhex("363be23ecaed2cada6b2b6ea66656ed83af34fe6095e5a15815c44ffaa7494d0").unwrap();
    let installation="d".repeat(32);
    let clk=NativeClock::default();let ids=NativeIds;
    let base=RuntimeAdmission::engineering(include_bytes!("../../../resources/connect/release-profile-v1.json"),&pk,&installation,ptds_app::connect_contract::unix(&clk).unwrap()).unwrap();
    let scope=HostStorageScope::connect_synthetic(&root).unwrap();let target=scope.target("spaces","local-assets").unwrap();
    let mut vault=MemoryVault::default();
    vault.save(&namespace(root.to_str().unwrap(),"INSTALLATION","ID"),&Secret::new(installation.into_bytes()).unwrap()).unwrap();
    let mut setup=ConnectService::create(scope.clone(),&target,base.clone(),&mut vault,&mut Yes,&ids,&clk).unwrap();
    setup.authorize(&mut Auth,&mut vault,&ids,&clk,&||false).unwrap();setup.close().unwrap();
    let mut prior=None;
    for phase in ["first","offline-reopen"] {
        let mut app=Command::new(&exe).env_clear().env("PATH","/usr/bin:/bin").env("TMPDIR",&dest).env("PTDS_CONNECT_RUNTIME_ROOT",&root)
            .stdin(Stdio::piped()).stdout(fs::File::create(dest.join(format!("{phase}.log"))).unwrap())
            .stderr(fs::File::create(dest.join(format!("{phase}.err"))).unwrap()).spawn().unwrap();
        {let mut pipe=app.stdin.take().unwrap();serde_json::to_writer(&mut pipe,&*vault.0.borrow()).unwrap();pipe.flush().unwrap();}
        fs::write(dest.join(format!("{phase}.pid")),app.id().to_string()).unwrap();
        let until=Instant::now()+Duration::from_secs(210);
        loop {
            if let Some(status)=app.try_wait().unwrap(){assert_eq!(status.code(),Some(0));break}
            if Instant::now()>until{let _=app.kill();let _=app.wait();panic!("owned window exceeded deadline")}
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut reopened=ConnectService::open(scope.clone(),&target,base.clone(),&mut vault,&ids,&clk).unwrap();
        let result=reopened.query(&clk).unwrap();
        assert_eq!(result["result"]["state"],"COMMITTED");
        let id=result["result"]["request_id"].as_str().unwrap().to_owned();
        if let Some(expected)=&prior {assert_eq!(expected,&id)} else {prior=Some(id)}
        assert_eq!(reopened.history(&clk).unwrap()["total"],"6");
        reopened.close().unwrap();
        println!("verified {phase} last provider request {:?}, six persisted observations",prior);
    }
}

#[test]
#[ignore = "Prepares one explicitly bound public synthetic demonstration space"]
fn regular_desktop_demo_seed() {
    use ptds_app::commands::Session;
    use ptds_cli::{connect_service::{NativeClock, NativeIds}, oura_credentials::namespace};
    use ptds_sqlite::{Store, encryption::DataKey};
    let root = PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap()).canonicalize().unwrap();
    let standing=root.ends_with("regular-standing-sync-r01/runtime/native-demo");
    assert!(standing || root.ends_with("regular-desktop-journey-r01/runtime/native-demo") || root.ends_with("regular-continuous-sync-r01/runtime/native-demo"));
    let scope = HostStorageScope::connect_synthetic(&root).unwrap();
    let path = scope.target("spaces", "local-assets").unwrap();
    assert!(!path.exists() && !root.join("fixture-binding.json").exists());
    let ids = NativeIds;
    let clock = NativeClock::default();
    let installation = "d".repeat(32);
    let (key,raw):(&str,&[u8])=if standing {
        ("bed7d2ab668da3efad613998f06f7abf7875f3a6b7677a9f3ce947d77d7760a6",include_bytes!("../../../tests/fixtures/connect/standing-synthetic-v1.json"))
    } else {("363be23ecaed2cada6b2b6ea66656ed83af34fe6095e5a15815c44ffaa7494d0",include_bytes!("../../../resources/connect/release-profile-v1.json"))};
    let admission=RuntimeAdmission::engineering(raw,&unhex(key).unwrap(),&installation,ptds_app::connect_contract::unix(&clock).unwrap()).unwrap();
    let session = Session::new_in_branch(ids.next().unwrap(), ids.next().unwrap(), ids.next().unwrap(), 1, &ids).unwrap();
    let mut create = session.prepare_profile_action("CREATE_SPACE", serde_json::json!({"target":path}),
        &admission.profile(), &mut Yes, &ids, &clock).unwrap();
    let key = DataKey::local(vec![32; 32]).unwrap();
    let mut store = Store::create_admitted(scope.clone().with_runtime(&admission, &clock).unwrap(),
        &path, &ids, &key, &session, &mut create, &clock).unwrap();
    let active = store.session(&ids).unwrap();
    store.activate_connect(&active, &admission, &clock).unwrap();
    store.close().unwrap();
    let mut vault = MemoryVault::default();
    let data_slot = namespace(path.to_str().unwrap(), "LOCAL_SPACE", "DATA_KEY");
    vault.save(&data_slot, &Secret::new(vec![32; 32]).unwrap()).unwrap();
    let mut service = ConnectService::open(scope, &path, admission, &mut vault, &ids, &clock).unwrap();
    service.authorize(&mut Auth, &mut vault, &ids, &clock, &|| false).unwrap();
    service.close().unwrap();
    // Only public fixture binding metadata leaves this process. The launcher
    // supplies the same literal mock values used by Auth over a private pipe.
    let slots = vault.0.borrow();
    let (slot, bytes) = slots.iter().find(|(k, _)| *k != &data_slot).unwrap();
    let mut binding: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    let fields = binding.as_object_mut().unwrap();
    assert_eq!(fields.remove("access").unwrap(), "SYNTHETIC-ACCESS");
    assert_eq!(fields.remove("refresh").unwrap(), "SYNTHETIC-REFRESH");
    assert_eq!(slots.len(), 2);
    std::fs::write(root.join("fixture-binding.json"), serde_json::to_vec(&serde_json::json!({
        "format":"PTDS-PUBLIC-DESKTOP-FIXTURE/1","slot":slot,"binding":binding
    })).unwrap()).unwrap();
}

/// Independent synthetic resource snapshots; day and content originate at the source.
#[test]
fn regular_historical_backfill_and_revision() {
    struct Source { day: &'static str, steps: i64 }
    impl Transport for Source {
        fn page(&mut self, request: PageRequest<'_>, _: &dyn Fn() -> bool) -> Result<Vec<u8>> {
            let json = match request.collection.label() {
                "daily_activity" => serde_json::json!({"data":[{"id":format!("steps-{}",self.day),"day":self.day,
                    "steps":self.steps,"timestamp":format!("{}T12:00:00+00:00",self.day)}],"next_token":null}),
                "sleep" => serde_json::json!({"data":[],"next_token":null}),
                _ => return Err(Error::new("UNEXPECTED_COLLECTION")),
            };
            Ok(serde_json::to_vec(&json).unwrap())
        }
    }
    let root=PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap());
    let scope=HostStorageScope::connect_synthetic(&root).unwrap();
    let target=scope.target("spaces","historical").unwrap();
    let key=unhex(&std::fs::read_to_string(root.join("fixtures/public-key.txt")).unwrap()).unwrap();
    let a=RuntimeAdmission::engineering(include_bytes!("../../../resources/connect/release-profile-v1.json"),&key,&"d".repeat(32),1794528000).unwrap();
    let h=Host(Cell::new(100));
    let mut vault=MemoryVault::default();
    let mut service=ConnectService::create(scope,&target,a,&mut vault,&mut Yes,&h,&h).unwrap();
    service.authorize(&mut Auth,&mut vault,&h,&h,&||false).unwrap();
    let mut source=Source{day:"2026-11-12",steps:12};
    for (day,value) in [("2026-11-12",12),("2026-10-29",29),("2026-10-29",30)] {
        source.day=day;source.steps=value;
        let w=Window{start_day:day.into(),end_day:day.into(),last_completed_vendor_day:"2026-11-12".into()};
        service.check(w.clone(),&mut source,&mut Yes,&h,&h,&||false).unwrap();
        service.save(w,&mut source,&mut Yes,&h,&h,&||false).unwrap();
    }
    let flow=&mut service.flow;
    let old=flow.store.seven_day_trend(&flow.session,Some("2026-10-29"),&h.utc()).unwrap();
    let points=old["points"].as_array().unwrap();
    assert_eq!(points.len(),1);assert_eq!(points[0]["revision"],"2");assert_eq!(points[0]["value"],"30");
    for (rev,val) in [("1","29"),("2","30")] {
        let page=flow.store.observation_page(&flow.session,0,&serde_json::json!({"observation":points[0]["id"],"revision":rev}),false,&h.utc()).unwrap();
        assert_eq!(page["total"],"1");assert_eq!(page["rows"][0]["row"]["value"],val);
    }
    // Exercise today's actual repeat-sync entry on the already confirmed window.
    let key=vault.load(&ptds_cli::oura_credentials::namespace(target.to_str().unwrap(),"LOCAL_SPACE","DATA_KEY")).unwrap();
    let db=rusqlite::Connection::open_with_flags(target.join("space.sqlite3"),rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    db.key(None::<&str>,key.0.as_slice(),false).unwrap();
    let counts=|| db.query_row("SELECT (SELECT count(*) FROM provider_page), (SELECT count(*) FROM provider_version), data_revision FROM space",[],
        |r| Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?))).unwrap();
    let baseline=counts();
    for _ in 0..3 {flow.sync(&mut source,&h,&h,&||false).unwrap();}
    let end=counts();
    println!("same input across 3 repeat syncs: pages/versions/data_revision {baseline:?} -> {end:?}");
    assert_eq!(baseline.1,end.1);
    drop(db);
    service.close().unwrap();
}

#[test]
fn seven_day_device_repeat_keeps_zero_missing_and_source() {
    use ptds_cli::connect_service::NativeIds;
    struct DeviceWeek { reads: usize }
    impl Transport for DeviceWeek {
        fn page(&mut self, request: PageRequest<'_>, _: &dyn Fn() -> bool) -> Result<Vec<u8>> {
            self.reads += 1;
            let mut rows = Vec::new();
            if request.collection.label() == "daily_activity" {
                for (day, steps) in [(6, 6400), (8, 0), (9, 875), (11, 4200), (12, 999)] {
                    let date = format!("2026-11-{day:02}");
                    rows.push(serde_json::json!({"id":format!("fixture-step-{day}"),"day":date,
                        "steps":steps,"timestamp":format!("{date}T15:00:00+08:00")}));
                }
            }
            Ok(serde_json::to_vec(&serde_json::json!({"data":rows,"next_token":null})).unwrap())
        }
    }

    let root = PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap());
    let scope = HostStorageScope::connect_synthetic(&root).unwrap();
    let target = scope.target("spaces","device-week").unwrap();
    let public = unhex(&std::fs::read_to_string(root.join("fixtures/public-key.txt")).unwrap()).unwrap();
    let admission = RuntimeAdmission::engineering(include_bytes!("../../../resources/connect/release-profile-v1.json"),
        &public,&"d".repeat(32),1794528000).unwrap();
    let clock = Host(Cell::new(100));
    let ids = NativeIds;
    let mut vault = MemoryVault::default();
    let mut service = ConnectService::create(scope.clone(),&target,admission.clone(),&mut vault,&mut Yes,&ids,&clock).unwrap();
    service.authorize(&mut Auth,&mut vault,&ids,&clock,&||false).unwrap();
    let mut device = DeviceWeek{reads:0};
    service.check(window(),&mut device,&mut Yes,&ids,&clock,&||false).unwrap();
    let saved = service.save(window(),&mut device,&mut Yes,&ids,&clock,&||false).unwrap();
    let request = saved["result"]["request_id"].as_str().unwrap().to_owned();
    let chart = |service:&mut ConnectService| service.flow.store
        .seven_day_trend(&service.flow.session,Some("2026-11-12"),&clock.utc()).unwrap();
    let first = chart(&mut service);
    let days = first["days"].as_array().unwrap();
    assert_eq!(days.len(),7);
    let points = first["points"].as_array().unwrap();
    assert_eq!(points.len(),5);
    let missing:Vec<_> = days.iter().filter(|day| !points.iter().any(|p| p["day"]==**day)).collect();
    assert_eq!(serde_json::json!(missing),serde_json::json!(["2026-11-07","2026-11-10"]));
    let zero = points.iter().find(|p| p["day"]=="2026-11-08").unwrap();
    assert_eq!(zero["value"],"0"); assert_eq!(zero["state"],"EXACT");
    let row = &service.flow.store.observation_page(&service.flow.session,0,
        &serde_json::json!({"observation":zero["id"],"revision":zero["revision"]}),false,&clock.utc()).unwrap()["rows"][0];
    assert_eq!(row["row"]["value"],"0"); assert_eq!(row["observation_id"],zero["id"]);
    let prior_reads = device.reads;
    service.flow.sync(&mut device,&ids,&clock,&||false).unwrap();
    assert!(device.reads>prior_reads);
    let second = chart(&mut service);
    assert_eq!(first["points"],second["points"]);
    let receipt = service.flow.store.request_status(&service.flow.session,&request,&clock.utc()).unwrap();
    assert_eq!(receipt["state"],"COMMITTED");
    service.close().unwrap();
    let mut opened = ConnectService::open(scope,&target,admission,&mut vault,&ids,&clock).unwrap();
    assert_eq!(chart(&mut opened)["points"],first["points"]);
    assert_eq!(opened.flow.store.request_status(&opened.flow.session,&request,&clock.utc()).unwrap()["state"],"COMMITTED");
    opened.close().unwrap();
    println!("DEVICE_WEEK_REPLAY five saved days, genuine zero on Nov 8, missing Nov 7 and 10, repeat unchanged, same original after reopen, ID and revision point back; fixture only");
}

#[test]
fn personal_nodes_share_only_software_settings() {
    use ptds_cli::connect_service::NativeIds;
    use std::fs;
    struct Person(&'static str);
    impl Authenticator for Person {
        fn exchange(&mut self, _: &RuntimeAdmission, _: &Binding, _: &str, _: &dyn Fn()->bool)
            ->Result<oauth2::basic::BasicTokenResponse> {
            serde_json::from_value(serde_json::json!({
                "access_token":format!("SYNTHETIC-ACCESS-{}",self.0),
                "refresh_token":format!("SYNTHETIC-REFRESH-{}",self.0),
                "token_type":"Bearer","scope":"daily"
            })).map_err(|_|Error::new("FIXTURE"))
        }
        fn refresh(&mut self,_:&RuntimeAdmission,_:&Binding,_:&str,_:&Secret,_:&dyn Fn()->bool)
            ->Result<oauth2::basic::BasicTokenResponse> {
            panic!("a foreign vault must be rejected before reaching the token endpoint")
        }
        fn acknowledge(&mut self,_:&str,_:&dyn Fn()->bool)->Result<()> {Ok(())}
    }
    let root=PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap());
    let bytes=include_bytes!("../../../resources/connect/release-profile-v1.json");
    let public=unhex("363be23ecaed2cada6b2b6ea66656ed83af34fe6095e5a15815c44ffaa7494d0").unwrap();
    let ids=NativeIds;
    let clock=Host(Cell::new(0));
    let make=|name:&'static str,installation:String|{
        let home=root.join(name);
        fs::create_dir(&home).unwrap();
        for dir in ["spaces","exports","backups","fixtures"] {fs::create_dir(home.join(dir)).unwrap();}
        let base=RuntimeAdmission::engineering(bytes,&public,&installation,1794528000).unwrap();
        let scope=HostStorageScope::connect_synthetic(&home).unwrap();
        let target=scope.target("spaces","local-assets").unwrap();
        let mut vault=MemoryVault::default();
        let mut service=ConnectService::create(scope.clone(),&target,base.clone(),&mut vault,&mut Yes,&ids,&clock).unwrap();
        service.authorize(&mut Person(name),&mut vault,&ids,&clock,&||false).unwrap();
        service.check(window(),&mut Pages,&mut Yes,&ids,&clock,&||false).unwrap();
        let result=service.save(window(),&mut Pages,&mut Yes,&ids,&clock,&||false).unwrap();
        let owner=service.flow.session.context().unwrap().principal.clone();
        let request=result["result"]["request_id"].as_str().unwrap().to_owned();
        service.close().unwrap();
        (scope,target,base,vault,owner,request)
    };
    let (sa,pa,a,mut va,owner_a,ra)=make("node-a","a".repeat(32));
    let (sb,pb,b,mut vb,owner_b,rb)=make("node-b","b".repeat(32));
    assert_eq!(a.file_digest(),b.file_digest());
    assert_ne!(a.installation(),b.installation());
    assert_ne!(owner_a,owner_b);
    assert_ne!(ra,rb);
    let slots_a:Vec<_>=va.0.borrow().keys().cloned().collect();
    assert!(!slots_a.is_empty());
    for slot in slots_a {assert_eq!(vb.load(&slot).err().unwrap().code,"CREDENTIAL_MISSING");}
    assert!(ConnectService::open(sa.clone(),&pa,a.clone(),&mut vb,&ids,&clock).is_err());
    assert!(ConnectService::open(sb.clone(),&pa,b.clone(),&mut vb,&ids,&clock).is_err());
    let mut a_session=ConnectService::open(sa.clone(),&pa,a.clone(),&mut va,&ids,&clock).unwrap();
    let refresh=a_session.refresh(&mut Person("unreachable"),&mut vb,&ids,&clock,&||false);
    assert!(refresh.is_err(), "foreign vault cannot refresh this account");
    a_session.close().unwrap();
    for (scope,path,base,vault,own,foreign) in [(sa,pa,a,&mut va,ra.clone(),rb.clone()),(sb,pb,b,&mut vb,rb,ra)] {
        let mut live=ConnectService::open(scope,&path,base,vault,&ids,&clock).unwrap();
        let flow=&mut live.flow;
        assert_eq!(flow.store.request_status(&flow.session,&own,&clock.utc()).unwrap()["state"],"COMMITTED");
        let other=flow.store.request_status(&flow.session,&foreign,&clock.utc()).unwrap();
        assert_eq!(other["state"],"ABSENT_CONFIRMED");
        live.close().unwrap();
    }
}


#[test]
fn regular_three_sources_share_one_encrypted_store() {
    let root=PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap());
    let scope=HostStorageScope::connect_synthetic(&root).unwrap();
    let target=scope.target("spaces","three-sources").unwrap();
    let key=unhex(&std::fs::read_to_string(root.join("fixtures/public-key.txt")).unwrap()).unwrap();
    let a=RuntimeAdmission::engineering(&std::fs::read(root.join("fixtures/release.json")).unwrap(),&key,&"d".repeat(32),1794528000).unwrap();
    let h=Host(Cell::new(100));
    let mut vault=MemoryVault::default();
    let mut service=ConnectService::create(scope.clone(),&target,a.clone(),&mut vault,&mut Yes,&h,&h).unwrap();
    service.authorize(&mut Auth,&mut vault,&h,&h,&||false).unwrap();
    let checked=service.check(window(),&mut Pages,&mut Yes,&h,&h,&||false).unwrap();
    assert_eq!(checked["state"],"CHECKED_NOT_SAVED");
    assert_eq!(service.history(&h).unwrap()["total"],"0");
    let saved=service.save(window(),&mut Pages,&mut Yes,&h,&h,&||false).unwrap();
    assert_eq!(service.query(&h).unwrap()["result"],saved["result"]);
    let provider_request=saved["result"]["request_id"].as_str().unwrap();
    let flow=&mut service.flow;
    let png=std::fs::read(root.join("device.png")).unwrap();
    let extraction=serde_json::from_slice(&std::fs::read(root.join("extraction.json")).unwrap()).unwrap();
    let identity=serde_json::json!({"engine_version":"3.7.0","runtime_identity":"PaddlePaddle-3.3.0","model_identity":"PP-OCRv6_small","config_identity":"cpu"});
    let csv=flow.session.preview(std::fs::read(root.join("measurements.csv")).unwrap(),&h,&h,&||false).unwrap();
    let screen=flow.session.ingest(ptds_app::ocr_mapping::device_screen(png,extraction,&identity).unwrap(),&h,&h).unwrap();
    let mut requests=vec![(provider_request.to_string(),"PROVIDER_API")];
    for (preview,kind) in [(csv,"CSV"),(screen,"IMAGE_OCR")] {
        let mut confirmed=flow.session.prepare_save(&preview,&mut Yes,&h).unwrap();
        let receipt=flow.store.save(&flow.session,&mut confirmed,&h,&||false).unwrap();
        requests.push((receipt.request_id,kind));
    }
    service.close().unwrap();
    let mut reopened=ConnectService::open(scope,&target,a,&mut vault,&h,&h).unwrap();
    for (id,kind) in requests {
        let flow=&mut reopened.flow;
        assert_eq!(flow.store.request_status(&flow.session,&id,&h.utc()).unwrap()["state"],"COMMITTED");
        let page=flow.store.observation_page(&flow.session,0,&serde_json::json!({"request":id,"kind":kind}),false,&h.utc()).unwrap();
        assert_eq!(page["total"],"2");
    }
    assert_eq!(reopened.history(&h).unwrap()["total"],"6");
    let flow=&mut reopened.flow;
    for (end,count) in [("2026-01-06",4),("2026-11-12",2)] {
        let trend=flow.store.seven_day_trend(&flow.session,Some(end),&h.utc()).unwrap();
        assert_eq!(trend["points"].as_array().unwrap().len(),count);
    }
    reopened.close().unwrap();
}

#[test]
#[ignore = "Requires registered bounded service launcher"]
fn finite_service_direct_vendor_actual_store_journey() {
    assert_eq!(
        std::env::var("PTDS_CONNECT_SERVICE_TEST").as_deref(),
        Ok("1")
    );
    let root = PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
    for p in ["spaces", "exports", "backups", "fixtures"] {
        std::fs::create_dir_all(root.join(p)).unwrap();
    }
    let raw = std::fs::read(root.join("fixtures/release.json")).unwrap();
    let pk =
        unhex(&std::fs::read_to_string(root.join("fixtures/public-key.txt")).unwrap()).unwrap();
    let a = RuntimeAdmission::engineering(&raw, &pk, &"b".repeat(32), 1794528000).unwrap();
    let h = Host(Cell::new(1000));
    let mut vault = MemoryVault::default();
    let scope = HostStorageScope::connect_synthetic(&root).unwrap();
    let path = scope.target("spaces", "network-flow").unwrap();
    let mut c = ConnectService::create(
        scope.clone(),
        &path,
        a.clone(),
        &mut vault,
        &mut Yes,
        &h,
        &h,
    )
    .unwrap();
    let browser = ptds_cli::connect_auth_transport::SyntheticBrowser {
        admission: a.clone(),
    };
    let auth_vault = MemoryVault::default();
    let mut auth = ptds_cli::connect_auth_transport::AuthClient::new(
        a.clone(),
        Box::new(auth_vault.clone()),
        Box::new(browser),
    )
    .unwrap();
    let authorized = c
        .authorize(&mut auth, &mut vault, &h, &h, &|| false)
        .unwrap();
    assert_eq!(authorized["state"], "AUTHORIZED_NOT_SAVED");
    // Missing server tombstone is UNKNOWN, never ABSENT or an endless retry loop.
    // Retarget only our synthetic local attempt metadata; server is the actual binary.
    let request = authorized["result"]["request_id"].as_str().unwrap();
    assert_eq!(auth.status(request, &|| false).unwrap()["state"], "ACKED");
    let (slot, original) = auth_vault
        .0
        .borrow()
        .iter()
        .find(|(_, v)| {
            serde_json::from_slice::<serde_json::Value>(v)
                .ok()
                .is_some_and(|m| m["state"] == "ACKED")
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .unwrap();
    let mut missing: serde_json::Value = serde_json::from_slice(&original).unwrap();
    missing["attempt"] = serde_json::json!("0".repeat(32));
    auth_vault
        .0
        .borrow_mut()
        .insert(slot.clone(), serde_json::to_vec(&missing).unwrap());
    assert_eq!(
        auth.status(request, &|| false).unwrap()["state"],
        "DELIVERY_UNKNOWN"
    );
    auth_vault.0.borrow_mut().insert(slot, original);

    provider_field_rejections(&mut c, &a, &root, &h);
    let mut pages = c.direct_pages(&vault, &h).unwrap();
    assert_eq!(
        c.check(window(), &mut pages, &mut Yes, &h, &h, &|| false)
            .unwrap()["state"],
        "CHECKED_NOT_SAVED"
    );
    assert_eq!(c.history(&h).unwrap()["rows"].as_array().unwrap().len(), 0);
    let saved = c
        .save(window(), &mut pages, &mut Yes, &h, &h, &|| false)
        .unwrap();
    assert_eq!(saved["state"], "COMMITTED");
    assert_eq!(c.query(&h).unwrap()["result"], saved["result"]);
    assert_eq!(c.history(&h).unwrap()["rows"].as_array().unwrap().len(), 2);
    let refreshed = c.refresh(&mut auth, &mut vault, &h, &h, &|| false).unwrap();
    assert_eq!(refreshed["state"], "AUTHORIZED_NOT_SAVED");
    assert_eq!(c.history(&h).unwrap()["rows"].as_array().unwrap().len(), 2);
    let mut pages = c.direct_pages(&vault, &h).unwrap();
    assert!(
        c.save(window(), &mut pages, &mut Yes, &h, &h, &|| false)
            .is_err()
    );
    let export = scope.target("exports", "network-complete").unwrap();
    assert_eq!(
        ptds_cli::oura_assets::deliver(
            &mut c.flow.store,
            &c.flow.session,
            "EXPORT_JSON",
            &export,
            None,
            &mut Yes,
            &h,
            &h,
            &|| false
        )
        .unwrap()["state"],
        "PUBLISHED"
    );
    let backup = scope.target("backups", "network-backup").unwrap();
    let key = ptds_cli::oura_credentials::synthetic_recovery_key().unwrap();
    assert_eq!(
        ptds_cli::oura_assets::deliver(
            &mut c.flow.store,
            &c.flow.session,
            "BACKUP",
            &backup,
            Some(&key),
            &mut Yes,
            &h,
            &h,
            &|| false
        )
        .unwrap()["state"],
        "PUBLISHED"
    );
    let target = scope.target("spaces", "restored-network").unwrap();
    let restored = c
        .restore(&backup, &target, &mut vault, &mut Yes, &h, &h, &|| false)
        .unwrap();
    assert_eq!(restored["state"], "RESTORED_ISOLATED");
    assert_eq!(restored["data"]["rows"].as_array().unwrap().len(), 2);
    assert_eq!(restored["account_capability_restored"], false);
    c.close().unwrap();
    let mut c = ConnectService::open(scope, &path, a, &mut vault, &h, &h).unwrap();
    assert_eq!(c.history(&h).unwrap()["rows"].as_array().unwrap().len(), 2);
    assert_eq!(c.query(&h).unwrap()["result"], saved["result"]);
    assert!(
        c.save(window(), &mut pages, &mut Yes, &h, &h, &|| false)
            .is_err()
    );
    c.close().unwrap();
    let raw = std::fs::read(root.join("fixtures/release.json")).unwrap();
    let a = RuntimeAdmission::engineering(&raw, &pk, &"c".repeat(32), 1794528000).unwrap();
    let scope = HostStorageScope::connect_synthetic(&root).unwrap();
    let path = scope.target("spaces", "whoop-flow").unwrap();
    let mut c = ConnectService::create(
        scope.clone(),
        &path,
        a.clone(),
        &mut vault,
        &mut Yes,
        &h,
        &h,
    )
    .unwrap();
    let browser = ptds_cli::connect_auth_transport::SyntheticBrowser {
        admission: a.clone(),
    };
    let mut auth = ptds_cli::connect_auth_transport::AuthClient::new(
        a.clone(),
        Box::<MemoryVault>::default(),
        Box::new(browser),
    )
    .unwrap()
    .select_provider("WHOOP")
    .unwrap();
    assert_eq!(
        c.authorize(&mut auth, &mut vault, &h, &h, &|| false)
            .unwrap()["state"],
        "AUTHORIZED_NOT_SAVED"
    );
    assert!(
        c.check(window(), &mut Pages, &mut Yes, &h, &h, &|| false)
            .is_err()
    );
    let mut pages = c.direct_pages(&vault, &h).unwrap();
    assert_eq!(
        c.check(window(), &mut pages, &mut Yes, &h, &h, &|| false)
            .unwrap()["state"],
        "CHECKED_NOT_SAVED"
    );
    assert_eq!(c.history(&h).unwrap()["rows"].as_array().unwrap().len(), 0);
    let whoop_saved = c
        .save(window(), &mut pages, &mut Yes, &h, &h, &|| false)
        .unwrap();
    assert_eq!(whoop_saved["state"], "COMMITTED");
    assert_eq!(c.query(&h).unwrap()["result"], whoop_saved["result"]);
    assert_eq!(c.history(&h).unwrap()["rows"].as_array().unwrap().len(), 2);
    assert_eq!(
        c.check(window(), &mut pages, &mut Yes, &h, &h, &|| false)
            .unwrap()["state"],
        "CHECKED_NOT_SAVED"
    );
    let repeated = c
        .save(window(), &mut pages, &mut Yes, &h, &h, &|| false)
        .unwrap();
    assert_eq!(repeated["state"], "COMMITTED");
    assert_eq!(
        repeated["result"]["receipt"]["observations"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(c.history(&h).unwrap()["rows"].as_array().unwrap().len(), 2);
    assert_eq!(
        c.refresh(&mut auth, &mut vault, &h, &h, &|| false).unwrap()["state"],
        "AUTHORIZED_NOT_SAVED"
    );
    assert_eq!(
        c.reauthorize_same_subject(&mut auth, &mut vault, &h, &h, &|| false)
            .unwrap()["state"],
        "AUTHORIZED_NOT_SAVED"
    );
    let export = scope.target("exports", "whoop-complete").unwrap();
    assert_eq!(
        ptds_cli::oura_assets::deliver(
            &mut c.flow.store,
            &c.flow.session,
            "EXPORT_JSON",
            &export,
            None,
            &mut Yes,
            &h,
            &h,
            &|| false
        )
        .unwrap()["state"],
        "PUBLISHED"
    );
    let data: serde_json::Value =
        serde_json::from_slice(&std::fs::read(export.join("data.json")).unwrap()).unwrap();
    let rows = data["observations"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let mut values: Vec<_> = rows
        .iter()
        .map(|v| v["row"]["canonical_value"].as_str().unwrap())
        .collect();
    values.sort();
    assert_eq!(values, vec!["3600", "3600.25"]);
    for row in rows {
        assert_eq!(row["row"]["nature"], "SYNTHETIC");
        assert_eq!(row["row"]["unit"], "s");
        assert_eq!(
            row["row"]["location"]["location"]["json_pointer"],
            "/records/0"
        );
    }
    assert!(
        data["provider_pages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["provider"] == "WHOOP")
    );
    std::fs::write(
        root.join("provider-journey.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "oura": "CHECK_ZERO_SAVE_COMMITTED_QUERY_REFRESH_EXPORT_BACKUP_RESTORE_REOPEN",
            "whoop_saved": whoop_saved, "whoop_repeat": repeated,
            "whoop_observations": 2, "whoop_values_seconds": values,
            "whoop_nature": "SYNTHETIC", "whoop_locator": "/records/0"
        }))
        .unwrap(),
    )
    .unwrap();
    c.disconnect(&mut auth, &mut vault, &mut Yes, &h, &h, &|| false)
        .unwrap();
    c.close().unwrap();
    let mut c = ConnectService::open(scope, &path, a, &mut vault, &h, &h).unwrap();
    assert_eq!(c.history(&h).unwrap()["rows"].as_array().unwrap().len(), 2);
    let original_request = whoop_saved["result"]["request_id"].as_str().unwrap();
    assert_eq!(
        c.flow
            .store
            .request_status(&c.flow.session, original_request, &h.utc())
            .unwrap(),
        whoop_saved["result"]
    );
    assert!(!c.state()["connected"].as_bool().unwrap());
    c.close().unwrap();
}
#[test]
fn actual_store_check_save_query_reopen_and_export() {
    version8_store_journey(false);
}
#[test]
fn production_shaped_store_preserves_nature_and_isolated_assets() {
    version8_store_journey(true);
}
fn version8_store_journey(production: bool) {
    let root = PathBuf::from(
        std::env::var(if production {
            "PTDS_PRODUCTION_SHAPE_ROOT"
        } else {
            "PTDS_CONNECT_TEST_ROOT"
        })
        .unwrap(),
    );
    // The registered test command binds the exclusive synthetic root; do not reuse a historical task path.
    assert!(root.is_absolute());
    assert_eq!(root.canonicalize().unwrap(), root);
    for p in ["spaces", "exports", "backups", "fixtures"] {
        std::fs::create_dir_all(root.join(p)).unwrap();
    }
    let raw = std::fs::read(root.join("fixtures/release.json")).unwrap();
    let pk =
        unhex(&std::fs::read_to_string(root.join("fixtures/public-key.txt")).unwrap()).unwrap();
    let a = if production {
        RuntimeAdmission::production(&raw, &pk, &"a".repeat(32), 1794528000)
    } else {
        RuntimeAdmission::engineering(&raw, &pk, &"a".repeat(32), 1794528000)
    }
    .unwrap();
    let h = Host(Cell::new(1));
    let mut vault = MemoryVault::default();
    let scope = if production {
        HostStorageScope::connect_production(&root)
    } else {
        HostStorageScope::connect_synthetic(&root)
    }
    .unwrap();
    let path = scope.target("spaces", "flow").unwrap();
    let mut c = ConnectService::create(
        scope.clone(),
        &path,
        a.clone(),
        &mut vault,
        &mut Yes,
        &h,
        &h,
    )
    .unwrap();
    assert_eq!(c.state()["synthetic"], !production);
    c.flow
        .store
        .deactivate_connect(&c.flow.session, &h)
        .unwrap();
    assert_eq!(
        c.flow
            .store
            .connect_token_intent(
                &c.flow.session,
                &h.next().unwrap(),
                &h.next().unwrap(),
                "1",
                "EXCHANGE",
                "OURA",
                &h
            )
            .unwrap_err()
            .code,
        "RUNTIME_ADMISSION_REQUIRED"
    );
    c.flow
        .store
        .activate_connect(&c.flow.session, &a, &h)
        .unwrap();
    assert!(
        c.save(window(), &mut Pages, &mut Yes, &h, &h, &|| false)
            .is_err()
    );
    assert_eq!(
        c.authorize(&mut Auth, &mut vault, &h, &h, &|| false)
            .unwrap()["state"],
        "AUTHORIZED_NOT_SAVED"
    );
    assert!(
        c.save(window(), &mut Pages, &mut Yes, &h, &h, &|| false)
            .is_err()
    );
    assert_eq!(
        c.check(window(), &mut Pages, &mut Yes, &h, &h, &|| false)
            .unwrap()["state"],
        "CHECKED_NOT_SAVED"
    );
    assert_eq!(c.history(&h).unwrap()["rows"].as_array().unwrap().len(), 0);
    let saved = c
        .save(window(), &mut Pages, &mut Yes, &h, &h, &|| false)
        .unwrap();
    assert_eq!(saved["state"], "COMMITTED");
    assert_eq!(saved["result"]["state"], "COMMITTED");
    let receipt = c.query(&h).unwrap();
    assert_eq!(receipt["state"], "COMMITTED");
    assert_eq!(receipt["result"], saved["result"]);
    assert_eq!(c.history(&h).unwrap()["rows"].as_array().unwrap().len(), 2);
    let export = scope.target("exports", "complete").unwrap();
    let v = ptds_cli::oura_assets::deliver(
        &mut c.flow.store,
        &c.flow.session,
        "EXPORT_JSON",
        &export,
        None,
        &mut Yes,
        &h,
        &h,
        &|| false,
    )
    .unwrap();
    assert_eq!(v["state"], "PUBLISHED");
    std::fs::write(
        root.join("export-receipt.json"),
        serde_json::to_vec(&v).unwrap(),
    )
    .unwrap();
    let metadata: serde_json::Value =
        serde_json::from_slice(&std::fs::read(export.join("data.json")).unwrap()).unwrap();
    assert_eq!(
        metadata["space"]["admission"]["nature"],
        if production { "REAL" } else { "SYNTHETIC" }
    );
    assert!(
        metadata["observations"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["row"]["nature"] == if production { "REAL" } else { "SYNTHETIC" })
    );
    assert_eq!(metadata["space"]["schema"], "8");
    assert_eq!(metadata["space"]["policy"], "R02-PROFILE/4");
    let backup = scope.target("backups", "version8").unwrap();
    let key = ptds_cli::oura_credentials::synthetic_recovery_key().unwrap();
    assert_eq!(
        ptds_cli::oura_assets::deliver(
            &mut c.flow.store,
            &c.flow.session,
            "BACKUP",
            &backup,
            Some(&key),
            &mut Yes,
            &h,
            &h,
            &|| false
        )
        .unwrap()["state"],
        "PUBLISHED"
    );
    c.close().unwrap();
    let mut c = ConnectService::open(scope.clone(), &path, a, &mut vault, &h, &h).unwrap();
    let target = scope.target("spaces", "version8-restored").unwrap();
    let restored = c
        .restore_with_key(
            &backup,
            &target,
            &key,
            &mut vault,
            &mut Yes,
            &h,
            &h,
            &|| false,
        )
        .unwrap();
    assert_eq!(restored["state"], "RESTORED_ISOLATED");
    assert_eq!(restored["account_capability_restored"], false);
    assert_eq!(restored["data"]["rows"].as_array().unwrap().len(), 2);

    assert_eq!(c.history(&h).unwrap()["rows"].as_array().unwrap().len(), 2);
    assert_eq!(c.query(&h).unwrap()["result"], receipt["result"]);
    assert!(
        c.save(window(), &mut Pages, &mut Yes, &h, &h, &|| false)
            .is_err()
    );
    c.close().unwrap();
}

#[test]
fn uncertain_auth_is_queried_without_second_exchange_and_ack_is_repeatable() {
    struct Lost {
        exchanges: u32,
        resumes: u32,
        acks: u32,
        lose_ack: bool,
        expire_ack: bool,
    }
    impl Authenticator for Lost {
        fn exchange(
            &mut self,
            _: &RuntimeAdmission,
            _: &Binding,
            _: &str,
            _: &dyn Fn() -> bool,
        ) -> Result<oauth2::basic::BasicTokenResponse> {
            self.exchanges += 1;
            Err(Error::new("DELIVERY_UNKNOWN"))
        }
        fn status(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<serde_json::Value> {
            Ok(serde_json::json!({"state":"DELIVERY_READY"}))
        }
        fn resume(
            &mut self,
            _: &str,
            _: &dyn Fn() -> bool,
        ) -> Result<oauth2::basic::BasicTokenResponse> {
            self.resumes += 1;
            serde_json::from_str(r#"{"access_token":"SYNTHETIC-RECOVERED","refresh_token":"SYNTHETIC-REFRESH","token_type":"Bearer","scope":"daily"}"#).map_err(|_|Error::new("FIXTURE"))
        }
        fn acknowledge(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<()> {
            self.acks += 1;
            if self.expire_ack {
                return Err(Error::new("ATTEMPT_EXPIRED_OR_UNKNOWN"));
            }
            if self.lose_ack {
                self.lose_ack = false;
                Err(Error::new("DELIVERY_UNKNOWN"))
            } else {
                Ok(())
            }
        }
    }
    let root = PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
    for p in ["spaces", "exports", "backups", "fixtures"] {
        std::fs::create_dir_all(root.join(p)).unwrap();
    }
    let raw = std::fs::read(root.join("fixtures/release.json")).unwrap();
    let pk =
        unhex(&std::fs::read_to_string(root.join("fixtures/public-key.txt")).unwrap()).unwrap();
    let a = RuntimeAdmission::engineering(&raw, &pk, &"e".repeat(32), 1794528000).unwrap();
    let h = Host(Cell::new(2000));
    let mut vault = MemoryVault::default();
    let scope = HostStorageScope::connect_synthetic(&root).unwrap();
    let path = scope.target("spaces", "uncertain-auth").unwrap();
    let mut c = ConnectService::create(
        scope.clone(),
        &path,
        a.clone(),
        &mut vault,
        &mut Yes,
        &h,
        &h,
    )
    .unwrap();
    let mut auth = Lost {
        exchanges: 0,
        resumes: 0,
        acks: 0,
        lose_ack: true,
        expire_ack: false,
    };
    assert_eq!(
        c.authorize(&mut auth, &mut vault, &h, &h, &|| false)
            .unwrap_err()
            .code,
        "DELIVERY_UNKNOWN"
    );
    assert_eq!(
        c.authorize(&mut auth, &mut vault, &h, &h, &|| false)
            .unwrap_err()
            .code,
        "QUERY_ORIGINAL_AUTH_FIRST"
    );
    assert_eq!(
        c.query_auth(&mut auth, &mut vault, &h, &|| false).unwrap()["state"],
        "ACK_PENDING"
    );
    let published = c.state()["result"].clone();
    assert_eq!(published["state"], "PUBLISHED");
    assert_eq!(
        c.query_auth(&mut auth, &mut vault, &h, &|| false).unwrap()["result"],
        published
    );
    assert_eq!((auth.exchanges, auth.resumes, auth.acks), (1, 1, 2));
    assert!(!c.auth_query_pending());
    assert_eq!(c.history(&h).unwrap()["rows"].as_array().unwrap().len(), 0);
    // A second explicit login has its own intent. Its lost ACK expires remotely;
    // local PUBLISHED remains the same receipt, without asserting remote ACK.
    assert!(
        c.authorize(&mut auth, &mut vault, &h, &h, &|| false)
            .is_err()
    );
    auth.expire_ack = true;
    assert_eq!(
        c.query_auth(&mut auth, &mut vault, &h, &|| false).unwrap()["state"],
        "ACK_PENDING"
    );
    let committed = c.state()["result"].clone();
    let recovered = c.query_auth(&mut auth, &mut vault, &h, &|| false).unwrap();
    assert_eq!(recovered["result"], committed);
    assert_eq!(recovered["service_delivery_ack"], "EXPIRED_OR_UNKNOWN");
    assert!(!c.auth_query_pending());
    assert_eq!(auth.exchanges, 2);
    c.close().unwrap();
    let mut c = ConnectService::open(scope, &path, a, &mut vault, &h, &h).unwrap();
    assert!(c.state()["connected"].as_bool().unwrap());
    assert_eq!(c.history(&h).unwrap()["rows"].as_array().unwrap().len(), 0);
    c.close().unwrap();
}

#[test]
fn failed_recheck_expiry_cancel_and_revision_history_use_current_connect_profile() {
    struct Time(Cell<u64>);
    impl Clock for Time {
        fn millis(&self) -> u64 {
            self.0.get()
        }
        fn utc(&self) -> String {
            "2026-11-13T00:00:00Z".into()
        }
    }
    struct Broken;
    impl Transport for Broken {
        fn page(&mut self, r: PageRequest<'_>, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
            if r.collection == ptds_app::provider_api::Collection::Sleep {
                Err(Error::new("INJECTED_LAST_PAGE"))
            } else {
                Pages.page(r, cancel)
            }
        }
    }
    struct Changed;
    impl Transport for Changed {
        fn page(&mut self, r: PageRequest<'_>, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
            let collection = r.collection;
            let raw = Pages.page(r, cancel)?;
            let mut v: serde_json::Value = serde_json::from_slice(&raw).unwrap();
            if collection == ptds_app::provider_api::Collection::DailyActivity {
                v["data"][0]["steps"] = serde_json::json!(4321);
            }
            Ok(serde_json::to_vec(&v).unwrap())
        }
    }
    let root = PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
    for p in ["spaces", "exports", "backups", "fixtures"] {
        std::fs::create_dir_all(root.join(p)).unwrap();
    }
    let raw = std::fs::read(root.join("fixtures/release.json")).unwrap();
    let pk =
        unhex(&std::fs::read_to_string(root.join("fixtures/public-key.txt")).unwrap()).unwrap();
    let a = RuntimeAdmission::engineering(&raw, &pk, &"f".repeat(32), 1794528000).unwrap();
    let h = Host(Cell::new(4000));
    let clock = Time(Cell::new(1));
    let mut vault = MemoryVault::default();
    let scope = HostStorageScope::connect_synthetic(&root).unwrap();
    let path = scope.target("spaces", "failures").unwrap();
    let mut c = ConnectService::create(
        scope.clone(),
        &path,
        a.clone(),
        &mut vault,
        &mut Yes,
        &h,
        &clock,
    )
    .unwrap();
    c.authorize(&mut Auth, &mut vault, &h, &clock, &|| false)
        .unwrap();
    c.check(window(), &mut Pages, &mut Yes, &h, &clock, &|| false)
        .unwrap();
    assert_eq!(
        c.check(window(), &mut Broken, &mut Yes, &h, &clock, &|| false)
            .unwrap_err()
            .code,
        "INJECTED_LAST_PAGE"
    );
    assert!(
        c.save(window(), &mut Pages, &mut Yes, &h, &clock, &|| false)
            .is_err()
    );
    assert_eq!(
        c.history(&clock).unwrap()["rows"].as_array().unwrap().len(),
        0
    );
    c.check(window(), &mut Pages, &mut Yes, &h, &clock, &|| false)
        .unwrap();
    clock.0.set(600001);
    assert!(
        c.save(window(), &mut Pages, &mut Yes, &h, &clock, &|| false)
            .is_err()
    );
    assert_eq!(
        c.history(&clock).unwrap()["rows"].as_array().unwrap().len(),
        0
    );
    c.check(window(), &mut Pages, &mut Yes, &h, &clock, &|| false)
        .unwrap();
    c.cancel(&clock).unwrap();
    assert!(
        c.save(window(), &mut Pages, &mut Yes, &h, &clock, &|| false)
            .is_err()
    );
    c.check(window(), &mut Pages, &mut Yes, &h, &clock, &|| false)
        .unwrap();
    assert!(
        c.save(window(), &mut Broken, &mut Yes, &h, &clock, &|| false)
            .is_err()
    );
    assert_eq!(
        c.history(&clock).unwrap()["rows"].as_array().unwrap().len(),
        0
    );
    for n in 0..4 {
        let transport: &mut dyn Transport = if n == 2 { &mut Changed } else { &mut Pages };
        c.check(window(), transport, &mut Yes, &h, &clock, &|| false)
            .unwrap();
        let result = c
            .save(window(), transport, &mut Yes, &h, &clock, &|| false)
            .unwrap();
        let receipt = result["result"]["receipt"].clone();
        assert_eq!(result["state"], "COMMITTED");
        assert_eq!(
            receipt["observations"].as_array().unwrap().len(),
            if n == 0 {
                2
            } else if n == 1 {
                0
            } else {
                1
            }
        );
        assert_eq!(c.query(&clock).unwrap()["result"], result["result"]);
    }
    let history = c.history(&clock).unwrap();
    assert_eq!(history["rows"].as_array().unwrap().len(), 4);
    let steps = history["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["row"]["metric_id"] == "ACTIVITY.STEPS")
        .collect::<Vec<_>>();
    assert_eq!(steps.len(), 3);
    assert_eq!(
        steps
            .iter()
            .map(|v| v["row"]["value"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["1234", "4321", "1234"]
    );
    c.pause(&mut Yes, &h, &clock).unwrap();
    assert!(
        c.save(window(), &mut Pages, &mut Yes, &h, &clock, &|| false)
            .is_err()
    );
    c.close().unwrap();
    let mut c =
        ConnectService::open(scope.clone(), &path, a.clone(), &mut vault, &h, &clock).unwrap();
    assert_eq!(
        c.history(&clock).unwrap()["rows"].as_array().unwrap().len(),
        4
    );
    assert!(
        c.save(window(), &mut Pages, &mut Yes, &h, &clock, &|| false)
            .is_err()
    );
    c.close().unwrap();
    struct Expired;
    impl Clock for Expired {
        fn millis(&self) -> u64 {
            1
        }
        fn utc(&self) -> String {
            "2029-11-13T00:00:00Z".into()
        }
    }
    // No authentication service is running in this test. Expired new-access
    // configuration cannot deny local history, authorized export or isolated restore.
    let mut c = ConnectService::open(scope.clone(), &path, a, &mut vault, &h, &Expired).unwrap();
    assert_eq!(
        c.history(&Expired).unwrap()["rows"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert!(
        c.check(window(), &mut Pages, &mut Yes, &h, &Expired, &|| false)
            .is_err()
    );
    let export = scope.target("exports", "offline-expired").unwrap();
    assert_eq!(
        ptds_cli::oura_assets::deliver(
            &mut c.flow.store,
            &c.flow.session,
            "EXPORT_JSON",
            &export,
            None,
            &mut Yes,
            &h,
            &Expired,
            &|| false
        )
        .unwrap()["state"],
        "PUBLISHED"
    );
    let backup = scope.target("backups", "offline-expired").unwrap();
    let key = ptds_cli::oura_credentials::synthetic_recovery_key().unwrap();
    assert_eq!(
        ptds_cli::oura_assets::deliver(
            &mut c.flow.store,
            &c.flow.session,
            "BACKUP",
            &backup,
            Some(&key),
            &mut Yes,
            &h,
            &Expired,
            &|| false
        )
        .unwrap()["state"],
        "PUBLISHED"
    );
    let target = scope.target("spaces", "offline-restored").unwrap();
    let restored = c
        .restore(
            &backup,
            &target,
            &mut vault,
            &mut Yes,
            &h,
            &Expired,
            &|| false,
        )
        .unwrap();
    assert_eq!(restored["data"]["rows"].as_array().unwrap().len(), 4);
    assert_eq!(restored["account_capability_restored"], false);
    c.close().unwrap();
}

// D048: published TOKEN followed by a failed audited readback must recover its binding.
#[test]
fn audit_published_auth_reply_failure_recovers_current_connection() {
    let root = PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
    for n in ["spaces", "exports", "backups", "fixtures"] {
        std::fs::create_dir_all(root.join(n)).unwrap();
    }
    let raw = std::fs::read(root.join("fixtures/release.json")).unwrap();
    let pk =
        unhex(&std::fs::read_to_string(root.join("fixtures/public-key.txt")).unwrap()).unwrap();
    let a = RuntimeAdmission::engineering(&raw, &pk, &"8".repeat(32), 1794528000).unwrap();
    let h = Host(Cell::new(70000));
    let mut vault = MemoryVault::default();
    let scope = HostStorageScope::connect_synthetic(&root).unwrap();
    let path = scope.target("spaces", "post-publication-recovery").unwrap();
    let mut c = ConnectService::create(
        scope.clone(),
        &path,
        a.clone(),
        &mut vault,
        &mut Yes,
        &h,
        &h,
    )
    .unwrap();
    let key = vault
        .load(&ptds_cli::oura_credentials::namespace(
            path.to_str().unwrap(),
            "LOCAL_SPACE",
            "DATA_KEY",
        ))
        .unwrap();
    let fault = rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
    fault.key(None::<&str>, key.0.as_slice(), false).unwrap();
    fault.execute_batch("CREATE TRIGGER ir48_reply_fault BEFORE INSERT ON access_event WHEN NEW.operation='REQUEST_STATUS' AND EXISTS(SELECT 1 FROM job WHERE job_id=NEW.scope AND kind='PROVIDER_TOKEN' AND state='PUBLISHED') BEGIN SELECT RAISE(ABORT,'SYNTHETIC_PUBLISHED_REPLY_FAILURE'); END;").unwrap();
    let result = c.authorize(&mut Auth, &mut vault, &h, &h, &|| false);
    assert_eq!(result.unwrap_err().code, "AUDIT_UNAVAILABLE");
    let persisted: i64 = fault
        .query_row(
            "SELECT count(*) FROM job WHERE kind='PROVIDER_TOKEN' AND state='PUBLISHED'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(persisted, 1);
    fault
        .execute_batch("DROP TRIGGER ir48_reply_fault;")
        .unwrap();
    fault.close().unwrap();
    let recovered = c.query_auth(&mut Auth, &mut vault, &h, &|| false).unwrap();
    let check = c.check(window(), &mut Pages, &mut Yes, &h, &h, &|| false);
    let check_error = check.as_ref().err().map(|e| e.code.to_string());
    let connected = recovered["connected"].as_bool().unwrap();
    let observed_state = recovered["state"].clone();
    let same_receipt_state = recovered["result"]["state"].clone();
    c.close().unwrap();
    let mut reopened = ConnectService::open(scope, &path, a, &mut vault, &h, &h).unwrap();
    let reopen_connected = reopened.state()["connected"].as_bool().unwrap();
    let reopen_check = reopened
        .check(window(), &mut Pages, &mut Yes, &h, &h, &|| false)
        .is_ok();
    reopened.close().unwrap();
    println!(
        "IR48_AUTH_RECOVERY {}",
        serde_json::json!({"published_count":persisted,"query_state":observed_state,"query_receipt":same_receipt_state,"same_session_connected":connected,"same_session_check_error":check_error,"reopen_connected":reopen_connected,"reopen_check":reopen_check})
    );
    assert!(
        connected && check.is_ok(),
        "successful original auth recovery must install its verified current connection, not claim authorized while disconnected"
    );
}

#[test]
fn published_recovery_requires_audit_current_credentials_and_ack_without_reexchange() {
    struct CountAuth {
        exchanges: usize,
        acks: usize,
        cancel_ack: bool,
    }
    impl Authenticator for CountAuth {
        fn exchange(
            &mut self,
            a: &RuntimeAdmission,
            b: &Binding,
            r: &str,
            c: &dyn Fn() -> bool,
        ) -> Result<oauth2::basic::BasicTokenResponse> {
            self.exchanges += 1;
            Auth.exchange(a, b, r, c)
        }
        fn acknowledge(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<()> {
            self.acks += 1;
            if self.cancel_ack {
                Err(Error::new("CANCELLED"))
            } else {
                Ok(())
            }
        }
    }
    let root = PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
    for n in ["spaces", "exports", "backups", "fixtures"] {
        std::fs::create_dir_all(root.join(n)).unwrap();
    }
    let raw = std::fs::read(root.join("fixtures/release.json")).unwrap();
    let pk =
        unhex(&std::fs::read_to_string(root.join("fixtures/public-key.txt")).unwrap()).unwrap();
    for mode in [
        "audit",
        "missing",
        "foreign-branch",
        "stale-generation",
        "ack-cancel",
    ] {
        let a = RuntimeAdmission::engineering(&raw, &pk, &"9".repeat(32), 1794528000).unwrap();
        let h = Host(Cell::new(80000));
        let mut vault = MemoryVault::default();
        let scope = HostStorageScope::connect_synthetic(&root).unwrap();
        let path = scope.target("spaces", &format!("recovery-{mode}")).unwrap();
        let mut c = ConnectService::create(scope, &path, a, &mut vault, &mut Yes, &h, &h).unwrap();
        let key = vault
            .load(&ptds_cli::oura_credentials::namespace(
                path.to_str().unwrap(),
                "LOCAL_SPACE",
                "DATA_KEY",
            ))
            .unwrap();
        let fault = rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
        fault.key(None::<&str>, key.0.as_slice(), false).unwrap();
        fault.execute_batch("CREATE TRIGGER reply_fault BEFORE INSERT ON access_event WHEN NEW.operation='REQUEST_STATUS' AND EXISTS(SELECT 1 FROM job WHERE job_id=NEW.scope AND kind='PROVIDER_TOKEN' AND state='PUBLISHED') BEGIN SELECT RAISE(ABORT,'SYNTHETIC_REPLY_FAILURE'); END;").unwrap();
        let mut auth = CountAuth {
            exchanges: 0,
            acks: 0,
            cancel_ack: false,
        };
        assert_eq!(
            c.authorize(&mut auth, &mut vault, &h, &h, &|| false)
                .unwrap_err()
                .code,
            "AUDIT_UNAVAILABLE"
        );
        assert_eq!(auth.exchanges, 1);
        assert_eq!(auth.acks, 0);
        if mode == "audit" {
            assert_eq!(
                c.query_auth(&mut auth, &mut vault, &h, &|| false)
                    .unwrap_err()
                    .code,
                "AUDIT_UNAVAILABLE"
            );
            assert_eq!(auth.acks, 0);
            assert_eq!(c.state()["connected"], false);
            assert!(c.auth_query_pending());
        }
        fault.execute_batch("DROP TRIGGER reply_fault;").unwrap();
        let saved = vault.0.borrow().clone();
        let slot = saved
            .iter()
            .find(|(_, bytes)| {
                serde_json::from_slice::<serde_json::Value>(bytes)
                    .is_ok_and(|v| v["format"] == "PTDS-OURA-CREDENTIAL/2")
            })
            .unwrap()
            .0
            .clone();
        if mode == "missing" {
            vault.0.borrow_mut().remove(&slot);
        }
        if ["foreign-branch", "stale-generation"].contains(&mode) {
            let mut record: serde_json::Value = serde_json::from_slice(&saved[&slot]).unwrap();
            if mode == "foreign-branch" {
                record["authority"]["branch"] = serde_json::json!("f".repeat(32));
            } else {
                record["generation"] = serde_json::json!("2");
            }
            vault
                .0
                .borrow_mut()
                .insert(slot, serde_json::to_vec(&record).unwrap());
        }
        if mode == "ack-cancel" {
            auth.cancel_ack = true;
        }
        if mode != "audit" {
            let err = c
                .query_auth(&mut auth, &mut vault, &h, &|| false)
                .unwrap_err();
            let expected = match mode {
                "missing" => "CREDENTIAL_MISSING",
                "ack-cancel" => "CANCELLED",
                _ => "REAUTHORIZE_REQUIRED",
            };
            assert_eq!(err.code, expected);
            assert_eq!(c.state()["connected"], false);
            assert!(c.auth_query_pending());
        }
        *vault.0.borrow_mut() = saved;
        auth.cancel_ack = false;
        let recovered = c.query_auth(&mut auth, &mut vault, &h, &|| false).unwrap();
        assert_eq!(recovered["state"], "AUTHORIZED_NOT_SAVED");
        assert_eq!(recovered["connected"], true);
        assert_eq!(recovered["result"]["state"], "PUBLISHED");
        assert_eq!(auth.exchanges, 1);
        assert_eq!(auth.acks, if mode == "ack-cancel" { 2 } else { 1 });
        assert_eq!(c.history(&h).unwrap()["rows"].as_array().unwrap().len(), 0);
        c.check(window(), &mut Pages, &mut Yes, &h, &h, &|| false)
            .unwrap();
        let count: i64 = fault
            .query_row(
                "SELECT count(*) FROM job WHERE kind='PROVIDER_TOKEN'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
        fault.close().unwrap();
        c.close().unwrap();
    }
}

// Only invoked by the explicitly registered ignored actual-network journey.
fn provider_field_rejections(
    c: &mut ConnectService,
    a: &RuntimeAdmission,
    root: &std::path::Path,
    h: &Host,
) {
    use ptds_app::provider_api::{Collection, FetchPlan, MAX_PAGE_BYTES, requested_fields};
    use ptds_cli::connect_auth_transport::DirectPages;
    fn health_count() -> u64 {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let text = reqwest::Client::builder()
                    .no_proxy()
                    .build()
                    .unwrap()
                    .get("http://127.0.0.1:18472/test-health-count")
                    .send()
                    .await
                    .unwrap()
                    .text()
                    .await
                    .unwrap();
                serde_json::from_str::<serde_json::Value>(&text).unwrap()["count"]
                    .as_u64()
                    .unwrap()
            })
    }
    assert_eq!(
        requested_fields("OURA", Collection::DailyActivity).unwrap(),
        "id,day,steps,timestamp"
    );
    assert_eq!(
        requested_fields("OURA", Collection::Sleep).unwrap(),
        "id,day,total_sleep_duration,bedtime_start,bedtime_end,type"
    );
    assert_eq!(
        requested_fields("WHOOP", Collection::Sleep).unwrap(),
        "id,day,start,end,sleep_duration_milli"
    );
    let mut results = Vec::new();
    let plan = FetchPlan {
        context: c.flow.session.context().unwrap().clone(),
        connection_id: h.next().unwrap(),
        connection_generation: "1".into(),
        request_id: h.next().unwrap(),
        permission_id: h.next().unwrap(),
        permission_revision: "1".into(),
        window: window(),
        nature: "SYNTHETIC".into(),
        admission_digest: None,
    };
    plan.validate().unwrap();
    for (provider, collection, fields, expected) in [
        (
            "WHOOP",
            Collection::Sleep,
            "id,day,total_sleep_duration,bedtime_start,bedtime_end,type",
            "UNREQUESTED_PROVIDER_FIELD",
        ),
        (
            "OURA",
            Collection::Sleep,
            "id,day,start,end,sleep_duration_milli",
            "UNREQUESTED_PROVIDER_FIELD",
        ),
        (
            "WHOOP",
            Collection::DailyActivity,
            "id,day,steps,timestamp",
            "PROVIDER_NOT_AVAILABLE",
        ),
        (
            "OURA",
            Collection::Sleep,
            "id,day,total_sleep_duration,bedtime_start,bedtime_end,type,extra",
            "UNREQUESTED_PROVIDER_FIELD",
        ),
        (
            "WHOOP",
            Collection::Sleep,
            "id,day,start,end",
            "UNREQUESTED_PROVIDER_FIELD",
        ),
        (
            "WHOOP",
            Collection::Sleep,
            "id,day,start,end,sleep_duration_milli,id",
            "UNREQUESTED_PROVIDER_FIELD",
        ),
        (
            "WHOOP",
            Collection::Sleep,
            "id,day,start,end,sleep_duration_milli&fields=all",
            "UNREQUESTED_PROVIDER_FIELD",
        ),
    ] {
        let before = health_count();
        let mut pages = DirectPages::new(
            a.clone(),
            Secret::new(b"SYNTHETIC-ACCESS".to_vec()).unwrap(),
            provider,
        )
        .unwrap();
        let err = pages
            .page(
                PageRequest {
                    plan: &plan,
                    collection,
                    fields,
                    next_token: None,
                    max_bytes: MAX_PAGE_BYTES,
                },
                &|| false,
            )
            .unwrap_err();
        assert_eq!(err.code, expected);
        assert_eq!(health_count(), before);
        assert_eq!(c.history(h).unwrap()["rows"].as_array().unwrap().len(), 0);
        let status = c
            .flow
            .store
            .request_status(&c.flow.session, &plan.request_id, &h.utc())
            .unwrap();
        assert_eq!(status["state"], "ABSENT_CONFIRMED");
        results.push(serde_json::json!({"provider":provider,"collection":collection,"fields":fields,"code":err.code,"http_delta":0,"rows":0,"request_state":status["state"]}));
    }
    for provider in ["GARMIN", "UNKNOWN", "whoop", "WHOOP/../../OURA"] {
        for collection in [Collection::DailyActivity, Collection::Sleep] {
            assert_eq!(
                requested_fields(provider, collection).unwrap_err().code,
                "PROVIDER_NOT_AVAILABLE"
            );
        }
        let before = health_count();
        let err = DirectPages::new(
            a.clone(),
            Secret::new(b"SYNTHETIC-ACCESS".to_vec()).unwrap(),
            provider,
        )
        .err()
        .unwrap();
        assert_eq!(err.code, "PROVIDER_NOT_AVAILABLE");
        assert_eq!(health_count(), before);
        results.push(serde_json::json!({"provider":provider,"code":err.code,"http_delta":0,"stage":"DIRECT_PAGES_CONSTRUCTOR"}));
    }
    let raw = std::fs::read(root.join("production-fixtures/release.json")).unwrap();
    let pk =
        unhex(&std::fs::read_to_string(root.join("production-fixtures/public-key.txt")).unwrap())
            .unwrap();
    let production = RuntimeAdmission::production(&raw, &pk, &"d".repeat(32), 1794528000).unwrap();
    let before = health_count();
    let err = DirectPages::new(
        production,
        Secret::new(b"FICTIONAL-ONLY-NOT-A-REAL-TOKEN".to_vec()).unwrap(),
        "WHOOP",
    )
    .err()
    .unwrap();
    assert_eq!(err.code, "PROVIDER_NOT_AVAILABLE");
    assert_eq!(health_count(), before);
    results.push(serde_json::json!({"provider":"WHOOP","mode":"PRODUCTION_SHAPE_SYNTHETIC_TEST","code":err.code,"http_delta":0,"stage":"DIRECT_PAGES_CONSTRUCTOR"}));
    std::fs::write(
        root.join("field-rejections.json"),
        serde_json::to_vec_pretty(&results).unwrap(),
    )
    .unwrap();
}

#[test]
fn whoop_v2_wire_uses_scoped_bearer_cursor_and_exact_resource() {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
    use ptds_app::{canonical, whoop::{Measurement, QueryPeriod, Resource, SleepScore}};
    use ptds_cli::connect_auth_transport::DirectPages;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let mut envelope: ptds_app::connect_contract::SignedRelease =
        serde_json::from_slice(include_bytes!("../../../resources/connect/release-profile-v1.json")).unwrap();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    envelope.release.vendor_origin = origin.clone();
    envelope.release.issued_unix = (now - 60).to_string();
    envelope.release.expires_unix = (now + 3600).to_string();
    let key = Ed25519KeyPair::from_seed_unchecked(&[79; 32]).unwrap();
    let data = canonical::bytes(&canonical::value(&envelope.release).unwrap()).unwrap();
    envelope.signature = ptds_app::connect_contract::hex(key.sign(&data).as_ref());
    let admission = RuntimeAdmission::engineering(&serde_json::to_vec(&envelope).unwrap(),
        key.public_key().as_ref(), &"c".repeat(32), now).unwrap();
    let make = |provider: &str| DirectPages::new(admission.clone(),
        Secret::new(b"SYNTHETIC-WHOOP-WIRE".to_vec()).unwrap(), provider).unwrap();
    let pages = make("WHOOP");
    let period = QueryPeriod::new("2026-11-18T00:00:00Z", "2026-11-19T00:00:00Z").unwrap();
    assert_eq!(make("OURA").whoop_v2(Resource::Sleep, 72, &period, &|| false).unwrap_err().code,
        "PROVIDER_NOT_AVAILABLE");
    assert_eq!(pages.whoop_v2(Resource::Cycle, 72, &period, &|| false).unwrap_err().code,
        "PROVIDER_SCOPE_DENIED");
    assert_eq!(pages.whoop_v2(Resource::Sleep, 72, &period, &|| true).unwrap_err().code, "CANCELLED");
    assert_eq!(listener.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    let server = std::thread::spawn(move || {
        let stop = Instant::now() + Duration::from_secs(6);
        for page in 0..2 {
            let mut socket = loop {
                match listener.accept() {
                    Ok((s,_)) => break s,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < stop =>
                        std::thread::sleep(Duration::from_millis(5)),
                    _ => panic!("dedicated listener did not receive expected page")
                }
            };
            socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut reader = BufReader::new(&socket);
            let mut head = String::new();
            reader.read_line(&mut head).unwrap();
            let url = reqwest::Url::parse(&origin).unwrap().join(head.split_whitespace().nth(1).unwrap()).unwrap();
            assert_eq!(url.path(), "/developer/v2/activity/sleep");
            let query: std::collections::HashMap<_,_> = url.query_pairs().collect();
            assert_eq!(query["limit"], "25");
            assert_eq!(query["start"], "2026-11-18T00:00:00Z");
            assert_eq!(query["end"], "2026-11-19T00:00:00Z");
            assert_eq!(query.get("nextToken").map(|s| s.as_ref()), if page == 0 { None } else { Some("a+/=&") });
            let mut auth = false;
            loop {
                head.clear();
                assert!(reader.read_line(&mut head).unwrap() > 0);
                if head == "\r\n" { break; }
                if let Some((k,v))=head.split_once(':') {
                    if k.eq_ignore_ascii_case("Authorization") {auth = v.trim() == "Bearer SYNTHETIC-WHOOP-WIRE";}
                }
            }
            assert!(auth);
            let mut record = serde_json::json!({"id":format!("aa000000-0000-4000-8000-00000000000{page}"),
                "user_id":72,"cycle_id":55,"nap":page==1,"score_state":"PENDING_SCORE",
                "timezone_offset":"+08:00","start":"2026-11-18T16:20:00+08:00",
                "end":"2026-11-18T16:50:00+08:00","updated_at":"2026-11-18T17:00:00+08:00"});
            if page==1 {
                record["score_state"]="SCORED".into();
                record["score"]=serde_json::json!({"stage_summary":{"total_light_sleep_time_milli":700000,
                    "total_slow_wave_sleep_time_milli":250000,"total_rem_sleep_time_milli":50000,
                    "total_in_bed_time_milli":1800000}});
            }
            let body=serde_json::json!({"records":[record],"next_token":if page==0{Some("a+/=&")}else{None}}).to_string();
            write!(socket,"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",body.len(),body).unwrap();
        }
    });
    let fetched = pages.whoop_v2(Resource::Sleep, 72, &period, &|| false);
    server.join().unwrap();
    let events = fetched.unwrap();
    assert_eq!(events.len(), 2);
    assert!(matches!(events[0].measurement, Measurement::Sleep {nap:false,score:SleepScore::Pending,..}));
    assert!(matches!(events[1].measurement, Measurement::Sleep {nap:true,score:SleepScore::Scored {
        asleep_ms:1000000,in_bed_ms:1800000},..}));
}

mod health7 {
    use super::*;
    use ptds_app::{canonical,connect_contract::{SignedHealth7Grant,hex}};
    use std::sync::{Arc,atomic::{AtomicBool,AtomicUsize,AtomicU64,Ordering}};
    struct Moi;
    impl Authenticator for Moi {
        fn oauth_diagnostic(&self)->Option<ptds_app::connect_contract::OAuthDiagnostic>{Some(ptds_app::connect_contract::OAuthDiagnostic{stage:ptds_app::connect_contract::OAuthStage::TokenResponse,issuer:ptds_app::connect_contract::IssuerClass::OuraMoi,callback_scope:ptds_app::connect_contract::ScopeClass::Missing,token_request_started:Some(true),token_scope:ptds_app::connect_contract::ScopeClass::ExtapiDaily})}
        fn exchange(&mut self,_:&RuntimeAdmission,_:&Binding,_:&str,_:&dyn Fn()->bool)->Result<oauth2::basic::BasicTokenResponse>{serde_json::from_str(r#"{"access_token":"SYNTHETIC-MOI-ACCESS","refresh_token":"SYNTHETIC-MOI-REFRESH","token_type":"Bearer","scope":"extapi:daily"}"#).map_err(|_|Error::new("FIXTURE"))}
        fn acknowledge(&mut self,_:&str,_:&dyn Fn()->bool)->Result<()>{Ok(())}
    }
    struct No;impl Review for No{fn confirm(&mut self,_:&str,_:&str,_:&str)->Result<ReviewKind>{Err(Error::new("CANCELLED"))}}
    fn setup(label:&str)->(ConnectService,RuntimeAdmission,MemoryVault,Host,HostStorageScope,PathBuf,String){
        let root=PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap()).join(label);for n in ["spaces","exports","backups","fixtures"]{std::fs::create_dir_all(root.join(n)).unwrap();}
        let f:serde_json::Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
        let a=RuntimeAdmission::engineering(f["signed"]["base_file"].as_str().unwrap().as_bytes(),&unhex(f["signed"]["public_key"].as_str().unwrap()).unwrap(),&"d".repeat(32),1794528000).unwrap();
        let h=Host(Cell::new(0));let mut vault=MemoryVault::default();let scope=HostStorageScope::connect_synthetic(&root).unwrap();let path=scope.target("spaces","health7").unwrap();
        let mut c=ConnectService::create(scope.clone(),&path,a.clone(),&mut vault,&mut Yes,&h,&h).unwrap();
        c.authorize(&mut Moi,&mut vault,&h,&h,&||false).unwrap();let ctx=c.flow.session.context().unwrap();
        let mut grant:SignedHealth7Grant=serde_json::from_str(f["signed"]["grant_file"].as_str().unwrap()).unwrap();grant.grant.space=ctx.space.clone();grant.grant.principal=ctx.principal.clone();grant.grant.branch=ctx.branch.clone();grant.grant.epoch=ctx.epoch.clone();
        let key=aws_lc_rs::signature::Ed25519KeyPair::from_seed_unchecked(&[37;32]).unwrap();grant.signature=hex(key.sign(&canonical::bytes(&canonical::value(&grant.grant).unwrap()).unwrap()).as_ref());let raw=String::from_utf8(canonical::bytes(&canonical::value(&grant).unwrap()).unwrap()).unwrap();
        (c,a,vault,h,scope,path,raw)
    }
    fn binding(c:&mut ConnectService,h:&Host)->Binding{
        let v=c.flow.store.connection_attempt_for(&c.flow.session,Some("OURA"),true,&h.utc()).unwrap().unwrap();
        Binding{context:c.flow.session.context().unwrap().clone(),connection_id:v["connection_id"].as_str().unwrap().into(),generation:v["connection_generation"].as_str().unwrap().into()}
    }
    #[test]
    fn official_csv_absolute_sleep_intervals() {
        struct NoReview;
        impl Review for NoReview {fn confirm(&mut self,_:&str,_:&str,_:&str)->Result<ReviewKind>{
            panic!("invalid CSV reached confirmation")
        }}
        let (mut service,_,vault,clock,_,path,_)=setup("export-interval");
        let db=fixture_database(&path,&vault);
        let counts=|| (physical_counts(&db),db.query_row("SELECT count(*) FROM receipt",[],|r|r.get::<_,i64>(0)).unwrap());
        let csv=|start:&str,end:&str,seconds:u32|format!("id;day;type;bedtime_start;bedtime_end;total_sleep_duration\nsim-export;2026-11-12;long_sleep;{start};{end};{seconds}\n").into_bytes();
        let start="2026-11-12T13:00:00+08:00";let end="2026-11-12T13:30:00+08:00";
        let before=counts();
        for (a,b,n,code) in [(start,end,7200,"OURA_EXPORT_SLEEP_DURATION"),(end,start,1200,"OURA_EXPORT_SLEEP_INTERVAL")] {
            assert_eq!(service.member_export(csv(a,b,n),&mut NoReview,&clock,&clock,&||false).unwrap_err().code,code);
            assert_eq!(counts(),before);
        }
        for (a,b) in [(start,end),("2026-11-11T23:50:00-08:00","2026-11-12T01:20:00-07:00")] {
            let input=csv(a,b,1500);
            let saved=service.member_export(input.clone(),&mut Yes,&clock,&clock,&||false).unwrap();
            assert_eq!(saved["source"],"本人官方导出");assert_eq!(saved["state"],"COMMITTED");
            let id=saved["request"].as_str().unwrap();
            assert_eq!(service.flow.store.request_status(&service.flow.session,id,&clock.utc()).unwrap()["state"],"COMMITTED");
            assert_eq!(service.member_export(input,&mut NoReview,&clock,&clock,&||false).unwrap()["request"],id);
            assert!(service.flow.store.standing_saved_records(&service.flow.session,id,0,&clock.utc()).is_err());
        }
        let after=counts();assert_eq!(after.0[2]-before.0[2],2);assert_eq!(after.1-before.1,2);
        drop(db);service.close().unwrap();
        println!("CSV pre-confirmation rejected 7200s/30min and reversed; unchanged SQLCipher counts. Two 1500s commits including offset crossing; duplicates stable.");
    }
    fn install_synthetic_standing(service:&mut ConnectService, base:&RuntimeAdmission, clock:&Host, raw:&str){
        install_synthetic_policy(service, base, clock, raw, "OURA_LOCAL_STEPS_AND_SLEEP_UNTIL_STOPPED");
    }
    fn install_synthetic_policy(service:&mut ConnectService, base:&RuntimeAdmission, clock:&Host, raw:&str, purpose:&str){
        use ptds_app::connect_contract::{StandingDeviceBinding,StandingDecision,Health7DeviceBinding,Health7Grant,unix};
        let conn=service.flow.store.standing_connection(&service.flow.session,clock).unwrap();
        let first:SignedHealth7Grant=serde_json::from_str(raw).unwrap();
        service.health7_install(raw.as_bytes(),false,&mut Yes,clock,clock).unwrap();
        service.health9_upgrade(&mut Yes,clock,clock).unwrap();
        assert!(service.standing_control(true,&mut Yes,clock,clock).is_err());
        let g=&first.grant;
        let device=Health7DeviceBinding{schema:9,base_file_sha256:g.base_file_sha256.clone(),base_release_digest:g.base_release_digest.clone(),
            asset_profile_digest:g.asset_profile_digest.clone(),issuer_key_sha256:g.issuer_key_sha256.clone(),installation:g.installation.clone(),
            space:g.space.clone(),principal:g.principal.clone(),branch:g.branch.clone(),epoch:g.epoch.clone(),revision:"2".into(),previous:Some(g.digest().unwrap())};
        let decision=StandingDecision{decision_id:"a".repeat(32),application:"E-OS Local Node".into(),purpose:purpose.into(),
            source_sha256:canonical::sha256(b"fictional standing policy"),continuous_reading:"fictional reading".into(),retained_values:"fictional values".into(),
            withdrawal_and_erasure:"fictional deletion".into(),
            date_boundaries:"fictional vendor day".into(),issued_unix:g.issued_unix.clone(),expires_unix:g.expires_unix.clone()};
        let grant=Health7Grant::from_standing_decision(&StandingDeviceBinding{device,connection:conn.clone()},&decision,base,unix(clock).unwrap()).unwrap();
        let key=aws_lc_rs::signature::Ed25519KeyPair::from_seed_unchecked(&[37;32]).unwrap();
        let signature=hex(key.sign(&canonical::bytes(&canonical::value(&grant).unwrap()).unwrap()).as_ref());
        let raw=canonical::bytes(&canonical::value(&SignedHealth7Grant{grant,signature}).unwrap()).unwrap();
        service.health7_install(&raw,false,&mut Yes,clock,clock).unwrap();
    }
    include!("cases/device_history.rs");
    #[test]
    fn standing_withdraw_cancel_commit_original_and_history() {
        verify_withdrawal("withdraw-history", false);
    }
    #[test]
    fn personal_policy_first_save_withdrawal_and_offline_original() {
        verify_withdrawal("personal-permission-history", true);
    }
    fn verify_withdrawal(label: &str, personal: bool) {
        use ptds_app::provider_api::FetchService;
        use serde_json::json;

        struct OneDay;
        impl Transport for OneDay {
            fn page(&mut self, p: PageRequest<'_>, _: &dyn Fn() -> bool) -> Result<Vec<u8>> {
                let data = match p.collection.label() {
                    "daily_activity" => json!([{"id":"fictional-record","day":"2026-11-12",
                        "steps":23,"timestamp":"2026-11-12T12:00:00+08:00"}]),
                    "sleep" => json!([]),
                    _ => panic!("unexpected collection"),
                };
                Ok(serde_json::to_vec(&json!({"data":data,"next_token":null})).unwrap())
            }
        }
        struct WithdrawalReview { approved: bool, request: String }
        impl Review for WithdrawalReview {
            fn confirm(&mut self, operation: &str, request: &str, _: &str) -> Result<ReviewKind> {
                assert_eq!(operation, "HEALTH7_WITHDRAW");
                assert!(self.request.is_empty());
                self.request = request.to_owned();
                if self.approved { Ok(ReviewKind::Engineering) } else { Err(Error::new("CANCELLED")) }
            }
        }
        let (mut service, base, mut vault, clock, scope, path, raw) = setup(label);
        if personal {
            use ptds_app::connect_contract::{oura_policy, unix, StandingDeviceBinding};
            let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
            std::fs::write(scope.root().join("release.json"),fixture["signed"]["base_file"].as_str().unwrap()).unwrap();
            let prior:SignedHealth7Grant=serde_json::from_str(&raw).unwrap();
            let policy=json!({"format":"PTDS-OURA-PERSONAL-NODE/1","base_file_sha256":base.file_digest(),
                "decision":{"decision_id":"f".repeat(32),"application":"PTDS Connect",
                "purpose":"OURA_OWNER_SELECTED_HISTORY_STEPS_SLEEP_UNTIL_STOPPED",
                "source_sha256":canonical::sha256(b"synthetic application evidence"),
                "continuous_reading":"synthetic read permission","retained_values":"synthetic local values",
                "withdrawal_and_erasure":"local withdrawal","date_boundaries":"vendor local day",
                "issued_unix":prior.grant.issued_unix,"expires_unix":prior.grant.expires_unix}});
            let issuer=aws_lc_rs::signature::Ed25519KeyPair::from_seed_unchecked(&[37;32]).unwrap();
            let signature=hex(issuer.sign(&canonical::bytes(&policy).unwrap()).as_ref());
            let template=serde_json::to_vec(&json!({"policy":policy,"signature":signature})).unwrap();
            let f=&mut service.flow;
            let binding=StandingDeviceBinding {device:f.store.personal_oura_binding(&f.session,&path,&clock).unwrap(),
                connection:f.store.standing_connection(&f.session,&clock).unwrap()};
            let mut stale=binding.clone();
            stale.connection.generation="2".into();
            let stale=oura_policy::bind(&template,&base,stale,unix(&clock).unwrap()).unwrap();
            assert!(service.health7_install(&stale,false,&mut Yes,&clock,&clock).is_err());
            let record=oura_policy::bind(&template,&base,binding,unix(&clock).unwrap()).unwrap();
            assert!(service.health7_install(&record,false,&mut No,&clock,&clock).is_err());
            service.health7_install(&record,false,&mut Yes,&clock,&clock).unwrap();
            service.health9_upgrade(&mut Yes,&clock,&clock).unwrap();
        } else {
            install_synthetic_standing(&mut service, &base, &clock, &raw);
        }
        let installed = service.health7_query(&clock).unwrap()["health7"]["installed"].clone();
        assert_eq!(installed["operation"], "HEALTH7_INSTALL");
        let oauth = service.flow.store.standing_connection(&service.flow.session, &clock).unwrap();
        service.standing_control(true, &mut Yes, &clock, &clock).unwrap();
        let mut cancel = WithdrawalReview { approved:false, request:String::new() };
        assert_eq!(service.health7_withdraw(&mut cancel, &clock, &clock).unwrap_err().code, "CANCELLED");
        assert_eq!(service.health7_query(&clock).unwrap()["health7"]["installed"], installed);

        let fetch = |s: &mut ConnectService| {
            let plan = s.flow.store.standing_plans(&s.flow.session,&clock,&clock).unwrap().remove(0);
            s.standing_health_source(&plan,&vault,&clock).unwrap();
            FetchService::default().fetch_standing_health7(plan, &mut OneDay, &||false).unwrap()
        };
        let first = fetch(&mut service);
        let saved = first.plan().request_id.clone();
        let receipt = service.flow.store.standing_publish(&service.flow.session,&first,&clock,&clock,&||false).unwrap();
        assert_eq!(receipt["state"], "COMMITTED");
        let records = service.flow.store.standing_saved_records(&service.flow.session,&saved,0,&clock.utc()).unwrap();
        assert_eq!(records["rows"].as_array().unwrap().len(), 1);
        for term in ["","每日步数","Daily steps"] {
            let page=service.flow.store.catalog_list(&service.flow.session,"DEVICE",term,0,&clock.utc()).unwrap();
            assert_eq!(page["rows"][0]["original"],saved);
            assert_eq!(page["rows"][0]["metrics"],json!(["ACTIVITY.STEPS"]));
        }
        let different=service.flow.store.catalog_list(&service.flow.session,"DEVICE","生理周期步数",0,&clock.utc()).unwrap();
        assert!(different["rows"].as_array().unwrap().is_empty());
        let late = fetch(&mut service);
        let mut accept = WithdrawalReview { approved:true, request:String::new() };
        let withdrawn = service.health7_withdraw(&mut accept,&clock,&clock).unwrap();
        assert_eq!(withdrawn["kind"], "PROVIDER_CONTROL");
        assert_eq!(withdrawn["state"], "COMMITTED");
        assert_ne!(accept.request,cancel.request);
        let current = service.health7_query(&clock).unwrap()["health7"]["installed"].clone();
        assert_eq!(current["operation"],"HEALTH7_WITHDRAW");
        assert_eq!(current["request_id"],accept.request);
        let denied = service.flow.store.standing_plans(&service.flow.session,&clock,&clock).unwrap_err().code;
        assert_eq!(denied,"STANDING_BINDING");
        let late_err = service.flow.store.standing_publish(&service.flow.session,&late,&clock,&clock,&||false).unwrap_err().code;
        assert_eq!(late_err,"STANDING_BINDING");
        service.close().unwrap();

        let mut reopened = ConnectService::open(scope,&path,base,&mut vault,&clock,&clock).unwrap();
        assert_eq!(reopened.health7_query(&clock).unwrap()["health7"]["installed"],current);
        assert_eq!(reopened.flow.store.request_status(&reopened.flow.session,&accept.request,&clock.utc()).unwrap(),withdrawn);
        assert_eq!(reopened.flow.store.request_status(&reopened.flow.session,&saved,&clock.utc()).unwrap()["state"],"COMMITTED");
        assert_eq!(reopened.flow.store.standing_saved_records(&reopened.flow.session,&saved,0,&clock.utc()).unwrap(),records);
        assert_eq!(reopened.flow.store.standing_history(&reopened.flow.session,None,&clock.utc()).unwrap()["requests"].as_array().unwrap().len(),1);
        assert_eq!(reopened.flow.store.standing_connection(&reopened.flow.session,&clock).unwrap(),oauth);
        assert_eq!(reopened.flow.store.standing_plans(&reopened.flow.session,&clock,&clock).unwrap_err().code,denied);
        reopened.close().unwrap();
        let proof = json!({"installed":installed, "withdrawn":current, "connection":oauth.connection_id,
            "cancel_request":cancel.request,"withdrawal_state":withdrawn["state"],"saved":saved,
            "preserved_records":1,"new_read_error":denied,"in_flight_error":late_err,"reopened":true});
        std::fs::write(PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap()).join("withdrawal.json"),
                       serde_json::to_vec_pretty(&proof).unwrap()).unwrap();
    }
    #[test]
    fn stopped_source_calendar_survives_reopen_and_explicit_historical_query(){
        struct SourceZone(&'static str);
        impl Clock for SourceZone{
            fn oura_zone(&self)->Result<String>{Ok(self.0.to_owned())}
            fn utc(&self)->String{"2026-11-13T00:00:00Z".into()}
            fn millis(&self)->u64{100}
        }
        for (label,zone,start,end) in [
            ("stopped-shanghai","Asia/Shanghai","2026-11-06","2026-11-12"),
            ("stopped-los-angeles","America/Los_Angeles","2026-11-05","2026-11-11"),
        ]{
            let (mut service,base,mut vault,ids,scope,path,raw)=setup(label);
            install_synthetic_standing(&mut service,&base,&ids,&raw);
            let local=SourceZone(zone);
            service.standing_control(true,&mut Yes,&ids,&local).unwrap();
            let old=service.member_export(b"date,steps,total_sleep_duration\n2026-10-29,314,\n".to_vec(),&mut Yes,&ids,&local,&||false).unwrap();
            assert_eq!(old["state"],"COMMITTED");
            service.standing_control(false,&mut Yes,&ids,&local).unwrap();
            service.close().unwrap();
            let mut opened=ConnectService::open(scope,&path,base,&mut vault,&ids,&local).unwrap();
            assert_eq!(opened.flow.store.standing_state(&opened.flow.session,&local.utc()).unwrap()["enabled"],false);
            let now="2026-11-13T00:15:00Z";
            let default=opened.flow.store.seven_day_trend(&opened.flow.session,None,now).unwrap();
            assert_eq!(default["days"][0],start);assert_eq!(default["days"][6],end);
            assert_eq!(default["points"].as_array().unwrap().len(),0);
            let history=opened.flow.store.seven_day_trend(&opened.flow.session,Some("2026-10-29"),now).unwrap();
            assert!(history["points"].as_array().unwrap().iter().any(|p|p["value"]=="314"));
            opened.close().unwrap();
            println!("{zone}: stopped; default {start} .. {end}, seven missing days; explicit historical value recovered on same Store");
        }
    }
    #[test]
    fn standing_signed_two_pages_sleep_stop_reopen() {
        use ptds_app::provider_api::FetchService;
        use ptds_cli::connect_auth_transport::Health7Pages;
        use std::os::unix::fs::MetadataExt;
        let (mut service,base,mut vault,clock,scope,path,raw)=setup("standing-mac");
        let source=PathBuf::from(std::env::var_os("PTDS_STANDING_TEST_SOURCE").unwrap());
        let inode=std::fs::metadata(path.join("space.sqlite3")).unwrap().ino();
        install_synthetic_standing(&mut service,&base,&clock,&raw);
        assert_eq!(service.standing_control(true,&mut No,&clock,&clock).unwrap_err().code,"CANCELLED");
        service.standing_control(true,&mut Yes,&clock,&clock).unwrap();
        let fetch=|service:&mut ConnectService, vault:&MemoryVault, index:usize|{
            let p=service.flow.store.standing_plans(&service.flow.session,&clock,&clock).unwrap().remove(index);
            let (a,b,access)=service.standing_health_source(&p,vault,&clock).unwrap();
            let mut pages=Health7Pages::new(a,b,access,&clock).unwrap();
            FetchService::default().fetch_standing_health7(p,&mut pages,&||false).unwrap()
        };
        // A provider may include the end_date on the wire. Reject the entire
        // window, distinguishing the collection and direction without returning a date or value.
        for (collection, day, expected) in [
            ("daily_activity","2026-11-05","STEPS_BEFORE_WINDOW"),("daily_activity","2026-11-13","STEPS_ON_FOLLOWING_DAY"),
            ("daily_activity","2026-11-14","STEPS_AFTER_WINDOW"),("sleep","2026-11-05","SLEEP_BEFORE_WINDOW"),
            ("sleep","2026-11-13","SLEEP_ON_FOLLOWING_DAY"),("sleep","2026-11-14","SLEEP_AFTER_WINDOW"),
        ] {
            std::fs::write(source.join("date-case"),format!("{collection} {day}")).unwrap();
            let plan=service.flow.store.standing_plans(&service.flow.session,&clock,&clock).unwrap().remove(0);
            let (admission,bearer,access)=service.standing_health_source(&plan,&vault,&clock).unwrap();
            let mut pages=Health7Pages::new(admission,bearer,access,&clock).unwrap();
            let failure=FetchService::default().fetch_standing_health7(plan,&mut pages,&||false).err().unwrap();
            assert_eq!(failure.code,expected);
        }
        std::fs::remove_file(source.join("date-case")).unwrap();
        assert!(service.flow.store.standing_history(&service.flow.session,None,&clock.utc()).unwrap()["requests"].as_array().unwrap().is_empty());
        // The fixture serves complete vendor days, with mains and naps on separate pages.
        // Check that every authorized day belongs to one of the three windows.
        std::fs::write(source.join("dense"), []).unwrap();
        let mut observed_days = std::collections::BTreeSet::new();
        let mut wire_trace = Vec::new();
        let mut sleep_ids = std::collections::BTreeSet::new();
        for index in 0..3 {
            let plan = service.flow.store.standing_plans(&service.flow.session,&clock,&clock).unwrap().remove(index);
            let start = plan.window.start_day.clone();
            let end = plan.window.end_day.clone();
            let before = std::fs::read_to_string(source.join("requests.jsonl")).unwrap().lines().count();
            let (admission,bearer,access)=service.standing_health_source(&plan,&vault,&clock).unwrap();
            let mut pages=Health7Pages::new(admission,bearer,access,&clock).unwrap();
            let batch=FetchService::default().fetch_standing_health7(plan,&mut pages,&||false).unwrap();
            let daily: Vec<_> = batch.pages().iter().flat_map(|page| &page.records)
                .filter(|r| r.collection.label()=="daily_activity").collect();
            assert_eq!(daily.len(),7);
            assert_eq!((&daily[0].vendor_day,&daily[6].vendor_day),(&start,&end));
            for r in &daily { assert!(observed_days.insert(r.vendor_day.clone())); }
            let sleep_pages: Vec<_> = batch.pages().iter().filter(|p|p.collection.label()=="sleep").collect();
            assert_eq!(sleep_pages.len(),2);
            for (part,page) in sleep_pages.iter().enumerate() {
                assert_eq!(page.records.len(),7);
                let expected_days: std::collections::BTreeSet<_> = daily.iter().map(|r| r.vendor_day.as_str()).collect();
                let actual_days: std::collections::BTreeSet<_> = page.records.iter().map(|r| r.vendor_day.as_str()).collect();
                assert_eq!(actual_days,expected_days);
                for record in &page.records {
                    assert!(sleep_ids.insert(record.vendor_id.clone()));
                    assert_eq!(record.value.as_deref(), Some(if part == 0 { "24001" } else { "1207" }));
                    if part==0 {
                        assert_ne!(&record.bedtime_start.as_ref().unwrap()[..10], record.vendor_day);
                        assert_eq!(&record.bedtime_end.as_ref().unwrap()[..10], record.vendor_day);
                    }
                }
            }
            let log=std::fs::read_to_string(source.join("requests.jsonl")).unwrap();
            let rows:Vec<serde_json::Value>=log.lines().skip(before).map(|l|serde_json::from_str(l).unwrap()).collect();
            for r in &rows {
                assert_eq!(r["start"],start);
                assert_eq!(r["wire_end"],end.as_str());
            }
            wire_trace.extend(rows);
        }
        assert_eq!(observed_days.len(),21);
        assert_eq!(sleep_ids.len(),42);
        std::fs::remove_file(source.join("dense")).unwrap();
        let before_bad=physical_counts(&fixture_database(&path,&vault));
        std::fs::write(source.join("late-bad"), []).unwrap();
        let plan=service.flow.store.standing_plans(&service.flow.session,&clock,&clock).unwrap().remove(0);
        let (admission,bearer,access)=service.standing_health_source(&plan,&vault,&clock).unwrap();
        let mut pages=Health7Pages::new(admission,bearer,access,&clock).unwrap();
        let err=FetchService::default().fetch_standing_health7(plan,&mut pages,&||false).err().unwrap();
        assert_eq!((err.code,err.provider_page),("SLEEP_ON_FOLLOWING_DAY",Some(2)));
        assert_eq!(physical_counts(&fixture_database(&path,&vault)),before_bad);
        std::fs::remove_file(source.join("late-bad")).unwrap();
        assert!(service.flow.store.standing_history(&service.flow.session,None,&clock.utc()).unwrap()["requests"].as_array().unwrap().is_empty());
        std::fs::write(source.join("standing-collection-wire.json"),serde_json::to_vec(&wire_trace).unwrap()).unwrap();
        let batch=fetch(&mut service,&vault,0);let original=batch.plan().request_id.clone();
        let saved=service.flow.store.standing_publish(&service.flow.session,&batch,&clock,&clock,&||false).unwrap();
        assert_eq!(saved["state"],"COMMITTED");
        let db=fixture_database(&path,&vault);
        let counts=physical_counts(&db);
        assert_eq!(&counts[..4],&[3,3,3,3]);
        let originals:i64=db.query_row("SELECT count(*) FROM source WHERE original IS NOT NULL",[],|r|r.get(0)).unwrap();
        assert_eq!(originals,0);
        let receipt:String=db.query_row("SELECT body FROM provider_receipt WHERE request_id=?1",[&original],|r|r.get(0)).unwrap();
        let minimal:serde_json::Value=serde_json::from_str(&receipt).unwrap();
        assert_eq!(minimal["storage_format"],"OURA-API-MINIMAL/1");
        assert_eq!(minimal["source"],"Oura API");
        let trend=service.flow.store.seven_day_trend(&service.flow.session,Some("2026-11-12"),&clock.utc()).unwrap();
        let points=trend["points"].as_array().unwrap();
        assert_eq!(points.len(),3);
        let mut sleep=Vec::new();
        for p in points {
            assert_eq!(p["day"],"2026-11-12");
            let history=service.history_filtered(serde_json::json!({"observation":p["id"],"revision":p["revision"]}),&clock).unwrap();
            assert_eq!(history["total"],"1");
            assert_eq!(history["rows"][0]["row"]["canonical_value"],p["value"]);
            if p["metric"]=="SLEEP.PERIOD_DURATION"{sleep.push(p["value"].as_str().unwrap().to_owned());}
        }
        sleep.sort();assert_eq!(sleep,["1207","24001"]);
        for week in [0,1,2,0]{
            let same=fetch(&mut service,&vault,week);
            assert_eq!(service.flow.store.standing_publish(&service.flow.session,&same,&clock,&clock,&||false).unwrap()["state"],"UNCHANGED");
        }
        assert_eq!(physical_counts(&db),counts);
        assert_eq!(service.flow.store.seven_day_trend(&service.flow.session,Some("2026-11-12"),&clock.utc()).unwrap(),trend);
        std::fs::write(source.join("changed"),[]).unwrap();
        let current_fetch=|service:&mut ConnectService,vault:&MemoryVault|{
            let p=service.flow.store.standing_plans(&service.flow.session,&clock,&clock).unwrap().remove(0);
            let (a,b,access)=service.standing_health_source(&p,vault,&clock).unwrap();
            let mut pages=Health7Pages::new(a,b,access,&clock).unwrap();
            FetchService::default().fetch_standing_health7(p,&mut pages,&||false).unwrap()
        };
        let changed=current_fetch(&mut service,&vault);
        let second=changed.plan().request_id.clone();
        let result=service.flow.store.standing_publish(&service.flow.session,&changed,&clock,&clock,&||false).unwrap();
        assert_eq!(result["state"],"COMMITTED");
        let second_rows=service.flow.store.standing_saved_records(&service.flow.session,&second,0,&clock.utc()).unwrap();
        assert_eq!(second_rows["changes_deferred"],true);
        assert_eq!(second_rows["rows"].as_array().unwrap().len(),1);
        assert_eq!(second_rows["rows"][0]["value"],"44");
        let receipt:String=db.query_row("SELECT body FROM provider_receipt WHERE request_id=?1",[&second],|r|r.get(0)).unwrap();
        let receipt:serde_json::Value=serde_json::from_str(&receipt).unwrap();
        assert_eq!(receipt["deferred_observations"].as_array().unwrap().len(),1);
        let prior=receipt["deferred_observations"][0].as_str().unwrap();
        let value:String=db.query_row("SELECT json_extract(row_json,'$.canonical_value') FROM observation WHERE observation_id=?1 AND revision=1",[prior],|r|r.get(0)).unwrap();
        assert_eq!(value,"24001");
        assert!(!receipt.to_string().contains("24002"));
        let changed_counts=physical_counts(&db);
        assert_eq!(changed_counts,[counts[0]+1,counts[1]+1,counts[2]+1,counts[3]+1,counts[4],counts[5]+1]);
        let repeat=current_fetch(&mut service,&vault);
        assert_eq!(service.flow.store.standing_publish(&service.flow.session,&repeat,&clock,&clock,&||false).unwrap_err().code,"METRIC_REVISION_NOT_ADMITTED");
        assert_eq!(physical_counts(&db),changed_counts);
        std::fs::remove_file(source.join("changed")).unwrap();
        let counts=changed_counts;
        let late=fetch(&mut service,&vault,0);
        service.standing_control(false,&mut Yes,&clock,&clock).unwrap();
        assert_eq!(service.flow.store.standing_publish(&service.flow.session,&late,&clock,&clock,&||false).unwrap_err().code,"STANDING_STOPPED");
        service.standing_control(true,&mut Yes,&clock,&clock).unwrap();
        let p=service.flow.store.standing_plans(&service.flow.session,&clock,&clock).unwrap().remove(0);
        let (a,b,access)=service.standing_health_source(&p,&vault,&clock).unwrap();
        std::fs::write(source.join("hold"),[]).unwrap();
        let worker=std::thread::spawn(move ||{
            let h=Host(Cell::new(0));let mut pages=Health7Pages::new(a,b,access,&h)?;
            FetchService::default().fetch_standing_health7(p,&mut pages,&||false)
        });
        let limit=std::time::Instant::now()+std::time::Duration::from_secs(4);
        while !source.join("in-flight").exists(){assert!(std::time::Instant::now()<limit);std::thread::sleep(std::time::Duration::from_millis(10));}
        service.standing_control(false,&mut Yes,&clock,&clock).unwrap();
        std::fs::remove_file(source.join("hold")).unwrap();
        assert!(worker.join().unwrap().is_err());
        assert_eq!(physical_counts(&db),counts);drop(db);
        let req=service.flow.store.request_status(&service.flow.session,&original,&clock.utc()).unwrap();
        assert_eq!(req["state"],"COMMITTED");
        // A later read must return the original clock, including on reconnect.
        let read_time = "2026-11-19T07:31:00Z";
        let published = service.flow.store.connection_attempt_for(&service.flow.session,Some("OURA"),true,read_time).unwrap().unwrap();
        assert_eq!(published["outcome_at"],clock.utc());
        let latest = service.flow.store.standing_state(&service.flow.session,read_time).unwrap();
        assert_eq!(latest["committed_at"],clock.utc());
        let history = service.flow.store.standing_history(&service.flow.session,None,read_time).unwrap();
        assert_eq!(history["committed_at"][&original],clock.utc());
        let selected=service.flow.store.standing_saved_records(&service.flow.session,&original,0,read_time).unwrap();
        assert_eq!(selected["committed_at"],clock.utc());
        assert_eq!(selected["request"],original);assert_eq!(selected["rows"].as_array().unwrap().len(),3);
        assert_eq!(service.flow.store.standing_history(&service.flow.session,None,&clock.utc()).unwrap()["requests"][0],second);
        struct VendorClock(&'static str,&'static str);
        impl Clock for VendorClock {
            fn millis(&self)->u64{100}
            fn utc(&self)->String{self.0.into()}
            fn oura_zone(&self)->Result<String>{Ok(self.1.into())}
        }
        let cases=[
            ("2026-11-18T17:00:00Z","Asia/Shanghai",["2026-11-12","2026-11-05","2026-10-29"],["2026-11-18","2026-11-11","2026-11-04"]),
            ("2026-11-19T03:00:00Z","Asia/Shanghai",["2026-11-12","2026-11-05","2026-10-29"],["2026-11-18","2026-11-11","2026-11-04"]),
            ("2026-11-19T03:00:00Z","America/Los_Angeles",["2026-11-11","2026-11-04","2026-10-28"],["2026-11-17","2026-11-10","2026-11-03"])];
        let mut wire_cases=Vec::new();
        for (instant,zone,starts,ends) in cases {
            let at=VendorClock(instant,zone);
            service.standing_control(true,&mut Yes,&clock,&at).unwrap();
            assert!(service.flow.store.standing_plans(&service.flow.session,&clock,&VendorClock(instant,"")).is_err());
            let plans=service.flow.store.standing_plans(&service.flow.session,&clock,&at).unwrap();
            let mut sent=Vec::new();assert_eq!(plans.len(),3);
            for (i,plan) in plans.into_iter().enumerate(){
                let prior=std::fs::read_to_string(source.join("requests.jsonl")).unwrap().lines().count();
                let (a,b,access)=service.standing_health_source(&plan,&vault,&at).unwrap();
                let mut pages=Health7Pages::new(a,b,access,&at).unwrap();
                let response=FetchService::default().fetch_standing_health7(plan,&mut pages,&||false).unwrap();
                let traffic=std::fs::read_to_string(source.join("requests.jsonl")).unwrap();
                let rows:Vec<serde_json::Value>=traffic.lines().skip(prior).map(|l|serde_json::from_str(l).unwrap()).collect();
                for collection in ["daily_activity","sleep"] {assert!(rows.iter().any(|r|r["collection"]==collection));}
                for r in &rows {assert_eq!(r["start"],starts[i]);assert_eq!(r["wire_end"],ends[i]);}
                let records:Vec<_>=response.pages().iter().flat_map(|p|&p.records).collect();
                if i==0 {assert_eq!(records.len(),3);assert!(records.iter().all(|r|r.vendor_day=="2026-11-12"));}
                else {assert!(records.is_empty());}
                sent.extend(rows);
            }
            wire_cases.push(serde_json::json!({"utc":instant,"zone":zone,"wire":sent}));
            service.standing_control(false,&mut Yes,&clock,&at).unwrap();
        }
        assert!(service.standing_control(true,&mut Yes,&clock,&VendorClock("2026-11-19T03:00:00Z","Unknown/Nowhere")).is_err());
        std::fs::write(source.join("fixed-clock-wire.json"),serde_json::to_vec_pretty(&wire_cases).unwrap()).unwrap();
        let csv=b"date,steps,total_sleep_duration\n2026-11-12,546,25208\n".to_vec();
        assert_eq!(service.member_export(csv.clone(),&mut No,&clock,&clock,&||false).unwrap_err().code,"CANCELLED");
        let file=service.member_export(csv.clone(),&mut Yes,&clock,&clock,&||false).unwrap();
        assert_eq!(file["source"],"本人官方导出");assert_eq!(file["state"],"COMMITTED");
        assert_ne!(file["request"],original);
        let repeat=service.member_export(csv,&mut No,&clock,&clock,&||false).unwrap();
        assert_eq!(repeat["request"],file["request"]);assert_eq!(repeat["unchanged"],true);
        let segments=b"id;day;type;bedtime_start;bedtime_end;total_sleep_duration\nmember-A;2026-11-12;long_sleep;2026-11-11T23:10:00+08:00;2026-11-12T04:00:00+08:00;14123\nmember-B;2026-11-12;nap;2026-11-12T13:10:00+08:00;2026-11-12T14:00:00+08:00;1633\n".to_vec();
        let segment_file=service.member_export(segments,&mut Yes,&clock,&clock,&||false).unwrap();
        assert_ne!(segment_file["request"],file["request"]);
        service.close().unwrap();
        let mut reopened=ConnectService::open(scope,&path,base,&mut vault,&clock,&clock).unwrap();
        let state=reopened.flow.store.standing_state(&reopened.flow.session,&clock.utc()).unwrap();
        assert_eq!(state["enabled"],false);assert_eq!(state["save_request"],second);assert_eq!(state["changes_deferred"],true);
        assert_eq!(reopened.flow.store.standing_saved_records(&reopened.flow.session,&second,0,&clock.utc()).unwrap(),second_rows);
        assert_eq!(reopened.flow.store.request_status(&reopened.flow.session,&original,&clock.utc()).unwrap(),req);
        assert_eq!(std::fs::metadata(path.join("space.sqlite3")).unwrap().ino(),inode);
        assert!(reopened.flow.store.standing_plans(&reopened.flow.session,&clock,&clock).is_err());
        let file_id=file["request"].as_str().unwrap();
        assert_eq!(reopened.flow.store.request_status(&reopened.flow.session,file_id,&clock.utc()).unwrap()["state"],"COMMITTED");
        let mixed=reopened.flow.store.seven_day_trend(&reopened.flow.session,Some("2026-11-12"),&clock.utc()).unwrap();
        let mixed=mixed["points"].as_array().unwrap();
        assert_eq!(mixed.len(),7);
        assert_eq!(mixed.iter().filter(|p|p["kind"]=="OURA_EXPORT").count(),3);
        reopened.close().unwrap();
        std::fs::write(source.join("store-check.json"),serde_json::to_vec_pretty(&serde_json::json!({"receipt":original,"file_receipt":file,"original_api_bytes":0,"state":"COMMITTED","reopened_same_inode":true,"data":counts,"points":points,"unchanged_polls":4,"late_orders":["fetch_returned_before_stop","stop_while_http_in_flight"]})).unwrap()).unwrap();
    }
    #[cfg(target_os="macos")]
    #[test]
    #[ignore="seeds only the bound Mac engineering space"]
    fn standing_moi_native_seed() {
        let root=PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap()).canonicalize().unwrap();
        assert!(root.ends_with("regular-standing-0213-review-fix-r01/runtime/minimal-native-space"));
        seed_moi_space(root);
    }
    #[test]
    #[ignore="only the isolated four-device native fixture"]
    fn four_device_native_seed() {
        let root=PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap());
        let workspace=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
        assert_eq!(root, workspace.join("delivery/r02-m1-oura-end-to-end-20261115-r01/four-device-connectors-20261119-r01/runtime/minimal-native-space"));
        assert_eq!(root.canonicalize().unwrap(),root);
        assert!(!root.join("fictional.fixture").exists() && !root.join("release.json").exists());
        seed_moi_space(root);
    }
    #[cfg(target_os="macos")]
    #[test]
    #[ignore="prepare only a new bounded WHOOP companion engineering fixture"]
    fn local_whoop_native_seed(){
        let root=PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap());
        let workspace=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
        let allowed=workspace.join("delivery/r02-m1-oura-end-to-end-20261115-r01/whoop-local-supplement-r01/runtime");
        let extra = [option_env!("PTDS_UNIFIED_OWNER_ROOT"), option_env!("PTDS_UNIFIED_AUDITOR_ROOT")]
            .into_iter().flatten().any(|p| root.as_path() == std::path::Path::new(p));
        assert!(root.is_absolute() && root==root.canonicalize().unwrap() && (root.starts_with(&allowed) || extra));
        assert_eq!(root.file_name().unwrap(),"isolated-space");
        assert!(!root.join("release.json").exists());
        seed_moi_space(root);
    }
    fn seed_moi_space(root:PathBuf) {
        use ptds_app::connect_contract::{Health7DeviceBinding,Health7Grant,StandingDeviceBinding,StandingDecision,unix};
        use ptds_cli::{connect_service::{NativeClock,NativeIds},oura_credentials::namespace};
        use std::os::unix::fs::OpenOptionsExt;
        let scope=HostStorageScope::connect_synthetic(&root).unwrap();let path=scope.target("spaces","local-assets").unwrap();
        assert!(!path.exists());let clock=NativeClock::default();let ids=NativeIds;
        let f:serde_json::Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
        let installation="d".repeat(32);let raw=f["signed"]["base_file"].as_str().unwrap();
        let base=RuntimeAdmission::engineering(raw.as_bytes(),&unhex(f["signed"]["public_key"].as_str().unwrap()).unwrap(),&installation,unix(&clock).unwrap()).unwrap();
        std::fs::write(root.join("release.json"),raw).unwrap();
        let mut vault=MemoryVault::default();
        vault.save(&namespace(root.to_str().unwrap(),"INSTALLATION","ID"),&Secret::new(installation.as_bytes().to_owned()).unwrap()).unwrap();
        let mut s=ConnectService::create(scope,&path,base.clone(),&mut vault,&mut Yes,&ids,&clock).unwrap();
        s.authorize(&mut Moi,&mut vault,&ids,&clock,&||false).unwrap();
        let conn=s.flow.store.standing_connection(&s.flow.session,&clock).unwrap();let context=s.flow.session.context().unwrap();
        let device=Health7DeviceBinding{schema:8,base_file_sha256:base.file_digest().into(),base_release_digest:base.digest().into(),
            asset_profile_digest:base.profile().digest().unwrap(),issuer_key_sha256:base.issuer_key_digest(),installation,
            space:context.space.clone(),principal:context.principal.clone(),branch:context.branch.clone(),epoch:context.epoch.clone(),revision:"1".into(),previous:None};
        let mock="fictional evidence for this isolated fixture only";
        let d=StandingDecision{decision_id:"a".repeat(32),application:"E-OS Local Node".into(),purpose:"OURA_LOCAL_STEPS_AND_SLEEP_UNTIL_STOPPED".into(),source_sha256:canonical::sha256(mock.as_bytes()),
            continuous_reading:mock.into(),retained_values:mock.into(),withdrawal_and_erasure:mock.into(),date_boundaries:mock.into(),
            issued_unix:base.release().issued_unix.clone(),expires_unix:base.release().expires_unix.clone()};
        let grant=Health7Grant::from_standing_decision(&StandingDeviceBinding{device,connection:conn},&d,&base,unix(&clock).unwrap()).unwrap();
        let key=aws_lc_rs::signature::Ed25519KeyPair::from_seed_unchecked(&[37;32]).unwrap();
        let signature=hex(key.sign(&canonical::bytes(&canonical::value(&grant).unwrap()).unwrap()).as_ref());
        let bytes=canonical::bytes(&canonical::value(&SignedHealth7Grant{grant,signature}).unwrap()).unwrap();
        s.health7_install(&bytes,false,&mut Yes,&ids,&clock).unwrap();
        s.health9_upgrade(&mut Yes,&ids,&clock).unwrap();
        assert_eq!(s.flow.store.standing_state(&s.flow.session,&clock.utc()).unwrap()["enabled"],false);
        s.close().unwrap();
        let file=std::fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(root.join("fictional.fixture")).unwrap();
        serde_json::to_writer(file,&*vault.0.borrow()).unwrap();
    }
    fn synthetic_decision(now:u64)->ptds_app::connect_contract::Health7CheckDecision {
        ptds_app::connect_contract::Health7CheckDecision{
            decision_id:"a".repeat(32),subject:"E-OS".into(),application:"E-OS Local Node".into(),
            purpose:"OWNER_LOCAL_SINGLE_SEVEN_DAY_CONFORMITY_CHECK".into(),
            applicability_record:"Synthetic administrator scenario; no real grant".into(),basis_source_sha256:canonical::sha256(b"fictional basis"),terms_version:"Fictional agreement for automated tests".into(),
            body_handling:"MEMORY_ONLY_NO_CONTENT_IDENTIFIERS_OR_COUNTS".into(),
            control_handling:"WINDOW_BINDINGS_REQUEST_TIME_RESULT_CONFIRMATION_AUDIT".into(),
            control_exit:"STOP_ACCESS_RETAIN_CONTROL_UNTIL_EXPLICIT_SPACE_RETIREMENT".into(),
            decision:"APPROVED_FOR_STATED_PURPOSE_AND_CONTROL_RETENTION".into(),
            issued_unix:(now-10).to_string(),expires_unix:(now+3600).to_string(),
        }
    }
    fn check_file(b:&ptds_app::connect_contract::Health7DeviceBinding,a:&RuntimeAdmission,clock:&dyn Clock)->Vec<u8>{
        let now=ptds_app::connect_contract::unix(clock).unwrap();
        let g=ptds_app::connect_contract::Health7Grant::from_device_check(b,&synthetic_decision(now),a,now).unwrap();
        let key=aws_lc_rs::signature::Ed25519KeyPair::from_seed_unchecked(&[37;32]).unwrap();
        let signature=hex(key.sign(&canonical::bytes(&canonical::value(&g).unwrap()).unwrap()).as_ref());
        canonical::bytes(&canonical::value(&SignedHealth7Grant{grant:g,signature}).unwrap()).unwrap()
    }
    #[test]
    fn trusted_check_binding_revision_and_single_request_offline() {
        let (mut service,a,mut vault,h,scope,path,_)=setup("trusted-single");
        let fx:serde_json::Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
        let bytes=fx["signed"]["base_file"].as_str().unwrap().as_bytes();
        std::fs::write(scope.root().join("release.json"),bytes).unwrap();
        let original_slots=vault.0.borrow().clone();
        let snap=|s:&ConnectService|s.flow.store.health7_binding_snapshot(&s.flow.session,&path,&h).unwrap();
        let action=|s:&ConnectService,review:&mut dyn Review|s.flow.session.prepare_profile_action("HEALTH7_BINDINGS",
            serde_json::json!({"snapshot":snap(s)}),&a.profile(),review,&h,&h);
        assert_eq!(action(&service,&mut No).err().unwrap().code,"CANCELLED");
        assert!(service.flow.store.health7_binding_snapshot(&service.flow.session,&scope.root().join("spaces/other"),&h).is_err());
        let mut approved=action(&service,&mut Yes).unwrap();let mut stale=action(&service,&mut Yes).unwrap();
        let mut altered=bytes.to_vec();altered.push(b' ');std::fs::write(scope.root().join("release.json"),altered).unwrap();
        assert_eq!(service.flow.store.health7_device_binding(&service.flow.session,&path,&mut approved,&h).unwrap_err().code,"CONFIGURATION_CHANGED");
        std::fs::write(scope.root().join("release.json"),bytes).unwrap();
        assert!(service.flow.store.health7_device_binding(&service.flow.session,&path,&mut approved,&h).is_err());
        let mut approved=action(&service,&mut Yes).unwrap();
        let b=service.flow.store.health7_device_binding(&service.flow.session,&path,&mut approved,&h).unwrap();
        assert_eq!(canonical::value(&b).unwrap().as_object().unwrap().len(),12);assert_eq!(b.schema,8);assert_eq!((b.revision.as_str(),&b.previous),("1",&None));
        assert!(service.flow.store.health7_device_binding(&service.flow.session,&path,&mut approved,&h).is_err());
        let raw=check_file(&b,&a,&h);
        let mut wrong=b.clone();wrong.epoch="99".into();
        assert_eq!(service.health7_install(&check_file(&wrong,&a,&h),false,&mut Yes,&h,&h).unwrap_err().code,"HEALTH7_BINDING");
        assert_eq!(service.health7_install(&raw,false,&mut No,&h,&h).unwrap_err().code,"CANCELLED");
        let installed=service.health7_install(&raw,false,&mut Yes,&h,&h).unwrap();assert_eq!(installed["state"],"COMMITTED");
        assert_eq!(service.flow.store.health7_device_binding(&service.flow.session,&path,&mut stale,&h).unwrap_err().code,"HEALTH7_BINDING_CHANGED");
        assert_eq!(service.health7_install(&raw,false,&mut Yes,&h,&h).unwrap_err().code,"HEALTH7_REVISION");
        assert_eq!(service.health9_upgrade(&mut No,&h,&h).unwrap_err().code,"CANCELLED");
        let lock=ptds_sqlite::Store::lock_configuration_file(scope.root()).unwrap();
        assert_eq!(service.health9_upgrade(&mut Yes,&h,&h).unwrap_err().code,"CONFIGURATION_BUSY");drop(lock);
        assert_eq!(service.flow.store.local_storage_version().unwrap()["schema"],8);
        service.health9_upgrade(&mut Yes,&h,&h).unwrap();
        let mut second=action(&service,&mut Yes).unwrap();let next=service.flow.store.health7_device_binding(&service.flow.session,&path,&mut second,&h).unwrap();
        assert_eq!(next.schema,9);assert_eq!(next.revision,"2");assert_eq!(next.space,b.space);assert!(next.previous.is_some());
        let count=Cell::new(0);
        let perform=|s:&mut ConnectService,save,review:&mut dyn Review|{
            let connection=binding(s,&h);
            s.flow.health7_run(&a,&connection,window(),save,review,&h,&h,&||false,|_,_,_|{count.set(count.get()+1);Ok(Pages)})
        };
        assert_eq!(perform(&mut service,false,&mut No).unwrap_err().code,"CANCELLED");assert_eq!(count.get(),0);
        let check=perform(&mut service,false,&mut Yes).unwrap();assert_eq!(check["state"],"COMMITTED");
        assert_eq!(perform(&mut service,true,&mut Yes).unwrap_err().code,"HEALTH7_SAVE_BASIS_PENDING");
        assert_eq!(perform(&mut service,false,&mut Yes).unwrap_err().code,"HEALTH7_CHECK_ALREADY_USED");assert_eq!(count.get(),1);
        let id=check["request_id"].as_str().unwrap();service.close().unwrap();
        let mut s=ConnectService::open(scope.clone(),&path,a.clone(),&mut vault,&h,&h).unwrap();
        assert_eq!(s.flow.store.request_status(&s.flow.session,id,&h.utc()).unwrap()["state"],"COMMITTED");
        assert_eq!(s.health7_query(&h).unwrap()["health7"]["results"]["check"]["request_id"],id);
        assert_eq!(perform(&mut s,false,&mut Yes).unwrap_err().code,"HEALTH7_CHECK_ALREADY_USED");
        assert_eq!(s.health7_withdraw(&mut Yes,&h,&h).unwrap()["state"],"COMMITTED");
        assert_eq!(perform(&mut s,false,&mut Yes).unwrap_err().code,"HEALTH7_WITHDRAWN");
        assert_eq!(count.get(),1);s.close().unwrap();assert_eq!(*vault.0.borrow(),original_slots);
        let db=fixture_database(&path,&vault);assert_eq!(physical_counts(&db),[0,0,0,0,1,0]);
    }
    #[cfg(unix)]
    #[test]
    fn public_configuration_and_private_delivery_do_not_overwrite() {
        use std::os::unix::fs::PermissionsExt;
        let root = PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap()).join("public-metadata-only");
        let source = PathBuf::from(std::env::var_os("PTDS_CHECK_MOI_FILE").unwrap());
        let key_hex = std::fs::read_to_string(std::env::var_os("PTDS_CHECK_PUBLIC_FILE").unwrap()).unwrap();
        let key = unhex(key_hex.trim()).unwrap();
        let raw = std::fs::read(&source).unwrap();
        let installation = "e".repeat(32);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let base = RuntimeAdmission::production(&raw, &key, &installation, now).unwrap();
        let preview = || desktop_config::prepare(&source, &root, &key, now).unwrap();
        assert_eq!(preview().install(&root, &key, now, &|| true).unwrap_err().code, "CANCELLED");
        assert!(!root.exists());
        preview().install(&root, &key, now, &|| false).unwrap();
        preview().install(&root, &key, now, &|| false).unwrap();
        assert_eq!(std::fs::read(root.join("release.json")).unwrap(), raw);
        let lock = desktop_config::checked_health_base(&root, &base, now).unwrap();
        let mut binding = ptds_app::connect_contract::Health7DeviceBinding {
            schema:8, base_file_sha256:base.file_digest().into(), base_release_digest:base.digest().into(),
            issuer_key_sha256:base.issuer_key_digest(), asset_profile_digest:base.profile().digest().unwrap(),
            installation, space:"1".repeat(32), principal:"2".repeat(32), branch:"3".repeat(32),
            epoch:"1".into(), revision:"1".into(), previous:None,
        };
        let request = "4".repeat(32);
        let file = desktop_config::deliver_health_binding(&root, &request, &binding).unwrap();
        let original = std::fs::read(&file).unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        binding.space = "5".repeat(32);
        assert_eq!(desktop_config::deliver_health_binding(&root, &request, &binding).unwrap_err().code, "HEALTH7_BINDING_DELIVERY");
        assert_eq!(std::fs::read(&file).unwrap(), original);
        assert!(!root.join(format!(".health7-binding-{request}.tmp")).exists());
        assert!(!root.join("spaces").exists());
        drop(lock);
    }

    #[test]
    fn rejected_single_check_remains_spent_and_queryable_offline() {
        let (mut service, admission, mut vault, clock, scope, path, _) = setup("single-check-failure");
        let fixture: serde_json::Value = serde_json::from_str(
            include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json"),
        ).unwrap();
        std::fs::write(scope.root().join("release.json"), fixture["signed"]["base_file"].as_str().unwrap()).unwrap();
        let (other, other_admission, mut other_vault, _, other_scope, other_path, _) = setup("other-instance");
        other.close().unwrap();
        let distinct_ids = Host(Cell::new(10_000));
        let different = ConnectService::open(other_scope, &other_path, other_admission, &mut other_vault, &distinct_ids, &clock).unwrap();
        assert_ne!(service.flow.session.context().unwrap().session, different.flow.session.context().unwrap().session);
        assert_eq!(service.flow.store.health7_binding_snapshot(&different.flow.session, &path, &clock).unwrap_err().code, "SESSION_GENERATION");
        different.close().unwrap();
        let snapshot = service.flow.store.health7_binding_snapshot(&service.flow.session, &path, &clock).unwrap();
        let mut action = service.flow.session.prepare_profile_action(
            "HEALTH7_BINDINGS", serde_json::json!({"snapshot":snapshot}), &admission.profile(), &mut Yes, &clock, &clock,
        ).unwrap();
        let binding = service.flow.store.health7_device_binding(&service.flow.session, &path, &mut action, &clock).unwrap();
        service.health7_install(&check_file(&binding, &admission, &clock), false, &mut Yes, &clock, &clock).unwrap();
        service.health9_upgrade(&mut Yes, &clock, &clock).unwrap();
        let server = Server::start();
        server.status.store(901, Ordering::SeqCst);
        let err = service.health7_direct(window(), false, &vault, &mut Yes, &clock, &clock, &||false).unwrap_err();
        assert_eq!(err.code, "PROVIDER_VALUE_NOT_EXACT");
        let first = service.health7_query(&clock).unwrap()["health7"]["results"]["check"].clone();
        assert_eq!(first["state"], "FAILED");
        assert_eq!(first["diagnostic"], "INVALID_VALUE");
        let calls = server.calls.load(Ordering::SeqCst);
        assert!(calls > 0);
        assert_eq!(service.health7_direct(window(), false, &vault, &mut Yes, &clock, &clock, &||false).unwrap_err().code, "HEALTH7_CHECK_ALREADY_USED");
        assert_eq!(server.calls.load(Ordering::SeqCst), calls);
        drop(server);
        service.close().unwrap();
        let mut reopened = ConnectService::open(scope, &path, admission, &mut vault, &clock, &clock).unwrap();
        let result = reopened.health7_query(&clock).unwrap();
        assert_eq!(result["health7"]["results"]["check"], first);
        assert_eq!(result["health7"]["installed"]["spent"], true);
        assert_eq!(reopened.flow.store.request_status(&reopened.flow.session, first["request_id"].as_str().unwrap(), &clock.utc()).unwrap()["state"], "FAILED");
        reopened.close().unwrap();
        assert_eq!(physical_counts(&fixture_database(&path, &vault)), [0,0,0,0,1,0]);
    }
    #[test]
    fn health7_shared_flow_confirms_before_transport_and_keeps_oauth(){
        let(mut c,a,vault,h,_scope,_path,raw)=setup("ports");let b=binding(&mut c,&h);let before=vault.0.borrow().clone();
        let factory=Cell::new(0);
        let r=c.flow.health7_run(&a,&b,window(),false,&mut Yes,&h,&h,&||false,|_,_,_|{factory.set(factory.get()+1);Ok(Pages)});
        assert_eq!(r.unwrap_err().code,"HEALTH7_REQUIRED");assert_eq!(factory.get(),0);
        assert_eq!(c.health7_install(raw.as_bytes(),false,&mut No,&h,&h).unwrap_err().code,"CANCELLED");
        c.health7_install(raw.as_bytes(),false,&mut Yes,&h,&h).unwrap();c.health9_upgrade(&mut Yes,&h,&h).unwrap();assert_eq!(*vault.0.borrow(),before);
        assert_eq!(c.flow.health7_run(&a,&b,window(),false,&mut No,&h,&h,&||false,|_,_,_|{factory.set(1);Ok(Pages)}).unwrap_err().code,"CANCELLED");assert_eq!(factory.get(),0);
        let result=c.flow.health7_run(&a,&b,window(),false,&mut Yes,&h,&h,&||false,|store,session,proof|{
            // Only the confirmed Store proof unlocks this current, exact credential.
            let _=ptds_cli::oura::health7_access_token(&b,&vault,store,session,proof,&h)?;factory.set(1);Ok(Pages)
        }).unwrap();assert_eq!(result["kind"],"PROVIDER_CHECK");assert_eq!(result["state"],"COMMITTED");assert_eq!(factory.get(),1);
        assert_eq!(c.flow.health7_run(&a,&b,window(),true,&mut No,&h,&h,&||false,|_,_,_|{factory.set(2);Ok(Pages)}).unwrap_err().code,"CANCELLED");assert_eq!(factory.get(),1);
        assert_eq!(c.flow.health7_run(&a,&b,window(),true,&mut Yes,&h,&h,&||false,|_,_,_|{factory.set(2);Ok(Pages)}).unwrap_err().code,"CHECK_REQUIRED");assert_eq!(factory.get(),1);
        assert_eq!(c.direct_pages(&vault,&h).err().unwrap().code,"HEALTH_CAPABILITY_NOT_ADMITTED");
        let status=c.health7_query(&h).unwrap();assert!(status["health7"]["results"]["save"].is_null());assert_eq!(*vault.0.borrow(),before);
        c.flow.health7_run(&a,&b,window(),false,&mut Yes,&h,&h,&||false,|_,_,_|Ok(Pages)).unwrap();
        c.flow.health7_run(&a,&b,window(),true,&mut Yes,&h,&h,&||false,|_,_,_|Ok(Pages)).unwrap();
        let data=c.history(&h).unwrap();let observations=c.observations(None,&h).unwrap();
        let mut state=c.state();state["data"]=data;state["observations"]=observations;std::fs::write(PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap()).join("frontend-service.json"),serde_json::to_vec(&serde_json::json!({"state":state,"review":null,"error":null})).unwrap()).unwrap();
        c.close().unwrap();
    }
    struct Server {stop:Arc<AtomicBool>,join:Option<std::thread::JoinHandle<()>>,calls:Arc<AtomicUsize>,status:Arc<AtomicUsize>,steps:Arc<AtomicU64>}
    impl Server {
        fn start()->Self {
            use std::io::{Read,Write};
            let listener=std::net::TcpListener::bind("127.0.0.1:18782").unwrap();listener.set_nonblocking(true).unwrap();
            let stop=Arc::new(AtomicBool::new(false));let calls=Arc::new(AtomicUsize::new(0));let status=Arc::new(AtomicUsize::new(200));let steps=Arc::new(AtomicU64::new(71));
            let (s,c,st,v)=(stop.clone(),calls.clone(),status.clone(),steps.clone());
            let join=std::thread::spawn(move||{let deadline=std::time::Instant::now()+std::time::Duration::from_secs(90);while !s.load(Ordering::SeqCst) && std::time::Instant::now()<deadline{
                match listener.accept(){Ok((mut stream,_))=>{
                    stream.set_nonblocking(false).unwrap();stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();let mut raw=Vec::new();let mut buf=[0u8;2048];while !raw.windows(4).any(|w|w==b"\r\n\r\n"){let n=stream.read(&mut buf).unwrap();assert!(n>0);raw.extend_from_slice(&buf[..n]);assert!(raw.len()<8192);}
                    let request=String::from_utf8(raw).unwrap();let line=request.lines().next().unwrap();assert!(line.starts_with("GET /health/OURA/"));let later=line.contains("start_date=2026-11-13") && line.contains("end_date=2026-11-20");assert!(later || (line.contains("start_date=2026-11-06") && line.contains("end_date=2026-11-13")));assert!(request.to_lowercase().contains("authorization: bearer synthetic-moi-access"));assert!(!request.contains("SYNTHETIC-MOI-REFRESH"));assert!(!request.contains("client_secret"));
                    let sleep=line.contains("/sleep?");let fields=if sleep{"id%2Cday%2Ctotal_sleep_duration%2Cbedtime_start%2Cbedtime_end%2Ctype"}else{"id%2Cday%2Csteps%2Ctimestamp"};assert!(line.contains(fields));
                    c.fetch_add(1,Ordering::SeqCst);
                    let value=if sleep{serde_json::json!({"id":"transport-sleep","day":"2026-11-12","type":"long_sleep","total_sleep_duration":21943,"bedtime_start":"2026-11-11T23:00:00+09:00","bedtime_end":"2026-11-12T07:00:00+09:00"})}else{serde_json::json!({"id":"transport-activity","day":"2026-11-12","steps":v.load(Ordering::SeqCst),"timestamp":"2026-11-12T00:00:00+09:00"})};
                    let mut value = value;
                    if later {
                        value["day"]=serde_json::json!("2026-11-19");
                        if sleep {
                            value["id"]=serde_json::json!("transport-next-sleep");
                            value["bedtime_start"]=serde_json::json!("2026-11-18T23:00:00+09:00");
                            value["bedtime_end"]=serde_json::json!("2026-11-19T07:00:00+09:00");
                        } else {
                            value["id"]=serde_json::json!("transport-next-activity");
                            value["timestamp"]=serde_json::json!("2026-11-19T00:00:00+09:00");
                        }
                    }
                    let fixture = st.load(Ordering::SeqCst);
                    if fixture == 901 && !sleep { value["steps"] = serde_json::json!(-1); }
                    if fixture == 902 && sleep { value["total_sleep_duration"] = serde_json::json!(99999); }
                    let body=serde_json::to_vec(&serde_json::json!({"data":[value],"next_token":null})).unwrap();
                    let code=if matches!(fixture, 901 | 902) { 200 } else { fixture };
                    write!(stream,"HTTP/1.1 {code} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();stream.write_all(&body).unwrap();
                },Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>std::thread::sleep(std::time::Duration::from_millis(3)),Err(e)=>panic!("listener {e}")}
            }});
            Self{stop,join:Some(join),calls,status,steps}
        }
    }
    impl Drop for Server{fn drop(&mut self){self.stop.store(true,Ordering::SeqCst);if let Some(j)=self.join.take(){if let Err(e)=j.join(){if !std::thread::panicking(){std::panic::resume_unwind(e);}}}}}
    #[test]
    fn health7_actual_loopback_check_save_status_errors_and_offline_reopen(){
        let(mut c,a,mut vault,h,scope,path,raw)=setup("http");let server=Server::start();
        c.health7_install(raw.as_bytes(),false,&mut Yes,&h,&h).unwrap();c.health9_upgrade(&mut Yes,&h,&h).unwrap();
        let checked=c.health7_direct(window(),false,&vault,&mut Yes,&h,&h,&||false).unwrap();assert_eq!(checked["health7"]["results"]["check"]["state"],"COMMITTED");assert_eq!(server.calls.load(Ordering::SeqCst),2);
        server.steps.store(73,Ordering::SeqCst);let saved=c.health7_direct(window(),true,&vault,&mut Yes,&h,&h,&||false).unwrap();let receipt=saved["health7"]["results"]["save"].clone();assert_eq!(receipt["state"],"COMMITTED");assert_eq!(receipt["receipt"]["record_count"],"2");assert_eq!(server.calls.load(Ordering::SeqCst),4);
        for (status,expected,diagnostic) in [(401,"REAUTH_REQUIRED","REAUTH_REQUIRED"),(403,"PROVIDER_ACCESS_DENIED","SCOPE_REJECTED"),(429,"PROVIDER_RATE_LIMITED","RATE_LIMITED")] {
            server.status.store(status,Ordering::SeqCst);assert_eq!(c.health7_direct(window(),false,&vault,&mut Yes,&h,&h,&||false).unwrap_err().code,expected);
            assert_eq!(c.state()["health7"]["results"]["check"]["diagnostic"],diagnostic);assert_eq!(c.state()["health7"]["results"]["save"],receipt);
        }
        let calls=server.calls.load(Ordering::SeqCst);drop(server);assert!(std::net::TcpListener::bind("127.0.0.1:18782").is_ok());
        assert_eq!(c.health7_query(&h).unwrap()["health7"]["results"]["save"],receipt);c.close().unwrap();
        let mut c=ConnectService::open(scope,&path,a,&mut vault,&h,&h).unwrap();let before=vault.0.borrow().clone();
        assert_eq!(c.health7_query(&h).unwrap()["health7"]["results"]["save"],receipt);assert_eq!(*vault.0.borrow(),before);assert_eq!(c.health7_window().unwrap_err().code,"CHECK_REQUIRED");assert_eq!(calls,7);c.close().unwrap();
    }
    // Only this freshly-created fixture's in-memory vault provides this key.
    fn fixture_database(path: &std::path::Path, vault: &MemoryVault) -> rusqlite::Connection {
        let key = vault.load(&ptds_cli::oura_credentials::namespace(path.to_str().unwrap(), "LOCAL_SPACE", "DATA_KEY")).unwrap();
        let db = rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
        db.key(None::<&str>, key.0.as_slice(), false).unwrap();
        db
    }

    // This fixture models a previously upgraded file. Its historical grant cannot authorize a new upgrade.
    // The isolated database uses fictional credentials and grants; only DDL is taken from
    // another, independently created synthetic Store. No data or account rows are copied.
    fn existing_health_schema_fixture(
        service: &mut ConnectService, base: &RuntimeAdmission, vault: &MemoryVault,
        path: &std::path::Path, clock: &Host, grant_id: &str, grant_digest: &str,
    ) {
        let (mut donor, _, donor_vault, time, _, donor_path, grant) = setup("config-ddl-donor");
        donor.health7_install(grant.as_bytes(), false, &mut Yes, &time, &time).unwrap();
        donor.health9_upgrade(&mut Yes, &time, &time).unwrap();
        donor.close().unwrap();
        let reference = fixture_database(&donor_path, &donor_vault);
        let triggers: Vec<String> = reference.prepare(
            "SELECT sql FROM sqlite_schema WHERE type='trigger' AND (name GLOB 'health9_delete_*' OR name GLOB 'health9_reserved_*' OR name GLOB 'health9_*_immutable_*' OR name='health9_redact_audit') ORDER BY name",
        ).unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        let app_id: i64 = reference.pragma_query_value(None, "application_id", |r| r.get(0)).unwrap();
        drop(reference);
        assert!(!triggers.is_empty());
        assert_eq!(service.health9_upgrade(&mut Yes, clock, clock).unwrap_err().code, "HEALTH7_BASIS");
        let mut db = fixture_database(path, vault);
        let revision: i64 = db.query_row("SELECT data_revision FROM space", [], |r| r.get(0)).unwrap();
        let payload = serde_json::json!({"from_schema":"8","schema":"9","contract":"0.10.0","data_revision":revision.to_string(),
            "grant_request":grant_id,"grant_digest":grant_digest,"base_file":base.file_digest(),"base_release":base.digest(),"installation":base.installation()});
        let mut confirm = service.flow.session.prepare_profile_action("HEALTH7_UPGRADE", payload, &base.profile(), &mut Yes, clock, clock).unwrap();
        confirm.consume(&service.flow.session, clock).unwrap();
        let context=service.flow.session.context().unwrap();
        db.pragma_update(None, "legacy_alter_table", true).unwrap();
        let tx=db.transaction().unwrap();
        tx.execute_batch(include_str!("../../ptds-sqlite/src/schema_v9.sql")).unwrap();
        tx.execute("INSERT INTO access_event(class,actor,session,operation,scope,channel,epoch,snapshot,history_snapshot,branch_snapshot,decision,recorded_at)
            SELECT 'MAINTENANCE',principal_id,?1,'HEALTH7_UPGRADE',?2,?3,policy_epoch,data_revision,history_revision,branch_id,'RELEASE_INTENT',?4 FROM space",
            rusqlite::params![context.session,confirm.request(),service.flow.session.release_channel().unwrap(),clock.utc()]).unwrap();
        let seq=tx.last_insert_rowid();
        tx.execute("INSERT INTO confirmation VALUES(?1,?2,?3)",rusqlite::params![confirm.request(),confirm.history().to_string(),clock.utc()]).unwrap();
        tx.execute("INSERT INTO health9_migration VALUES(1,?1,?2,?3)",rusqlite::params![confirm.request(),grant_id,seq]).unwrap();
        for table in ["source","observation","provider_page","provider_version","provider_receipt","provider_permission","confirmation"] {
            tx.execute_batch(&format!("DROP TRIGGER immutable_{table}_DELETE")).unwrap();
        }
        tx.execute_batch("DROP TRIGGER immutable_access_event_UPDATE").unwrap();
        for ddl in triggers { tx.execute_batch(&ddl).unwrap(); }
        tx.pragma_update(None,"application_id",app_id).unwrap();
        tx.pragma_update(None,"user_version",9).unwrap();
        tx.commit().unwrap();
    }

    #[test]
    fn base_replacement_preserves_preexisting_health9_and_original_requests() {
        use super::desktop_config;
        use aws_lc_rs::signature::{Ed25519KeyPair,KeyPair};
        use std::fs;
        let sandbox=PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap());
        let root=sandbox.join("configuration-compatibility");
        assert!(!root.exists());
        for name in ["spaces","backups","exports","fixtures"] {fs::create_dir_all(root.join(name)).unwrap();}
        let source=root.join("fixtures/initial.json");let alternate=root.join("fixtures/replacement.json");
        let key=Ed25519KeyPair::from_seed_unchecked(&[91;32]).unwrap();
        let public=key.public_key().as_ref();
        let host=Host(Cell::new(0));let now=ptds_app::connect_contract::unix(&host).unwrap();
        let mut release:serde_json::Value=serde_json::from_str(include_str!("../../../resources/connect/production-profile-template-v4.json")).unwrap();
        let data=&mut release["release"];
        data["format"]="PTDS-CONNECT-RELEASE/4-OURA-MOI-1".into();
        data["auth_origin"]="http://localhost:8780".into();data["vendor_origin"]="https://moi.ouraring.com".into();
        data["issued_unix"]=(now-60).to_string().into();data["expires_unix"]=(now+86400).to_string().into();data["new_access_enabled"]=true.into();
        let policy=&mut data["app_policy"];
        policy["app"]["app_id"]="ptds.fictional.config-test".into();
        policy["app"]["providers"][0]["client_id"]="8fe7708f-a7f2-429f-8085-fe524facaef5".into();
        policy["app"]["providers"][1]["client_id"]="".into();policy["app"]["providers"][1]["status"]="UNCONFIGURED".into();
        policy["policy"]["connection_scope"]["service_origin"]="http://localhost:8780".into();
        policy["policy"]["connection_scope"]["basis_sha256"]="a".repeat(64).into();
        release["signature"]=hex(key.sign(&canonical::bytes(&release["release"]).unwrap()).as_ref()).into();
        let initial=canonical::bytes(&release).unwrap();
        let mut changed=initial.clone();changed.push(b' ');
        fs::write(&source,&initial).unwrap();fs::write(&alternate,&changed).unwrap();
        let installed=root.join("release.json");
        let admission=|bytes:&[u8]|RuntimeAdmission::historical_configuration(bytes,public,&"d".repeat(32)).unwrap();
        let base=admission(&initial);let altered=admission(&changed);
        assert_eq!(base.digest(),altered.digest());assert_ne!(base.file_digest(),altered.file_digest());
        let apply=|p:&std::path::Path|desktop_config::prepare(p,&root,public,now).unwrap().install(&root,public,now,&||false);
        apply(&source).unwrap();
        let scope=HostStorageScope::connect_production(&root).unwrap();
        let path=scope.target("spaces","local-assets").unwrap();
        let mut vault=MemoryVault::default();
        let mut service=ConnectService::create(scope.clone(),&path,base.clone(),&mut vault,&mut Yes,&host,&host).unwrap();
        // A live ordinary v8 retains its supported replacement path; cancel writes nothing.
        let preview=||desktop_config::prepare_for_space(&alternate,&root,public,now,Some(&service.flow.store)).unwrap();
        assert_eq!(preview().install_for_space(&root,public,now,&||true,Some(&service.flow.store)).unwrap_err().code,"CANCELLED");
        assert_eq!(fs::read(&installed).unwrap(),initial);
        preview().install_for_space(&root,public,now,&||false,Some(&service.flow.store)).unwrap();
        assert_eq!(fs::read(&installed).unwrap(),changed);
        assert_eq!(desktop_config::lock_installed_base(&root,&base).unwrap_err().code,"CONFIGURATION_CHANGED");
        desktop_config::prepare_for_space(&source,&root,public,now,Some(&service.flow.store)).unwrap()
            .install_for_space(&root,public,now,&||false,Some(&service.flow.store)).unwrap();
        let pending_before_upgrade=preview();
        service.authorize(&mut Moi,&mut vault,&host,&host,&||false).unwrap();
        let context=service.flow.session.context().unwrap();
        let fx:serde_json::Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
        let mut grant:SignedHealth7Grant=serde_json::from_str(fx["signed"]["grant_file"].as_str().unwrap()).unwrap();
        let g=&mut grant.grant;
        g.environment="PRODUCTION".into();g.client_id="8fe7708f-a7f2-429f-8085-fe524facaef5".into();g.installation=base.installation().into();
        g.base_file_sha256=base.file_digest().into();g.base_release_digest=base.digest().into();
        g.asset_profile_digest=base.profile().digest().unwrap();g.issuer_key_sha256=canonical::sha256(public);
        g.space=context.space.clone();g.principal=context.principal.clone();g.branch=context.branch.clone();g.epoch=context.epoch.clone();
        grant.signature=hex(key.sign(&canonical::bytes(&canonical::value(g).unwrap()).unwrap()).as_ref());
        let raw=serde_json::to_vec(&grant).unwrap();
        base.check_health_profile().unwrap();
        assert_eq!(service.health7_install(&raw,false,&mut Yes,&host,&host).unwrap_err().code,"HEALTH7_BASIS");
        assert!(service.flow.store.health7_installed(&service.flow.session,&host.utc()).unwrap().is_none());
        // Model the control that an earlier reader already committed, just as
        // existing_health_schema_fixture below models its historical v9 migration.
        let historical=ptds_app::connect_contract::Health7Control{format:"PTDS-HEALTH7-CONTROL/1".into(),
            operation:"HEALTH7_INSTALL".into(),control_revision:"1".into(),previous_request:None,
            grant_file:String::from_utf8(raw.clone()).unwrap(),grant_file_sha256:canonical::sha256(&raw),grant_digest:grant.grant.digest().unwrap()};
        let mut action=service.flow.session.prepare_profile_action("HEALTH7_INSTALL",canonical::value(&historical).unwrap(),&base.profile(),&mut Yes,&host,&host).unwrap();
        action.consume(&service.flow.session,&host).unwrap();
        let mut db=fixture_database(&path,&vault);let tx=db.transaction().unwrap();
        tx.execute("UPDATE space SET history_dirty=1",[]).unwrap();
        tx.execute("INSERT INTO access_event(class,actor,session,operation,scope,channel,epoch,snapshot,history_snapshot,branch_snapshot,decision,recorded_at)
            SELECT 'MAINTENANCE',principal_id,?1,'PROVIDER_CONTROL',?2,'LOCAL_CONTROL',policy_epoch,data_revision,history_revision,branch_id,'RELEASE_INTENT',?3 FROM space",
            rusqlite::params![service.flow.session.context().unwrap().session,action.request(),host.utc()]).unwrap();
        let seq=tx.last_insert_rowid();
        tx.execute("INSERT INTO job SELECT ?1,'PROVIDER_CONTROL','PUBLISHED',?2,data_revision,?3,?4 FROM space",
            rusqlite::params![action.request(),canonical::value(service.flow.session.context().unwrap()).unwrap().to_string(),
                serde_json::json!({"command_digest":action.digest(),"health7":historical}).to_string(),seq]).unwrap();
        tx.execute("INSERT INTO confirmation VALUES(?1,?2,?3)",rusqlite::params![action.request(),action.history().to_string(),host.utc()]).unwrap();
        tx.commit().unwrap();drop(db);
        let oauth=service.flow.store.connection_attempt_for(&service.flow.session,Some("OURA"),true,&host.utc()).unwrap().unwrap()["request_id"].as_str().unwrap().to_owned();
        let control=service.flow.store.health7_installed(&service.flow.session,&host.utc()).unwrap().unwrap()["request_id"].as_str().unwrap().to_owned();
        existing_health_schema_fixture(&mut service,&base,&vault,&path,&host,&control,&grant.grant.digest().unwrap());
        let before_rows=physical_counts(&fixture_database(&path,&vault));
        assert_eq!(pending_before_upgrade.install_for_space(&root,public,now,&||false,Some(&service.flow.store)).unwrap_err().code,"CONFIGURATION_HEALTH_BASE_PINNED");
        assert_eq!(desktop_config::prepare_for_space(&alternate,&root,public,now,Some(&service.flow.store)).err().unwrap().code,"CONFIGURATION_HEALTH_BASE_PINNED");
        assert_eq!(fs::read(&installed).unwrap(),initial);
        service.close().unwrap();
        let reopen=|v:&mut MemoryVault|{
            ConnectService::open(scope.clone(),&path,admission(&fs::read(&installed).unwrap()),v,&host,&host)
        };
        let check_requests=|s:&mut ConnectService| {
            assert_eq!(s.flow.store.local_storage_version().unwrap()["schema"],9);
            assert_eq!(s.flow.store.request_status(&s.flow.session,&oauth,&host.utc()).unwrap()["state"],"PUBLISHED");
            assert_eq!(s.flow.store.request_status(&s.flow.session,&control,&host.utc()).unwrap()["state"],"COMMITTED");
        };
        let mut opened=reopen(&mut vault).unwrap();
        check_requests(&mut opened);opened.close().unwrap();
        assert_eq!(desktop_config::prepare(&alternate,&root,public,now).err().unwrap().code,"CONFIGURATION_SPACE_UNVERIFIED");
        let current=desktop_config::prepare(&source,&root,public,now).unwrap();
        let lock=desktop_config::lock_installed_base(&root,&base).unwrap();
        assert_eq!(current.install(&root,public,now,&||false).unwrap_err().code,"CONFIGURATION_BUSY");
        drop(lock);
        apply(&source).unwrap();
        assert_eq!(fs::read(&installed).unwrap(),initial);
        assert_eq!(physical_counts(&fixture_database(&path,&vault)),before_rows);
        let mut reopened=reopen(&mut vault).unwrap();check_requests(&mut reopened);reopened.close().unwrap();
        println!("Verified signature, raw digest change, v8 allowed/cancel, migration race, open and unopened v9 refusal, identical install and offline same-request reopen.");

    }

    fn physical_counts(db: &rusqlite::Connection) -> [i64; 6] {
        db.query_row("SELECT (SELECT count(*) FROM source), (SELECT count(*) FROM provider_page),
            (SELECT count(*) FROM observation), (SELECT count(*) FROM provider_version),
            (SELECT count(*) FROM job WHERE kind='PROVIDER_CHECK'), (SELECT count(*) FROM provider_receipt)",
            [], |r| Ok([r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?])).unwrap()
    }

    #[test]
    fn health9_upgrade_and_erase_same_physical_space() {
        use std::os::unix::fs::MetadataExt;
        let (mut c,a,mut vault,h,scope,path,raw)=setup("health9-main");
        let oauth=c.flow.store.connection_attempt_for(&c.flow.session,Some("OURA"),true,&h.utc()).unwrap().unwrap();
        let connection=oauth["connection_id"].as_str().unwrap().to_owned();
        let slots=vault.0.borrow().clone();
        let inode=std::fs::metadata(path.join("space.sqlite3")).unwrap().ino();
        c.health7_install(raw.as_bytes(),false,&mut Yes,&h,&h).unwrap();
        assert_eq!(c.health9_upgrade(&mut No,&h,&h).unwrap_err().code,"CANCELLED");
        assert_eq!(c.flow.store.local_storage_version().unwrap()["schema"],8);
        let copy=scope.root().join("backups/fixture-controlled-copy");
        std::fs::write(&copy,b"SYNTHETIC").unwrap();
        assert_eq!(c.health9_upgrade(&mut Yes,&h,&h).unwrap_err().code,"HEALTH9_CONTROLLED_COPY");
        std::fs::remove_file(copy).unwrap();
        let db=fixture_database(&path,&vault);
        db.execute_batch("CREATE TRIGGER fixture_migration BEFORE INSERT ON confirmation WHEN json_extract(NEW.body,'$.operation')='HEALTH7_UPGRADE' BEGIN SELECT RAISE(ABORT,'fixture'); END").unwrap();
        assert_eq!(c.health9_upgrade(&mut Yes,&h,&h).unwrap_err().code,"CONSTRAINT_REJECTED");
        assert_eq!(c.flow.store.local_storage_version().unwrap()["schema"],8);
        assert_eq!(db.query_row("SELECT count(*) FROM sqlite_schema WHERE name GLOB 'health9_*'",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        db.execute_batch("DROP TRIGGER fixture_migration").unwrap(); drop(db);
        let upgrade=c.health9_upgrade(&mut Yes,&h,&h).unwrap();
        assert_eq!(upgrade["state"],"COMMITTED");
        assert_eq!(c.flow.store.local_storage_version().unwrap()["contract"],"0.10.0");
        assert_eq!(std::fs::metadata(path.join("space.sqlite3")).unwrap().ino(),inode);
        assert_eq!(*vault.0.borrow(),slots);
        let csv=b"metric_id,value_state,value,unit,time_kind,observed_at,observed_date,utc_offset,nature,trust_tier,trust_basis,note\nEXAMPLE.DURATION,EXACT,1025,ms,UNKNOWN,,,,SYNTHETIC,UNASSESSED,,SYNTHETIC-INDEPENDENT-SOURCE\n";
        let csv_preview=c.flow.session.preview(csv.to_vec(),&h,&h,&||false).unwrap();
        let mut csv_save=c.flow.session.prepare_save(&csv_preview,&mut Yes,&h).unwrap();
        let csv_receipt=c.flow.store.save(&c.flow.session,&mut csv_save,&h,&||false).unwrap();
        let server=Server::start();
        let mut saves=Vec::new();
        let mut previous_preview=None;
        for (steps,w) in [(65,window()),(76,window()),(81,Window{start_day:"2026-11-13".into(),end_day:"2026-11-19".into(),last_completed_vendor_day:"2026-11-19".into()})] {
            server.steps.store(steps,Ordering::SeqCst);
            c.health7_direct(w.clone(),false,&vault,&mut Yes,&h,&h,&||false).unwrap();
            let saved=c.health7_direct(w,true,&vault,&mut Yes,&h,&h,&||false).unwrap();
            let receipt=&saved["health7"]["results"]["save"];
            assert_eq!(receipt["state"],"COMMITTED");
            saves.push(receipt["request_id"].as_str().unwrap().to_owned());
            if saves.len()==1 {
                let selection=c.flow.store.health9_erase_preview(&c.flow.session,&connection).unwrap();
                previous_preview=Some(c.flow.session.prepare_profile_action("HEALTH7_ERASE",selection,&a.profile(),&mut Yes,&h,&h).unwrap());
            }
        }
        let err=c.flow.store.health9_erase(&c.flow.session,&connection,previous_preview.as_mut().unwrap(),&h).unwrap_err();
        assert_eq!(err.code,"HEALTH9_SNAPSHOT_CHANGED");
        // A second Oura connection returns identical vendor IDs and values. Its
        // own sources, facts, receipt and credential slots must all survive.
        c.authorize(&mut Moi,&mut vault,&h,&h,&||false).unwrap();
        let other=binding(&mut c,&h);assert_ne!(connection,other.connection_id);
        c.health7_direct(window(),false,&vault,&mut Yes,&h,&h,&||false).unwrap();
        let other_save=c.health7_direct(window(),true,&vault,&mut Yes,&h,&h,&||false).unwrap()["health7"]["results"]["save"].clone();
        let slots=vault.0.borrow().clone();
        drop(server);c.close().unwrap();
        let mut c=ConnectService::open(scope.clone(),&path,a.clone(),&mut vault,&h,&h).unwrap();
        for id in &saves{assert_eq!(c.flow.store.request_status(&c.flow.session,id,&h.utc()).unwrap()["state"],"COMMITTED");}
        assert_eq!(c.health9_erase(&connection,&mut No,&h,&h).unwrap_err().code,"CANCELLED");
        let db=fixture_database(&path,&vault);
        let before=physical_counts(&db);
        assert!(before[0]>=4 && before[2]>=3);
        db.execute_batch("CREATE TRIGGER fixture_erase BEFORE DELETE ON provider_page BEGIN SELECT RAISE(ABORT,'fixture'); END").unwrap();
        assert_eq!(c.health9_erase(&connection,&mut Yes,&h,&h).unwrap_err().code,"CONSTRAINT_REJECTED");
        assert_eq!(physical_counts(&db),before);
        let id:String=db.query_row("SELECT request_id FROM health9_erasure WHERE state='INTENT'",[],|r|r.get(0)).unwrap();
        db.execute_batch("DROP TRIGGER fixture_erase").unwrap();
        for (create,drop_sql) in [
            ("CREATE TRIGGER fixture_source BEFORE DELETE ON source BEGIN SELECT RAISE(ABORT,'fixture'); END","DROP TRIGGER fixture_source"),
            ("CREATE TRIGGER fixture_applied BEFORE UPDATE ON health9_erasure WHEN NEW.state='CLEANUP_PENDING' BEGIN SELECT RAISE(ABORT,'fixture'); END","DROP TRIGGER fixture_applied")
        ]{
            db.execute_batch(create).unwrap();
            assert_eq!(c.health9_resume(&id,&h).unwrap_err().code,"CONSTRAINT_REJECTED");
            assert_eq!(physical_counts(&db),before);
            db.execute_batch(drop_sql).unwrap();
        }
        let erased=c.health9_resume(&id,&h).unwrap();
        assert_eq!(erased["state"],"CLEANUP_PENDING");
        assert_eq!(physical_counts(&db),[3,2,3,2,1,1]);
        let remaining:Vec<u8>=db.query_row("SELECT original FROM source WHERE source_id=?1",[&csv_receipt.source_id],|r|r.get(0)).unwrap();
        assert_eq!(remaining,csv);
        assert_eq!(c.flow.store.request_status(&c.flow.session,other_save["request_id"].as_str().unwrap(),&h.utc()).unwrap(),other_save);
        assert_eq!(db.query_row("SELECT count(*) FROM provider_version WHERE connection_id=?1",[&connection],|r|r.get::<_,i64>(0)).unwrap(),0);
        assert_eq!(db.query_row("SELECT count(*) FROM provider_version WHERE connection_id=?1",[&other.connection_id],|r|r.get::<_,i64>(0)).unwrap(),2);
        for old in &saves{let r=c.flow.store.request_status(&c.flow.session,old,&h.utc()).unwrap();assert_eq!(r["state"],"ERASED");assert_eq!(r["erasure_request"],id);}
        assert_eq!(c.health9_resume(&id,&h).unwrap()["state"],"CLEANUP_PENDING");
        assert_eq!(c.flow.store.request_status(&c.flow.session,oauth["request_id"].as_str().unwrap(),&h.utc()).unwrap()["state"],"PUBLISHED");
        drop(db);c.close().unwrap();
        let mut c=ConnectService::open(scope,&path,a,&mut vault,&h,&h).unwrap();
        assert_eq!(c.flow.store.request_status(&c.flow.session,&id,&h.utc()).unwrap()["state"],"CLEANUP_PENDING");
        assert_eq!(*vault.0.borrow(),slots);
        c.close().unwrap();
    }

    #[test]
    #[ignore = "child of the isolated cross-process SQLCipher recovery test"]
    fn health9_fixture_worker() {
        use std::io::Read;
        let root=PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap());
        assert!(root.starts_with(PathBuf::from(std::env::var_os("PTDS_HEALTH7_ROOT").unwrap()).join("runtime")));
        let scope=HostStorageScope::connect_synthetic(&root.join("cross-process")).unwrap();
        let path=scope.target("spaces","health7").unwrap();
        let h=Host(Cell::new(9000));let ids=ptds_cli::connect_service::NativeIds;
        let f:serde_json::Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
        let a=RuntimeAdmission::engineering(f["signed"]["base_file"].as_str().unwrap().as_bytes(),&unhex(f["signed"]["public_key"].as_str().unwrap()).unwrap(),&"d".repeat(32),1794528000).unwrap();
        let mut vault=MemoryVault::default();
        *vault.0.borrow_mut()=serde_json::from_reader(std::io::stdin().take(65536)).unwrap();
        let mut c=ConnectService::open(scope,&path,a,&mut vault,&ids,&h).unwrap();
        let evidence=root.join("recovery-ids.json");
        match std::env::var("PTDS_H9_PHASE").unwrap().as_str(){
            phase @ ("populate"|"refill")=>{
                if phase=="populate" {c.health9_upgrade(&mut Yes,&ids,&h).unwrap();}
                let server=Server::start();
                c.health7_direct(window(),false,&vault,&mut Yes,&ids,&h,&||false).unwrap();
                let result=c.health7_direct(window(),true,&vault,&mut Yes,&ids,&h,&||false).unwrap();
                let save=&result["health7"]["results"]["save"];
                let conn=binding(&mut c,&h);
                std::fs::write(evidence,serde_json::to_vec(&serde_json::json!({"save":save["request_id"],"connection":conn.connection_id})).unwrap()).unwrap();
                assert_eq!(server.calls.load(Ordering::SeqCst),4);
            }
            "finish-erasure"=>{
                let info:serde_json::Value=serde_json::from_slice(&std::fs::read(&evidence).unwrap()).unwrap();
                let id=info["erase"].as_str().unwrap();
                assert_eq!(c.health9_resume(id,&h).unwrap()["state"],"ERASED");
                assert_eq!(c.flow.store.request_status(&c.flow.session,id,&h.utc()).unwrap()["state"],"ERASED");
            }
            "reused-slot"=>{
                assert!(!c.flow.store.page(&c.flow.session,0,&h.utc()).unwrap().is_empty());
                let slot=path.join("health9-view-0.lock");let keep=path.join("fixture-old-slot");
                std::fs::rename(&slot,&keep).unwrap();
                std::fs::File::create_new(&slot).unwrap();
                assert_eq!(c.flow.store.page(&c.flow.session,0,&h.utc()).unwrap_err().code,"HEALTH9_VIEW_BUSY");
                std::fs::rename(&keep,&slot).unwrap();
                assert!(!c.flow.store.page(&c.flow.session,0,&h.utc()).unwrap().is_empty());
            }
            "erase"=>{
                let mut info:serde_json::Value=serde_json::from_slice(&std::fs::read(&evidence).unwrap()).unwrap();
                let db=fixture_database(&path,&vault);
                db.execute_batch("CREATE TRIGGER fixture_receipt_delivery BEFORE INSERT ON access_event WHEN NEW.operation='REQUEST_STATUS' AND EXISTS
                    (SELECT 1 FROM health9_erasure WHERE request_id=NEW.scope AND state='CLEANUP_PENDING') BEGIN SELECT RAISE(ABORT,'fixture delivery'); END").unwrap();
                assert_eq!(c.health9_erase(info["connection"].as_str().unwrap(),&mut Yes,&ids,&h).unwrap_err().code,"AUDIT_UNAVAILABLE");
                info["erase"]=serde_json::json!(db.query_row("SELECT request_id FROM health9_erasure WHERE state='CLEANUP_PENDING'",[],|r|r.get::<_,String>(0)).unwrap());
                assert_eq!(physical_counts(&db),[0;6]);
                db.execute_batch("DROP TRIGGER fixture_receipt_delivery").unwrap();
                std::fs::write(evidence,serde_json::to_vec(&info).unwrap()).unwrap();
            }
            _=>panic!("unexpected fixture phase")
        }
        c.close().unwrap();
    }

    #[test]
    fn health9_cleanup_old_reader_lost_reply_and_reingestion() {
        use std::{io::Write, process::{Command,Stdio}};
        let (mut c,a,mut vault,h,scope,path,raw)=setup("cross-process");
        c.health7_install(raw.as_bytes(),false,&mut Yes,&h,&h).unwrap();c.close().unwrap();
        let root=PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap());
        let worker=|phase:&str|{
            let mut child=Command::new(std::env::current_exe().unwrap()).args(["health7::health9_fixture_worker","--exact","--ignored","--nocapture"])
                .env("PTDS_H9_PHASE",phase).stdin(Stdio::piped()).spawn().unwrap();
            let mut pipe=child.stdin.take().unwrap();serde_json::to_writer(&mut pipe,&*vault.0.borrow()).unwrap();pipe.flush().unwrap();drop(pipe);
            assert!(child.wait().unwrap().success());
        };
        worker("populate");
        let db=fixture_database(&path,&vault);
        db.execute_batch("BEGIN").unwrap();
        assert_eq!(physical_counts(&db),[2,2,2,2,1,1]);
        worker("erase");
        let info:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join("recovery-ids.json")).unwrap()).unwrap();
        let id=info["erase"].as_str().unwrap();
        let mut c=ConnectService::open(scope.clone(),&path,a.clone(),&mut vault,&h,&h).unwrap();
        assert_eq!(c.flow.store.request_status(&c.flow.session,id,&h.utc()).unwrap()["state"],"CLEANUP_PENDING");
        assert_eq!(c.health9_resume(id,&h).unwrap()["state"],"CLEANUP_PENDING");
        assert_eq!(physical_counts(&db),[2,2,2,2,1,1]);
        db.execute_batch("ROLLBACK").unwrap();drop(db);
        let copy=scope.root().join("exports/unclassified");
        std::fs::write(&copy,b"SYNTHETIC-MIXED-COPY").unwrap();
        assert_eq!(c.health9_resume(id,&h).unwrap()["state"],"CLEANUP_PENDING");
        assert_eq!(std::fs::read(&copy).unwrap(),b"SYNTHETIC-MIXED-COPY");std::fs::remove_file(copy).unwrap();
        let db=fixture_database(&path,&vault);
        db.execute_batch("CREATE TRIGGER fixture_cleanup_io BEFORE UPDATE ON health9_erasure WHEN NEW.state='ERASED' BEGIN SELECT RAISE(ABORT,'fixture cleanup'); END").unwrap();
        assert_eq!(c.health9_resume(id,&h).unwrap_err().code,"CONSTRAINT_REJECTED");
        assert_eq!(c.flow.store.request_status(&c.flow.session,id,&h.utc()).unwrap()["state"],"CLEANUP_PENDING");
        db.execute_batch("DROP TRIGGER fixture_cleanup_io").unwrap();
        assert_eq!(c.health9_resume(id,&h).unwrap()["state"],"ERASED");
        assert_eq!(c.health9_resume(id,&h).unwrap()["state"],"ERASED");
        assert_eq!(db.query_row("SELECT count(*) FROM health9_erasure WHERE intent IS NOT NULL OR connection_id IS NOT NULL OR view_inode IS NOT NULL",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        let original=info["save"].as_str().unwrap();
        assert_eq!(c.flow.store.request_status(&c.flow.session,original,&h.utc()).unwrap()["erasure_request"],id);
        let server=Server::start();
        assert_eq!(c.health7_direct(window(),true,&vault,&mut Yes,&h,&h,&||false).unwrap_err().code,"CHECK_REQUIRED");
        assert_eq!(server.calls.load(Ordering::SeqCst),0);
        c.health7_direct(window(),false,&vault,&mut Yes,&h,&h,&||false).unwrap();
        let fresh=c.health7_direct(window(),true,&vault,&mut Yes,&h,&h,&||false).unwrap();
        assert_eq!(fresh["health7"]["results"]["save"]["state"],"COMMITTED");
        assert_ne!(fresh["health7"]["results"]["save"]["request_id"],original);
        assert_eq!(server.calls.load(Ordering::SeqCst),4);drop(server);
        assert_eq!(c.flow.store.request_status(&c.flow.session,original,&h.utc()).unwrap()["state"],"ERASED");
        assert!(db.execute("DELETE FROM health9_erased_request WHERE old_id=?1",[original]).is_err());
        assert!(db.execute("INSERT INTO health9_erased_request SELECT old_id,erasure_id,kind,data_revision,link_seq FROM health9_erased_request LIMIT 1",[]).is_err());
        c.close().unwrap();
        // Corrupt only this disposable synthetic database. Restore the exact guard
        // before opening, so rejection proves relation closure rather than DDL drift.
        let trigger:String=db.query_row("SELECT sql FROM sqlite_schema WHERE name='health9_erased_request_immutable_DELETE'",[],|r|r.get(0)).unwrap();
        db.execute_batch("BEGIN;DROP TRIGGER health9_erased_request_immutable_DELETE").unwrap();
        db.execute("DELETE FROM health9_erased_request WHERE old_id=?1",[original]).unwrap();
        db.execute_batch(&trigger).unwrap();db.execute_batch("COMMIT").unwrap();drop(db);
        assert_eq!(ConnectService::open(scope,&path,a,&mut vault,&h,&h).err().unwrap().code,"HISTORY_CLOSURE_ERROR");
    }

    #[test]
    fn viewer_generation_reuses_physical_slot_only_after_its_inode_is_verified() {
        use std::io::Write;
        use std::process::{Command,Stdio};
        let (mut c,_,vault,h,_,path,raw)=setup("cross-process");
        c.health7_install(raw.as_bytes(),false,&mut Yes,&h,&h).unwrap();
        c.close().unwrap();
        let child=|phase:&str|{
            let mut job=Command::new(std::env::current_exe().unwrap())
                .args(["health7::health9_fixture_worker","--exact","--ignored","--nocapture"])
                .env("PTDS_H9_PHASE",phase).stdin(Stdio::piped()).spawn().unwrap();
            let mut pipe=job.stdin.take().unwrap();
            serde_json::to_writer(&mut pipe,&*vault.0.borrow()).unwrap();
            pipe.flush().unwrap();drop(pipe);assert!(job.wait().unwrap().success());
        };
        child("populate");
        let database=fixture_database(&path,&vault);
        for generation in 1..=2 {
            child("erase");child("finish-erasure");
            let count:i64=database.query_row("SELECT count(*) FROM health9_erasure WHERE state='ERASED'",[],|r|r.get(0)).unwrap();
            assert_eq!(count,generation);
            child("refill");
        }
        child("reused-slot");
    }
    #[test]
    fn health7_first_save_reply_lost_after_commit_recovers_original() {
        let (mut service, admission, mut vault, clock, scope, path, grant) = setup("first-reply");
        let server = Server::start();
        service.health7_install(grant.as_bytes(), false, &mut Yes, &clock, &clock).unwrap();
        service.health9_upgrade(&mut Yes,&clock,&clock).unwrap();
        service.health7_direct(window(), false, &vault, &mut Yes, &clock, &clock, &|| false).unwrap();
        let db = fixture_database(&path, &vault);
        // Armed BEFORE SAVE. No host success has been produced. The trigger can
        // fire only when the SYNC, its terminal receipt and both pages were committed.
        db.execute_batch("CREATE TRIGGER fixture_first_reply BEFORE INSERT ON access_event
            WHEN NEW.operation='REQUEST_STATUS' AND EXISTS(SELECT 1 FROM job j
            JOIN provider_receipt r ON j.job_id=r.request_id WHERE j.job_id=NEW.scope
            AND j.kind='PROVIDER_SYNC' AND j.state='COMMITTED' AND
            (SELECT count(*) FROM provider_page WHERE request_id=j.job_id)=2)
            BEGIN SELECT RAISE(ABORT,'FIXTURE_POST_COMMIT_FIRST_REPLY'); END;").unwrap();
        let first = service.health7_direct(window(), true, &vault, &mut Yes, &clock, &clock, &|| false);
        assert_eq!(first.unwrap_err().code, "REQUEST_STATUS_UNKNOWN");
        let unknown = service.state();
        assert_eq!(unknown["health7"]["phase"], "REQUEST_STATUS_UNKNOWN");
        assert!(unknown["health7"]["results"].is_null());
        assert_eq!(service.health7_window().unwrap_err().code, "CHECK_REQUIRED");
        let id: String = db.query_row("SELECT job_id FROM job WHERE kind='PROVIDER_SYNC' AND state='COMMITTED'", [], |r|r.get(0)).unwrap();
        let total:i64=db.query_row("SELECT count(*) FROM job WHERE kind='PROVIDER_SYNC'",[],|r|r.get(0)).unwrap();
        assert_eq!(total,1);
        assert_eq!(physical_counts(&db), [2,2,2,2,1,1]);
        assert_eq!(server.calls.load(Ordering::SeqCst), 4);
        db.execute_batch("DROP TRIGGER fixture_first_reply").unwrap();
        let receipt = service.health7_query(&clock).unwrap()["health7"]["results"]["save"].clone();
        assert_eq!(receipt["state"],"COMMITTED"); assert_eq!(receipt["request_id"],id);
        assert_eq!(service.flow.store.request_status(&service.flow.session,&id,&clock.utc()).unwrap(),receipt);
        assert_eq!(server.calls.load(Ordering::SeqCst), 4);
        drop(server); service.close().unwrap();
        let mut reopened = ConnectService::open(scope,&path,admission,&mut vault,&clock,&clock).unwrap();
        assert_eq!(reopened.health7_query(&clock).unwrap()["health7"]["results"]["save"],receipt);
        assert_eq!(physical_counts(&db), [2,2,2,2,1,1]);
        reopened.close().unwrap();
    }

    #[test]
    fn health7_value_errors_fail_closed_and_survive_query_and_reopen() {
        for (fixture, error, tag) in [(901,"PROVIDER_VALUE_NOT_EXACT","negative-steps"),(902,"PROVIDER_DURATION_CONFLICT","conflicting-duration")] {
            let (mut service, admission, mut vault, clock, scope, path, grant) = setup(tag);
            let server = Server::start();
            service.health7_install(grant.as_bytes(),false,&mut Yes,&clock,&clock).unwrap();
            service.health9_upgrade(&mut Yes,&clock,&clock).unwrap();
            server.status.store(fixture,Ordering::SeqCst);
            assert_eq!(service.health7_direct(window(),false,&vault,&mut Yes,&clock,&clock,&||false).unwrap_err().code,error);
            let check=service.health7_query(&clock).unwrap()["health7"]["results"]["check"].clone();
            assert_eq!(check["state"],"FAILED");assert_eq!(check["diagnostic"],"INVALID_VALUE");
            let check_id=check["request_id"].as_str().unwrap().to_owned();
            server.status.store(200,Ordering::SeqCst);
            service.health7_direct(window(),false,&vault,&mut Yes,&clock,&clock,&||false).unwrap();
            server.status.store(fixture,Ordering::SeqCst);
            assert_eq!(service.health7_direct(window(),true,&vault,&mut Yes,&clock,&clock,&||false).unwrap_err().code,error);
            let save=service.health7_query(&clock).unwrap()["health7"]["results"]["save"].clone();
            assert_eq!(save["state"],"FAILED");assert_eq!(save["diagnostic"],"INVALID_VALUE");assert!(save["receipt"].is_null());
            let db=fixture_database(&path,&vault);
            assert_eq!(physical_counts(&db),[0,0,0,0,2,0]);
            drop(server);service.close().unwrap();
            let mut reopened=ConnectService::open(scope,&path,admission,&mut vault,&clock,&clock).unwrap();
            assert_eq!(reopened.health7_query(&clock).unwrap()["health7"]["results"]["save"],save);
            assert_eq!(reopened.flow.store.request_status(&reopened.flow.session,&check_id,&clock.utc()).unwrap(),check);
            assert_eq!(reopened.health7_window().unwrap_err().code,"CHECK_REQUIRED");reopened.close().unwrap();
        }
    }

    #[test]
    fn health9_package8_rejects_new_and_mixed_tuples_before_content() {
        use ptds_app::ports::{PackageRead, PackageSink};
        use serde_json::{Value, json};
        struct Metadata(Value);
        impl PackageRead for Metadata {
            fn metadata(&mut self) -> ptds_app::Result<Value> { Ok(self.0.clone()) }
            fn page(&mut self, _: &str, _: u64) -> ptds_app::Result<Vec<Value>> { panic!("body read") }
            fn source(&mut self, _: &str) -> ptds_app::Result<(Value, Option<Vec<u8>>)> { panic!("source read") }
        }
        struct Unopened;
        impl PackageSink for Unopened {
            fn start(&mut self, _: &str) -> ptds_app::Result<()> { panic!("sink opened") }
            fn write(&mut self, _: &[u8]) -> ptds_app::Result<()> { panic!("content written") }
            fn finish(&mut self) -> ptds_app::Result<()> { panic!("sink finished") }
        }
        for (schema, contract) in [("9", "0.10.0"), ("8", "0.10.0"), ("9", "0.9.0")] {
            for operation in ["EXPORT_JSON", "EXPORT_CSV"] {
                let mut reader = Metadata(json!({"schema":schema,"contract":contract}));
                let error = ptds_app::export::package(&mut reader, &mut Unopened, "synthetic", operation, None, &|| false).unwrap_err();
                assert_eq!(error.code, "UNSUPPORTED_SCHEMA");
            }
        }
    }

    #[test]
    fn health9_v8_compatibility_and_old_reader_refusal_before_write(){
        use std::{io::Write,process::{Command,Stdio}};
        let (mut c,a,mut vault,h,scope,path,raw)=setup("old-reader");
        c.health7_install(raw.as_bytes(),false,&mut Yes,&h,&h).unwrap();
        let dummy=setup("v8-ordinary");
        dummy.0.close().unwrap();
        let probe=PathBuf::from(std::env::var_os("PTDS_HEALTH7_OLD_PROBE").expect("bound frozen 0.2.7 reader"));
        let read_old=|path:&std::path::Path,vault:&MemoryVault| {
            let key=vault.load(&ptds_cli::oura_credentials::namespace(path.to_str().unwrap(),"LOCAL_SPACE","DATA_KEY")).unwrap();
            let mut child=Command::new(&probe).arg(path).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            child.stdin.take().unwrap().write_all(&key.0).unwrap();
            let out=child.wait_with_output().unwrap();assert!(out.status.success());String::from_utf8(out.stdout).unwrap()
        };
        assert_eq!(read_old(&dummy.5,&dummy.2).trim(),"SUPPORTED_V8");
        assert_eq!(c.health7_direct(window(),false,&vault,&mut Yes,&h,&h,&||false).unwrap_err().code,"HEALTH9_UPGRADE_REQUIRED");
        c.health9_upgrade(&mut Yes,&h,&h).unwrap();
        let action=c.flow.session.prepare_action("EXPORT_JSON",serde_json::json!({}),&mut Yes,&h,&h);
        if let Ok(mut action)=action {
            assert_eq!(c.flow.store.begin_maintenance(&c.flow.session,&mut action,&h).err().unwrap().code,"ASSET_CAPABILITY_NOT_ADMITTED");
        } else {panic!("expected maintenance review");}
        c.close().unwrap();
        let logical=|p:&std::path::Path| {
            let db=fixture_database(p,&vault);
            db.query_row("SELECT data_revision,history_revision,(SELECT count(*) FROM access_event),(SELECT count(*) FROM job) FROM space",
                [],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?))).unwrap()
        };
        let before=logical(&path);
        let bytes=std::fs::read(path.join("space.sqlite3")).unwrap();
        assert_eq!(read_old(&path,&vault).trim(),"UNSUPPORTED_SCHEMA");
        assert_eq!(std::fs::read(path.join("space.sqlite3")).unwrap(),bytes);
        assert_eq!(logical(&path),before);
        let key=ptds_cli::oura_credentials::local_data_key(&mut vault,&path,false).unwrap();
        assert_eq!(ptds_sqlite::Store::open_encrypted(scope.clone(),&path,&key).err().unwrap().code,"UNSUPPORTED_SCHEMA");
        // An explicitly manufactured negative backup inside this fixture: one
        // manifest honestly says 9, the other claims 8 over the very same v9 bytes.
        let backup=scope.root().join("backups/manufactured");std::fs::create_dir(&backup).unwrap();
        std::fs::copy(path.join("space.sqlite3"),backup.join("space.sqlite3")).unwrap();
        let target=scope.target("spaces","refused-restore").unwrap();
        let session=ptds_app::commands::Session::new_in_branch(h.next().unwrap(),h.next().unwrap(),h.next().unwrap(),1,&h).unwrap();
        for schema in ["9","8"]{
            let raw=std::fs::read(backup.join("space.sqlite3")).unwrap();
            let manifest=serde_json::json!({"encryption":"SQLCipher4-KDF256000-HMAC-SHA512","key_transport":"INDEPENDENT_RECOVERY_SECRET",
                "schema":schema,"format":format!("SQLITE-BACKUP/{schema}"),"files":[{"path":"space.sqlite3","bytes":raw.len().to_string(),"sha256":canonical::sha256(&raw)}]});
            let bytes=canonical::bytes(&manifest).unwrap();std::fs::write(backup.join("manifest.json"),&bytes).unwrap();
            let mut action=session.prepare_action("RESTORE",serde_json::json!({"manifest_sha256":canonical::sha256(&bytes),"target":target.to_str().unwrap()}),&mut Yes,&h,&h).unwrap();
            let calls=Cell::new(0);
            assert_eq!(ptds_sqlite::Store::restore_encrypted_with_key(scope.clone(),&backup,&target,&session,&mut action,&h,&||false,&key,
                ||{calls.set(1);ptds_sqlite::encryption::DataKey::local(vec![44;32])}).unwrap_err().code,"UNSUPPORTED_SCHEMA");
            assert_eq!(calls.get(),0);assert!(!target.exists());
        }
        let db=fixture_database(&path,&vault);db.execute_batch("PRAGMA user_version=8").unwrap();drop(db);
        assert_eq!(ConnectService::open(scope.clone(),&path,a.clone(),&mut vault,&h,&h).err().unwrap().code,"UNSUPPORTED_SCHEMA");
        let db=fixture_database(&path,&vault);
        db.execute_batch("PRAGMA application_id=1347699795").unwrap();drop(db);
        assert_eq!(ConnectService::open(scope,&path,a,&mut vault,&h,&h).err().unwrap().code,"SPACE_IDENTITY_MISMATCH");
    }

    #[test]
    #[ignore = "requires three supervised native launches, an exact signed engineering bundle, and an isolated synthetic Store"]
    fn health9_native_window_fixture() {
        use ptds_cli::{connect_service::{NativeClock,NativeIds},oura_credentials::namespace};
        use std::{fs,process::{Command,Stdio},time::{Duration,Instant},io::Write};
        let root=PathBuf::from(std::env::var_os("PTDS_HEALTH7_NATIVE_ROOT").unwrap());
        let run=PathBuf::from(std::env::var_os("PTDS_HEALTH7_ROOT").unwrap()).join("runtime");
        assert_eq!(root,run.join("native-store"));assert!(!root.exists());
        let exe=PathBuf::from(std::env::var_os("PTDS_HEALTH7_NATIVE_EXE").unwrap());
        assert!(exe.starts_with(run.join("signed-028-engineering-r2")));assert_eq!(exe.canonicalize().unwrap(),exe);
        let evidence=PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap());assert!(evidence.starts_with(&run));
        fs::create_dir_all(&evidence).unwrap();
        for dir in ["spaces","fixtures","exports","backups"] {fs::create_dir_all(root.join(dir)).unwrap();}
        let scope=HostStorageScope::connect_synthetic(&root).unwrap();
        let target=scope.target("spaces","local-assets").unwrap();let ids=NativeIds;let clock=NativeClock::default();
        let id="d".repeat(32);let mut vault=MemoryVault::default();
        vault.save(&namespace(root.to_str().unwrap(),"INSTALLATION","ID"),&Secret::new(id.as_bytes().to_vec()).unwrap()).unwrap();
        let f:serde_json::Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
        let signed=&f["signed"];
        let a=RuntimeAdmission::historical_configuration(signed["base_file"].as_str().unwrap().as_bytes(),&unhex(signed["public_key"].as_str().unwrap()).unwrap(),&id).unwrap();
        let mut c=ConnectService::create(scope.clone(),&target,a.clone(),&mut vault,&mut Yes,&ids,&clock).unwrap();
        c.authorize(&mut Moi,&mut vault,&ids,&clock,&||false).unwrap();
        let ctx=c.flow.session.context().unwrap();let mut g:SignedHealth7Grant=serde_json::from_str(signed["grant_file"].as_str().unwrap()).unwrap();
        g.grant.space=ctx.space.clone();g.grant.principal=ctx.principal.clone();g.grant.branch=ctx.branch.clone();g.grant.epoch=ctx.epoch.clone();
        let key=aws_lc_rs::signature::Ed25519KeyPair::from_seed_unchecked(&[37;32]).unwrap();g.signature=hex(key.sign(&canonical::bytes(&canonical::value(&g.grant).unwrap()).unwrap()).as_ref());
        c.health7_install(&canonical::bytes(&canonical::value(&g).unwrap()).unwrap(),false,&mut Yes,&ids,&clock).unwrap();
        let oauth=c.flow.store.connection_attempt_for(&c.flow.session,Some("OURA"),true,&clock.utc()).unwrap().unwrap();
        fs::write(evidence.join("seed.json"),serde_json::to_vec(&serde_json::json!({"connection":oauth["connection_id"],"oauth":oauth["request_id"]})).unwrap()).unwrap();
        c.close().unwrap();
        let mut server=Some(Server::start());
        let mut original_save=String::new();
        for launch in ["online","offline","cleanup"] {
            if launch=="offline" {
                let s=server.take().unwrap();assert_eq!(s.calls.load(Ordering::SeqCst),4);drop(s);
                assert!(std::net::TcpListener::bind("127.0.0.1:18782").is_ok());
            }
            let mut child=Command::new(&exe).env_clear().env("PATH","/usr/bin:/bin:/usr/sbin:/sbin")
                .env("PTDS_CONNECT_RUNTIME_ROOT",&root).env("TMPDIR",&evidence)
                .stdin(Stdio::piped()).stdout(fs::File::create(evidence.join(format!("{launch}.stdout"))).unwrap())
                .stderr(fs::File::create(evidence.join(format!("{launch}.stderr"))).unwrap()).spawn().unwrap();
            {let mut pipe=child.stdin.take().unwrap();serde_json::to_writer(&mut pipe,&*vault.0.borrow()).unwrap();pipe.flush().unwrap();}
            fs::write(evidence.join(format!("{launch}.pid")),child.id().to_string()).unwrap();
            let deadline=Instant::now()+Duration::from_secs(160);
            loop {
                if let Some(status)=child.try_wait().unwrap(){assert_eq!(status.code(),Some(0));break;}
                if Instant::now()>=deadline{let _=child.kill();let _=child.wait();panic!("fixture window did not close normally");}
                std::thread::sleep(Duration::from_millis(100));
            }
            let db=fixture_database(&target,&vault);
            let counts=physical_counts(&db);
            let mut evidence_row=serde_json::json!({"launch":launch,"normal_exit":0,"counts":counts,"schema":db.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap()});
            if launch=="online" {
                assert_eq!(counts,[2,2,2,2,1,1]);
                original_save=db.query_row("SELECT request_id FROM provider_receipt",[],|r|r.get(0)).unwrap();
                evidence_row["save"]=serde_json::json!(original_save);
            }else{
                assert_eq!(counts,[0;6]);
                let (id,state):(String,String)=db.query_row("SELECT e.request_id,e.state FROM health9_erasure e JOIN health9_erased_request t ON t.erasure_id=e.request_id WHERE t.old_id=?1",[&original_save],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
                assert_eq!(state,if launch=="offline"{"CLEANUP_PENDING"}else{"ERASED"});
                evidence_row["erasure"]=serde_json::json!(id);evidence_row["state"]=serde_json::json!(state);
            }
            assert_eq!(db.query_row("SELECT state FROM job WHERE job_id=?1",[oauth["request_id"].as_str().unwrap()],|r|r.get::<_,String>(0)).unwrap(),"PUBLISHED");
            drop(db);
            fs::write(evidence.join(format!("{launch}.exited")),serde_json::to_vec(&evidence_row).unwrap()).unwrap();
        }
        let mut c=ConnectService::open(scope,&target,a,&mut vault,&ids,&clock).unwrap();
        let r=c.flow.store.request_status(&c.flow.session,&original_save,&clock.utc()).unwrap();
        assert_eq!(r["state"],"ERASED");assert_eq!(c.health7_window().unwrap_err().code,"CHECK_REQUIRED");c.close().unwrap();
        println!("Three native normal exits, same physical SQLCipher Store, latest original SAVE mapped to the completed erasure, OAuth retained.");
    }

    #[test]
    #[ignore = "requires a bound signed Mac engineering candidate and supervised native windows"]
    fn configuration_native_same_health_space() {
        use ptds_cli::{connect_service::{NativeClock, NativeIds},oura_credentials::namespace};
        use std::{fs,io::Write,process::{Command,Stdio},time::{Duration,Instant}};
        let run=PathBuf::from(std::env::var_os("PTDS_HEALTH7_ROOT").unwrap()).canonicalize().unwrap().join("runtime");
        let root=run.join("native-store");
        let exe=PathBuf::from(std::env::var_os("PTDS_HEALTH7_NATIVE_EXE").unwrap());
        let log=PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap());
        assert!(log.starts_with(&run) && !root.exists());
        assert_eq!(exe,run.join("signed-029-engineering/PTDSConnect.app/Contents/MacOS/ptds-desktop"));
        assert_eq!(exe.canonicalize().unwrap(),exe);
        for dir in ["spaces","fixtures","exports","backups"] { fs::create_dir_all(root.join(dir)).unwrap(); }
        let scope=HostStorageScope::connect_synthetic(&root).unwrap();
        let target=scope.target("spaces","local-assets").unwrap();
        let clock=NativeClock::default();let ids=NativeIds;
        let mut vault=MemoryVault::default();let installation="d".repeat(32);
        vault.save(&namespace(root.to_str().unwrap(),"INSTALLATION","ID"),&Secret::new(installation.as_bytes().to_vec()).unwrap()).unwrap();
        let fx:serde_json::Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
        let signed=&fx["signed"];
        let base=RuntimeAdmission::historical_configuration(signed["base_file"].as_str().unwrap().as_bytes(),&unhex(signed["public_key"].as_str().unwrap()).unwrap(),&installation).unwrap();
        let mut s=ConnectService::create(scope.clone(),&target,base.clone(),&mut vault,&mut Yes,&ids,&clock).unwrap();
        s.authorize(&mut Moi,&mut vault,&ids,&clock,&||false).unwrap();
        let ctx=s.flow.session.context().unwrap().clone();
        let mut grant:SignedHealth7Grant=serde_json::from_str(signed["grant_file"].as_str().unwrap()).unwrap();
        grant.grant.space=ctx.space.clone();grant.grant.principal=ctx.principal;grant.grant.branch=ctx.branch;grant.grant.epoch=ctx.epoch;
        let key=aws_lc_rs::signature::Ed25519KeyPair::from_seed_unchecked(&[37;32]).unwrap();
        grant.signature=hex(key.sign(&canonical::bytes(&canonical::value(&grant.grant).unwrap()).unwrap()).as_ref());
        s.health7_install(&serde_json::to_vec(&grant).unwrap(),false,&mut Yes,&ids,&clock).unwrap();
        s.health9_upgrade(&mut Yes,&ids,&clock).unwrap();
        let oauth=s.flow.store.connection_attempt_for(&s.flow.session,Some("OURA"),true,&clock.utc()).unwrap().unwrap();
        let binding=Binding{context:s.flow.session.context().unwrap().clone(),connection_id:oauth["connection_id"].as_str().unwrap().into(),generation:oauth["connection_generation"].as_str().unwrap().into()};
        let mut save=serde_json::Value::Null;
        for saving in [false,true] {
            let receipt=s.flow.health7_run(&base,&binding,window(),saving,&mut Yes,&ids,&clock,&||false,|_,_,_|Ok(Pages)).unwrap();
            assert_eq!(receipt["state"],"COMMITTED");if saving{save=receipt;}
        }
        let save_id=save["request_id"].as_str().unwrap();
        s.close().unwrap();
        fs::write(log.join("seed.json"),serde_json::to_vec(&serde_json::json!({"space":ctx.space,"connection":binding.connection_id,"oauth":oauth["request_id"],"save":save_id})).unwrap()).unwrap();
        for phase in ["review","reopened"] {
            let mut child=Command::new(&exe).env_clear().env("PATH","/usr/bin:/bin:/usr/sbin:/sbin")
                .env("PTDS_CONNECT_RUNTIME_ROOT",&root).env("TMPDIR",&log).stdin(Stdio::piped())
                .stdout(fs::File::create(log.join(format!("{phase}.stdout"))).unwrap())
                .stderr(fs::File::create(log.join(format!("{phase}.stderr"))).unwrap()).spawn().unwrap();
            {let mut pipe=child.stdin.take().unwrap();serde_json::to_writer(&mut pipe,&*vault.0.borrow()).unwrap();pipe.flush().unwrap();}
            fs::write(log.join(format!("{phase}.pid")),child.id().to_string()).unwrap();
            let deadline=Instant::now()+Duration::from_secs(85);
            loop {
                if let Some(status)=child.try_wait().unwrap(){assert!(status.success());break}
                if Instant::now()>=deadline{let _=child.kill();let _=child.wait();panic!("owned window did not exit normally")}
                std::thread::sleep(Duration::from_millis(80));
            }
            let mut s=ConnectService::open(scope.clone(),&target,base.clone(),&mut vault,&ids,&clock).unwrap();
            assert_eq!(s.flow.session.context().unwrap().space,ctx.space);
            assert_eq!(s.flow.store.request_status(&s.flow.session,save_id,&clock.utc()).unwrap(),save);
            assert_eq!(s.flow.store.request_status(&s.flow.session,oauth["request_id"].as_str().unwrap(),&clock.utc()).unwrap()["state"],"PUBLISHED");
            assert_eq!(s.health7_window().unwrap_err().code,"CHECK_REQUIRED");
            s.close().unwrap();
            fs::write(log.join(format!("{phase}.exited")),serde_json::to_vec(&serde_json::json!({"normal_exit":0,"space":ctx.space,"save":save_id,"state":"COMMITTED","oauth":"PUBLISHED"})).unwrap()).unwrap();
        }
    }

    // Explicitly ignored fixture preparation/inspection, invoked only with exact
    // isolated root and the signed engineering worker bound by the task runner.
    #[test]
    #[ignore]
    fn health7_native_owned_fixture() {
        use ptds_cli::{connect_service::{NativeClock,NativeIds},oura_credentials::{ScopedVault,namespace}};
        let root=PathBuf::from(std::env::var_os("PTDS_HEALTH7_NATIVE_ROOT").unwrap());
        let evidence=PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap());
        let allowed=PathBuf::from(std::env::var_os("PTDS_HEALTH7_ROOT").unwrap()).join("runtime");
        assert!(root.starts_with(&allowed));
        let prepare=std::env::var("PTDS_HEALTH7_NATIVE_OPERATION").unwrap()=="prepare";
        if prepare {assert!(!root.exists());for n in ["spaces","exports","backups","fixtures"]{std::fs::create_dir_all(root.join(n)).unwrap();}}
        let scope=HostStorageScope::connect_synthetic(&root).unwrap();
        let executable=PathBuf::from(std::env::var_os("PTDS_HEALTH7_NATIVE_EXE").unwrap());assert!(executable.starts_with(&allowed));
        let mut vault=ScopedVault::for_scope(&scope).with_process_owner(executable,Arc::new(AtomicBool::new(false)));
        let id="d".repeat(32);let slot=namespace(root.to_str().unwrap(),"INSTALLATION","ID");
        if prepare {assert!(matches!(vault.load(&slot),Err(e) if e.code=="CREDENTIAL_MISSING"));vault.save(&slot,&Secret::new(id.as_bytes().to_vec()).unwrap()).unwrap();}
        assert_eq!(vault.load(&slot).unwrap().0.as_slice(),id.as_bytes());
        let f:serde_json::Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
        let a=RuntimeAdmission::historical_configuration(f["signed"]["base_file"].as_str().unwrap().as_bytes(),&unhex(f["signed"]["public_key"].as_str().unwrap()).unwrap(),&id).unwrap();
        let clock=NativeClock::default();let ids=NativeIds;let path=scope.target("spaces","local-assets").unwrap();
        let mut c=if prepare {ConnectService::create(scope,&path,a,&mut vault,&mut Yes,&ids,&clock).unwrap()}else{ConnectService::open(scope,&path,a,&mut vault,&ids,&clock).unwrap()};
        if prepare {
            c.authorize(&mut Moi,&mut vault,&ids,&clock,&||false).unwrap();
            let ctx=c.flow.session.context().unwrap();let mut g:SignedHealth7Grant=serde_json::from_str(f["signed"]["grant_file"].as_str().unwrap()).unwrap();
            g.grant.space=ctx.space.clone();g.grant.principal=ctx.principal.clone();g.grant.branch=ctx.branch.clone();g.grant.epoch=ctx.epoch.clone();
            let key=aws_lc_rs::signature::Ed25519KeyPair::from_seed_unchecked(&[37;32]).unwrap();g.signature=hex(key.sign(&canonical::bytes(&canonical::value(&g.grant).unwrap()).unwrap()).as_ref());
            std::fs::write(root.join("fixtures/health7.json"),canonical::bytes(&canonical::value(&g).unwrap()).unwrap()).unwrap();
        }
        let v=c.health7_query(&clock).unwrap();let h=c.history(&clock).unwrap();
        if !prepare {assert_eq!(v["health7"]["results"]["save"]["state"],"COMMITTED");assert!(c.health7_window().is_err());}
        std::fs::create_dir_all(&evidence).unwrap();std::fs::write(evidence.join("native-store-result.json"),serde_json::to_vec_pretty(&serde_json::json!({"operation":if prepare{"prepare"}else{"offline-reopen"},"state":v,"history":h})).unwrap()).unwrap();
        c.close().unwrap();println!("HEALTH7_NATIVE_FIXTURE_CLOSED_UNLOCKED");
    }

    #[test]
    #[ignore = "requires the exact new engineering bundle, isolated Store and supervised Mac windows"]
    fn trusted_check_native_device_to_offline_receipt() {
        use ptds_cli::{connect_service::{NativeClock,NativeIds},oura_credentials::namespace};
        use ptds_app::connect_contract::Health7DeviceBinding;
        use std::{fs,io::Write,process::{Command,Stdio},time::{Instant,Duration}};
        use std::os::unix::fs::PermissionsExt;
        let run=PathBuf::from(std::env::var_os("PTDS_HEALTH7_ROOT").unwrap()).canonicalize().unwrap().join("runtime");
        let root=run.join("native-store");
        let evidence=PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap());
        let exe=PathBuf::from(std::env::var_os("PTDS_HEALTH7_NATIVE_EXE").unwrap());
        assert_eq!(exe,run.join("signed-0210-engineering/PTDSConnect.app/Contents/MacOS/ptds-desktop"));
        assert_eq!(exe.canonicalize().unwrap(),exe);assert!(evidence.starts_with(&run) && !root.exists());
        for name in ["fixtures","spaces","backups","exports"]{fs::create_dir_all(root.join(name)).unwrap();}
        let scope=HostStorageScope::connect_synthetic(&root).unwrap();let target=scope.target("spaces","local-assets").unwrap();
        let clock=NativeClock::default();let ids=NativeIds;let installation="d".repeat(32);
        let mut vault=MemoryVault::default();
        vault.save(&namespace(root.to_str().unwrap(),"INSTALLATION","ID"),&Secret::new(installation.as_bytes().into()).unwrap()).unwrap();
        let f:serde_json::Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
        let bytes=f["signed"]["base_file"].as_str().unwrap().as_bytes();
        fs::write(root.join("release.json"),bytes).unwrap();
        let a=RuntimeAdmission::engineering(bytes,&unhex(f["signed"]["public_key"].as_str().unwrap()).unwrap(),&installation,ptds_app::connect_contract::unix(&clock).unwrap()).unwrap();
        let mut s=ConnectService::create(scope.clone(),&target,a.clone(),&mut vault,&mut Yes,&ids,&clock).unwrap();
        s.authorize(&mut Moi,&mut vault,&ids,&clock,&||false).unwrap();
        let owner=s.flow.session.context().unwrap().clone();
        let oauth=s.flow.store.connection_attempt_for(&s.flow.session,Some("OURA"),true,&clock.utc()).unwrap().unwrap()["request_id"].as_str().unwrap().to_string();
        s.close().unwrap();
        fs::write(evidence.join("seed.json"),b"{}").unwrap();
        let mut original=None;
        for phase in ["binding","online","offline"] {
            let resource=(phase=="online").then(Server::start);
            if phase!="online"{assert!(std::net::TcpListener::bind("127.0.0.1:18782").is_ok());}
            let mut child=Command::new(&exe).env_clear().env("PATH","/usr/bin:/bin:/usr/sbin:/sbin").env("TMPDIR",&evidence)
                .env("PTDS_CONNECT_RUNTIME_ROOT",&root).stdin(Stdio::piped()).stdout(fs::File::create(evidence.join(format!("{phase}.stdout"))).unwrap())
                .stderr(fs::File::create(evidence.join(format!("{phase}.stderr"))).unwrap()).spawn().unwrap();
            {let mut pipe=child.stdin.take().unwrap();serde_json::to_writer(&mut pipe,&*vault.0.borrow()).unwrap();pipe.flush().unwrap();}
            fs::write(evidence.join(format!("{phase}.pid")),child.id().to_string()).unwrap();
            let deadline=Instant::now()+Duration::from_secs(155);
            loop{
                if let Some(rc)=child.try_wait().unwrap(){assert_eq!(rc.code(),Some(0));break;}
                if Instant::now()>deadline{let _=child.kill();let _=child.wait();panic!("window did not exit normally");}
                std::thread::sleep(Duration::from_millis(80));
            }
            let calls=resource.as_ref().map_or(0,|v|v.calls.load(Ordering::SeqCst));drop(resource);
            assert!(std::net::TcpListener::bind("127.0.0.1:18782").is_ok());
            let mut reopened=ConnectService::open(scope.clone(),&target,a.clone(),&mut vault,&ids,&clock).unwrap();
            assert_eq!(reopened.flow.session.context().unwrap().space,owner.space);
            let state=reopened.health7_query(&clock).unwrap();let check=&state["health7"]["results"]["check"];
            assert_eq!(reopened.flow.store.request_status(&reopened.flow.session,&oauth,&clock.utc()).unwrap()["state"],"PUBLISHED");
            let db=fixture_database(&target,&vault);let counts=physical_counts(&db);drop(db);
            if phase=="binding" {
                assert!(check.is_null());assert_eq!(counts,[0;6]);assert_eq!(calls,0);
                let files:Vec<_>=fs::read_dir(&root).unwrap().flatten().filter(|e|e.file_name().to_string_lossy().starts_with("health7-binding-")).collect();
                assert_eq!(files.len(),1);assert_eq!(files[0].metadata().unwrap().permissions().mode()&0o777,0o600);
                let b:Health7DeviceBinding=serde_json::from_slice(&fs::read(files[0].path()).unwrap()).unwrap();
                assert_eq!(b.space,owner.space);assert_eq!(b.schema,8);assert_eq!(b.previous,None);
                fs::write(root.join("fixtures/health7.json"),check_file(&b,&a,&clock)).unwrap();
            } else {
                assert_eq!(counts,[0,0,0,0,1,0]);assert_eq!(state["health7"]["results"]["storage"]["schema"],9);
                assert_eq!(check["state"],"COMMITTED");assert_eq!(check["diagnostic"],"COMPATIBLE");assert_eq!(calls,if phase=="online"{2}else{0});
                let id=check["request_id"].as_str().unwrap().to_owned();
                if phase=="offline"{assert_eq!(original.as_deref(),Some(id.as_str()));} else{original=Some(id.clone());}
                assert_eq!(reopened.flow.store.request_status(&reopened.flow.session,&id,&clock.utc()).unwrap()["state"],"COMMITTED");
                assert!(reopened.health7_window().is_err());
            }
            reopened.close().unwrap();
            let row=serde_json::json!({"normal_exit":0,"phase":phase,"check":original,"health_http":calls,"test_table_counts":counts,"oauth":"PUBLISHED","listener_released":true,"same_physical_store_reopened":true});
            fs::write(evidence.join(format!("{phase}.exited")),serde_json::to_vec(&row).unwrap()).unwrap();
        }
    }
    struct RotatingMoi{calls:usize,unknown:bool}
    impl Authenticator for RotatingMoi{
        fn oauth_diagnostic(&self)->Option<ptds_app::connect_contract::OAuthDiagnostic>{let mut d=Moi.oauth_diagnostic().unwrap();if self.calls>0 {d.issuer=ptds_app::connect_contract::IssuerClass::Unobserved;d.callback_scope=ptds_app::connect_contract::ScopeClass::Unobserved;if self.unknown {d.token_scope=ptds_app::connect_contract::ScopeClass::Unobserved;}}Some(d)}
        fn exchange(&mut self,a:&RuntimeAdmission,b:&Binding,r:&str,cancel:&dyn Fn()->bool)->Result<oauth2::basic::BasicTokenResponse>{Moi.exchange(a,b,r,cancel)}
        fn refresh(&mut self,a:&RuntimeAdmission,b:&Binding,r:&str,_:&Secret,cancel:&dyn Fn()->bool)->Result<oauth2::basic::BasicTokenResponse>{self.calls+=1;if self.unknown{Err(Error::new("DELIVERY_UNKNOWN"))}else{self.exchange(a,b,r,cancel)}}
        fn acknowledge(&mut self,_:&str,_:&dyn Fn()->bool)->Result<()>{Ok(())}
        fn disconnect(&mut self,_:&str,_:&dyn Fn()->bool)->Result<()>{Ok(())}
    }
    #[test]
    fn health7_refresh_generation_unknown_and_disconnect_invalidate_consumers(){
        let(mut c,a,mut vault,h,_scope,_path,raw)=setup("rotation");c.health7_install(raw.as_bytes(),false,&mut Yes,&h,&h).unwrap();
        c.health9_upgrade(&mut Yes,&h,&h).unwrap();let old=binding(&mut c,&h);
        c.flow.health7_run(&a,&old,window(),false,&mut Yes,&h,&h,&||false,|_,_,_|Ok(Pages)).unwrap();
        let mut auth=RotatingMoi{calls:0,unknown:false};c.refresh(&mut auth,&mut vault,&h,&h,&||false).unwrap();assert_eq!(auth.calls,1);let current=binding(&mut c,&h);assert_ne!(old.generation,current.generation);
        let calls=Cell::new(0);
        assert!(c.flow.health7_run(&a,&old,window(),true,&mut Yes,&h,&h,&||false,|_,_,_|{calls.set(1);Ok(Pages)}).is_err());
        assert!(c.flow.health7_run(&a,&current,window(),true,&mut Yes,&h,&h,&||false,|_,_,_|{calls.set(1);Ok(Pages)}).is_err());assert_eq!(calls.get(),0);
        c.flow.health7_run(&a,&current,window(),false,&mut Yes,&h,&h,&||false,|store,s,proof|{ptds_cli::oura::health7_access_token(&current,&vault,store,s,proof,&h)?;Ok(Pages)}).unwrap();
        auth.unknown=true;assert_eq!(c.refresh(&mut auth,&mut vault,&h,&h,&||false).unwrap_err().code,"DELIVERY_UNKNOWN");let unknown=c.query_direct(&vault,&h).unwrap()["result"].clone();assert_eq!(unknown["state"],"DELIVERY_UNKNOWN");
        assert!(c.refresh(&mut auth,&mut vault,&h,&h,&||false).is_err());assert_eq!(auth.calls,2);assert_eq!(c.query_direct(&vault,&h).unwrap()["result"],unknown);
        assert!(c.flow.health7_run(&a,&current,window(),true,&mut Yes,&h,&h,&||false,|_,_,_|{calls.set(1);Ok(Pages)}).is_err());assert_eq!(calls.get(),0);c.close().unwrap();
        let(mut c,a,mut vault,h,_scope,_path,raw)=setup("disconnect");c.health7_install(raw.as_bytes(),false,&mut Yes,&h,&h).unwrap();
        c.health9_upgrade(&mut Yes,&h,&h).unwrap();let b=binding(&mut c,&h);
        c.flow.health7_run(&a,&b,window(),false,&mut Yes,&h,&h,&||false,|_,_,_|Ok(Pages)).unwrap();let mut auth=RotatingMoi{calls:0,unknown:false};c.disconnect(&mut auth,&mut vault,&mut Yes,&h,&h,&||false).unwrap();
        assert!(c.flow.health7_run(&a,&b,window(),true,&mut Yes,&h,&h,&||false,|_,_,_|{calls.set(1);Ok(Pages)}).is_err());assert_eq!(calls.get(),0);c.close().unwrap();
    }

}

#[test]
#[ignore="exclusive synthetic runtime"]
fn standing_fixture_readback(){
    let root=PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap()).canonicalize().unwrap();
    assert!(root.ends_with("regular-standing-sync-r01/runtime/native-demo"));
    let db=rusqlite::Connection::open_with_flags(root.join("spaces/local-assets/space.sqlite3"),rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    db.key(None::<&str>,&[32u8;32],false).unwrap();
    let state:String=db.query_row("SELECT json_object('space',space_id,'revision',data_revision,'pages',(SELECT count(*) FROM provider_page),
        'facts',(SELECT count(DISTINCT observation_id) FROM provider_version),
        'offsets',json((SELECT json_group_array(off) FROM (SELECT DISTINCT CAST(julianday(date('now','-1 day'))-julianday(substr(vendor_id,10)) AS INTEGER) AS off
            FROM provider_version WHERE collection='daily_activity' AND vendor_id LIKE 'test-day-%'))),
        'versions',(SELECT count(*) FROM provider_version),'observations',(SELECT count(*) FROM observation),
        'projection',(SELECT run_id FROM current_projection),'saves',(SELECT count(*) FROM job WHERE kind='PROVIDER_SYNC' AND state='COMMITTED'),
        'save',(SELECT job_id FROM job WHERE kind='PROVIDER_SYNC' AND state='COMMITTED' ORDER BY audit_seq DESC LIMIT 1),
        'enabled',(SELECT json_extract(payload,'$.standing_control.enabled') FROM job WHERE json_type(payload,'$.standing_control')='object' ORDER BY audit_seq DESC LIMIT 1)) FROM space",[],|r|r.get(0)).unwrap();
    println!("STANDING_DATABASE {state}");
}
#[test]
#[ignore="exclusive synthetic runtime"]
fn standing_control_and_late_window(){
    use ptds_app::provider_api::FetchService;
    let root=PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap()).canonicalize().unwrap();
    let admitted = option_env!("PTDS_SYNTHETIC_BUILD_ROOT").map(std::path::Path::new);
    assert!(root.parent().unwrap().ends_with("regular-standing-sync-r01/runtime/core")
        || admitted.is_some_and(|base| root.starts_with(base) && root.ancestors().any(|p| p.ends_with("runs"))));
    for n in ["spaces","backups","fixtures","exports"]{std::fs::create_dir(root.join(n)).unwrap();}
    let scope=HostStorageScope::connect_synthetic(&root).unwrap();
    let path=scope.target("spaces","test").unwrap();
    let public=unhex("bed7d2ab668da3efad613998f06f7abf7875f3a6b7677a9f3ce947d77d7760a6").unwrap();
    let a=RuntimeAdmission::engineering(include_bytes!("../../../tests/fixtures/connect/standing-synthetic-v1.json"),&public,&"d".repeat(32),1794528000).unwrap();
    let h=Host(Cell::new(100));let mut vault=MemoryVault::default();
    let mut s=ConnectService::create(scope.clone(),&path,a.clone(),&mut vault,&mut Yes,&h,&h).unwrap();
    s.authorize(&mut Auth,&mut vault,&h,&h,&||false).unwrap();
    assert_eq!(s.direct_pages(&vault,&h).err().unwrap().code,"STANDING_INSTRUCTION_REQUIRED");
    for operation in ["EXPORT_JSON","EXPORT_CSV","BACKUP"] {
        let mut action=s.flow.session.prepare_action(operation,serde_json::json!({"data_revision":"0","target":root.join("exports/blocked")}),&mut Yes,&h,&h).unwrap();
        assert_eq!(s.flow.store.begin_maintenance(&s.flow.session,&mut action,&h).err().unwrap().code,"ASSET_CAPABILITY_NOT_ADMITTED");
    }
    assert!(s.flow.store.standing_plans(&s.flow.session,&h,&h).is_err());
    let start=s.standing_control(true,&mut Yes,&h,&h).unwrap();
    assert_eq!(start["enabled"],true);
    let plan=s.flow.store.standing_plans(&s.flow.session,&h,&h).unwrap().remove(0);
    let pending=FetchService::default().fetch(plan,&mut Pages,&||false).unwrap();
    s.standing_control(false,&mut Yes,&h,&h).unwrap();
    assert_eq!(s.flow.store.standing_publish(&s.flow.session,&pending,&h,&h,&||false).unwrap_err().code,"STANDING_STOPPED");
    s.standing_control(true,&mut Yes,&h,&h).unwrap();
    assert_eq!(s.flow.store.standing_publish(&s.flow.session,&pending,&h,&h,&||false).unwrap_err().code,"STANDING_STOPPED");
    let plan=s.flow.store.standing_plans(&s.flow.session,&h,&h).unwrap().remove(0);
    let request=plan.request_id.clone();
    let data=FetchService::default().fetch(plan,&mut Pages,&||false).unwrap();
    let result=s.flow.store.standing_publish(&s.flow.session,&data,&h,&h,&||false).unwrap();
    assert_eq!(result["state"],"COMMITTED");
    s.standing_control(false,&mut Yes,&h,&h).unwrap();
    s.close().unwrap();
    let mut s=ConnectService::open(scope,&path,a,&mut vault,&h,&h).unwrap();
    let status=s.flow.store.standing_state(&s.flow.session,&h.utc()).unwrap();
    assert_eq!(status["enabled"],false);assert_eq!(status["save_request"],request);
    assert_eq!(s.flow.store.request_status(&s.flow.session,&request,&h.utc()).unwrap()["state"],"COMMITTED");
    s.close().unwrap();
}

#[test]
#[ignore = "requires a bound synthetic WHOOP v2 HTTP fixture and an isolated SQLCipher space"]
fn whoop_v2_scored_sleep_sqlcipher_save_and_offline_reopen() {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
    use ptds_app::{canonical, connect_contract::SignedRelease};
    use ptds_cli::connect_service::{NativeClock, NativeIds};
    use std::fs;
    struct WhoopAuth;
    impl Authenticator for WhoopAuth {
        fn provider(&self) -> &str { "WHOOP" }
        fn exchange(&mut self, _: &RuntimeAdmission, _: &Binding, _: &str, _: &dyn Fn() -> bool)
            -> Result<oauth2::basic::BasicTokenResponse> {
            serde_json::from_str(r#"{"access_token":"SYNTHETIC-WHOOP-STORE","refresh_token":"SYNTHETIC-REFRESH","token_type":"Bearer","scope":"offline read:sleep"}"#)
                .map_err(|_| Error::new("FIXTURE"))
        }
        fn acknowledge(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<()> { Ok(()) }
    }
    let root = PathBuf::from(std::env::var_os("PTDS_WHOOP_STORE_FIXTURE").unwrap()).canonicalize().unwrap();
    let origin = std::env::var("PTDS_WHOOP_STORE_ORIGIN").unwrap();
    let port: u16 = origin.strip_prefix("http://127.0.0.1:").unwrap().parse().unwrap();
    assert_eq!(origin, format!("http://127.0.0.1:{port}"));
    for folder in ["spaces","backups","exports","fixtures"] { fs::create_dir(root.join(folder)).unwrap(); }
    let mut signed: SignedRelease = serde_json::from_slice(include_bytes!("../../../resources/connect/release-profile-v1.json")).unwrap();
    let clock = NativeClock::default();
    let now = ptds_app::connect_contract::unix(&clock).unwrap();
    signed.release.vendor_origin = origin;
    signed.release.issued_unix = (now - 60).to_string();
    signed.release.expires_unix = (now + 3600).to_string();
    let key = Ed25519KeyPair::from_seed_unchecked(&[84;32]).unwrap();
    let payload = canonical::bytes(&canonical::value(&signed.release).unwrap()).unwrap();
    signed.signature = ptds_app::connect_contract::hex(key.sign(&payload).as_ref());
    let admission = RuntimeAdmission::engineering(&serde_json::to_vec(&signed).unwrap(),
        key.public_key().as_ref(), &"c".repeat(32), now).unwrap();
    let scope = HostStorageScope::connect_synthetic(&root).unwrap();
    let path = scope.target("spaces","whoop-v2").unwrap();
    let mut vault = MemoryVault::default();
    let mut app = ConnectService::create(scope.clone(), &path, admission.clone(), &mut vault, &mut Yes, &NativeIds, &clock).unwrap();
    app.authorize(&mut WhoopAuth, &mut vault, &NativeIds, &clock, &|| false).unwrap();
    let pages = |a: &mut ConnectService, who| a.engineering_whoop_sleep_pages(&vault, &clock, who, "+08:00").unwrap();
    let mut wrong = pages(&mut app,73);
    assert_eq!(app.check(window(), &mut wrong, &mut Yes, &NativeIds, &clock, &|| false).unwrap_err().code,"WHOOP_ACCOUNT_MISMATCH");
    let mut source = app.whoop_sleep_transport(&vault, &clock).unwrap();
    assert_eq!(app.check(window(), &mut source, &mut Yes, &NativeIds, &clock, &|| false).unwrap_err().code,"WHOOP_WAITING_FOR_SCORED_SLEEP");
    assert_eq!(app.history(&clock).unwrap()["total"],"0");
    fs::write(root.join("scored"), b"synthetic").unwrap();
    app.check(window(), &mut source, &mut Yes, &NativeIds, &clock, &|| false).unwrap();
    let first = app.save(window(), &mut source, &mut Yes, &NativeIds, &clock, &|| false).unwrap();
    assert_eq!(first["state"], "COMMITTED");
    let original = first["result"]["request_id"].as_str().unwrap();
    assert_eq!(app.query(&clock).unwrap()["result"], first["result"]);
    let history = app.history(&clock).unwrap();
    assert_eq!(history["total"],"2");
    let saved=app.whoop_sleep_info(Some(original),&clock).unwrap();
    assert_eq!(saved["receipts"][0]["request"],original);
    assert_eq!(saved["receipts"][0]["source"],"WHOOP API");
    assert_eq!(saved["receipts"][0]["count"],2);
    assert_eq!(saved["receipts"][0]["state"],"COMMITTED");
    let mut values = history["rows"].as_array().unwrap().iter().map(|row| {
        let r = &row["row"];
        let loc = &r["location"]["location"];
        assert_eq!(loc["vendor_day"],"2026-11-12");
        assert_eq!(loc["fetch_request_id"],original);
        assert_eq!(r["metric_id"],"SLEEP.PERIOD_DURATION");
        assert_eq!(r["unit"],"s");
        (loc["sleep_type"].as_str().unwrap(),r["value"].as_str().unwrap(),loc["json_pointer"].as_str().unwrap())
    }).collect::<Vec<_>>();
    values.sort();
    assert_eq!(values,vec![("main","1000.5","/records/1"),("nap","300","/records/0")]);
    app.check(window(), &mut source, &mut Yes, &NativeIds, &clock, &|| false).unwrap();
    let repeat = app.save(window(), &mut source, &mut Yes, &NativeIds, &clock, &|| false).unwrap();
    assert_eq!(repeat["state"],"COMMITTED");
    assert_eq!(repeat["result"]["receipt"]["observations"].as_array().unwrap().len(),0);
    assert_eq!(app.history(&clock).unwrap()["total"],"2");
    drop(source);
    app.close().unwrap();
    // The fixture refuses every network request after this marker.
    fs::write(root.join("offline"),b"offline").unwrap();
    let mut reopened = ConnectService::open(scope,&path,admission,&mut vault,&NativeIds,&clock).unwrap();
    let receipt = reopened.flow.store.request_status(&reopened.flow.session,original,&clock.utc()).unwrap();
    assert_eq!(receipt,first["result"]);
    assert_eq!(reopened.whoop_sleep_info(Some(original),&clock).unwrap()["receipts"],saved["receipts"]);
    let trend=reopened.flow.store.seven_day_trend(&reopened.flow.session,Some("2026-11-12"),&clock.utc()).unwrap();
    assert_eq!(trend["points"].as_array().unwrap().len(),2);
    assert!(trend["points"].as_array().unwrap().iter().all(|p|p["kind"]=="WHOOP_API"));
    assert_eq!(reopened.history(&clock).unwrap()["rows"],history["rows"]);
    reopened.close().unwrap();
    println!("WHOOP_V2_SQLCIPHER SYNTHETIC original={original} state=COMMITTED rows=2 offline_same_receipt=true offline_same_rows=true");
}
