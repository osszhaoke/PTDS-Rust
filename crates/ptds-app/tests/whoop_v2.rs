use ptds_app::whoop::{Measurement, Resource, SleepScore, fetch};
use serde_json::{Value, json};
use std::{cell::Cell, collections::VecDeque};

const ACCOUNT: i64 = 91;
const FIRST: &str = "10000000-0000-4000-8000-000000000001";
const NAP: &str = "10000000-0000-4000-8000-000000000002";

fn period() -> Value {
    json!({"user_id":ACCOUNT,"start":"2026-03-07T23:50:00-08:00",
        "end":"2026-03-08T07:15:00-07:00","updated_at":"2026-03-08T15:00:00Z",
        "timezone_offset":"-07:00"})
}
fn sleep(id: &str, nap: bool, scored: bool) -> Value {
    let mut v=period();
    v["id"]=id.into(); v["cycle_id"]=123.into(); v["nap"]=nap.into();
    if nap {
        v["start"]="2026-03-08T12:30:00-07:00".into(); v["end"]="2026-03-08T12:55:00-07:00".into();
        v["updated_at"]="2026-03-08T20:00:00Z".into();
    }
    v["score_state"]=if scored {"SCORED"} else {"PENDING_SCORE"}.into();
    if scored {
        v["score"]=json!({"stage_summary":{"total_light_sleep_time_milli":800_004,
            "total_slow_wave_sleep_time_milli":320_001,"total_rem_sleep_time_milli":80_005,
            "total_in_bed_time_milli":1_400_000,"total_awake_time_milli":199_990}});
    }
    v
}
fn pages(resource: Resource, data: Vec<Value>) -> ptds_app::Result<Vec<ptds_app::whoop::Event>> {
    let mut responses=VecDeque::from(data); let mut requests=0;
    let result=fetch(resource,ACCOUNT,&[resource.scope()],|r, cursor|{
        assert_eq!(r,resource);
        assert_eq!(cursor,if requests==0 {None} else {Some("page2")});
        requests+=1; Ok(serde_json::to_vec(&responses.pop_front().unwrap()).unwrap())
    },||false);
    assert!(responses.is_empty());result
}
#[test]
fn sleep_waits_for_score_then_preserves_primary_and_nap_across_pages() {
    assert_eq!(Resource::Sleep.path(),"/developer/v2/activity/sleep");
    assert!(pages(Resource::Sleep,vec![json!({"records":[],"next_token":""})]).unwrap().is_empty());
    let pending=sleep(FIRST,false,false);
    let waiting=pages(Resource::Sleep,vec![json!({"records":[pending]})]).unwrap();
    assert!(matches!(waiting[0].measurement, Measurement::Sleep{score:SleepScore::Pending,..}));
    let mut scored=sleep(FIRST,false,true);scored["updated_at"]="2026-03-08T15:01:00Z".into();
    let result=pages(Resource::Sleep,vec![json!({"records":[pending],"next_token":"page2"}),
        json!({"records":[scored.clone(),scored,sleep(NAP,true,true)]})]).unwrap();
    assert_eq!(result.len(),2);
    for (i,event) in result.iter().enumerate() {
        assert_eq!(event.offset_minutes,-420);
        assert_eq!(event.measurement, Measurement::Sleep{id:[FIRST,NAP][i].into(),cycle_id:123,nap:i==1,
            score:SleepScore::Scored{asleep_ms:1_200_010,in_bed_ms:1_400_000}});
    }
}
#[test]
fn physiological_cycle_retains_interval_and_distinguishes_missing_from_zero() {
    assert_eq!(Resource::Cycle.path(),"/developer/v2/cycle");
    let mut cycle=period();cycle["id"]=123.into();cycle["step_count"]=Value::Null;cycle["end"]=Value::Null;
    let open=pages(Resource::Cycle,vec![json!({"records":[cycle]})]).unwrap();
    assert!(open[0].end.is_none());
    assert_eq!(open[0].measurement,Measurement::Cycle{id:123,steps:None});
    for count in [0_u64,65] {
        cycle["step_count"]=count.into();cycle["end"]="2026-03-08T07:15:00-07:00".into();
        let records=pages(Resource::Cycle,vec![json!({"records":[cycle]})]).unwrap();
        assert_eq!(records[0].measurement,Measurement::Cycle{id:123,steps:Some(count)});
        assert_eq!((records[0].end.unwrap()-records[0].start).whole_minutes(),385);
    }
}
#[test]
fn denied_scope_wrong_account_cancel_and_cursor_loop_release_no_batch() {
    let denied=fetch(Resource::Cycle,ACCOUNT,&["read:sleep"],|_,_|panic!("unexpected GET"),||false);
    assert_eq!(denied.unwrap_err().code,"PROVIDER_SCOPE_DENIED");
    let cancelled=Cell::new(false);
    let late=fetch(Resource::Sleep,ACCOUNT,&["read:sleep"],|_,_|{cancelled.set(true);Ok(vec![])},||cancelled.get());
    assert_eq!(late.unwrap_err().code,"CANCELLED");
    let mut foreign=sleep(NAP,true,true);foreign["user_id"]=(ACCOUNT+1).into();
    let bad=pages(Resource::Sleep,vec![json!({"records":[sleep(FIRST,false,true)],"next_token":"page2"}),json!({"records":[foreign]})]);
    assert_eq!(bad.unwrap_err().code,"WHOOP_ACCOUNT_MISMATCH");
    let looping=json!({"records":[],"next_token":"page2"});
    assert_eq!(pages(Resource::Sleep,vec![looping.clone(),looping]).unwrap_err().code,"CURSOR_LOOP");
}

#[test]
fn empty_terminal_cursor_and_missing_scores_share_the_store_contract() {
    let window=ptds_app::provider_api::Window{start_day:"2026-03-08".into(),end_day:"2026-03-08".into(),last_completed_vendor_day:"2026-03-08".into()};
    let mut unscorable=sleep(FIRST,false,false);
    unscorable["score_state"]="UNSCORABLE".into();
    let batch=json!({"records":[unscorable,sleep(NAP,true,true)],"next_token":""});
    let (records,next)=ptds_app::whoop::store_sleep_page(&serde_json::to_vec(&batch).unwrap(),Some(ACCOUNT),&window).unwrap();
    assert_eq!(next,None);
    assert_eq!(records.len(),1);
    assert_eq!(records[0].sleep_type.as_deref(),Some("nap"));
    assert_eq!(records[0].value.as_deref(),Some("1200.01"));
    assert_eq!(records[0].json_pointer,"/records/1");
    let mut wrong=sleep(NAP,true,true);
    wrong["score"]["stage_summary"]["total_in_bed_time_milli"]=1_500_001.into();
    let invalid=json!({"records":[wrong]});
    assert_eq!(pages(Resource::Sleep,vec![invalid.clone()]).unwrap_err().code,"PROVIDER_DURATION_CONFLICT");
    assert_eq!(ptds_app::whoop::store_sleep_page(&serde_json::to_vec(&invalid).unwrap(),Some(ACCOUNT),&window).unwrap_err().code,"PROVIDER_DURATION_CONFLICT");
}
