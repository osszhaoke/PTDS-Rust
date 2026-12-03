//! Device capability for the engineering partner-push and phone-bridge inputs.
use super::*;
use crate::commands::Context;
use serde_json::{Value, json};

pub fn request(brand: &str, target: &str, context: &Context) -> Result<Value> {
    let capability = match brand {
        "GARMIN" => "SYNTHETIC_PARTNER_PUSH",
        "SOMA" => "SYNTHETIC_IPHONE_BRIDGE",
        _ => return Err(Error::new("SOURCE_NOT_ADMITTED")),
    };
    Ok(json!({"format":"PTDS-ENGINEERING-BRAND-CAPABILITY/1","brand":brand,"capability":capability,
        "destination":target,"space":context.space,"principal":context.principal,"branch":context.branch}))
}

pub fn check(raw: &[u8], expected: &Value, key: &str, now: u64) -> Result<()> {
    if raw.len()>8192 || !engineering_release_key(key) { return Err(Error::new("DEVICE_CAPABILITY_BINDING")); }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Envelope { grant: Grant, signature: String }
    #[derive(Serialize,Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Grant { request: Value, issued_unix: String, expires_unix: String }
    let doc:Envelope=serde_json::from_slice(raw).map_err(|_|Error::new("DEVICE_CAPABILITY_BINDING"))?;
    let bytes=canonical::bytes(&canonical::value(&doc.grant)?)?;
    UnparsedPublicKey::new(&ED25519, unhex(key)?).verify(&bytes, &unhex(&doc.signature)?)
        .map_err(|_|Error::new("DEVICE_CAPABILITY_BINDING"))?;
    if &doc.grant.request!=expected { return Err(Error::new("DEVICE_CAPABILITY_BINDING")); }
    let start=crate::grants::uint(&doc.grant.issued_unix)?;
    let end=crate::grants::uint(&doc.grant.expires_unix)?;
    if !(start..end).contains(&now) || end-start>366*86400 { return Err(Error::new("DEVICE_CAPABILITY_EXPIRED")); }
    Ok(())
}
