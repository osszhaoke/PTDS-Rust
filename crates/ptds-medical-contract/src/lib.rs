//! Wire boundary for offline candidate preview. All inputs in this release are synthetic.
mod canonical;
pub use canonical::{bytes as canonical_bytes, sha256};
mod preview;
mod value;
pub use preview::*;
pub use value::*;

pub const VALUE_SCHEMA: &str = "P0-VALUE/1";
pub const PREVIEW_SCHEMA: &str = "P0-NORM/1";

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Error {
    pub code: &'static str,
}
impl Error {
    pub const fn new(code: &'static str) -> Self {
        Self { code }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code)
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

pub fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    // PTDS-C14N/1 bounds nesting and rejects duplicate keys and number literals.
    serde_json::from_value(canonical::parse(bytes)?)
        .map_err(|_| Error::new("UNSUPPORTED_VERSION_OR_SHAPE"))
}
pub fn digest<T: serde::Serialize>(domain: &str, object: &T) -> Result<String> {
    canonical::digest("preview/1", &canonical::value(&(domain, object))?)
}
pub fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
}
