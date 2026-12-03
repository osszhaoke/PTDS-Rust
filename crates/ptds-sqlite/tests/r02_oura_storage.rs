use ptds_app::{
    Error, Result, canonical,
    commands::Session,
    ports::{Clock, Ids, Review, ReviewKind},
    provider_api::*,
};
use ptds_sqlite::{HostStorageScope, Store, encryption::DataKey};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    collections::VecDeque,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
struct I(AtomicU64);
impl Ids for I {
    fn next(&self) -> Result<String> {
        Ok(format!("{:032x}", self.0.fetch_add(1, Ordering::SeqCst)))
    }
}
struct C(Cell<u64>);
impl Clock for C {
    fn millis(&self) -> u64 {
        self.0.get()
    }
    fn utc(&self) -> String {
        "2026-11-12T00:00:00Z".into()
    }
}
struct R;
impl Review for R {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Ok(ReviewKind::Engineering)
    }
}
fn test_scope() -> HostStorageScope {
    HostStorageScope::o3_synthetic(std::path::Path::new(
        "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/completion-20261112-r01",
    ))
    .unwrap()
}
fn setup(label: &str) -> (Store, Session, I, C, PathBuf, DataKey) {
    let root = PathBuf::from(
        "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/completion-20261112-r01",
    );
    for c in ["spaces", "backups", "exports"] {
        std::fs::create_dir_all(root.join(c)).unwrap();
    }
    let scope = test_scope();
    let p = scope
        .target(
            "spaces",
            &format!(
                "provider-{label}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ),
        )
        .unwrap();
    let ids = I(AtomicU64::new(1));
    let key = DataKey::local(vec![51; 32]).unwrap();
    let c = C(Cell::new(1));
    let creation = Session::new_in_branch(
        ids.next().unwrap(),
        ids.next().unwrap(),
        ids.next().unwrap(),
        1,
        &ids,
    )
    .unwrap();
    let profile = ptds_app::provider_admission::AssetProfile::synthetic();
    let mut action = creation
        .prepare_profile_action(
            "CREATE_SPACE",
            json!({"target":p.to_str().unwrap()}),
            &profile,
            &mut R,
            &ids,
            &c,
        )
        .unwrap();
    let mut s = Store::create_admitted(scope, &p, &ids, &key, &creation, &mut action, &c).unwrap();
    let session = s.session(&ids).unwrap();
    (s, session, ids, C(Cell::new(1)), p, key)
}
fn plan(s: &mut Store, session: &Session, ids: &I, c: &C) -> FetchPlan {
    let window = Window {
        start_day: "2026-11-05".into(),
        end_day: "2026-11-11".into(),
        last_completed_vendor_day: "2026-11-11".into(),
    };
    let scope = PermissionScope {
        context: session.context().unwrap().clone(),
        connection_id: ids.next().unwrap(),
        connection_generation: "1".into(),
        window: window.clone(),
        duration_ms: "600000".into(),
        max_records: "2000".into(),
        max_raw_bytes: MAX_TOTAL_BYTES.to_string(),
        nature: "SYNTHETIC".into(),
        admission_digest: Some(
            ptds_app::provider_admission::AssetProfile::synthetic()
                .digest()
                .unwrap(),
        ),
        preserve_projected_response: true,
        purpose: "LOCAL_SYNTHETIC_PROVIDER_INGEST".into(),
    };
    let mut a = session
        .prepare_action(
            "GRANT_START",
            canonical::value(&scope).unwrap(),
            &mut R,
            ids,
            c,
        )
        .unwrap();
    let p = a.request().to_owned();
    assert_eq!(
        s.provider_start(session, &mut a, c).unwrap()["state"],
        "COMMITTED"
    );
    FetchPlan {
        context: scope.context,
        connection_id: scope.connection_id,
        connection_generation: "1".into(),
        request_id: ids.next().unwrap(),
        permission_id: p,
        permission_revision: "1".into(),
        window,
        nature: "SYNTHETIC".into(),
        admission_digest: Some(
            ptds_app::provider_admission::AssetProfile::synthetic()
                .digest()
                .unwrap(),
        ),
    }
}
struct T(VecDeque<Vec<u8>>);
impl Transport for T {
    fn page(&mut self, _: PageRequest<'_>, _: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        self.0
            .pop_front()
            .ok_or_else(|| Error::new("NETWORK_FAILURE"))
    }
}
fn fetched(p: FetchPlan, value: u64, empty: bool) -> CompleteWindow {
    let a = if empty {
        vec![]
    } else {
        vec![
            json!({"id":"a","day":"2026-11-10","steps":value,"timestamp":"2026-11-10T00:00:00+08:00"}),
            json!({"id":"b","day":"2026-11-10","steps":value,"timestamp":"2026-11-10T00:00:00+08:00"}),
        ]
    };
    let t = vec![
        serde_json::to_vec(&json!({"data":a,"next_token":null})).unwrap(),
        br#"{"data":[],"next_token":null}"#.to_vec(),
    ];
    FetchService::default()
        .fetch(p, &mut T(t.into()), &|| false)
        .unwrap()
}
fn commit(s: &mut Store, session: &Session, p: &FetchPlan, ids: &I, c: &C, value: u64) -> Value {
    s.provider_admit(session, p, c).unwrap();
    s.provider_commit(session, &fetched(p.clone(), value, false), ids, c, &|| {
        false
    })
    .unwrap()
}
#[test]
fn same_request_and_vendor_version_idempotence_new_version_append() {
    let (mut s, se, ids, c, path, key) = setup("versions");
    let mut p = plan(&mut s, &se, &ids, &c);
    let first = commit(&mut s, &se, &p, &ids, &c, 1025);
    assert_eq!(first["state"], "COMMITTED");
    assert_eq!(s.provider_admit(&se, &p, &c).unwrap(), first);
    assert_eq!(
        s.provider_commit(&se, &fetched(p.clone(), 999, false), &ids, &c, &|| false)
            .unwrap_err()
            .code,
        "REQUEST_CONFLICT"
    );
    assert_eq!(
        s.provider_commit(&se, &fetched(p.clone(), 1025, false), &ids, &c, &|| false)
            .unwrap(),
        first
    );
    p.request_id = ids.next().unwrap();
    let same = commit(&mut s, &se, &p, &ids, &c, 1025);
    assert_eq!(same["receipt"]["observations"], json!([]));
    assert_eq!(s.page(&se, 0, &c.utc()).unwrap().len(), 2);
    p.request_id = ids.next().unwrap();
    let changed = commit(&mut s, &se, &p, &ids, &c, 1500);
    assert_eq!(
        changed["receipt"]["observations"].as_array().unwrap().len(),
        2
    );
    let page = s.page(&se, 0, &c.utc()).unwrap();
    assert_eq!(page.len(), 4);
    assert_eq!(
        page.iter()
            .filter(|r| r.revision == "1" && r.row.value == "1025")
            .count(),
        2
    );
    assert_eq!(
        page.iter()
            .filter(|r| r.revision == "2" && r.row.value == "1500")
            .count(),
        2
    );
    let source = s
        .source(
            &se,
            &page.iter().find(|r| r.revision == "2").unwrap().source_id,
            &c.utc(),
        )
        .unwrap();
    assert!(source.original.unwrap().windows(4).any(|x| x == b"1500"));
    assert!(source.metadata["provider_ingest"].is_object());
    s.close().unwrap();
    let mut s = Store::open_encrypted(test_scope(), &path, &key).unwrap();
    let se = s.session(&ids).unwrap();
    assert_eq!(
        s.request_status(&se, first["request_id"].as_str().unwrap(), &c.utc())
            .unwrap(),
        first
    );
    assert!(s.provider_admit(&se, &p, &c).is_ok());
    let mut next = p;
    next.request_id = ids.next().unwrap();
    next.context = se.context().unwrap().clone();
    assert_eq!(
        s.provider_admit(&se, &next, &c).unwrap_err().code,
        "PROVIDER_PERMISSION_INACTIVE"
    );
    s.close().unwrap();
}
#[test]
fn occupied_control_id_and_changed_plan_rejected_before_retry() {
    let (mut s, se, ids, c, _, _) = setup("namespace");
    let p = plan(&mut s, &se, &ids, &c);
    let mut bad = p.clone();
    bad.request_id = p.permission_id.clone();
    assert_eq!(
        s.provider_admit(&se, &bad, &c).unwrap_err().code,
        "REQUEST_CONFLICT"
    );
    let original = commit(&mut s, &se, &p, &ids, &c, 1);
    bad = p;
    bad.connection_generation = "2".into();
    assert_eq!(
        s.provider_admit(&se, &bad, &c).unwrap_err().code,
        "REQUEST_CONFLICT"
    );
    assert_eq!(
        s.request_status(&se, &bad.request_id, &c.utc()).unwrap(),
        original
    );
    s.close().unwrap();
}
#[test]
fn pause_rejects_late_window_and_reopen_never_resumes() {
    let (mut s, se, ids, c, path, key) = setup("pause");
    let p = plan(&mut s, &se, &ids, &c);
    s.provider_admit(&se, &p, &c).unwrap();
    let done = fetched(p.clone(), 1, false);
    let mut a = se
        .prepare_action(
            "GRANT_PAUSE",
            json!({"permission_id":p.permission_id,"expected_revision":"1"}),
            &mut R,
            &ids,
            &c,
        )
        .unwrap();
    s.provider_control(&se, &mut a, &c).unwrap();
    assert_eq!(
        s.provider_commit(&se, &done, &ids, &c, &|| false).unwrap()["state"],
        "INTERRUPTED"
    );
    assert!(s.page(&se, 0, &c.utc()).unwrap().is_empty());
    s.close().unwrap();
    let mut s = Store::open_encrypted(test_scope(), &path, &key).unwrap();
    let se = s.session(&ids).unwrap();
    assert_eq!(
        s.request_status(&se, &p.request_id, &c.utc()).unwrap()["state"],
        "INTERRUPTED"
    );
    s.close().unwrap();
}
#[test]
fn mid_commit_cancellation_rolls_back_pages_and_facts() {
    let (mut s, se, ids, c, path, key) = setup("cancel");
    let p = plan(&mut s, &se, &ids, &c);
    s.provider_admit(&se, &p, &c).unwrap();
    let n = Cell::new(0);
    assert!(
        s.provider_commit(&se, &fetched(p.clone(), 1, false), &ids, &c, &|| {
            let x = n.get();
            n.set(x + 1);
            x >= 3
        })
        .is_err()
    );
    assert_eq!(
        s.request_status(&se, &p.request_id, &c.utc()).unwrap()["state"],
        "CANCELLED"
    );
    assert!(s.page(&se, 0, &c.utc()).unwrap().is_empty());
    s.close().unwrap();
    Store::open_encrypted(test_scope(), &path, &key)
        .unwrap()
        .close()
        .unwrap();
}
#[test]
fn expiry_and_changed_generation_rejected() {
    let (mut s, se, ids, c, _, _) = setup("expiry");
    let mut p = plan(&mut s, &se, &ids, &c);
    p.connection_generation = "2".into();
    assert_eq!(
        s.provider_admit(&se, &p, &c).unwrap_err().code,
        "PROVIDER_BINDING_MISMATCH"
    );
    p.connection_generation = "1".into();
    c.0.set(600001);
    assert_eq!(
        s.provider_admit(&se, &p, &c).unwrap_err().code,
        "PROVIDER_PERMISSION_INACTIVE"
    );
    s.close().unwrap();
}
#[test]
fn complete_empty_window_is_committed_without_fabricated_fact() {
    let (mut s, se, ids, c, path, key) = setup("empty");
    let p = plan(&mut s, &se, &ids, &c);
    s.provider_admit(&se, &p, &c).unwrap();
    let v = s
        .provider_commit(&se, &fetched(p.clone(), 1, true), &ids, &c, &|| false)
        .unwrap();
    assert_eq!(v["state"], "COMMITTED");
    assert_eq!(v["receipt"]["record_count"], "0");
    assert_eq!(v["receipt"]["sources"].as_array().unwrap().len(), 2);
    s.close().unwrap();
    Store::open_encrypted(test_scope(), &path, &key)
        .unwrap()
        .close()
        .unwrap();
}
#[test]
fn token_pending_owner_unknown_response_is_not_replayed() {
    let (mut s, se, ids, c, path, key) = setup("token");
    let id = ids.next().unwrap();
    let connection = ids.next().unwrap();
    s.provider_token_intent(&se, &id, &connection, "1", "REFRESH", &c)
        .unwrap();
    assert_eq!(
        s.provider_token_intent(&se, &id, &connection, "1", "REFRESH", &c)
            .unwrap_err()
            .code,
        "REQUEST_CONFLICT"
    );
    s.close().unwrap();
    let mut s = Store::open_encrypted(test_scope(), &path, &key).unwrap();
    let se = s.session(&ids).unwrap();
    assert_eq!(
        s.request_status(&se, &id, &c.utc()).unwrap()["state"],
        "DELIVERY_UNKNOWN"
    );
    s.close().unwrap();
}

fn inject(path: &std::path::Path, sql: &str) {
    let c = rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
    c.key(None::<&str>, &[51u8; 32], false).unwrap();
    c.execute_batch(sql).unwrap();
    c.close().unwrap();
}
#[test]
fn audit_failure_releases_no_provider_receipt() {
    let (mut s, se, ids, c, path, _) = setup("audit-fail");
    let p = plan(&mut s, &se, &ids, &c);
    commit(&mut s, &se, &p, &ids, &c, 10);
    inject(
        &path,
        "CREATE TRIGGER fixture_audit BEFORE INSERT ON access_event BEGIN SELECT RAISE(ABORT,'SYNTHETIC_AUDIT_FAILURE'); END;",
    );
    assert_eq!(
        s.request_status(&se, &p.request_id, &c.utc())
            .unwrap_err()
            .code,
        "AUDIT_UNAVAILABLE"
    );
    inject(&path, "DROP TRIGGER fixture_audit;");
    assert_eq!(
        s.request_status(&se, &p.request_id, &c.utc()).unwrap()["state"],
        "COMMITTED"
    );
    s.close().unwrap();
}
#[test]
fn warning_reserve_allows_audited_status_and_pause() {
    let (mut s, se, ids, c, path, _) = setup("reserve");
    let p = plan(&mut s, &se, &ids, &c);
    commit(&mut s, &se, &p, &ids, &c, 10);
    inject(&path, "UPDATE space SET business_events=999904;");
    assert_eq!(
        s.request_status(&se, &p.request_id, &c.utc()).unwrap()["state"],
        "COMMITTED"
    );
    let mut a = se
        .prepare_action(
            "GRANT_PAUSE",
            json!({"permission_id":p.permission_id,"expected_revision":"1"}),
            &mut R,
            &ids,
            &c,
        )
        .unwrap();
    assert_eq!(
        s.provider_control(&se, &mut a, &c).unwrap()["state"],
        "COMMITTED"
    );
    s.close().unwrap();
}
#[test]
fn original_and_metadata_failure_roll_back_entire_window() {
    let (mut s, se, ids, c, path, key) = setup("rollback");
    let p = plan(&mut s, &se, &ids, &c);
    s.provider_admit(&se, &p, &c).unwrap();
    inject(
        &path,
        "CREATE TRIGGER fixture_full BEFORE INSERT ON provider_page BEGIN SELECT RAISE(ABORT,'SYNTHETIC_STORAGE_FAILURE'); END;",
    );
    assert!(
        s.provider_commit(&se, &fetched(p.clone(), 1, false), &ids, &c, &|| false)
            .is_err()
    );
    assert_eq!(
        s.request_status(&se, &p.request_id, &c.utc()).unwrap()["state"],
        "FAILED"
    );
    assert!(s.page(&se, 0, &c.utc()).unwrap().is_empty());
    inject(&path, "DROP TRIGGER fixture_full;");
    s.close().unwrap();
    Store::open_encrypted(test_scope(), &path, &key)
        .unwrap()
        .close()
        .unwrap();
}

#[path = "r02_oura_o3_storage.rs"]
mod o3;

// D070 query probes use fresh admitted encrypted synthetic spaces, not old O3 roots.
// SQL creates volume/version fixtures only; the public SAVE path is tested by m1 service.
mod m1 {
    use ptds_app::{Result, canonical, commands::Session, connect_contract::{RuntimeAdmission,unhex}, ports::{Clock,Ids,Review,ReviewKind}};
    use ptds_sqlite::{Store,HostStorageScope,encryption::DataKey};
    use rusqlite::{Connection,params};
    use serde_json::{Value,json};
    use std::{cell::Cell,path::PathBuf,collections::BTreeSet};
    struct H(Cell<u64>);
    impl Ids for H {fn next(&self)->Result<String>{let n=self.0.get()+1;self.0.set(n);Ok(format!("{n:032x}"))}}
    impl Clock for H {fn millis(&self)->u64{1} fn utc(&self)->String{"2026-11-13T00:00:00Z".into()}}
    struct Yes;
    impl Review for Yes {fn confirm(&mut self,_:&str,_:&str,_:&str)->Result<ReviewKind>{Ok(ReviewKind::Engineering)}}
    fn setup(label:&str)->(Store,Session,Connection,H,Value) {
        let root=PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
        let raw=std::fs::read(root.join("fixtures/release.json")).unwrap();
        let key=unhex(&std::fs::read_to_string(root.join("fixtures/public-key.txt")).unwrap()).unwrap();
        let admission=RuntimeAdmission::engineering(&raw,&key,&"c".repeat(32),1794528000).unwrap();
        setup_for(label,&root,&admission)
    }
    fn setup_for(label:&str, root:&std::path::Path, admission:&RuntimeAdmission)->(Store,Session,Connection,H,Value) {
        let h=H(Cell::new(10000));
        let scope=HostStorageScope::connect_synthetic(&root).unwrap().with_runtime(&admission,&h).unwrap();
        let path=scope.target("spaces",label).unwrap();
        let se=Session::new_in_branch(h.next().unwrap(),h.next().unwrap(),h.next().unwrap(),1,&h).unwrap();
        let mut a=se.prepare_profile_action("CREATE_SPACE",json!({"target":path}),&admission.profile(),&mut Yes,&h,&h).unwrap();
        let mut store=Store::create_admitted(scope,&path,&h,&DataKey::local(vec![45;32]).unwrap(),&se,&mut a,&h).unwrap();
        let se=store.session(&h).unwrap();
        let fixture=Connection::open(path.join("space.sqlite3")).unwrap();fixture.key(None::<&str>,[45u8;32],false).unwrap();
        fixture.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        let template=serde_json::from_slice(&std::fs::read(root.join("fixtures/observation-template.json")).unwrap()).unwrap();
        (store,se,fixture,h,template)
    }
    fn insert(c:&Connection,id:u64,rev:u64,status:&str,row:&Value) {
        let source=format!("{:032x}",100000+id*1000+rev);
        c.execute("INSERT INTO source VALUES(?1,'PROVIDER_API',?2,0,NULL,'UNAVAILABLE','[]',0,NULL,?3)",params![source,canonical::sha256(b"synthetic-volume-fixture"),"2026-11-13T00:00:00Z"]).unwrap();
        c.execute("INSERT INTO observation VALUES(?1,?2,?3,1,?4,?5,?6,?7,'FACT')",params![format!("{id:032x}"),rev as i64,source,status,if rev==1{None}else{Some((rev-1) as i64)},"2026-11-13T00:00:00Z",serde_json::to_string(row).unwrap()]).unwrap();
    }
    fn publish_fixture(c:&Connection) {
        c.execute_batch("UPDATE space SET version_count=(SELECT count(*) FROM observation),data_revision=data_revision+1,history_revision=history_revision+history_dirty,history_dirty=0;").unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM pragma_foreign_key_check",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    }
    #[test]
    fn boundaries_have_exact_offsets_totals_and_complete_nonduplicating_traversal() {
        for count in [0u64,199,200,201,400,401] {
            let (mut s,se,c,h,row)=setup(&format!("boundary-{count}"));
            c.execute_batch("BEGIN IMMEDIATE").unwrap();for id in 1..=count{insert(&c,id,1,"ACTIVE",&row)}publish_fixture(&c);c.execute_batch("COMMIT").unwrap();
            let mut seen=BTreeSet::new();let mut offset=0;
            loop {
                let page=s.observation_page(&se,offset,&json!({}),false,&h.utc()).unwrap();
                assert_eq!(page["total"],count.to_string());assert_eq!(page["offset"],offset.to_string());
                let rows=page["rows"].as_array().unwrap();assert_eq!(rows.len() as u64,(count-offset).min(200));
                for row in rows{assert!(seen.insert(row["observation_id"].as_str().unwrap().to_owned()));assert_eq!(row["is_effective"],true)}
                assert_eq!(page["end"],offset+200>=count);if page["end"]==true{break}offset+=200;
            }
            assert_eq!(seen.len() as u64,count);
            let final_page=s.observation_page(&se,u64::MAX,&json!({}),false,&h.utc()).unwrap();
            assert_eq!(final_page["offset"],if count==0{0}else{((count-1)/200)*200}.to_string());assert_eq!(final_page["end"],true);
            assert_eq!(s.observation_page(&se,0,&json!({}),true,&h.utc()).unwrap()["total"],count.to_string());
            c.close().unwrap();s.close().unwrap();
        }
    }
    #[test]
    fn global_current_cross_page_retraction_missing_unknown_and_independent_sources() {
        let (mut s,se,c,h,row)=setup("revision-retraction");
        c.execute_batch("BEGIN IMMEDIATE").unwrap();for rev in 1..=201{insert(&c,1,rev,"ACTIVE",&row)}publish_fixture(&c);c.execute_batch("COMMIT").unwrap();
        let first=s.observation_page(&se,0,&json!({}),false,&h.utc()).unwrap();
        assert_eq!(first["rows"][199]["revision"],"200");
        for old in first["rows"].as_array().unwrap(){assert_eq!(old["current_revision"],"201");assert_eq!(old["is_current"],false);assert_eq!(old["is_effective"],false)}
        let current=s.observation_page(&se,0,&json!({}),true,&h.utc()).unwrap();assert_eq!(current["total"],"1");assert_eq!(current["rows"][0]["revision"],"201");
        insert(&c,1,202,"RETRACTED",&row);publish_fixture(&c);
        assert_eq!(s.observation_page(&se,0,&json!({}),true,&h.utc()).unwrap()["total"],"0");
        let last=s.observation_page(&se,200,&json!({}),false,&h.utc()).unwrap();assert_eq!(last["rows"][0]["is_effective"],false);assert_eq!(last["rows"][1]["status"],"RETRACTED");assert_eq!(last["rows"][1]["is_current"],true);
        for (id,state) in [(2,"MISSING"),(3,"UNKNOWN")] {let mut v=row.clone();v["value_state"]=json!(state);v["value"]=json!("");v["canonical_value"]=Value::Null;insert(&c,id,1,"ACTIVE",&v)}
        insert(&c,4,1,"ACTIVE",&row);insert(&c,5,1,"ACTIVE",&row);publish_fixture(&c);
        let current=s.observation_page(&se,0,&json!({}),true,&h.utc()).unwrap();assert_eq!(current["total"],"4");let rows=current["rows"].as_array().unwrap();
        assert_eq!(rows[0]["row"]["value_state"],"MISSING");assert_eq!(rows[1]["row"]["value_state"],"UNKNOWN");assert!(rows[0]["row"]["canonical_value"].is_null());
        assert_ne!(rows[2]["source_id"],rows[3]["source_id"]);assert_eq!(rows[2]["row"]["canonical_value"],rows[3]["row"]["canonical_value"]);
        let source=rows[2]["source_id"].as_str().unwrap();
        let filtered=s.observation_page(&se,400,&json!({"metric":"ACTIVITY.STEPS","date":"2026-11-12","source":source}),true,&h.utc()).unwrap();assert_eq!(filtered["total"],"1");assert_eq!(filtered["offset"],"0");
        assert_eq!(s.observation_page(&se,0,&json!({"date":"2026-11-11"}),true,&h.utc()).unwrap()["total"],"0");
        assert_eq!(s.observation_page(&se,0,&json!({"metric":"SLEEP.PERIOD_DURATION"}),true,&h.utc()).unwrap()["total"],"0");
        c.close().unwrap();s.close().unwrap();
    }
    #[test]
    fn denied_audit_releases_no_dto_and_invalid_filters_are_rejected() {
        let (mut s,se,c,h,row)=setup("query-audit-fault");insert(&c,1,1,"ACTIVE",&row);publish_fixture(&c);
        let good=s.observation_page(&se,0,&json!({}),true,&h.utc()).unwrap();
        c.execute_batch("CREATE TRIGGER d070_no_audit BEFORE INSERT ON access_event BEGIN SELECT RAISE(ABORT,'SYNTHETIC_AUDIT_FAILURE'); END;").unwrap();
        assert_eq!(s.observation_page(&se,0,&json!({}),true,&h.utc()).unwrap_err().code,"AUDIT_UNAVAILABLE");
        c.execute_batch("DROP TRIGGER d070_no_audit;").unwrap();
        assert_eq!(s.observation_page(&se,0,&json!({}),true,&h.utc()).unwrap(),good);
        for invalid in [json!(null),json!({"metric":3}),json!({"unbounded":true}),json!({"source":"x".repeat(129)})] {assert_eq!(s.observation_page(&se,0,&invalid,true,&h.utc()).unwrap_err().code,"INVALID_QUERY")}
        assert_eq!(s.observation_page(&se,0,&json!({}),true,&h.utc()).unwrap(),good);
        c.close().unwrap();s.close().unwrap();
    }
    #[test]
    fn connection_audit_failure_releases_no_status_and_does_not_commit_disconnect() {
        let root=PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
        let wire:Value=serde_json::from_slice(include_bytes!("../../../tests/fixtures/connect/release-v3.json")).unwrap();
        let pk=unhex(wire["public_key"].as_str().unwrap()).unwrap();
        let a=RuntimeAdmission::engineering(&serde_json::to_vec(&wire["envelope"]).unwrap(),&pk,
            &"c".repeat(32),1794528000).unwrap();
        let (mut store,se,fault,h,_)=setup_for("connection-only-audit",&root,&a);
        store.activate_connect(&se,&a,&h).unwrap();
        let (request,conn)=(h.next().unwrap(),h.next().unwrap());
        store.connect_token_intent(&se,&request,&conn,"1","EXCHANGE","OURA",&h).unwrap();
        store.provider_token_finish_scope(&se,&request,"PUBLISHED",Some("EXPLICIT_DAILY"),&h).unwrap();
        let original=store.connect_latest_attempt(&se,&h.utc()).unwrap().unwrap();
        fault.execute_batch("CREATE TRIGGER d070_connection_audit_fault BEFORE INSERT ON access_event BEGIN SELECT RAISE(ABORT,'SYNTHETIC_AUDIT_FAILURE'); END;").unwrap();
        assert_eq!(store.connect_latest_attempt(&se,&h.utc()).unwrap_err().code,"AUDIT_UNAVAILABLE");
        assert_eq!(store.connection_asset_presence(&se,&h.utc()).unwrap_err().code,"AUDIT_UNAVAILABLE");
        assert_eq!(store.disconnect_connection(&se,&request,&conn,"1",&h).unwrap_err().code,"AUDIT_UNAVAILABLE");
        fault.execute_batch("DROP TRIGGER d070_connection_audit_fault;").unwrap();
        assert_eq!(store.connect_latest_attempt(&se,&h.utc()).unwrap().unwrap(),original);
        assert_eq!(store.connection_asset_presence(&se,&h.utc()).unwrap(),json!({"observations_present":false,"originals_present":false}));
        store.disconnect_connection(&se,&request,&conn,"1",&h).unwrap();
        let terminal=store.request_status(&se,&request,&h.utc()).unwrap();
        assert_eq!(terminal["state"],"PUBLISHED");assert_eq!(terminal["connection_state"],"DISCONNECTED");
        fault.close().unwrap();store.close().unwrap();
    }
}
