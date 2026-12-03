use super::*;
use ptds_app::{
    eight_sleep::compat::{self, Account, Kind},
    garmin_personal::Interval,
};
use ptds_sqlite::eight_sleep::{Authority, CONTROL, Grant};
use serde_json::{Value, json};

fn account(devices: &[Value]) -> Account {
    Account::discover(&json!("me"), &json!({"userId":"me"}), devices).unwrap()
}
fn source_window() -> Interval {
    Interval {
        start: "2026-11-07".into(),
        end: "2026-11-13".into(),
    }
}
fn response(n: usize, processing: bool) -> Value {
    let mut points = vec![];
    for i in (0..n).rev() {
        points.push(json!([
            format!("2026-11-12T22:{:02}:{:02}Z", i / 60, i % 60),
            61
        ]));
    }
    json!({"userId":"me","days":[{"day":"2026-11-13","sessions":[]},
      {"day":"2026-11-12","sleepQualityScore":{"hrv":{"current":39},"respiratoryRate":{"current":15}},
       "sessions":[{"id":"first","userId":"me","processing":processing,"presenceStart":"2026-11-12T21:00:00Z",
         "presenceEnd":"2026-11-13T05:00:00Z","timeseries":{"heartRate":points,"tempBedC":[["2026-11-12T22:00:00Z",32.2]]}},
         {"id":"second","timeseries":{"heartRate":[["2026-11-12T06:30:00Z",61]]}},
         {"id":"partner-only-private","userId":"partner","timeseries":{"heartRate":[["2026-11-12T06:30:00Z",133]]}}]}]})
}
#[test]
fn personal_sides_time_and_outcome_are_independent() {
    let pod = json!({"deviceId":"pod","leftUserId":"partner","rightUserId":"me","rightHeatingLevel":1,"rightTargetHeatingLevel":3,
        "leftHeatingLevel":44,"hardwareInfo":{"private":"do-not-ingest"}});
    let empty = source_window();
    let owner = account(&[pod.clone()]);
    let sleep = compat::trends(&owner, &owner.subject, &empty, &response(3, true)).unwrap();
    assert_eq!(sleep.outcome, "PROCESSING");
    assert_eq!(sleep.rows.len(), 9);
    assert!(
        sleep
            .rows
            .iter()
            .filter(|r| r.evidence.as_ref().unwrap().kind == Kind::Day)
            .all(|r| r.evidence.as_ref().unwrap().at.is_none())
    );
    assert!(
        !serde_json::to_string(&sleep.rows)
            .unwrap()
            .contains("partner")
    );
    let snap = compat::snapshot(&owner, &empty, "2026-11-13", &pod).unwrap();
    assert_eq!(snap.rows.len(), 2);
    assert!(snap.rows.iter().all(|r| r.side == "right"
        && r.unit == "level"
        && r.evidence.as_ref().unwrap().at.is_none()));
    let both = json!({"deviceId":"both","leftUserId":"me","rightUserId":"me","leftHeatingLevel":0,"rightHeatingLevel":0});
    let dual = account(&[both.clone(), pod.clone()]);
    assert_eq!(
        compat::snapshot(&dual, &empty, "2026-11-13", &both)
            .unwrap()
            .rows
            .len(),
        2
    );
    let unknown = account(&[]);
    assert_eq!(
        compat::snapshot(&unknown, &empty, "2026-11-13", &pod)
            .unwrap()
            .outcome,
        "IDENTITY_INSUFFICIENT"
    );
    assert_eq!(
        compat::trends(&unknown, &unknown.subject, &empty, &response(3, false))
            .unwrap()
            .rows
            .len(),
        9
    );
    assert!(compat::trends(&owner, "foreign", &empty, &response(3, false)).is_err());
    assert_eq!(
        compat::trends(&owner, &owner.subject, &empty, &json!({"days":[]}))
            .unwrap()
            .outcome,
        "CONFIRMED_EMPTY"
    );
    assert_eq!(
        compat::trends(
            &owner,
            &owner.subject,
            &empty,
            &json!({"days":[{"day":"2026-11-12","unknown":1}]})
        )
        .unwrap()
        .outcome,
        "UNSUPPORTED_FIELDS"
    );
    assert!(compat::trends(&owner, &owner.subject, &empty, &json!({"days":"broken"})).is_err());
}
#[test]
fn personal_batches_reconnect_revisions_and_previous_original() {
    let (scope, path, ids) = setup("eight-personal");
    let key = DataKey::local(vec![59; 32]).unwrap();
    let mut db = create(scope.clone(), &path, &ids, &key).unwrap();
    let mut s = db.local_host_ui_session(&ids).unwrap();
    db.activate_connect(&s, &admission(), &C).unwrap();
    let pod = json!({"deviceId":"pod1","leftUserId":"me","rightUserId":"other","leftHeatingLevel":0,"leftTargetHeatingLevel":4});
    let person = account(&[pod.clone()]);
    let period = source_window();
    let change =
        |db: &mut Store, s: &ptds_app::commands::Session, old: Option<&Authority>, op: &str| {
            let conn = if op == "CONNECT" {
                ids.next().unwrap()
            } else {
                old.unwrap().1.connection.clone()
            };
            let g = Grant {
                operation: op.into(),
                previous: old.map(|x| x.0.clone()),
                personal: Some(person.clone()),
                side: "account".into(),
                zone: Some("Etc/UTC".into()),
                start_year: None,
                recent_days: None,
                connection: conn,
            };
            let mut confirm = s
                .prepare_action(
                    CONTROL,
                    ptds_app::canonical::value(&g).unwrap(),
                    &mut R,
                    &ids,
                    &C,
                )
                .unwrap();
            db.eight_control(s, &mut confirm, &C).unwrap()
        };
    let mut a = change(&mut db, &s, None, "CONNECT");
    let plan = |v: &Value| {
        compat::trends(&person, &person.subject, &period, v)
            .unwrap()
            .prepare(&period, "sleep")
            .unwrap()
    };
    let data = response(259, true);
    let initial = plan(&data);
    let batch = db.eight_personal_batch(&s, &a, &initial, &ids, &C).unwrap();
    assert_eq!(batch.next, 128);
    let first = batch.last_save.unwrap();
    db.close().unwrap();
    let reopen = || Store::open_encrypted(scope.clone(), &path, &key).unwrap();
    db = reopen();
    s = db.local_host_ui_session(&ids).unwrap();
    db.activate_connect(&s, &admission(), &C).unwrap();
    while db
        .eight_personal_batch(&s, &a, &initial, &ids, &C)
        .unwrap()
        .next
        < initial.rows().len()
    {}
    let counts = || {
        let raw = rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
        raw.key(None::<&str>, [59u8; 32], false).unwrap();
        raw.query_row(
            "SELECT count(*),count(DISTINCT observation_id) FROM observation",
            [],
            |r| Ok((r.get::<_, i64>(0)? as usize, r.get::<_, i64>(1)? as usize)),
        )
        .unwrap()
    };
    {
        let raw = rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
        raw.key(None::<&str>, [59u8; 32], false).unwrap();
        let samples:Vec<Vec<u8>>=raw.prepare("SELECT original FROM source WHERE source_kind='PROVIDER_API' AND availability='AVAILABLE'").unwrap().query_map([],|r|r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        let mut count = 0;
        for bytes in samples {
            let original: Value = serde_json::from_slice(&bytes).unwrap();
            assert!(matches!(original["format"].as_str(),Some("EIGHT_PERSONAL_OWN_FIELDS_1"|"EIGHT_PERSONAL_OWN_FIELDS_2")));
            if original["format"]=="EIGHT_PERSONAL_OWN_FIELDS_2" {
                assert!(original["documents"].as_object().is_some_and(|m|!m.is_empty()));
            }
            assert!(!String::from_utf8(bytes).unwrap().contains("partner"));
            count += original["records"].as_array().unwrap().len();
        }
        assert_eq!(count, initial.rows().len());
    }

    let n = initial.rows().len();
    assert_eq!(counts(), (n, n));
    db.eight_personal_batch(&s, &a, &initial, &ids, &C).unwrap();
    assert_eq!(counts(), (n, n));
    let stopped = change(&mut db, &s, Some(&a), "STOP");
    assert!(db.eight_personal_batch(&s, &a, &initial, &ids, &C).is_err());
    let disconnected = change(&mut db, &s, Some(&stopped), "DISCONNECT");
    a = change(&mut db, &s, Some(&disconnected), "CONNECT");
    while db
        .eight_personal_batch(&s, &a, &initial, &ids, &C)
        .unwrap()
        .next
        < n
    {}
    assert_eq!(counts(), (n, n));
    let mut newer = response(260, false);
    newer["days"][1]["sleepQualityScore"]["hrv"]["current"] = json!(41);
    let update = plan(&newer);
    while db
        .eight_personal_batch(&s, &a, &update, &ids, &C)
        .unwrap()
        .next
        < update.rows().len()
    {}
    let (revisions, unique) = counts();
    assert_eq!(unique, n + 1);
    assert!(revisions > unique);
    let snapshot = compat::snapshot(&person, &period, "2026-11-13", &pod)
        .unwrap()
        .prepare(&period, "device")
        .unwrap();
    db.eight_personal_batch(&s, &a, &snapshot, &ids, &C)
        .unwrap();
    let saved = counts();
    db.eight_personal_batch(&s, &a, &snapshot, &ids, &C)
        .unwrap();
    assert_eq!(counts(), saved);
    db.close().unwrap();
    let mut db = reopen();
    let s = db.local_host_ui_session(&ids).unwrap();
    assert_eq!(
        db.request_status(&s, &first, &C.utc()).unwrap()["state"],
        "COMMITTED"
    );
    let detail = db.catalog_detail(&s, &first, 0, &C.utc()).unwrap();
    let encoded = serde_json::to_string(&detail).unwrap();
    assert!(!encoded.contains("partner-only-private"));
    db.close().unwrap();
}

/// One owner shares a Pod, and also owns both sides of a second Pod.
#[test]
fn personal_scopes_and_equivalent_points() {
    let shared = json!({"deviceId":"shared","leftUserId":"me","rightUserId":"other"});
    let both = json!({"deviceId":"both","leftUserId":"me","rightUserId":"me"});
    let person = account(&[shared, both]);
    let period = source_window();
    let parse = |v: &Value| compat::trends(&person, &person.subject, &period, v);
    let rows = |a: Value| {
        json!({"days":[{"day":"2026-11-12","sleepQualityScore":{"hrv":{"current":31}},
        "sessions":[{"id":"s","timeseries":{"heartRate":a}}]}]})
    };
    let utc = json!(["2026-11-12T22:20:00Z", 61]);
    let equivalent = json!(["2026-11-12T14:20:00-08:00", 61.0]);
    let later = json!(["2026-11-12T22:20:01Z", 61]);
    let a = parse(&rows(json!([utc, equivalent, later]))).unwrap();
    let b = parse(&rows(json!([later, equivalent, utc]))).unwrap();
    assert_eq!(a.rows, b.rows);
    assert_eq!(a.rows.len(), 3);
    assert_eq!(
        parse(&rows(json!([utc, ["2026-11-12T14:20:00-08:00", 62]])))
            .unwrap_err()
            .code,
        "EIGHT_CONFLICTING_RECORD"
    );
    let mut data = rows(json!([utc]));
    let sessions = data["days"][0]["sessions"].as_array_mut().unwrap();
    for (device, side, name) in [
        ("shared", "right", "partner"),
        ("missing", "left", "unknown"),
        ("both", "left", "mine"),
        ("both", "right", "mine"),
    ] {
        sessions.push(
            json!({"id":name,"side":side,"deviceId":device,"timeseries":{"heartRate":[utc]}}),
        );
    }
    sessions.push(json!({"id":"side-alone","bedSide":"right","timeseries":{"heartRate":[utc]}}));
    sessions.push(json!({"id":"conflict","deviceId":"shared","side":"left","timeseries":{"bedSide":"right","heartRate":[utc]}}));
    sessions.push(json!({"id":"foreign-series","timeseries":{"userId":"other","heartRate":[utc]}}));
    let filtered = parse(&data).unwrap();
    assert_eq!(filtered.outcome, "IDENTITY_INSUFFICIENT");
    assert_eq!(filtered.rows.len(), 4);
    let scopes: std::collections::BTreeSet<_> = filtered
        .rows
        .iter()
        .filter(|r| r.key == "heartRate")
        .map(|r| r.side.as_str())
        .collect();
    assert_eq!(scopes, ["account", "left", "right"].into_iter().collect());
    for r in filtered.rows {
        let e = r.evidence.unwrap();
        assert!(e.permitted(&person, &r.side));
        if r.side != "account" {
            assert_eq!(e.device.as_deref(), Some("both"));
            assert_eq!(e.session.as_deref(), Some("id:mine"));
        }
    }
}

#[test]
fn personal_checkpoint_empty_and_spelling() {
    let (scope, path, ids) = setup("personal-rolling-pointer");
    let key = DataKey::local(vec![53; 32]).unwrap();
    let period = source_window();
    let person = account(&[json!({"deviceId":"pod","rightUserId":"me"})]);
    let mut db = create(scope.clone(), &path, &ids, &key).unwrap();
    let s = db.local_host_ui_session(&ids).unwrap();
    db.activate_connect(&s, &admission(), &C).unwrap();
    let g = Grant {
        operation: "CONNECT".into(),
        previous: None,
        connection: ids.next().unwrap(),
        personal: Some(person.clone()),
        side: "account".into(),
        zone: Some("Etc/UTC".into()),
        start_year: None,
        recent_days: None,
    };
    let mut action = s
        .prepare_action(
            CONTROL,
            ptds_app::canonical::value(&g).unwrap(),
            &mut R,
            &ids,
            &C,
        )
        .unwrap();
    let a = db.eight_control(&s, &mut action, &C).unwrap();
    let get = |v: &Value| {
        compat::trends(&person, &person.subject, &period, v)
            .unwrap()
            .prepare(&period, "sleep")
            .unwrap()
    };
    let mut source = response(2, false);
    source["days"][1]["sessions"][0]["deviceId"] = json!("pod");
    source["days"][1]["sessions"][0]["side"] = json!("right");
    let empty = get(&json!({"days":[]}));
    assert!(
        db.eight_personal_batch(&s, &a, &empty, &ids, &C)
            .unwrap()
            .last_save
            .is_none()
    );
    let first = db
        .eight_personal_batch(&s, &a, &get(&source), &ids, &C)
        .unwrap()
        .last_save
        .unwrap();
    source["days"][1]["sessions"][0]["timeseries"]["heartRate"][0][0] =
        json!("2026-11-12T14:00:01-08:00");
    assert_eq!(
        db.eight_personal_batch(&s, &a, &get(&source), &ids, &C)
            .unwrap()
            .last_save
            .as_ref(),
        Some(&first)
    );
    let pod = json!({"deviceId":"pod","rightUserId":"me","rightHeatingLevel":0});
    let snap = compat::snapshot(&person, &period, &period.end, &pod)
        .unwrap()
        .prepare(&period, "device")
        .unwrap();
    let device = db
        .eight_personal_batch(&s, &a, &snap, &ids, &C)
        .unwrap()
        .last_save
        .unwrap();
    assert_ne!(device, first);
    assert_eq!(
        db.eight_personal_batch(&s, &a, &empty, &ids, &C)
            .unwrap()
            .last_save
            .as_ref(),
        Some(&first)
    );
    assert_eq!(
        db.device_saves(&s, "EIGHT_SLEEP", 0, &C.utc()).unwrap()["rows"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    db.close().unwrap();
    // Simulate candidate02's persisted checkpoint after an empty response; all receipts stay intact.
    let raw = rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
    raw.key(None::<&str>, [53u8; 32], false).unwrap();
    assert_eq!(
        raw.execute(
            "UPDATE eight_sleep_progress SET body=json_set(body,'$.batches.sleep.last_save',NULL)",
            []
        )
        .unwrap(),
        1
    );
    drop(raw);
    let mut db = Store::open_encrypted(scope, &path, &key).unwrap();
    let s = db.local_host_ui_session(&ids).unwrap();
    db.activate_connect(&s, &admission(), &C).unwrap();
    let p = db.eight_progress(&s, &a, &C).unwrap();
    assert_eq!(p.batches["sleep"].last_save.as_ref(), Some(&first));
    assert_eq!(p.batches["device"].last_save.as_ref(), Some(&device));
    assert_eq!(
        db.eight_personal_batch(&s, &a, &empty, &ids, &C)
            .unwrap()
            .last_save
            .as_ref(),
        Some(&first)
    );
    assert_eq!(
        db.request_status(&s, &first, &C.utc()).unwrap()["state"],
        "COMMITTED"
    );
    assert_eq!(
        db.device_saves(&s, "EIGHT_SLEEP", 0, &C.utc()).unwrap()["rows"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    db.close().unwrap();
}

#[test]
fn typed_fields_survive_offline_and_unknown_only_replay() {
    let (scope,path,ids)=setup("eight-all-fields-offline");
    let key=DataKey::local(vec![43;32]).unwrap();
    let person=account(&[json!({"deviceId":"shared","leftUserId":"me","rightUserId":"other"})]);
    let period=source_window();
    let mut db=create(scope.clone(),&path,&ids,&key).unwrap();
    let session=db.local_host_ui_session(&ids).unwrap();
    db.activate_connect(&session,&admission(),&C).unwrap();
    let grant=Grant{operation:"CONNECT".into(),previous:None,connection:ids.next().unwrap(),personal:Some(person.clone()),
        side:"account".into(),zone:Some("Etc/UTC".into()),start_year:None,recent_days:None};
    let mut consent=session.prepare_action(CONTROL,ptds_app::canonical::value(&grant).unwrap(),&mut R,&ids,&C).unwrap();
    let authority=db.eight_control(&session,&mut consent,&C).unwrap();
    let mut body=json!({"days":[{"day":"2026-11-12","extras":{"a/b~":[null,false,0,{},[],["x",1.25]],
        "unit":"ms","timestamp":"2026-11-12T03:00:00Z","members":[{"userId":"other","hidden":"foreign-marker"},{"userId":"me","own":true}],
        "access_token":"secret-marker"},"samples":(0..70).collect::<Vec<usize>>()}]});
    let plan=|doc:&Value|compat::trends(&person,&person.subject,&period,doc).unwrap().prepare(&period,"sleep").unwrap();
    assert!(plan(&body).rows().is_empty());
    let first=db.eight_personal_batch(&session,&authority,&plan(&body),&ids,&C).unwrap().last_save.unwrap();
    assert_eq!(db.eight_personal_batch(&session,&authority,&plan(&body),&ids,&C).unwrap().last_save.as_ref(),Some(&first));
    body["days"][0]["extras"]["a/b~"][2]=json!(1);
    let changed=db.eight_personal_batch(&session,&authority,&plan(&body),&ids,&C).unwrap().last_save.unwrap();
    assert_ne!(first,changed);
    db.close().unwrap();
    let mut db=Store::open_encrypted(scope,&path,&key).unwrap();
    let session=db.local_host_ui_session(&ids).unwrap();
    let lookup=|db:&mut Store,id:&str|{
        let mut fields=Vec::new();
        loop{
            let p=db.catalog_source_fields(&session,id,fields.len() as u64,&C.utc()).unwrap();
            assert_eq!(p["original"],id);assert!(p["rows"].as_array().unwrap().len()<=64);
            fields.extend(p["rows"].as_array().unwrap().iter().cloned());
            if p["more"]==false{assert_eq!(fields.len() as u64,p["total"]);break}
        }
        fields
    };
    let old=lookup(&mut db,&first);
    assert_eq!(old.iter().filter(|r|r["path"].as_str().unwrap().starts_with("/samples/")).count(),70);
    let get=|rows:&[Value],path:&str|rows.iter().find(|r|r["path"]==path).map(|r|(r["type"].clone(),r["value"].clone()));
    for (suffix,ty,value) in [("0","null","null"),("1","boolean","false"),("2","number","0"),("3","object","{}"),("4","array","[]"),("5/0","string","x"),("5/1","number","1.25")]{
        assert_eq!(get(&old,&format!("/extras/a~1b~0/{suffix}")),Some((json!(ty),json!(value))));
    }
    assert!(get(&old,"/extras/missing").is_none());
    let printed=serde_json::to_string(&old).unwrap();
    assert!(!printed.contains("foreign-marker")&&!printed.contains("secret-marker"));
    assert_eq!(get(&lookup(&mut db,&changed),"/extras/a~1b~0/2"),Some((json!("number"),json!("1"))));
    assert_eq!(db.device_saves(&session,"EIGHT_SLEEP",0,&C.utc()).unwrap()["rows"].as_array().unwrap().len(),2);
    db.close().unwrap();
}
