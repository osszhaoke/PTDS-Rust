//! PTDS-owned synthetic event format. No radio protocol, device identity or database.
use crate::{
    Error, Result, canonical,
    commands::Context,
    grants::{id, uint},
    ingest::{Candidate, ObservationData},
    ports::{Clock, Ids},
    source::{Locator, Original, SourceKind},
};
use ptds_core::grant::{MAX_BATCH_BYTES, MAX_BATCH_EVENTS, MAX_EVENT_BYTES};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeSet, VecDeque};
pub const FORMAT: &str = "PTDS-SYNTHETIC-EVENT/1";
pub const ADAPTER: &str = "PTDS_SYNTHETIC_REPLAY";
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Payload {
    pub format: String,
    pub metric_id: String,
    pub value: String,
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<crate::device_delivery::Origin>,
}
pub fn parse(bytes: &[u8]) -> Result<Payload> {
    if bytes.is_empty() || bytes.len() > MAX_EVENT_BYTES as usize {
        return Err(Error::new("EVENT_LIMIT"));
    }
    let p: Payload =
        serde_json::from_value(canonical::parse(bytes)?).map_err(|_| Error::new("EVENT_FORMAT"))?;
    if let Some(origin) = &p.origin {
        if p.format != crate::device_delivery::FORMAT {
            return Err(Error::new("EVENT_FORMAT"));
        }
        origin.validate(&p.value,&p.metric_id,&p.unit)?;
        return Ok(p);
    }
    if p.format != FORMAT {
        return Err(Error::new("EVENT_FORMAT"));
    }
    let defs = crate::definitions()?;
    let def = defs
        .iter()
        .find(|d| d.metric_id == p.metric_id)
        .ok_or_else(|| Error::new("UNKNOWN_METRIC"))?;
    if p.unit != def.from_unit {
        return Err(Error::new("UNIT_MISMATCH"));
    }
    let v = ptds_core::numeric::Decimal::parse(&p.value)?;
    if def.nonnegative && v.coefficient() < 0 {
        return Err(Error::new("INVALID_INPUT"));
    }
    Ok(p)
}
fn row(p: &Payload, location: Locator, locator_id: String) -> Result<ObservationData> {
    let mut result = ObservationData {
        metric_id: p.metric_id.clone(),
        value_state: "EXACT".into(),
        value: p.value.clone(),
        canonical_value: Some(ptds_core::numeric::Decimal::parse(&p.value)?.canonical()),
        unit: p.unit.clone(),
        time_kind: "UNKNOWN".into(),
        observed_at: String::new(),
        observed_date: String::new(),
        utc_offset: String::new(),
        time_key: "UNKNOWN".into(),
        nature: "SYNTHETIC".into(),
        trust_tier: "UNASSESSED".into(),
        trust_basis: String::new(),
        note: String::new(),
        location,
        ordinal: "1".into(),
        locator_id,
    };
    if let Some(origin)=&p.origin {
        result.note=origin.adapter.clone();
        if let Some(instant)=&origin.instant {
            result.time_kind="INSTANT".into();
            result.observed_at=instant.clone();
        } else {
            result.time_kind="DATE".into();
            result.observed_date=origin.day.clone();
            result.utc_offset=origin.offset.clone();
        }
        result.time_key=crate::time_profile::key(&result.time_kind,&result.observed_at,&result.observed_date,&result.utc_offset)?;
    }
    Ok(result)
}
/// Rebuild a received synthetic observation from the exact bytes and host locator.
/// A later approved version has its own source ID and retains the vendor event in the bytes.
pub fn candidate_at(bytes: Vec<u8>, p: &Payload, location: Locator) -> Result<Candidate> {
    let Locator::SyntheticEvent { event_id, .. } = &location else { return Err(Error::new("EVENT_LOCATOR")) };
    let event_id = event_id.clone();
    let locator_id = format!("{event_id}:locator:0");
    let row = row(&p, location.clone(), locator_id.clone())?;
    let candidate = Candidate {
        original: Original {
            original_id: event_id.to_owned(),
            media_type: "application/vnd.ptds.synthetic-event+json".into(),
            sha256: canonical::sha256(&bytes),
            byte_length: bytes.len().to_string(),
            dimensions: None,
            availability: "AVAILABLE".into(),
        },
        bytes,
        source_kind: SourceKind::SyntheticEvent,
        origin_kind: "GENERATED_EVENT".into(),
        rows: vec![row.clone()],
        base_rows: vec![row],
        locations: vec![location],
        locator_ids: vec![locator_id],
        extraction: None,
        edits: vec![],
        csv_bom: None,
    };
    candidate.validate()?;
    Ok(candidate)
}

#[derive(Clone, Debug)]
pub struct Event {
    pub event_id: String,
    pub observation_id: String,
    pub candidate: Candidate,
}
impl Event {
    pub fn receive(
        bytes: Vec<u8>,
        stream: &str,
        index: u64,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Self> {
        let p = parse(&bytes)?;
        id(stream)?;
        if index == 0 {
            return Err(Error::new("INVALID_RECEIVE_INDEX"));
        }
        let event_id = match &p.origin {Some(origin)=>origin.key(stream,"event")?,None=>ids.next()?};
        id(&event_id)?;
        let observation_id = match &p.origin {Some(origin)=>origin.key(stream,"observation")?,None=>ids.next()?};
        id(&observation_id)?;
        let location = Locator::SyntheticEvent {
            event_id: event_id.clone(),
            stream_id: stream.into(),
            receive_index: index.to_string(),
            host_receive_utc: clock.utc(),
            host_monotonic_ms: clock.millis().to_string(),
            clock_uncertainty: "UNKNOWN".into(),
            origin: "HOST".into(),
            device_id: None,
            device_time: None,
            device_sequence: None,
            absence_reason: "NOT_APPLICABLE_TO_SYNTHETIC_SOURCE".into(),
            byte_start: "0".into(),
            byte_end: bytes.len().to_string(),
        };
        let candidate = candidate_at(bytes, &p, location)?;
        Ok(Self {
            event_id,
            observation_id,
            candidate,
        })
    }
    pub fn record(&self) -> Result<Value> {
        self.validate()?;
        Ok(
            json!({"event_id":self.event_id,"source_id":self.event_id,"observation_id":self.observation_id,"payload_sha256":self.candidate.original.sha256,"byte_length":self.candidate.original.byte_length,"row":canonical::value(&self.candidate.rows[0])?}),
        )
    }
    pub fn validate(&self) -> Result<()> {
        id(&self.event_id)?;
        id(&self.observation_id)?;
        self.candidate.validate()?;
        if self.candidate.original.original_id != self.event_id {
            return Err(Error::new("EVENT_ID_MISMATCH"));
        }
        Ok(())
    }
}
pub fn validate_candidate(c: &Candidate) -> Result<()> {
    let p = parse(&c.bytes)?;
    if c.rows.len() != 1
        || c.base_rows.len() != 1
        || c.locations.len() != 1
        || c.locator_ids.len() != 1
        || c.rows != c.base_rows
    {
        return Err(Error::new("EVENT_SET"));
    }
    match &c.locations[0] {
        Locator::SyntheticEvent { event_id, .. } if event_id == &c.original.original_id => {}
        _ => return Err(Error::new("EVENT_LOCATOR")),
    }
    if c.locator_ids[0] != format!("{}:locator:0", c.original.original_id)
        || row(&p, c.locations[0].clone(), c.locator_ids[0].clone())? != c.rows[0]
    {
        return Err(Error::new("EVENT_AUTHORITY_MISMATCH"));
    }
    c.locations[0].validate(c.bytes.len(), None)?;
    Ok(())
}
#[derive(Clone, Debug)]
pub struct Batch {
    pub request_id: String,
    pub grant_id: String,
    pub grant_revision: u64,
    pub connection_generation: u64,
    pub context: Context,
    pub events: Vec<Event>,
}
impl Batch {
    pub fn describe(&self) -> Result<Value> {
        id(&self.request_id)?;
        id(&self.grant_id)?;
        if self.events.is_empty()
            || self.events.len() > MAX_BATCH_EVENTS as usize
            || self.grant_revision == 0
            || self.connection_generation == 0
        {
            return Err(Error::new("BATCH_LIMIT"));
        }
        let members = self
            .events
            .iter()
            .map(Event::record)
            .collect::<Result<Vec<_>>>()?;
        let ids = self
            .events
            .iter()
            .map(|e| e.event_id.as_str())
            .collect::<BTreeSet<_>>();
        let obs = self
            .events
            .iter()
            .map(|e| e.observation_id.as_str())
            .collect::<BTreeSet<_>>();
        if ids.len() != self.events.len() || obs.len() != self.events.len() {
            return Err(Error::new("DUPLICATE_EVENT"));
        }
        let body = json!({"request_id":self.request_id,"grant_id":self.grant_id,"grant_revision":self.grant_revision.to_string(),"connection_generation":self.connection_generation.to_string(),"context":canonical::value(&self.context)?,"members":members,"format":FORMAT});
        if canonical::bytes(&body)?.len() as u64 + self.raw_bytes() > MAX_BATCH_BYTES {
            return Err(Error::new("BATCH_LIMIT"));
        }
        Ok(body)
    }
    pub fn digest(&self) -> Result<String> {
        canonical::digest("command/1", &self.describe()?)
    }
    pub fn raw_bytes(&self) -> u64 {
        self.events
            .iter()
            .map(|e| e.candidate.bytes.len() as u64)
            .sum()
    }
    pub fn validate_stream(&self, stream: &str, metrics: &[String]) -> Result<()> {
        self.describe()?;
        for event in &self.events {
            let row = &event.candidate.rows[0];
            if !metrics.contains(&row.metric_id) {
                return Err(Error::new("GRANT_SCOPE_MISMATCH"));
            }
            match &row.location {
                Locator::SyntheticEvent {
                    stream_id,
                    receive_index,
                    ..
                } if stream_id == stream && uint(receive_index)? > 0 => {}
                _ => return Err(Error::new("GRANT_SCOPE_MISMATCH")),
            }
        }
        Ok(())
    }
}
/// Exactly two volatile batches; a full queue leaves the producer's batch unaccepted.
#[derive(Default)]
pub struct Queue {
    batches: VecDeque<Batch>,
}
impl Queue {
    pub fn push(&mut self, batch: Batch) -> Result<&'static str> {
        let digest = batch.digest()?;
        for old in &self.batches {
            if old.request_id == batch.request_id {
                return if old.digest()? == digest {
                    Ok("ALREADY_QUEUED_VOLATILE")
                } else {
                    Err(Error::new("REQUEST_CONFLICT"))
                };
            }
            for e in &batch.events {
                if let Some(known) = old.events.iter().find(|o| o.event_id == e.event_id) {
                    return if known.record()? == e.record()? {
                        Err(Error::new("EVENT_ALREADY_QUEUED_QUERY_ORIGINAL_BATCH"))
                    } else {
                        Err(Error::new("EVENT_CONFLICT"))
                    };
                }
            }
        }
        if self.batches.len() == 2 {
            return Err(Error::new("BACKPRESSURE"));
        }
        self.batches.push_back(batch);
        Ok("QUEUED_VOLATILE")
    }
    pub fn pop(&mut self) -> Option<Batch> {
        self.batches.pop_front()
    }
    pub fn len(&self) -> usize {
        self.batches.len()
    }
    pub fn is_empty(&self) -> bool {
        self.batches.is_empty()
    }
    pub fn clear(&mut self) -> usize {
        let n = self.batches.len();
        self.batches.clear();
        n
    }
    pub fn contains_request(&self, id: &str) -> bool {
        self.batches.iter().any(|b| b.request_id == id)
    }
}
