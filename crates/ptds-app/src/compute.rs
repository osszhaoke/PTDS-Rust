use crate::{
    Error, Result, canonical,
    commands::{Context, StoredObservation},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub job_id: String,
    pub context: Context,
    pub data_revision: String,
    pub definitions_digest: String,
    pub observations: Vec<StoredObservation>,
    pub explicit_ref: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub job_id: String,
    pub input_digest: String,
    pub data_revision: String,
    pub definitions_digest: String,
    pub explicit_ref: Option<String>,
    pub results: Vec<serde_json::Value>,
    pub status: String,
}
pub fn calculate(snapshot: &Snapshot, cancel: &dyn Fn() -> bool) -> Result<Run> {
    let mut groups: BTreeMap<(String, String, String), Vec<_>> = BTreeMap::new();
    for (i, s) in snapshot.observations.iter().enumerate() {
        if i % 256 == 0 && cancel() {
            return Err(Error::new("CANCELLED"));
        }
        if s.status == "ACTIVE" {
            groups
                .entry((
                    s.row.metric_id.clone(),
                    s.row.nature.clone(),
                    s.row.time_key.clone(),
                ))
                .or_default()
                .push(s)
        }
    }
    let definitions = crate::definitions()?;
    let mut results = Vec::new();
    let mut found = snapshot.explicit_ref.is_none();
    for ((metric, nature, time), rows) in groups {
        let explicit = snapshot.explicit_ref.as_deref();
        if let Some(id) = explicit {
            if !rows.iter().any(|r| r.observation_id == id) {
                continue;
            }
            found = true;
        }
        let def = definitions
            .iter()
            .find(|d| d.metric_id == metric)
            .ok_or_else(|| Error::new("UNKNOWN_METRIC"))?;
        let inputs = rows
            .iter()
            .map(|r| {
                r.row.observation(
                    r.observation_id.clone(),
                    r.revision
                        .parse()
                        .map_err(|_| Error::new("VERSION_CONFLICT"))?,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        let calculated =
            ptds_core::selection::calculate(&def.validate()?, &inputs, explicit, cancel)?;
        let (status, value, rounded) = match calculated.result {
            ptds_core::model::ResultValue::Exact { value, rounded } => {
                ("EXACT", Some(value.canonical()), rounded)
            }
            ptds_core::model::ResultValue::Missing => ("MISSING", None, false),
            ptds_core::model::ResultValue::Unknown => ("UNKNOWN", None, false),
            ptds_core::model::ResultValue::Conflict => ("CONFLICT", None, false),
        };
        let refs = |r: Vec<ptds_core::model::InputRef>| {
            r.into_iter().map(|x|serde_json::json!({"observation_id":x.id,"revision":x.revision.to_string()})).collect::<Vec<_>>()
        };
        results.push(serde_json::json!({"metric_id":metric,"nature":nature,"time_key":time,"definition_id":def.id,"definition_version":def.version,"unit":def.to_unit,"status":status,"value":value,"rounded":rounded,"inputs":refs(calculated.inputs),"excluded":refs(calculated.excluded)}));
    }
    if !found {
        return Err(Error::new("REFERENCE_UNKNOWN"));
    }
    Ok(Run {
        job_id: snapshot.job_id.clone(),
        input_digest: canonical::digest("input/1", &canonical::value(snapshot)?)?,
        data_revision: snapshot.data_revision.clone(),
        definitions_digest: snapshot.definitions_digest.clone(),
        explicit_ref: snapshot.explicit_ref.clone(),
        results,
        status: "COMPUTED".into(),
    })
}
