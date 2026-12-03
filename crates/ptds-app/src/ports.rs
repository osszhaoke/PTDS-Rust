use crate::Result;
/// Implemented by host. Wall time is provenance; only monotonic time expires capabilities.
pub trait Clock {
    fn millis(&self) -> u64;
    fn utc(&self) -> String;
    fn oura_zone(&self) -> Result<String> { Err(crate::Error::new("OURA_VENDOR_ZONE_REQUIRED")) }
}
pub trait Ids {
    fn next(&self) -> Result<String>;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewKind {
    InteractiveUnverified,
    Engineering,
}
impl ReviewKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::InteractiveUnverified => "INTERACTIVE_UNVERIFIED",
            Self::Engineering => "ENGINEERING",
        }
    }
}
/// Only the host's actual terminal implementation is linked into the product CLI.
/// Engineering implementations live in test harnesses, not a CLI bypass flag.
pub trait Review {
    fn confirm(&mut self, operation: &str, request: &str, summary: &str) -> Result<ReviewKind>;
}
/// Fixed complete-space export view: implementations hold a persisted maintenance capability.
pub trait PackageRead {
    fn metadata(&mut self) -> Result<serde_json::Value>;
    fn page(&mut self, table: &str, offset: u64) -> Result<Vec<serde_json::Value>>;
    fn source(&mut self, id: &str) -> Result<(serde_json::Value, Option<Vec<u8>>)>;
}
/// Host-owned create-new staging sink; no paths or file handles reach the core.
pub trait PackageSink {
    fn start(&mut self, relative: &str) -> Result<()>;
    fn write(&mut self, bytes: &[u8]) -> Result<()>;
    fn finish(&mut self) -> Result<()>;
}
