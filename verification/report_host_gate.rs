// Compiled as an integration test in the isolated receiver copy of the Store crate.
#[path = "../ptds-desktop/src/commands/medical_preview.rs"]
mod medical_preview;
#[path = "../ptds-desktop/src/commands/medical_adoption.rs"]
mod medical_adoption;

use ptds_app::report;
use ptds_medical_contract::ReportAnchor;
use serde_json::{Value, json};

fn check_report(fields: Value, words: &[&str], specimen: usize, method: usize, allow_platelet: bool) {
    let bounds = ["2","4","64","96"];
    let blocks: Vec<_> = words.iter().map(|text| json!({"text":text,"box":bounds})).collect();
    let row = json!({"key":"1.1","page":"1","box":bounds,"cells":{"result":bounds},"fields":fields,"review":"READ"});
    let document = json!({"format":report::FORMAT,"media":"application/pdf","sha256":"d".repeat(64),
        "pages":[{"number":"1","width":"100","height":"200","notes":[],"dates":[],"blocks":blocks}],"rows":[row]});
    let review = json!({"rows":[{"key":"1.1","included":true,"fields":fields,"exam_date":"2001-02-03"}],"texts":{},"marks":[]});
    let selected = json!({"1.1":{"catalog":{"block":"0","text":words[0]},
        "specimen":{"block":specimen.to_string(),"text":words[specimen]},
        "method":{"block":method.to_string(),"text":words[method]}}});
    let anchor = ReportAnchor::Draft { draft_id:"linux-public-source-check".to_owned() };
    let preview = medical_preview::run(&document, &serde_json::from_value(review.clone()).unwrap(),
        anchor.clone(), &["1.1".to_owned()], &serde_json::from_value(selected.clone()).unwrap(), &|| false).unwrap();
    let row = &preview["rows"][0];
    let candidates = row["candidates"].as_array().unwrap();
    let key = if allow_platelet {
        assert_eq!(candidates.len(), 1);
        candidates[0]["candidate_key"].as_str().unwrap().to_owned()
    } else {
        assert_eq!(row["status"], "UNSUPPORTED");
        assert!(row["reasons"].as_array().unwrap().iter().any(|r| r["code"] == "REPORT_AST_SOURCE_UNBOUND"));
        assert!(candidates.is_empty());
        "a".repeat(64)
    };
    let request = json!({"review":review,"verified":["1.1"],"evidence":selected,"manual":[],
        "choices":{"1.1":key},"resource_digest":"7c84944622d43cf4c0d8b26e13477aefe68a4c546fd45ba52ea656b11ea0e712"});
    let material = medical_adoption::material(&document, anchor, &request, &|| false);
    if allow_platelet {
        let body = material.unwrap();
        let observations = body["observations"].as_array().unwrap();
        assert_eq!(observations.len(), 1);
        assert_eq!(observations[0]["choice"]["metric_id"], "PLT");
        assert_eq!(observations[0]["choice"]["conversion"]["display"], "0");
        assert_eq!(observations[0]["choice"]["approved_coding"], json!([]));
    } else {
        let error = material.unwrap_err();
        assert!(matches!(error.code, "PREVIEW_EXPIRED" | "REPORT_EVIDENCE_CHANGED"));
    }
}
#[test]
fn held_report_ast_and_supported_zero_use_actual_host() {
    let ast = json!({"test":"AST","result":"1","unit":"ukat/L","range":"","flag":""});
    check_report(ast.clone(), &["SYNTHETIC/1","urine, excluding","serum","catalytic activity"],2,3,false);
    check_report(ast, &["SYNTHETIC/1","serum","catalytic activity"],1,2,false);
    let zero = json!({"test":"PLT","result":"0","unit":"10^9/L","range":"","flag":""});
    check_report(zero, &["SYNTHETIC/1","whole blood","automated count"],1,2,true);
}
