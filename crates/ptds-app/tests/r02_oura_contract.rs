use ptds_app::{Error, Result, commands::Context, oura::parse_page, provider_api::*};
use serde_json::json;
use std::{cell::Cell, collections::VecDeque};
fn window() -> Window {
    Window {
        start_day: "2026-11-05".into(),
        end_day: "2026-11-11".into(),
        last_completed_vendor_day: "2026-11-11".into(),
    }
}
fn plan() -> FetchPlan {
    FetchPlan {
        context: Context {
            space: "1".repeat(32),
            principal: "2".repeat(32),
            session: "3".repeat(32),
            generation: "4".repeat(32),
            branch: "5".repeat(32),
            epoch: "1".into(),
        },
        connection_id: "6".repeat(32),
        connection_generation: "1".into(),
        request_id: "7".repeat(32),
        permission_id: "8".repeat(32),
        permission_revision: "1".into(),
        window: window(),
        nature: "SYNTHETIC".into(),
        admission_digest: None,
    }
}
fn activity(id: &str, value: serde_json::Value) -> serde_json::Value {
    json!({"id":id,"day":"2026-11-10","steps":value,"timestamp":"2026-11-10T00:00:00+08:00"})
}
fn sleep(id: &str) -> serde_json::Value {
    json!({"id":id,"day":"2026-11-10","total_sleep_duration":900,"bedtime_start":"2026-11-10T13:00:00+08:00","bedtime_end":"2026-11-10T13:20:00+08:00","type":"rest"})
}
fn page(data: Vec<serde_json::Value>, cursor: Option<&str>) -> Vec<u8> {
    serde_json::to_vec(&json!({"data":data,"next_token":cursor})).unwrap()
}
struct Fake {
    pages: VecDeque<Result<Vec<u8>>>,
    calls: usize,
}
impl Transport for Fake {
    fn page(&mut self, r: PageRequest<'_>, _: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        assert_eq!(r.fields, r.collection.fields());
        assert_eq!(r.max_bytes, MAX_PAGE_BYTES);
        self.calls += 1;
        self.pages.pop_front().unwrap()
    }
}
fn fake(p: Vec<Result<Vec<u8>>>) -> Fake {
    Fake {
        pages: p.into(),
        calls: 0,
    }
}
#[test]
fn complete_non_cli_service_returns_uncommitted_structured_state() {
    let raw = page(
        vec![activity("a", json!(1025)), activity("b", json!(1025))],
        None,
    );
    let mut t = fake(vec![
        Ok(raw.clone()),
        Ok(page(vec![sleep("s1"), sleep("s2")], None)),
    ]);
    let mut s = FetchService::default();
    let done = s.fetch(plan(), &mut t, &|| false).unwrap();
    assert_eq!(done.count(), 4);
    assert_eq!(done.pages()[0].raw, raw);
    done.revalidate().unwrap();
    assert_eq!(done.pages()[0].records[0].json_pointer, "/data/0");
    assert_eq!(
        s.status(),
        &FetchStatus::CompleteUncommitted {
            records: "4".into()
        }
    );
}
#[test]
fn null_is_missing_not_zero() {
    let (p, _) = parse_page(
        Collection::DailyActivity,
        &page(vec![activity("a", json!(null))], None),
        &window(),
    )
    .unwrap();
    assert_eq!(p[0].value, None);
}
#[test]
fn unsupported_exact_values_rejected() {
    for v in [
        json!(-1),
        json!(1.2),
        json!("1"),
        json!("<5"),
        json!(false),
        json!({}),
    ] {
        assert!(
            parse_page(
                Collection::DailyActivity,
                &page(vec![activity("a", v)], None),
                &window()
            )
            .is_err()
        );
    }
}
#[test]
fn unknown_and_duplicate_fields_rejected() {
    let mut v = activity("a", json!(1));
    v["heart_rate"] = json!(66);
    assert!(parse_page(Collection::DailyActivity, &page(vec![v], None), &window()).is_err());
    let raw=br#"{"data":[{"id":"a","day":"2026-11-10","steps":1,"steps":2,"timestamp":"2026-11-10T00:00:00Z"}],"next_token":null}"#;
    assert!(parse_page(Collection::DailyActivity, raw, &window()).is_err());
}
#[test]
fn missing_field_and_truncated_body_rejected() {
    let mut v = activity("a", json!(1));
    v.as_object_mut().unwrap().remove("steps");
    assert!(parse_page(Collection::DailyActivity, &page(vec![v], None), &window()).is_err());
    assert!(parse_page(Collection::DailyActivity, b"{", &window()).is_err());
}
#[test]
fn second_page_failure_never_yields_complete() {
    let mut t = fake(vec![
        Ok(page(vec![activity("a", json!(1))], Some("next"))),
        Err(Error::new("TRANSPORT_FAILED")),
    ]);
    let mut s = FetchService::default();
    assert!(s.fetch(plan(), &mut t, &|| false).is_err());
    assert!(matches!(s.status(), FetchStatus::Failed { .. }));
}
#[test]
fn empty_page_with_cursor_is_followed() {
    let mut t = fake(vec![
        Ok(page(vec![], Some("n"))),
        Ok(page(vec![], None)),
        Ok(page(vec![], None)),
    ]);
    assert_eq!(
        FetchService::default()
            .fetch(plan(), &mut t, &|| false)
            .unwrap()
            .count(),
        0
    );
    assert_eq!(t.calls, 3);
}
#[test]
fn cursor_loop_rejected() {
    let mut t = fake(vec![
        Ok(page(vec![], Some("n"))),
        Ok(page(vec![], Some("n"))),
    ]);
    assert_eq!(
        FetchService::default()
            .fetch(plan(), &mut t, &|| false)
            .err()
            .unwrap()
            .code,
        "CURSOR_LOOP"
    );
}
#[test]
fn page_cap_rejected() {
    let mut t = fake(
        (0..MAX_PAGES)
            .map(|i| Ok(page(vec![], Some(&format!("n{i}")))))
            .collect(),
    );
    assert_eq!(
        FetchService::default()
            .fetch(plan(), &mut t, &|| false)
            .err()
            .unwrap()
            .code,
        "PAGE_LIMIT"
    );
    assert_eq!(t.calls, MAX_PAGES);
}
#[test]
fn duplicate_vendor_id_in_window_rejected() {
    let mut t = fake(vec![Ok(page(
        vec![activity("a", json!(1)), activity("a", json!(2))],
        None,
    ))]);
    assert_eq!(
        FetchService::default()
            .fetch(plan(), &mut t, &|| false)
            .err()
            .unwrap()
            .code,
        "DUPLICATE_VENDOR_ID"
    );
}
#[test]
fn equal_values_distinct_ids_and_changed_version() {
    let (a, _) = parse_page(
        Collection::DailyActivity,
        &page(vec![activity("a", json!(1)), activity("b", json!(1))], None),
        &window(),
    )
    .unwrap();
    let (b, _) = parse_page(
        Collection::DailyActivity,
        &page(vec![activity("a", json!(2))], None),
        &window(),
    )
    .unwrap();
    assert_ne!(a[0].vendor_id, a[1].vendor_id);
    assert_ne!(a[0].content_version, b[0].content_version);
}
#[test]
fn cancel_before_and_after_transport() {
    let mut t = fake(vec![]);
    assert_eq!(
        FetchService::default()
            .fetch(plan(), &mut t, &|| true)
            .err()
            .unwrap()
            .code,
        "CANCELLED"
    );
    assert_eq!(t.calls, 0);
    let n = Cell::new(0);
    let mut t = fake(vec![Ok(page(vec![], None))]);
    assert_eq!(
        FetchService::default()
            .fetch(plan(), &mut t, &|| {
                let x = n.get();
                n.set(x + 1);
                x > 0
            })
            .err()
            .unwrap()
            .code,
        "CANCELLED"
    );
    assert_eq!(t.calls, 1);
}
#[test]
fn location_and_declarations_cross_checked() {
    let mut t = fake(vec![
        Ok(page(vec![activity("a", json!(1))], None)),
        Ok(page(vec![], None)),
    ]);
    let done = FetchService::default()
        .fetch(plan(), &mut t, &|| false)
        .unwrap();
    let mut pages = done.pages().to_vec();
    pages[0].records[0].value = Some("2".into());
    assert!(validate_pages(done.plan(), &pages).is_err());
    pages = done.pages().to_vec();
    pages.remove(1);
    assert!(validate_pages(done.plan(), &pages).is_err());
}
#[test]
fn real_nature_and_bad_window_rejected_before_transport() {
    let mut t = fake(vec![]);
    let mut p = plan();
    p.nature = "OBSERVED".into();
    assert!(FetchService::default().fetch(p, &mut t, &|| false).is_err());
    let mut p = plan();
    p.window.end_day = "2026-11-12".into();
    assert!(FetchService::default().fetch(p, &mut t, &|| false).is_err());
    assert_eq!(t.calls, 0);
}
#[test]
fn date_and_duration_declarations_checked() {
    let mut v = activity("a", json!(1));
    v["day"] = json!("2026-11-12");
    assert!(parse_page(Collection::DailyActivity, &page(vec![v], None), &window()).is_err());
    let mut v = sleep("s");
    v["total_sleep_duration"] = json!(1300);
    assert!(parse_page(Collection::Sleep, &page(vec![v], None), &window()).is_err());
}
#[test]
fn bytes_are_not_normalized() {
    let raw = b"{ \"data\": [], \"next_token\": null }\n".to_vec();
    let mut t = fake(vec![Ok(raw.clone()), Ok(raw.clone())]);
    let done = FetchService::default()
        .fetch(plan(), &mut t, &|| false)
        .unwrap();
    assert_eq!(done.pages()[0].raw, raw);
}

#[test]
fn byte_and_record_limits_reject_before_complete_window() {
    let mut raw = page(vec![], None);
    raw.resize(MAX_PAGE_BYTES + 1, b' ');
    assert_eq!(
        parse_page(Collection::DailyActivity, &raw, &window())
            .unwrap_err()
            .code,
        "PAGE_BYTE_LIMIT"
    );
    let raw = page(
        (0..=MAX_RECORDS)
            .map(|i| activity(&format!("a{i}"), json!(1)))
            .collect(),
        None,
    );
    assert_eq!(
        parse_page(Collection::DailyActivity, &raw, &window())
            .unwrap_err()
            .code,
        "RECORD_LIMIT"
    );
    let pages = (0..11)
        .map(|i| {
            let mut raw = page(vec![], Some(&format!("c{i}")));
            raw.resize(MAX_PAGE_BYTES, b' ');
            Ok(raw)
        })
        .collect();
    let mut transport = fake(pages);
    assert_eq!(
        FetchService::default()
            .fetch(plan(), &mut transport, &|| false)
            .err()
            .unwrap()
            .code,
        "WINDOW_BYTE_LIMIT"
    );
    assert_eq!(transport.calls, 11);
}

mod health7 {
    use super::*;
    use ptds_app::oura::parse_health7_page;
    fn activity(day:&str)->serde_json::Value{json!({"id":"body-sentinel","day":day,"steps":0,"timestamp":format!("{day}T23:15:00-08:00")})}
    fn sleep(day:&str)->serde_json::Value{json!({"id":"sleep-sentinel","day":day,"total_sleep_duration":12345,"bedtime_start":format!("{day}T00:00:00+09:00"),"bedtime_end":format!("{day}T06:00:00+09:00"),"type":"long_sleep"})}
    fn raw(record:serde_json::Value)->Vec<u8>{serde_json::to_vec(&json!({"data":[record],"next_token":null})).unwrap()}
    #[test]
    fn health7_calendar_and_exact_projection_support_domain(){
        for (end,start) in [("2027-01-03","2026-12-28"),("2024-03-02","2024-02-25"),("2026-11-03","2026-10-28"),("2026-03-10","2026-03-04")] {
            let w=ptds_app::connect_contract::foreground_window(end,None).unwrap();assert_eq!(w.start_day,start);w.validate().unwrap();
            for day in [start,end]{let(r,_)=parse_health7_page(Collection::DailyActivity,&raw(activity(day)),&w).unwrap();assert_eq!(r[0].value.as_deref(),Some("0"));assert_eq!(r[0].vendor_day,day);assert!(r[0].provider_timestamp.as_ref().unwrap().ends_with("-08:00"));}
            let before=date(start).unwrap().previous_day().unwrap().to_string();let after=date(end).unwrap().next_day().unwrap().to_string();
            for day in [before,after]{assert_eq!(parse_health7_page(Collection::DailyActivity,&raw(activity(&day)),&w).unwrap_err().code,"OUTSIDE_WINDOW");}
        }
        let w=window();let day=&w.end_day;
        let bytes=raw(sleep(day));let(r,_)=parse_health7_page(Collection::Sleep,&bytes,&w).unwrap();assert_eq!(r[0].value.as_deref(),Some("12345"));assert_ne!(r[0].value.as_deref(),Some("21600"));
        for (value,expected) in [(serde_json::Value::Null,"HEALTH7_NULL_SLEEP_TYPE"),(json!("rest"),"HEALTH7_REST_NOT_ACCEPTED"),(json!("deleted"),"HEALTH7_VENDOR_DELETION"),(json!("future_kind"),"HEALTH7_UNKNOWN_SLEEP_TYPE")] {let mut r=sleep(day);r["type"]=value;assert_eq!(parse_health7_page(Collection::Sleep,&raw(r),&w).unwrap_err().code,expected);}
        let mut r=sleep(day);r["total_sleep_duration"]=serde_json::Value::Null;let nullable=raw(r);assert!(parse_page(Collection::Sleep,&nullable,&w).is_ok());assert_eq!(parse_health7_page(Collection::Sleep,&nullable,&w).unwrap_err().code,"HEALTH7_NULL_VALUE");
        for field in ["restlessness","score","readiness"] {let mut r=activity(day);r[field]=json!(1);assert_eq!(parse_health7_page(Collection::DailyActivity,&raw(r),&w).unwrap_err().code,"PROVIDER_SCHEMA");}
        for text in [format!(r#"{{"data":[{{"id":"x","day":"{day}","timestamp":"{day}T00:00:00Z","steps":0,"steps":1}}],"next_token":null}}"#),format!(r#"{{"data":[],"next_token":null,"next_token":null}}"#)]{assert_eq!(parse_health7_page(Collection::DailyActivity,text.as_bytes(),&w).unwrap_err().code,"PROVIDER_SCHEMA");}
        for value in [json!(-1),json!(1.5),json!("0")]{let mut r=activity(day);r["steps"]=value;assert_eq!(parse_health7_page(Collection::DailyActivity,&raw(r),&w).unwrap_err().code,"PROVIDER_VALUE_NOT_EXACT");}
        let mut r=sleep(day);r["total_sleep_duration"]=json!(21601);assert_eq!(parse_health7_page(Collection::Sleep,&raw(r),&w).unwrap_err().code,"PROVIDER_DURATION_CONFLICT");
        let mut r=sleep(day);r["bedtime_start"]=json!(format!("{day}T00:00:00"));assert_eq!(Health7Diagnostic::from_error(parse_health7_page(Collection::Sleep,&raw(r),&w).unwrap_err().code),Health7Diagnostic::DateUnsupported);
    }
    struct P{pages:usize,rows:usize,pad:usize,calls:usize,loop_cursor:bool,duplicate:bool}
    impl Transport for P{fn page(&mut self,r:PageRequest<'_>,_:&dyn Fn()->bool)->Result<Vec<u8>>{
        self.calls+=1;assert_eq!(r.fields,r.collection.fields());let index=r.next_token.map(|x|if x=="loop"{0}else{x.parse::<usize>().unwrap()}).unwrap_or(0);
        let data=(0..self.rows).map(|i|{let mut record=if r.collection==Collection::DailyActivity{activity(&r.plan.window.end_day)}else{sleep(&r.plan.window.end_day)};record["id"]=json!(if self.duplicate{"duplicate".into()}else{format!("{}-{index}-{i}",r.collection.label())});record}).collect::<Vec<_>>();
        let next=if index+1<self.pages{Some(if self.loop_cursor{"loop".into()}else{(index+1).to_string()})}else{None};
        let mut bytes=serde_json::to_vec(&json!({"data":data,"next_token":next})).unwrap();if self.pad>bytes.len(){bytes.resize(self.pad,b' ');}Ok(bytes)
    }}
    #[test]
    fn health7_terminal_pages_and_all_four_hard_limits(){
        for (pages,rows,pad,expected) in [(32,0,0,None),(33,0,0,Some("PAGE_LIMIT")),(1,1000,0,None),(1,1001,0,Some("RECORD_LIMIT")),(1,0,MAX_PAGE_BYTES,None),(1,0,MAX_PAGE_BYTES+1,Some("PAGE_BYTE_LIMIT")),(5,0,MAX_PAGE_BYTES,None),(6,0,MAX_PAGE_BYTES,Some("WINDOW_BYTE_LIMIT"))] {
            let mut p=P{pages,rows,pad,calls:0,loop_cursor:false,duplicate:false};let r=FetchService::default().fetch_health7(plan(),&mut p,&||false);
            if let Some(code)=expected{assert_eq!(r.err().unwrap().code,code)}else{let w=r.unwrap();assert_eq!(w.pages().len(),pages*2);assert_eq!(w.count(),rows*pages*2);}
        }
        for (loop_cursor,duplicate,expected) in [(true,false,"CURSOR_LOOP"),(false,true,"DUPLICATE_VENDOR_ID")] {let mut p=P{pages:3,rows:if duplicate{2}else{0},pad:0,calls:0,loop_cursor,duplicate};assert_eq!(FetchService::default().fetch_health7(plan(),&mut p,&||false).err().unwrap().code,expected);}
        for raw in [br#"{"data":[],"next_token":""}"#.to_vec(),serde_json::to_vec(&json!({"data":[],"next_token":"x".repeat(4097)})).unwrap()] {assert_eq!(parse_health7_page(Collection::DailyActivity,&raw,&window()).unwrap_err().code,"PROVIDER_CURSOR");}
    }
}
