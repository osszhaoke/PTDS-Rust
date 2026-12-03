#[test]
fn device_history_requires_signed_dates_and_resumes_same_window() {
    use ptds_app::provider_api::FetchService;

    struct EmptyPages;
    impl Transport for EmptyPages {
        fn page(&mut self, _: PageRequest<'_>, _: &dyn Fn()->bool) -> Result<Vec<u8>> {
            Ok(br#"{"data":[],"next_token":null}"#.to_vec())
        }
    }
    for (label, purpose, available) in [
        ("history-old", "OURA_LOCAL_STEPS_AND_SLEEP_UNTIL_STOPPED", false),
        ("history-choice", "OURA_OWNER_SELECTED_HISTORY_STEPS_SLEEP_UNTIL_STOPPED", true),
    ] {
        let (mut service, base, mut vault, clock, scope, path, raw)=setup(label);
        install_synthetic_policy(&mut service,&base,&clock,&raw,purpose);
        service.standing_control(true,&mut Yes,&clock,&clock).unwrap();
        let state=service.flow.store.standing_state(&service.flow.session,&clock.utc()).unwrap();
        assert_eq!(state["history"]["available"],available);
        let choice=service.standing_history_from("OURA",2026,&mut Yes,&clock,&clock);
        if !available {
            assert_eq!(choice.unwrap_err().code,"HISTORY_SCOPE_INVALID");
            assert_eq!(service.flow.store.standing_plans(&service.flow.session,&clock,&clock).unwrap().len(),3);
            for days in [7,14] {
                let selected=service.standing_range("OURA",&format!("LAST_{days}"),&mut Yes,&clock,&clock).unwrap();
                assert_eq!(selected["history"]["from"],format!("LAST_{days}"));
                let plan=service.flow.store.standing_plans(&service.flow.session,&clock,&clock).unwrap().remove(0);
                service.standing_health_source(&plan,&vault,&clock).unwrap();
                let data=FetchService::default().fetch_standing_health7(plan.clone(),&mut EmptyPages,&||false).unwrap();
                service.flow.store.standing_publish(&service.flow.session,&data,&clock,&clock,&||false).unwrap();
                let older=service.flow.store.standing_window_checked(&service.flow.session,&plan,&clock).unwrap();
                assert_eq!(older,days==14);
                if older {
                    let next=service.flow.store.standing_plans(&service.flow.session,&clock,&clock).unwrap().remove(0);
                    assert_eq!(next.window.end_day,"2026-11-05");
                    service.standing_health_source(&next,&vault,&clock).unwrap();
                }
            }
            assert!(service.standing_range("OURA","LAST_30",&mut Yes,&clock,&clock).is_err());
            continue;
        }
        choice.unwrap();
        let plan=|s:&ConnectService|s.flow.store.standing_plans(&s.flow.session,&clock,&clock).unwrap().remove(0);
        let recent=plan(&service);
        assert_eq!(recent.window.start_day,"2026-11-06");
        let fetch=|s:&mut ConnectService,p| {
            s.standing_health_source(&p,&vault,&clock).unwrap();
            FetchService::default().fetch_standing_health7(p,&mut EmptyPages,&||false).unwrap()
        };
        let full=fetch(&mut service,recent.clone());
        service.flow.store.standing_publish(&service.flow.session,&full,&clock,&clock,&||false).unwrap();
        assert!(service.flow.store.standing_window_checked(&service.flow.session,&recent,&clock).unwrap());
        let older=plan(&service);
        assert_eq!((older.window.start_day.as_str(),older.window.end_day.as_str()),("2026-10-30","2026-11-05"));
        service.standing_control(false,&mut Yes,&clock,&clock).unwrap();
        assert!(service.flow.store.standing_window_checked(&service.flow.session,&older,&clock).is_err());
        service.close().unwrap();
        let mut reopened=ConnectService::open(scope,&path,base,&mut vault,&clock,&clock).unwrap();
        reopened.standing_control(true,&mut Yes,&clock,&clock).unwrap();
        let resumed=plan(&reopened);
        assert_eq!(resumed.window,older.window);
        assert_ne!(resumed.permission_id,older.permission_id);
        assert!(reopened.flow.store.standing_window_checked(&reopened.flow.session,&older,&clock).is_err());
        for _ in 0..55 {
            let p=plan(&reopened);
            reopened.standing_health_source(&p,&vault,&clock).unwrap();
            let window=FetchService::default().fetch_standing_health7(p.clone(),&mut EmptyPages,&||false).unwrap();
            reopened.flow.store.standing_publish(&reopened.flow.session,&window,&clock,&clock,&||false).unwrap();
            if !reopened.flow.store.standing_window_checked(&reopened.flow.session,&p,&clock).unwrap() {break;}
        }
        let state=reopened.flow.store.standing_state(&reopened.flow.session,&clock.utc()).unwrap();
        assert_eq!(state["history"]["covered_from"],"2026-01-01");
        assert_eq!(plan(&reopened).window,recent.window);
        let history=reopened.flow.store.standing_history(&reopened.flow.session,None,&clock.utc()).unwrap();
        assert!(history["requests"].as_array().unwrap().is_empty());
    }
}
