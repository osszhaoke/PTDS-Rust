use ptds_app::{
    eight_sleep::{bed, inspect},
    garmin_personal::Interval,
};
use serde_json::json;

const DAY: &str = "2026-11-26";

#[test]
fn conflicting_side_on_a_value_or_its_subject_rejects_the_whole_batch() {
    let owner = bed(&json!({"side":"right","timezone":"UTC"})).unwrap();
    let period = Interval {
        start: DAY.into(),
        end: DAY.into(),
    };
    for reading in [
        json!({"value":54,"unit":"bpm","side":"left"}),
        json!({"value":54,"unit":"bpm","subject":{"side":"left"}}),
        json!({"value":54,"unit":"bpm","account":{"bedSide":"left"}}),
    ] {
        let days = json!({"days":[{"day":DAY,"side":"right","sleepDurationSeconds":18000,"averageHeartRateBpm":reading}]});
        let issue = inspect(&days, &json!({}), &owner, &period, DAY).err();
        assert_eq!(
            issue.map(|error| error.code),
            Some("EIGHT_SIDE_CHANGED"),
            "CONFLICTING_LOCAL_VALUE_SCOPE"
        );
    }
    let status = json!({"side":"right","account":{"side":"left","timezone":"UTC"}});
    assert_eq!(bed(&status).unwrap_err().code, "EIGHT_SIDE_REQUIRED");
    let unconfirmed = json!({"subject":{"side":"right"},"timezone":"UTC"});
    assert_eq!(bed(&unconfirmed).unwrap_err().code, "EIGHT_SIDE_REQUIRED");
}

#[test]
fn daily_fields_keep_their_source_granularity_and_only_the_selected_setting() {
    let owner = bed(&json!({"side":"right","subject":{"side":"right"},"timezone":"UTC"})).unwrap();
    let period = Interval {
        start: DAY.into(),
        end: DAY.into(),
    };
    let days = json!({"days":[{
        "day":DAY,"side":"right","averageHeartRateBpm":{"value":54,"unit":"bpm","subject":{"side":"right"}},
        "sleepDurationSeconds":18000,"hrv":{"value":40,"unit":"ms"},
        "respiratoryRate":{"value":17,"unit":"breaths/min"},
        "stages":[{"name":"REM","duration":37}]
    }]});
    let settings =
        json!({"side":"right","currentLevel":0,"leftHeatingLevel":8,"rightHeatingLevel":0});
    let rows = inspect(&days, &settings, &owner, &period, DAY).unwrap();
    assert_eq!(rows.len(), 5);
    assert!(rows.iter().all(|row| row.day == DAY && row.side == "right"));
    assert!(
        rows.iter()
            .any(|row| row.metric == "SLEEP.HEART_RATE" && row.unit == "bpm")
    );
    assert!(
        rows.iter()
            .any(|row| row.metric == "SLEEP.NIGHT_DURATION" && row.unit == "s")
    );
    for (key, unit) in [("hrv", "ms"), ("respiratoryRate", "breaths/min")] {
        let row = rows.iter().find(|row| row.key == key).unwrap();
        assert_eq!(row.metric, "UNCLASSIFIED");
        assert_eq!(row.unit, unit);
        assert_eq!(row.tool, "get_sleep_days");
    }
    let setting = rows
        .iter()
        .find(|row| row.tool == "get_temperature_settings")
        .unwrap();
    assert_eq!(
        (&*setting.key, &*setting.value, &*setting.unit),
        ("currentLevel", "0", "level")
    );
}
#[test]
fn official_tools_preserve_typed_owner_fields_and_exclude_shared_bed() {
    use ptds_app::eight_sleep::{bed,owned_fields::official_documents};
    use ptds_app::garmin_personal::Interval;
    let status=serde_json::json!({"side":"left","timezone":"Etc/UTC","user":{"id":"self"},"leftLevel":0,"rightLevel":8});
    let owner=bed(&status).unwrap();
    let p=Interval{start:"2026-11-01".into(),end:"2026-11-07".into()};
    let days=serde_json::json!({"days":[{"day":"2026-11-04","future":{"list":[false,0,null,[],{}],"unit":"ms"},
        "partnerSummary":"foreign-marker","session":{"userId":"partner","private":"other-marker"}}]});
    let docs=official_documents("bound-account-session",&status,&days,&serde_json::json!({"currentLevel":0}),&owner,&p,&p.end).unwrap();
    let out=serde_json::to_string(&docs).unwrap();
    assert!(!out.contains("foreign-marker")&&!out.contains("other-marker")&&!out.contains("rightLevel"));
    let row=&docs.iter().find(|r|r.kind=="mcp_sleep").unwrap().fields;
    for (i,v) in [serde_json::json!(false),serde_json::json!(0),serde_json::json!(null),serde_json::json!([]),serde_json::json!({})].iter().enumerate(){
        assert!(row.iter().any(|f|f.path==format!("/future/list/{i}")&&&f.value==v));
    }
    assert!(docs.iter().all(|r|r.subject=="bound-account-session"&&r.side=="left"));
}
