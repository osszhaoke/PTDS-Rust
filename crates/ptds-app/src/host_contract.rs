//! HOST/1 DTOs carry decisions, never reusable core capabilities.
use serde::{Deserialize, Serialize};
pub const STORAGE_SCHEMA: i64 = 8;
pub const STORAGE_CONTRACT: &str = "0.9.0";
/// The locally upgraded Health7 space has no corresponding portable package.
pub const HEALTH_STORAGE_SCHEMA: i64 = 9;
pub const HEALTH_STORAGE_CONTRACT: &str = "0.10.0";
pub const DUAL_STORAGE_SCHEMA: i64 = 10;
pub const DUAL_STORAGE_CONTRACT: &str = "0.11.0";
/// A space which added WHOOP before the first Oura grant has its own signed migration.
pub const WHOOP_FIRST_SCHEMA: i64 = 12;
pub const WHOOP_FIRST_CONTRACT: &str = "0.13.0";
pub fn is_dual_schema(schema: i64) -> bool {
    matches!(schema, DUAL_STORAGE_SCHEMA | WHOOP_FIRST_SCHEMA)
}
pub fn is_health_schema(schema: i64) -> bool {
    schema == HEALTH_STORAGE_SCHEMA || is_dual_schema(schema)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReviewResponse {
    pub challenge: String,
    pub candidate_revision: String,
    pub digest: String,
    pub selection_digest: String,
    pub operation: String,
    pub request_id: String,
    pub decision: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewDto {
    pub protocol: String,
    pub response: ReviewResponse,
    pub candidate: serde_json::Value,
    pub selected: Vec<String>,
    pub excluded: Vec<String>,
    pub context: crate::commands::Context,
    pub entire_original_retained: bool,
}
// HOST/1 remains the existing CSV/image review transport; continuous grants are CLI/Store only.
pub fn capabilities() -> serde_json::Value {
    serde_json::json!({"protocol":"HOST/1","schema":STORAGE_SCHEMA.to_string(),"contract":STORAGE_CONTRACT,"sources":["CSV","IMAGE_OCR"],"grant":false,"numeric":"NUM-DEC18-S6/1","time":"TIME-FIXED-OFFSET/1"})
}

/// Current new-space identity; historical packages retain their own version rules.
pub const STORAGE_POLICY: &str = "R02-PROFILE/4";
pub const ASSET_PROFILE: &str = "PTDS-ASSET-PROFILE/4";
