//! A user-authored entry keeps the original label, stable field identity and explicit units.
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub id: String,
    pub name: String,
    pub value: String,
    pub unit: String,
    pub metric: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    pub title: String,
    pub day: String,
    pub time: Option<String>,
    pub offset: String,
    pub note: String,
    pub fields: Vec<Field>,
}
fn valid_text(value: &str, max: usize, multiline: bool) -> bool {
    value.chars().count() <= max && !value.chars().any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\t')))
}
impl Form {
    pub fn validate(&self) -> Result<()> {
        let invalid = || Error::new("MANUAL_INPUT_INVALID");
        crate::provider_api::date(&self.day)?;
        crate::time_profile::offset(&self.offset)?;
        if let Some(time) = &self.time {
            let b = time.as_bytes();
            if b.len()!=5 || b[2]!=b':' || ![b[0],b[1],b[3],b[4]].iter().all(u8::is_ascii_digit)
                || &b[..2]>b"23" || &b[3..]>b"59" { return Err(invalid()); }
        }
        if self.title.trim().is_empty() || !valid_text(&self.title, 120, false)
            || !valid_text(&self.note, 4096, true) || self.fields.len()>32
            || (self.note.trim().is_empty() && self.fields.is_empty()) { return Err(invalid()); }
        let mut ids = BTreeSet::new();
        let definitions=crate::definitions()?;
        for field in &self.fields {
            crate::grants::id(&field.id)?;
            if !ids.insert(&field.id) || field.name.trim().is_empty() || !valid_text(&field.name,96,false)
                || field.unit.trim().is_empty() || !valid_text(&field.unit,24,false) {
                return Err(invalid());
            }
            let n=ptds_core::numeric::Decimal::parse(&field.value).map_err(|_|invalid())?;
            if let Some(metric)=&field.metric {
                let d=definitions.iter().find(|d|d.metric_id==*metric && d.from_unit==field.unit).ok_or_else(invalid)?;
                if d.nonnegative && n.canonical().starts_with('-') { return Err(invalid()); }
            }
        }
        Ok(())
    }
}
pub fn is_action(operation: &str) -> bool {
    matches!(operation, "MANUAL_SAVE"|"MANUAL_CORRECT"|"MANUAL_RETRACT")
}
