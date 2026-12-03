use ptds_app::{
    Result, canonical,
    commands::{PreparedSave, Session},
    compute, csv_input,
    ports::{Clock, Ids, Review, ReviewKind},
};
use ptds_sqlite::{HostStorageScope, Store, SyntheticSlice};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
static N: AtomicU64 = AtomicU64::new(0);
struct Seq(Cell<u64>);
impl Ids for Seq {
    fn next(&self) -> Result<String> {
        let n = self.0.get() + 1;
        self.0.set(n);
        Ok(format!("{n:032x}"))
    }
}
struct C(Cell<u64>);
impl Clock for C {
    fn millis(&self) -> u64 {
        self.0.get()
    }
    fn utc(&self) -> String {
        "2026-11-11T00:00:00Z".into()
    }
}
struct ReviewOk;
impl Review for ReviewOk {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Ok(ReviewKind::Engineering)
    }
}
fn scope() -> HostStorageScope {
    let s = HostStorageScope::synthetic(SyntheticSlice::A).unwrap();
    for d in ["spaces", "exports", "backups", "fixtures"] {
        fs::create_dir_all(s.root().join(d)).unwrap();
    }
    s
}
fn label(prefix: &str) -> String {
    format!(
        "{prefix}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    )
}
fn fixture() -> (Store, Session, Seq, C, PathBuf) {
    let s = scope();
    let p = s.target("spaces", &label("test")).unwrap();
    let ids = Seq(Cell::new(0));
    let mut st = Store::create(s, &p, &ids).unwrap();
    let session = st.session(&ids).unwrap();
    (st, session, ids, C(Cell::new(1)), p)
}
fn csv(value: &str) -> Vec<u8> {
    format!(
        "{}\nEXAMPLE.DURATION,EXACT,{value},ms,UNKNOWN,,,,SYNTHETIC,UNASSESSED,,\n",
        csv_input::HEADER.join(",")
    )
    .into_bytes()
}
fn prepared(s: &mut Session, ids: &Seq, c: &C, value: &str) -> PreparedSave {
    let id = s.preview(csv(value), ids, c, &|| false).unwrap();
    let dto = s.begin_review(&id, ids, c).unwrap();
    s.respond_review(dto.response, ReviewKind::Engineering, c)
        .unwrap()
}
fn raw(p: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(p.join("space.sqlite3")).unwrap()
}
fn scalar(p: &Path, sql: &str) -> i64 {
    raw(p).query_row(sql, [], |r| r.get(0)).unwrap()
}
fn maintenance(
    st: &mut Store,
    s: &Session,
    ids: &Seq,
    c: &C,
    kind: &str,
) -> (ptds_sqlite::Maintenance, PathBuf) {
    let cat = if kind == "BACKUP" {
        "backups"
    } else {
        "exports"
    };
    let target = st.scope().target(cat, &label("package")).unwrap();
    let mut a=s.prepare_action(kind,json!({"scope":"COMPLETE_SPACE","data_revision":st.revision_for_confirmation().unwrap(),"history_revision":st.history_for_confirmation().unwrap(),"target":target.to_str().unwrap()}),&mut ReviewOk,ids,c).unwrap();
    (st.begin_maintenance(s, &mut a, c).unwrap(), target)
}
#[test]
fn atomic_save_retry_independent_occurrences_and_audit_failure() {
    let (mut st, mut s, ids, c, p) = fixture();
    let mut a = prepared(&mut s, &ids, &c, "1500");
    assert_eq!(
        st.request_status(&s, a.request(), &c.utc()).unwrap()["durability"],
        "VOLATILE"
    );
    let r = st.save(&s, &mut a, &c, &|| false).unwrap();
    assert_eq!(st.save(&s, &mut a, &c, &|| false).unwrap(), r);
    let mut b = prepared(&mut s, &ids, &c, "1500");
    let r2 = st.save(&s, &mut b, &c, &|| false).unwrap();
    assert_ne!(r.source_id, r2.source_id);
    assert_eq!(scalar(&p, "SELECT count(*) FROM observation"), 2);
    assert_eq!(
        st.request_status(&s, &r.request_id, &c.utc()).unwrap()["state"],
        "COMMITTED"
    );
    raw(&p).execute_batch("CREATE TRIGGER deny_audit BEFORE INSERT ON access_event BEGIN SELECT RAISE(ABORT,'INJECT_AUDIT'); END;").unwrap();
    assert_eq!(
        st.page(&s, 0, &c.utc()).unwrap_err().code,
        "AUDIT_UNAVAILABLE"
    );
    assert_eq!(
        st.request_status(&s, &r.request_id, &c.utc())
            .unwrap_err()
            .code,
        "AUDIT_UNAVAILABLE"
    );
    st.close().unwrap();
}
#[test]
fn failure_before_receipt_rolls_back_whole_package() {
    let (mut st, mut s, ids, c, p) = fixture();
    let mut a = prepared(&mut s, &ids, &c, "1500");
    raw(&p).execute_batch("CREATE TRIGGER fail_receipt BEFORE INSERT ON receipt BEGIN SELECT RAISE(ABORT,'INJECT_RECEIPT'); END;").unwrap();
    assert!(st.save(&s, &mut a, &c, &|| false).is_err());
    for table in ["source", "observation", "confirmation", "receipt"] {
        assert_eq!(scalar(&p, &format!("SELECT count(*) FROM {table}")), 0)
    }
    assert_eq!(scalar(&p, "SELECT data_revision FROM space"), 0);
    st.close().unwrap();
}
#[test]
fn old_calculation_and_old_confirmation_cannot_overwrite() {
    let (mut st, mut s, ids, c, p) = fixture();
    let mut a = prepared(&mut s, &ids, &c, "1500");
    st.save(&s, &mut a, &c, &|| false).unwrap();
    let snap = st.capture(&s, None, &ids, &c).unwrap();
    let run = compute::calculate(&snap, &|| false).unwrap();
    let mut b = prepared(&mut s, &ids, &c, "1600");
    st.save(&s, &mut b, &c, &|| false).unwrap();
    assert_eq!(
        st.publish(&s, &snap, run, &|| false).unwrap().status,
        "STALE"
    );
    assert!(st.result_page(&s, 0, &c.utc()).unwrap().is_null());
    st.close().unwrap();
    let mut reopened = Store::open(scope(), &p).unwrap();
    assert!(reopened.save(&s, &mut b, &c, &|| false).is_err());
    let s2 = reopened.session(&ids).unwrap();
    assert_eq!(reopened.page(&s2, 0, &c.utc()).unwrap().len(), 2);
    reopened.close().unwrap();
}
#[test]
fn post_intent_snapshot_contains_self_and_ignores_pure_audit_growth() {
    let (mut st, mut s, ids, c, p) = fixture();
    let mut a = prepared(&mut s, &ids, &c, "1500");
    st.save(&s, &mut a, &c, &|| false).unwrap();
    let pre = st
        .history_for_confirmation()
        .unwrap()
        .parse::<u64>()
        .unwrap();
    let (m, _) = maintenance(&mut st, &s, &ids, &c, "EXPORT_JSON");
    let meta = st.maintenance_metadata(&m).unwrap();
    assert_eq!(meta["history_revision"], (pre + 1).to_string());
    assert_eq!(meta["snapshot_operation"], m.id());
    assert!(
        st.maintenance_page(&m, "confirmations", 0)
            .unwrap()
            .iter()
            .any(|x| x["request"] == m.id())
    );
    assert!(
        st.maintenance_page(&m, "jobs", 0)
            .unwrap()
            .iter()
            .any(|x| x["job_id"] == m.id() && x["state"] == "PENDING")
    );
    let events = st.maintenance_page(&m, "access_events", 0).unwrap();
    assert_eq!(events.last().unwrap()["seq"], m.cutoff());
    assert_eq!(
        events.last().unwrap()["history_snapshot"],
        meta["history_revision"]
    );
    let status = st.request_status(&s, m.id(), &c.utc()).unwrap();
    assert_eq!(status["state"], "PENDING");
    assert_eq!(st.maintenance_metadata(&m).unwrap(), meta);
    raw(&p)
        .execute_batch("UPDATE space SET history_revision=history_revision+1;")
        .unwrap();
    assert_eq!(
        st.maintenance_page(&m, "observations", 0).unwrap_err().code,
        "MAINTENANCE_INVALIDATED"
    );
    st.finish_maintenance(m, "FAILED", None).unwrap();
    st.close().unwrap();
}
#[test]
fn pending_recovery_is_interrupted_and_published_target_is_not_absent() {
    let (mut st, s, ids, c, p) = fixture();
    let (m, target) = maintenance(&mut st, &s, &ids, &c, "EXPORT_JSON");
    let id = m.id().to_owned();
    fs::create_dir(&target).unwrap();
    fs::write(target.join("manifest.json"),canonical::bytes(&json!({"format":"JSON-PACKAGE/2","package_id":id,"space_id":st.identity().0,"principal_id":st.identity().1})).unwrap()).unwrap();
    assert_eq!(
        st.request_status(&s, &id, &c.utc()).unwrap()["state"],
        "DELIVERY_UNKNOWN"
    );
    st.close().unwrap();
    let mut st = Store::open(scope(), &p).unwrap();
    let s = st.session(&ids).unwrap();
    assert_ne!(
        st.request_status(&s, &id, &c.utc()).unwrap()["state"],
        "ABSENT_CONFIRMED"
    );
    st.close().unwrap();
    let (mut st, s, ids, c, p) = fixture();
    let (m, _) = maintenance(&mut st, &s, &ids, &c, "EXPORT_JSON");
    let id = m.id().to_owned();
    drop(st); // abnormal object loss is explicitly not a normal process-exit test
    let mut st = Store::open(scope(), &p).unwrap();
    let s = st.session(&ids).unwrap();
    assert_eq!(
        st.request_status(&s, &id, &c.utc()).unwrap()["state"],
        "INTERRUPTED"
    );
    st.close().unwrap();
}
#[test]
fn seven_backup_authorities_checked_before_target_or_confirmation_consumption() {
    let (mut st, mut s, ids, c, _) = fixture();
    let mut a = prepared(&mut s, &ids, &c, "1500");
    st.save(&s, &mut a, &c, &|| false).unwrap();
    let (m, backup) = maintenance(&mut st, &s, &ids, &c, "BACKUP");
    let partial = st
        .scope()
        .root()
        .join("backups")
        .join(format!(".partial-{}", m.id()));
    fs::create_dir(&partial).unwrap();
    let manifest = st.backup(&m, &partial, &|| false).unwrap();
    fs::write(
        partial.join("manifest.json"),
        canonical::bytes(&manifest).unwrap(),
    )
    .unwrap();
    fs::rename(&partial, &backup).unwrap();
    st.finish_maintenance(m, "PUBLISHED", Some("test-publication-digest"))
        .unwrap();
    for field in [
        "space_id",
        "principal_id",
        "data_revision",
        "history_revision",
        "contract",
        "schema",
        "branch_id",
        "missing_history",
    ] {
        let mut bad = manifest.clone();
        if field == "missing_history" {
            bad.as_object_mut().unwrap().remove("history_revision");
        } else {
            bad[field] = Value::String(if field == "schema" { "1" } else { "invalid" }.into());
        }
        let bytes = canonical::bytes(&bad).unwrap();
        fs::write(backup.join("manifest.json"), &bytes).unwrap();
        let target = st.scope().target("spaces", &label("bad-restore")).unwrap();
        let mut action=s.prepare_action("RESTORE",json!({"target":target.to_str().unwrap(),"manifest_sha256":canonical::sha256(&bytes)}),&mut ReviewOk,&ids,&c).unwrap();
        let error =
            Store::restore(scope(), &backup, &target, &s, &mut action, &c, &|| false).unwrap_err();
        assert!(
            ["BACKUP_IDENTITY_MISMATCH", "UNSUPPORTED_SCHEMA"].contains(&error.code),
            "{field}: {}",
            error.code
        );
        assert!(!target.exists());
        assert!(
            action.consume(&s, &c).is_ok(),
            "confirmation consumed on invalid {field}"
        );
    }
    let bytes = canonical::bytes(&manifest).unwrap();
    fs::write(backup.join("manifest.json"), &bytes).unwrap();
    let target = st.scope().target("spaces", &label("restored")).unwrap();
    let mut action = s
        .prepare_action(
            "RESTORE",
            json!({"target":target.to_str().unwrap(),"manifest_sha256":canonical::sha256(&bytes)}),
            &mut ReviewOk,
            &ids,
            &c,
        )
        .unwrap();
    Store::restore(scope(), &backup, &target, &s, &mut action, &c, &|| false).unwrap();
    let branch: String = raw(&target)
        .query_row("SELECT branch_id FROM space", [], |r| r.get(0))
        .unwrap();
    assert_ne!(branch, manifest["branch_id"]);
    assert_eq!(
        scalar(&target, "SELECT count(*) FROM job WHERE state='PENDING'"),
        0
    );
    assert!(
        scalar(&target, "SELECT history_revision FROM space")
            > manifest["history_revision"]
                .as_str()
                .unwrap()
                .parse::<i64>()
                .unwrap()
    );
    let mut restored = Store::open(scope(), &target).unwrap();
    assert!(restored.page(&s, 0, &c.utc()).is_err());
    let rs = restored.session(&ids).unwrap();
    assert_eq!(restored.page(&rs, 0, &c.utc()).unwrap().len(), 1);
    restored.close().unwrap();
    // Change the held backup after identity preflight, and after target initialization.
    // Only these task-owned copies are changed; the positive backup remains untouched.
    for late in [false, true] {
        let changed = st.scope().target("backups", &label("changed")).unwrap();
        fs::create_dir(&changed).unwrap();
        for name in ["space.sqlite3", "manifest.json"] {
            fs::copy(backup.join(name), changed.join(name)).unwrap();
        }
        let target = st
            .scope()
            .target("spaces", &label("changed-restore"))
            .unwrap();
        let mut action=s.prepare_action("RESTORE",json!({"target":target.to_str().unwrap(),"manifest_sha256":canonical::sha256(&bytes)}),&mut ReviewOk,&ids,&c).unwrap();
        let path = changed.join("space.sqlite3");
        let first_calls = fs::metadata(&path).unwrap().len().div_ceil(65536) + 1;
        let at = if late {
            2 * first_calls + 2
        } else {
            first_calls + 1
        };
        let calls = Cell::new(0u64);
        let changed_flag = Cell::new(false);
        let error = Store::restore(scope(), &changed, &target, &s, &mut action, &c, &|| {
            let n = calls.get() + 1;
            calls.set(n);
            if n == at {
                use std::io::Write;
                fs::OpenOptions::new()
                    .append(true)
                    .open(&path)
                    .unwrap()
                    .write_all(b"X")
                    .unwrap();
                changed_flag.set(true);
            }
            false
        })
        .unwrap_err();
        assert!(
            changed_flag.get(),
            "injection must reach checked-to-copy point"
        );
        assert_eq!(error.code, "BACKUP_CHANGED");
        if late {
            assert!(target.join("CREATE_INCOMPLETE").is_file());
            assert_eq!(
                Store::open(scope(), &target).err().unwrap().code,
                "CREATE_INCOMPLETE"
            );
        } else {
            assert!(!target.exists());
            assert!(action.consume(&s, &c).is_ok());
        }
    }
    st.close().unwrap();
}
#[test]
fn one_owner_unsafe_path_and_old_schema_rejected() {
    let (st, _, _, _, p) = fixture();
    assert_eq!(Store::open(scope(), &p).err().unwrap().code, "SPACE_BUSY");
    let alias = scope().target("spaces", &label("symlink")).unwrap();
    std::os::unix::fs::symlink(&p, &alias).unwrap();
    assert_eq!(
        Store::open(scope(), &alias).err().unwrap().code,
        "PATH_NOT_ADMITTED"
    );
    assert!(scope().target("spaces", "../escape").is_err());
    println!(
        "OWN_SYMLINK_REJECTED {} -> {}",
        alias.display(),
        p.display()
    );
    fs::remove_file(&alias).unwrap();
    st.close().unwrap();
    let db = raw(&p);
    db.pragma_update(None, "user_version", 1).unwrap();
    drop(db);
    let before = fs::read(p.join("space.sqlite3")).unwrap();
    assert_eq!(
        Store::open(scope(), &p).err().unwrap().code,
        "UNSUPPORTED_SCHEMA"
    );
    assert_eq!(fs::read(p.join("space.sqlite3")).unwrap(), before);
}
struct View<'a> {
    st: &'a Store,
    m: &'a ptds_sqlite::Maintenance,
}
impl ptds_app::ports::PackageRead for View<'_> {
    fn metadata(&mut self) -> Result<Value> {
        self.st.maintenance_metadata(self.m)
    }
    fn page(&mut self, t: &str, o: u64) -> Result<Vec<Value>> {
        self.st.maintenance_page(self.m, t, o)
    }
    fn source(&mut self, id: &str) -> Result<(Value, Option<Vec<u8>>)> {
        let s = self.st.maintenance_original(self.m, id)?;
        Ok((s.metadata, s.original))
    }
}
struct Sink {
    root: PathBuf,
    file: Option<fs::File>,
}
impl ptds_app::ports::PackageSink for Sink {
    fn start(&mut self, name: &str) -> Result<()> {
        self.file = Some(
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(self.root.join(name))
                .map_err(|_| ptds_app::Error::new("TEST_IO"))?,
        );
        Ok(())
    }
    fn write(&mut self, b: &[u8]) -> Result<()> {
        use std::io::Write;
        self.file
            .as_mut()
            .unwrap()
            .write_all(b)
            .map_err(|_| ptds_app::Error::new("TEST_IO"))
    }
    fn finish(&mut self) -> Result<()> {
        self.file
            .take()
            .unwrap()
            .sync_all()
            .map_err(|_| ptds_app::Error::new("TEST_IO"))
    }
}
#[test]
fn image_mock_original_edit_locator_and_same_snapshot_database_sets() {
    let (mut st, mut session, ids, c, p) = fixture();
    let candidate = image_candidate();
    let id = session.ingest(candidate, &ids, &c).unwrap();
    let dto = session.begin_review(&id, &ids, &c).unwrap();
    assert_eq!(
        session
            .respond_review(dto.response, ReviewKind::Engineering, &c)
            .err()
            .unwrap()
            .code,
        "UNRESOLVED_SELECTION"
    );
    session
        .edit(
            &id,
            1,
            "value",
            "1500",
            "mock human correction, engineering only",
            &c,
        )
        .unwrap();
    let dto = session.begin_review(&id, &ids, &c).unwrap();
    let mut save = session
        .respond_review(dto.response, ReviewKind::Engineering, &c)
        .unwrap();
    let receipt = st.save(&session, &mut save, &c, &|| false).unwrap();
    let source = st.source(&session, &receipt.source_id, &c.utc()).unwrap();
    assert_eq!(source.metadata["source_kind"], "IMAGE_OCR");
    assert_eq!(source.original.unwrap(), save.candidate().bytes);
    assert_eq!(
        save.candidate().extraction.as_ref().unwrap().tokens[1].text,
        "15OO"
    );
    let (m, target) = maintenance(&mut st, &session, &ids, &c, "EXPORT_JSON");
    let metadata = st.maintenance_metadata(&m).unwrap();
    let independent = raw(&p);
    let version: (i64, i64, String) = independent
        .query_row(
            "SELECT data_revision,history_revision,branch_id FROM space",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(metadata["data_revision"], version.0.to_string());
    assert_eq!(metadata["history_revision"], version.1.to_string());
    assert_eq!(metadata["branch_id"], version.2);
    for (name, sql) in [
        ("sources", "SELECT source_id FROM source"),
        (
            "observations",
            "SELECT observation_id||'@'||revision FROM observation",
        ),
        ("confirmations", "SELECT request_id FROM confirmation"),
        ("receipts", "SELECT request_id FROM receipt"),
        ("jobs", "SELECT job_id FROM job"),
        (
            "access_events",
            "SELECT cast(seq AS TEXT) FROM access_event",
        ),
    ] {
        let mut q = independent.prepare(sql).unwrap();
        let actual: std::collections::BTreeSet<String> = q
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        let exported: std::collections::BTreeSet<String> = metadata["entity_sets"][name]["keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        assert_eq!(actual, exported, "{name}");
    }
    fs::create_dir(&target).unwrap();
    fs::create_dir(target.join("originals")).unwrap();
    let mut sink = Sink {
        root: target.clone(),
        file: None,
    };
    let manifest = ptds_app::export::package(
        &mut View { st: &st, m: &m },
        &mut sink,
        m.id(),
        "EXPORT_JSON",
        None,
        &|| false,
    )
    .unwrap();
    assert_eq!(st.maintenance_metadata(&m).unwrap(), metadata);
    let actual = manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["bytes"].as_str().unwrap().parse::<i64>().unwrap())
        .sum::<i64>()
        + canonical::bytes(&manifest).unwrap().len() as i64;
    let bound = scalar(&p, "SELECT raw_bytes+metadata_bound FROM space") + 1_048_576;
    assert!(
        actual <= bound,
        "package {actual} exceeds accounted {bound}"
    );
    println!(
        "IMAGE_PACKAGE {} SNAPSHOT_DB_SET_COMPARISON_PASS {} PACKAGE_BYTES {} BOUND {}",
        target.display(),
        canonical::digest("export/1", &manifest).unwrap(),
        actual,
        bound
    );
    st.finish_maintenance(
        m,
        "PUBLISHED",
        Some(&canonical::digest("export/1", &manifest).unwrap()),
    )
    .unwrap();
    st.close().unwrap();
}

fn image_candidate() -> ptds_app::ingest::Candidate {
    use ptds_app::ingest::{ExtractionEvidence, ExtractionToken, FieldMapping};
    use ptds_app::source::{Locator, SourceKind};
    let mut candidate = csv_input::parse(csv("1500"), &ptds_app::definitions().unwrap(), &|| false)
        .unwrap()
        .into_candidate();
    // From-zero 1x1 PNG. A tests a trusted decoder mock; it is not OCR engine evidence.
    let hex = "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000b49444154789c636000020000050001a5f645400000000049454e44ae426082";
    candidate.bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    candidate.source_kind = SourceKind::ImageOcr;
    candidate.origin_kind = "GENERATED_DOCUMENT".into();
    candidate.csv_bom = None;
    candidate.original.media_type = "image/png".into();
    candidate.original.dimensions = Some([1, 1]);
    candidate.original.sha256 = canonical::sha256(&candidate.bytes);
    candidate.original.byte_length = candidate.bytes.len().to_string();
    let loc = Locator::ImageRegion {
        page: 0,
        width: 1,
        height: 1,
        rect: [0, 0, 1, 1],
        rotation: 0,
        engine_rect: [0, 0, 1, 1],
        engine_coordinates: "TOP_LEFT_HALF_OPEN_PIXELS".into(),
    };
    candidate.locations = vec![loc.clone()];
    candidate.rows[0].location = loc.clone();
    candidate.rows[0].value = "15OO".into();
    candidate.rows[0].canonical_value = None;
    candidate.rows[0].value_state = "UNRESOLVED".into();
    candidate.base_rows = candidate.rows.clone();
    candidate.extraction = Some(ExtractionEvidence {
        extraction_id: String::new(),
        engine: "MOCK_NOT_OCR".into(),
        engine_version: "1".into(),
        runtime_identity: "A-synthetic-mock".into(),
        model_identity: "NONE_MOCK".into(),
        config_identity: "A-image-contract".into(),
        mapping_version: "synthetic-report/1".into(),
        raw_output: json!({"mock_text":"15OO"}),
        tokens: [("metric", "工序时长"), ("value", "15OO"), ("unit", "ms")]
            .into_iter()
            .map(|(id, text)| ExtractionToken {
                id: id.into(),
                text: text.into(),
                confidence: Some("0.51".into()),
                location: loc.clone(),
            })
            .collect(),
        mappings: vec![FieldMapping {
            ordinal: "1".into(),
            metric_token: "metric".into(),
            value_token: "value".into(),
            unit_token: "unit".into(),
        }],
    });
    candidate
}

#[test]
fn complete_package_budget_reserves_first_maintenance_without_counter_forgery() {
    let (mut st, mut session, ids, c, p) = fixture();
    let mut committed = 0;
    let mut rejected = false;
    for _ in 0..80 {
        let mut candidate = image_candidate();
        candidate.rows[0].value = "1500".into();
        candidate.rows[0].value_state = "EXACT".into();
        candidate.rows[0].canonical_value = Some("1500".into());
        candidate.base_rows = candidate.rows.clone();
        let evidence = candidate.extraction.as_mut().unwrap();
        evidence.tokens[1].text = "1500".into();
        evidence.raw_output = json!({"engine_diagnostic":"x".repeat(4*1024*1024)});
        let id = session.ingest(candidate, &ids, &c).unwrap();
        let dto = session.begin_review(&id, &ids, &c).unwrap();
        let mut a = session
            .respond_review(dto.response, ReviewKind::Engineering, &c)
            .unwrap();
        let before = scalar(&p, "SELECT count(*) FROM receipt");
        match st.save(&session, &mut a, &c, &|| false) {
            Ok(_) => committed += 1,
            Err(e) => {
                assert_eq!(e.code, "SPACE_CAPACITY_RESERVED_FOR_EXPORT");
                assert_eq!(scalar(&p, "SELECT count(*) FROM receipt"), before);
                rejected = true;
                break;
            }
        }
        session.cancel_preview(&id).unwrap();
    }
    assert!(rejected);
    assert!(committed > 0);
    let used = scalar(&p, "SELECT metadata_bound+raw_bytes FROM space");
    assert!(used <= 502 * 1024 * 1024);
    let (m, target) = maintenance(&mut st, &session, &ids, &c, "EXPORT_JSON");
    assert!(st.maintenance_metadata(&m).is_ok());
    fs::create_dir(&target).unwrap();
    fs::create_dir(target.join("originals")).unwrap();
    let mut sink = Sink {
        root: target.clone(),
        file: None,
    };
    let manifest = ptds_app::export::package(
        &mut View { st: &st, m: &m },
        &mut sink,
        m.id(),
        "EXPORT_JSON",
        None,
        &|| false,
    )
    .unwrap();
    let actual = manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["bytes"].as_str().unwrap().parse::<i64>().unwrap())
        .sum::<i64>()
        + canonical::bytes(&manifest).unwrap().len() as i64;
    assert!(actual <= scalar(&p, "SELECT metadata_bound+raw_bytes FROM space") + 1024 * 1024);
    assert!(actual < 512 * 1024 * 1024);
    st.finish_maintenance(
        m,
        "PUBLISHED",
        Some(&canonical::digest("export/1", &manifest).unwrap()),
    )
    .unwrap();
    println!(
        "REAL_CAPACITY_BOUNDARY committed={committed} used={used} actual_package={actual} target={}",
        target.display()
    );
    st.close().unwrap();
}
