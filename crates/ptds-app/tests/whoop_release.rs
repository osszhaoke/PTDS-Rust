//! Verify the signed WHOOP profile with local test fixtures.
#[path="../../../tests/fixtures/connect/whoop-broker-sleep.rs"]
mod fixture;
use fixture::{Pages,admit_at,profile};
use ptds_app::connect_contract::DUAL_STANDING_RELEASE;
use ptds_app::provider_api::{FetchPlan,FetchService,Window};
use serde_json::json;
#[test]
fn signed_sleep_profile_is_limited_to_its_broker_and_purpose(){
    let a=admit_at(profile(),101).unwrap();
    a.profile().validate().unwrap();
    assert!(a.provider("OURA",101).is_err());
    assert!(a.provider("WHOOP",200).is_err());
    assert!(!a.profile().portable_export&&!a.profile().encrypted_backup&&!a.profile().isolated_restore);
    for (ptr,new) in [
        ("/format",json!(DUAL_STANDING_RELEASE)),("/vendor_origin",json!("https://api.ouraring.com")),
        ("/app_policy/policy/export",json!(true)),("/app_policy/policy/foreground_only",json!(false)),
        ("/auth_origin",json!("https://other.example.com")),("/app_policy/app/providers/0/client_id",json!("")),
        ("/app_policy/app/providers/0/scopes",json!(["offline","read:sleep","read:cycles"])),
        ("/app_policy/app/providers/0/subject_strategy",json!("VERIFIED_SYNTHETIC_SUBJECT"))]{
        let mut v=profile();*v.pointer_mut(ptr).unwrap()=new;assert!(admit_at(v,101).is_err(),"{ptr}");
    }
}
#[test]
fn two_pages_keep_main_and_nap_without_persisting_unrelated_fields(){
    let release=admit_at(profile(),101).unwrap(); let ident="1".repeat(32);
    let mut plan=FetchPlan{context:serde_json::from_value(json!({"space":ident,"principal":ident,"branch":ident,"session":ident,"generation":ident,"epoch":"1"})).unwrap(),
      request_id:"2".repeat(32),permission_id:"3".repeat(32),permission_revision:"1".into(),connection_id:"4".repeat(32),connection_generation:"1".into(),
      nature:"REAL".into(),admission_digest:Some(release.profile().digest().unwrap()),
      window:Window{start_day:"2026-11-04".into(),end_day:"2026-11-10".into(),last_completed_vendor_day:"2026-11-10".into()}};
    let mut pages=Pages{release,calls:0};
    let batch=FetchService::default().fetch(plan.clone(),&mut pages,&||false).unwrap();
    assert_eq!((pages.calls,batch.count()),(2,2));
    for (index,p) in batch.pages().iter().enumerate(){
        assert!(!std::str::from_utf8(&p.raw).unwrap().contains("PRIVATE_FIXTURE_SENTINEL"));
        let r=&p.records[0];assert_eq!(r.vendor_day,"2026-11-10");assert_eq!(r.value.as_deref(),Some("101.001"));
        assert_eq!(r.sleep_type.as_deref(),Some(if index==0{"main"}else{"nap"}));
    }
    plan.admission_digest=Some("b".repeat(64));
    assert!(FetchService::default().fetch(plan,&mut pages,&||false).is_err());assert_eq!(pages.calls,2);
}

use fixture::{standing_policy,StandingPages};
#[test]
fn standing_profile_binds_both_collections_exact_scopes_and_broker() {
    let a=admit_at(standing_policy(),101).unwrap();
    a.profile().validate().unwrap();
    assert!(a.profile().whoop_standing());
    assert!(a.provider("WHOOP",101).is_ok());
    for (path, value) in [
        ("/format",profile()["format"].clone()),
        ("/app_policy/app/providers/0/scopes",json!(["offline","read:sleep"])),
        ("/app_policy/app/providers/0/scopes",json!(["offline","read:cycles","read:sleep","read:profile"])),
        ("/auth_origin",json!("https://other.example.org")),
        ("/vendor_origin",json!("https://other.example.org")),
        ("/app_policy/policy/export",json!(true))
    ]{
        let mut v=standing_policy();*v.pointer_mut(path).unwrap()=value;
        assert!(admit_at(v,101).is_err(),"{path}");
    }
}

#[test]
fn open_cycle_zero_missing_and_sleep_pages_have_distinct_origins_and_local_only_fields(){
    let release=admit_at(standing_policy(),101).unwrap();
    let id="a".repeat(32);
    let plan=FetchPlan{context:serde_json::from_value(json!({"space":id,"principal":id,"branch":id,"session":id,"generation":id,"epoch":"1"})).unwrap(),
      request_id:"2".repeat(32),permission_id:"3".repeat(32),permission_revision:"1".into(),connection_id:"4".repeat(32),connection_generation:"1".into(),
      nature:"REAL".into(),admission_digest:Some(release.profile().digest().unwrap()),
      window:Window{start_day:"2026-11-04".into(),end_day:"2026-11-10".into(),last_completed_vendor_day:"2026-11-10".into()}};
    let mut source=StandingPages{sleep:Pages{release,calls:0},updated:false,user:11};
    let mut fetch=||FetchService::default();
    let batch=fetch().fetch(plan.clone(),&mut source,&||false).unwrap();
    batch.revalidate().unwrap();
    assert_eq!(batch.pages().len(),4);
    let rows:Vec<_>=batch.pages().iter().flat_map(|p|p.records.iter()).collect();
    assert_eq!(rows[0].value,None);assert!(rows[0].cycle_interval.as_ref().unwrap().end.is_some());
    assert_eq!(rows[1].value.as_deref(),Some("0"));assert!(rows[1].cycle_interval.as_ref().unwrap().end.is_none());
    assert_eq!(rows[2].sleep_type.as_deref(),Some("main"));assert_eq!(rows[3].sleep_type.as_deref(),Some("nap"));
    for p in batch.pages(){
        let stored=String::from_utf8_lossy(&p.raw);
        for sentinel in ["PRIVATE_FIXTURE_SENTINEL","opaque-cursor-sentinel","user_id","respiratory_rate"] {assert!(!stored.contains(sentinel));}
        assert_ne!(p.next_cursor.as_deref(),Some("opaque-cursor-sentinel"));
    }
    source.updated=true;source.sleep.calls=0;
    let second=fetch().fetch(plan.clone(),&mut source,&||false).unwrap();
    assert_ne!(second.pages()[1].records[0].content_version,rows[1].content_version);
    source.user=12;source.sleep.calls=0;
    assert!(fetch().fetch(plan,&mut source,&||false).is_err());
}
