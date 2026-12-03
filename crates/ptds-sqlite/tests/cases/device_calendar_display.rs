#[test]
fn device_catalog_keeps_vendor_days_history_and_zero_on_one_calendar() {
    use ptds_app::device_delivery::{soma_spo2, SOMA};
    let (scope, path, ids) = setup("display-calendar");
    let key = DataKey::local(vec![73; 32]).unwrap();
    let mut store = create(scope, &path, &ids, &key).unwrap();
    let session = store.session(&ids).unwrap();
    store.activate_connect(&session, &admission(), &C).unwrap();
    let mut originals = std::collections::BTreeMap::new();
    let reading = serde_json::to_vec(&json!({"format":"PTDS-SOMA-REALTIME/1","device":"band-a","capture":"sample",
        "received_at":"2026-11-13T00:03:00+08:00","packet_kind":"realtime","quality":"raw","unit":"percent","value":97})).unwrap();
    for (name, unit, body, label) in [
        (GARMIN, "watch", daily("watch", "day-zero", Some(0)).unwrap(), "Garmin"),
        (SOMA, "band-a", soma_spo2("band-a", &reading).unwrap().unwrap(), "Soma Loop")
    ] {
        store.start_device(&session, name, unit, &mut R, &ids, &C).unwrap();
        let ticket = store.device_ticket(&session, name, unit, &C).unwrap();
        let save = store.save_device_delivery(&session, &ticket, body, &ids, &C, &|| false).unwrap();
        let id = save["request_id"].as_str().unwrap().to_owned();
        let info = store.catalog_detail(&session, &id, 0, &C.utc()).unwrap();
        assert_eq!(info["title"], label);
        originals.insert(label,id);
    }
    let windows = store.catalog_device_series(&session, "2026-11-13", &C.utc()).unwrap();
    assert_eq!(windows.len(), 2);
    for (span,first) in [(7,"2026-11-07"),(14,"2026-10-31"),(30,"2026-10-15")] {
        let page=store.device_calendar_page(&session,"2026-11-13",span,0,&C.utc()).unwrap();
        assert_eq!(page["groups"][0]["days"][0],first);
        assert_eq!(page["groups"][0]["days"].as_array().unwrap().len(),span as usize);
        assert_eq!(page["more"],false);
    }
    assert!(store.device_calendar_page(&session,"2026-11-13",15,0,&C.utc()).is_err());
    for src in ["GARMIN_PUSH","SOMA_SDK"] {
        let current=store.device_readings(&session,src,None,0,&C.utc()).unwrap();
        let points=current["rows"].as_array().unwrap();
        assert_eq!(points.len(),1);
        let item=&points[0];
        let history=store.device_readings(&session,src,Some((item["origin"].as_str().unwrap(),item["metric"].as_str().unwrap(),item["unit"].as_str().unwrap())),0,&C.utc()).unwrap();
        assert_eq!(history["rows"][0],*item);
        assert_eq!(item["device_name"],if src=="GARMIN_PUSH"{"watch"}else{"band-a"});
        let foreign=store.device_readings(&session,src,Some(("foreign",item["metric"].as_str().unwrap(),item["unit"].as_str().unwrap())),0,&C.utc()).unwrap();
        assert_eq!(foreign["rows"].as_array().unwrap().len(),0);
    }
    for w in windows {
        assert_eq!(w["days"][0], "2026-11-07");
        assert_eq!(w["days"][6], "2026-11-13");
        let points=w["points"].as_array().unwrap();
        assert_eq!(points.len(),1);
        let point=&points[0];
        let label = match w["kind"].as_str().unwrap() {
            "GARMIN_PUSH" => { assert_eq!(point["value"], "0"); "Garmin" }
            "SOMA_SDK" => { assert_eq!(point["value"], "97"); "Soma Loop" }
            other => panic!("Invalid display source {other}")
        };
        let original=store.catalog_point(&session,point["id"].as_str().unwrap(),1,&C.utc()).unwrap();
        assert_eq!(original,originals[label]);
        let details=store.observation_page(&session,0,&json!({"observation":point["id"]}),true,&C.utc()).unwrap();
        assert_eq!(details["rows"][0]["display_source_kind"],w["kind"]);
        assert_eq!(details["rows"][0]["source_kind"],"SYNTHETIC_EVENT");
    }
    for (end,first) in [("2026-11-24","2026-11-18"),("2027-01-01","2026-12-26"),("2024-03-03","2024-02-26")] {
        let empty=store.catalog_device_series(&session,end,&C.utc()).unwrap();
        assert_eq!(empty.len(),2);
        for w in empty {
            assert_eq!(w["days"][0],first);
            assert_eq!(w["days"][6],end);
            assert!(w["points"].as_array().unwrap().is_empty());
        }
    }
    assert!(store.catalog_device_series(&session,"2026-02-30",&C.utc()).is_err());
    store.close().unwrap();
}


#[test]
fn device_readings_compare_observation_time_even_when_packets_arrive_late() {
    use ptds_app::device_delivery::{soma_spo2, SOMA};
    let (scope,path,ids)=setup("inventory-late-observation");
    let key=DataKey::local(vec![71;32]).unwrap();
    let mut store=create(scope,&path,&ids,&key).unwrap();
    let session=store.session(&ids).unwrap();
    store.activate_connect(&session,&admission(),&C).unwrap();
    for device in ["band-north","band-south"] {
        store.start_device(&session,SOMA,device,&mut R,&ids,&C).unwrap();
    }
    let mut saved=std::collections::BTreeMap::new();
    for (device,capture,time,value) in [
        ("band-north","later","2026-11-13T18:00:00+08:00",98),
        ("band-south","same","2026-11-13T17:00:00+08:00",96),
        ("band-north","late-arrival","2026-11-13T10:01:00+08:00",93),
        ("band-north","earlier-day","2026-11-12T23:59:00+08:00",94),
    ] {
        let frame=json!({"format":"PTDS-SOMA-REALTIME/1","device":device,"capture":capture,
            "received_at":time,"packet_kind":"realtime","quality":"raw","unit":"percent","value":value});
        let row=soma_spo2(device,&serde_json::to_vec(&frame).unwrap()).unwrap().unwrap();
        let ticket=store.device_ticket(&session,SOMA,device,&C).unwrap();
        let result=store.save_device_delivery(&session,&ticket,row,&ids,&C,&||false).unwrap();
        saved.insert(value,result["request_id"].as_str().unwrap().to_owned());
    }
    let page=store.device_readings(&session,"SOMA_SDK",None,0,&C.utc()).unwrap();
    let rows=page["rows"].as_array().unwrap();
    assert_eq!(rows.len(),2);
    for (name,value) in [("band-north",98),("band-south",96)] {
        let point=rows.iter().find(|p|p["device_name"]==name).unwrap();
        assert_eq!(point["value"],value.to_string());
        let original=store.catalog_point(&session,point["id"].as_str().unwrap(),1,&C.utc()).unwrap();
        assert_eq!(saved[&value],original);
        let series=(point["origin"].as_str().unwrap(),point["metric"].as_str().unwrap(),point["unit"].as_str().unwrap());
        let history=store.device_readings(&session,"SOMA_SDK",Some(series),0,&C.utc()).unwrap();
        let values:Vec<_>=history["rows"].as_array().unwrap().iter().map(|p|p["value"].as_str().unwrap()).collect();
        if name=="band-north"{assert_eq!(values,["98","93","94"]);}else{assert_eq!(values,["96"]);}
    }
    store.close().unwrap();
}
