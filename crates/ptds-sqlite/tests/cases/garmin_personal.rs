use super::*;
use ptds_app::{commands::Session, garmin_personal::Day};
use ptds_sqlite::garmin_personal::{Authority, CONTROL, Grant};

#[test]
fn daily_reconciliation_garmin_empty_zero_late_and_reopen() {
    use ptds_app::garmin_personal::daily_page;
    let (scope, path, ids) = setup("garmin-november-day-receipts");
    let key = DataKey::local(vec![74;32]).unwrap();
    let mut store=create(scope.clone(), &path, &ids, &key).unwrap();
    let s=store.local_host_ui_session(&ids).unwrap();
    store.activate_connect(&s,&admission(),&C).unwrap();
    let connection=ids.next().unwrap();
    let grant=Grant::make("CONNECT",None,&connection,&ids.next().unwrap(),7).unwrap();
    let mut action=s.prepare_action(CONTROL,serde_json::to_value(grant).unwrap(),&mut R,&ids,&C).unwrap();
    let (control,_)=store.garmin_personal_control(&s,&mut action,&C).unwrap();
    let date="2026-11-30";
    let rows=|db:&mut Store,session:&Session,day:&str|{
        db.day_receipts(session,"GARMIN","ACTIVITY.STEPS",&connection,day,0,&C.utc()).unwrap()["rows"].as_array().unwrap().clone()
    };
    assert!(rows(&mut store,&s,date).is_empty());
    let sync=|db:&mut Store,content:Option<&[u8]>|{
        let plan=db.garmin_personal_round(&s,&control,date,&ids,&C).unwrap();
        let range=&plan.remaining[0];
        let page=content.map(|bytes|daily_page(bytes,range).unwrap());
        db.garmin_personal_page_result(&s,&plan,range,page.as_ref().ok_or(ptds_app::Error::new("PROVIDER_RATE_LIMITED")),&ids,&C).unwrap()
    };
    assert!(sync(&mut store,None).is_none());
    assert_eq!(rows(&mut store,&s,date)[0]["outcome"],"RATE_LIMITED");
    assert!(rows(&mut store,&s,date)[0]["received"].is_null());
    assert!(sync(&mut store,Some(b"[]")).is_none());
    assert_eq!(rows(&mut store,&s,date)[0]["outcome"],"VENDOR_EMPTY");
    let source=br#"[{"calendarDate":"2026-11-29","totalSteps":0},{"calendarDate":"2026-11-30"}]"#;
    let original=sync(&mut store,Some(source)).unwrap();
    assert!(sync(&mut store,Some(source)).is_none());
    store.close().unwrap();
    let mut store=Store::open_connect_health(scope,&path,&key,&admission()).unwrap();
    let s=store.local_host_ui_session(&ids).unwrap();
    store.activate_connect(&s,&admission(),&C).unwrap();
    let history=rows(&mut store,&s,"2026-11-29");
    assert_eq!(history.len(),4);
    assert_eq!(history[0]["outcome"],"UNCHANGED");
    assert_eq!(history[1]["outcome"],"SAVED");
    assert_ne!(history[0]["request"],history[1]["request"]);
    assert_eq!(history[0]["received"],1);
    assert_eq!(history[0]["originals"],serde_json::json!([original]));
    assert_eq!(rows(&mut store,&s,date)[0]["outcome"],"FIELD_MISSING");
    let fields=store.catalog_source_fields(&s,&original,0,&C.utc()).unwrap();
    assert!(fields["rows"].as_array().unwrap().iter().any(|r|r["path"]=="/0/totalSteps"&&r["value"]=="0"));
    store.close().unwrap();
}
#[test]
fn garmin_personal_retains_only_admitted_source_rows() {
    use ptds_app::garmin_personal::daily_page;
    let (scope, path, ids) = setup("garmin-original-fields");
    let key = DataKey::local(vec![55; 32]).unwrap();
    let mut store = create(scope.clone(), &path, &ids, &key).unwrap();
    let s = store.local_host_ui_session(&ids).unwrap();
    store.activate_connect(&s, &admission(), &C).unwrap();
    let g = Grant::make("CONNECT", None, &ids.next().unwrap(), &ids.next().unwrap(), 7).unwrap();
    let mut action = s.prepare_action(CONTROL, serde_json::to_value(g).unwrap(), &mut R, &ids, &C).unwrap();
    let grant = store.garmin_personal_control(&s, &mut action, &C).unwrap();
    let sync = |store: &mut Store, s: &Session, raw: &[u8]| {
        let plan = store.garmin_personal_round(s, &grant.0, "2026-11-26", &ids, &C).unwrap();
        let interval = &plan.remaining[0];
        let page = daily_page(raw, interval).unwrap();
        store.garmin_personal_page_result(s, &plan, interval, Ok(&page), &ids, &C).unwrap()
    };
    let raw = br#"[{"calendarDate":"2026-11-26","totalSteps":0,"unapproved":9},{"calendarDate":"2026-11-25","totalSteps":null},{"calendarDate":"2026-11-24"}]"#;
    let first = sync(&mut store, &s, raw).unwrap();
    assert!(sync(&mut store, &s, raw).is_none());
    let changed = br#"[{"calendarDate":"2026-11-24","totalSteps":null}]"#;
    let source_only = sync(&mut store, &s, changed).unwrap();
    assert!(sync(&mut store, &s, changed).is_none());
    store.close().unwrap();
    let mut store = Store::open_connect_health(scope, &path, &key, &admission()).unwrap();
    let s = store.local_host_ui_session(&ids).unwrap();
    store.activate_connect(&s, &admission(), &C).unwrap();
    let first_page = store.catalog_source_fields(&s, &first, 0, &C.utc()).unwrap();
    let rows = first_page["rows"].as_array().unwrap();
    assert!(rows.iter().any(|v| v["path"] == "/0/totalSteps" && v["value"] == "0"));
    assert!(rows.iter().any(|v| v["path"] == "/1/totalSteps" && v["type"] == "null"));
    assert!(rows.iter().all(|v| v["path"] != "/2/totalSteps" && v["path"] != "/0/unapproved"));
    let new_page = store.catalog_source_fields(&s, &source_only, 0, &C.utc()).unwrap();
    assert!(new_page["rows"].as_array().unwrap().iter().any(|v| v["path"] == "/0/totalSteps" && v["type"] == "null"));
    assert_eq!(store.catalog_detail(&s, &source_only, 0, &C.utc()).unwrap()["records"].as_array().unwrap().len(), 0);
    store.close().unwrap();
}

#[test]
fn garmin_personal_ranges_revisions_permission_and_originals() {
    let (scope, path, ids) = setup("garmin-personal");
    let key = DataKey::local(vec![53; 32]).unwrap();
    let mut store = create(scope.clone(), &path, &ids, &key).unwrap();
    let mut session = store.local_host_ui_session(&ids).unwrap();
    store.activate_connect(&session, &admission(), &C).unwrap();
    let connection = ids.next().unwrap();
    let region = ids.next().unwrap();
    let set = |store: &mut Store, s: &Session, op: &str, prev: Option<&Authority>, span: u8| {
        let g = Grant::make(op, prev, &connection, &region, span).unwrap();
        let mut action = s
            .prepare_action(CONTROL, serde_json::to_value(g).unwrap(), &mut R, &ids, &C)
            .unwrap();
        store.garmin_personal_control(s, &mut action, &C).unwrap()
    };
    let d = |day: &str, steps| Day {
        day: day.into(),
        steps,
    };
    let a = set(&mut store, &session, "CONNECT", None, 30);
    let empty = store
        .garmin_personal_round(&session, &a.0, "2026-11-26", &ids, &C)
        .unwrap();
    assert!(
        store
            .garmin_personal_result(&session, &empty, &empty.remaining[0], Ok(&[]), &ids, &C)
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .garmin_personal_result(
                &session,
                &empty,
                &empty.remaining[1],
                Ok(&[d("2026-11-26", None)]),
                &ids,
                &C
            )
            .unwrap()
            .is_none()
    );
    let waiting = store.garmin_personal_view(&session, &C).unwrap();
    assert!(waiting["last"].is_null());
    assert_eq!(waiting["progress"]["outcome"], "MISSING_STEPS");
    let p = store
        .garmin_personal_round(&session, &a.0, "2026-11-26", &ids, &C)
        .unwrap();
    assert_eq!(p.remaining.len(), 2);
    let first = store
        .garmin_personal_result(
            &session,
            &p,
            &p.remaining[0],
            Ok(&[d("2026-10-28", Some(0)), d("2026-11-24", None)]),
            &ids,
            &C,
        )
        .unwrap()
        .unwrap();
    // An acknowledgement can be lost after the first transaction. Replaying the stale result must not commit again.
    assert!(
        store
            .garmin_personal_result(
                &session,
                &p,
                &p.remaining[0],
                Ok(&[d("2026-10-28", Some(1))]),
                &ids,
                &C
            )
            .is_err()
    );
    assert_eq!(
        store.garmin_personal_view(&session, &C).unwrap()["last"]["id"],
        first
    );
    store
        .garmin_personal_result(
            &session,
            &p,
            &p.remaining[1],
            Err(ptds_app::Error::new("PROVIDER_RATE_LIMITED")),
            &ids,
            &C,
        )
        .unwrap();
    let view = store.garmin_personal_view(&session, &C).unwrap();
    assert_eq!(view["progress"]["outcome"], "PROVIDER_RATE_LIMITED");
    assert_eq!(view["last"]["id"], first);
    store.close().unwrap();
    store = Store::open_connect_health(scope.clone(), &path, &key, &admission()).unwrap();
    session = store.local_host_ui_session(&ids).unwrap();
    store.activate_connect(&session, &admission(), &C).unwrap();
    let retained = store.catalog_source_fields(&session, &first, 0, &C.utc()).unwrap();
    let fields = retained["rows"].as_array().unwrap();
    let zero = fields.iter().find(|v| v["path"] == "/0/totalSteps").unwrap();
    assert_eq!(zero["value"], "0");
    assert_eq!(zero["type"], "number");
    assert_eq!(zero["brand"], "Garmin");
    assert_eq!(zero["array_depths"], serde_json::json!([0]));
    assert!(fields.iter().any(|v| v["path"] == "/0/calendarDate" && v["value"] == "2026-10-28"));
    assert!(fields.iter().all(|v| v["path"] != "/1/totalSteps"));
    let retry = store
        .garmin_personal_round(&session, &a.0, "2026-11-27", &ids, &C)
        .unwrap();
    assert_eq!(retry.remaining.as_slice(), &p.remaining[1..]);
    assert_eq!(p.round, retry.round);
    let last = store
        .garmin_personal_result(
            &session,
            &retry,
            &retry.remaining[0],
            Ok(&[d("2026-11-26", Some(2))]),
            &ids,
            &C,
        )
        .unwrap()
        .unwrap();
    let seven = set(&mut store, &session, "RANGE", Some(&a), 7);
    let p = store
        .garmin_personal_round(&session, &seven.0, "2026-11-26", &ids, &C)
        .unwrap();
    assert_eq!(p.remaining[0].start, "2026-11-20");
    assert!(
        store
            .garmin_personal_result(
                &session,
                &p,
                &p.remaining[0],
                Ok(&[d("2026-11-26", Some(2))]),
                &ids,
                &C
            )
            .unwrap()
            .is_none()
    );
    let p = store
        .garmin_personal_round(&session, &seven.0, "2026-11-26", &ids, &C)
        .unwrap();
    let corrected = store
        .garmin_personal_result(
            &session,
            &p,
            &p.remaining[0],
            Ok(&[d("2026-11-26", Some(9))]),
            &ids,
            &C,
        )
        .unwrap()
        .unwrap();
    let original = store.catalog_detail(&session, &last, 0, &C.utc()).unwrap();
    let changed = store
        .catalog_detail(&session, &corrected, 0, &C.utc())
        .unwrap();
    let obs = original["records"][0]["id"].as_str().unwrap();
    assert_eq!(original["records"][0]["raw"], "2");
    assert_eq!(changed["records"][0]["raw"], "9");
    assert_eq!(changed["records"][0]["id"], obs);
    assert_eq!(changed["records"][0]["revision"], 2);
    assert_eq!(
        store.catalog_point(&session, obs, 1, &C.utc()).unwrap(),
        last
    );
    assert_eq!(
        store.catalog_point(&session, obs, 2, &C.utc()).unwrap(),
        corrected
    );
    let data = store
        .device_calendar_page(&session, "2026-11-26", 30, 0, &C.utc())
        .unwrap();
    assert_eq!(data["groups"][0]["kind"], "GARMIN_PERSONAL_API");
    let p = store
        .garmin_personal_round(&session, &seven.0, "2026-11-26", &ids, &C)
        .unwrap();
    let stop = set(&mut store, &session, "STOP", Some(&seven), 7);
    assert!(
        store
            .garmin_personal_result(
                &session,
                &p,
                &p.remaining[0],
                Ok(&[d("2026-11-26", Some(19))]),
                &ids,
                &C
            )
            .is_err()
    );
    let resume = set(&mut store, &session, "RESUME", Some(&stop), 7);
    let p = store
        .garmin_personal_round(&session, &resume.0, "2026-11-26", &ids, &C)
        .unwrap();
    assert!(
        store
            .garmin_personal_result(&session, &p, &p.remaining[0], Ok(&[]), &ids, &C)
            .unwrap()
            .is_none()
    );
    let p = store
        .garmin_personal_round(&session, &resume.0, "2026-11-26", &ids, &C)
        .unwrap();
    set(&mut store, &session, "DISCONNECT", Some(&resume), 7);
    assert!(
        store
            .garmin_personal_result(&session, &p, &p.remaining[0], Ok(&[]), &ids, &C)
            .is_err()
    );
    store.close().unwrap();
    let mut reopened = Store::open_connect_health(scope, &path, &key, &admission()).unwrap();
    let s = reopened.local_host_ui_session(&ids).unwrap();
    reopened.activate_connect(&s, &admission(), &C).unwrap();
    let view = reopened.garmin_personal_view(&s, &C).unwrap();
    assert_eq!(view["connected"], false);
    assert_eq!(view["last"]["id"], corrected);
    assert_eq!(
        reopened.catalog_point(&s, obs, 2, &C.utc()).unwrap(),
        corrected
    );
    reopened.close().unwrap();
}
#[test]
fn garmin_personal_history_recent_empty_retry_stop_restart() {
    let (scope, path, ids) = setup("garmin-personal-history");
    let key = DataKey::local(vec![77; 32]).unwrap();
    let mut store = create(scope.clone(), &path, &ids, &key).unwrap();
    let s = store.local_host_ui_session(&ids).unwrap();
    store.activate_connect(&s, &admission(), &C).unwrap();
    let commit = |db: &mut Store, grant: Grant| {
        let mut a = s.prepare_action(CONTROL, serde_json::to_value(grant).unwrap(), &mut R, &ids, &C).unwrap();
        db.garmin_personal_control(&s, &mut a, &C).unwrap()
    };
    let conn = ids.next().unwrap();
    let region = ids.next().unwrap();
    let first = commit(&mut store, Grant::make("CONNECT", None, &conn, &region, 7).unwrap());
    let permit = commit(&mut store, Grant::history(&first, 2024).unwrap());
    let round = |db: &mut Store, id: &str| db.garmin_personal_round(&s, id, "2024-03-02", &ids, &C).unwrap();
    let recent = round(&mut store,&permit.0);
    assert_eq!(recent.remaining[0].start, "2024-02-25");
    store.garmin_personal_result(&s,&recent,&recent.remaining[0],Ok(&[]),&ids,&C).unwrap();
    let feb = round(&mut store,&permit.0);
    assert_eq!((&*feb.remaining[0].start,&*feb.remaining[0].end),("2024-01-28","2024-02-24"));
    store.garmin_personal_result(&s,&feb,&feb.remaining[0],Err(ptds_app::Error::new("GARMIN_NETWORK")),&ids,&C).unwrap();
    assert_eq!(round(&mut store,&permit.0).remaining,feb.remaining);
    let stop=commit(&mut store,Grant::make("STOP",Some(&permit),&conn,&region,7).unwrap());
    let resumed=commit(&mut store,Grant::make("RESUME",Some(&stop),&conn,&region,7).unwrap());
    let day = Day{day:"2024-02-01".into(),steps:Some(0)};
    assert!(store.garmin_personal_result(&s,&feb,&feb.remaining[0],Ok(std::slice::from_ref(&day)),&ids,&C).is_err());
    let replay=round(&mut store,&resumed.0);
    assert_eq!(replay.remaining,feb.remaining);
    assert!(store.garmin_personal_result(&s,&replay,&replay.remaining[0],Ok(&[day]),&ids,&C).unwrap().is_some());
    let jan=round(&mut store,&resumed.0);
    assert_eq!((&*jan.remaining[0].start,&*jan.remaining[0].end),("2024-01-01","2024-01-27"));
    store.garmin_personal_result(&s,&jan,&jan.remaining[0],Ok(&[]),&ids,&C).unwrap();
    assert!(store.garmin_personal_pending(&s,&resumed.0,&C).unwrap().is_none());
    let next=round(&mut store,&resumed.0);
    store.garmin_personal_result(&s,&next,&next.remaining[0],Ok(&[]),&ids,&C).unwrap();
    assert!(store.garmin_personal_pending(&s,&resumed.0,&C).unwrap().is_none());
    let after_gap=store.garmin_personal_round(&s,&resumed.0,"2024-04-10",&ids,&C).unwrap();
    assert_eq!(after_gap.remaining[0].start,"2024-04-04");
    assert!(after_gap.covered_from.is_none());
}
