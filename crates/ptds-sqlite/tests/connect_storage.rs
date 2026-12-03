//! Direct schema7 recovery consumers reuse the accepted fault assertions.
mod recovery {
    mod eight_sleep {include!("cases/eight_sleep.rs");
    mod personal {include!("cases/eight_personal.rs");}}
    mod garmin_personal {include!("cases/garmin_personal.rs");}
    mod manual_card_order {
        use super::*;
        include!("cases/manual_card_order.rs");
        include!("cases/personal_consolidation.rs");
    }
    mod device_delivery {
        use super::*;
        include!("device_delivery.rs");
    }
    use ptds_app::{
        Result,
        connect_contract::{RuntimeAdmission, unhex},
        ports::{Clock, Ids, Review, ReviewKind},
    };
    use ptds_sqlite::{HostStorageScope, Store, encryption::DataKey};
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };
    struct I(AtomicU64);
    impl Ids for I {
        fn next(&self) -> Result<String> {
            Ok(format!("{:032x}", self.0.fetch_add(1, Ordering::SeqCst)))
        }
    }
    struct C;
    impl Clock for C {
        fn millis(&self) -> u64 {
            1
        }
        fn utc(&self) -> String {
            "2026-11-13T00:00:00Z".into()
        }
    }
    struct R;
    impl Review for R {
        fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
            Ok(ReviewKind::Engineering)
        }
    }
    fn admission() -> RuntimeAdmission {
        let root = PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
        RuntimeAdmission::engineering(
            &std::fs::read(root.join("fixtures/release.json")).unwrap(),
            &unhex(&std::fs::read_to_string(root.join("fixtures/public-key.txt")).unwrap())
                .unwrap(),
            &"d".repeat(32),
            1794528000,
        )
        .unwrap()
    }
    fn setup(label: &str) -> (HostStorageScope, PathBuf, I) {
        let root = PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap());
        for name in ["spaces", "exports", "backups", "fixtures"] {
            std::fs::create_dir_all(root.join(name)).unwrap();
        }
        let scope = HostStorageScope::connect_synthetic(&root)
            .unwrap()
            .with_runtime(&admission(), &C)
            .unwrap();
        let path = scope.target("spaces", label).unwrap();
        (scope, path, I(AtomicU64::new(1)))
    }
    fn create(
        scope: HostStorageScope,
        path: &std::path::Path,
        ids: &I,
        key: &DataKey,
    ) -> Result<Store> {
        let se = ptds_app::commands::Session::new_in_branch(
            ids.next()?,
            ids.next()?,
            ids.next()?,
            1,
            ids,
        )?;
        let mut action = se.prepare_profile_action(
            "CREATE_SPACE",
            serde_json::json!({"target":path}),
            &admission().profile(),
            &mut R,
            ids,
            &C,
        )?;
        Store::create_admitted(scope, path, ids, key, &se, &mut action, &C)
    }

    #[cfg(feature = "file-engineering")]
    mod csv_original_encoding {
        use super::*;
        use ptds_app::mapped_table::{self, Encoding, Mapping};
        use serde_json::{Value, json};

        fn legacy_bytes() -> Vec<u8> {
            let header = ptds_app::csv_input::HEADER.join(",");
            format!("{header}\nEXAMPLE.LENGTH,EXACT,1.5,cm,DATE,,2026-12-29,+08:00,SYNTHETIC,UNASSESSED,,©\n").into_bytes()
        }

        fn ambiguous_bytes() -> Vec<u8> {
            b"day,metric,value,unit,note\n2026-12-31,Length,3.25,cm,\xc2\xa9\n".to_vec()
        }

        fn seed() -> [String; 3] {
            let key = DataKey::local(vec![36; 32]).unwrap();
            let (scope, path, ids) = setup("encoding-mapped");
            let mut store = create(scope, &path, &ids, &key).unwrap();
            let mut s = store.session(&ids).unwrap();
            store.activate_connect(&s, &admission(), &C).unwrap();
            let mut upgrade = store.prepare_file_upgrade(&s, &mut R, &ids, &C).unwrap();
            store.upgrade_files(&s, &mut upgrade, &C).unwrap();
            let [gb, utf] = [Encoding::Gb18030, Encoding::Utf8].map(|encoding| {
                let mapping = Mapping { encoding, delimiter: ',', date: 0, metric: 1, value: 2, unit: 3, offset: "+08:00".into() };
                let data = mapped_table::candidate(ambiguous_bytes(), &mapping, &|| false).unwrap();
                let view = s.ingest(data, &ids, &C).unwrap();
                let mut ok = s.prepare_save(&view, &mut R, &C).unwrap();
                let id = store.save(&s, &mut ok, &C, &|| false).unwrap().request_id;
                s.cancel_preview(&view).unwrap();
                id
            });
            assert_ne!(gb, utf);
            let asset = store.catalog_detail(&s, &gb, 0, &C.utc()).unwrap();
            let observation = &asset["records"][0]["id"];
            let replacement = ptds_app::csv_input::HEADER.join(",") +
                "\nEXAMPLE.LENGTH,EXACT,4,cm,DATE,,2026-12-31,+08:00,SYNTHETIC,UNASSESSED,,Exam: length\n";
            let mut change = s.prepare_action("CORRECT", json!({"observation_id":observation,
                "expected_revision":"1","replacement_csv":replacement,"reason":"Test correction"}), &mut R, &ids, &C).unwrap();
            store.amend(&s, &mut change, &C, &|| false).unwrap();
            store.close().unwrap();
            let (scope, path, ids) = setup("encoding-legacy");
            let mut store = create(scope, &path, &ids, &key).unwrap();
            let mut s = store.session(&ids).unwrap();
            store.activate_connect(&s, &admission(), &C).unwrap();
            let view = s.preview(legacy_bytes(), &ids, &C, &|| false).unwrap();
            let mut ok = s.prepare_save(&view, &mut R, &C).unwrap();
            let legacy = store.save(&s, &mut ok, &C, &|| false).unwrap().request_id;
            store.close().unwrap();

            [legacy, gb, utf]
        }

        fn read_originals(receipts: &[String; 3]) -> Vec<Value> {
            let key = DataKey::local(vec![36; 32]).unwrap();
            let mut evidence = Vec::new();
            for (i, (label, expected)) in [("encoding-legacy","Utf8"),("encoding-mapped","Gb18030"),("encoding-mapped","Utf8")].into_iter().enumerate() {
                let (scope, path, ids) = setup(label);
                let mut store = Store::open_connect_health(scope, &path, &key, &admission()).unwrap();
                let s = store.session(&ids).unwrap();
                let receipt = &receipts[i];
                let asset = store.catalog_detail(&s, receipt, 0, &C.utc()).unwrap();
                assert_eq!(asset["original"], receipt.as_str());
                assert_eq!(asset["csv_encoding"], expected);
                assert_eq!(store.request_status(&s, receipt, &C.utc()).unwrap()["state"], "COMMITTED");
                let empty_page = store.catalog_detail(&s, receipt, 50, &C.utc()).unwrap();
                assert_eq!(empty_page["csv_encoding"], expected);
                assert_eq!(empty_page["records"], json!([]));
                let chunk = store.catalog_original(&s, receipt, 0, &C.utc()).unwrap();
                let raw = if i == 0 { legacy_bytes() } else { ambiguous_bytes() };
                assert_eq!(chunk["bytes"], json!(raw));
                let rows = asset["records"].as_array().unwrap();
                assert_eq!(rows.len(), if i == 1 { 2 } else { 1 });
                for row in rows {
                    let id = row["id"].as_str().unwrap();
                    let revision = row["revision"].as_u64().unwrap() as u32;
                    assert_eq!(&store.catalog_point(&s,id,revision,&C.utc()).unwrap(),receipt);
                    if i > 0 {
                        assert_eq!(row["location"]["type"], "MAPPED_CSV_RECORD");
                        assert_eq!(row["location"]["mapping"]["encoding"], expected);
                    }
                    let span=&row["location"]["span"];
                    let index = |k:&str| span[k].as_str().unwrap().parse::<usize>().unwrap();
                    let highlighted=&raw[index("byte_start")..index("byte_end")];
                    assert!(highlighted.ends_with(b"\xc2\xa9\n"));
                }
                if i==1 {
                    assert_eq!(rows[0]["revision"],2);
                    assert_eq!(rows[0]["value"],"4");
                    assert_eq!(rows[0]["location"],rows[1]["location"]);
                }
                evidence.push(json!({"asset":asset,"chunk":chunk,"status":"COMMITTED"}));
                store.close().unwrap();
            }
            evidence
        }

        #[test]
        fn saved_csv_uses_the_confirmed_encoding_and_imported_span_after_reopen() {
            let receipts = seed();
            read_originals(&receipts);
        }
    }

    #[cfg(feature="file-engineering")]
    #[test]
    fn file11_cancel_rollback_preserve_and_reopen_two_workbook_origins(){
        use ptds_app::{commands::Session,workbook::{self,Selection}};
        let (scope,path,ids)=setup("file11");
        let key=DataKey::local(vec![32;32]).unwrap();
        let a=admission();let mut store=create(scope.clone(),&path,&ids,&key).unwrap();
        let mut session=store.session(&ids).unwrap();store.activate_connect(&session,&a,&C).unwrap();
        let standard=ptds_app::csv_input::HEADER.join(",")+"\nEXAMPLE.LENGTH,EXACT,3,cm,DATE,,2021-01-09,+08:00,SYNTHETIC,UNASSESSED,,Exam: length\n";
        let old=session.preview(standard.into_bytes(),&ids,&C,&||false).unwrap();
        let mut approve=session.prepare_save(&old,&mut R,&C).unwrap();
        let original=store.save(&session,&mut approve,&C,&||false).unwrap().request_id;session.cancel_preview(&old).unwrap();
        struct Decline;
        impl Review for Decline{fn confirm(&mut self,_:&str,_:&str,_:&str)->Result<ReviewKind>{Err(ptds_app::Error::new("CANCELLED"))}}
        assert!(store.prepare_file_upgrade(&session,&mut Decline,&ids,&C).is_err());
        assert!(!store.file_schema_ready().unwrap());
        let connect=||{let conn=rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();conn.key(None::<&str>,[32u8;32],false).unwrap();conn};
        let conn=connect();
        conn.execute_batch("CREATE TRIGGER synthetic_fail BEFORE INSERT ON confirmation WHEN json_extract(NEW.body,'$.operation')='FILE_SCHEMA_UPGRADE' BEGIN SELECT RAISE(ABORT,'synthetic interruption'); END;").unwrap();
        let mut approve=store.prepare_file_upgrade(&session,&mut R,&ids,&C).unwrap();assert!(store.upgrade_files(&session,&mut approve,&C).is_err());
        assert!(!store.file_schema_ready().unwrap());assert_eq!(conn.pragma_query_value(None,"user_version",|r|r.get::<_,i64>(0)).unwrap(),8);
        assert_eq!(store.request_status(&session,&original,&C.utc()).unwrap()["state"],"COMMITTED");
        conn.execute_batch("DROP TRIGGER synthetic_fail").unwrap();drop(conn);
        let mut approve=store.prepare_file_upgrade(&session,&mut R,&ids,&C).unwrap();let upgrade=store.upgrade_files(&session,&mut approve,&C).unwrap();assert_eq!(upgrade["schema"],"11");
        assert_eq!(store.request_status(&session,approve.request(),&C.utc()).unwrap()["kind"],"FILE_SCHEMA_UPGRADE");
        for op in ["BACKUP","EXPORT_JSON","EXPORT_CSV"]{
            let mut action=session.prepare_action(op,serde_json::json!({}),&mut R,&ids,&C).unwrap();
            assert_eq!(store.begin_maintenance(&session,&mut action,&C).err().unwrap().code,"FILE_PACKAGE_NOT_SUPPORTED");
        }
        let raw=std::fs::read(PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap()).join("fixtures/1900.xlsx")).unwrap();
        let select=|sheet:&str| Selection{sheet:sheet.into(),header_row:4,date:3,metric:0,value:1,unit:2,offset:"+08:00".into()};
        let publish=|store:&mut Store,s:&mut Session,sheet:&str|{
            let parsed=workbook::candidate(raw.clone(),&select(sheet),&||false).unwrap();
            let id=s.ingest(parsed,&ids,&C).unwrap();let mut approve=s.prepare_save(&id,&mut R,&C).unwrap();
            let receipt=store.save(s,&mut approve,&C,&||false).unwrap();s.cancel_preview(&id).unwrap();receipt.request_id
        };
        let first_view=session.ingest(workbook::candidate(raw.clone(),&select("First"),&||false).unwrap(),&ids,&C).unwrap();
        let mut stale=session.prepare_save(&first_view,&mut R,&C).unwrap();
        let abandoned=stale.request().to_owned();
        session.cancel_preview(&first_view).unwrap();
        let replacement=session.ingest(workbook::candidate(raw.clone(),&select("Other"),&||false).unwrap(),&ids,&C).unwrap();
        assert_eq!(store.save(&session,&mut stale,&C,&||false).err().unwrap().code,"PREVIEW_UNKNOWN");
        assert_eq!(store.request_status(&session,&abandoned,&C.utc()).unwrap()["state"],"ABSENT_CONFIRMED");
        session.cancel_preview(&replacement).unwrap();
        let first=publish(&mut store,&mut session,"First");let second=publish(&mut store,&mut session,"Other");
        assert_ne!(first,second);let duplicate=publish(&mut store,&mut session,"First");assert_ne!(first,duplicate);store.close().unwrap();
        let mut store=Store::open_connect_health(scope.clone(),&path,&key,&a).unwrap();let session=store.session(&ids).unwrap();
        assert!(store.file_schema_ready().unwrap());assert_eq!(store.request_status(&session,&original,&C.utc()).unwrap()["state"],"COMMITTED");
        for (receipt,sheet,raw_value) in [(&first,"First","1.50"),(&second,"Other","2.00")] {
            assert_eq!(store.request_status(&session,receipt,&C.utc()).unwrap()["state"],"COMMITTED");
            let record=store.catalog_detail(&session,receipt,0,&C.utc()).unwrap()["records"][0].clone();
            assert_eq!(record["location"]["location"]["sheet"],sheet);assert_eq!(record["location"]["location"]["value"],"B9");
            assert_eq!(record["raw"],raw_value);assert_eq!(store.catalog_point(&session,record["id"].as_str().unwrap(),1,&C.utc()).unwrap(),*receipt);
            let grid=store.catalog_workbook_grid(&session,receipt,sheet,"B9",&C.utc()).unwrap();
            assert_eq!(grid["focus"],"B9");assert!(store.catalog_workbook_grid(&session,receipt,"Hidden","B9",&C.utc()).is_err());
        }
        let analyses=store.recent_report_checks(&session,&C.utc()).unwrap();
        let records=analyses[0]["records"].as_array().unwrap();
        let distinct=records.iter().map(|r|r["original_request"].as_str().unwrap()).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(distinct,std::collections::BTreeSet::from([first.as_str(),second.as_str()]));
        assert!(analyses[0]["change"].is_null());
        assert_eq!(store.request_status(&session,&duplicate,&C.utc()).unwrap()["state"],"COMMITTED");
        store.close().unwrap();
                let mixed=scope.target("spaces","file11-mixed").unwrap();
        std::fs::create_dir_all(&mixed).unwrap();
        std::fs::set_permissions(&mixed,std::fs::metadata(&path).unwrap().permissions()).unwrap();
        std::fs::copy(path.join("host.lock"),mixed.join("host.lock")).unwrap();
        let copy=mixed.join("space.sqlite3");
        std::fs::copy(path.join("space.sqlite3"),&copy).unwrap();
        let header=rusqlite::Connection::open(&copy).unwrap();
        header.key(None::<&str>,[32u8;32],false).unwrap();
        header.pragma_update(None,"application_id",1i64).unwrap();
        drop(header);
        let before=ptds_app::canonical::sha256(&std::fs::read(&copy).unwrap());
        let error=Store::open_connect_health(scope,&mixed,&key,&a).err().unwrap();
        assert_eq!(error.code,"UNSUPPORTED_SCHEMA");
        assert_eq!(ptds_app::canonical::sha256(&std::fs::read(&copy).unwrap()),before);
        println!("schema11 receipts standard={} first={} other={}",original,first,second);
    }

    #[cfg(feature="file-engineering")]
    #[test]
    fn file11_mapped_commit_first_delivery_lost_recovers_by_id_and_templates_stay_local() {
        use ptds_app::mapped_table::{self, Encoding, Mapping};
        let root=PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap()).join("file11-template-owner");
        for name in ["spaces","exports","backups"] {std::fs::create_dir_all(root.join(name)).unwrap();}
        let scope=HostStorageScope::connect_synthetic(&root).unwrap().with_runtime(&admission(),&C).unwrap();
        let path=scope.target("spaces","template").unwrap();
        let ids=I(AtomicU64::new(200));
        let key=DataKey::local(vec![32;32]).unwrap();
        let open=|path:&std::path::Path| Store::open_connect_health(scope.clone(),path,&key,&admission()).unwrap();
        let mut store=create(scope.clone(),&path,&ids,&key).unwrap();
        let mut session=store.session(&ids).unwrap();
        store.activate_connect(&session,&admission(),&C).unwrap();
        let mut approve=store.prepare_file_upgrade(&session,&mut R,&ids,&C).unwrap();
        store.upgrade_files(&session,&mut approve,&C).unwrap();
        let mapping=Mapping{encoding:Encoding::Utf8,delimiter:',',date:0,metric:1,value:2,unit:3,offset:"+08:00".into()};
        let bytes="检查日,项目原词,读数,单位\n2026-01-04,长度,1.50,cm\n".as_bytes().to_vec();
        let candidate=mapped_table::candidate(bytes.clone(),&mapping,&||false).unwrap();
        let preview=session.ingest(candidate,&ids,&C).unwrap();
        let mut save=session.prepare_save(&preview,&mut R,&C).unwrap();
        let request=save.request().to_owned();
        let ticket=ids.next().unwrap();
        store.track_catalog_delivery(&session,Some(&ticket),"FILE_SAVE",&request,&request).unwrap();
        // Lose the first success response after the real transaction, before any delivery acknowledgement.
        drop(store.save(&session,&mut save,&C,&||false).unwrap());
        store.close().unwrap();
        let mut store=open(&path);
        let session=store.session(&ids).unwrap();
        let pointer=store.catalog_delivery(&session,&C.utc()).unwrap();
        assert_eq!(pointer["request"],request);assert_eq!(pointer["state"],"COMMITTED");
        let details=store.catalog_detail(&session,&request,0,&C.utc()).unwrap();
        assert_eq!(details["records"].as_array().unwrap().len(),1);
        let templates=store.catalog_mapping_templates(&session,&C.utc()).unwrap();
        assert_eq!(templates.as_object().unwrap().len(),1);
        assert_eq!(templates.as_object().unwrap().values().next().unwrap(),&serde_json::to_value(&mapping).unwrap());
        store.acknowledge_catalog_delivery(&session,&request,&ticket,&C.utc()).unwrap();
        assert!(store.catalog_delivery(&session,&C.utc()).unwrap().is_null());
        store.close().unwrap();
        let other_root=root.parent().unwrap().join("file11-template-second-owner");
        for name in ["spaces","exports","backups"] {std::fs::create_dir_all(other_root.join(name)).unwrap();}
        let other_scope=HostStorageScope::connect_synthetic(&other_root).unwrap().with_runtime(&admission(),&C).unwrap();
        let other=other_scope.target("spaces","template").unwrap();
        let mut separate=create(other_scope,&other,&ids,&key).unwrap();
        let mut session=separate.session(&ids).unwrap();
        separate.activate_connect(&session,&admission(),&C).unwrap();
        assert!(separate.catalog_mapping_templates(&session,&C.utc()).unwrap().as_object().unwrap().is_empty());
        assert_ne!(separate.request_status(&session,&request,&C.utc()).unwrap()["state"],"COMMITTED");
        let mut upgrade=separate.prepare_file_upgrade(&session,&mut R,&ids,&C).unwrap();
        separate.upgrade_files(&session,&mut upgrade,&C).unwrap();
        let preview=session.ingest(mapped_table::candidate(bytes,&mapping,&||false).unwrap(),&ids,&C).unwrap();
        let mut save=session.prepare_save(&preview,&mut R,&C).unwrap();
        let other_receipt=separate.save(&session,&mut save,&C,&||false).unwrap().request_id;
        assert_ne!(other_receipt,request);
        assert_eq!(separate.catalog_detail(&session,&other_receipt,0,&C.utc()).unwrap()["records"][0]["raw"],"1.50");
        separate.close().unwrap();
        let mut original=open(&path);let first_subject=original.session(&ids).unwrap();
        assert_eq!(original.request_status(&first_subject,&other_receipt,&C.utc()).unwrap()["state"],"ABSENT_CONFIRMED");
        original.close().unwrap();
    }

    #[test]
    fn repeat_report_keeps_original_receipts_and_distinct_same_day_examinations() {
        let (scope, path, ids) = setup("exam-events");
        let key = DataKey::local(vec![32; 32]).unwrap();
        let mut store = create(scope.clone(), &path, &ids, &key).unwrap();
        let mut session = store.session(&ids).unwrap();
        store.activate_connect(&session, &admission(), &C).unwrap();
        let row = |day: &str, value: u32| {
            format!("EXAMPLE.LENGTH,EXACT,{value},cm,DATE,,{day},+08:00,SYNTHETIC,UNASSESSED,,Exam: length\n")
        };
        let import = |store: &mut Store, session: &mut ptds_app::commands::Session, rows: String| {
            let file = ptds_app::csv_input::HEADER.join(",") + "\n" + &rows;
            let preview = session.preview(file.into_bytes(), &ids, &C, &|| false).unwrap();
            let mut action = session.prepare_save(&preview, &mut R, &C).unwrap();
            let receipt = store.save(session, &mut action, &C, &|| false).unwrap();
            session.cancel_preview(&preview).unwrap();
            receipt.request_id
        };
        import(&mut store, &mut session, row("2026-01-02", 140));
        let original = import(&mut store, &mut session, row("2026-01-09", 145));
        let expected = store.recent_report_checks(&session, &C.utc()).unwrap();
        assert_eq!(expected[0]["change"], "5");
        let second_receipt = import(&mut store, &mut session, row("2026-01-09", 145));
        assert_ne!(original, second_receipt);
        store.close().unwrap();
        let mut store = Store::open_connect_health(scope, &path, &key, &admission()).unwrap();
        let mut session = store.session(&ids).unwrap();
        assert_eq!(store.recent_report_checks(&session, &C.utc()).unwrap(), expected);
        for id in [&original, &second_receipt] {
            assert_eq!(store.request_status(&session, id, &C.utc()).unwrap()["state"], "COMMITTED");
        }
        // Two rows in a different report can describe different checks on the same day,
        // even if their values and all user-visible fields coincide.
        let same_day = row("2026-01-16", 145);
        let distinct = import(&mut store, &mut session, same_day.clone() + &same_day);
        let grouped = store.recent_report_checks(&session, &C.utc()).unwrap();
        let rows = grouped[0]["records"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        for record in rows {
            assert_eq!(record["day"], "2026-01-16");
            assert_eq!(record["original_request"], distinct.as_str());
        }
        assert_ne!(rows[0]["id"], rows[1]["id"]);
        assert!(grouped[0]["change"].is_null());
    }

    #[test]
    fn regular_desktop_trend_and_assets_use_the_complete_saved_window() {
        let (scope, path, ids) = setup("regular-trends");
        let key = DataKey::local(vec![32;32]).unwrap();
        let mut store = create(scope.clone(), &path, &ids, &key).unwrap();
        let mut session = store.session(&ids).unwrap();
        store.activate_connect(&session, &admission(), &C).unwrap();
        let mut csv = ptds_app::csv_input::HEADER.join(",") + "\n";
        for n in 0..205 {
            let day = if n == 0 { "2025-12-31" } else { "2026-01-06" };
            csv.push_str(&format!("ACTIVITY.STEPS,EXACT,{},count,DATE,,{day},Z,SYNTHETIC,UNASSESSED,,\n",n+1));
        }
        let preview = session.preview(csv.into_bytes(), &ids, &C, &||false).unwrap();
        let mut action = session.prepare_save(&preview, &mut R, &C).unwrap();
        let receipt = store.save(&mut session, &mut action, &C, &||false).unwrap();
        let recent = store.seven_day_trend(&session, None, &C.utc()).unwrap();
        assert_eq!(recent["days"][0], "2026-11-06");
        assert_eq!(recent["days"][6], "2026-11-12");
        assert!(recent["points"].as_array().unwrap().is_empty());
        let result = store.seven_day_trend(&session, Some("2026-01-06"), &C.utc()).unwrap();
        assert_eq!(result["days"][0], "2025-12-31");
        assert_eq!(result["days"][6], "2026-01-06");
        assert_eq!(result["points"].as_array().unwrap().len(),205);
        assert_eq!(result["points"][0]["value"], "1");
        let q = serde_json::json!({"request":receipt.request_id,"kind":"CSV"});
        let page = store.observation_page(&session,200,&q,false,&C.utc()).unwrap();
        assert_eq!(page["total"],"205");
        assert_eq!(page["rows"].as_array().unwrap().len(),5);
        assert_eq!(page["rows"][0]["source_kind"],"CSV");
        let row = &page["rows"][0];
        let detail = store.observation_page(&session,0,&serde_json::json!({"observation":row["observation_id"]}),false,&C.utc()).unwrap();
        assert_eq!(detail["total"],"1");
        let locate=|revision:&str|serde_json::json!({"observation":row["observation_id"],"revision":revision});
        assert_eq!(store.observation_page(&session,0,&locate("1"),false,&C.utc()).unwrap()["total"],"1");
        assert_eq!(store.observation_page(&session,0,&locate("2"),false,&C.utc()).unwrap()["total"],"0");
        assert!(store.observation_page(&session,0,&locate("01"),false,&C.utc()).is_err());
        let empty=store.seven_day_trend(&session,Some("2025-12-30"),&C.utc()).unwrap();
        assert!(empty["points"].as_array().unwrap().is_empty());
        assert!(store.seven_day_trend(&session,Some("2026-02-30"),&C.utc()).is_err());
    }

    #[test]
    fn regular_desktop_paddle_and_csv_preserve_source_receipt_and_history() {
        let (scope, path, ids) = setup("regular-imports");
        let root=PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap());
        let key=DataKey::local(vec![32;32]).unwrap();
        let mut store=create(scope.clone(),&path,&ids,&key).unwrap();
        let mut session=store.session(&ids).unwrap();
        store.activate_connect(&session,&admission(),&C).unwrap();
        let bytes=std::fs::read(root.join("device.png")).unwrap();
        let extracted:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join("extraction.json")).unwrap()).unwrap();
        let identity=serde_json::json!({"engine_version":"3.7.0","runtime_identity":"PaddlePaddle-3.3.0","model_identity":"PP-OCRv6_small","config_identity":"cpu"});
        let mut bad=extracted.clone();
        let unit=bad["boxes"].as_array_mut().unwrap().iter_mut().find(|b|b["text"]=="seconds").unwrap();
        unit["text"]=serde_json::json!("S");
        assert_eq!(ptds_app::ocr_mapping::device_screen(bytes.clone(),bad,&identity).unwrap_err().code,"SCREEN_MAPPING_REQUIRED");
        let c=ptds_app::ocr_mapping::device_screen(bytes,extracted,&identity).unwrap();
        let preview=session.ingest(c,&ids,&C).unwrap();
        let csv=std::fs::read(root.join("measurements.csv")).unwrap();
        let cancelled=session.preview(csv.clone(),&ids,&C,&||false).unwrap();
        session.cancel_preview(&cancelled).unwrap();
        assert!(session.prepare_save(&cancelled,&mut R,&C).is_err());
        let csv_id=session.preview(csv,&ids,&C,&||false).unwrap();
        let mut requests=Vec::new();
        for id in [preview,csv_id] {
            let mut save=session.prepare_save(&id,&mut R,&C).unwrap();
            let receipt=store.save(&session,&mut save,&C,&||false).unwrap();
            assert_eq!(receipt.observations.len(),2);
            requests.push(receipt.request_id);
        }
        store.close().unwrap();
        let mut reopened=Store::open_connect_health(scope,&path,&key,&admission()).unwrap();
        let current=reopened.session(&ids).unwrap();
        for (request,kind) in requests.iter().zip(["IMAGE_OCR","CSV"]) {
            assert_eq!(reopened.request_status(&current,request,&C.utc()).unwrap()["state"],"COMMITTED");
            let page=reopened.observation_page(&current,0,&serde_json::json!({"kind":kind,"request":request}),false,&C.utc()).unwrap();
            assert_eq!(page["total"],"2");
        }
        let trend=reopened.seven_day_trend(&current,Some("2026-01-06"),&C.utc()).unwrap();
        assert_eq!(trend["points"].as_array().unwrap().len(),4);
        reopened.close().unwrap();
    }

    #[test]
    fn regular_native_fixture_seed() {
        let (scope,path,ids)=setup("local-assets");
        let key=DataKey::local(vec![32;32]).unwrap();
        let mut store=create(scope,&path,&ids,&key).unwrap();
        let session=store.session(&ids).unwrap();
        store.activate_connect(&session,&admission(),&C).unwrap();
        store.close().unwrap();
    }

    #[test]
    fn current_connect_audit_scope_and_capacity_faults() {
        let (scope, path, ids) = setup("connect-audit");
        let key = DataKey::local(vec![32; 32]).unwrap();
        let mut s = create(scope.clone(), &path, &ids, &key).unwrap();
        let se = s.session(&ids).unwrap();
        s.activate_connect(&se, &admission(), &C).unwrap();
        let id = ids.next().unwrap();
        let conn = ids.next().unwrap();
        s.connect_token_intent(&se, &id, &conn, "1", "EXCHANGE", "OURA", &C)
            .unwrap();
        assert_eq!(
            s.provider_token_finish_scope(&se, &id, "PUBLISHED", Some("EXPLICIT_WHOOP_SLEEP"), &C)
                .unwrap_err()
                .code,
            "TOKEN_SCOPE_EVIDENCE"
        );
        assert_eq!(
            s.request_status(&se, &id, &C.utc()).unwrap()["state"],
            "PENDING"
        );
        s.provider_token_finish_scope(&se, &id, "PUBLISHED", Some("EXPLICIT_DAILY"), &C)
            .unwrap();
        let receipt = s.request_status(&se, &id, &C.utc()).unwrap();
        let fault = rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
        fault.key(None::<&str>, [32u8; 32], false).unwrap();
        fault.execute_batch("CREATE TRIGGER test_no_audit BEFORE INSERT ON access_event BEGIN SELECT RAISE(ABORT,'SYNTHETIC_AUDIT_FAILURE'); END;").unwrap();
        assert!(s.request_status(&se, &id, &C.utc()).is_err());
        assert!(s.page(&se, 0, &C.utc()).is_err());
        assert!(s.connect_latest_attempt(&se, &C.utc()).is_err());
        fault.execute_batch("DROP TRIGGER test_no_audit;").unwrap();
        assert_eq!(s.request_status(&se, &id, &C.utc()).unwrap(), receipt);
        let original: i64 = fault
            .query_row("SELECT business_events FROM space", [], |r| r.get(0))
            .unwrap();
        fault
            .execute_batch("UPDATE space SET business_events=999904;")
            .unwrap();
        let denied = ids.next().unwrap();
        assert!(
            s.connect_token_intent(
                &se,
                &denied,
                &ids.next().unwrap(),
                "1",
                "EXCHANGE",
                "OURA",
                &C
            )
            .is_err()
        );
        assert_eq!(s.request_status(&se, &id, &C.utc()).unwrap(), receipt);
        let target = scope.target("exports", "capacity-export").unwrap();
        let mut a=se.prepare_action("EXPORT_JSON",serde_json::json!({"scope":"COMPLETE_SPACE","target":target,"data_revision":s.revision_for_confirmation().unwrap(),"history_revision":s.history_for_confirmation().unwrap()}),&mut R,&ids,&C).unwrap();
        let m = s.begin_maintenance(&se, &mut a, &C).unwrap();
        assert!(s.maintenance_metadata(&m).is_ok());
        s.finish_maintenance(m, "INTERRUPTED", None).unwrap();
        fault
            .execute("UPDATE space SET business_events=?1", [original])
            .unwrap();
        fault.close().unwrap();
        s.close().unwrap();
        Store::open_encrypted(scope, &path, &key)
            .unwrap()
            .close()
            .unwrap();
    }
    #[test]
    fn connect_check_audit_failure_does_not_leave_save_capability() {
        use ptds_app::provider_api::{
            FetchPlan, FetchService, PageRequest, PermissionScope, Transport, Window,
        };
        struct Pages;
        impl Transport for Pages {
            fn page(&mut self, r: PageRequest<'_>, _: &dyn Fn() -> bool) -> Result<Vec<u8>> {
                let v: serde_json::Value =
                    serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura.json"))
                        .unwrap();
                Ok(serde_json::to_vec(&v[r.collection.label()]).unwrap())
            }
        }
        for phase in ["invalidate", "publication"] {
            let (scope, path, ids) = setup(&format!("check-{phase}"));
            let key = DataKey::local(vec![32; 32]).unwrap();
            let mut store = create(scope, &path, &ids, &key).unwrap();
            let session = store.session(&ids).unwrap();
            store.activate_connect(&session, &admission(), &C).unwrap();
            let conn = ids.next().unwrap();
            let token = ids.next().unwrap();
            store
                .connect_token_intent(&session, &token, &conn, "1", "EXCHANGE", "OURA", &C)
                .unwrap();
            store
                .provider_token_finish_scope(
                    &session,
                    &token,
                    "PUBLISHED",
                    Some("EXPLICIT_DAILY"),
                    &C,
                )
                .unwrap();
            let profile = admission().profile();
            let mut plan = FetchPlan {
                context: session.context().unwrap().clone(),
                connection_id: conn.clone(),
                connection_generation: "1".into(),
                request_id: "0".repeat(32),
                permission_id: "0".repeat(32),
                permission_revision: "1".into(),
                window: Window {
                    start_day: "2026-11-06".into(),
                    end_day: "2026-11-12".into(),
                    last_completed_vendor_day: "2026-11-12".into(),
                },
                nature: profile.nature.clone(),
                admission_digest: Some(profile.digest().unwrap()),
            };
            let mut action = session
                .prepare_profile_action(
                    "PROVIDER_CHECK",
                    plan.check_scope(),
                    &profile,
                    &mut R,
                    &ids,
                    &C,
                )
                .unwrap();
            plan.request_id = action.request().into();
            let check = action.request().to_owned();
            let conformity = FetchService::default()
                .fetch(plan.clone(), &mut Pages, &|| false)
                .unwrap()
                .into_conformity()
                .unwrap();
            let fault = rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
            fault.key(None::<&str>, [32u8; 32], false).unwrap();
            if phase == "invalidate" {
                store
                    .provider_check(&session, &mut action, &conformity, &C)
                    .unwrap();
                fault.execute_batch("CREATE TRIGGER check_fault BEFORE INSERT ON access_event WHEN NEW.operation='PROVIDER_TERMINAL' BEGIN SELECT RAISE(ABORT,'SYNTHETIC_CHECK_INVALIDATION'); END;").unwrap();
                assert!(store.invalidate_checks(&session, &C.utc()).is_err());
            } else {
                fault.execute_batch(&format!("CREATE TRIGGER check_fault BEFORE INSERT ON access_event WHEN NEW.operation='REQUEST_STATUS' AND NEW.scope='{check}' BEGIN SELECT RAISE(ABORT,'SYNTHETIC_CHECK_PUBLICATION'); END;")).unwrap();
                assert!(
                    store
                        .provider_check(&session, &mut action, &conformity, &C)
                        .is_err()
                );
            }
            fault.execute_batch("DROP TRIGGER check_fault;").unwrap();
            assert_eq!(
                store.request_status(&session, &check, &C.utc()).unwrap()["state"],
                "COMMITTED"
            );
            let permission = PermissionScope {
                context: plan.context,
                connection_id: conn,
                connection_generation: "1".into(),
                window: plan.window,
                duration_ms: "600000".into(),
                max_records: "2000".into(),
                max_raw_bytes: ptds_app::provider_api::MAX_TOTAL_BYTES.to_string(),
                nature: profile.nature,
                admission_digest: plan.admission_digest,
                preserve_projected_response: true,
                purpose: "LOCAL_SYNTHETIC_PROVIDER_INGEST".into(),
            };
            let mut save = session
                .prepare_action(
                    "GRANT_START",
                    serde_json::to_value(permission).unwrap(),
                    &mut R,
                    &ids,
                    &C,
                )
                .unwrap();
            assert_eq!(
                store
                    .provider_start_checked(&session, &mut save, Some(&check), &C)
                    .unwrap_err()
                    .code,
                "CHECK_REQUIRED"
            );
            assert!(store.page(&session, 0, &C.utc()).unwrap().is_empty());
            fault.close().unwrap();
            store.close().unwrap();
        }
    }
    #[test]
    fn version8_authority_snapshot_and_mismatch_rejection() {
        let (scope, path, ids) = setup("version-identity-02");
        let key = DataKey::local(vec![32; 32]).unwrap();
        let mut store = create(scope.clone(), &path, &ids, &key).unwrap();
        let session = store.session(&ids).unwrap();
        store.activate_connect(&session, &admission(), &C).unwrap();
        let fault = rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
        fault.key(None::<&str>, [32u8; 32], false).unwrap();
        let identity: (i64, String, String) = fault
            .query_row("SELECT schema_marker,contract,policy FROM space", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        assert_eq!(identity, (8, "0.9.0".into(), "R02-PROFILE/4".into()));
        assert_eq!(
            fault
                .pragma_query_value::<i64, _>(None, "user_version", |r| r.get(0))
                .unwrap(),
            8
        );
        assert_eq!(ptds_app::host_contract::STORAGE_SCHEMA, identity.0);
        let target = scope.target("exports", "identity").unwrap();
        let mut a=session.prepare_action("EXPORT_JSON",serde_json::json!({"scope":"COMPLETE_SPACE","target":target,"data_revision":store.revision_for_confirmation().unwrap(),"history_revision":store.history_for_confirmation().unwrap()}),&mut R,&ids,&C).unwrap();
        let m = store.begin_maintenance(&session, &mut a, &C).unwrap();
        let original = store.maintenance_metadata(&m).unwrap();
        assert_eq!(original["schema"], "8");
        assert_eq!(original["contract"], "0.9.0");
        assert_eq!(original["policy"], "R02-PROFILE/4");
        assert_eq!(original["admission"]["format"], "PTDS-ASSET-PROFILE/4");
        // Isolated corruption fixture must reach the reader, not stop at the write trigger.
        let trigger: String = fault
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='trigger' AND name='immutable_admission'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        fault
            .execute_batch("PRAGMA ignore_check_constraints=ON;DROP TRIGGER immutable_admission;")
            .unwrap();
        for (mutation, undo) in [
            ("PRAGMA user_version=7", "PRAGMA user_version=8"),
            (
                "UPDATE space SET schema_marker=7",
                "UPDATE space SET schema_marker=8",
            ),
            (
                "UPDATE space SET contract='0.8.0'",
                "UPDATE space SET contract='0.9.0'",
            ),
            (
                "UPDATE space SET policy='R02-PROFILE/3'",
                "UPDATE space SET policy='R02-PROFILE/4'",
            ),
            (
                "UPDATE space SET admission=json_set(admission,'$.format','PTDS-ASSET-PROFILE/3')",
                "UPDATE space SET admission=json_set(admission,'$.format','PTDS-ASSET-PROFILE/4')",
            ),
        ] {
            fault.execute_batch(mutation).unwrap();
            let error = store.maintenance_metadata(&m).unwrap_err();
            assert!(
                [
                    "UNSUPPORTED_SCHEMA",
                    "SPACE_IDENTITY_MISMATCH",
                    "CONNECT_PROFILE_INVALID"
                ]
                .contains(&error.code),
                "{}",
                error.code
            );
            fault.execute_batch(undo).unwrap();
            assert_eq!(store.maintenance_metadata(&m).unwrap(), original);
        }
        fault.execute_batch(&trigger).unwrap();
        store.finish_maintenance(m, "INTERRUPTED", None).unwrap();
        fault.close().unwrap();
        store.close().unwrap();
    }
    mod cases {
        include!("r02_oura_o3_restore.rs");
    }
}

mod health7 {
    use ptds_app::{Result,canonical,commands::Session,connect_contract::{RuntimeAdmission,VerifiedHealth7Grant,unhex},ports::{Clock,Ids,Review,ReviewKind}};
    use ptds_sqlite::{HostStorageScope,Store,encryption::DataKey};
    use std::{path::PathBuf,sync::atomic::{AtomicU64,Ordering}};
    struct I(AtomicU64);impl Ids for I {fn next(&self)->Result<String>{Ok(format!("{:032x}",self.0.fetch_add(1,Ordering::SeqCst)))}}
    struct C;impl Clock for C{fn millis(&self)->u64{100}fn utc(&self)->String{"2026-11-13T00:00:00Z".into()}}
    struct R;impl Review for R{fn confirm(&mut self,_:&str,_:&str,_:&str)->Result<ReviewKind>{Ok(ReviewKind::Engineering)}}
    struct No;impl Review for No{fn confirm(&mut self,_:&str,_:&str,_:&str)->Result<ReviewKind>{Err(ptds_app::Error::new("CANCELLED"))}}
    fn fixture()->serde_json::Value{serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap()}
    fn setup(label:&str)->(Store,Session,RuntimeAdmission,PathBuf,I){
        let root=PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap()).join(label);
        for part in ["spaces","exports","backups","fixtures"]{std::fs::create_dir_all(root.join(part)).unwrap();}
        let v=fixture();let a=RuntimeAdmission::engineering(v["signed"]["base_file"].as_str().unwrap().as_bytes(),&unhex(v["signed"]["public_key"].as_str().unwrap()).unwrap(),&"d".repeat(32),1794528000).unwrap();
        let scope=HostStorageScope::connect_synthetic(&root).unwrap().with_runtime(&a,&C).unwrap();
        let target=scope.target("spaces","compat").unwrap();let ids=I(AtomicU64::new(10));
        let s=Session::new_in_branch("1".repeat(32),"2".repeat(32),"3".repeat(32),1,&ids).unwrap();
        let mut action=s.prepare_profile_action("CREATE_SPACE",serde_json::json!({"target":target}),&a.profile(),&mut R,&ids,&C).unwrap();
        let mut store=Store::create_admitted(scope,&target,&ids,&DataKey::local(vec![37;32]).unwrap(),&s,&mut action,&C).unwrap();
        let session=store.session(&ids).unwrap();store.activate_connect(&session,&a,&C).unwrap();(store,session,a,root,ids)
    }
    fn logical(root:&std::path::Path)->Vec<(String,Vec<String>)>{
        let db=rusqlite::Connection::open(root.join("spaces/compat/space.sqlite3")).unwrap();db.key(None::<&str>,[37u8;32],false).unwrap();
        let names=db.prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name").unwrap().query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<std::result::Result<Vec<_>,_>>().unwrap();
        names.into_iter().map(|name|{let mut q=db.prepare(&format!("SELECT * FROM \"{name}\" ORDER BY rowid")).unwrap();let n=q.column_count();
            let rows=q.query_map([],|r|Ok((0..n).map(|i|format!("{:?}",r.get_ref(i).unwrap())).collect::<Vec<_>>().join("|"))).unwrap().collect::<std::result::Result<Vec<_>,_>>().unwrap();(name,rows)}).collect()
    }
    #[test]
    fn health7_install_cancel_reopen_old_reader_withdraw_and_revision_chain(){
        let (mut store,s,a,root,ids)=setup("control");let f=fixture();let raw=f["signed"]["grant_file"].as_str().unwrap();
        let grant=VerifiedHealth7Grant::verify(raw.as_bytes(),&a).unwrap();
        let profile=store.asset_profile(&s,&C.utc()).unwrap()["profile"].clone();
        let request=ids.next().unwrap();let conn=ids.next().unwrap();
        store.connect_token_intent(&s,&request,&conn,"1","EXCHANGE","OURA",&C).unwrap();
        store.record_direct_diagnostic(&s,&request,ptds_app::connect_contract::OAuthDiagnostic{
            stage:ptds_app::connect_contract::OAuthStage::TokenResponse,
            issuer:ptds_app::connect_contract::IssuerClass::OuraMoi,
            callback_scope:ptds_app::connect_contract::ScopeClass::Missing,
            token_request_started:Some(true),token_scope:ptds_app::connect_contract::ScopeClass::ExtapiDaily}).unwrap();
        store.provider_token_finish_scope(&s,&request,"PUBLISHED",Some("EXPLICIT_EXTAPI_DAILY"),&C).unwrap();
        let token=store.request_status(&s,&request,&C.utc()).unwrap();
        let ctrl=store.health7_prepare_control(&s,&grant,raw,false,&C).unwrap();
        assert_eq!(s.prepare_profile_action("HEALTH7_INSTALL",canonical::value(&ctrl).unwrap(),&a.profile(),&mut No,&ids,&C).err().unwrap().code,"CANCELLED");
        assert!(store.health7_installed(&s,&C.utc()).unwrap().is_none());
        let mut action=s.prepare_profile_action("HEALTH7_INSTALL",canonical::value(&ctrl).unwrap(),&a.profile(),&mut R,&ids,&C).unwrap();
        let installed=store.health7_control(&s,&grant,&mut action,&C).unwrap();
        assert_eq!(installed["kind"],"PROVIDER_CONTROL");assert_eq!(installed["state"],"COMMITTED");
        assert_eq!(store.request_status(&s,action.request(),&C.utc()).unwrap(),installed);
        assert_eq!(store.asset_profile(&s,&C.utc()).unwrap()["profile"],profile);
        assert_eq!(store.request_status(&s,&request,&C.utc()).unwrap(),token);
        assert_eq!(store.health7_prepare_control(&s,&grant,raw,false,&C).unwrap_err().code,"HEALTH7_REVISION");
        store.close().unwrap();
        let before=logical(&root);let probe=std::env::var_os("PTDS_HEALTH7_OLD_PROBE").unwrap();
        let r=std::process::Command::new(probe).arg(&root).output().unwrap();assert!(r.status.success());
        let out=String::from_utf8(r.stdout).unwrap();assert_eq!(out.trim(),"OLD_REJECTED PROVIDER_HISTORY");
        assert_eq!(logical(&root),before,"old reader must not mutate any logical table");
        let mut store=Store::open_encrypted(HostStorageScope::connect_synthetic(&root).unwrap(),&root.join("spaces/compat"),&DataKey::local(vec![37;32]).unwrap()).unwrap();
        let s=store.session(&ids).unwrap();store.activate_connect(&s,&a,&C).unwrap();
        assert_eq!(store.request_status(&s,action.request(),&C.utc()).unwrap(),installed);
        assert_eq!(store.request_status(&s,&request,&C.utc()).unwrap(),token);
        assert_eq!(store.require_health_credential(&s,&C).unwrap_err().code,"HEALTH_CAPABILITY_NOT_ADMITTED");
        let ctrl=store.health7_prepare_control(&s,&grant,raw,true,&C).unwrap();
        let mut action=s.prepare_profile_action("HEALTH7_WITHDRAW",canonical::value(&ctrl).unwrap(),&a.profile(),&mut R,&ids,&C).unwrap();
        let withdrawn=store.health7_control(&s,&grant,&mut action,&C).unwrap();assert_eq!(withdrawn["state"],"COMMITTED");
        assert_eq!(store.request_status(&s,&request,&C.utc()).unwrap(),token);
        let raw2=f["signed"]["grant2_file"].as_str().unwrap();let grant2=VerifiedHealth7Grant::verify(raw2.as_bytes(),&a).unwrap();
        let ctrl=store.health7_prepare_control(&s,&grant2,raw2,false,&C).unwrap();assert_eq!(ctrl.control_revision,"3");
        let mut action=s.prepare_profile_action("HEALTH7_INSTALL",canonical::value(&ctrl).unwrap(),&a.profile(),&mut R,&ids,&C).unwrap();
        store.health7_control(&s,&grant2,&mut action,&C).unwrap();store.close().unwrap();
        Store::open_encrypted(HostStorageScope::connect_synthetic(&root).unwrap(),&root.join("spaces/compat"),&DataKey::local(vec![37;32]).unwrap()).unwrap().close().unwrap();
    }
    #[test]
    fn health7_torn_confirmation_or_unknown_control_is_rejected(){
        for label in ["missing-confirmation","unknown-control","bad-previous"] {
            let (mut store,s,a,root,ids)=setup(label);let f=fixture();let raw=f["signed"]["grant_file"].as_str().unwrap();let grant=VerifiedHealth7Grant::verify(raw.as_bytes(),&a).unwrap();
            let ctrl=store.health7_prepare_control(&s,&grant,raw,false,&C).unwrap();
            let mut action=s.prepare_profile_action("HEALTH7_INSTALL",canonical::value(&ctrl).unwrap(),&a.profile(),&mut R,&ids,&C).unwrap();
            store.health7_control(&s,&grant,&mut action,&C).unwrap();store.close().unwrap();
            let c=rusqlite::Connection::open(root.join("spaces/compat/space.sqlite3")).unwrap();c.key(None::<&str>,[37u8;32],false).unwrap();
            match label {
                "missing-confirmation"=>{c.execute_batch("DROP TRIGGER immutable_confirmation_DELETE").unwrap();c.execute("DELETE FROM confirmation WHERE request_id=?1",[action.request()]).unwrap();},
                "unknown-control"=>{c.execute("UPDATE job SET payload=json_set(payload,'$.health7.operation','ANY_PROVIDER_CONTROL') WHERE job_id=?1",[action.request()]).unwrap();},
                _=>{c.execute("UPDATE job SET payload=json_set(payload,'$.health7.previous_request',?2) WHERE job_id=?1",rusqlite::params![action.request(),"a".repeat(32)]).unwrap();}
            }
            drop(c);
            let error=Store::open_encrypted(HostStorageScope::connect_synthetic(&root).unwrap(),&root.join("spaces/compat"),&DataKey::local(vec![37;32]).unwrap()).err().unwrap();
            assert_eq!(error.code,"HEALTH7_HISTORY", "{label}");
        }
    }
    use ptds_app::provider_api::{self,Collection,FetchPlan,FetchService,PermissionScope,Transport,PageRequest,Window};
    fn connect_install(store:&mut Store,s:&Session,a:&RuntimeAdmission,ids:&I)->(String,String){
        let request=ids.next().unwrap();let conn=ids.next().unwrap();
        store.connect_token_intent(s,&request,&conn,"1","EXCHANGE","OURA",&C).unwrap();
        store.record_direct_diagnostic(s,&request,ptds_app::connect_contract::OAuthDiagnostic{stage:ptds_app::connect_contract::OAuthStage::TokenResponse,issuer:ptds_app::connect_contract::IssuerClass::OuraMoi,callback_scope:ptds_app::connect_contract::ScopeClass::Missing,token_request_started:Some(true),token_scope:ptds_app::connect_contract::ScopeClass::ExtapiDaily}).unwrap();
        store.provider_token_finish_scope(s,&request,"PUBLISHED",Some("EXPLICIT_EXTAPI_DAILY"),&C).unwrap();
        let f=fixture();let raw=f["signed"]["grant_file"].as_str().unwrap();let grant=VerifiedHealth7Grant::verify(raw.as_bytes(),a).unwrap();
        let ctrl=store.health7_prepare_control(s,&grant,raw,false,&C).unwrap();let mut act=s.prepare_profile_action("HEALTH7_INSTALL",canonical::value(&ctrl).unwrap(),&a.profile(),&mut R,ids,&C).unwrap();
        store.health7_control(s,&grant,&mut act,&C).unwrap();(conn,request)
    }
    fn enable_current_reader(store:&mut Store,s:&Session,base:&RuntimeAdmission,root:&std::path::Path,ids:&I){
        std::fs::write(root.join("release.json"),fixture()["signed"]["base_file"].as_str().unwrap()).unwrap();
        let preview=store.health9_upgrade_preview(s,&C).unwrap();
        let mut action=s.prepare_profile_action("HEALTH7_UPGRADE",preview,&base.profile(),&mut R,ids,&C).unwrap();
        store.health9_upgrade(s,&mut action,&C).unwrap();
    }

    #[test]
    fn independent_app_identity_requires_new_reader() {
        let (mut store, session, base, root, ids)=setup("local-whoop-reader");
        let release=fixture()["signed"]["base_file"].as_str().unwrap().to_owned();
        std::fs::write(root.join("release.json"),release).unwrap();
        let (_,token)=connect_install(&mut store,&session,&base,&ids);
        let preview=store.health9_upgrade_preview(&session,&C).unwrap();
        let mut action=session.prepare_profile_action("HEALTH7_UPGRADE",preview,&base.profile(),&mut R,&ids,&C).unwrap();
        store.health9_upgrade(&session,&mut action,&C).unwrap();
        assert_eq!(store.local_storage_version().unwrap()["schema"],9);
        store.close().unwrap();
        let path=root.join("spaces/compat");
        let open=||Store::open_connect_health(HostStorageScope::connect_synthetic(&root).unwrap().with_runtime(&base,&C).unwrap(),&path,&DataKey::local(vec![37;32]).unwrap(),&base);
        let mut original=open().unwrap();
        let session=original.session(&ids).unwrap();
        assert_eq!(original.request_status(&session,&token,&C.utc()).unwrap()["state"],"PUBLISHED");
        original.close().unwrap();
        // Isolate the one-application invariant without corrupting either row's JSON.
        let db=rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
        db.key(None::<&str>,[37u8;32],false).unwrap();
        db.execute("INSERT INTO connect_app SELECT ?1,'2',json_set(body,'$.app_id',?1,'$.version','2') FROM connect_app",
            [ptds_app::connect_contract::WHOOP_STANDING_APP]).unwrap();
        drop(db);
        assert_eq!(open().err().expect("old reader accepted independent app").code,"CONNECT_INTEGRITY");
        println!("schema9 original Oura token PUBLISHED on reopen; adding independent app identity makes the current reader reject CONNECT_INTEGRITY");
    }
    #[cfg(feature="file-engineering")]
    #[test]
    fn file11_keeps_health9_and_dual10_identity_and_original_control(){
        for want_dual in [false,true]{
            let (mut store,s,base,root,ids)=setup(if want_dual{"file-dual"}else{"file-health"});
            std::fs::write(root.join("release.json"),fixture()["signed"]["base_file"].as_str().unwrap()).unwrap();
            let (_,token)=connect_install(&mut store,&s,&base,&ids);
            let preview=store.health9_upgrade_preview(&s,&C).unwrap();
            let mut action=s.prepare_profile_action("HEALTH7_UPGRADE",preview,&base.profile(),&mut R,&ids,&C).unwrap();store.health9_upgrade(&s,&mut action,&C).unwrap();
            if want_dual{
                let supplement=std::fs::read(std::env::var_os("PTDS_SYNTHETIC_WHOOP_SUPPLEMENT").unwrap()).unwrap();let proof="ab".repeat(32);
                let preview=store.local_whoop_upgrade_preview(&s,&supplement,&proof,&C).unwrap();
                let mut action=s.prepare_profile_action("WHOOP_LOCAL_UPGRADE",preview,&base.profile(),&mut R,&ids,&C).unwrap();store.upgrade_local_whoop(&s,&supplement,&proof,&mut action,&C).unwrap();
            }
            let original=store.request_status(&s,&token,&C.utc()).unwrap();
            let mut action=store.prepare_file_upgrade(&s,&mut R,&ids,&C).unwrap();
            store.upgrade_files(&s,&mut action,&C).unwrap();store.close().unwrap();
            let path=root.join("spaces/compat");let scope=HostStorageScope::connect_synthetic(&root).unwrap().with_runtime(&base,&C).unwrap();
            let mut opened=Store::open_connect_health(scope,&path,&DataKey::local(vec![37;32]).unwrap(),&base).unwrap();let again=opened.session(&ids).unwrap();
            assert!(opened.file_schema_ready().unwrap());assert_eq!(opened.request_status(&again,&token,&C.utc()).unwrap(),original);opened.close().unwrap();
        }
    }
    #[test]
    fn schema10_confirmed_upgrade_preserves_original_receipts() {
        let (mut store,s,base,root,ids)=setup("local-whoop-dual");
        let release=fixture()["signed"]["base_file"].as_str().unwrap().to_owned();
        std::fs::write(root.join("release.json"),release).unwrap();
        let (_,token)=connect_install(&mut store,&s,&base,&ids);
        let preview=store.health9_upgrade_preview(&s,&C).unwrap();
        let mut action=s.prepare_profile_action("HEALTH7_UPGRADE",preview,&base.profile(),&mut R,&ids,&C).unwrap();
        store.health9_upgrade(&s,&mut action,&C).unwrap();
        let original=store.request_status(&s,&token,&C.utc()).unwrap();
        let raw=std::fs::read(std::env::var_os("PTDS_SYNTHETIC_WHOOP_SUPPLEMENT").unwrap()).unwrap();
        let proof="ab".repeat(32);
        assert!(store.local_whoop_upgrade_preview(&s,&raw,&"cd".repeat(32),&C).is_err());
        let scope=store.local_whoop_upgrade_preview(&s,&raw,&proof,&C).unwrap();
        assert_eq!(s.prepare_profile_action("WHOOP_LOCAL_UPGRADE",scope.clone(),&base.profile(),&mut No,&ids,&C).err().unwrap().code,"CANCELLED");
        assert_eq!(store.local_storage_version().unwrap()["schema"],9);
        let path=root.join("spaces/compat");
        let mut confirmed=s.prepare_profile_action("WHOOP_LOCAL_UPGRADE",scope.clone(),&base.profile(),&mut R,&ids,&C).unwrap();
        {
            let db=rusqlite::Connection::open(path.join("space.sqlite3")).unwrap();
            db.key(None::<&str>,[37u8;32],false).unwrap();
            db.execute_batch("CREATE TRIGGER fixture_interrupt BEFORE INSERT ON connect_policy BEGIN SELECT RAISE(ABORT,'FIXTURE_INTERRUPT'); END").unwrap();
            assert!(store.upgrade_local_whoop(&s,&raw,&proof,&mut confirmed,&C).is_err());
            assert_eq!(store.local_storage_version().unwrap()["schema"],9);
            assert_eq!(db.query_row("SELECT count(*) FROM sqlite_schema WHERE name GLOB 'whoop10_*'",[],|r|r.get::<_,i64>(0)).unwrap(),0);
            db.execute_batch("DROP TRIGGER fixture_interrupt").unwrap();
        }
        let scope=store.local_whoop_upgrade_preview(&s,&raw,&proof,&C).unwrap();
        let mut confirmed=s.prepare_profile_action("WHOOP_LOCAL_UPGRADE",scope,&base.profile(),&mut R,&ids,&C).unwrap();
        let upgrade=store.upgrade_local_whoop(&s,&raw,&proof,&mut confirmed,&C).unwrap();
        assert_eq!(upgrade["state"],"COMMITTED");
        let request=confirmed.request().to_owned();
        assert_eq!(store.local_storage_version().unwrap()["contract"],"0.11.0");
        struct LocalClock;
        impl Clock for LocalClock {
            fn millis(&self)->u64{C.millis()} fn utc(&self)->String{C.utc()}
            fn oura_zone(&self)->Result<String>{Ok("Asia/Shanghai".into())}
        }
        struct CycleSleep(ptds_app::connect_contract::whoop_local::LocalWhoopProjection);
        impl Transport for CycleSleep {
            fn uses_whoop_v2(&self)->bool{true}
            fn provider(&self)->&str{"WHOOP"}
            fn local_whoop_projection(&self)->Option<&ptds_app::connect_contract::whoop_local::LocalWhoopProjection>{Some(&self.0)}
            fn page(&mut self,r:PageRequest<'_>,_:&dyn Fn()->bool)->Result<Vec<u8>>{
                let record=match r.collection {
                    Collection::Cycle=>serde_json::json!({"id":25,"user_id":11,"start":"2026-11-12T00:00:00Z","end":null,
                        "updated_at":"2026-11-12T10:00:00Z","timezone_offset":"+08:00","step_count":17}),
                    Collection::Sleep=>serde_json::json!({"id":"11111111-1111-4111-8111-111111111111","user_id":11,"cycle_id":25,
                        "timezone_offset":"+08:00","start":"2026-11-11T23:00:00+08:00","end":"2026-11-12T07:00:00+08:00",
                        "updated_at":"2026-11-12T10:00:00Z","score_state":"SCORED","nap":false,"score":{"stage_summary":{
                            "total_in_bed_time_milli":900000,"total_light_sleep_time_milli":100001,"total_slow_wave_sleep_time_milli":500,"total_rem_sleep_time_milli":500}}}),
                    _=>panic!("unexpected WHOOP collection")
                };
                Ok(serde_json::to_vec(&serde_json::json!({"records":[record],"next_token":null})).unwrap())
            }
        }
        let vendor=ids.next().unwrap();let first=ids.next().unwrap();
        store.connect_token_intent(&s,&first,&vendor,"1","EXCHANGE","WHOOP",&C).unwrap();
        assert!(store.provider_token_finish_scope(&s,&first,"PUBLISHED",Some("EXPLICIT_EXTAPI_DAILY"),&C).is_err());
        store.provider_token_finish_scope(&s,&first,"PUBLISHED",Some("EXPLICIT_WHOOP_CYCLES_SLEEP"),&C).unwrap();
        let control=store.standing_scope_for(&s,"WHOOP",Some((&vendor,"1")),&LocalClock).unwrap();
        let mut start=s.prepare_action("GRANT_START",canonical::value(&control).unwrap(),&mut R,&ids,&C).unwrap();
        store.standing_apply(&s,&mut start,&LocalClock).unwrap();
        let fetch=|store:&Store|{
            let plan=store.standing_plans_for(&s,"WHOOP",&ids,&LocalClock).unwrap().pop().unwrap();
            let access=store.local_whoop_projection(&s,&plan,&LocalClock).unwrap();
            FetchService::default().fetch(plan,&mut CycleSleep(access),&||false).unwrap()
        };
        let initial=fetch(&store);
        store.standing_day_started(&s,initial.plan(),"WHOOP",&LocalClock).unwrap();
        let save=store.standing_publish(&s,&initial,&ids,&LocalClock,&||false).unwrap();
        assert_eq!(save["state"],"COMMITTED");
        assert_eq!(save["receipt"]["observations"].as_array().unwrap().len(),2);
        for (kind,metric) in [(Collection::Cycle,"ACTIVITY.STEPS"),(Collection::Sleep,"SLEEP.PERIOD_DURATION")] {
            let record=&initial.pages().iter().find(|p|p.collection==kind).unwrap().records[0];
            let page=store.day_receipts(&s,"WHOOP",metric,&vendor,&record.vendor_day,0,&LocalClock.utc()).unwrap();
            let row=&page["rows"][0];
            assert_eq!(row["request"],initial.plan().request_id);
            assert_eq!(row["received"],1);
            assert_eq!(row["outcome"],"SAVED");
            assert_eq!(row["originals"],serde_json::json!([initial.plan().request_id]));
            let empty=store.day_receipts(&s,"WHOOP",metric,&vendor,&initial.plan().window.start_day,0,&LocalClock.utc()).unwrap();
            assert_eq!(empty["rows"][0]["outcome"],"VENDOR_EMPTY");
            assert_eq!(empty["rows"][0]["received"],0);
        }
        let old=fetch(&store);
        let rotation=ids.next().unwrap();
        store.connect_token_intent(&s,&rotation,&vendor,"2","REFRESH","WHOOP",&C).unwrap();
        store.provider_token_finish_scope(&s,&rotation,"PUBLISHED",Some("EXPLICIT_WHOOP_CYCLES_SLEEP"),&C).unwrap();
        assert!(store.standing_publish(&s,&old,&ids,&LocalClock,&||false).is_err());
        let next=fetch(&store);
        assert_eq!(next.plan().connection_generation,"2");
        assert_eq!(store.standing_publish(&s,&next,&ids,&LocalClock,&||false).unwrap()["state"],"UNCHANGED");
        let stop=store.standing_scope_for(&s,"WHOOP",None,&LocalClock).unwrap();
        let mut action=s.prepare_action("GRANT_REVOKE",canonical::value(&stop).unwrap(),&mut R,&ids,&C).unwrap();
        store.standing_apply(&s,&mut action,&LocalClock).unwrap();
        assert_eq!(store.standing_publish(&s,&next,&ids,&LocalClock,&||false).unwrap_err().code,"STANDING_STOPPED");
        assert_eq!(store.standing_state_for(&s,"OURA",&C.utc()).unwrap()["save_request"],serde_json::Value::Null);

        store.close().unwrap();
        let dbkey=||DataKey::local(vec![37;32]).unwrap();
        let host=||HostStorageScope::connect_synthetic(&root).unwrap();
        let before=logical(&root);
        assert_eq!(Store::open_encrypted(host(),&path,&dbkey()).err().unwrap().code,"UNSUPPORTED_SCHEMA");
        assert_eq!(logical(&root),before);
        let mut store=Store::open_connect_health(host().with_runtime(&base,&C).unwrap(),&path,&dbkey(),&base).unwrap();
        let s=store.session(&ids).unwrap();
        assert_eq!(store.request_status(&s,&token,&C.utc()).unwrap(),original);
        assert_eq!(store.request_status(&s,&request,&C.utc()).unwrap(),upgrade);
        assert_eq!(store.request_status(&s,&initial.plan().request_id,&C.utc()).unwrap(),save);
        assert_eq!(store.request_status(&s,&rotation,&C.utc()).unwrap()["state"],"PUBLISHED");
        assert_eq!(store.standing_state_for(&s,"WHOOP",&C.utc()).unwrap()["enabled"],false);
        println!("Synthetic SQLCipher v10 Oura PUBLISHED retained, WHOOP cycle and sleep save COMMITTED, original save reopened after rotation, stopped late write rejected.");
        store.close().unwrap();
    }

    fn plan(s:&Session,a:&RuntimeAdmission,conn:&str,ids:&I)->FetchPlan{FetchPlan{context:s.context().unwrap().clone(),connection_id:conn.into(),connection_generation:"1".into(),request_id:ids.next().unwrap(),permission_id:"0".repeat(32),permission_revision:"1".into(),window:Window{start_day:"2026-11-06".into(),end_day:"2026-11-12".into(),last_completed_vendor_day:"2026-11-12".into()},nature:"SYNTHETIC".into(),admission_digest:Some(a.profile().digest().unwrap())}}
    struct Pages{steps:u64,calls:usize,fail_sleep:bool}
    impl Transport for Pages{
        fn page(&mut self,r:PageRequest<'_>,_:&dyn Fn()->bool)->Result<Vec<u8>>{self.calls+=1;if self.fail_sleep && r.collection==Collection::Sleep{return Err(ptds_app::Error::new("HTTP_TRANSPORT"));}
            Ok(serde_json::to_vec(&match r.collection {
                Collection::Cycle=>return Err(ptds_app::Error::new("UNEXPECTED_COLLECTION")),
                Collection::DailyActivity=>serde_json::json!({"data":[{"id":"HEALTH7_CHECK_SENTINEL_ACTIVITY","day":"2026-11-12","steps":self.steps,"timestamp":"2026-11-12T23:00:00+09:00"}],"next_token":null}),
                Collection::Sleep=>serde_json::json!({"data":[{"id":"HEALTH7_CHECK_SENTINEL_SLEEP","day":"2026-11-12","total_sleep_duration":23711,"bedtime_start":"2026-11-11T23:00:00-08:00","bedtime_end":"2026-11-12T07:00:00-08:00","type":"long_sleep"}],"next_token":null})}).unwrap())}
    }
    fn check(store:&mut Store,s:&Session,a:&RuntimeAdmission,conn:&str,ids:&I,pages:&mut impl Transport)->(FetchPlan,Result<serde_json::Value>){
        store.invalidate_checks(s,&C.utc()).unwrap();let mut p=plan(s,a,conn,ids);
        let binding=store.health7_binding(s,conn,"1",ptds_app::provider_admission::Operation::ConformityCheck,&C).unwrap();
        let mut action=s.prepare_profile_action("PROVIDER_CHECK",serde_json::json!({"plan":p.check_scope(),"health7":binding}),&a.profile(),&mut R,ids,&C).unwrap();p.request_id=action.request().into();
        let access=store.health7_begin_check(s,&p,&mut action,&C).unwrap();assert!(access.current(&C).is_ok());
        let result=FetchService::default().fetch_health7(p.clone(),pages,&||false);
        let result=store.health7_finish_check(s,&access,result,&C);assert_eq!(access.current(&C).unwrap_err().code,"HEALTH7_ACCESS_EXPIRED");(p,result)
    }
    fn save_action(s:&Session,a:&RuntimeAdmission,conn:&str,ids:&I)->(FetchPlan,ptds_app::access::Action){
        let mut p=plan(s,a,conn,ids);
        let scope=PermissionScope{context:p.context.clone(),connection_id:conn.into(),connection_generation:"1".into(),window:p.window.clone(),duration_ms:"600000".into(),max_records:provider_api::MAX_RECORDS.to_string(),max_raw_bytes:provider_api::MAX_TOTAL_BYTES.to_string(),nature:p.nature.clone(),admission_digest:p.admission_digest.clone(),preserve_projected_response:true,purpose:"LOCAL_SYNTHETIC_PROVIDER_INGEST".into()};
        let action=s.prepare_action("GRANT_START",canonical::value(&scope).unwrap(),&mut R,ids,&C).unwrap();p.permission_id=action.request().into();(p,action)
    }
    #[test]
    fn health7_check_zero_body_atomic_save_duplicate_revision_and_offline_reopen(){
        let (mut store,s,a,root,ids)=setup("vertical");let (conn,token)=connect_install(&mut store,&s,&a,&ids);
        enable_current_reader(&mut store,&s,&a,&root,&ids);
        let mut pages=Pages{steps:987654321,calls:0,fail_sleep:false};let (cp,result)=check(&mut store,&s,&a,&conn,&ids,&mut pages);assert_eq!(pages.calls,2);let checked=result.unwrap();assert_eq!(checked["state"],"COMMITTED");assert!(checked.get("records").is_none());
        // A separate SQLCipher reader sees committed WAL logic before closing the writer.
        assert!(root.join("spaces/compat/space.sqlite3-wal").is_file());
        let all=format!("{:?}",logical(&root));for sentinel in ["HEALTH7_CHECK_SENTINEL_ACTIVITY","HEALTH7_CHECK_SENTINEL_SLEEP","987654321","23711"]{assert!(!all.contains(sentinel),"CHECK body persisted: {sentinel}");}
        for table in ["source","observation","provider_page","provider_receipt"]{assert!(logical(&root).iter().find(|(name,_)|name==table).unwrap().1.is_empty());}
        let mut receipts=Vec::new();
        for (index,value) in [37,37,38,37].into_iter().enumerate(){
            if index>0 {check(&mut store,&s,&a,&conn,&ids,&mut pages).1.unwrap();}
            let (p,mut action)=save_action(&s,&a,&conn,&ids);let access=store.health7_begin_save(&s,&p,&mut action,&C).unwrap();
            pages.steps=value;let w=FetchService::default().fetch_health7(p.clone(),&mut pages,&||false).unwrap();
            let committed=store.provider_commit(&s,&w,&ids,&C,&||false).unwrap();assert_eq!(committed["state"],"COMMITTED");assert_eq!(committed["kind"],"PROVIDER_SYNC");
            assert_eq!(store.request_status(&s,&p.request_id,&C.utc()).unwrap(),committed);assert_eq!(access.current(&C).unwrap_err().code,"HEALTH7_ACCESS_EXPIRED");
            assert_eq!(committed["receipt"]["observations"].as_array().unwrap().len(),if index==0 {2}else if index==1 {0}else{1});receipts.push((p.request_id,committed));
        }
        let rows=logical(&root);assert_eq!(rows.iter().find(|(n,_)|n=="observation").unwrap().1.len(),4);assert!(!format!("{:?}",rows).contains("987654321"));
        let tp=store.request_status(&s,&token,&C.utc()).unwrap();assert_eq!(tp["state"],"PUBLISHED");assert_eq!(tp["kind"],"PROVIDER_TOKEN");assert_ne!(cp.request_id,token);store.close().unwrap();
        let mut store=Store::open_connect_health(HostStorageScope::connect_synthetic(&root).unwrap().with_runtime(&a,&C).unwrap(),&root.join("spaces/compat"),&DataKey::local(vec![37;32]).unwrap(),&a).unwrap();let s=store.session(&ids).unwrap();store.activate_connect(&s,&a,&C).unwrap();
        for (id,receipt) in receipts {assert_eq!(store.request_status(&s,&id,&C.utc()).unwrap(),receipt);}
        assert_eq!(store.request_status(&s,&token,&C.utc()).unwrap(),tp);
        let (p,mut action)=save_action(&s,&a,&conn,&ids);assert_eq!(store.health7_begin_save(&s,&p,&mut action,&C).err().unwrap().code,"CHECK_REQUIRED");store.close().unwrap();
    }
    struct Later(u64);impl Clock for Later{fn millis(&self)->u64{self.0}fn utc(&self)->String{C.utc()}}
    #[test]
    fn health7_failed_new_check_expiry_cancel_and_partial_window_do_not_save(){
        let (mut store,s,a,root,ids)=setup("failed-check");let (conn,_)=connect_install(&mut store,&s,&a,&ids);
        let mut pages=Pages{steps:44,calls:0,fail_sleep:false};check(&mut store,&s,&a,&conn,&ids,&mut pages).1.unwrap();
        let (p,mut action)=save_action(&s,&a,&conn,&ids);assert_eq!(store.health7_begin_save(&s,&p,&mut action,&Later(600100)).err().unwrap().code,"HEALTH7_ACCESS_EXPIRED");
        pages.fail_sleep=true;let (failed,result)=check(&mut store,&s,&a,&conn,&ids,&mut pages);assert_eq!(result.unwrap_err().code,"HTTP_TRANSPORT");
        let status=store.request_status(&s,&failed.request_id,&C.utc()).unwrap();assert_eq!(status["state"],"FAILED");assert!(status.get("records").is_none());
        let (p,mut action)=save_action(&s,&a,&conn,&ids);assert_eq!(store.health7_begin_save(&s,&p,&mut action,&C).err().unwrap().code,"CHECK_REQUIRED");
        pages.fail_sleep=false;check(&mut store,&s,&a,&conn,&ids,&mut pages).1.unwrap();let (p,mut action)=save_action(&s,&a,&conn,&ids);let access=store.health7_begin_save(&s,&p,&mut action,&C).unwrap();
        pages.fail_sleep=true;assert!(FetchService::default().fetch_health7(p.clone(),&mut pages,&||false).is_err());store.provider_end(&s,&p.request_id,"FAILED",&C).unwrap();store.invalidate_checks(&s,&C.utc()).unwrap();assert!(access.current(&C).is_err());
        for table in ["source","observation","provider_page","provider_receipt"]{assert!(logical(&root).iter().find(|(name,_)|name==table).unwrap().1.is_empty());}
        assert_eq!(store.request_status(&s,&p.request_id,&C.utc()).unwrap()["state"],"FAILED");store.close().unwrap();
        let mut store=Store::open_encrypted(HostStorageScope::connect_synthetic(&root).unwrap(),&root.join("spaces/compat"),&DataKey::local(vec![37;32]).unwrap()).unwrap();let s=store.session(&ids).unwrap();
        assert_eq!(store.request_status(&s,&failed.request_id,&C.utc()).unwrap(),status);store.close().unwrap();
    }

    fn inject(root:&std::path::Path,sql:&str){let db=rusqlite::Connection::open(root.join("spaces/compat/space.sqlite3")).unwrap();db.key(None::<&str>,[37u8;32],false).unwrap();db.execute_batch(sql).unwrap();}
    #[test]
    fn health7_atomic_faults_read_audit_unknown_and_original_save_recovery(){
        for (name,target,condition) in [("source","source",""),("last-row","observation","WHEN NEW.record_ordinal=1 AND (SELECT count(*) FROM observation)>0"),("receipt","provider_receipt",""),("audit","access_event","WHEN NEW.operation='PROVIDER_COMMIT'")] {
            let (mut store,s,a,root,ids)=setup(name);let (conn,_)=connect_install(&mut store,&s,&a,&ids);let mut pages=Pages{steps:44,calls:0,fail_sleep:false};check(&mut store,&s,&a,&conn,&ids,&mut pages).1.unwrap();
            let(p,mut action)=save_action(&s,&a,&conn,&ids);store.health7_begin_save(&s,&p,&mut action,&C).unwrap();let w=FetchService::default().fetch_health7(p.clone(),&mut pages,&||false).unwrap();
            inject(&root,&format!("CREATE TRIGGER health7_fault BEFORE INSERT ON {target} {condition} BEGIN SELECT RAISE(ABORT,'SYNTHETIC_FAULT'); END;"));
            assert!(store.provider_commit(&s,&w,&ids,&C,&||false).is_err(),"{name}");inject(&root,"DROP TRIGGER health7_fault;");
            for table in ["source","observation","provider_page","provider_receipt"]{assert!(logical(&root).iter().find(|(n,_)|n==table).unwrap().1.is_empty(),"{name} {table}");}
            assert_ne!(store.request_status(&s,&p.request_id,&C.utc()).unwrap()["state"],"COMMITTED");store.close().unwrap();
        }
        let(mut store,s,a,root,ids)=setup("read-unknown");let(conn,token)=connect_install(&mut store,&s,&a,&ids);let mut pages=Pages{steps:44,calls:0,fail_sleep:false};let(cp,_)=check(&mut store,&s,&a,&conn,&ids,&mut pages);
        let(p,mut action)=save_action(&s,&a,&conn,&ids);store.health7_begin_save(&s,&p,&mut action,&C).unwrap();let w=FetchService::default().fetch_health7(p.clone(),&mut pages,&||false).unwrap();let committed=store.provider_commit(&s,&w,&ids,&C,&||false).unwrap();
        inject(&root,"CREATE TRIGGER health7_fault BEFORE INSERT ON access_event BEGIN SELECT RAISE(ABORT,'SYNTHETIC_AUDIT_FAILURE'); END;");
        assert_eq!(store.request_status(&s,&p.request_id,&C.utc()).unwrap_err().code,"AUDIT_UNAVAILABLE");inject(&root,"DROP TRIGGER health7_fault;");
        assert_eq!(store.request_status(&s,&p.request_id,&C.utc()).unwrap(),committed);
        assert_eq!(store.request_status(&s,&token,&C.utc()).unwrap()["kind"],"PROVIDER_TOKEN");assert_eq!(store.request_status(&s,&cp.request_id,&C.utc()).unwrap()["kind"],"PROVIDER_CHECK");
        assert!(store.health7_latest(&s,"PROVIDER_TOKEN",None,&C.utc()).is_err());store.close().unwrap();
    }
    #[test]
    fn health7_early_failure_revocation_and_late_results_are_not_authority(){
        let(mut store,s,a,root,ids)=setup("revocation");let(conn,_)=connect_install(&mut store,&s,&a,&ids);
        enable_current_reader(&mut store,&s,&a,&root,&ids);let mut pages=Pages{steps:44,calls:0,fail_sleep:false};check(&mut store,&s,&a,&conn,&ids,&mut pages).1.unwrap();
        let mut bad=plan(&s,&a,&conn,&ids);bad.window.start_day="2026-11-01".into();let binding=store.health7_binding(&s,&conn,"1",ptds_app::provider_admission::Operation::ConformityCheck,&C).unwrap();
        let mut action=s.prepare_profile_action("PROVIDER_CHECK",serde_json::json!({"plan":bad.check_scope(),"health7":binding}),&a.profile(),&mut R,&ids,&C).unwrap();bad.request_id=action.request().into();assert!(store.health7_begin_check(&s,&bad,&mut action,&C).is_err());
        let(p,mut save)=save_action(&s,&a,&conn,&ids);assert!(store.health7_begin_save(&s,&p,&mut save,&C).is_err());
        check(&mut store,&s,&a,&conn,&ids,&mut pages).1.unwrap();let(mut p,save)=save_action(&s,&a,&conn,&ids);let mut save=s.prepare_action("GRANT_START",save.payload().clone(),&mut R,&ids,&Later(600099)).unwrap();p.permission_id=save.request().into();let access=store.health7_begin_save(&s,&p,&mut save,&Later(600099)).unwrap();
        assert!(access.current(&Later(600100)).is_err());store.invalidate_checks(&s,&C.utc()).unwrap();
        check(&mut store,&s,&a,&conn,&ids,&mut pages).1.unwrap();let(p,mut save)=save_action(&s,&a,&conn,&ids);let access=store.health7_begin_save(&s,&p,&mut save,&C).unwrap();let w=FetchService::default().fetch_health7(p.clone(),&mut pages,&||false).unwrap();
        let f=fixture();let raw=f["signed"]["grant_file"].as_str().unwrap();let g=VerifiedHealth7Grant::verify(raw.as_bytes(),&a).unwrap();let ctrl=store.health7_prepare_control(&s,&g,raw,true,&C).unwrap();let mut action=s.prepare_profile_action("HEALTH7_WITHDRAW",canonical::value(&ctrl).unwrap(),&a.profile(),&mut R,&ids,&C).unwrap();store.health7_control(&s,&g,&mut action,&C).unwrap();
        assert!(store.require_health7_access(&s,&access,&C).is_err());assert!(store.provider_commit(&s,&w,&ids,&C,&||false).is_err());
        assert!(logical(&root).iter().find(|(n,_)|n=="observation").unwrap().1.is_empty());store.close().unwrap();
    }

    struct Sparse(Option<Collection>);
    #[test]
    fn daily_reconciliation_oura_empty_and_zero_use_separate_collections() {
        let (mut store,s,a,root,ids)=setup("oura-day-receipt");
        let (conn,_)=connect_install(&mut store,&s,&a,&ids);
        enable_current_reader(&mut store,&s,&a,&root,&ids);
        let mut pages=Sparse(Some(Collection::DailyActivity));
        check(&mut store,&s,&a,&conn,&ids,&mut pages).1.unwrap();
        let (p,mut action)=save_action(&s,&a,&conn,&ids);
        store.health7_begin_save(&s,&p,&mut action,&C).unwrap();
        let w=FetchService::default().fetch_health7(p.clone(),&mut pages,&||false).unwrap();
        store.provider_commit(&s,&w,&ids,&C,&||false).unwrap();
        for (metric,outcome,received) in [("ACTIVITY.STEPS","SAVED",1),("SLEEP.PERIOD_DURATION","VENDOR_EMPTY",0)] {
            let h=store.day_receipts(&s,"OURA",metric,&conn,"2026-11-12",0,&C.utc()).unwrap();
            let row=&h["rows"][0];
            assert_eq!(row["request"],p.request_id);
            assert_eq!(row["received"],received);
            assert_eq!(row["outcome"],outcome);
            if received==1 { assert_eq!(row["originals"],serde_json::json!([p.request_id])); }
        }
        let no_history=store.day_receipts(&s,"OURA","ACTIVITY.STEPS",&conn,"2026-11-28",0,&C.utc()).unwrap();
        assert_eq!(no_history["rows"],serde_json::json!([]));
        store.close().unwrap();
    }
    impl Transport for Sparse {fn page(&mut self,r:PageRequest<'_>,cancel:&dyn Fn()->bool)->Result<Vec<u8>> {
        if self.0!=Some(r.collection) {return Ok(br#"{"data":[],"next_token":null}"#.to_vec());}
        Pages{steps:0,calls:0,fail_sleep:false}.page(r,cancel)
    }}
    #[test]
    fn health7_empty_and_single_collection_keep_complete_receipts(){
        for (name,collection,n) in [("empty",None,0),("only-activity",Some(Collection::DailyActivity),1),("only-sleep",Some(Collection::Sleep),1)] {
            let(mut store,s,a,root,ids)=setup(name);let(conn,_)=connect_install(&mut store,&s,&a,&ids);let mut pages=Sparse(collection);
            check(&mut store,&s,&a,&conn,&ids,&mut pages).1.unwrap();let(p,mut action)=save_action(&s,&a,&conn,&ids);store.health7_begin_save(&s,&p,&mut action,&C).unwrap();
            let w=FetchService::default().fetch_health7(p.clone(),&mut pages,&||false).unwrap();let saved=store.provider_commit(&s,&w,&ids,&C,&||false).unwrap();
            assert_eq!(saved["receipt"]["record_count"],n.to_string());assert_eq!(saved["receipt"]["sources"].as_array().unwrap().len(),2);assert_eq!(saved["receipt"]["observations"].as_array().unwrap().len(),n);
            store.close().unwrap();let mut store=Store::open_encrypted(HostStorageScope::connect_synthetic(&root).unwrap(),&root.join("spaces/compat"),&DataKey::local(vec![37;32]).unwrap()).unwrap();let s=store.session(&ids).unwrap();
            assert_eq!(store.request_status(&s,&p.request_id,&C.utc()).unwrap(),saved);store.close().unwrap();
        }
    }
    struct Backwards;impl Clock for Backwards{fn millis(&self)->u64{101}fn utc(&self)->String{"2026-11-12T23:59:59Z".into()}}
    #[test]
    fn health7_wall_clock_rollback_cannot_reuse_check(){
        let(mut store,s,a,_root,ids)=setup("clock-rollback");let(conn,_)=connect_install(&mut store,&s,&a,&ids);let mut pages=Pages{steps:0,calls:0,fail_sleep:false};check(&mut store,&s,&a,&conn,&ids,&mut pages).1.unwrap();
        let(mut p,action)=save_action(&s,&a,&conn,&ids);let mut action=s.prepare_action("GRANT_START",action.payload().clone(),&mut R,&ids,&Backwards).unwrap();p.permission_id=action.request().into();
        assert_eq!(store.health7_begin_save(&s,&p,&mut action,&Backwards).err().unwrap().code,"HEALTH7_ACCESS_EXPIRED");store.close().unwrap();
    }
    #[test]
    fn health7_capacity_failure_rolls_back_without_losing_original_requests(){
        let(mut store,s,a,root,ids)=setup("capacity-bound");let(conn,token)=connect_install(&mut store,&s,&a,&ids);let mut pages=Pages{steps:5,calls:0,fail_sleep:false};check(&mut store,&s,&a,&conn,&ids,&mut pages).1.unwrap();
        let(p,mut action)=save_action(&s,&a,&conn,&ids);store.health7_begin_save(&s,&p,&mut action,&C).unwrap();let w=FetchService::default().fetch_health7(p.clone(),&mut pages,&||false).unwrap();
        inject(&root,"CREATE TRIGGER health7_capacity AFTER INSERT ON source BEGIN UPDATE space SET metadata_bound=530000000; END;");
        assert_eq!(store.provider_commit(&s,&w,&ids,&C,&||false).unwrap_err().code,"SPACE_CAPACITY_RESERVED_FOR_EXPORT");inject(&root,"DROP TRIGGER health7_capacity;");
        for table in ["source","observation","provider_page","provider_receipt"]{assert!(logical(&root).iter().find(|(n,_)|n==table).unwrap().1.is_empty());}
        assert_ne!(store.request_status(&s,&p.request_id,&C.utc()).unwrap()["state"],"COMMITTED");assert_eq!(store.request_status(&s,&token,&C.utc()).unwrap()["state"],"PUBLISHED");store.close().unwrap();
    }
    #[test] #[ignore]
    fn health7_check_crash_child(){
        assert_eq!(std::env::var("PTDS_HEALTH7_CRASH_CHILD").unwrap(),"YES");
        let(mut store,s,a,_,ids)=setup("controlled-process-exit");let(conn,_)=connect_install(&mut store,&s,&a,&ids);let mut p=plan(&s,&a,&conn,&ids);
        let b=store.health7_binding(&s,&conn,"1",ptds_app::provider_admission::Operation::ConformityCheck,&C).unwrap();let mut action=s.prepare_profile_action("PROVIDER_CHECK",serde_json::json!({"plan":p.check_scope(),"health7":b}),&a.profile(),&mut R,&ids,&C).unwrap();p.request_id=action.request().into();
        let _access=store.health7_begin_check(&s,&p,&mut action,&C).unwrap();let _w=FetchService::default().fetch_health7(p,&mut Pages{steps:987654321,calls:0,fail_sleep:false},&||false).unwrap();
        // Deliberate test-process exit: no Store::close, no Rust destructors, body only in memory.
        std::process::exit(0);
    }
    #[test]
    fn health7_check_process_exit_has_no_body_and_no_restored_authority(){
        let result=std::process::Command::new(std::env::current_exe().unwrap()).args(["health7::health7_check_crash_child","--exact","--ignored","--test-threads=1"]).env("PTDS_HEALTH7_CRASH_CHILD","YES").output().unwrap();assert!(result.status.success());
        let root=PathBuf::from(std::env::var_os("PTDS_TEST_ROOT").unwrap()).join("controlled-process-exit");let all=format!("{:?}",logical(&root));for sentinel in ["HEALTH7_CHECK_SENTINEL_ACTIVITY","HEALTH7_CHECK_SENTINEL_SLEEP","987654321","23711"]{assert!(!all.contains(sentinel));}
        let mut store=Store::open_encrypted(HostStorageScope::connect_synthetic(&root).unwrap(),&root.join("spaces/compat"),&DataKey::local(vec![37;32]).unwrap()).unwrap();let ids=I(AtomicU64::new(10000));let s=store.session(&ids).unwrap();let q=store.health7_latest(&s,"PROVIDER_CHECK",None,&C.utc()).unwrap().unwrap();assert_ne!(q["state"],"COMMITTED");assert!(store.require_health_credential(&s,&C).is_err());store.close().unwrap();
    }

    struct DistinctPages{late:bool}
    impl Transport for DistinctPages {fn page(&mut self,r:PageRequest<'_>,cancel:&dyn Fn()->bool)->Result<Vec<u8>>{
        let raw=Pages{steps:0,calls:0,fail_sleep:false}.page(PageRequest{plan:r.plan,collection:r.collection,next_token:r.next_token,fields:r.fields,max_bytes:r.max_bytes},cancel)?;
        let mut v:serde_json::Value=serde_json::from_slice(&raw).unwrap();let original=v["data"][0].clone();let mut second=original.clone();second["id"]=serde_json::json!("different-id-same-value");v["data"].as_array_mut().unwrap().push(second);
        if self.late && r.collection==Collection::DailyActivity {let mut late=original;late["id"]=serde_json::json!("late-overlap-record");v["data"].as_array_mut().unwrap().push(late);}
        Ok(serde_json::to_vec(&v).unwrap())
    }}
    #[test]
    fn health7_same_values_distinct_sources_and_late_overlap_history(){
        let(mut store,s,a,_root,ids)=setup("distinct-sources");let(conn,_)=connect_install(&mut store,&s,&a,&ids);let mut pages=DistinctPages{late:false};
        for (late,expected) in [(false,4),(false,0),(true,1)] {
            pages.late=late;check(&mut store,&s,&a,&conn,&ids,&mut pages).1.unwrap();let(p,mut action)=save_action(&s,&a,&conn,&ids);store.health7_begin_save(&s,&p,&mut action,&C).unwrap();let w=FetchService::default().fetch_health7(p.clone(),&mut pages,&||false).unwrap();
            let saved=store.provider_commit(&s,&w,&ids,&C,&||false).unwrap();assert_eq!(saved["receipt"]["observations"].as_array().unwrap().len(),expected);
        }
        let token=ids.next().unwrap();let conn2=ids.next().unwrap();store.connect_token_intent(&s,&token,&conn2,"1","EXCHANGE","OURA",&C).unwrap();
        store.record_direct_diagnostic(&s,&token,ptds_app::connect_contract::OAuthDiagnostic{stage:ptds_app::connect_contract::OAuthStage::TokenResponse,issuer:ptds_app::connect_contract::IssuerClass::OuraMoi,callback_scope:ptds_app::connect_contract::ScopeClass::Missing,token_request_started:Some(true),token_scope:ptds_app::connect_contract::ScopeClass::ExtapiDaily}).unwrap();store.provider_token_finish_scope(&s,&token,"PUBLISHED",Some("EXPLICIT_EXTAPI_DAILY"),&C).unwrap();
        check(&mut store,&s,&a,&conn2,&ids,&mut pages).1.unwrap();let(p,mut action)=save_action(&s,&a,&conn2,&ids);store.health7_begin_save(&s,&p,&mut action,&C).unwrap();let w=FetchService::default().fetch_health7(p.clone(),&mut pages,&||false).unwrap();let saved=store.provider_commit(&s,&w,&ids,&C,&||false).unwrap();assert_eq!(saved["receipt"]["observations"].as_array().unwrap().len(),5);store.close().unwrap();
    }

    #[test]
    fn health7_installed_grant_does_not_open_maintenance_exports(){
        let(mut store,s,a,root,ids)=setup("carry-denied");let(conn,_)=connect_install(&mut store,&s,&a,&ids);let mut pages=Pages{steps:5,calls:0,fail_sleep:false};check(&mut store,&s,&a,&conn,&ids,&mut pages).1.unwrap();let(p,mut action)=save_action(&s,&a,&conn,&ids);store.health7_begin_save(&s,&p,&mut action,&C).unwrap();let w=FetchService::default().fetch_health7(p.clone(),&mut pages,&||false).unwrap();store.provider_commit(&s,&w,&ids,&C,&||false).unwrap();
        for op in ["EXPORT_JSON","EXPORT_CSV","BACKUP"] {
            let category=if op=="BACKUP"{"backups"}else{"exports"};let target=root.join(category).join(op);
            let mut action=s.prepare_action(op,serde_json::json!({"scope":"COMPLETE_SPACE","target":target,"data_revision":store.revision_for_confirmation().unwrap(),"history_revision":store.history_for_confirmation().unwrap()}),&mut R,&ids,&C).unwrap();
            assert_eq!(store.begin_maintenance(&s,&mut action,&C).err().unwrap().code,"ASSET_CAPABILITY_NOT_ADMITTED");assert!(!target.exists());
        }
        assert_eq!(std::fs::read_dir(root.join("exports")).unwrap().count(),0);assert_eq!(std::fs::read_dir(root.join("backups")).unwrap().count(),0);assert_eq!(store.request_status(&s,&p.request_id,&C.utc()).unwrap()["state"],"COMMITTED");store.close().unwrap();
    }

}
