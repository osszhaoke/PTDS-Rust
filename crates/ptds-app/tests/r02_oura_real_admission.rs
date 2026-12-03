//! All registration objects here are self-authored engineering fixtures, never Owner approval.
use ptds_app::{
    Result, canonical,
    ports::{Clock, Ids, Review, ReviewKind},
    provider_admission::{AssetProfile, OwnerOperation},
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
};
struct Host(Cell<u64>);
impl Ids for Host {
    fn next(&self) -> Result<String> {
        Ok("a".repeat(32))
    }
}
impl Clock for Host {
    fn millis(&self) -> u64 {
        self.0.get()
    }
    fn utc(&self) -> String {
        "2026-11-13T00:00:00Z".into()
    }
}
struct Consent(bool);
impl Review for Consent {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Ok(if self.0 {
            ReviewKind::InteractiveUnverified
        } else {
            ReviewKind::Engineering
        })
    }
}
fn put(root: &Path, name: &str, v: &Value) -> Value {
    let p = root.join(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let bytes = canonical::bytes(v).unwrap();
    std::fs::write(&p, &bytes).unwrap();
    json!({"path":name,"sha256":canonical::sha256(&bytes)})
}
fn update(root: &Path, op: Value) {
    let grant = json!({"owner_operation":op,"real_data_authorized":true,"commands":[]});
    let r = put(root, "delivery/authorization.json", &grant);
    put(
        root,
        ".ai-context/ACTIVE_TASK.json",
        &json!({"status":"IN_PROGRESS","real_data_authorized":true,"product_writer":null,"commands":[],"capabilities":{"product_write":false,"product_execution":false,"network":false},"authorization_manifest":r["path"],"authorization_sha256":r["sha256"],"authorization_decision":"D-FIXTURE","owner_operation":op}),
    );
    std::fs::write(root.join(".ai-context/DECISIONS.md"),format!("## D-FIXTURE ENGINEERING ONLY\nAuthorization-Manifest: delivery/authorization.json\nAuthorization-SHA256: {}\nOwner-Operation-SHA256: {}\n",r["sha256"].as_str().unwrap(),canonical::sha256(&canonical::bytes(&op).unwrap()))).unwrap();
}
#[test]
fn owner_operation_child() {
    let Some(root) = std::env::var_os("PTDS_ENGINEERING_OWNER_FIXTURE") else {
        return;
    };
    let root = PathBuf::from(root);
    assert!(
        root.starts_with(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .join("delivery/r02-oura-real-implement-20261113-r01/runtime")
        )
    );
    let h = Host(Cell::new(0));
    let active: Value =
        serde_json::from_slice(&std::fs::read(root.join(".ai-context/ACTIVE_TASK.json")).unwrap())
            .unwrap();
    let op = active["owner_operation"].clone();
    assert!(OwnerOperation::load(&root, &mut Consent(false), &h, &h).is_err());
    assert!(
        OwnerOperation::load(&root, &mut Consent(true), &h, &h).is_err(),
        "a fixture executable must not obtain a production capability"
    );
    assert_eq!(
        OwnerOperation::inspect(&root, &mut Consent(true), &h, &h)
            .unwrap()
            .nature,
        "REAL"
    );
    for field in ["G01", "G02", "G03", "G04", "G05"] {
        let mut bad = op.clone();
        bad["gates"][field]["status"] = json!("NOT_RUN");
        update(&root, bad);
        assert!(OwnerOperation::inspect(&root, &mut Consent(true), &h, &h).is_err());
    }
    println!("OWNER_FIXTURE_CANNOT_MINT_PRODUCTION_CAPABILITY");
}
#[test]
fn current_registration_and_exact_executable_are_bound() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join(format!(
            "delivery/r02-oura-real-implement-20261113-r01/runtime/owner-{}",
            std::process::id()
        ));
    std::fs::create_dir(&root).unwrap();
    let exe = root.join("fixture-executable");
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let candidate = put(
        &root,
        "delivery/candidate.json",
        &json!({"files":{"fixture-executable":canonical::sha256(&std::fs::read(&exe).unwrap())}}),
    );
    let audit = put(
        &root,
        "delivery/audit.json",
        &json!({"verdict":"ACCEPT_OURA_REAL_IMPLEMENTATION","candidate_manifest_sha256":candidate["sha256"],"classification":"ENGINEERING_FIXTURE_NOT_ACTUAL_AUDIT"}),
    );
    let mut gates = json!({"G06":{"status":"NOT_RUN"}});
    for key in ["G01", "G02", "G03", "G04", "G05"] {
        let evidence = put(
            &root,
            &format!("delivery/{key}.json"),
            &json!({"classification":"SELF_AUTHORED_FIXTURE","client_id":"FICTIONAL-NOT-AN-ACCOUNT","registered_redirect":"http://127.0.0.1:8765/oauth/oura/callback"}),
        );
        gates[key] = json!({"status":"SATISFIED","evidence":evidence});
    }
    let op = json!({"format":"PTDS-OWNER-OPERATION/1","actor":"Oss","mode":"CONFORMITY_CHECK","formal_save":false,"candidate":candidate,"independent_review":audit,"gates":gates,"scope":{"nature":"REAL","purpose":"LOCAL_PERSONAL_OURA","foreground_only":true,"log_response_body":false,"collections":["daily_activity","sleep"],"fields":{"daily_activity":["id","day","steps","timestamp"],"sleep":["id","day","total_sleep_duration","bedtime_start","bedtime_end","type"]},"start_day":"2026-11-06","end_day":"2026-11-12","last_completed_vendor_day":"2026-11-12"}});
    put(&root, "tests/test-plan.json", &json!({"commands":[]}));
    update(&root, op);
    let output = std::process::Command::new(&exe)
        .args(["--exact", "owner_operation_child", "--nocapture"])
        .env_clear()
        .env("PTDS_ENGINEERING_OWNER_FIXTURE", &root)
        .output()
        .unwrap();
    std::fs::write(root.join("child.stdout"), &output.stdout).unwrap();
    std::fs::write(root.join("child.stderr"), &output.stderr).unwrap();
    assert!(
        output.status.success(),
        "{:?}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .contains("OWNER_FIXTURE_CANNOT_MINT_PRODUCTION_CAPABILITY")
    );
}
#[test]
fn nature_environment_and_evidence_are_separate() {
    for p in [
        AssetProfile::synthetic(),
        AssetProfile::synthetic_real(),
        AssetProfile::production("b".repeat(64)),
    ] {
        p.validate().unwrap();
        assert!(p.default_retention_deadline.is_none());
    }
    let mut p = AssetProfile::synthetic();
    p.nature = "REAL".into();
    assert!(p.validate().is_err());
    let mut p = AssetProfile::synthetic_real();
    p.environment = Some("PRODUCTION".into());
    assert!(p.validate().is_err());
}

#[test]
fn health7_temporary_basis_is_not_save_or_selective_deletion(){
    use ptds_app::{connect_contract::SignedHealth7Grant,provider_admission::{health7_admit,Operation}};
    let f:Value=serde_json::from_str(include_str!("../../../tests/fixtures/connect/oura-health-7d-v1.json")).unwrap();
    let mut g:SignedHealth7Grant=serde_json::from_str(f["signed"]["grant_file"].as_str().unwrap()).unwrap();
    assert!(health7_admit(&g.grant,Operation::Save).is_ok());
    g.grant.rights.values_basis=None;assert!(health7_admit(&g.grant,Operation::ConformityCheck).is_ok());assert_eq!(health7_admit(&g.grant,Operation::Save).unwrap_err().code,"HEALTH7_SAVE_BASIS_PENDING");
    g.grant.rights.values_basis=Some("SYNTHETIC-BASIS".into());g.grant.environment="PRODUCTION".into();
    assert_eq!(health7_admit(&g.grant,Operation::ConformityCheck).unwrap_err().code,"HEALTH7_BASIS");
    assert_eq!(health7_admit(&g.grant,Operation::Save).unwrap_err().code,"HEALTH7_BASIS");
    // An admission evaluation is not a Store capability or proof of legal applicability.
}
