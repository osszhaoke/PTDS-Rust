//! Terminal-independent provider response contract. A completed fetch is not a save.
use crate::{Error, Result, canonical, commands::Context, grants::id};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use time::{Date, format_description};

pub const MAX_PAGES: usize = 32;
pub const MAX_PAGE_BYTES: usize = 1_048_576;
pub const MAX_RECORDS: usize = 2_000;
pub const MAX_TOTAL_BYTES: usize = 10 * 1_048_576;
pub const PROTOCOL: &str = "PROVIDER-SERVICE/1";

/// Does not carry response-derived identifiers, counts, cursors or body hashes.
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub struct Health7Binding {
    pub projection: String,
    pub grant_request: String,
    pub grant_digest: String,
    pub base_release_digest: String,
    pub base_file_sha256: String,
    pub asset_profile_digest: String,
    pub installation: String,
    pub token_request: String,
}
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(rename_all="SCREAMING_SNAKE_CASE")]
pub enum Health7Diagnostic {
    Started, Compatible, StructureUnsupported, DateUnsupported, NullValue,
    NullSleepType, RestNotAccepted, VendorDeletion, UnknownSleepType, InvalidValue,
    IncompleteOrLimit, ReauthRequired, ScopeRejected, RateLimited, Cancelled, Expired,
    TransportFailure, LocalFailure,
}
impl Health7Diagnostic {
    pub fn from_error(code:&str)->Self {
        match code {
            "PROVIDER_SCHEMA"|"UNREQUESTED_PROVIDER_FIELD"=>Self::StructureUnsupported,
            "INVALID_DATE"|"WINDOW_NOT_ADMITTED"|"OUTSIDE_WINDOW"|"TIME_INVALID"|"INVALID_TIME"|"INVALID_OFFSET"|"INVALID_INSTANT"|"PROVIDER_INTERVAL"=>Self::DateUnsupported,
            "HEALTH7_NULL_VALUE"=>Self::NullValue,"HEALTH7_NULL_SLEEP_TYPE"=>Self::NullSleepType,
            "HEALTH7_REST_NOT_ACCEPTED"=>Self::RestNotAccepted,"HEALTH7_VENDOR_DELETION"=>Self::VendorDeletion,
            "HEALTH7_UNKNOWN_SLEEP_TYPE"=>Self::UnknownSleepType,
            "PROVIDER_VALUE_NOT_EXACT"|"PROVIDER_DURATION_CONFLICT"=>Self::InvalidValue,
            "RESPONSE_LIMIT"|"PAGE_LIMIT"|"RECORD_LIMIT"|"PAGE_BYTE_LIMIT"|"WINDOW_BYTE_LIMIT"|"INCOMPLETE_WINDOW"|"CURSOR_LOOP"|"DUPLICATE_VENDOR_ID"|"PROVIDER_CURSOR"=>Self::IncompleteOrLimit,
            "REAUTH_REQUIRED"=>Self::ReauthRequired,"PROVIDER_SCOPE_DENIED"|"PROVIDER_ACCESS_DENIED"=>Self::ScopeRejected,
            "PROVIDER_RATE_LIMITED"=>Self::RateLimited,"CANCELLED"=>Self::Cancelled,
            "HEALTH7_EXPIRED_OR_REPLACED"|"HEALTH7_ACCESS_EXPIRED"|"CHECK_REQUIRED"=>Self::Expired,
            "HTTP_FAILED"|"HTTP_STATUS"|"TRANSPORT_FAILED"|"HTTP_TRANSPORT"|"PROVIDER_HTTP_FAILED"|"DELIVERY_UNKNOWN"=>Self::TransportFailure,
            _=>Self::LocalFailure,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub start_day: String,
    pub end_day: String,
    /// Explicit vendor-calendar anchor, not a fabricated account timezone.
    pub last_completed_vendor_day: String,
}
pub fn date(s: &str) -> Result<Date> {
    let f =
        format_description::parse("[year]-[month]-[day]").map_err(|_| Error::new("DATE_FORMAT"))?;
    let d = Date::parse(s, &f).map_err(|_| Error::new("INVALID_DATE"))?;
    if d.to_string() != s || !(1..=9999).contains(&d.year()) {
        return Err(Error::new("INVALID_DATE"));
    }
    Ok(d)
}
impl Window {
    pub fn validate(&self) -> Result<()> {
        let start = date(&self.start_day)?;
        let end = date(&self.end_day)?;
        let anchor = date(&self.last_completed_vendor_day)?;
        if end != anchor || end < start || (end - start).whole_days() != 6 {
            return Err(Error::new("WINDOW_NOT_ADMITTED"));
        }
        Ok(())
    }
    pub fn validate_incremental(&self) -> Result<()> {
        let start = date(&self.start_day)?;
        let end = date(&self.end_day)?;
        let anchor = date(&self.last_completed_vendor_day)?;
        if end > anchor || end < start || (end - start).whole_days() > 6 {
            return Err(Error::new("WINDOW_NOT_ADMITTED"));
        }
        Ok(())
    }
    pub fn contains(&self, day: &str) -> Result<()> {
        self.validate_incremental()?;
        let d = date(day)?;
        if d < date(&self.start_day)? || d > date(&self.end_day)? {
            return Err(Error::new("OUTSIDE_WINDOW"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Collection {
    DailyActivity,
    Sleep,
    Cycle,
}
impl Collection {
    pub fn label(self) -> &'static str {
        match self {
            Self::DailyActivity => "daily_activity",
            Self::Cycle => "cycle",
            Self::Sleep => "sleep",
        }
    }
    /// Oura-only compatibility projection for the existing Oura parser/transport.
    /// Shared provider consumers must use `requested_fields`.
    pub fn fields(self) -> &'static str {
        match self {
            Self::DailyActivity => "id,day,steps,timestamp",
            Self::Cycle => "id,start,end,timezone_offset,step_count,updated_at",
            Self::Sleep => "id,day,total_sleep_duration,bedtime_start,bedtime_end,type",
        }
    }
}

/// PROVIDER-SERVICE/1 exact projections. WHOOP is a synthetic-only adapter;
/// choosing fields does not grant runtime admission or permission to save.
pub fn requested_fields(provider: &str, collection: Collection) -> Result<&'static str> {
    match (provider, collection) {
        ("OURA", Collection::Sleep | Collection::DailyActivity) => Ok(collection.fields()),
        ("WHOOP", Collection::Cycle) => Ok(Collection::Cycle.fields()),
        ("WHOOP", Collection::Sleep) => Ok("id,day,start,end,sleep_duration_milli"),
        _ => Err(Error::new("PROVIDER_NOT_AVAILABLE")),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FetchPlan {
    pub context: Context,
    pub connection_id: String,
    pub connection_generation: String,
    pub request_id: String,
    pub permission_id: String,
    pub permission_revision: String,
    pub window: Window,
    pub nature: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admission_digest: Option<String>,
}
impl FetchPlan {
    pub fn validate(&self) -> Result<()> {
        for value in [
            &self.context.space,
            &self.context.principal,
            &self.context.session,
            &self.context.branch,
            &self.context.generation,
            &self.connection_id,
            &self.request_id,
            &self.permission_id,
        ] {
            id(value)?;
        }
        if crate::grants::uint(&self.connection_generation)? == 0
            || crate::grants::uint(&self.context.epoch)? == 0
            || crate::grants::uint(&self.permission_revision)? == 0
            || !["SYNTHETIC", "REAL"].contains(&self.nature.as_str())
            || (self.nature == "REAL" && self.admission_digest.is_none())
        {
            return Err(Error::new("PROVIDER_NOT_ADMITTED"));
        }
        match &self.admission_digest {
            Some(d) => {
                if d.len() != 64
                    || !d
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    return Err(Error::new("ASSET_PROFILE_NOT_ADMITTED"));
                }
                self.window.validate_incremental()
            }
            None => self.window.validate(),
        }
    }
    pub fn check_scope(&self) -> serde_json::Value {
        serde_json::json!({"context":self.context,"connection_id":self.connection_id,"connection_generation":self.connection_generation,"window":self.window,"nature":self.nature,"admission_digest":self.admission_digest})
    }
    pub fn digest(&self) -> Result<String> {
        self.validate()?;
        canonical::digest("command/1", &canonical::value(self)?)
    }
}

/// Contains no URL, credentials, account identity or device identity.
pub struct PageRequest<'a> {
    pub plan: &'a FetchPlan,
    pub collection: Collection,
    pub next_token: Option<&'a str>,
    pub fields: &'static str,
    pub max_bytes: usize,
}
/// Host transport owns network cancellation and its bounded read. This service
/// rechecks both the byte limit and cancellation after it returns.
pub trait Transport {
    fn whoop_v2_account(&self) -> Option<i64> { None }
    fn local_whoop_projection(&self) -> Option<&crate::connect_contract::whoop_local::LocalWhoopProjection> { None }
    fn whoop_release(&self) -> Option<&crate::connect_contract::RuntimeAdmission> { None }
    fn uses_whoop_v2(&self) -> bool { self.whoop_v2_account().is_some() }
    fn provider(&self) -> &str {
        "OURA"
    }
    fn page(&mut self, request: PageRequest<'_>, cancelled: &dyn Fn() -> bool) -> Result<Vec<u8>>;
    /// Standing ingestion can have a collection-specific vendor query mapping.
    fn standing_page(&mut self, request: PageRequest<'_>, cancelled: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        self.page(request, cancelled)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub vendor_id: String,
    pub vendor_day: String,
    pub collection: Collection,
    pub content_version: String,
    pub json_pointer: String,
    pub metric_id: String,
    pub value: Option<String>,
    pub unit: String,
    pub provider_timestamp: Option<String>,
    pub bedtime_start: Option<String>,
    pub bedtime_end: Option<String>,
    pub sleep_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cycle_interval: Option<crate::whoop::CycleInterval>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ResponsePage {
    pub provider: String,
    pub collection: Collection,
    pub page_index: String,
    pub requested_cursor: Option<String>,
    pub next_cursor: Option<String>,
    pub sha256: String,
    pub raw: Vec<u8>,
    pub records: Vec<Record>,
}
// Clear owned response buffers on success, parse failure and cancellation. This
// is bounded application cleanup, not a claim about allocator/OS/parser copies.
struct ResponseBytes(Vec<u8>);
impl std::ops::Deref for ResponseBytes {
    type Target = Vec<u8>;
    fn deref(&self) -> &Vec<u8> {
        &self.0
    }
}
impl Drop for ResponseBytes {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&mut self.0);
    }
}
fn clear_text(value: &mut String) {
    let mut bytes = std::mem::take(value).into_bytes();
    bytes.fill(0);
    std::hint::black_box(&mut bytes);
}
impl Drop for ResponsePage {
    fn drop(&mut self) {
        self.raw.fill(0);
        std::hint::black_box(&mut self.raw);
        for s in [&mut self.requested_cursor, &mut self.next_cursor]
            .into_iter()
            .flatten()
        {
            clear_text(s);
        }
        for r in &mut self.records {
            for s in [
                &mut r.vendor_id,
                &mut r.vendor_day,
                &mut r.content_version,
                &mut r.json_pointer,
                &mut r.metric_id,
                &mut r.unit,
            ] {
                clear_text(s);
            }
            for s in [
                &mut r.value,
                &mut r.provider_timestamp,
                &mut r.bedtime_start,
                &mut r.bedtime_end,
                &mut r.sleep_type,
            ]
            .into_iter()
            .flatten()
            {
                clear_text(s);
            }
        }
    }
}
impl std::fmt::Debug for ResponsePage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResponsePage")
            .field("collection", &self.collection)
            .field("byte_length", &self.raw.len())
            .finish_non_exhaustive()
    }
}

/// Private construction prevents partial pages from masquerading as a complete window.
#[derive(Clone)]
pub struct CompleteWindow {
    plan: FetchPlan,
    pages: Vec<ResponsePage>,
    digest: String,
    health7: bool,
}
impl CompleteWindow {
    pub fn provider(&self) -> &str {
        self.pages
            .first()
            .map(|p| p.provider.as_str())
            .unwrap_or("")
    }
    pub fn plan(&self) -> &FetchPlan {
        &self.plan
    }
    pub fn pages(&self) -> &[ResponsePage] {
        &self.pages
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn count(&self) -> usize {
        self.pages.iter().map(|p| p.records.len()).sum()
    }
    pub fn revalidate(&self) -> Result<()> {
        self.plan.validate()?;
        validate_pages(&self.plan, &self.pages)?;
        if self.health7 { self.validate_health7()?; }
        if self.digest != window_digest(&self.plan, &self.pages)? {
            return Err(Error::new("PROVIDER_SET_MISMATCH"));
        }
        Ok(())
    }
    pub fn validate_health7(&self)->Result<()> {
        self.plan.window.validate()?;
        if self.provider()!="OURA" {return Err(Error::new("HEALTH7_BINDING"));}
        for page in &self.pages {
            let (records,cursor)=crate::oura::parse_health7_page(page.collection,&page.raw,&self.plan.window)?;
            if records!=page.records || cursor!=page.next_cursor {return Err(Error::new("PROVIDER_DECLARATION_MISMATCH"));}
        }
        Ok(())
    }
}
pub fn window_digest(plan: &FetchPlan, pages: &[ResponsePage]) -> Result<String> {
    // Byte hashes and ordered cursors bind exact response occurrences, not only mapped values.
    canonical::digest(
        "command/1",
        &serde_json::json!({"plan":plan,"pages":pages.iter().map(|p|
        serde_json::json!({"provider":p.provider,"collection":p.collection,"index":p.page_index,"requested":p.requested_cursor,"next":p.next_cursor,"sha256":p.sha256})).collect::<Vec<_>>() }),
    )
}
pub fn validate_pages(plan: &FetchPlan, pages: &[ResponsePage]) -> Result<()> {
    verify_pages(plan, pages, crate::whoop::SleepIds::default())
}

/// Replay only after the Store verifies a committed foreground receipt and
/// its reservation or direct check/grant chain. Never yields a live window.
pub fn verify_committed_foreground_sleep(plan: &FetchPlan, pages: &[ResponsePage]) -> Result<()> {
    if pages.iter().any(|p| p.provider != "WHOOP" || p.collection != Collection::Sleep) {
        return Err(Error::new("PROVIDER_HISTORY"));
    }
    verify_pages(plan, pages, crate::whoop::SleepIds::committed_foreground())
}

fn verify_pages(plan: &FetchPlan, pages: &[ResponsePage], mut sleep_ids: crate::whoop::SleepIds) -> Result<()> {
    plan.validate()?;
    let provider = pages
        .first()
        .map(|p| p.provider.as_str())
        .ok_or_else(|| Error::new("INCOMPLETE_WINDOW"))?;
    let whoop_standing = provider=="WHOOP" && pages.first().is_some_and(|p| p.collection==Collection::Cycle);
    let collections = if whoop_standing {vec![Collection::Cycle,Collection::Sleep]} else {collections(provider)?};
    if pages.len() < collections.len() || pages.len() > MAX_PAGES * collections.len() {
        return Err(Error::new("PAGE_LIMIT"));
    }
    if pages.iter().map(|p| p.raw.len()).sum::<usize>() > MAX_TOTAL_BYTES {
        return Err(Error::new("WINDOW_BYTE_LIMIT"));
    }
    let mut all_ids = BTreeSet::new();
    let mut account = None;
    let mut total = 0;
    let mut at = 0;
    for collection in collections {
        let mut cursor = None;
        let mut seen = BTreeSet::new();
        let mut terminal = false;
        for index in 0..MAX_PAGES {
            let p = pages
                .get(at)
                .ok_or_else(|| Error::new("INCOMPLETE_WINDOW"))?;
            if p.provider != provider
                || p.collection != collection
                || p.page_index != index.to_string()
                || p.requested_cursor != cursor
            {
                return Err(Error::new("PAGE_CHAIN"));
            }
            let parsed = if whoop_standing { crate::whoop::projection::read(&p.raw,collection,index,&plan.window)? }
                else { parse_page(provider, collection, &p.raw, &plan.window, WhoopInput::Stored(&mut account, &mut sleep_ids))? };
            if p.sha256 != canonical::sha256(&p.raw)
                || p.records != parsed.0
                || p.next_cursor != parsed.1
            {
                return Err(Error::new("PROVIDER_DECLARATION_MISMATCH"));
            }
            for record in &p.records {
                if !all_ids.insert((collection, record.vendor_id.clone())) {
                    return Err(Error::new("DUPLICATE_VENDOR_ID"));
                }
            }
            total += p.records.len();
            if total > MAX_RECORDS {
                return Err(Error::new("RECORD_LIMIT"));
            }
            at += 1;
            cursor = p.next_cursor.clone();
            if let Some(c) = &cursor {
                if !seen.insert(c.clone()) {
                    return Err(Error::new("CURSOR_LOOP"));
                }
            } else {
                terminal = true;
                break;
            }
        }
        if !terminal {
            return Err(Error::new("PAGE_LIMIT"));
        }
    }
    if at != pages.len() {
        return Err(Error::new("EXTRA_PAGE"));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FetchStatus {
    Ready,
    Fetching {
        collection: Collection,
        pages: String,
    },
    CompleteUncommitted {
        records: String,
    },
    Cancelled,
    Failed {
        code: String,
    },
}
/// Single foreground owner; no threads, TTY, filesystem or database write lock.
#[derive(Clone, Copy, PartialEq)]
enum FetchProjection { Provider, Health7, StandingHealth7 }

pub struct FetchService {
    status: FetchStatus,
}
impl Default for FetchService {
    fn default() -> Self {
        Self {
            status: FetchStatus::Ready,
        }
    }
}
impl FetchService {
    pub fn status(&self) -> &FetchStatus {
        &self.status
    }
    pub fn fetch(
        &mut self,
        plan: FetchPlan,
        transport: &mut dyn Transport,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<CompleteWindow> {
        self.fetch_profile(plan,transport,cancelled,FetchProjection::Provider)
    }
    pub fn fetch_health7(&mut self,plan:FetchPlan,transport:&mut dyn Transport,cancelled:&dyn Fn()->bool)->Result<CompleteWindow> {
        self.fetch_profile(plan,transport,cancelled,FetchProjection::Health7)
    }
    pub fn fetch_standing_health7(&mut self,plan:FetchPlan,transport:&mut dyn Transport,cancelled:&dyn Fn()->bool)->Result<CompleteWindow> {
        self.fetch_profile(plan,transport,cancelled,FetchProjection::StandingHealth7)
    }
    fn fetch_profile(&mut self,plan:FetchPlan,transport:&mut dyn Transport,cancelled:&dyn Fn()->bool,projection:FetchProjection)->Result<CompleteWindow> {
        if projection != FetchProjection::Provider {
            plan.window.validate()?;
            if transport.provider()!="OURA" {return Err(Error::new("HEALTH7_BINDING"));}
        }
        let result = self.fetch_inner(plan, transport, cancelled,projection);
        self.status = match &result {
            Ok(done) => FetchStatus::CompleteUncommitted {
                records: done.count().to_string(),
            },
            Err(e) if e.code == "CANCELLED" => FetchStatus::Cancelled,
            Err(e) => FetchStatus::Failed {
                code: e.code.into(),
            },
        };
        result
    }
    fn fetch_inner(
        &mut self,
        plan: FetchPlan,
        transport: &mut dyn Transport,
        cancelled: &dyn Fn() -> bool,
        projection: FetchProjection,
    ) -> Result<CompleteWindow> {
        let health7 = projection != FetchProjection::Provider;
        plan.validate()?;
        let mut pages = Vec::new();
        let mut record_ids = BTreeSet::new();
        let mut total = 0usize;
        let mut total_bytes = 0usize;
        let provider = transport.provider().to_owned();
        let whoop_v2 = provider == "WHOOP" && transport.uses_whoop_v2();
        let mut whoop_account = transport.whoop_v2_account();
        let whoop_real=provider=="WHOOP" && plan.nature=="REAL";
        let local=transport.local_whoop_projection();
        if local.is_some_and(|a|!whoop_v2 || !a.matches(&plan)) {return Err(Error::new("PROVIDER_BINDING"));}
        let standing = local.is_some() || whoop_v2 && transport.whoop_release().is_some_and(|r|r.release().app_policy.whoop_standing());
        if standing && local.is_none() {
            let release=transport.whoop_release().ok_or_else(||Error::new("PROVIDER_BINDING"))?;
            if release.is_production() != (plan.nature=="REAL") || plan.admission_digest.as_deref()!=Some(&release.profile().digest()?) {
                return Err(Error::new("PROVIDER_BINDING"));
            }
        }
        let mut availability=crate::whoop::projection::Availability::default();
        if whoop_real && local.is_none() {
            let release=transport.whoop_release().ok_or_else(||Error::new("SYNTHETIC_ONLY"))?;
            if !whoop_v2 || !release.is_production() || !release.release().app_policy.whoop_broker()
                || plan.admission_digest.as_deref()!=Some(&release.profile().digest()?) {
                return Err(Error::new("PROVIDER_BINDING"));
            }
        }
        let resources=if standing {vec![Collection::Cycle,Collection::Sleep]} else {collections(&provider)?};
        for collection in resources {
            let mut cursor = None;
            let mut seen = BTreeSet::new();
            let mut terminal = false;
            for index in 0..MAX_PAGES {
                if cancelled() {
                    return Err(Error::new("CANCELLED"));
                }
                self.status = FetchStatus::Fetching {
                    collection,
                    pages: index.to_string(),
                };
                let request = PageRequest {
                    plan: &plan, collection, next_token: cursor.as_deref(),
                    fields: requested_fields(&provider, collection)?, max_bytes: MAX_PAGE_BYTES,
                };
                let mut raw = ResponseBytes(if projection == FetchProjection::StandingHealth7 {
                    transport.standing_page(request, cancelled)?
                } else {
                    transport.page(request, cancelled)?
                });
                if cancelled() {
                    return Err(Error::new("CANCELLED"));
                }
                total_bytes = total_bytes
                    .checked_add(raw.len())
                    .ok_or_else(|| Error::new("WINDOW_BYTE_LIMIT"))?;
                if total_bytes > MAX_TOTAL_BYTES {
                    return Err(Error::new("WINDOW_BYTE_LIMIT"));
                }
                if whoop_real && !standing {
                    let projected=crate::whoop::projected_sleep_page(&raw)?;
                    raw=ResponseBytes(projected);
                }
                let (records, next) = if standing {
                    let (projected,next)=crate::whoop::projection::project(&raw,collection,&mut whoop_account,&mut availability)?;
                    raw=ResponseBytes(projected);
                    (crate::whoop::projection::read(&raw,collection,index,&plan.window)?.0,next)
                } else if health7 {crate::oura::parse_health7_projection(collection,&raw,&plan.window,projection == FetchProjection::StandingHealth7)
                    .map_err(|mut err| {
                        if projection == FetchProjection::StandingHealth7 && matches!(err.code,
                            "STEPS_BEFORE_WINDOW"|"STEPS_ON_FOLLOWING_DAY"|"STEPS_AFTER_WINDOW"|
                            "SLEEP_BEFORE_WINDOW"|"SLEEP_ON_FOLLOWING_DAY"|"SLEEP_AFTER_WINDOW") {
                            err.provider_page = Some(index + 1);
                        }
                        err
                    })?}
                    else if whoop_v2 && collection == Collection::Sleep {
                        crate::whoop::store_bound_sleep_page(&raw, &mut whoop_account, &plan.window, &mut availability.sleep_ids)?
                    } else { parse_page(&provider, collection, &raw, &plan.window, WhoopInput::Legacy)? };
                total += records.len();
                if total > MAX_RECORDS {
                    return Err(Error::new("RECORD_LIMIT"));
                }
                for r in &records {
                    if !record_ids.insert((collection, r.vendor_id.clone())) {
                        return Err(Error::new("DUPLICATE_VENDOR_ID"));
                    }
                }
                pages.push(ResponsePage {
                    provider: provider.clone(),
                    collection,
                    page_index: index.to_string(),
                    requested_cursor: if standing { (index>0).then(||index.to_string()) } else {cursor},
                    next_cursor: if standing {next.as_ref().map(|_|(index+1).to_string())} else {next.clone()},
                    sha256: canonical::sha256(&raw),
                    raw: std::mem::take(&mut raw.0),
                    records,
                });
                cursor = next;
                match &cursor {
                    Some(c) if !seen.insert(c.clone()) => return Err(Error::new("CURSOR_LOOP")),
                    Some(_) => (),
                    None => {
                        terminal = true;
                        break;
                    }
                }
            }
            if !terminal {
                return Err(Error::new("PAGE_LIMIT"));
            }
        }
        if standing && !pages.iter().flat_map(|p| &p.records).any(|r|r.value.is_some()) {
            return Err(Error::new(availability.empty_code()));
        }
        if total == 0 && whoop_v2 {
            return Err(Error::new("WHOOP_WAITING_FOR_SCORED_SLEEP"));
        }
        let result = CompleteWindow {
            digest: window_digest(&plan, &pages)?,
            plan,
            pages,
            health7,
        };
        result.revalidate()?;
        Ok(result)
    }
}

/// A local data-save permission is separate from vendor OAuth consent.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PermissionScope {
    pub context: Context,
    pub connection_id: String,
    pub connection_generation: String,
    pub window: Window,
    pub duration_ms: String,
    pub max_records: String,
    pub max_raw_bytes: String,
    pub nature: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admission_digest: Option<String>,
    pub preserve_projected_response: bool,
    pub purpose: String,
}
impl PermissionScope {
    pub fn validate(&self) -> Result<()> {
        let plan = FetchPlan {
            context: self.context.clone(),
            connection_id: self.connection_id.clone(),
            connection_generation: self.connection_generation.clone(),
            request_id: "0".repeat(32),
            permission_id: "0".repeat(32),
            permission_revision: "1".into(),
            window: self.window.clone(),
            nature: self.nature.clone(),
            admission_digest: self.admission_digest.clone(),
        };
        plan.validate()?;
        if !(1..=600_000).contains(&crate::grants::uint(&self.duration_ms)?)
            || !(1..=MAX_RECORDS as u64).contains(&crate::grants::uint(&self.max_records)?)
            || !(1..=MAX_TOTAL_BYTES as u64).contains(&crate::grants::uint(&self.max_raw_bytes)?)
            || !self.preserve_projected_response
            || self.purpose
                != if self.nature == "REAL" {
                    "LOCAL_PERSONAL_PROVIDER_INGEST"
                } else {
                    "LOCAL_SYNTHETIC_PROVIDER_INGEST"
                }
        {
            return Err(Error::new("PROVIDER_PERMISSION_SCOPE"));
        }
        Ok(())
    }
}

/// Precise provider location within one response page, never a fake device locator.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProviderLocation {
    pub connection_id: String,
    pub fetch_request_id: String,
    pub collection: Collection,
    pub page_index: String,
    pub response_sha256: String,
    pub json_pointer: String,
    pub vendor_id: String,
    pub content_version: String,
    pub vendor_day: String,
    pub provider_timestamp: Option<String>,
    pub bedtime_start: Option<String>,
    pub bedtime_end: Option<String>,
    pub sleep_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cycle_interval: Option<crate::whoop::CycleInterval>,
    pub account_identity: Option<String>,
    pub device_identity: Option<String>,
}
impl ProviderLocation {
    pub fn new(plan: &FetchPlan, page: &ResponsePage, r: &Record) -> Self {
        Self {
            connection_id: plan.connection_id.clone(),
            fetch_request_id: plan.request_id.clone(),
            collection: r.collection,
            page_index: page.page_index.clone(),
            response_sha256: page.sha256.clone(),
            json_pointer: r.json_pointer.clone(),
            vendor_id: r.vendor_id.clone(),
            content_version: r.content_version.clone(),
            vendor_day: r.vendor_day.clone(),
            provider_timestamp: r.provider_timestamp.clone(),
            bedtime_start: r.bedtime_start.clone(),
            bedtime_end: r.bedtime_end.clone(),
            sleep_type: r.sleep_type.clone(),
            cycle_interval: r.cycle_interval.clone(),
            account_identity: None,
            device_identity: None,
        }
    }
}
pub fn observation(
    plan: &FetchPlan,
    page: &ResponsePage,
    r: &Record,
    ordinal: usize,
    locator_id: String,
) -> Result<crate::ingest::ObservationData> {
    let (kind, instant, key) = if let Some(start) = r.bedtime_start.as_ref().or_else(|| r.cycle_interval.as_ref().map(|v| &v.start)) {
        (
            "INSTANT",
            start.clone(),
            crate::time_profile::key("INSTANT", start, "", "")?,
        )
    } else {
        ("UNKNOWN", String::new(), "UNKNOWN".into())
    };
    let row = crate::ingest::ObservationData {
        metric_id: r.metric_id.clone(),
        value_state: if r.value.is_some() {
            "EXACT"
        } else {
            "MISSING"
        }
        .into(),
        value: r.value.clone().unwrap_or_default(),
        canonical_value: r.value.clone(),
        unit: r.unit.clone(),
        time_kind: kind.into(),
        observed_at: instant,
        observed_date: String::new(),
        utc_offset: String::new(),
        time_key: key,
        nature: plan.nature.clone(),
        trust_tier: "UNASSESSED".into(),
        trust_basis: String::new(),
        note: String::new(),
        location: crate::source::Locator::ProviderJson {
            location: ProviderLocation::new(plan, page, r),
        },
        ordinal: ordinal.to_string(),
        locator_id,
    };
    let profile = if plan.nature == "REAL" {
        crate::provider_admission::AssetProfile::synthetic_real()
    } else {
        crate::provider_admission::AssetProfile::synthetic()
    };
    row.validate_for_profile(&crate::definitions()?, &profile)?;
    Ok(row)
}

/// No response data, counts, cursors or content hashes escape a conformity check.
/// Private construction requires both complete collections to pass strict validation.
pub struct Conformity {
    provider: String,
    plan: FetchPlan,
}
impl CompleteWindow {
    pub fn into_conformity(self) -> Result<Conformity> {
        self.conformity()
    }
    pub fn conformity(&self) -> Result<Conformity> {
        self.revalidate()?;
        Ok(Conformity {
            provider: self.provider().into(),
            plan: self.plan.clone(),
        })
    }
}
impl Conformity {
    pub fn provider(&self) -> &str {
        &self.provider
    }
    pub fn plan(&self) -> &FetchPlan {
        &self.plan
    }
}

fn collections(provider: &str) -> Result<Vec<Collection>> {
    match provider {
        "OURA" => Ok(vec![Collection::DailyActivity, Collection::Sleep]),
        "WHOOP" => Ok(vec![Collection::Sleep]),
        _ => Err(Error::new("PROVIDER_NOT_AVAILABLE")),
    }
}
/// Self-authored WHOOP-shaped projected fixture; never a live API admission.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WhoopSleep {
    id: String,
    day: String,
    start: String,
    end: String,
    sleep_duration_milli: Option<u64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WhoopPage {
    records: Vec<WhoopSleep>,
    next_token: Option<String>,
}
enum WhoopInput<'a> { Legacy, Stored(&'a mut Option<i64>, &'a mut crate::whoop::SleepIds) }
fn parse_page(
    provider: &str,
    collection: Collection,
    raw: &[u8],
    window: &Window,
    input: WhoopInput<'_>,
) -> Result<(Vec<Record>, Option<String>)> {
    if provider == "OURA" {
        return crate::oura::parse_page(collection, raw, window);
    }
    if provider != "WHOOP"
        || collection != Collection::Sleep
        || raw.is_empty()
        || raw.len() > MAX_PAGE_BYTES
    {
        return Err(Error::new("PROVIDER_SCHEMA"));
    }
    let v: WhoopPage = match serde_json::from_slice(raw) {
        Ok(legacy) => legacy,
        Err(_) => return match input {
            WhoopInput::Stored(owner, ids) => crate::whoop::store_bound_sleep_page(raw, owner, window, ids),
            WhoopInput::Legacy => Err(Error::new("PROVIDER_SCHEMA")),
        },
    };
    if v.records.len() > MAX_RECORDS
        || v.next_token
            .as_ref()
            .is_some_and(|s| s.is_empty() || s.len() > 1024 || s.chars().any(char::is_control))
    {
        return Err(Error::new("PROVIDER_CURSOR"));
    }
    let mut records = Vec::new();
    for (i, r) in v.records.into_iter().enumerate() {
        if r.id.is_empty() || r.id.len() > 128 || r.id.chars().any(char::is_control) {
            return Err(Error::new("PROVIDER_SCHEMA"));
        }
        window.contains(&r.day)?;
        crate::time_profile::key("INSTANT", &r.start, "", "")?;
        crate::time_profile::key("INSTANT", &r.end, "", "")?;
        let f = time::format_description::well_known::Rfc3339;
        let start =
            time::OffsetDateTime::parse(&r.start, &f).map_err(|_| Error::new("INVALID_INSTANT"))?;
        let end =
            time::OffsetDateTime::parse(&r.end, &f).map_err(|_| Error::new("INVALID_INSTANT"))?;
        if end < start
            || r.sleep_duration_milli
                .is_some_and(|n| i128::from(n) > (end - start).whole_milliseconds())
        {
            return Err(Error::new("PROVIDER_DURATION_CONFLICT"));
        }
        let value = r.sleep_duration_milli.map(|n| {
            if n % 1000 == 0 {
                (n / 1000).to_string()
            } else {
                format!("{}.{:03}", n / 1000, n % 1000)
                    .trim_end_matches('0')
                    .to_string()
            }
        });
        if let Some(v) = &value {
            ptds_core::numeric::Decimal::parse(v)?;
        }
        let hash = canonical::sha256(
            &serde_json::to_vec(
                &serde_json::to_value(&r).map_err(|_| Error::new("PROVIDER_SCHEMA"))?,
            )
            .map_err(|_| Error::new("PROVIDER_SCHEMA"))?,
        );
        records.push(Record {
            vendor_id: r.id,
            vendor_day: r.day,
            collection,
            content_version: hash,
            json_pointer: format!("/records/{i}"),
            metric_id: "SLEEP.PERIOD_DURATION".into(),
            value,
            unit: "s".into(),
            provider_timestamp: None,
            bedtime_start: Some(r.start),
            bedtime_end: Some(r.end),
            sleep_type: None,
            cycle_interval: None,
        });
    }
    Ok((records, v.next_token))
}

/// Closed vendor dates for the UTC synthetic provider only. The scan horizon
/// does not limit the lifetime of previously committed observations.
pub const STANDING_INTERVAL_SECONDS: u64 = 300;
pub const STANDING_POLICY: &str = "PTDS-OURA-STANDING/1";
pub fn utc_calendar_day(instant: &str) -> Result<Date> {
    let t = time::OffsetDateTime::parse(instant, &time::format_description::well_known::Rfc3339)
        .map_err(|_| Error::new("INVALID_INSTANT"))?;
    Ok(t.to_offset(time::UtcOffset::UTC).date())
}
pub fn standing_windows(utc: &str) -> Result<Vec<Window>> {
    let today = date(utc.get(..10).ok_or_else(||Error::new("INVALID_DATE"))?)?;
    standing_windows_for_day(today)
}
/// Older seven-day page, bounded by the selected first year. The final page can overlap
/// an already checked page so signed seven-day projections retain their exact shape.
pub fn history_start_day(choice:&str,anchor:&str)->Result<String>{
    let end=date(anchor)?;
    let start=match choice {
        "LAST_7"|"LAST_14"|"LAST_30"=>{
            let days:i64=choice[5..].parse().map_err(|_| Error::new("HISTORY_SCOPE_INVALID"))?;
            end.checked_sub(time::Duration::days(days-1)).ok_or(Error::new("INVALID_DATE"))?
        }
        _=>{let parsed=date(choice)?;
            if !choice.ends_with("-01-01") || parsed.year()<1900 || parsed>end{return Err(Error::new("HISTORY_SCOPE_INVALID"));}
            parsed}
    };
    Ok(start.to_string())
}
pub fn previous_history_window(oldest: &str, from: &str) -> Result<Window> {
    let end=date(oldest)?.previous_day().ok_or_else(||Error::new("INVALID_DATE"))?;
    let start=end.checked_sub(time::Duration::days(6)).ok_or_else(||Error::new("INVALID_DATE"))?.max(date(from)?);
    let end=start.checked_add(time::Duration::days(6)).ok_or_else(||Error::new("INVALID_DATE"))?;
    Ok(Window{start_day:start.to_string(),end_day:end.to_string(),last_completed_vendor_day:end.to_string()})
}
pub fn whoop_cycle_window(today: Date) -> Result<Window> {
    let start = today.checked_sub(time::Duration::days(6)).ok_or_else(|| Error::new("INVALID_DATE"))?;
    Ok(Window {start_day:start.to_string(),end_day:today.to_string(),last_completed_vendor_day:today.to_string()})
}
pub fn standing_windows_for_day(today: Date) -> Result<Vec<Window>> {
    let anchor = today.previous_day().ok_or_else(||Error::new("INVALID_DATE"))?;
    (0..3).map(|week|{
        let end = anchor.checked_sub(time::Duration::days(7 * week)).ok_or_else(||Error::new("INVALID_DATE"))?;
        let start = end.checked_sub(time::Duration::days(6)).ok_or_else(||Error::new("INVALID_DATE"))?;
        Ok(Window{start_day:start.to_string(),end_day:end.to_string(),last_completed_vendor_day:anchor.to_string()})
    }).collect()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StandingControl {
    pub format: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_grant: Option<Health7Binding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vendor_zone: Option<String>,
    pub enabled: bool,
    pub previous: Option<String>,
    pub installation: String,
    pub release_sha256: String,
    pub profile_digest: String,
    pub connection_id: String,
    pub generation: String,
    pub token_request: String,
}
