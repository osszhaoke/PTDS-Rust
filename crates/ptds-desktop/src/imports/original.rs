use ptds_app::{Error, Result, ports::Clock};
use ptds_cli::connect_service::ConnectService;
use serde_json::{Value, json};

/// A correction has its own source. Resolve the immutable first revision through the
/// session before reading the bytes, so neither a path nor a caller-supplied source ID is used.
pub fn saved_original(service: &mut ConnectService, query: &Value, clock: &dyn Clock) -> Result<Value> {
    let invalid = || Error::new("INVALID_QUERY");
    let fields = query.as_object().filter(|fields| fields.len() == 2).ok_or_else(invalid)?;
    let id = fields.get("id").and_then(Value::as_str).ok_or_else(invalid)?;
    let revision = fields.get("revision").and_then(Value::as_str).ok_or_else(invalid)?;
    ptds_app::grants::id(id)?;
    if revision.parse::<u64>().ok().filter(|v| *v != 0 && v.to_string() == revision).is_none() {
        return Err(invalid());
    }
    let session = &service.flow.session;
    let utc = clock.utc();
    let store = &mut service.flow.store;
    let find = |revision: &str| json!({"observation":id, "revision":revision});
    let selected = store.observation_page(session, 0, &find(revision), false, &utc)?;
    if selected["total"] != "1" { return Err(Error::new("SOURCE_UNAVAILABLE")); }
    let base = if revision == "1" { selected } else {
        store.observation_page(session, 0, &find("1"), false, &utc)?
    };
    let original = &base["rows"][0];
    let kind = original["source_kind"].as_str();
    if original["row"]["nature"] != "SYNTHETIC" || !matches!(kind, Some("CSV" | "IMAGE_OCR")) {
        return Err(Error::new("ACTION_NOT_AVAILABLE"));
    }
    let source_id = original["source_id"].as_str().ok_or_else(invalid)?;
    let source = store.source(session, source_id, &utc)?;
    let digest = source.metadata["content_sha256"].as_str().ok_or_else(invalid)?;
    let csv = Some(digest) == option_env!("PTDS_REGULAR_CSV") ||
        option_env!("PTDS_REPORT_FIXTURES").unwrap_or_default().split(';')
            .filter_map(|item| item.split_once('=')).any(|(_, hash)| hash == digest);
    let png = Some(digest) == option_env!("PTDS_REGULAR_PNG") || super::exam_png(digest).is_some();
    if !(csv && kind == Some("CSV") || png && kind == Some("IMAGE_OCR")) {
        return Err(Error::new("IMPORT_BINDING"));
    }
    let commits = source.metadata["commits"].as_array().ok_or_else(invalid)?;
    let request = commits.iter().map(|commit| &commit["receipt"]).find(|r|
        r["source_id"] == source_id && r["status"] == "COMMITTED" &&
        r["observations"].as_array().is_some_and(|items| items.iter().any(|item|
            item["observation_id"] == id && item["revision"] == "1"))
    ).and_then(|r| r["request_id"].as_str()).ok_or_else(|| Error::new("SOURCE_UNAVAILABLE"))?;
    let bytes = source.original.ok_or_else(|| Error::new("SOURCE_UNAVAILABLE"))?;
    let mut result = json!({"id":id, "revision":revision, "request":request, "source":source_id});
    if csv {
        result["csv"] = json!(String::from_utf8(bytes).map_err(|_| Error::new("SOURCE_INTEGRITY_ERROR"))?);
    } else {
        result["png"] = json!(bytes);
    }
    let mut state = service.state();
    state["file_original"] = result;
    Ok(state)
}
