//! Bounded resource selection; never accepts executable rules or adapter-provided SQL.
use crate::{Definition, Error, Result, canonical};
#[derive(Clone)]
pub struct DefinitionSet {
    values: Vec<Definition>,
    digest: String,
}
impl DefinitionSet {
    pub fn admitted() -> Result<Self> {
        let values = crate::definitions()?;
        let digest = canonical::digest("definition/1", &canonical::value(&values)?)?;
        Ok(Self { values, digest })
    }
    pub fn select(&self, metric: &str) -> Result<&Definition> {
        self.values
            .iter()
            .find(|d| d.metric_id == metric)
            .ok_or_else(|| Error::new("UNKNOWN_METRIC"))
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn values(&self) -> &[Definition] {
        &self.values
    }
}
