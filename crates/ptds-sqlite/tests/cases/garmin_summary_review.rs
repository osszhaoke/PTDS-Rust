fn delivery(
    unit: &str,
    event: &str,
    day: &str,
    offset: i32,
    field: &str,
    value: Option<u64>,
) -> Option<Vec<u8>> {
    let mut v = json!({"summaryId":event,"calendarDate":day,"startTimeOffsetInSeconds":offset});
    if let Some(n) = value {
        v[field] = json!(n);
    }
    garmin_daily(unit, &serde_json::to_vec(&v).unwrap()).unwrap()
}

#[test]
fn garmin_changed_summary_keeps_receipt_history_and_later_summary() {
    let (scope, path, ids) = setup("garmin-correction");
    let key = DataKey::local(vec![47; 32]).unwrap();
    let mut st = create(scope.clone(), &path, &ids, &key).unwrap();
    let s = st.session(&ids).unwrap();
    st.activate_connect(&s, &admission(), &C).unwrap();
    let unit = "device-one";
    st.start_device(&s, GARMIN, unit, &mut R, &ids, &C).unwrap();
    let ticket = st.device_ticket(&s, GARMIN, unit, &C).unwrap();
    let raw = |name, field, n| delivery(unit, name, "2026-11-12", 28800, field, n).unwrap();
    let a = st
        .save_device_delivery(
            &s,
            &ticket,
            raw("a", "totalSteps", Some(1200)),
            &ids,
            &C,
            &|| false,
        )
        .unwrap()["request_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        st.save_device_delivery(
            &s,
            &ticket,
            raw("a", "steps", Some(1200)),
            &ids,
            &C,
            &|| false
        )
        .unwrap()["request_id"],
        a
    );
    let proposed = st
        .save_device_delivery(
            &s,
            &ticket,
            raw("a", "steps", Some(1350)),
            &ids,
            &C,
            &|| false,
        )
        .unwrap();
    assert_eq!(proposed["state"], "PENDING_REVIEW");
    let p = proposed["proposal"].as_str().unwrap();
    assert_eq!(
        st.save_device_delivery(
            &s,
            &ticket,
            raw("a", "totalSteps", Some(1350)),
            &ids,
            &C,
            &|| false
        )
        .unwrap(),
        proposed
    );
    let mut snapshot = st.begin_history(&s, &C.utc()).unwrap();
    let prepared = st.garmin_decision_payload(&s, &a, p, "1", &C).unwrap();
    let b = st
        .save_device_delivery(
            &s,
            &ticket,
            raw("b", "totalSteps", Some(700)),
            &ids,
            &C,
            &|| false,
        )
        .unwrap()["request_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(a, b);
    let detail = st.catalog_detail(&s, &a, 0, &C.utc()).unwrap();
    assert_eq!(detail["garmin_reviews"].as_array().unwrap().len(), 1);
    assert_eq!(detail["garmin_reviews"][0]["saved"]["steps"], "1200");
    assert_eq!(detail["garmin_reviews"][0]["incoming"]["steps"], "1350");
    let mut cancel = s
        .prepare_action("GARMIN_ACCEPT", prepared.clone(), &mut R, &ids, &C)
        .unwrap();
    assert_eq!(
        st.resolve_garmin(&s, &mut cancel, &C, &|| true)
            .unwrap_err()
            .code,
        "CANCELLED_NOT_COMMITTED"
    );
    let mut apply = s
        .prepare_action("GARMIN_ACCEPT", prepared, &mut R, &ids, &C)
        .unwrap();
    let decision = apply.request().to_owned();
    let fake_ticket = ids.next().unwrap();
    st.track_catalog_delivery(&s, Some(&fake_ticket), "GARMIN_ACCEPT", &decision, &a)
        .unwrap();
    let saved = st.resolve_garmin(&s, &mut apply, &C, &|| false).unwrap();
    assert_eq!(
        st.resolve_garmin(&s, &mut apply, &C, &|| false).unwrap(),
        saved
    );
    assert_eq!(saved.observations[0].revision, "2");
    let recovered = st.catalog_delivery(&s, &C.utc()).unwrap();
    assert_eq!(recovered["state"], "COMMITTED");
    assert_eq!(recovered["original"], a);
    assert_eq!(recovered["request"], decision);
    st.acknowledge_catalog_delivery(&s, &decision, &fake_ticket, &C.utc())
        .unwrap();
    for n in [1200, 1350, 1200] {
        assert_eq!(
            st.save_device_delivery(&s, &ticket, raw("a", "steps", Some(n)), &ids, &C, &|| false)
                .unwrap()["request_id"],
            a
        );
    }
    let historical = st.history_page(&s, &mut snapshot, &C.utc()).unwrap();
    assert_eq!(historical["rows"].as_array().unwrap().len(), 1);
    assert_eq!(historical["rows"][0]["row"]["canonical_value"], "1200");
    let detail = st.catalog_detail(&s, &a, 0, &C.utc()).unwrap();
    assert_eq!(detail["garmin_reviews"], json!([]));
    assert_eq!(detail["records"][0]["value"], "1350");
    assert_eq!(detail["records"][1]["value"], "1200");
    let t = st.device_trend_series(&s, &C.utc()).unwrap();
    assert!(
        t[0]["points"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["value"] == "1350" && x["revision"] == "2")
    );
    for rev in [1, 2] {
        assert_eq!(
            st.catalog_point(
                &s,
                detail["records"][0]["id"].as_str().unwrap(),
                rev,
                &C.utc()
            )
            .unwrap(),
            a
        );
    }
    let pending = st
        .save_device_delivery(&s, &ticket, raw("b", "steps", Some(0)), &ids, &C, &|| false)
        .unwrap();
    assert!(delivery(unit, "b", "2026-11-12", 28800, "totalSteps", None).is_none());
    let p0 = pending["proposal"].as_str().unwrap();
    let payload = st.garmin_decision_payload(&s, &b, p0, "1", &C).unwrap();
    let mut keep = s
        .prepare_action("GARMIN_KEEP", payload, &mut R, &ids, &C)
        .unwrap();
    let kept = st.resolve_garmin(&s, &mut keep, &C, &|| false).unwrap();
    assert!(kept.observations.is_empty());
    assert_eq!(
        st.catalog_detail(&s, &b, 0, &C.utc()).unwrap()["records"][0]["value"],
        "700"
    );
    assert_eq!(
        st.save_device_delivery(&s, &ticket, raw("b", "steps", Some(0)), &ids, &C, &|| false)
            .unwrap()["request_id"],
        b
    );
    let zero = delivery(unit, "a", "2026-11-13", -18000, "steps", Some(0)).unwrap();
    let id0 = st
        .save_device_delivery(&s, &ticket, zero, &ids, &C, &|| false)
        .unwrap()["proposal"]
        .as_str()
        .unwrap()
        .to_owned();
    let input = st.garmin_decision_payload(&s, &a, &id0, "2", &C).unwrap();
    assert_eq!(
        input["incoming"],
        json!({"day":"2026-11-13","offset":"-05:00","steps":"0"})
    );
    assert!(st.garmin_decision_payload(&s, &b, &id0, "1", &C).is_err());
    let mut apply = s
        .prepare_action("GARMIN_ACCEPT", input, &mut R, &ids, &C)
        .unwrap();
    st.resolve_garmin(&s, &mut apply, &C, &|| false).unwrap();
    st.close().unwrap();
    let mut st = Store::open_encrypted(scope, &path, &key).unwrap();
    let s = st.session(&ids).unwrap();
    st.activate_connect(&s, &admission(), &C).unwrap();
    for id in [&a, &b, &decision, &kept.request_id] {
        assert_eq!(
            st.request_status(&s, id, &C.utc()).unwrap()["state"],
            "COMMITTED"
        );
    }
    let data = st.catalog_detail(&s, &a, 0, &C.utc()).unwrap();
    let values = data["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["value"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(values, ["0", "1350", "1200"]);
    let series = st.device_trend_series(&s, "2026-11-13T16:00:00Z").unwrap();
    assert_eq!(series[0]["offset"], "-05:00");
    let point = series[0]["points"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["value"] == "0")
        .unwrap();
    assert_eq!(point["day"], "2026-11-13");
    assert_eq!(
        st.catalog_point(&s, point["id"].as_str().unwrap(), 3, &C.utc())
            .unwrap(),
        a
    );
    st.close().unwrap();
    println!("Garmin-A={a} Garmin-B={b} decision={decision} revisions=3,1");
}

#[test]
fn garmin_pending_permission_isolation_and_reopen() {
    let (scope, path, ids) = setup("garmin-pending-isolation");
    let key = DataKey::local(vec![45; 32]).unwrap();
    let mut st = create(scope.clone(), &path, &ids, &key).unwrap();
    let s = st.session(&ids).unwrap();
    st.activate_connect(&s, &admission(), &C).unwrap();
    let unit = "ga";
    let other = "gb";
    for unit in [unit, other] {
        st.start_device(&s, GARMIN, unit, &mut R, &ids, &C).unwrap();
    }
    let ticket = st.device_ticket(&s, GARMIN, unit, &C).unwrap();
    let tb = st.device_ticket(&s, GARMIN, other, &C).unwrap();
    let incoming = |u, v| delivery(u, "one", "2026-11-12", 28800, "totalSteps", Some(v)).unwrap();
    let a = st
        .save_device_delivery(&s, &ticket, incoming(unit, 900), &ids, &C, &|| false)
        .unwrap()["request_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let other_id = st
        .save_device_delivery(&s, &tb, incoming(other, 900), &ids, &C, &|| false)
        .unwrap()["request_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(other_id, a);
    let p = st
        .save_device_delivery(&s, &ticket, incoming(unit, 600), &ids, &C, &|| false)
        .unwrap()["proposal"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        st.garmin_decision_payload(&s, &other_id, &p, "1", &C)
            .is_err()
    );
    let (s2, path2, _) = setup("garmin-second-space");
    let ids2 = I(AtomicU64::new(5000));
    let other_key = DataKey::local(vec![41; 32]).unwrap();
    let mut second = create(s2, &path2, &ids2, &other_key).unwrap();
    let person = second.session(&ids2).unwrap();
    second.activate_connect(&person, &admission(), &C).unwrap();
    second
        .start_device(&person, GARMIN, unit, &mut R, &ids2, &C)
        .unwrap();
    let t2 = second.device_ticket(&person, GARMIN, unit, &C).unwrap();
    assert!(
        second
            .save_device_delivery(&person, &ticket, incoming(unit, 600), &ids2, &C, &|| false)
            .is_err()
    );
    let second_id = second
        .save_device_delivery(&person, &t2, incoming(unit, 850), &ids2, &C, &|| false)
        .unwrap()["request_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(second_id, a);
    assert!(
        second
            .garmin_decision_payload(&person, &a, &p, "1", &C)
            .is_err()
    );
    second.close().unwrap();
    st.close().unwrap();
    let mut st = Store::open_encrypted(scope.clone(), &path, &key).unwrap();
    let s = st.session(&ids).unwrap();
    st.activate_connect(&s, &admission(), &C).unwrap();
    assert_eq!(
        st.catalog_detail(&s, &a, 0, &C.utc()).unwrap()["garmin_reviews"][0]["eligible"],
        false
    );
    st.start_device(&s, GARMIN, unit, &mut R, &ids, &C).unwrap();
    let payload = st.garmin_decision_payload(&s, &a, &p, "1", &C).unwrap();
    let mut waiting = s
        .prepare_action("GARMIN_ACCEPT", payload, &mut R, &ids, &C)
        .unwrap();
    let t = st.device_ticket(&s, GARMIN, unit, &C).unwrap();
    st.control_device(&s, GARMIN, unit, "GRANT_PAUSE", &mut R, &ids, &C)
        .unwrap();
    assert!(st.resolve_garmin(&s, &mut waiting, &C, &|| false).is_err());
    st.control_device(&s, GARMIN, unit, "GRANT_RESUME", &mut R, &ids, &C)
        .unwrap();
    assert!(st.resolve_garmin(&s, &mut waiting, &C, &|| false).is_err());
    assert!(st.ticket_for_offline_push(&s, unit, &t, &C).is_err());
    st.control_device(&s, GARMIN, unit, "GRANT_DISCONNECT", &mut R, &ids, &C)
        .unwrap();
    st.start_device(&s, GARMIN, unit, &mut R, &ids, &C).unwrap();
    assert!(
        st.save_device_delivery(&s, &t, incoming(unit, 400), &ids, &C, &|| false)
            .is_err()
    );
    assert!(st.garmin_decision_payload(&s, &a, &p, "1", &C).is_err());
    assert_eq!(
        st.catalog_detail(&s, &a, 0, &C.utc()).unwrap()["records"][0]["value"],
        "900"
    );
    let fresh = st.device_ticket(&s, GARMIN, unit, &C).unwrap();
    let again = st
        .save_device_delivery(&s, &fresh, incoming(unit, 600), &ids, &C, &|| false)
        .unwrap()["proposal"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(again, p);
    assert!(st.garmin_decision_payload(&s, &a, &p, "1", &C).is_err());
    let active = st.catalog_detail(&s, &a, 0, &C.utc()).unwrap();
    assert_eq!(active["garmin_reviews"].as_array().unwrap().len(), 1);
    let new = st.garmin_decision_payload(&s, &a, &again, "1", &C).unwrap();
    let mut approved = s
        .prepare_action("GARMIN_ACCEPT", new, &mut R, &ids, &C)
        .unwrap();
    st.resolve_garmin(&s, &mut approved, &C, &|| false).unwrap();
    assert_eq!(
        st.catalog_detail(&s, &a, 0, &C.utc()).unwrap()["records"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    st.close().unwrap();
}

#[test]
fn garmin_new_permission_review_is_visible_with_a_full_page_of_expired_offers() {
    let (scope, path, ids) = setup("garmin-review-page");
    let key = DataKey::local(vec![49; 32]).unwrap();
    let mut store = create(scope, &path, &ids, &key).unwrap();
    let session = store.session(&ids).unwrap();
    store.activate_connect(&session, &admission(), &C).unwrap();
    let unit = "bounded";
    let raw =
        |value| delivery(unit, "day", "2026-11-12", 28800, "totalSteps", Some(value)).unwrap();
    store
        .start_device(&session, GARMIN, unit, &mut R, &ids, &C)
        .unwrap();
    let ticket = store.device_ticket(&session, GARMIN, unit, &C).unwrap();
    let original = store
        .save_device_delivery(&session, &ticket, raw(1200), &ids, &C, &|| false)
        .unwrap()["request_id"]
        .as_str()
        .unwrap()
        .to_owned();
    for number in 1300..1333 {
        assert_eq!(
            store
                .save_device_delivery(&session, &ticket, raw(number), &ids, &C, &|| false)
                .unwrap()["state"],
            "PENDING_REVIEW"
        );
    }
    store
        .control_device(&session, GARMIN, unit, "GRANT_PAUSE", &mut R, &ids, &C)
        .unwrap();
    store
        .control_device(&session, GARMIN, unit, "GRANT_RESUME", &mut R, &ids, &C)
        .unwrap();
    let renewed = store.device_ticket(&session, GARMIN, unit, &C).unwrap();
    let fresh = store
        .save_device_delivery(&session, &renewed, raw(1300), &ids, &C, &|| false)
        .unwrap();
    let detail = store
        .catalog_detail(&session, &original, 0, &C.utc())
        .unwrap();
    let offers = detail["garmin_reviews"].as_array().unwrap();
    assert!(
        offers
            .iter()
            .any(|p| p["proposal"] == fresh["proposal"] && p["eligible"] == true)
    );
    assert_eq!(offers.iter().filter(|p| p["eligible"] == true).count(), 1);
    assert_eq!(detail["records"][0]["value"], "1200");
    store.close().unwrap();
}
