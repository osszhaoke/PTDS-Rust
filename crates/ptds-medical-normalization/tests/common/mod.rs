#![allow(dead_code)]
use ptds_medical_contract::{EvidenceText, PreviewRequest, ResourceSet, decode};

pub fn request() -> PreviewRequest {
    decode(include_bytes!("../fixtures/reviewed-report.json")).unwrap()
}
pub fn resources() -> ResourceSet {
    decode(include_bytes!("../fixtures/resource-set.json")).unwrap()
}
pub fn evidence(text: &str) -> EvidenceText {
    EvidenceText {
        text: text.into(),
        source_ref: "synthetic-fixture/observed".into(),
    }
}
pub fn batch(size: usize) -> PreviewRequest {
    let mut r = request();
    let rows = std::mem::take(&mut r.rows);
    r.rows = (0..size)
        .map(|i| {
            let mut row = rows[i % rows.len()].clone();
            row.row_key = format!("synthetic-{i:03}");
            row.location.page = (i / 8 + 1).to_string();
            row
        })
        .collect();
    r
}
