// This module is included only in the reconstructed crate's unit-test compilation.
use super::{Authority, Grant, CONTROL, latest_personal_save};
use crate::{HostStorageScope, Store, encryption::DataKey};
use ptds_app::{Result, commands::Session, connect_contract::{RuntimeAdmission,unhex},
    eight_sleep::compat::{self, Account}, garmin_personal::Interval,
    ports::{Clock,Ids,Review,ReviewKind}};
use serde_json::{json,Value};
use std::{fs, path::{Path,PathBuf}, sync::atomic::{AtomicU64,Ordering}};

struct Sequence(AtomicU64);
impl Sequence { fn start(n:u64)->Self{Self(AtomicU64::new(n))} }
impl Ids for Sequence {
    fn next(&self)->Result<String>{Ok(format!("{:032x}",self.0.fetch_add(1,Ordering::SeqCst)))}
}
struct Time;
impl Clock for Time {
    fn millis(&self)->u64{1}
    fn utc(&self)->String{"2026-11-13T00:00:00Z".into()}
}
struct SyntheticReview;
impl Review for SyntheticReview {
    fn confirm(&mut self,_:&str,_:&str,_:&str)->Result<ReviewKind>{Ok(ReviewKind::Engineering)}
}
fn admission(root:&Path)->RuntimeAdmission{
    RuntimeAdmission::engineering(&fs::read(root.join("fixtures/release.json")).unwrap(),
        &unhex(&fs::read_to_string(root.join("fixtures/public-key.txt")).unwrap()).unwrap(),
        &"d".repeat(32),1794528000).unwrap()
}
fn subject()->Account{
    Account::discover(&json!("me"),&json!({"userId":"me"}),
        &[json!({"deviceId":"synthetic-pod","rightUserId":"me"})]).unwrap()
}
fn range(start:u8,end:u8)->Interval{
    Interval{start:format!("2026-11-{start:02}"),end:format!("2026-11-{end:02}")}
}
fn day(day:u8)->Value{
    let date=format!("2026-11-{day:02}");
    match day{
        8=>json!({"day":date,"sessions":[]}),
        9=>json!({"day":date,"sleepQualityScore":{"hrv":{"current":null}}}),
        10=>json!({"day":date,"sleepQualityScore":{"hrv":{"current":0}}}),
        _=>json!({"day":date,"sleepQualityScore":{"hrv":{"current":35+day}}}),
    }
}
fn plan(from:u8,to:u8,days:Vec<Value>)->compat::ImportWindow{
    let who=subject();
    let window=range(from,to);
    compat::trends(&who,&who.subject,&window,&json!({"days":days}))
        .unwrap().prepare(&window,"sleep").unwrap()
}
fn open_node(label:&str,create:bool,ids:&Sequence)->(Store,Session,Authority){
    let root=PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap());
    let ad=admission(&root);
    let scope=HostStorageScope::connect_synthetic(&root).unwrap().with_runtime(&ad,&Time).unwrap();
    let path=scope.target("spaces",label).unwrap();
    let key=DataKey::local(vec![37;32]).unwrap();
    let mut store=if create{
        let host=Session::new_in_branch(ids.next().unwrap(),ids.next().unwrap(),ids.next().unwrap(),1,ids).unwrap();
        let mut ok=host.prepare_profile_action("CREATE_SPACE",json!({"target":path}),
            &ad.profile(),&mut SyntheticReview,ids,&Time).unwrap();
        Store::create_admitted(scope,&path,ids,&key,&host,&mut ok,&Time).unwrap()
    }else{Store::open_encrypted(scope,&path,&key).unwrap()};
    let session=store.local_host_ui_session(ids).unwrap();
    store.activate_connect(&session,&ad,&Time).unwrap();
    let authority=if create{
        let grant=Grant{operation:"CONNECT".into(),previous:None,personal:Some(subject()),
            side:"account".into(),zone:Some("Etc/UTC".into()),start_year:None,recent_days:None,
            connection:ids.next().unwrap()};
        let mut ok=session.prepare_action(CONTROL,ptds_app::canonical::value(&grant).unwrap(),
            &mut SyntheticReview,ids,&Time).unwrap();
        store.eight_control(&session,&mut ok,&Time).unwrap()
    }else{store.eight_authority(&session,&Time).unwrap().unwrap()};
    (store,session,authority)
}
fn number(db:&Store,sql:&str)->i64{db.conn.query_row(sql,[],|r|r.get(0)).unwrap()}
// A pair of real product reads, repeated on a connection that rejects writes.
fn snapshot(db:&Store,s:&Session,a:&Authority)->Value{
    db.conn.execute_batch("PRAGMA query_only=ON").unwrap();
    assert_eq!(number(db,"PRAGMA query_only"),1);
    let before=number(db,"SELECT total_changes()");
    let lookup=||{
        let raw=db.eight_progress_raw(s,a,&Time).unwrap();
        let ctx=db.context(s).unwrap();
        let latest=latest_personal_save(&db.conn,&ctx,a,"sleep").unwrap();
        let device=latest_personal_save(&db.conn,&ctx,a,"device").unwrap();
        let receipts=number(db,"SELECT count(*) FROM receipt");
        let observations=number(db,"SELECT count(*) FROM observation");
        let sources=number(db,"SELECT count(*) FROM source");
        let confirmations=number(db,"SELECT count(*) FROM confirmation");
        let business=number(db,"SELECT count(*) FROM access_event WHERE operation='EIGHT_SLEEP_SAVE' AND class='BUSINESS' AND decision='RELEASE_INTENT'");
        json!({"raw":raw,"latest":latest,"device_latest":device,"receipts":receipts,
               "observations":observations,"sources":sources,"confirmations":confirmations,"save_events":business})
    };
    let first=lookup();
    assert_eq!(first,lookup());
    assert_eq!(number(db,"SELECT total_changes()"),before);
    db.conn.execute_batch("PRAGMA query_only=OFF").unwrap();
    first
}
fn evidence(stage:&str)->PathBuf{
    PathBuf::from(std::env::var_os("PTDS_W1_EVIDENCE").unwrap()).join(format!("{stage}.json"))
}
fn publish(stage:&str,mut value:Value){
    value["stage"]=json!(stage); value["pid"]=json!(std::process::id());
    fs::write(evidence(stage),serde_json::to_vec_pretty(&value).unwrap()).unwrap();
}
fn prior(stage:&str)->Value{
    serde_json::from_slice(&fs::read(evidence(stage)).unwrap()).unwrap()
}
fn fields(db:&mut Store,s:&Session,id:&str)->Vec<Value>{
    let mut all=Vec::new();
    loop{
        let page=db.catalog_source_fields(s,id,all.len() as u64,&Time.utc()).unwrap();
        assert_eq!(page["original"],id);
        all.extend(page["rows"].as_array().unwrap().iter().cloned());
        if page["more"]==false{assert_eq!(page["total"],all.len());break;}
    }
    all
}
fn verify_saved_days(db:&mut Store,s:&Session,recorded:&Value)->Value{
    let mut facts=Vec::new();
    for row in recorded.as_array().unwrap(){
        let day=row["day"].as_u64().unwrap();let id=row["id"].as_str().unwrap();
        let raw=fields(db,s,id);
        let selected=raw.iter().find(|r|r["path"]=="/sleepQualityScore/hrv/current");
        let empty=raw.iter().find(|r|r["path"]=="/sessions");
        match day{
            8=>{assert!(selected.is_none());assert_eq!(empty.unwrap()["type"],"array");assert_eq!(empty.unwrap()["value"],"[]");}
            9=>{let r=selected.unwrap();assert_eq!(r["type"],"null");assert_eq!(r["value"],"null");}
            10=>{let r=selected.unwrap();assert_eq!(r["type"],"number");assert_eq!(r["value"],"0");}
            _=>{assert_eq!(selected.unwrap()["type"],"number");}
        }
        facts.push(json!({"day":day,"saved_id":id,"metric":selected.map(|v|json!([v["type"],v["value"]])),
                          "sessions":empty.map(|v|json!([v["type"],v["value"]]))}));
    }
    json!(facts)
}
// The TEMP trigger calls this only after BOTH new rows and their receipt exist
// in the uncommitted product transaction. No Rust/SQLite cleanup will run.
fn interrupt(db:&Store,previous:&Value){
    use rusqlite::functions::FunctionFlags;
    let flags=FunctionFlags::SQLITE_UTF8|FunctionFlags::SQLITE_INNOCUOUS;
    db.conn.create_scalar_function("w1_interrupt",0,flags,|_| -> rusqlite::Result<i64>{
        publish("interrupt",json!({"phase":"verified new receipt and observation in uncommitted transaction before checkpoint upsert",
            "exit":73,"temp_trigger":"w1_stop_on_seventh"}));
        std::process::exit(73);
    }).unwrap();
    let sql=format!("CREATE TEMP TRIGGER w1_stop_on_seventh BEFORE INSERT ON main.eight_sleep_progress
        WHEN json_extract(NEW.body,'$.day')='2026-11-13'
        AND (SELECT count(*) FROM main.receipt)>{}
        AND (SELECT count(*) FROM main.observation)>{}
        AND EXISTS (SELECT 1 FROM main.receipt WHERE request_id=json_extract(NEW.body,'$.batches.sleep.last_save'))
        BEGIN SELECT w1_interrupt(); END;",previous["receipts"],previous["observations"]);
    db.conn.execute_batch(&sql).unwrap();
}
// Separate equal-input control: same downstream saved fact after an unrequested
// single day or after the provider returned an empty array for that day.
fn bare_empty_control(label:&str,asked:bool)->Value{
    let ids=Sequence::start(50000);
    let (mut db,s,a)=open_node(label,true,&ids);
    let initial=snapshot(&db,&s,&a);
    assert!(initial["latest"].is_null());
    if asked{
        let empty=plan(7,7,vec![]);
        assert_eq!(empty.outcome(),"CONFIRMED_EMPTY");
        let outcome=db.eight_personal_batch(&s,&a,&empty,&ids,&Time).unwrap();
        assert!(outcome.last_save.is_none());
    }
    // Repeating an attested empty response creates no measurement or new proof.
    if asked {
        db.eight_personal_batch(&s,&a,&plan(7,7,vec![]),&ids,&Time).unwrap();
    }
    let before=snapshot(&db,&s,&a);
    if asked{assert_eq!(before["raw"]["outcome"],"CONFIRMED_EMPTY")}else{assert!(before["raw"]["day"]=="")}
    assert_eq!(before["save_events"],0);
    let same_ids=Sequence::start(60000);
    db.eight_personal_batch(&s,&a,&plan(10,10,vec![day(10)]),&same_ids,&Time).unwrap();
    db.close().unwrap();
    let (db,s,a)=open_node(label,false,&Sequence::start(70000));
    let after=snapshot(&db,&s,&a);
    db.conn.execute_batch("PRAGMA query_only=ON").unwrap();
    let changes=number(&db,"SELECT total_changes()");
    let history=db.eight_day_history(&s,&a,"2026-11-07",&Time).unwrap();
    assert_eq!(history,db.eight_day_history(&s,&a,"2026-11-07",&Time).unwrap());
    assert_eq!(history["latest_personal_save"],after["latest"]);
    assert_eq!(changes,number(&db,"SELECT total_changes()"));
    let covered=history["confirmed_empty_windows"].as_array().unwrap();
    assert_eq!(covered.len(),usize::from(asked));
    if asked {
        assert_eq!(covered[0]["start"],"2026-11-07");
        assert_eq!(covered[0]["end"],"2026-11-07");
        assert_eq!(covered[0]["basis"],"SINGLE_DAY_EMPTY_ARRAY");
        assert_eq!(covered[0]["proof"].as_str().unwrap().len(),64);
    }
    db.conn.execute_batch("PRAGMA query_only=OFF").unwrap();
    db.close().unwrap();
    json!({"history":history,"asked":asked,"before_next_save":before,"after_reopen":after})
}
pub fn run_stage(){
    let stage=std::env::var("PTDS_W1_STAGE").unwrap();
    if matches!(stage.as_str(), "scope-write" | "scope-reopen") {
        mixed_owner_cases(&stage);
        return;
    }
    if matches!(stage.as_str(), "alias-write" | "alias-reopen") {
        date_alias_cases(&stage);
        return;
    }
    if matches!(stage.as_str(),"bare-write"|"bare-later"|"bare-read") {
        cross_process_history(&stage);
        return;
    }
    let base=match stage.as_str(){"six"=>100,"interrupt"=>10000,"recover"=>20000,"replay"=>30000,"last-open"=>40000,_=>panic!("bad stage")};
    let ids=Sequence::start(base);
    let (mut db,s,a)=open_node("w1-dec01",stage=="six",&ids);
    match stage.as_str(){
        "six"=>{
            let empty=snapshot(&db,&s,&a);
            assert!(empty["latest"].is_null());
            let mut records=Vec::new();
            let mut unique=std::collections::BTreeSet::new();
            for d in 7..=12{
                let input=plan(d,d,vec![day(d)]);
                let batch=db.eight_personal_batch(&s,&a,&input,&ids,&Time).unwrap();
                let id=batch.last_save.unwrap();
                assert!(unique.insert(id.clone()));
                match d {
                    8=>{assert_eq!(input.outcome(),"CONFIRMED_EMPTY");assert_eq!(input.rows().len(),0);}
                    9=>assert_eq!(input.rows().len(),0),
                    10=>assert_eq!(input.rows().len(),1),
                    _=>(),
                }
                records.push(json!({"day":d,"outcome":input.outcome(),"rows":input.rows().len(),"id":id}));
            }
            let after=snapshot(&db,&s,&a);
            assert_eq!(after["raw"]["day"],"2026-11-12");
            assert_eq!(after["latest"],records[5]["id"]);
            assert_eq!(after["save_events"],6);
            let records=json!(records);
            let types=verify_saved_days(&mut db,&s,&records);
            db.close().unwrap();
            publish(&stage,json!({"initial":empty,"records":records,"types":types,"six":after}));
        }
        "interrupt"=>{
            let six=prior("six");
            assert_eq!(snapshot(&db,&s,&a),six["six"]);
            interrupt(&db,&six["six"]);
            let full=plan(7,13,(7..=13).map(day).collect());
            let _=db.eight_personal_batch(&s,&a,&full,&ids,&Time).unwrap();
            panic!("transaction boundary did not fire");
        }
        "recover"=>{
            let six=prior("six");let witness=prior("interrupt");
            assert_eq!(witness["exit"],73);assert_ne!(witness["pid"],std::process::id());
            let before=snapshot(&db,&s,&a);
            assert_eq!(before,six["six"]);
            let old_day=db.eight_day_history(&s,&a,"2026-11-08",&Time).unwrap();
            assert_eq!(old_day["confirmed_empty_windows"].as_array().unwrap().len(),1,
                       "the interrupted wider window must not have left coverage behind");
            let types=verify_saved_days(&mut db,&s,&six["records"]);
            assert_eq!(types,six["types"]);
            let full=plan(7,13,(7..=13).map(day).collect());
            let batch=db.eight_personal_batch(&s,&a,&full,&ids,&Time).unwrap();
            let id=batch.last_save.unwrap();
            assert_ne!(Some(id.as_str()),before["latest"].as_str());
            let after=snapshot(&db,&s,&a);
            assert_eq!(after["latest"],id); assert_eq!(after["raw"]["batches"]["sleep"]["last_save"],id);
            assert_eq!(after["raw"]["day"],"2026-11-13");
            assert_eq!(after["save_events"].as_i64(),Some(7));
            for k in ["observations","receipts","sources","confirmations"]{
                assert_eq!(after[k].as_i64().unwrap()-before[k].as_i64().unwrap(),1,"{k}");
            }
            let rows=fields(&mut db,&s,&id);
            assert!(rows.iter().any(|r|r["path"]=="/day" && r["value"]=="2026-11-13"));
            db.close().unwrap();
            publish(&stage,json!({"prior_six":before,"seventh_save":id,"after":after,"types":types,"full_window_digest":full.digest()}));
        }
        "replay"=>{
            let recovery=prior("recover");
            let before=snapshot(&db,&s,&a);
            assert_eq!(before,recovery["after"]);
            let full=plan(7,13,(7..=13).map(day).collect());
            assert_eq!(full.digest(),recovery["full_window_digest"].as_str().unwrap());
            let id=db.eight_personal_batch(&s,&a,&full,&ids,&Time).unwrap().last_save.unwrap();
            assert_eq!(id,recovery["seventh_save"]);
            let after=snapshot(&db,&s,&a); assert_eq!(after,before);
            db.close().unwrap();
            publish(&stage,json!({"same_id":id,"before":before,"after":after}));
        }
        "last-open"=>{
            let after=snapshot(&db,&s,&a);assert_eq!(after,prior("replay")["after"]);
            let types=verify_saved_days(&mut db,&s,&prior("six")["records"]);
            let seventh=fields(&mut db,&s,after["latest"].as_str().unwrap());
            assert!(seventh.iter().any(|v|v["path"]=="/day"&&v["value"]=="2026-11-13"));
            db.conn.execute_batch("PRAGMA query_only=ON").unwrap();
            let historical=db.eight_day_history(&s,&a,"2026-11-08",&Time).unwrap();
            let windows=historical["confirmed_empty_windows"].as_array().unwrap();
            assert_eq!(windows.len(),2);
            assert!(windows.iter().all(|v|v["basis"]=="DATED_EMPTY_SESSIONS"));
            for d in ["2026-11-09","2026-11-10"] {
                assert_eq!(db.eight_day_history(&s,&a,d,&Time).unwrap()["confirmed_empty_windows"],json!([]));
            }
            db.conn.execute_batch("PRAGMA query_only=OFF").unwrap();
            db.close().unwrap();
            let negative=coverage_controls();
            let absent=bare_empty_control("w1-absent",false);
            let shown_empty=bare_empty_control("w1-known-empty",true);
            assert_ne!(absent["before_next_save"]["raw"],shown_empty["before_next_save"]["raw"]);
            assert_eq!(absent["after_reopen"],shown_empty["after_reopen"]);
            assert_ne!(absent["history"],shown_empty["history"]);
            publish(&stage,json!({"after":after,"source_types":types,"dated_windows":windows,"negative":negative,"unrequested":absent,
                "provider_bare_empty":shown_empty,"equal_latest_progress_and_last_save":true,"historical_day_distinguished":true}));
        }
        _=>unreachable!()
    }
}

fn cross_process_history(stage:&str) {
    let mut histories=Vec::new();
    for (label,asked) in [("history-requested",true),("history-untouched",false)] {
        let ids=Sequence::start(match stage {"bare-write"=>101000,"bare-later"=>102000,_=>103000});
        let (mut db,s,a)=open_node(label,stage=="bare-write",&ids);
        if stage=="bare-write" && asked {
            db.eight_personal_batch(&s,&a,&plan(7,7,vec![]),&ids,&Time).unwrap();
        }
        if stage=="bare-later" {
            let same=plan(12,12,vec![day(12)]);
            let first=db.eight_personal_batch(&s,&a,&same,&ids,&Time).unwrap().last_save.unwrap();
            assert_eq!(db.eight_personal_batch(&s,&a,&same,&ids,&Time).unwrap().last_save,Some(first));
        }
        db.conn.execute_batch("PRAGMA query_only=ON").unwrap();
        let before=number(&db,"SELECT total_changes()");
        let h=db.eight_day_history(&s,&a,"2026-11-07",&Time).unwrap();
        assert_eq!(h,db.eight_day_history(&s,&a,"2026-11-07",&Time).unwrap());
        assert_eq!(h["confirmed_empty_windows"].as_array().unwrap().len(),usize::from(asked));
        assert_eq!(before,number(&db,"SELECT total_changes()"));
        db.conn.execute_batch("PRAGMA query_only=OFF").unwrap();
        if stage=="bare-read" && asked {
            let mut past=a.clone();
            for (offset,kind) in ["DISCONNECT","CONNECT"].iter().enumerate(){
                let mut g=past.1.clone();
                g.previous=Some(past.0.clone());g.operation=kind.to_string();
                if offset==1 {g.connection=ids.next().unwrap();}
                let mut ok=s.prepare_action(CONTROL,ptds_app::canonical::value(&g).unwrap(),&mut SyntheticReview,&ids,&Time).unwrap();
                past=db.eight_control(&s,&mut ok,&Time).unwrap();
            }
            let reconnected=db.eight_day_history(&s,&past,"2026-11-07",&Time).unwrap();
            assert_eq!(reconnected["confirmed_empty_windows"],json!([]));
            assert!(db.eight_day_history(&s,&a,"2026-11-07",&Time).is_err());
        }
        db.close().unwrap();
        histories.push(h);
    }
    if stage!="bare-write" {
        assert_eq!(histories[0]["progress"],histories[1]["progress"]);
        assert_eq!(histories[0]["latest_personal_save"],histories[1]["latest_personal_save"]);
        assert!(histories[0]["latest_personal_save"].is_string());
    }
    if stage=="bare-read" {
        assert_eq!(json!(histories),prior("bare-later")["histories"]);
    }
    publish(stage,json!({"histories":histories}));
}


fn coverage_controls()->Value {
    let ids=Sequence::start(79000);
    let (mut db,s,a)=open_node("w1-completeness",true,&ids);
    let acc=subject();
    let fixed=range(7,7);
    let wide=range(7,12);
    let cases=vec![
        ("next page",json!({"days":[],"nextCursor":"next"}),fixed.clone(),true),
        ("has more",json!({"days":[],"hasMore":true}),fixed.clone(),true),
        ("body partial",json!({"days":[],"partial":true}),fixed.clone(),true),
        ("transport partial",json!({"days":[]}),fixed.clone(),false),
        ("wide missing",json!({"days":[day(10)]}),wide.clone(),true),
        ("wide empty",json!({"days":[]}),wide.clone(),true),
        ("processing",json!({"days":[{"day":"2026-11-07","sessions":[],"processing":true}]}),fixed.clone(),true),
        ("foreign record",json!({"days":[{"userId":"other","day":"2026-11-07","sessions":[]}]}),fixed.clone(),true),
        ("conflicting duplicate",json!({"days":[{"day":"2026-11-07","sessions":[]},day(7)]}),fixed.clone(),true),
    ];
    let mut labels=vec![];
    for (name,body,window,complete) in cases {
        let batch=compat::trends(&acc,&acc.subject,&window,&body).unwrap()
            .with_transport_completion(complete).prepare(&window,"sleep").unwrap();
        assert!(batch.completed_empty_days().is_none(),"{name}");
        db.eight_personal_batch(&s,&a,&batch,&ids,&Time).unwrap();
        assert_eq!(db.eight_day_history(&s,&a,"2026-11-07",&Time).unwrap()["confirmed_empty_windows"],json!([]),"{name}");
        labels.push(name);
    }
    let empty=json!({"days":[]});
    let rebound=compat::trends(&acc,&acc.subject,&fixed,&empty).unwrap().prepare(&wide,"sleep");
    assert!(rebound.is_err());
    let other=Account::discover(&json!("other"),&json!({"userId":"other"}),&[]).unwrap();
    let foreign=compat::trends(&other,&other.subject,&fixed,&empty).unwrap().prepare(&fixed,"sleep").unwrap();
    assert!(db.eight_personal_batch(&s,&a,&foreign,&ids,&Time).is_err());
    let wrong=(a.0.clone(),{let mut g=a.1.clone();g.connection="d".repeat(32);g});
    assert!(db.eight_day_history(&s,&wrong,"2026-11-07",&Time).is_err());
    let mut partial=a.clone(); partial.1.personal=Some(other);
    assert!(db.eight_day_history(&s,&partial,"2026-11-07",&Time).is_err());
    db.close().unwrap();
    json!({"no_proof":labels,"rebound_window_rejected":true,"foreign_subject_rejected":true,"wrong_connection_and_subject_read_denied":true})
}

// Exercise both orders through the real admission, per-window Store write and
// read APIs. All cases use separate synthetic nodes, then a second process.
fn date_alias_cases(stage: &str) {
    let empty09 = json!({"day":"2026-11-09","sessions":[]});
    let empty10 = json!({"date":"2026-11-10","sessions":[]});
    let empty11 = json!({"day":"2026-11-11","date":"2026-11-11","sessions":[]});
    let mut conflicting = day(10); // Preserves the raw zero under either item order.
    conflicting["date"] = json!("2026-11-09");
    let mut reversed_dates = conflicting.clone();
    reversed_dates["day"] = json!("2026-11-09");
    reversed_dates["date"] = json!("2026-11-10");
    let mut agreeing = day(10);
    agreeing["date"] = json!("2026-11-10");
    let cases = [
        ("empty-first", vec![empty09.clone(), conflicting.clone()], vec![]),
        ("zero-first", vec![conflicting.clone(), empty09.clone()], vec![]),
        ("reversed-date-fields", vec![empty10.clone(), reversed_dates], vec![]),
        ("unrelated-day", vec![empty11.clone(), conflicting, empty09.clone()], vec![11]),
        ("equal-alias-and-day-only", vec![empty09, empty11, agreeing], vec![9, 11]),
        ("date-only", vec![empty10, day(12)], vec![10]),
    ];
    let writing = stage == "alias-write";
    let mut results = serde_json::Map::new();
    for (index, (name, items, expected)) in cases.into_iter().enumerate() {
        let ids = Sequence::start(200000 + index as u64 * 10000 + if writing { 0 } else { 5000 });
        let (mut db, session, auth) = open_node(&format!("rp01-alias-{name}"), writing, &ids);
        let saved = if writing {
            let batch = plan(7, 13, items);
            let result = db.eight_personal_batch(&session, &auth, &batch, &ids, &Time).unwrap();
            let id = result.last_save.unwrap();
            let before_replay = snapshot(&db, &session, &auth);
            let replay = db.eight_personal_batch(&session, &auth, &batch, &ids, &Time).unwrap();
            assert_eq!(replay.last_save.as_deref(), Some(id.as_str()), "{name}");
            let after_replay = snapshot(&db, &session, &auth);
            for field in ["receipts","observations","sources","confirmations","save_events"] {
                assert_eq!(after_replay[field], before_replay[field], "{name}/{field}");
            }
            id
        } else {
            prior("alias-write")["cases"][name]["saved"].as_str().unwrap().to_owned()
        };
        let checkpoint = snapshot(&db, &session, &auth);
        assert_eq!(checkpoint["latest"], saved, "{name}");
        db.conn.execute_batch("PRAGMA query_only=ON").unwrap();
        let before_reads = number(&db, "SELECT total_changes()");
        let mut covered = Vec::new();
        for d in 7..=13 {
            let date = format!("2026-11-{d:02}");
            let history = db.eight_day_history(&session, &auth, &date, &Time).unwrap();
            assert_eq!(history["latest_personal_save"], saved);
            assert_eq!(history["progress"], checkpoint["raw"]);
            let windows = history["confirmed_empty_windows"].as_array().unwrap();
            assert_eq!(windows.len(), usize::from(expected.contains(&d)), "{name}/{date}");
            if let Some(window) = windows.first() {
                assert_eq!(window["basis"], "DATED_EMPTY_SESSIONS");
                assert_eq!(window["start"], "2026-11-07");
                assert_eq!(window["end"], "2026-11-13");
                covered.push(d);
            }
        }
        assert_eq!(before_reads, number(&db, "SELECT total_changes()"));
        db.conn.execute_batch("PRAGMA query_only=OFF").unwrap();
        let raw = fields(&mut db, &session, &saved);
        let has_zero = raw.iter().any(|f| f["path"] == "/sleepQualityScore/hrv/current" &&
            f["type"] == "number" && f["value"] == "0");
        assert_eq!(has_zero, name != "date-only", "{name}");
        results.insert(name.to_owned(), json!({"saved":saved,"covered":covered,"raw_zero":has_zero}));
        db.close().unwrap();
    }
    if !writing {
        assert_eq!(json!(results), prior("alias-write")["cases"]);
    }
    publish(stage, json!({"cases":results}));
}

fn mixed_owner_cases(stage: &str) {
    let cases = [
        // Additional record owner, its order, ninth-day certainty, admitted zero.
        ("own-only", None, false, true, false),
        ("foreign-first", Some(json!({"userId":"other"})), true, true, false),
        ("foreign-last", Some(json!({"ownerUserId":"other"})), false, true, false),
        ("foreign-duplicate-date", Some(json!({"userId":"other","ownerId":"other"})), false, true, false),
        ("own-conflict", Some(json!({"accountUserId":"me"})), false, false, true),
        ("inherited-conflict", Some(json!({})), true, false, true),
        ("mixed-owner-fields", Some(json!({"userId":"me","ownerId":"other"})), false, false, false),
        ("malformed-owner", Some(json!({"userId":null})), true, false, false),
    ];
    let writing = stage == "scope-write";
    let acc = subject();
    let interval = range(7, 13);
    let mut results = serde_json::Map::new();
    for (index, (name, owner, foreign_first, ninth_empty, zero)) in cases.into_iter().enumerate() {
        let ids = Sequence::start(500000 + index as u64 * 10000 + if writing { 0 } else { 5000 });
        let (mut db, session, authority) = open_node(&format!("rp01-scope-{name}"), writing, &ids);
        let saved = if writing {
            let mut items = vec![
                json!({"userId":"me","day":"2026-11-09","sessions":[]}),
                json!({"userId":"me","date":"2026-11-11","sessions":[]}),
                json!({"userId":"me","day":"2026-11-12","sleepQualityScore":{"hrv":{"current":47}}}),
            ];
            if let Some(fields) = owner {
                let mut extra = day(10);
                extra["date"] = json!("2026-11-09");
                if name == "foreign-duplicate-date" {
                    extra["day"] = extra["date"].clone();
                }
                extra.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
                if foreign_first { items.insert(0, extra); } else { items.push(extra); }
            }
            let source = json!({"userId":"me","days":items});
            let batch = compat::trends(&acc, &acc.subject, &interval, &source).unwrap()
                .prepare(&interval, "sleep").unwrap();
            let first = db.eight_personal_batch(&session, &authority, &batch, &ids, &Time).unwrap();
            let id = first.last_save.unwrap();
            let before = snapshot(&db, &session, &authority);
            let replay = db.eight_personal_batch(&session, &authority, &batch, &ids, &Time).unwrap();
            assert_eq!(replay.last_save.as_deref(), Some(id.as_str()), "{name}");
            let after = snapshot(&db, &session, &authority);
            for key in ["receipts","sources","observations","confirmations","save_events"] {
                assert_eq!(after[key], before[key], "{name}/{key}");
            }
            id
        } else {
            prior("scope-write")["cases"][name]["saved"].as_str().unwrap().to_owned()
        };
        let latest = snapshot(&db, &session, &authority);
        assert_eq!(latest["latest"], saved, "{name}");
        db.conn.execute_batch("PRAGMA query_only=ON").unwrap();
        let before = number(&db, "SELECT total_changes()");
        let mut proofs = serde_json::Map::new();
        for d in 7..=13 {
            let day = format!("2026-11-{d:02}");
            let read = db.eight_day_history(&session, &authority, &day, &Time).unwrap();
            assert_eq!(read["latest_personal_save"], saved);
            assert_eq!(read["progress"], latest["raw"]);
            let ev = read["confirmed_empty_windows"].as_array().unwrap();
            let expected = d == 11 || (d == 9 && ninth_empty);
            assert_eq!(ev.len(), usize::from(expected), "{name}/{day}");
            if expected {
                assert_eq!(ev[0]["start"], interval.start);
                assert_eq!(ev[0]["end"], interval.end);
                proofs.insert(day, ev[0]["proof"].clone());
            }
        }
        assert_eq!(before, number(&db, "SELECT total_changes()"));
        db.conn.execute_batch("PRAGMA query_only=OFF").unwrap();
        let raw = fields(&mut db, &session, &saved);
        assert!(!raw.iter().any(|r| r["value"] == "other"), "{name}");
        let mut numbers: Vec<_> = raw.iter().filter(|r| r["path"] == "/sleepQualityScore/hrv/current")
            .map(|r| { assert_eq!(r["type"], "number"); r["value"].as_str().unwrap().to_owned() }).collect();
        numbers.sort();
        let expected_values = if zero { vec!["0","47"] } else { vec!["47"] };
        assert_eq!(numbers, expected_values, "{name}");
        if ninth_empty && name != "own-only" {
            assert_eq!(results["own-only"]["proofs"], json!(proofs), "{name}");
        }
        results.insert(name.to_owned(), json!({"saved":saved,"proofs":proofs,"stored_values":numbers}));
        db.close().unwrap();
    }
    if !writing { assert_eq!(json!(results), prior("scope-write")["cases"]); }
    publish(stage, json!({"cases":results}));
}
