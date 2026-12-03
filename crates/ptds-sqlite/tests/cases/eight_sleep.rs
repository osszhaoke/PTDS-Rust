use super::*;
use ptds_app::{
    commands::Session,
    eight_sleep::{bed, date_args, inspect},
    garmin_personal::Interval,
};
use ptds_sqlite::eight_sleep::{Authority, CONTROL, Grant};
use serde_json::json;
#[test]
fn eight_sleep_domains_permissions_revisions_and_offline_originals() {
    let (scope, path, ids) = setup("bed-domains");
    let key = DataKey::local(vec![59; 32]).unwrap();
    let mut store = create(scope.clone(), &path, &ids, &key).unwrap();
    let s = store.local_host_ui_session(&ids).unwrap();
    store.activate_connect(&s, &admission(), &C).unwrap();
    let connect = ids.next().unwrap();
    let change =
        |db: &mut Store, s: &Session, op: &str, prior: Option<&Authority>, id: &str, side: &str| {
            let g = Grant {
                personal:None,
                operation: op.into(),
                previous: prior.map(|p| p.0.clone()),
                connection: id.into(),
                side: side.into(),
                zone: Some("Asia/Shanghai".into()),
                start_year: None,recent_days:None,
            };
            let mut a = s
                .prepare_action(CONTROL, serde_json::to_value(g).unwrap(), &mut R, &ids, &C)
                .unwrap();
            db.eight_control(s, &mut a, &C).unwrap()
        };
    let a = change(&mut store, &s, "CONNECT", None, &connect, "left");
    let d = "2026-11-13";
    let period = Interval {
        start: "2026-11-07".into(),
        end: d.into(),
    };
    let at = "2026-01-01T09:30:00Z";
    assert_eq!(
        ptds_app::eight_sleep::account_day(at, Some("Pacific/Kiritimati")).unwrap(),
        "2026-01-01"
    );
    assert_eq!(
        ptds_app::eight_sleep::account_day(at, Some("Pacific/Honolulu")).unwrap(),
        "2025-12-31"
    );
    for status in [
        json!({"side":"left"}),
        json!({"side":"left","timezone":"No/Such"}),
        json!({"side":"left","timezone":"zone.tab"}),
        json!({"side":"left","timezone":"UTC","account":{"timezone":"Pacific/Honolulu"}}),
    ] {
        assert_eq!(bed(&status).unwrap_err().code, "EIGHT_ZONE_REQUIRED");
    }
    let side = bed(&json!({"side":"left","timezone":"Asia/Shanghai"})).unwrap();
    assert!(bed(&json!({"side":"both"})).is_err());
    assert!(bed(&json!({"side":"left","bed":{"side":"right"}})).is_err());
    let payload = json!({"days":[{"date":d,"side":"left","skinTemperatureC":25,"roomTemperatureC":25,
        "bedSurfaceTemperatureC":25,"targetTemperatureC":25,"temperature":25}]});
    let dial = json!({"side":"left","currentLevel":0});
    assert!(
        inspect(
            &payload,
            &json!({"side":"right","currentLevel":0}),
            &side,
            &period,
            d
        )
        .is_err()
    );
    let rows = inspect(&payload, &dial, &side, &period, d).unwrap();
    assert_eq!(rows.len(), 6);
    let raw = rows.iter().find(|r| r.key == "temperature").unwrap();
    assert_eq!((&*raw.metric, &*raw.value), ("UNCLASSIFIED", "25"));
    assert!(rows.iter().any(|r| r.unit == "level" && r.value == "0"));
    let req = store
        .eight_save(&s, &a.0, &period, &rows, &ids, &C)
        .unwrap()
        .unwrap();
    assert!(
        store
            .eight_save(&s, &a.0, &period, &rows, &ids, &C)
            .unwrap()
            .is_none()
    );
    let listing = store.device_saves(&s, "EIGHT_SLEEP", 0, &C.utc()).unwrap();
    assert_eq!(listing["rows"][0]["original"], req);
    assert_eq!(listing["rows"][0]["first"], d);
    let detail = store.catalog_detail(&s, &req, 0, &C.utc()).unwrap();
    for term in ["", "室内空气温度", "Temperature level", "待分类"] {
        let page=store.catalog_list(&s,"DEVICE",term,0,&C.utc()).unwrap();
        assert_eq!(page["rows"][0]["original"],req,"{term}");
        assert_eq!(page["rows"][0]["metrics"],listing["rows"][0]["metrics"]);
    }
    let records = detail["records"].as_array().unwrap();
    assert_eq!(records.len(), 6);
    for r in records {
        assert_eq!(r["side"], "left");
        assert_eq!(
            store
                .catalog_point(&s, r["id"].as_str().unwrap(), 1, &C.utc())
                .unwrap(),
            req
        );
    }
    let old = change(&mut store, &s, "STOP", Some(&a), &connect, "left");
    assert!(
        store
            .eight_save(&s, &a.0, &period, &rows, &ids, &C)
            .is_err()
    );
    let resumed = change(&mut store, &s, "RESUME", Some(&old), &connect, "left");
    let mut correction = rows.clone();
    let item = correction
        .iter_mut()
        .find(|r| r.metric == "BED.SURFACE_TEMPERATURE")
        .unwrap();
    item.value = "26".into();
    let revision = store
        .eight_save(&s, &resumed.0, &period, &correction, &ids, &C)
        .unwrap()
        .unwrap();
    assert_eq!(
        store.device_saves(&s, "EIGHT_SLEEP", 0, &C.utc()).unwrap()["rows"][0]["original"],
        revision
    );
    assert!(
        store
            .eight_save(&s, &a.0, &period, &rows, &ids, &C)
            .is_err()
    );
    let foreign_unit = json!({"days":[{"date":d,"roomTemperatureC":{"value":25,"unit":"F"}}]});
    let unmapped = inspect(&foreign_unit, &json!({}), &side, &period, d).unwrap();
    assert_eq!(
        (&*unmapped[0].metric, &*unmapped[0].unit),
        ("UNCLASSIFIED", "F")
    );
    let changed_unit = store
        .eight_save(&s, &resumed.0, &period, &unmapped, &ids, &C)
        .unwrap()
        .unwrap();
    assert_ne!(req, changed_unit);
    let disconnected = change(
        &mut store,
        &s,
        "DISCONNECT",
        Some(&resumed),
        &connect,
        "left",
    );
    assert!(
        store
            .eight_save(&s, &resumed.0, &period, &rows, &ids, &C)
            .is_err()
    );
    let right_id = ids.next().unwrap();
    let right = change(
        &mut store,
        &s,
        "CONNECT",
        Some(&disconnected),
        &right_id,
        "right",
    );
    assert!(
        store
            .eight_save(&s, &right.0, &period, &rows, &ids, &C)
            .is_err()
    );
    let mut other = rows;
    for r in &mut other {
        r.side = "right".into();
    }
    let right_req = store
        .eight_save(&s, &right.0, &period, &other, &ids, &C)
        .unwrap()
        .unwrap();
    assert_ne!(right_req, req);
    let graphs = store.device_calendar_page(&s, d, 7, 0, &C.utc()).unwrap();
    let groups = graphs["groups"].as_array().unwrap();
    assert!(
        groups
            .iter()
            .any(|g| g["origin"] == format!("{connect}:left")
                && g["metric"] == "BED.SURFACE_TEMPERATURE")
    );
    assert!(
        groups
            .iter()
            .any(|g| g["origin"] == format!("{right_id}:right")
                && g["metric"] == "BED.SURFACE_TEMPERATURE")
    );
    assert!(
        !groups
            .iter()
            .any(|g| g["origin"] == format!("{connect}:left")
                && g["metric"] == "ROOM.AIR_TEMPERATURE")
    );
    let schemas = json!({"tools":[{"name":"get_sleep_days","inputSchema":{"properties":{"start_date":{"type":"string"},"end_date":{"type":"string"}}}}]});
    assert_eq!(
        date_args(&schemas, "get_sleep_days", &period).unwrap(),
        json!({"start_date":"2026-11-07","end_date":d})
    );
    assert!(date_args(&json!({"tools":[]}), "get_sleep_days", &period).is_err());
    let mut history = right.1.clone();
    history.operation = "HISTORY".into();
    history.previous = Some(right.0.clone());
    history.start_year = Some("2024".into());
    let data = ptds_app::canonical::value(&history).unwrap();
    let mut action = s.prepare_action(CONTROL, data, &mut R, &ids, &C).unwrap();
    let older = store.eight_control(&s, &mut action, &C).unwrap();
    assert_eq!(older.1.history_year().unwrap(), Some(2024));
    store.close().unwrap();
    let mut reopened = Store::open_connect_health(scope, &path, &key, &admission()).unwrap();
    let s = reopened.local_host_ui_session(&ids).unwrap();
    reopened.activate_connect(&s, &admission(), &C).unwrap();
    for r in records {
        assert_eq!(
            reopened
                .catalog_point(&s, r["id"].as_str().unwrap(), 1, &C.utc())
                .unwrap(),
            req
        );
    }
    reopened.close().unwrap();
}

#[test]
fn eight_sleep_preset_grants_round_trip_and_reject_invalid_ranges() {
    let (scope, path, ids) = setup("bed-preset-grants");
    let key = DataKey::local(vec![57; 32]).unwrap();
    let mut store = create(scope.clone(), &path, &ids, &key).unwrap();
    let session = store.local_host_ui_session(&ids).unwrap();
    store.activate_connect(&session, &admission(), &C).unwrap();
    let mut grant = Grant {
                personal:None,
        operation: "CONNECT".into(), previous: None, connection: ids.next().unwrap(),
        side: "left".into(), zone: Some("Asia/Shanghai".into()), start_year: None, recent_days: None,
    };
    let mut action = session.prepare_action(CONTROL, ptds_app::canonical::value(&grant).unwrap(), &mut R, &ids, &C).unwrap();
    let mut current = store.eight_control(&session, &mut action, &C).unwrap();
    grant.operation = "HISTORY".into();
    for (days, earliest) in [("7","2026-10-26"),("14","2026-10-19"),("30","2026-10-03")] {
        grant.previous = Some(current.0.clone());
        grant.recent_days = Some(days.into());
        let payload = ptds_app::canonical::value(&grant).unwrap();
        assert_eq!(payload["recent_days"].as_str(), Some(days));
        let mut action = session.prepare_action(CONTROL, payload, &mut R, &ids, &C).unwrap();
        current = store.eight_control(&session, &mut action, &C).unwrap();
        assert_eq!(current.1.earliest("2026-11-01").unwrap(), earliest);
        assert_eq!(store.eight_authority(&session,&C).unwrap().unwrap(), current);
    }
    grant.recent_days = Some("15".into());
    grant.previous = Some(current.0.clone());
    let mut action = session.prepare_action(CONTROL, ptds_app::canonical::value(&grant).unwrap(), &mut R, &ids, &C).unwrap();
    assert!(store.eight_control(&session, &mut action, &C).is_err());
    assert_eq!(store.eight_authority(&session,&C).unwrap().unwrap(), current);
}
