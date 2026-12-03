//! Test-only, ephemeral trust and fabricated measurements. No network or platform credentials.
use aws_lc_rs::{rand::SystemRandom,signature::{Ed25519KeyPair, KeyPair}};
use ptds_app::{canonical,connect_contract::*,provider_api::{PageRequest,Transport},Result};
use serde_json::{Value,json};

pub fn profile() -> Value {
    let basis = canonical::sha256(b"test record for a fictional operator");
    json!({"format":WHOOP_SLEEP_RELEASE,"environment":"PRODUCTION","build_id":"CONNECT-0.2.0-PRODUCTION",
      "issued_unix":"100","expires_unix":"200","new_access_enabled":true,"auth_origin":"https://auth.example.com","vendor_origin":WHOOP_API_ORIGIN,
      "app_policy":{"app":{"app_id":"ptds.connect.whoop.sleep","version":"2","providers":[{"id":"WHOOP","status":"AVAILABLE","client_id":"fixture-whoop-app",
        "collections":["sleep"],"scopes":["offline","read:sleep"],"subject_strategy":"NEW_CONNECTION_ON_NEW_LOGIN"}]},
      "policy":{"policy_id":"ptds.whoop.foreground.sleep","version":"7","rights_basis":basis,"foreground_only":true,"retention_deadline":null,
        "export":false,"encrypted_backup":false,"isolated_restore":false,"connection_scope":{"service_origin":"https://auth.example.com","basis_sha256":basis}}}})
}
pub fn admit_at(v:Value,at:u64) -> Result<RuntimeAdmission>{
    let k=Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let k=Ed25519KeyPair::from_pkcs8(k.as_ref()).unwrap();
    let signature=hex(k.sign(&canonical::bytes(&v)?).as_ref());
    let raw=serde_json::to_vec(&json!({"release":v,"signature":signature})).unwrap();
    RuntimeAdmission::production(&raw,k.public_key().as_ref(),&"e".repeat(32),at)
}

pub struct Pages{pub release:RuntimeAdmission,pub calls:usize}
impl Transport for Pages{
    fn provider(&self)->&str{"WHOOP"}
    fn uses_whoop_v2(&self)->bool{true}
    fn whoop_release(&self)->Option<&RuntimeAdmission>{Some(&self.release)}
    fn page(&mut self,r:PageRequest<'_>,_:&dyn Fn()->bool)->Result<Vec<u8>>{
        self.calls+=1;
        let second=self.calls==2;
        assert_eq!(r.next_token,if second{Some("next")}else{None});
        assert!(self.calls<=2);
        let id=if second{"11111111-1111-4111-8111-111111111112"}else{"11111111-1111-4111-8111-111111111111"};
        let (start,end)=if second{("2026-11-10T15:30:00+08:00","2026-11-10T15:55:00+08:00")}else{("2026-11-09T23:00:00+08:00","2026-11-10T07:00:00+08:00")};
        Ok(serde_json::to_vec(&json!({"next_token":if second{""}else{"next"},"records":[{"id":id,"user_id":11,"cycle_id":12,
            "timezone_offset":"+08:00","start":start,"end":end,"updated_at":"2026-11-11T05:00:00Z","score_state":"SCORED","nap":second,
            "unrelated":"PRIVATE_FIXTURE_SENTINEL","score":{"respiratory_rate":"PRIVATE_FIXTURE_SENTINEL","stage_summary":{
            "total_in_bed_time_milli":900000,"total_light_sleep_time_milli":100001,"total_slow_wave_sleep_time_milli":500,"total_rem_sleep_time_milli":500}}}]})).unwrap())
    }
}

pub fn standing_policy() -> serde_json::Value {
    use ptds_app::connect_contract::{WHOOP_STANDING_APP,WHOOP_STANDING_POLICY,WHOOP_STANDING_RELEASE};
    let mut v=profile();
    v["format"]=json!(WHOOP_STANDING_RELEASE);
    let app=&mut v["app_policy"]["app"];
    app["app_id"]=json!(WHOOP_STANDING_APP);
    app["providers"][0]["collections"]=json!(["cycle","sleep"]);
    app["providers"][0]["scopes"]=json!(["offline","read:cycles","read:sleep"]);
    let policy=&mut v["app_policy"]["policy"];
    policy["policy_id"]=json!(WHOOP_STANDING_POLICY);
    policy["version"]=json!("8");
    policy["foreground_only"]=json!(false);
    v
}

pub struct StandingPages { pub sleep:Pages, pub updated:bool, pub user:i64 }
impl ptds_app::provider_api::Transport for StandingPages {
    fn provider(&self)->&str{"WHOOP"}
    fn uses_whoop_v2(&self)->bool{true}
    fn whoop_release(&self)->Option<&ptds_app::connect_contract::RuntimeAdmission>{Some(&self.sleep.release)}
    fn page(&mut self,r:ptds_app::provider_api::PageRequest<'_>,cancel:&dyn Fn()->bool)->ptds_app::Result<Vec<u8>>{
        if r.collection==ptds_app::provider_api::Collection::Sleep {return self.sleep.page(r,cancel);}
        let continuation=r.next_token.is_some();
        let value=if continuation{ if self.updated {Some(20)}else{Some(0)} }else{None};
        let end=if continuation{None}else{Some("2026-11-09T00:40:00Z")};
        let id=if continuation{9}else{8};
        if continuation {assert_eq!(r.next_token, Some("opaque-cursor-sentinel"));}
        Ok(serde_json::to_vec(&json!({"records":[{"user_id":self.user,"id":id,
          "start":"2026-11-08T15:59:00Z","end":end,"updated_at":if continuation && self.updated {"2026-11-10T10:00:00Z"} else {"2026-11-09T10:00:00Z"},"timezone_offset":"+08:00",
          "step_count":value,"score":{"strain":"PRIVATE_FIXTURE_SENTINEL"}}],
          "next_token":if continuation{None}else{Some("opaque-cursor-sentinel")}})).unwrap())
    }
}
