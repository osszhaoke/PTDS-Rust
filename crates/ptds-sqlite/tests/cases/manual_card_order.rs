use ptds_app::commands::Session;
use serde_json::{json, Value};

fn form(name: &str, day: &str, time: Option<&str>, value: &str) -> Value {
    json!({
        "title": name, "day": day, "time": time, "offset": "+08:00", "note": "",
        "fields": [{"id": "000000000000000000000000000000f1", "name": "Steps", "value": value,
                    "unit": "count", "metric": "ACTIVITY.STEPS"}]
    })
}

fn commit(store: &mut Store, session: &Session, id: u64, op: &str,
          original: Option<&str>, previous: Option<&str>, form: Value) -> String {
    // Force request IDs to sort differently from the order in which this test saves them.
    let ids = I(AtomicU64::new(id));
    let payload = json!({"format": "PTDS-MANUAL/1", "original": original,
                         "previous": previous, "form": form});
    let mut action = session.prepare_action(op, payload, &mut R, &ids, &C).unwrap();
    let receipt = store.save_manual(session, &mut action, &C, &|| false).unwrap();
    assert_eq!(receipt.status, "COMMITTED");
    assert_eq!(receipt.request_id, format!("{id:032x}"));
    receipt.request_id
}

fn assert_points(store: &mut Store, session: &Session, expected: &[(&str, &str)]) {
    let cards = store.manual_cards(session, &C.utc()).unwrap();
    let points: Vec<_> = cards.as_array().unwrap().iter().map(|point| {
        (point["original"].as_str().unwrap(), point["value"].as_str().unwrap())
    }).collect();
    assert_eq!(points, expected);
    for (original, value) in expected {
        let detail = store.catalog_detail(session, original, 0, &C.utc()).unwrap();
        assert_eq!(detail["original"], *original);
        assert_eq!(detail["form"]["fields"][0]["value"], *value);
        assert_eq!(store.request_status(session, original, &C.utc()).unwrap()["state"], "COMMITTED");
    }
}

#[test]
fn manual_cards_rank_observations_after_correction_with_tied_clocks() {
    let (scope, path, ids) = setup("manual-order-case");
    let key = DataKey::local(vec![67; 32]).unwrap();
    let mut store = create(scope.clone(), &path, &ids, &key).unwrap();
    let session = store.session(&ids).unwrap();
    store.activate_connect(&session, &admission(), &C).unwrap();
    let day = "2026-11-22";
    let a = commit(&mut store, &session, 0x7000, "MANUAL_SAVE", None, None, form("A", day, None, "20"));
    let b = commit(&mut store, &session, 0xf000, "MANUAL_SAVE", None, None, form("B", day, None, "30"));
    let c = commit(&mut store, &session, 0x2000, "MANUAL_SAVE", None, None, form("C", day, None, "0"));
    assert_points(&mut store, &session, &[(&c, "0"), (&b, "30")]);

    let a1 = commit(&mut store, &session, 0x9100, "MANUAL_CORRECT", Some(&a), Some(&a),
                    form("A corrected", day, Some("20:00"), "22"));
    // Mixed precision on the same date. Correcting A doesn't make A a later observation.
    assert_points(&mut store, &session, &[(&c, "0"), (&b, "30")]);
    let b1 = commit(&mut store, &session, 0x9200, "MANUAL_CORRECT", Some(&b), Some(&b),
                    form("B timed", day, Some("19:00"), "30"));
    let c1 = commit(&mut store, &session, 0x9300, "MANUAL_CORRECT", Some(&c), Some(&c),
                    form("C timed", day, Some("19:00"), "0"));
    // All three have observation times. C and B tie, so C's first-save sequence wins.
    assert_points(&mut store, &session, &[(&a, "22"), (&c, "0")]);
    let b2 = commit(&mut store, &session, 0x9400, "MANUAL_CORRECT", Some(&b), Some(&b1),
                    form("B next day", "2026-11-23", None, "31"));
    assert_points(&mut store, &session, &[(&b, "31"), (&a, "22")]);
    commit(&mut store, &session, 0x9500, "MANUAL_RETRACT", Some(&b), Some(&b2), Value::Null);
    assert_points(&mut store, &session, &[(&a, "22"), (&c, "0")]);
    store.close().unwrap();

    let mut store = Store::open_connect_health(scope, &path, &key, &admission()).unwrap();
    let reopened = store.session(&ids).unwrap();
    assert_points(&mut store, &reopened, &[(&a, "22"), (&c, "0")]);
    assert_eq!(store.catalog_detail(&reopened, &a, 0, &C.utc()).unwrap()["latest"], a1);
    assert_eq!(store.catalog_detail(&reopened, &c, 0, &C.utc()).unwrap()["latest"], c1);
    assert_eq!(store.catalog_detail(&reopened, &b, 0, &C.utc()).unwrap()["retracted"], true);
    store.close().unwrap();
}
