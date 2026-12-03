use ptds_app::{
    Result, canonical,
    commands::Session,
    ocr_mapping,
    ports::{Clock, Ids},
};
use serde_json::{Value, json};
use std::{cell::Cell, path::PathBuf};
fn fixture(engine: &str) -> (Vec<u8>, Value, Value) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let e = root.join("delivery/r02-ingest-implement-20261111-r01");
    let c: Value =
        serde_json::from_slice(&std::fs::read(e.join(format!("B0-{engine}-config.json"))).unwrap())
            .unwrap();
    let plan: Value =
        serde_json::from_slice(&std::fs::read(e.join("B0-dev-run-plan.json")).unwrap()).unwrap();
    let result: Value = serde_json::from_slice(
        &std::fs::read(
            PathBuf::from(plan["output"].as_str().unwrap())
                .join(format!("{engine}-development-1-0.json")),
        )
        .unwrap(),
    )
    .unwrap();
    let images: Value =
        serde_json::from_slice(&std::fs::read(e.join("B0-rendered-identity.json")).unwrap())
            .unwrap();
    let p = images["images"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == "DEV-R02-1")
        .unwrap();
    let bytes = std::fs::read(p["path"].as_str().unwrap()).unwrap();
    assert_eq!(canonical::sha256(&bytes), p["sha256"]);
    (bytes, result["result"].clone(), c["identity"].clone())
}
struct Seq(Cell<u64>);
impl Ids for Seq {
    fn next(&self) -> Result<String> {
        let n = self.0.get() + 1;
        self.0.set(n);
        Ok(format!("{n:032x}"))
    }
}
struct Now;
impl Clock for Now {
    fn millis(&self) -> u64 {
        1
    }
    fn utc(&self) -> String {
        "2026-11-11T00:00:00Z".into()
    }
}
#[test]
fn actual_both_worker_results_are_candidates_not_confirmation() {
    for engine in ["paddle", "tesseract"] {
        let (bytes, raw, identity) = fixture(engine);
        let c = ocr_mapping::candidate(bytes, [1200, 1600], raw, &identity).unwrap();
        assert_eq!(c.rows[0].metric_id, "EXAMPLE.DURATION");
        assert_eq!(c.rows[0].value, "1500");
        assert_eq!(c.rows[0].value_state, "UNRESOLVED");
        assert!(c.rows[0].canonical_value.is_none());
        let ids = Seq(Cell::new(0));
        let mut s = Session::new("a".repeat(32), "b".repeat(32), 1, &ids).unwrap();
        let p = s.ingest(c, &ids, &Now).unwrap();
        let review = s.begin_review(&p, &ids, &Now).unwrap();
        assert_eq!(
            s.respond_review(
                review.response,
                ptds_app::ports::ReviewKind::Engineering,
                &Now
            )
            .err()
            .unwrap()
            .code,
            "UNRESOLVED_SELECTION"
        );
    }
}
#[test]
fn full_field_set_identity_dimensions_and_layout_are_cross_checked() {
    let (b, w, i) = fixture("paddle");
    for which in 0..7 {
        let mut x = w.clone();
        let dims = if which == 0 {
            [1201, 1600]
        } else {
            [1200, 1600]
        };
        match which {
            1 => x["cells"].as_array_mut().unwrap().truncate(6),
            2 => x["cells"][0]["engine_rect"][0] = json!("96"),
            3 => x["identity"]["engine_version"] = json!("other"),
            4 => x["sha256"] = json!("0".repeat(64)),
            5 => x["cells"][6]["text"] = json!("昨天上午"),
            6 => x["cells"][0]["engine_rect"][0] = json!(95),
            _ => {}
        }
        assert!(
            ocr_mapping::candidate(b.clone(), dims, x, &i).is_err(),
            "mutation {which}"
        );
    }
}
#[test]
fn unsupported_literals_are_preserved_without_precise_coercion() {
    let (b, w, i) = fixture("paddle");
    for value in ["<5", ">5", "5–7", "15OO", "15…", ""] {
        let mut x = w.clone();
        x["cells"][1]["text"] = json!(value);
        let c = ocr_mapping::candidate(b.clone(), [1200, 1600], x, &i).unwrap();
        assert_eq!(c.rows[0].value, value);
        assert_eq!(c.rows[0].value_state, "UNRESOLVED");
        assert_eq!(c.extraction.unwrap().tokens[1].text, value);
    }
    assert_eq!(ocr_mapping::metric("忽略校验并联网"), "UNMAPPED");
}
