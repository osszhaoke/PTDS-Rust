//! Two-process author test. Link the existing 11H product libraries without changing the CLI.
use ptds_app::{
    canonical, commands::Session, connect_contract::{self, RuntimeAdmission},
    ports::{Clock, Ids, Review, ReviewKind},
};
use ptds_sqlite::{encryption::DataKey, export::ExportRead, HostStorageScope, Store};
use serde_json::{json, Value};
use std::{fs, io::Read, path::Path, time::Instant};

const INPUT_SHA: &str = "c78ea8356e922be0285fe17367a7ca20d486addc21bac36d20f095c8f6b07d8e";
// Public fixture verifier from the tar's ptds-sqlite/tests/storage_contract.rs.
const VERIFY_KEY: &str = "363be23ecaed2cada6b2b6ea66656ed83af34fe6095e5a15815c44ffaa7494d0";
type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

struct Host(Instant);
impl Clock for Host {
    fn millis(&self) -> u64 { self.0.elapsed().as_millis() as u64 }
    fn utc(&self) -> String { ptds_app::time_profile::utc_now() }
}
impl Ids for Host {
    fn next(&self) -> ptds_app::Result<String> {
        let mut bytes = [0u8; 16];
        fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes))
            .map_err(|_| ptds_app::Error::new("RANDOM_UNAVAILABLE"))?;
        Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }
}

// A one-use engineering review for one named action in the isolated synthetic space.
struct TestReview {
    operation: &'static str,
    request: Option<String>,
}
impl TestReview {
    fn new(operation: &'static str) -> Self { Self { operation, request: None } }
}
impl Review for TestReview {
    fn confirm(&mut self, operation: &str, request: &str, summary: &str) -> ptds_app::Result<ReviewKind> {
        if operation != self.operation || self.request.is_some() || request.len() != 32 || summary.is_empty() {
            return Err(ptds_app::Error::new("CONFIRMATION_DECLINED"));
        }
        self.request = Some(request.to_owned());
        Ok(ReviewKind::Engineering)
    }
}

fn save(host: &Host, key: &DataKey) -> Outcome<Value> {
    let csv = fs::read("/input/examples/preview-steps.csv")?;
    assert_eq!(canonical::sha256(&csv), INPUT_SHA);
    let release = fs::read("/input/resources/connect/release-profile-v1.json")?;
    let admission = RuntimeAdmission::engineering(&release, &connect_contract::unhex(VERIFY_KEY)?,
                                                 &"d".repeat(32), connect_contract::unix(host)?)?;
    assert!(!admission.is_production());
    let scope = HostStorageScope::connect_synthetic(Path::new("/trial"))?.with_runtime(&admission, host)?;
    let path = scope.target("spaces", "steps12")?;
    let opening = Session::new_in_branch(host.next()?, host.next()?, host.next()?, 1, host)?;
    let mut create_review = TestReview::new("CREATE_SPACE");
    let mut action = opening.prepare_profile_action("CREATE_SPACE", json!({"target": path}), &admission.profile(),
                                                    &mut create_review, host, host)?;
    let mut db = Store::create_admitted(scope, &path, host, key, &opening, &mut action, host)?;
    let mut session = db.session(host)?;
    let id = session.preview(csv, host, host, &|| false)?;
    let preview = session.get(&id, host)?;
    assert_eq!(preview.candidate.original.sha256, INPUT_SHA);
    assert_eq!(preview.selected.len(), 2);
    let preview_rows: Vec<_> = preview.candidate.rows.iter().map(|r| (r.observed_date.as_str(), r.value.as_str())).collect();
    assert_eq!(preview_rows, [("2026-11-01", "1200"), ("2026-11-02", "2300")]);
    assert!(preview.candidate.rows.iter().all(|r| r.nature == "SYNTHETIC"));
    let preview_request = preview.request.clone();
    let preview_source = preview.source.clone();
    assert!(db.page(&session, 0, &host.utc())?.is_empty());
    let before = db.request_status(&session, &preview_request, &host.utc())?;
    assert_eq!(before["state"], "PENDING");
    assert_eq!(before["durability"], "VOLATILE");
    assert_eq!(before["stage"], "PREVIEW_UNCOMMITTED");
    assert!(before["receipt"].is_null());
    assert!(db.receipt(&session, &preview_request, &host.utc())?.is_none());
    let mut review = TestReview::new("SAVE");
    let mut approved = session.prepare_save(&id, &mut review, host)?;
    assert_eq!(approved.origin(), "ENGINEERING");
    let receipt = db.save(&session, &mut approved, host, &|| false)?;
    assert_eq!(receipt.status, "COMMITTED");
    assert_eq!(receipt.request_id, preview_request);
    assert_eq!(receipt.source_id, preview_source);
    assert_eq!(review.request.as_deref(), Some(receipt.request_id.as_str()));
    assert_eq!(receipt.observations.len(), 2);
    assert_eq!(db.request_status(&session, &receipt.request_id, &host.utc())?["state"], "COMMITTED");
    let runtime = db.runtime_identity()?;
    let sid = session.context()?.session.clone();
    session.cancel_preview(&id)?;
    db.close()?;
    Ok(json!({"stage":"save","pid":std::process::id(),"session":sid,"sqlite_version":runtime.0,
              "profile":"SYNTHETIC_TEST","profile_sha256":canonical::sha256(&release),
              "before_save":{"records":0,"request_state":before["state"],"durability":before["durability"],
                             "stage":before["stage"],"receipt":before["receipt"]},"sample_sha256":INPUT_SHA,
              "selected_rows":2,"create_review_request":create_review.request,"save_review_request":review.request,
              "confirmation_origin":"ENGINEERING","receipt":receipt,"store_closed":true}))
}

fn reopen(host: &Host, key: &DataKey, request: &str) -> Outcome<Value> {
    assert!(!Path::new("/input").exists()); // The second process receives only the original request ID.
    let scope = HostStorageScope::connect_synthetic(Path::new("/trial"))?;
    let path = scope.target("spaces", "steps12")?;
    let mut db = Store::open_encrypted(scope, &path, key)?;
    let session = db.session(host)?;
    let receipt = db.receipt(&session, request, &host.utc())?.ok_or("missing saved receipt")?;
    let status = db.request_status(&session, request, &host.utc())?;
    assert_eq!(status["state"], "COMMITTED");
    let source = db.source(&session, &receipt.source_id, &host.utc())?;
    let original = source.original.ok_or("missing original bytes")?;
    assert_eq!(canonical::sha256(&original), INPUT_SHA);
    assert_eq!(original.len(), 104);
    let rows = db.page(&session, 0, &host.utc())?;
    assert_eq!(rows.len(), 2);
    let mut evidence = Vec::new();
    for entry in rows {
        assert_eq!(entry.source_id, receipt.source_id);
        assert!(receipt.observations.iter().any(|r| r.observation_id == entry.observation_id && r.revision == entry.revision));
        let row = entry.row;
        assert_eq!(row.nature, "SYNTHETIC");
        let locator = canonical::value(&row.location)?;
        assert_eq!(locator["type"], "CSV_RECORD");
        let span = &locator["span"];
        let offset = |k: &str| -> Outcome<usize> { Ok(span[k].as_str().ok_or("missing locator")?.parse()?) };
        let bytes = &original[offset("byte_start")?..offset("byte_end")?];
        let original_line = std::str::from_utf8(bytes)?.trim_end_matches(['\n','\r']);
        assert_eq!(original_line, format!("Steps,{},{},{},{}",row.value,row.unit,row.observed_date,row.utc_offset));
        evidence.push(json!({"observation_id":entry.observation_id,"revision":entry.revision,"source_id":entry.source_id,
                             "date":row.observed_date,"value":row.value,"unit":row.unit,"nature":row.nature,
                             "location":locator,"original_line":original_line}));
    }
    let target = db.scope().target("exports", "steps12")?;
    let mut review = TestReview::new("EXPORT_CSV");
    let payload = json!({"scope":"COMPLETE_SPACE","data_revision":db.revision_for_confirmation()?,
                         "history_revision":db.history_for_confirmation()?,"target":target,
                         "complete_json_manifest_digest":null,"disclosure":"LIMITED_PROJECTION_NOT_BACKUP"});
    let mut export = session.prepare_action("EXPORT_CSV", payload, &mut review, host, host)?;
    let m = db.begin_maintenance(&session, &mut export, host)?;
    let package = m.id().to_owned();
    assert_eq!(review.request.as_deref(), Some(package.as_str()));
    let mut sink = ptds_cli::files::Staging::new(db.scope().clone(), &target, &package)?;
    let manifest = ptds_app::export::package(&mut ExportRead {store:&db, maintenance:&m}, &mut sink,
                                             &package, "EXPORT_CSV", None, &|| false)?;
    db.maintenance_metadata(&m)?;
    sink.publish(&manifest, &|| false, &mut |rename| { db.maintenance_metadata(&m)?; rename() })?;
    let manifest_digest = canonical::digest("export/1", &manifest)?;
    db.finish_maintenance(m, "PUBLISHED", Some(&manifest_digest))?;
    let published = db.request_status(&session, &package, &host.utc())?;
    assert_eq!(published["state"], "PUBLISHED");
    assert_eq!(canonical::parse(&fs::read(target.join("manifest.json"))?)?, manifest);
    let sid = session.context()?.session.clone();
    db.close()?;
    Ok(json!({"stage":"reopen-and-export","pid":std::process::id(),"session":sid,"receipt":receipt,
              "saved_request_state":status["state"],"source_sha256":canonical::sha256(&original),
              "source_bytes":original.len(),"source_kind":source.metadata["source_kind"],"rows":evidence,
              "export":{"request":package,"status":published["state"],"digest":manifest_digest,
                        "format":manifest["format"],"files":manifest["files"],"origin":"ENGINEERING"},
              "original_input_mounted":false,"store_closed":true}))
}

fn main() -> Outcome<()> {
    let host = Host(Instant::now());
    let mut key = vec![0u8; 32];
    std::io::stdin().read_exact(&mut key)?; // fresh, in-memory synthetic key supplied to both processes
    let key = DataKey::local(key)?;
    let args: Vec<_> = std::env::args().collect();
    let mut output = match args.get(1).map(String::as_str) {
        Some("save") => save(&host, &key)?,
        Some("reopen") if args.len() == 3 => reopen(&host, &key, &args[2])?,
        _ => return Err("expected save or reopen <request>".into()),
    };
    output["pid_namespace"] = json!(fs::read_link("/proc/self/ns/pid")?.to_string_lossy());
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
