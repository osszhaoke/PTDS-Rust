#[test]
fn two_nonempty_spaces_compare_stage_and_roll_back_by_original() {
    use ptds_sqlite::garmin_personal::{Grant,CONTROL};
    use std::path::Path;
    fn copy_closed(from:&Path,to:&Path){
        // Only these disposable, closed encrypted fixtures may be staged. A live WAL
        // cannot be represented by a copy of the main file alone.
        assert!(!from.join("space.sqlite3-wal").exists());
        std::fs::create_dir(to).unwrap();
        for name in ["space.sqlite3","host.lock"] {
            std::fs::copy(from.join(name),to.join(name)).unwrap();
        }
        assert_eq!(std::fs::read(from.join("space.sqlite3")).unwrap(),std::fs::read(to.join("space.sqlite3")).unwrap());
    }
    let (scope,primary,ids)=setup("primary-nonempty");
    let donor=scope.target("spaces","second-nonempty").unwrap();
    let staged=scope.target("spaces","proposed-result").unwrap();
    let baseline=scope.target("spaces","rollback-image").unwrap();
    let rollback=scope.target("spaces","reopened-rollback").unwrap();
    let parked=scope.target("spaces","closed-original").unwrap();
    let key=DataKey::local(vec![149;32]).unwrap();
    let mut store=create(scope.clone(),&primary,&ids,&key).unwrap();
    let session=store.local_host_ui_session(&ids).unwrap();
    store.activate_connect(&session,&admission(),&C).unwrap();
    let first=commit(&mut store,&session,0xa106,"MANUAL_SAVE",None,None,form("Baseline","2026-11-27",None,"8"));
    let connection=ids.next().unwrap();
    let region=ids.next().unwrap();
    let g=Grant::make("CONNECT",None,&connection,&region,7).unwrap();
    let mut a=session.prepare_action(CONTROL,json!(g),&mut R,&ids,&C).unwrap();
    let prior=store.garmin_personal_control(&session,&mut a,&C).unwrap();
    let stopped=Grant::make("STOP",Some(&prior),&connection,&region,7).unwrap();
    let mut a=session.prepare_action(CONTROL,json!(stopped),&mut R,&ids,&C).unwrap();
    let stop=store.garmin_personal_control(&session,&mut a,&C).unwrap().0;
    store.close().unwrap();
    copy_closed(&primary,&baseline);
    copy_closed(&primary,&donor);
    let open=|p:&Path|Store::open_connect_health(scope.clone(),p,&key,&admission()).unwrap();
    let mut second=open(&donor);
    let s=second.local_host_ui_session(&ids).unwrap();
    let extra=commit(&mut second,&s,0xb107,"MANUAL_SAVE",None,None,form("Other origin","2026-11-28",None,"0"));
    second.close().unwrap();
    let mut target=open(&primary);
    let t=target.local_host_ui_session(&ids).unwrap();
    target.activate_connect(&t,&admission(),&C).unwrap();
    let preview=target.compare_personal_node(&t,&scope,&donor,&key,0,&C).unwrap();
    assert_eq!((preview["same"].as_u64(),preview["other_only"].as_u64(),preview["conflicts"].as_u64()),(Some(1),Some(1),Some(0)));
    assert_eq!(preview["target_access"],preview["other_access"]);
    assert!(preview["other_access"].as_array().unwrap().iter().any(|g|g["id"]==connection && g["request"]==stop && g["last_recorded"]=="STOP"));
    // Stage the superset of this single lineage. Both inputs remain in place.
    // Opening it with the standard Store verifies complete history, not just counts.
    copy_closed(&donor,&staged);
    target.close().unwrap();
    std::fs::rename(&primary,&parked).unwrap();
    std::fs::rename(&staged,&primary).unwrap();
    let mut merged=open(&primary);
    let m=merged.local_host_ui_session(&ids).unwrap();
    merged.activate_connect(&m,&admission(),&C).unwrap();
    assert_points(&mut merged,&m,&[(&extra,"0"),(&first,"8")]);
    assert!(!merged.garmin_personal_authority(&m,&C).unwrap().unwrap().1.enabled());
    merged.close().unwrap();
    std::fs::rename(&primary,&staged).unwrap();
    std::fs::rename(&parked,&primary).unwrap();
    let mut target=open(&primary);
    let t=target.local_host_ui_session(&ids).unwrap();
    target.activate_connect(&t,&admission(),&C).unwrap();
    assert_points(&mut target,&t,&[(&first,"8")]);
    assert!(target.catalog_detail(&t,&extra,0,&C.utc()).is_err());
    // A divergent receipt, two genuinely unique saves and a permission difference.
    let unique=commit(&mut target,&t,0xca09,"MANUAL_SAVE",None,None,form("Target only","2026-11-29",None,"3"));
    let clash=commit(&mut target,&t,0xea09,"MANUAL_SAVE",None,None,form("A","2026-11-30",None,"4"));
    let mut second=open(&donor);
    let s=second.local_host_ui_session(&ids).unwrap();
    second.activate_connect(&s,&admission(),&C).unwrap();
    assert_eq!(clash,commit(&mut second,&s,0xea09,"MANUAL_SAVE",None,None,form("B","2026-11-30",None,"5")));
    let previous=second.garmin_personal_authority(&s,&C).unwrap().unwrap();
    let resume=Grant::make("RESUME",Some(&previous),&connection,&region,7).unwrap();
    let mut a=s.prepare_action(CONTROL,json!(resume),&mut R,&ids,&C).unwrap();
    second.garmin_personal_control(&s,&mut a,&C).unwrap();
    assert!(target.compare_personal_node(&t,&scope,&donor,&key,0,&C).is_err());
    second.close().unwrap();
    let differences=target.compare_personal_node(&t,&scope,&donor,&key,0,&C).unwrap();
    for (field,id) in [("TARGET_ONLY",&unique),("OTHER_ONLY",&extra),("CONFLICT",&clash)] {
        assert!(differences["rows"].as_array().unwrap().iter().any(|r|r["status"]==field && r["original"]==*id));
    }
    assert_ne!(differences["target_access"],differences["other_access"]);
    assert!(!target.garmin_personal_authority(&t,&C).unwrap().unwrap().1.enabled());
    target.close().unwrap();
    copy_closed(&baseline,&rollback);
    let mut restored=open(&rollback);
    let r=restored.local_host_ui_session(&ids).unwrap();
    restored.activate_connect(&r,&admission(),&C).unwrap();
    assert_points(&mut restored,&r,&[(&first,"8")]);
    assert!(restored.catalog_detail(&r,&extra,0,&C.utc()).is_err());
    assert_eq!(restored.garmin_personal_authority(&r,&C).unwrap().unwrap().0,stop);
    restored.close().unwrap();
    println!("TWO_STORES lineage_superset_staged=true original_ids=2 rollback_originals=1 target_only=1 other_only=1 conflicting=1 changed_permission=true donor_busy_rejected=true real_migration=false");
}
