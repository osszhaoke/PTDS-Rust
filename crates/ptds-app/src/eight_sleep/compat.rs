//! Read-only projection of an authenticated person's seven-day response.
use super::{Reading, invalid, number};
use crate::{Result, canonical, garmin_personal::Interval, provider_api::date, time_profile};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use time::{OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

pub const ROUTE: &str = "PERSONAL_COMPAT_V1";
pub const BATCH: usize = 128;
const CAPACITY: usize = 65536;
fn id(v: &Value) -> Result<String> {
    let val = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) if n.is_u64() => n.to_string(),
        _ => return Err(invalid()),
    };
    if val.is_empty()
        || val.len() > 128
        || !val
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
    {
        return Err(invalid());
    }
    Ok(val)
}
pub fn subject_id(v: &Value) -> Result<String> {
    canonical::digest("input/1", &json!(["EIGHT_ACCOUNT", id(v)?]))
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub subject: String,
    pub beds: BTreeSet<(String, String)>,
}
impl Account {
    pub fn validate(&self) -> Result<()> {
        if self.subject.len() != 64
            || !self.subject.bytes().all(|b| b.is_ascii_hexdigit())
            || self.beds.len() > 32
        {
            return Err(invalid());
        }
        for (device, side) in &self.beds {
            id(&json!(device))?;
            if !matches!(side.as_str(), "left" | "right") {
                return Err(invalid());
            }
        }
        Ok(())
    }
    pub fn discover(auth: &Value, me: &Value, devices: &[Value]) -> Result<Self> {
        let subject = subject_id(auth)?;
        if subject_id(&me["userId"])? != subject {
            return Err(crate::Error::new("EIGHT_ACCOUNT_MISMATCH"));
        }
        let mut beds = BTreeSet::new();
        for device in devices {
            let device_id = id(&device["deviceId"])?;
            for side in ["left", "right"] {
                let field = format!("{side}UserId");
                if !device[&field].is_null() && subject_id(&device[&field])? == subject {
                    beds.insert((device_id.clone(), side.to_owned()));
                }
            }
        }
        let a = Self { subject, beds };
        a.validate()?;
        Ok(a)
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Kind {
    Day,
    Session,
    Point,
    Snapshot,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub subject: String,
    pub kind: Kind,
    pub session: Option<String>,
    pub device: Option<String>,
    pub at: Option<String>,
    pub started: Option<String>,
    pub ended: Option<String>,
    pub processing: Option<bool>,
    pub field_path: String,
    pub source_field: String,
    pub source_value: String,
    pub source_time: Option<String>,
}
pub(super) fn instant(v: &Value) -> Result<String> {
    let time = if let Some(n) = v.as_i64() {
        OffsetDateTime::from_unix_timestamp(n).map_err(|_| invalid())?
    } else {
        OffsetDateTime::parse(v.as_str().ok_or_else(invalid)?, &Rfc3339).map_err(|_| invalid())?
    };
    let text = time
        .to_offset(UtcOffset::UTC)
        .format(&Rfc3339)
        .map_err(|_| invalid())?;
    time_profile::key("INSTANT", &text, "", "")?;
    Ok(text)
}
pub fn identity(day: &str, side: &str, field: &str, e: &Evidence) -> Result<String> {
    canonical::digest(
        "input/1",
        &json!([
            ROUTE,
            e.subject,
            e.kind,
            if matches!(e.kind, Kind::Day) {
                Some(day)
            } else {
                None
            },
            e.session,
            e.device,
            side,
            field,
            e.at
        ]),
    )
}
impl Evidence {
    /// Compare two versions of the same business identity in source units.
    pub fn same_context(&self, other: &Self, day: &str, other_day: &str) -> bool {
        self.kind == other.kind
            && (self.kind == Kind::Snapshot || day == other_day)
            && (self.processing, &self.started, &self.ended)
                == (other.processing, &other.started, &other.ended)
    }

    pub fn validate(&self, day: &str, side: &str, tool: &str, field: &str) -> Result<()> {
        date(day)?;
        if self.subject.len() != 64
            || !self.subject.bytes().all(|b| b.is_ascii_hexdigit())
            || self.source_value.len() > 72
            || self.source_field != field
            || super::field_definition(field, true).0 == "UNCLASSIFIED"
        {
            return Err(invalid());
        }
        for t in [&self.at, &self.started, &self.ended].into_iter().flatten() {
            time_profile::key("INSTANT", t, "", "")?;
        }
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.len() > 160 || s.is_empty() || s.chars().any(char::is_control))
        {
            return Err(invalid());
        }
        let attribution = matches!(
            (side, &self.device),
            ("account", None) | ("left" | "right", Some(_))
        );
        let ok = match self.kind {
            Kind::Day => {
                tool == "account_trends"
                    && attribution
                    && self.at.is_none()
                    && self.session.is_none()
                    && matches!(field, "dayHrvMs" | "dayBreathsPerMinute")
            }
            Kind::Session => {
                tool == "account_trends"
                    && attribution
                    && self.session.is_some()
                    && self.at.is_none()
                    && matches!(field, "sessionProcessing" | "sessionPresenceSeconds")
            }
            Kind::Point => {
                tool == "account_trends"
                    && attribution
                    && self.session.is_some()
                    && self.at.is_some()
                    && matches!(field, "heartRate" | "tempRoomC" | "tempBedC")
            }
            Kind::Snapshot => {
                tool == "device_state"
                    && self.session.is_none()
                    && self.at.is_none()
                    && self.device.is_some()
                    && matches!(side, "left" | "right")
                    && matches!(field, "currentDeviceLevel" | "targetDeviceLevel")
            }
        };
        let path = match field {
            "dayHrvMs" => "sleepQualityScore.hrv.current".into(),
            "dayBreathsPerMinute" => "sleepQualityScore.respiratoryRate.current".into(),
            "heartRate" | "tempRoomC" | "tempBedC" => format!("sessions.timeseries.{field}"),
            "sessionProcessing" => "sessions.processing".into(),
            "sessionPresenceSeconds" => "sessions.presenceStart+presenceEnd".into(),
            "currentDeviceLevel" => format!("{side}HeatingLevel"),
            "targetDeviceLevel" => format!("{side}TargetHeatingLevel"),
            _ => return Err(invalid()),
        };
        if self.field_path != path || !ok {
            return Err(invalid());
        }
        if let Some(d) = &self.device {
            id(&json!(d))?;
        }
        if self.kind == Kind::Point {
            let raw: Value = serde_json::from_str(self.source_time.as_deref().ok_or_else(invalid)?)
                .map_err(|_| invalid())?;
            if Some(instant(&raw)?) != self.at {
                return Err(invalid());
            }
        }
        Ok(())
    }
    pub fn permitted(&self, a: &Account, side: &str) -> bool {
        self.subject == a.subject
            && match &self.device {
                Some(device) => a.beds.contains(&(device.clone(), side.to_owned())),
                None => self.kind != Kind::Snapshot && side == "account",
            }
    }
    pub fn measured(&self) -> Result<String> {
        let v: Value = serde_json::from_str(&self.source_value).map_err(|_| invalid())?;
        if self.source_field == "sessionProcessing" {
            return v
                .as_bool()
                .map(|b| if b { "1".into() } else { "0".into() })
                .ok_or_else(invalid);
        }
        if self.source_field == "sessionPresenceSeconds" {
            let bounds = |s: &Option<String>| {
                OffsetDateTime::parse(s.as_deref().ok_or_else(invalid)?, &Rfc3339)
                    .map_err(|_| invalid())
            };
            let duration = (bounds(&self.ended)? - bounds(&self.started)?).whole_seconds();
            if duration < 0 || v.as_i64() != Some(duration) {
                return Err(invalid());
            }
        }
        if self.kind == Kind::Snapshot && !v.as_i64().is_some_and(|n| (-100..=100).contains(&n)) {
            return Err(invalid());
        }
        number(&v)
    }
}
#[derive(Debug, Default)]
pub struct WindowRows {
    pub sources: Vec<super::owned_fields::SourceRecord>,
    pub rows: Vec<Reading>,
    pub outcome: &'static str,
    completed: Option<CompletedEmptyDays>,
}

/// Constructed only from a scoped trends response, before a window is split into batches.
#[derive(Debug)]
pub struct CompletedEmptyDays {
    subject: String,
    period: Interval,
    days: BTreeMap<String, &'static str>,
    proof: String,
}

impl CompletedEmptyDays {
    pub fn subject(&self) -> &str { &self.subject }
    pub fn days(&self) -> &BTreeMap<String, &'static str> { &self.days }
    pub fn proof(&self) -> &str { &self.proof }
}

pub struct ImportWindow {
    sources: Vec<super::owned_fields::SourceRecord>,
    rows: Vec<Reading>,
    digest: String,
    kind: &'static str,
    outcome: &'static str,
    period: Interval,
    completed: Option<CompletedEmptyDays>,
}
impl ImportWindow {
    pub fn completed_empty_days(&self) -> Option<&CompletedEmptyDays> { self.completed.as_ref() }
    pub fn sources(&self)->&[super::owned_fields::SourceRecord] { &self.sources }
    pub fn rows(&self) -> &[Reading] {
        &self.rows
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn kind(&self) -> &str {
        self.kind
    }
    pub fn outcome(&self) -> &str {
        self.outcome
    }
    pub fn period(&self) -> &Interval {
        &self.period
    }
}
impl WindowRows {
    /// A partial HTTP representation can contain useful rows, but cannot certify absence.
    pub fn with_transport_completion(mut self, complete: bool) -> Self {
        if !complete {
            self.completed = None;
            if self.outcome == "CONFIRMED_EMPTY" { self.outcome = "PARTIAL_FIELDS"; }
        }
        self
    }

    pub fn prepare(self, period: &Interval, kind: &'static str) -> Result<ImportWindow> {
        if self.completed.as_ref().is_some_and(|p| kind != "sleep" || &p.period != period) {
            return Err(invalid());
        }
        if !matches!(kind, "device" | "sleep")
            || self.rows.iter().any(|r| {
                r.evidence
                    .as_ref()
                    .is_none_or(|e| (e.kind == Kind::Snapshot) != (kind == "device"))
            })
        {
            return Err(invalid());
        }
        let data = serde_json::to_vec(&(ROUTE, kind, period, &self.rows, &self.sources, self.outcome))
            .map_err(|_| invalid())?;
        Ok(ImportWindow {
            completed: self.completed,
            sources: self.sources,
            rows: self.rows,
            outcome: self.outcome,
            kind,
            period: period.clone(),
            digest: canonical::sha256(&data),
        })
    }
}

const OWNER_FIELDS: [&str; 4] = ["userId", "ownerId", "ownerUserId", "accountUserId"];

#[derive(PartialEq, Eq)]
enum RecordOwner {
    Current,
    Other,
    Unresolved,
}

fn record_owner(object: &Value, account: &Account) -> RecordOwner {
    let mut owner = None;
    for raw in OWNER_FIELDS.iter().filter_map(|field| object.get(field)) {
        let Ok(subject) = subject_id(raw) else { return RecordOwner::Unresolved };
        if owner.as_ref().is_some_and(|known| known != &subject) {
            return RecordOwner::Unresolved;
        }
        owner = Some(subject);
    }
    // A child without an explicit owner inherits the admitted parent scope.
    if owner.as_ref().is_some_and(|subject| subject != &account.subject) {
        RecordOwner::Other
    } else {
        RecordOwner::Current
    }
}

pub(super) fn belongs(object: &Value, a: &Account) -> Result<bool> {
    Ok(record_owner(object, a) == RecordOwner::Current)
}
#[derive(Clone, Default)]
pub(super) struct SleepScope {
    pub(super) device: Option<String>,
    pub(super) side: Option<String>,
}
impl SleepScope {
    pub(super) fn side(&self) -> &str {
        self.side.as_deref().unwrap_or("account")
    }
    // A child may refine an account scope, but cannot replace an existing bed attribution.
    pub(super) fn child(&self, value: &Value, account: &Account) -> Option<Self> {
        let mut scope = self.clone();
        if let Some(raw) = value.get("deviceId") {
            let device = id(raw).ok()?;
            if scope.device.as_ref().is_some_and(|known| known != &device) {
                return None;
            }
            scope.device = Some(device);
        }
        for field in ["side", "bedSide"] {
            if let Some(raw) = value.get(field) {
                let side = raw.as_str().filter(|s| matches!(*s, "left" | "right"))?;
                if scope.side.as_deref().is_some_and(|known| known != side) {
                    return None;
                }
                scope.side = Some(side.into());
            }
        }
        match (&scope.device, &scope.side) {
            (None, None) => Some(scope),
            (Some(device), Some(side))
                if account.beds.contains(&(device.clone(), side.clone())) =>
            {
                Some(scope)
            }
            _ => None,
        }
    }
}

struct Builder {
    sources: Vec<super::owned_fields::SourceRecord>,
    limit: Interval,
    subject: String,
    rows: BTreeMap<String, Reading>,
    processing: bool,
    supported: bool,
    unsupported: bool,
    insufficient: bool,
}
impl Builder {
    fn new(a: &Account, period: &Interval) -> Result<Self> {
        a.validate()?;
        period.validate()?;
        if (date(&period.end)? - date(&period.start)?).whole_days() > 6 {
            return Err(invalid());
        }
        Ok(Self {
            sources: Vec::new(),
            limit: period.clone(),
            subject: a.subject.clone(),
            rows: BTreeMap::new(),
            processing: false,
            supported: false,
            unsupported: false,
            insufficient: false,
        })
    }
    fn scope(
        &mut self,
        parent: &SleepScope,
        value: &Value,
        account: &Account,
    ) -> Result<Option<SleepScope>> {
        if !belongs(value, account)? {
            return Ok(None);
        }
        let scope = parent.child(value, account);
        self.insufficient |= scope.is_none();
        Ok(scope)
    }
    fn emit(
        &mut self,
        day: &str,
        side: &str,
        path: &str,
        key: &str,
        value: &Value,
        mut e: Evidence,
    ) -> Result<()> {
        e.field_path = path.into();
        e.source_value = value.to_string();
        e.source_field = key.to_owned();
        let tool = if e.kind == Kind::Snapshot {
            "device_state"
        } else {
            "account_trends"
        };
        e.validate(day, side, tool, key)?;
        let (metric, unit) = super::field_definition(key, true);
        let row = Reading {
            day: day.into(),
            key: key.into(),
            path: path.into(),
            tool: tool.into(),
            source_unit: Some(unit.into()),
            side: side.into(),
            metric: metric.into(),
            unit: unit.into(),
            value: e.measured()?,
            evidence: Some(e.clone()),
        };
        let identity = identity(day, side, key, &e)?;
        if let Some(old) = self.rows.get_mut(&identity) {
            let prior = old.evidence.as_ref().ok_or_else(invalid)?;
            if old.value != row.value || !e.same_context(prior, day, &old.day) {
                return Err(crate::Error::new("EIGHT_CONFLICTING_RECORD"));
            }
            // Keep one actual source spelling regardless of the ordering of an equivalent pair.
            if (&e.source_time, &e.source_value) < (&prior.source_time, &prior.source_value) {
                *old = row;
            }
        } else {
            self.rows.insert(identity, row);
        }
        if self.rows.len() > CAPACITY {
            return Err(crate::Error::new("EIGHT_WINDOW_LIMIT"));
        }
        Ok(())
    }
    fn evidence(&self, kind: Kind) -> Evidence {
        Evidence {
            subject: self.subject.clone(),
            kind,
            session: None,
            device: None,
            at: None,
            started: None,
            ended: None,
            processing: None,
            field_path: String::new(),
            source_field: String::new(),
            source_value: String::new(),
            source_time: None,
        }
    }
    fn finish(self) -> WindowRows {
        let outcome = if self.insufficient {
            "IDENTITY_INSUFFICIENT"
        } else if self.processing {
            "PROCESSING"
        } else if self.unsupported && !self.rows.is_empty() {
            "PARTIAL_FIELDS"
        } else if self.unsupported {
            "UNSUPPORTED_FIELDS"
        } else if !self.rows.is_empty() {
            "READ"
        } else if self.supported {
            "CONFIRMED_EMPTY"
        } else {
            "UNSUPPORTED_FIELDS"
        };
        WindowRows {
            completed: None,
            sources: self.sources,
            outcome,
            rows: self.rows.into_values().collect(),
        }
    }
}
fn optional_time(v: &Value, key: &str) -> Result<Option<String>> {
    v.get(key).filter(|v| !v.is_null()).map(instant).transpose()
}
fn processing(v: &Value) -> Result<Option<bool>> {
    v.get("processing")
        .filter(|v| !v.is_null())
        .map(|v| v.as_bool().ok_or_else(invalid))
        .transpose()
}

// A bare empty array identifies an individual day only for an exact one-day request.
// For a wider response, certify only a uniquely dated, account-scoped empty day.
fn terminal_trends_envelope(body: &Value) -> bool {
    body.as_object().is_some_and(|object| object.iter().all(|(key, value)| match key.as_str() {
        "days" => true,
        name if OWNER_FIELDS.contains(&name) => true,
        "hasMore" | "has_more" | "partial" | "processing" => value.as_bool() == Some(false),
        "nextCursor" | "nextPageToken" | "next" => value.is_null(),
        "complete" => value.as_bool() == Some(true),
        _ => false,
    }))
}

fn completed_days(account: &Account, period: &Interval, body: &Value) -> Result<Option<CompletedEmptyDays>> {
    let days = body["days"].as_array().ok_or_else(invalid)?;
    let object = body.as_object().ok_or_else(invalid)?;
    let mut evidence = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut ambiguous_days = BTreeSet::new();
    if days.is_empty() && period.start == period.end {
        evidence.insert(period.start.clone(), "SINGLE_DAY_EMPTY_ARRAY");
    }
    for item in days {
        let owner = record_owner(item, account);
        if owner == RecordOwner::Other {
            continue;
        }
        // An unresolved owner can call a day into question, but cannot supply
        // evidence that it is empty. Clearly foreign rows never claim local dates.
        // A contradictory record could refer to either day. Neither can be
        // certified empty by another item in this same response, in any order.
        let date_field = match (item.get("day"), item.get("date")) {
            (Some(day), Some(date)) if day != date => {
                ambiguous_days.extend([day.as_str(), date.as_str()].into_iter().flatten());
                continue;
            }
            (Some(field), _) | (_, Some(field)) => field,
            (None, None) => continue,
        };
        let Some(day) = date_field.as_str() else { continue };
        if !seen.insert(day) { ambiguous_days.insert(day); }
        let allowed = item.as_object().is_some_and(|o| o.keys().all(|k|
            OWNER_FIELDS.contains(&k.as_str()) || matches!(k.as_str(), "day" | "date" | "sessions" | "processing")));
        if allowed && owner == RecordOwner::Current && item.get("processing").is_none_or(|v| v.as_bool() == Some(false))
            && item["sessions"].as_array().is_some_and(Vec::is_empty) {
            evidence.insert(day.to_owned(), "DATED_EMPTY_SESSIONS");
        }
    }
    for day in ambiguous_days { evidence.remove(day); }
    if evidence.is_empty() { return Ok(None); }
    let terminal_fields: BTreeMap<_,_> = object.iter().filter(|(key,_)| key.as_str() != "days").collect();
    let proof = canonical::digest("input/1", &json!([ROUTE, "trends/empty-day/1", account.subject, period, terminal_fields, evidence]))?;
    Ok(Some(CompletedEmptyDays { subject:account.subject.clone(), period:period.clone(), days:evidence, proof }))
}

pub fn trends(
    a: &Account,
    bound_subject: &str,
    period: &Interval,
    body: &Value,
) -> Result<WindowRows> {
    if a.subject != bound_subject || !belongs(body, a)? {
        return Err(crate::Error::new("EIGHT_ACCOUNT_MISMATCH"));
    }
    let mut b = Builder::new(a, period)?;
    let Some(root) = b.scope(&SleepScope::default(), body, a)? else {
        return Ok(b.finish());
    };
    let days = body["days"].as_array().ok_or_else(invalid)?;
    b.supported = days.is_empty();
    if let Some(metadata)=super::owned_fields::envelope(a,&root,period,body)? {b.sources.push(metadata);}
    for day in days {
        let Some(day_scope) = b.scope(&root, day, a)? else {
            continue;
        };
        let d = day["day"]
            .as_str()
            .or_else(|| day["date"].as_str())
            .ok_or_else(invalid)?;
        date(d)?;
        if d < b.limit.start.as_str() || d > b.limit.end.as_str() {
            return Err(invalid());
        }
        b.sources.push(super::owned_fields::day(a,&day_scope,d,day)?);
        let has_scores = day.get("sleepQualityScore").is_some_and(|x| !x.is_null());
        let mut e = b.evidence(Kind::Day);
        e.processing = processing(day)?;
        b.processing |= e.processing == Some(true);
        if let Some(scores) = day.get("sleepQualityScore").filter(|v| !v.is_null()) {
            if !scores.is_object() {
                return Err(invalid());
            }
            if let Some(score_scope) = b.scope(&day_scope, scores, a)? {
                if !["hrv", "respiratoryRate"]
                    .iter()
                    .any(|k| scores.get(*k).is_some())
                {
                    b.unsupported = true;
                }
                for (raw, key) in [
                    ("hrv", "dayHrvMs"),
                    ("respiratoryRate", "dayBreathsPerMinute"),
                ] {
                    if let Some(field) = scores.get(raw).filter(|v| !v.is_null()) {
                        if !field.is_object() {
                            return Err(invalid());
                        }
                        let Some(field_scope) = b.scope(&score_scope, field, a)? else {
                            continue;
                        };
                        e.device = field_scope.device.clone();
                        if let Some(value) = field.get("current").filter(|v| !v.is_null()) {
                            b.emit(
                                d,
                                field_scope.side(),
                                &format!("sleepQualityScore.{raw}.current"),
                                key,
                                value,
                                e.clone(),
                            )?;
                        }
                    }
                }
            }
        }
        let Some(sessions) = day.get("sessions") else {
            if !has_scores {
                b.unsupported = true;
            }
            continue;
        };
        let sessions = sessions.as_array().ok_or_else(invalid)?;
        if sessions.is_empty()
            && day.as_object().is_some_and(|o| {
                o.keys().all(|k| {
                    matches!(
                        k.as_str(),
                        "day" | "date" | "userId" | "processing" | "sessions"
                    )
                })
            })
        {
            b.supported = true;
        }
        for session in sessions {
            let Some(session_scope) = b.scope(&day_scope, session, a)? else {
                continue;
            };
            let start = optional_time(session, "presenceStart")?;
            let end = optional_time(session, "presenceEnd")?;
            let span = if let Some((s, e)) = start.as_ref().zip(end.as_ref()) {
                let first = OffsetDateTime::parse(s, &Rfc3339).map_err(|_| invalid())?;
                let last = OffsetDateTime::parse(e, &Rfc3339).map_err(|_| invalid())?;
                if last < first {
                    return Err(invalid());
                }
                Some((last - first).whole_seconds())
            } else {
                None
            };
            let sid = match session.get("id").or_else(|| session.get("sessionId")) {
                Some(v) => format!("id:{}", id(v)?),
                None => match &start {
                    Some(s) => format!("start:{s}"),
                    None => {
                        b.insufficient = true;
                        continue;
                    }
                },
            };
            let mut e = b.evidence(Kind::Session);
            e.session = Some(sid);
            e.device = session_scope.device.clone();
            e.started = start;
            e.ended = end;
            e.processing = processing(session)?.or(processing(day)?);
            b.processing |= e.processing == Some(true);
            if let Some(seconds) = span {
                b.emit(
                    d,
                    session_scope.side(),
                    "sessions.presenceStart+presenceEnd",
                    "sessionPresenceSeconds",
                    &json!(seconds),
                    e.clone(),
                )?;
            }
            if let Some(v) = e.processing {
                b.emit(
                    d,
                    session_scope.side(),
                    "sessions.processing",
                    "sessionProcessing",
                    &json!(v),
                    e.clone(),
                )?;
            }
            if let Some(series) = session.get("timeseries").filter(|v| !v.is_null()) {
                if !series.is_object() {
                    return Err(invalid());
                }
                let Some(series_scope) = b.scope(&session_scope, series, a)? else {
                    continue;
                };
                if !["heartRate", "tempBedC", "tempRoomC"]
                    .iter()
                    .any(|k| series.get(*k).is_some())
                {
                    b.unsupported = true;
                }
                for field in ["heartRate", "tempBedC", "tempRoomC"] {
                    let Some(points) = series.get(field) else {
                        continue;
                    };
                    let points = points.as_array().ok_or_else(invalid)?;
                    b.supported = true;
                    for point in points {
                        let pair = point
                            .as_array()
                            .filter(|p| p.len() == 2)
                            .ok_or_else(invalid)?;
                        let mut sample = e.clone();
                        sample.kind = Kind::Point;
                        sample.device = series_scope.device.clone();
                        sample.at = Some(instant(&pair[0])?);
                        sample.source_time = Some(pair[0].to_string());
                        b.emit(
                            d,
                            series_scope.side(),
                            &format!("sessions.timeseries.{field}"),
                            field,
                            &pair[1],
                            sample,
                        )?;
                    }
                }
            }
        }
    }
    let mut result = b.finish();
    let terminal = terminal_trends_envelope(body);
    if terminal { result.completed = completed_days(a, period, body)?; }
    if result.outcome == "CONFIRMED_EMPTY" && (!terminal || result.completed.is_none() && !days.is_empty()) {
        result.outcome = "PARTIAL_FIELDS";
    }
    Ok(result)
}
pub fn snapshot(a: &Account, period: &Interval, day: &str, device: &Value) -> Result<WindowRows> {
    let mut b = Builder::new(a, period)?;
    let device_id = id(&device["deviceId"])?;
    if day < period.start.as_str() || day > period.end.as_str() {
        return Err(invalid());
    }
    for side in ["left", "right"] {
        let owner = &device[format!("{side}UserId")];
        if !a.beds.contains(&(device_id.clone(), side.into()))
            || owner.is_null()
            || subject_id(owner)? != a.subject
        {
            continue;
        }
        b.sources.push(super::owned_fields::device(a,day,&device_id,side,device)?);
        b.supported = true;
        for (suffix, key) in [
            ("HeatingLevel", "currentDeviceLevel"),
            ("TargetHeatingLevel", "targetDeviceLevel"),
        ] {
            let path = format!("{side}{suffix}");
            if let Some(value) = device.get(&path).filter(|v| !v.is_null()) {
                let mut e = b.evidence(Kind::Snapshot);
                e.device = Some(device_id.clone());
                b.emit(day, side, &path, key, value, e)?;
            }
        }
    }
    if b.rows.is_empty() {
        if b.supported {
            b.unsupported = true;
        } else {
            b.insufficient = true;
        }
    }
    Ok(b.finish())
}
