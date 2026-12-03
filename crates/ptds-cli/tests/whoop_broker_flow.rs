#![cfg(feature="live-oura")]
use ptds_app::{
    Error, Result,
    connect_contract::{RuntimeAdmission},
    ports::{Clock, Ids, Review, ReviewKind},
    provider_api::{PageRequest, Transport, Window},
};
use ptds_cli::{
    connect_service::{Authenticator, ConnectService},
    oura::Binding,
    oura_credentials::{Secret, Vault},
};
use ptds_sqlite::HostStorageScope;
use std::{cell::Cell, collections::BTreeMap, path::PathBuf};
struct Host(Cell<u64>);
impl Ids for Host {
    fn next(&self) -> Result<String> {
        let n = self.0.get() + 1;
        self.0.set(n);
        Ok(format!("{n:032x}"))
    }
}
impl Clock for Host {
    fn oura_zone(&self) -> Result<String> { Ok("Asia/Shanghai".into()) }
    fn millis(&self) -> u64 {
        100
    }
    fn utc(&self) -> String {
        "2026-11-13T00:00:00Z".into()
    }
}
#[derive(Default, Clone)]
struct MemoryVault(std::rc::Rc<std::cell::RefCell<BTreeMap<String, Vec<u8>>>>);
impl Vault for MemoryVault {
    fn load(&self, k: &str) -> Result<Secret> {
        Secret::new(
            self.0
                .borrow()
                .get(k)
                .ok_or_else(|| Error::new("CREDENTIAL_MISSING"))?
                .clone(),
        )
    }
    fn save(&mut self, k: &str, v: &Secret) -> Result<()> {
        self.0.borrow_mut().insert(k.into(), v.0.to_vec());
        Ok(())
    }
    fn erase(&mut self, k: &str) -> Result<()> {
        self.0.borrow_mut().remove(k);
        Ok(())
    }
}
fn window() -> Window {
    Window {
        start_day: "2026-11-06".into(),
        end_day: "2026-11-12".into(),
        last_completed_vendor_day: "2026-11-12".into(),
    }
}
#[path="../../../tests/fixtures/connect/whoop-broker-sleep.rs"]
mod commercial_sleep_fixture;

#[derive(Clone, Copy)]
enum Delivery { Initial, Corrected, Conflict, Later, LaterAndNew, Future }

struct RevisedPages {
    base: commercial_sleep_fixture::Pages,
    delivery: Delivery,
}
impl Transport for RevisedPages {
    fn provider(&self) -> &str { self.base.provider() }
    fn uses_whoop_v2(&self) -> bool { true }
    fn whoop_release(&self) -> Option<&RuntimeAdmission> { Some(&self.base.release) }
    fn page(&mut self, request: PageRequest<'_>, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        let raw = self.base.page(request, cancel)?;
        let mut page: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        if self.base.calls == 1 {
            let (updated, light) = match self.delivery {
                Delivery::Initial => return Ok(raw),
                Delivery::Corrected => ("2026-11-12T07:00:00Z",110001),
                Delivery::Conflict => ("2026-11-12T07:00:00Z",111001),
                Delivery::Later | Delivery::LaterAndNew => ("2026-11-13T07:00:00Z",120001),
                Delivery::Future => ("2026-11-14T07:00:00Z",121001),
            };
            page["records"][0]["updated_at"] = updated.into();
            page["records"][0]["score"]["stage_summary"]["total_light_sleep_time_milli"] = light.into();
        }
        if self.base.calls == 2 && matches!(self.delivery, Delivery::LaterAndNew | Delivery::Future) {
            let mut further_nap = page["records"][0].clone();
            further_nap["id"] = "11111111-1111-4111-8111-111111111113".into();
            further_nap["start"] = "2026-11-10T18:00:00+08:00".into();
            further_nap["end"] = "2026-11-10T18:30:00+08:00".into();
            page["records"].as_array_mut().unwrap().push(further_nap);
        }
        Ok(serde_json::to_vec(&page).unwrap())
    }
}

/// The production-format release, SQLCipher and connector are real components.
/// The account, signer, review, transport and sole Store directory are test inputs.
#[test]
#[ignore = "requires a Writer-bound empty synthetic fixture directory"]
fn broker_sleep_profile_saves_and_recovers_one_bound_connection() {
    run_sleep_scenario(Scenario::Baseline);
}

#[test]
#[ignore = "requires an empty synthetic fixture directory"]
fn pause_resume_rejects_in_flight_check() {
    run_sleep_scenario(Scenario::LateCheck);
}

#[test]
#[ignore = "requires an empty synthetic fixture directory"]
fn pause_resume_rejects_in_flight_save() {
    run_sleep_scenario(Scenario::LateSave);
}

#[test]
#[ignore = "requires an empty synthetic fixture directory"]
fn late_save_preserves_newly_confirmed_check() {
    run_sleep_scenario(Scenario::FreshCheckFirst);
}

#[test]
#[ignore = "requires an empty synthetic fixture directory"]
fn last_check_feedback_survives_reopen_without_a_new_save() {
    run_sleep_scenario(Scenario::LastCheckFeedback);
}

#[test]
#[ignore = "requires an empty synthetic fixture directory"]
fn paused_before_check_returns_closes_each_day() {
    run_sleep_scenario(Scenario::PausedCheck);
}

#[test]
#[ignore = "requires an empty synthetic fixture directory"]
fn paused_before_save_returns_closes_each_day() {
    run_sleep_scenario(Scenario::PausedSave);
}

#[derive(Clone, Copy, PartialEq)]
enum Scenario { Baseline, LateCheck, LateSave, FreshCheckFirst, LastCheckFeedback, PausedCheck, PausedSave }

fn verify_terminal_days(service: &mut ConnectService, connection: &str, request: &str, expected: &str, clock: &Host) {
    for day in 6..=12 {
        let day = format!("2026-11-{day:02}");
        let page = service.flow.store.day_receipts(&service.flow.session, "WHOOP",
            "SLEEP.PERIOD_DURATION", connection, &day, 0, &clock.utc()).unwrap();
        let mut matches = page["rows"].as_array().unwrap().iter().filter(|row| row["request"] == request);
        let row = matches.next().expect("missing original daily attempt");
        assert!(matches.next().is_none());
        assert_eq!(row["outcome"], expected, "wrong outcome for {day} of {request}");
        assert!(row["received"].is_null());
        assert_eq!(row["originals"], serde_json::json!([]));
    }
}

fn run_sleep_scenario(scenario: Scenario) {
    use commercial_sleep_fixture::{Pages,admit_at,profile};
    use ptds_app::provider_api::FetchService;
    use ptds_cli::connect_service::NativeIds;
    use std::fs;
    struct LocalReview;
    impl Review for LocalReview {
        fn confirm(&mut self,_:&str,_:&str,_:&str)->Result<ReviewKind>{Ok(ReviewKind::InteractiveUnverified)}
    }
    struct LocalLogin;
    impl Authenticator for LocalLogin {
        fn provider(&self)->&str{"WHOOP"}
        fn exchange(&mut self,_:&RuntimeAdmission,_:&Binding,_:&str,_:&dyn Fn()->bool)->Result<oauth2::basic::BasicTokenResponse>{
            serde_json::from_value(serde_json::json!({"access_token":"fixture-only-A","refresh_token":"fixture-only-R",
                "token_type":"Bearer","scope":"offline read:sleep"})).map_err(|_|Error::new("FIXTURE"))
        }
        fn acknowledge(&mut self,_:&str,_:&dyn Fn()->bool)->Result<()>{Ok(())}
    }
    let clock=Host(Cell::new(0));
    let now=ptds_app::connect_contract::unix(&clock).unwrap();
    let mut policy=profile();
    // The runtime factory also validates freshness when constructing the HTTP client.
    let wall=ptds_app::connect_contract::unix(&ptds_cli::connect_service::NativeClock::default()).unwrap();
    policy["issued_unix"]=(now-60).min(wall-60).to_string().into();
    policy["expires_unix"]=(wall.max(now)+3600).to_string().into();
    let release=admit_at(policy,now).unwrap();
    let root=PathBuf::from(std::env::var_os("PTDS_WHOOP_STORE_FIXTURE").unwrap()).canonicalize().unwrap();
    assert!(root.starts_with(std::env::current_dir().unwrap().join("delivery")));
    assert_eq!(root.read_dir().unwrap().count(),0);
    for folder in ["spaces","fixtures","backups","exports"] {fs::create_dir(root.join(folder)).unwrap();}
    let scope=HostStorageScope::connect_production(&root).unwrap();
    let target=scope.target("spaces","local-assets").unwrap();
    let mut vault=MemoryVault::default();
    let mut service=ConnectService::create(scope.clone(),&target,release.clone(),&mut vault,&mut LocalReview,&NativeIds,&clock).unwrap();
    service.select_connection("WHOOP").unwrap();
    service.authorize(&mut LocalLogin,&mut vault,&NativeIds,&clock,&||false).unwrap();
    assert!(service.whoop_sleep_info(None,&clock).unwrap()["receipts"].as_array().unwrap().is_empty());
    let round=|s:&mut ConnectService, save:bool, delivery:Delivery, credentials:&MemoryVault|{
        let (pending,scoped_http)=s.begin_dual_whoop(save,window(),credentials,&mut LocalReview,&NativeIds,&clock).unwrap();
        assert_eq!(scoped_http.whoop_release().unwrap().file_digest(),release.file_digest());
        let mut pages=RevisedPages {base:Pages{release:release.clone(),calls:0},delivery};
        let fetched=FetchService::default().fetch(pending.plan().clone(),&mut pages,&||false);
        assert_eq!(pages.base.calls,2);
        (pending,fetched)
    };
    let (check,rows)=round(&mut service,false,Delivery::Initial,&vault);
    if scenario == Scenario::Baseline {
        // A foreign context or unknown connection cannot displace this user's pending check.
        let profile = serde_json::from_value(service.flow.store.asset_profile(&service.flow.session, &clock.utc()).unwrap()["profile"].clone()).unwrap();
        let mut foreign = check.plan().clone();
        foreign.context.space = "9".repeat(32);
        assert!(service.flow.store.prepare_provider_check(&service.flow.session, &foreign, &profile, &mut LocalReview, &NativeIds, &clock).is_err());
        let mut unknown = check.plan().clone();
        unknown.connection_id = "8".repeat(32);
        assert!(service.flow.store.prepare_provider_check(&service.flow.session, &unknown, &profile, &mut LocalReview, &NativeIds, &clock).is_err());
    }
    service.finish_dual_whoop(check,rows,&NativeIds,&clock,&||false).unwrap();
    let (save,rows)=round(&mut service,true,Delivery::Initial,&vault);
    let original=save.plan().request_id.clone();
    service.finish_dual_whoop(save,rows,&NativeIds,&clock,&||false).unwrap();
    service.record_sleep_attempt("COMMITTED",&clock).unwrap();
    let first=service.whoop_sleep_info(Some(&original),&clock).unwrap();
    assert_eq!(first["current_save"]["request"],original.as_str());
    assert_eq!(first["receipts"][0]["state"],"COMMITTED");
    assert_eq!(first["receipts"][0]["source"],"WHOOP API");
    assert_eq!(first["receipts"][0]["count"],2);
    let trends=|s: &mut ConnectService| s.flow.store.seven_day_trend(&s.flow.session,Some("2026-11-12"),&clock.utc()).unwrap();
    let original_trend=trends(&mut service);
    if scenario == Scenario::LastCheckFeedback {
        for (outcome, expected) in [
            ("PROVIDER_ACCESS_DENIED", "PROVIDER_ACCESS_DENIED"),
            ("PROVIDER_SCOPE_DENIED", "PROVIDER_SCOPE_DENIED"),
            ("PROVIDER_RATE_LIMITED", "PROVIDER_RATE_LIMITED"),
            ("UNRECOGNISED_TEST_OUTCOME", "PROVIDER_SYNC_FAILED"),
        ] {
            let (check, _) = service.begin_dual_whoop(false, window(), &vault, &mut LocalReview, &NativeIds, &clock).unwrap();
            let error = service.finish_dual_whoop(check, Err(Error::new(outcome)), &NativeIds, &clock, &|| false).unwrap_err();
            assert_eq!(error.code, outcome);
            service.record_sleep_attempt(error.code, &clock).unwrap();
            service.close().unwrap();
            service = ConnectService::open(scope.clone(), &target, release.clone(), &mut vault, &NativeIds, &clock).unwrap();
            let info = service.whoop_sleep_info(Some(&original), &clock).unwrap();
            assert_eq!(info["last_attempt"]["code"], expected);
            assert_eq!(info["receipts"], first["receipts"]);
            assert_eq!(info["current_save"]["request"], original.as_str());
            assert_eq!(trends(&mut service), original_trend);
            println!("SYNTHETIC_CHECK {}", serde_json::json!({
                "input":outcome, "code":info["last_attempt"]["code"], "at":info["last_attempt"]["at"],
                "original":original, "receipts":info["receipts"].as_array().unwrap().len()
            }));
        }
        service.close().unwrap();
        return;
    }
    if scenario != Scenario::Baseline {
        let (mut held, mut rows) = round(&mut service, false, Delivery::Corrected, &vault);
        let is_save = !matches!(scenario, Scenario::LateCheck | Scenario::PausedCheck);
        if is_save {
            service.finish_dual_whoop(held, rows, &NativeIds, &clock, &||false).unwrap();
            (held, rows) = round(&mut service, true, Delivery::Corrected, &vault);
        }
        let stale = held.plan().request_id.clone();
        let old_plan = held.plan().clone();
        // Exercise the Store directly as well as the normal service completion.
        let direct_check = if scenario == Scenario::LateCheck {
            let profile = serde_json::from_value(service.flow.store.asset_profile(&service.flow.session, &clock.utc()).unwrap()["profile"].clone()).unwrap();
            let mut plan = old_plan.clone();
            let action = service.flow.store.prepare_provider_check(&service.flow.session, &plan, &profile, &mut LocalReview, &NativeIds, &clock).unwrap();
            plan.request_id = action.request().into();
            let mut pages = RevisedPages {base:Pages{release:release.clone(),calls:0},delivery:Delivery::Corrected};
            let checked = FetchService::default().fetch(plan, &mut pages, &||false).unwrap().into_conformity().unwrap();
            Some((action, checked))
        } else { None };

        verify_terminal_days(&mut service, &old_plan.connection_id, &stale, "STARTED", &clock);
        service.set_sleep_pause(true, &mut LocalReview, &NativeIds, &clock).unwrap();
        if matches!(scenario, Scenario::PausedCheck | Scenario::PausedSave) {
            let error = service.finish_dual_whoop(held, rows, &NativeIds, &clock, &|| false).unwrap_err();
            assert_eq!(error.code, "WHOOP_SLEEP_PAUSED");
            verify_terminal_days(&mut service, &old_plan.connection_id, &stale, "PAUSED", &clock);
            if is_save {
                assert_eq!(service.flow.store.request_status(&service.flow.session, &stale, &clock.utc()).unwrap()["state"], "CANCELLED");
            }
            service.close().unwrap();
            let mut reopened = ConnectService::open(scope, &target, release, &mut vault, &NativeIds, &clock).unwrap();
            verify_terminal_days(&mut reopened, &old_plan.connection_id, &stale, "PAUSED", &clock);
            assert!(reopened.flow.store.whoop_sleep_paused(&reopened.flow.session, &old_plan.connection_id).unwrap());
            assert_eq!(trends(&mut reopened), original_trend);
            assert_eq!(reopened.whoop_sleep_info(Some(&original), &clock).unwrap()["current_save"]["request"], original);
            reopened.close().unwrap();
            return;
        }
        service.set_sleep_pause(false, &mut LocalReview, &NativeIds, &clock).unwrap();

        if let Some((mut action, checked)) = direct_check {
            assert_eq!(service.flow.store.provider_check(&service.flow.session, &mut action, &checked, &clock).unwrap_err().code, "CANCELLED");
        }
        if scenario == Scenario::LateSave {
            assert_eq!(service.flow.store.provider_admit(&service.flow.session, &old_plan, &clock).unwrap_err().code, "CANCELLED");
            assert_eq!(service.flow.store.finish_unchanged_whoop(&service.flow.session, rows.as_ref().unwrap(), &clock).unwrap_err().code, "CANCELLED");
        }
        if scenario == Scenario::FreshCheckFirst {
            let (fresh, current) = round(&mut service, false, Delivery::Corrected, &vault);
            service.finish_dual_whoop(fresh, current, &NativeIds, &clock, &||false).unwrap();
        }
        let prior = service.finish_dual_whoop(held, rows, &NativeIds, &clock, &||false);
        assert_eq!(prior.unwrap_err().code, "CANCELLED");
        verify_terminal_days(&mut service, &old_plan.connection_id, &stale, "CANCELLED", &clock);
        assert_eq!(trends(&mut service), original_trend);
        assert_eq!(service.whoop_sleep_info(None, &clock).unwrap()["current_save"]["request"], original.as_str());
        let stale_status = service.flow.store.request_status(&service.flow.session, &stale, &clock.utc()).unwrap();
        if is_save { assert_eq!(stale_status["state"], "CANCELLED"); }
        else { assert_eq!(stale_status["state"], "ABSENT_CONFIRMED"); }
        if scenario != Scenario::FreshCheckFirst {
            assert!(service.begin_dual_whoop(true, window(), &vault, &mut LocalReview, &NativeIds, &clock).is_err());
            let (fresh, current) = round(&mut service, false, Delivery::Corrected, &vault);
            service.finish_dual_whoop(fresh, current, &NativeIds, &clock, &||false).unwrap();
        }
        let (fresh, current) = round(&mut service, true, Delivery::Corrected, &vault);
        let fresh_id = fresh.plan().request_id.clone();
        assert_ne!(fresh_id, stale);
        service.finish_dual_whoop(fresh, current, &NativeIds, &clock, &||false).unwrap();
        let updated = trends(&mut service);
        let updated_points = updated["points"].as_array().unwrap();
        assert_eq!(updated_points.len(), 2);
        for previous in original_trend["points"].as_array().unwrap() {
            let point = updated_points.iter().find(|p| p["id"] == previous["id"]).unwrap();
            if previous["episode"] == "nap" { assert_eq!(point, previous); }
            else { assert_eq!(point["revision"], "2"); assert_ne!(point["value"], previous["value"]); }
        }
        service.close().unwrap();
        let mut reopened = ConnectService::open(scope, &target, release, &mut vault, &NativeIds, &clock).unwrap();
        verify_terminal_days(&mut reopened, &old_plan.connection_id, &stale, "CANCELLED", &clock);
        assert_eq!(trends(&mut reopened), updated);
        assert_eq!(reopened.whoop_sleep_info(None, &clock).unwrap()["current_save"]["request"], fresh_id.as_str());
        assert_eq!(reopened.flow.store.request_status(&reopened.flow.session, &stale, &clock.utc()).unwrap()["state"], stale_status["state"]);
        assert_eq!(reopened.whoop_sleep_info(Some(&original), &clock).unwrap()["receipts"][0]["request"], original.as_str());
        reopened.close().unwrap();
        println!("stale={} state={} first={} fresh={} fresh_reopened=true unchanged_after_stale=true", stale, stale_status["state"], original, fresh_id);
        return;
    }
    let (check,rows)=round(&mut service,false,Delivery::Initial,&vault);
    let same=service.finish_dual_whoop(check,rows,&NativeIds,&clock,&||false).unwrap();
    assert_eq!(same["providers"]["WHOOP"]["state"],"UNCHANGED");
    assert_eq!(trends(&mut service),original_trend);
    assert_eq!(service.begin_dual_whoop(true,window(),&vault,&mut LocalReview,&NativeIds,&clock).err().unwrap().code,"CHECK_REQUIRED");

    let (check,rows)=round(&mut service,false,Delivery::Corrected,&vault);
    service.finish_dual_whoop(check,rows,&NativeIds,&clock,&||false).unwrap();
    let (save,rows)=round(&mut service,true,Delivery::Corrected,&vault);
    let correction=save.plan().request_id.clone();
    service.finish_dual_whoop(save,rows,&NativeIds,&clock,&||false).unwrap();
    assert_ne!(original,correction);
    let corrected=trends(&mut service);
    let points=corrected["points"].as_array().unwrap();
    assert_eq!(points.len(),2);
    for old in original_trend["points"].as_array().unwrap() {
        let current=points.iter().find(|x|x["id"]==old["id"]).unwrap();
        if old["episode"]=="nap" {
            assert_eq!(current,old);
        } else {
            assert_eq!(current["revision"],"2");
            assert_ne!(current["value"],old["value"]);
        }
    }
    for (variant,code) in [(Delivery::Initial,"WHOOP_SLEEP_REVISION_STALE"),(Delivery::Conflict,"WHOOP_SLEEP_REVISION_CONFLICT")] {
        let (check,rows)=round(&mut service,false,variant,&vault);
        service.finish_dual_whoop(check,rows,&NativeIds,&clock,&||false).unwrap();
        let (save,rows)=round(&mut service,true,variant,&vault);
        let denied=save.plan().request_id.clone();
        assert_eq!(service.finish_dual_whoop(save,rows,&NativeIds,&clock,&||false).unwrap_err().code,code);
        assert_eq!(service.flow.store.request_status(&service.flow.session,&denied,&clock.utc()).unwrap()["state"],"FAILED");
        assert_eq!(trends(&mut service),corrected);
    }
    let (check,rows)=round(&mut service,false,Delivery::Later,&vault);
    service.finish_dual_whoop(check,rows,&NativeIds,&clock,&||false).unwrap();
    let (save,rows)=round(&mut service,true,Delivery::Corrected,&vault);
    let unchanged=save.plan().request_id.clone();
    service.finish_dual_whoop(save,rows,&NativeIds,&clock,&||false).unwrap();
    let no_op=service.flow.store.request_status(&service.flow.session,&unchanged,&clock.utc()).unwrap();
    assert_eq!(no_op["state"],"CANCELLED");
    assert_eq!(no_op["outcome"],"UNCHANGED");
    assert_eq!(trends(&mut service),corrected);

    let (check,rows)=round(&mut service,false,Delivery::Later,&vault);
    service.finish_dual_whoop(check,rows,&NativeIds,&clock,&||false).unwrap();
    let (late,rows)=round(&mut service,true,Delivery::Later,&vault);
    let late_id=late.plan().request_id.clone();
    service.set_sleep_pause(true,&mut LocalReview,&NativeIds,&clock).unwrap();
    assert_eq!(service.finish_dual_whoop(late,rows,&NativeIds,&clock,&||false).unwrap_err().code,"WHOOP_SLEEP_PAUSED");
    let rejected=service.flow.store.request_status(&service.flow.session,&late_id,&clock.utc()).unwrap();
    assert_ne!(rejected["state"],"COMMITTED");
    assert_eq!(trends(&mut service),corrected);
    service.record_sleep_attempt("PROVIDER_RATE_LIMITED",&clock).unwrap();
    service.close().unwrap();
    let mut reopened=ConnectService::open(scope,&target,release.clone(),&mut vault,&NativeIds,&clock).unwrap();
    let info=reopened.whoop_sleep_info(Some(&original),&clock).unwrap();
    assert_eq!(info["receipts"],first["receipts"]);assert_eq!(info["paused"],true);
    assert_eq!(info["last_attempt"]["code"],"PROVIDER_RATE_LIMITED");
    assert_eq!(reopened.begin_dual_whoop(false,window(),&vault,&mut LocalReview,&NativeIds,&clock).err().unwrap().code,"WHOOP_SLEEP_PAUSED");
    reopened.set_sleep_pause(false,&mut LocalReview,&NativeIds,&clock).unwrap();
    assert!(reopened.begin_dual_whoop(true,window(),&vault,&mut LocalReview,&NativeIds,&clock).is_err());
    assert_eq!(trends(&mut reopened),corrected);
    assert_eq!(reopened.flow.store.request_status(&reopened.flow.session,&unchanged,&clock.utc()).unwrap()["outcome"],"UNCHANGED");
    let (check,rows)=round(&mut reopened,false,Delivery::LaterAndNew,&vault);
    reopened.finish_dual_whoop(check,rows,&NativeIds,&clock,&||false).unwrap();
    let (save,rows)=round(&mut reopened,true,Delivery::LaterAndNew,&vault);
    reopened.finish_dual_whoop(save,rows,&NativeIds,&clock,&||false).unwrap();
    let advanced=trends(&mut reopened);
    assert_eq!(advanced["points"].as_array().unwrap().len(),3);
    for old in points {
        let expanded=advanced["points"].as_array().unwrap().iter().find(|v|v["id"]==old["id"]).unwrap();
        assert_eq!(expanded["revision"],if old["episode"]=="main" {"3"} else {"1"});
    }

    let second_root=root.join("user-b");
    fs::create_dir(&second_root).unwrap();
    for folder in ["spaces","fixtures","backups","exports"] {fs::create_dir(second_root.join(folder)).unwrap();}
    let second_scope=HostStorageScope::connect_production(&second_root).unwrap();
    let second_target=second_scope.target("spaces","local-assets").unwrap();
    let mut second_vault=MemoryVault::default();
    let mut second=ConnectService::create(second_scope.clone(),&second_target,release.clone(),&mut second_vault,&mut LocalReview,&NativeIds,&clock).unwrap();
    second.select_connection("WHOOP").unwrap();
    second.authorize(&mut LocalLogin,&mut second_vault,&NativeIds,&clock,&||false).unwrap();
    assert_ne!(reopened.flow.session.context().unwrap().principal,second.flow.session.context().unwrap().principal);
    assert!(second.whoop_sleep_info(Some(&original),&clock).unwrap()["receipts"].as_array().unwrap().is_empty());
    let (check,rows)=round(&mut second,false,Delivery::Initial,&second_vault);
    second.finish_dual_whoop(check,rows,&NativeIds,&clock,&||false).unwrap();
    let (save,rows)=round(&mut second,true,Delivery::Initial,&second_vault);
    let second_id=save.plan().request_id.clone();
    second.finish_dual_whoop(save,rows,&NativeIds,&clock,&||false).unwrap();
    assert!(reopened.whoop_sleep_info(Some(&second_id),&clock).unwrap()["receipts"].as_array().unwrap().is_empty());
    let (check,rows)=round(&mut reopened,false,Delivery::Future,&vault);
    reopened.finish_dual_whoop(check,rows,&NativeIds,&clock,&||false).unwrap();
    let (in_flight,rows)=round(&mut reopened,true,Delivery::Future,&vault);
    let disconnected_request=in_flight.plan().request_id.clone();
    reopened.disconnect_with(|_|Ok(()),&mut vault,&mut LocalReview,&NativeIds,&clock,&||false).unwrap();
    assert_eq!(reopened.finish_dual_whoop(in_flight,rows,&NativeIds,&clock,&||false).unwrap_err().code,"REAUTH_REQUIRED");
    let no_save=reopened.flow.store.request_status(&reopened.flow.session,&disconnected_request,&clock.utc()).unwrap();
    assert_ne!(no_save["state"],"COMMITTED");
    assert_eq!(trends(&mut reopened),advanced);
    assert_eq!(reopened.whoop_sleep_info(Some(&original),&clock).unwrap()["receipts"],first["receipts"]);
    reopened.authorize(&mut LocalLogin,&mut vault,&NativeIds,&clock,&||false).unwrap();
    let new_login=reopened.whoop_sleep_info(None,&clock).unwrap();
    assert_eq!(new_login["connected"],true);
    assert!(new_login.get("current_save").unwrap().is_null());
    assert!(new_login["last_attempt"].is_null());
    assert!(new_login["receipts"].as_array().unwrap().iter().any(|r|r["request"]==original.as_str()));
    reopened.close().unwrap();
    second.close().unwrap();
    let mut second=ConnectService::open(second_scope,&second_target,release,&mut second_vault,&NativeIds,&clock).unwrap();
    let other=second.whoop_sleep_info(Some(&second_id),&clock).unwrap();
    assert_eq!(other["connected"],true);
    assert_eq!(other["receipts"][0]["count"],2);
    assert_eq!(other["receipts"][0]["request"],second_id.as_str());
    second.close().unwrap();
    println!("SYNTHETIC_PRODUCTION_PROFILE receipt={original} source=WHOOP_API state=COMMITTED two_episodes=true offline_reopen=true late_denied=true correction={correction} newer_same_id=true older_and_conflict_denied=true no_change_without_new_commit=true mixed_correction_and_new=true two_spaces=true disconnect_late_denied=true new_connection_has_no_old_save=true");
}

#[test]
#[ignore = "requires a fresh, isolated SQLCipher space"]
fn standing_cycles_and_sleep_first_receipt_later_commit_and_stop_survive_reopen() {
    use commercial_sleep_fixture::{admit_at,standing_policy,StandingPages,Pages};
    use ptds_app::provider_api::FetchService;
    use ptds_cli::connect_service::NativeIds;
    use std::fs;
    struct Confirm;
    impl Review for Confirm {
        fn confirm(&mut self,_:&str,_:&str,_:&str)->Result<ReviewKind>{Ok(ReviewKind::InteractiveUnverified)}
    }
    struct Login;
    impl Authenticator for Login {
        fn refresh(&mut self,a:&RuntimeAdmission,b:&Binding,id:&str,_:&Secret,cancel:&dyn Fn()->bool)->Result<oauth2::basic::BasicTokenResponse>{self.exchange(a,b,id,cancel)}
        fn provider(&self)->&str{"WHOOP"}
        fn exchange(&mut self,_:&RuntimeAdmission,_:&Binding,_:&str,_:&dyn Fn()->bool)->Result<oauth2::basic::BasicTokenResponse>{
            serde_json::from_value(serde_json::json!({"access_token":"fixture-only-A","refresh_token":"fixture-only-R",
                "token_type":"Bearer","scope":"offline read:cycles read:sleep"})).map_err(|_|Error::new("FIXTURE"))
        }
        fn acknowledge(&mut self,_:&str,_:&dyn Fn()->bool)->Result<()>{Ok(())}
    }
    let clock=Host(Cell::new(0));
    let now=ptds_app::connect_contract::unix(&clock).unwrap();
    let wall=ptds_app::connect_contract::unix(&ptds_cli::connect_service::NativeClock::default()).unwrap();
    let mut v=standing_policy();
    v["issued_unix"]=(wall.min(now)-60).to_string().into();
    v["expires_unix"]=(wall.max(now)+3600).to_string().into();
    let release=admit_at(v,now).unwrap();
    let root=PathBuf::from(std::env::var_os("PTDS_WHOOP_STORE_FIXTURE").unwrap()).canonicalize().unwrap();
    assert!(root.starts_with(std::env::current_dir().unwrap().join("delivery")));assert_eq!(root.read_dir().unwrap().count(),0);
    for d in ["spaces","fixtures","backups","exports"] {fs::create_dir(root.join(d)).unwrap();}
    let scope=HostStorageScope::connect_production(&root).unwrap();
    let target=scope.target("spaces","local-assets").unwrap();let mut vault=MemoryVault::default();
    let mut s=ConnectService::create(scope.clone(),&target,release.clone(),&mut vault,&mut Confirm,&NativeIds,&clock).unwrap();
    s.select_connection("WHOOP").unwrap();
    s.authorize(&mut Login,&mut vault,&NativeIds,&clock,&||false).unwrap();
    assert!(s.standing_whoop_fetch(&vault,&NativeIds,&clock).is_err());
    assert_eq!(s.standing_control(true,&mut Confirm,&NativeIds,&clock).unwrap()["enabled"],true);
    let ongoing=vault.clone();
    let fetch=|s:&mut ConnectService,updated:bool|{
        let (plan,source)=s.standing_whoop_fetch(&ongoing,&NativeIds,&clock).unwrap();
        assert_eq!(source.whoop_release().unwrap().file_digest(),release.file_digest());
        let mut source=StandingPages{sleep:Pages{release:release.clone(),calls:0},updated,user:11};
        FetchService::default().fetch(plan,&mut source,&||false).unwrap()
    };
    let a=fetch(&mut s,false);
    let save=|s:&mut ConnectService,w:&ptds_app::provider_api::CompleteWindow| s.flow.store.standing_publish(&s.flow.session,w,&NativeIds,&clock,&||false);
    assert_eq!(save(&mut s,&a).unwrap()["state"],"COMMITTED");
    let aid=&a.plan().request_id;
    let first=s.whoop_sleep_info(Some(aid),&clock).unwrap()["receipts"][0].clone();
    assert_eq!(first["request"],aid.as_str());assert_eq!(first["source"],"WHOOP API");assert_eq!(first["count"],4);
    let counts=s.flow.store.seven_day_trend(&s.flow.session,Some("2026-11-11"),&clock.utc()).unwrap();
    assert_eq!(counts["points"].as_array().unwrap().len(),4);
    s.close().unwrap();
    let mut s=ConnectService::open(scope.clone(),&target,release.clone(),&mut vault,&NativeIds,&clock).unwrap();
    let before_rotation=fetch(&mut s,false);
    s.select_connection("WHOOP").unwrap();
    s.refresh(&mut Login,&mut vault,&NativeIds,&clock,&||false).unwrap();
    assert!(save(&mut s,&before_rotation).is_err());
    let b=fetch(&mut s,true);
    assert_eq!(b.plan().connection_generation,"2");
    assert_ne!(a.plan().request_id,b.plan().request_id);
    assert_eq!(save(&mut s,&b).unwrap()["state"],"COMMITTED");
    let original=s.whoop_sleep_info(Some(aid),&clock).unwrap();
    assert_eq!(original["receipts"][0],first);
    let latest=s.whoop_sleep_info(None,&clock).unwrap();
    assert_eq!(latest["receipts"][0]["request"],b.plan().request_id);
    let trend=s.flow.store.seven_day_trend(&s.flow.session,Some("2026-11-11"),&clock.utc()).unwrap();
    let rows=trend["points"].as_array().unwrap();
    assert_eq!(rows.len(),4);assert!(rows.iter().any(|r|r["kind"]=="WHOOP_API" && r["value"]=="20" && r["revision"]=="2"));
    let stale=fetch(&mut s,false);
    assert_eq!(save(&mut s,&stale).unwrap_err().code,"WHOOP_CYCLE_REVISION_STALE");
    assert_eq!(s.whoop_sleep_info(None,&clock).unwrap()["receipts"][0],latest["receipts"][0]);
    let repeated=fetch(&mut s,true);assert_eq!(save(&mut s,&repeated).unwrap()["state"],"UNCHANGED");
    assert_eq!(s.flow.store.seven_day_trend(&s.flow.session,Some("2026-11-11"),&clock.utc()).unwrap(),trend);
    let late=fetch(&mut s,true);
    s.standing_control(false,&mut Confirm,&NativeIds,&clock).unwrap();
    assert!(s.standing_whoop_fetch(&vault,&NativeIds,&clock).is_err());
    assert_eq!(save(&mut s,&late).unwrap_err().code,"STANDING_STOPPED");
    s.standing_control(true,&mut Confirm,&NativeIds,&clock).unwrap();
    assert_eq!(save(&mut s,&late).unwrap_err().code,"STANDING_STOPPED");
    s.standing_control(false,&mut Confirm,&NativeIds,&clock).unwrap();
    s.close().unwrap();
    let mut s=ConnectService::open(scope,&target,release.clone(),&mut vault,&NativeIds,&clock).unwrap();
    assert_eq!(s.flow.store.standing_state(&s.flow.session,&clock.utc()).unwrap()["enabled"],false);
    assert_eq!(s.whoop_sleep_info(Some(aid),&clock).unwrap()["receipts"][0],first);s.close().unwrap();
    // Same fictional upstream IDs on a second installation-space, with a separate vault.
    let other=root.join("separate-user");
    fs::create_dir(&other).unwrap();
    for d in ["spaces","fixtures","backups","exports"] {fs::create_dir(other.join(d)).unwrap();}
    let other_scope=HostStorageScope::connect_production(&other).unwrap();
    let other_target=other_scope.target("spaces","local-assets").unwrap();
    let mut other_vault=MemoryVault::default();
    let mut other_service=ConnectService::create(other_scope.clone(),&other_target,release.clone(),&mut other_vault,&mut Confirm,&NativeIds,&clock).unwrap();
    other_service.select_connection("WHOOP").unwrap();
    other_service.authorize(&mut Login,&mut other_vault,&NativeIds,&clock,&||false).unwrap();
    other_service.standing_control(true,&mut Confirm,&NativeIds,&clock).unwrap();
    let (other_plan,_)=other_service.standing_whoop_fetch(&other_vault,&NativeIds,&clock).unwrap();
    assert_ne!(other_plan.context.space,a.plan().context.space);
    assert_ne!(other_plan.connection_id,a.plan().connection_id);
    let mut other_pages=StandingPages{sleep:Pages{release:release.clone(),calls:0},updated:false,user:11};
    let other_batch=FetchService::default().fetch(other_plan,&mut other_pages,&||false).unwrap();
    let second_user_id=&other_batch.plan().request_id;
    assert_ne!(second_user_id,aid);
    assert_eq!(save(&mut other_service,&other_batch).unwrap()["state"],"COMMITTED");
    let inaccessible=|service:&mut ConnectService,id:&str|match service.whoop_sleep_info(Some(id),&clock){
        Ok(v)=>v["receipts"].as_array().is_some_and(|rows|rows.is_empty()),Err(_)=>true
    };
    assert!(inaccessible(&mut other_service,aid));
    other_service.close().unwrap();
    let mut other_service=ConnectService::open(other_scope,&other_target,release.clone(),&mut other_vault,&NativeIds,&clock).unwrap();
    assert_eq!(other_service.whoop_sleep_info(Some(second_user_id),&clock).unwrap()["receipts"][0]["count"],4);
    assert!(inaccessible(&mut other_service,aid));
    other_service.close().unwrap();
    let original_scope=HostStorageScope::connect_production(&root).unwrap();
    let mut original_service=ConnectService::open(original_scope,&target,release.clone(),&mut vault,&NativeIds,&clock).unwrap();
    assert!(inaccessible(&mut original_service,second_user_id));original_service.close().unwrap();
    fs::write(root.join("standing-receipts.json"),serde_json::to_vec_pretty(&serde_json::json!({"classification":"FABRICATED_COMPONENTS_SQLCIPHER","a":first,"b":latest["receipts"][0],"reopen_a":true,"late_before_and_after_resume":"STANDING_STOPPED","second_synthetic_space":second_user_id,"foreign_receipt_blocked_both_ways":true})).unwrap()).unwrap();
}
