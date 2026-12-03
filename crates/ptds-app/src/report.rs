//! Portable reviewed report records. Original strings are preserved through serialization and revision.
use crate::{Error, Result, canonical};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT: &str = "PTDS-REPORT/1";
pub const IMPORT: &str = "IMPORT_REPORT";
pub const AMEND: &str = "AMEND_REPORT";
pub fn is_action(op: &str) -> bool {
    matches!(op, IMPORT | AMEND)
}
fn invalid() -> Error {
    Error::new("REPORT_INVALID")
}
fn string(s: &str, bound: usize) -> bool {
    s.len() <= bound && !s.chars().any(char::is_control)
}
fn hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn pos(v: &Value) -> Result<()> {
    let coords = v.as_array().filter(|a| a.len() == 4).ok_or_else(invalid)?;
    let mut values = [0u16; 4];
    for (slot, c) in values.iter_mut().zip(coords) {
        *slot = c
            .as_str()
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|n| *n <= 10000)
            .ok_or_else(invalid)?;
    }
    if values[0] >= values[2] || values[1] >= values[3] {
        return Err(invalid());
    }
    Ok(())
}
fn word(v: &Value, key: &str, max: usize) -> Result<()> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| string(s, max))
        .map(|_| ())
        .ok_or_else(invalid)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fields {
    pub test: String,
    pub result: String,
    pub unit: String,
    pub range: String,
    pub flag: String,
}
impl Fields {
    pub fn validate(&self) -> Result<()> {
        if self.test.trim().is_empty()
            || [
                &self.test,
                &self.result,
                &self.unit,
                &self.range,
                &self.flag,
            ]
            .iter()
            .any(|v| !string(v, 512))
        {
            return Err(invalid());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedRow {
    pub key: String,
    pub included: bool,
    pub fields: Fields,
    pub exam_date: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserMark {
    pub page: String,
    #[serde(rename = "box")]
    pub bounds: [String; 4],
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub rows: Vec<ReviewedRow>,
    /// Editable transcriptions of dates and comments; the immutable draft retains supplier wording and locations.
    pub texts: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<UserMark>,
}
pub fn validate_draft(doc: &Value) -> Result<()> {
    if canonical::bytes(doc)?.len() > 900_000
        || doc["format"] != FORMAT
        || !doc["sha256"].as_str().is_some_and(hash)
        || !matches!(doc["media"].as_str(), Some("application/pdf" | "image/png" | "image/jpeg" | "image/heic"))
    {
        return Err(invalid());
    }
    let pages = doc["pages"]
        .as_array()
        .filter(|p| !p.is_empty() && p.len() <= 32)
        .ok_or_else(invalid)?;
    for (i, p) in pages.iter().enumerate() {
        if p["number"] != (i + 1).to_string() {
            return Err(invalid());
        }
        for k in ["width", "height"] {
            if !p[k]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .is_some_and(|f| f.is_finite() && f > 0.)
            {
                return Err(invalid());
            }
        }
        for (list, key) in [("blocks", "text"), ("notes", "text"), ("dates", "raw")] {
            for obj in p[list]
                .as_array()
                .filter(|b| b.len() <= 2500)
                .ok_or_else(invalid)?
            {
                word(obj, key, 4096)?;
                pos(&obj["box"])?;
                if list == "dates" {
                    word(obj, "value", 40)?;
                    if !matches!(obj["role"].as_str(), Some("exam" | "collection" | "report")) {
                        return Err(invalid());
                    }
                }
            }
        }
    }
    let mut ids = BTreeSet::new();
    for row in doc["rows"]
        .as_array()
        .filter(|r| r.len() <= 256)
        .ok_or_else(invalid)?
    {
        let key = row["key"].as_str().ok_or_else(invalid)?;
        let page = row["page"]
            .as_str()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|i| *i > 0 && *i <= pages.len())
            .ok_or_else(invalid)?;
        if !key.starts_with(&format!("{page}."))
            || key.len() > 24
            || !key.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            || !ids.insert(key)
            || !matches!(row["review"].as_str(), Some("READ" | "CHECK"))
        {
            return Err(invalid());
        }
        pos(&row["box"])?;
        for (k, v) in row["cells"].as_object().ok_or_else(invalid)? {
            if !matches!(k.as_str(), "test" | "result" | "unit" | "range" | "flag") {
                return Err(invalid());
            }
            pos(v)?;
        }
        serde_json::from_value::<Fields>(row["fields"].clone())
            .map_err(|_| invalid())?
            .validate()?;
    }
    Ok(())
}
pub fn validate_review(doc: &Value, v: &Review) -> Result<()> {
    let pages = doc["pages"].as_array().ok_or_else(invalid)?;
    if v.marks.len() > 32 {
        return Err(invalid());
    }
    for mark in &v.marks {
        if !pages.iter().any(|p| p["number"].as_str() == Some(mark.page.as_str())) {
            return Err(invalid());
        }
        pos(&serde_json::json!(mark.bounds))?;
    }
    let all = doc["rows"].as_array().ok_or_else(invalid)?;
    if v.rows.len() != all.len() || !v.rows.iter().any(|r| r.included) {
        return Err(invalid());
    }
    for (r, raw) in v.rows.iter().zip(all) {
        if raw["key"] != r.key {
            return Err(invalid());
        }
        r.fields.validate()?;
        if !r.exam_date.is_empty() {
            crate::provider_api::date(&r.exam_date).map_err(|_| invalid())?;
        }
    }
    let mut keys = BTreeSet::new();
    for p in doc["pages"].as_array().ok_or_else(invalid)? {
        for cat in ["dates", "notes"] {
            for (i, _) in p[cat].as_array().ok_or_else(invalid)?.iter().enumerate() {
                keys.insert(format!(
                    "{}.{cat}.{i}",
                    p["number"].as_str().ok_or_else(invalid)?
                ));
            }
        }
    }
    if v.texts.len() != keys.len()
        || v.texts
            .iter()
            .any(|(k, s)| !keys.contains(k) || !string(s, 4096))
    {
        return Err(invalid());
    }
    Ok(())
}
pub fn checked_media(bytes: &[u8]) -> Result<&'static str> {
    if bytes.is_empty() || bytes.len() > 10 * 1024 * 1024 {
        return Err(Error::new("FILE_SIZE_LIMIT"));
    }
    if bytes.starts_with(b"%PDF-") {
        Ok("application/pdf")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Ok("image/jpeg")
    } else if heic_still(bytes) {
        Ok("image/heic")
    } else {
        Err(Error::new("REPORT_FORMAT_UNSUPPORTED"))
    }
}

fn heic_still(bytes: &[u8]) -> bool {
    if bytes.len() < 16 || bytes.get(4..8) != Some(b"ftyp") {
        return false;
    }
    let size = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
    if !(16..=bytes.len()).contains(&size) || size % 4 != 0 {
        return false;
    }
    std::iter::once(&bytes[8..12]).chain(bytes[16..size].chunks_exact(4))
        .any(|brand| matches!(brand, b"heic" | b"heix" | b"hevc" | b"hevx"))
}
pub fn label_ok(s: &str) -> bool {
    !s.is_empty() && string(s, 512) && !s.contains(['/', '\\'])
}
