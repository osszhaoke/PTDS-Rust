//! Mainland Personal consent, fetch progress and saved daily observations in one encrypted space.
use crate::*;
use ptds_app::{
    access::Action,
    commands::{ObservationRef, Receipt},
    garmin_personal::{DailyPage, Day, Interval, ORIGIN, intervals},
    ingest::ObservationData,
    ports::{Clock, Ids},
    source::Locator,
};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
mod history;

pub const CONTROL: &str = "GARMIN_PERSONAL_CONTROL";
pub const SAVE: &str = "GARMIN_PERSONAL_SAVE";
pub(crate) const PURPOSE: &str = "MAINLAND_PERSONAL_DAILY_STEPS/1";
fn invalid() -> Error {
    Error::new("GARMIN_PERSONAL_STATE")
}
fn stale() -> Error {
    Error::new("GARMIN_PERSONAL_CHANGED")
}
pub(crate) fn corrupt() -> Error {
    Error::new("GARMIN_PERSONAL_HISTORY")
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub operation: String,
    pub previous: Option<String>,
    pub connection: String,
    pub region: String,
    pub span: String,
    pub purpose: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_year: Option<String>,
}
impl Grant {
    pub fn enabled(&self) -> bool {
        matches!(self.operation.as_str(), "CONNECT" | "RESUME" | "RANGE" | "HISTORY")
    }
    fn history_year(&self) -> Result<Option<u16>> {
        self.start_year.as_deref().map(|s| s.parse().map_err(|_| corrupt())).transpose()
    }
    pub fn connected(&self) -> bool {
        self.operation != "DISCONNECT"
    }
    fn validate(&self, prior: Option<&(String, Grant)>) -> Result<()> {
        opaque(&self.connection)?;
        opaque(&self.region)?;
        if !matches!(self.span.as_str(), "7" | "14" | "30")
            || self.start_year.as_ref().is_some_and(|year| year.len() != 4 || !year.parse::<u16>().is_ok_and(|y| (1900..=9999).contains(&y) && y.to_string() == *year) || self.span != "7")
            || self.purpose != PURPOSE
            || self.previous.as_ref() != prior.map(|(id, _)| id)
        {
            return Err(stale());
        }
        if self.operation == "CONNECT" {
            if self.start_year.is_some() || prior.is_some_and(|(_, p)| p.connected() || self.connection == p.connection) {
                return Err(stale());
            }
            return Ok(());
        }
        let (_, p) = prior.ok_or_else(stale)?;
        if !p.connected()
            || self.connection != p.connection
            || self.region != p.region
            || (!matches!(self.operation.as_str(), "RANGE" | "HISTORY") && self.span != p.span)
            || (!matches!(self.operation.as_str(),"HISTORY"|"RANGE") && self.start_year != p.start_year)
        {
            return Err(stale());
        }
        match self.operation.as_str() {
            "DISCONNECT" => Ok(()),
            "STOP" if p.enabled() => Ok(()),
            "RESUME" if !p.enabled() => Ok(()),
            "RANGE" if p.enabled() && self.start_year.is_none() => Ok(()),
            "HISTORY" if p.enabled() && self.start_year.is_some() => Ok(()),
            _ => Err(stale()),
        }
    }
    pub fn history(prior: &Authority, year: u16) -> Result<Self> {
        let grant = Self { operation: "HISTORY".into(), previous: Some(prior.0.clone()),
            start_year: Some(year.to_string()), span: "7".into(), ..prior.1.clone() };
        grant.validate(Some(prior))?;
        Ok(grant)
    }
    pub fn make(
        operation: &str,
        prior: Option<&(String, Grant)>,
        connection: &str,
        region: &str,
        span: u8,
    ) -> Result<Self> {
        let grant = Self {
            operation: operation.into(),
            previous: prior.map(|p| p.0.clone()),
            connection: connection.into(),
            region: region.into(),
            span: span.to_string(),
            purpose: PURPOSE.into(),
            start_year: prior.filter(|_| !matches!(operation,"CONNECT"|"RANGE")).and_then(|(_, g)| g.start_year.clone()),
        };
        grant.validate(prior)?;
        Ok(grant)
    }
}
pub type Authority = (String, Grant);
fn authority(c: &Connection, ctx: &Context, before: i64) -> Result<Option<Authority>> {
    let item: Option<(String, String)> = c
        .query_row(
            "SELECT f.request_id,json_extract(f.body,'$.payload') FROM confirmation f
        JOIN access_event a ON a.scope=f.request_id AND a.operation='GARMIN_PERSONAL_CONTROL'
        WHERE json_extract(f.body,'$.operation')='GARMIN_PERSONAL_CONTROL' AND a.branch_snapshot=?1
        AND a.epoch=?2 AND a.actor=?3 AND a.seq<?4 ORDER BY a.seq DESC LIMIT 1",
            params![ctx.branch, ctx.epoch, ctx.principal, before],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db)?;
    item.map(|(id, raw)| {
        serde_json::from_str(&raw)
            .map(|grant| (id, grant))
            .map_err(|_| corrupt())
    })
    .transpose()
}
pub fn credential_namespace(ctx: &Context, connection: &str) -> Result<String> {
    opaque(connection)?;
    canonical::digest(
        "input/1",
        &json!([
            ORIGIN,
            ctx.space,
            ctx.branch,
            ctx.principal,
            ctx.epoch,
            connection
        ]),
    )
}
#[derive(Clone, Deserialize, Serialize)]
pub struct Progress {
    pub control: String,
    pub round: String,
    pub today: String,
    pub remaining: Vec<Interval>,
    pub outcome: String,
    #[serde(default)]
    pub checked_unix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub covered_from: Option<String>,
    #[serde(default)]
    pub history_page: bool,
}
fn progress(c: &Connection, ctx: &Context) -> Result<Option<Progress>> {
    let exists:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='garmin_personal_progress' AND type='table')",[],|r|r.get(0)).map_err(db)?;
    if !exists {
        return Ok(None);
    }
    let body: Option<String> = c
        .query_row(
            "SELECT body FROM garmin_personal_progress WHERE namespace=?1",
            [credential_namespace(ctx, &ctx.branch)?],
            |r| r.get(0),
        )
        .optional()
        .map_err(db)?;
    body.map(|s| serde_json::from_str(&s).map_err(|_| corrupt()))
        .transpose()
}
fn write_progress(c: &Connection, ctx: &Context, p: &Progress) -> Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS garmin_personal_progress(namespace TEXT PRIMARY KEY,body TEXT NOT NULL CHECK(length(body)<=2048)) STRICT;").map_err(db)?;
    c.execute("INSERT INTO garmin_personal_progress VALUES(?1,?2) ON CONFLICT(namespace) DO UPDATE SET body=excluded.body",
        params![credential_namespace(ctx,&ctx.branch)?,text(&canonical::value(p)?)?]).map_err(db)?;
    Ok(())
}

impl Store {
    pub fn garmin_personal_authority(
        &self,
        s: &Session,
        clock: &dyn Clock,
    ) -> Result<Option<Authority>> {
        self.require_owner_access(s, clock)?;
        if !self.scope.is_connect() || s.release_channel()? != "LOCAL_HOST_UI" {
            return Err(Error::new("SOURCE_NOT_ADMITTED"));
        }
        authority(&self.conn, &self.context(s)?, i64::MAX)
    }
    pub fn garmin_personal_control(
        &mut self,
        s: &Session,
        action: &mut Action,
        clock: &dyn Clock,
    ) -> Result<Authority> {
        let ctx = self.context(s)?;
        self.garmin_personal_authority(s, clock)?;
        if action.operation() != CONTROL {
            return Err(invalid());
        }
        action.require_health_review(self.scope.is_production())?;
        let g: Grant = serde_json::from_value(action.payload().clone()).map_err(|_| invalid())?;
        let id = action.request().to_owned();
        self.transact(|tx| {
            check_context(tx, s, &ctx.space, &ctx.principal)?;
            let prior = authority(tx, &ctx, i64::MAX)?;
            g.validate(prior.as_ref())?;
            business(tx)?;
            crate::grants::request_unused(tx, &id)?;
            action.consume(s, clock)?;
            let utc = clock.utc();
            audit(
                tx,
                &ctx,
                CONTROL,
                &id,
                "BUSINESS",
                s.release_channel()?,
                &utc,
            )?;
            tx.execute(
                "INSERT INTO confirmation VALUES(?1,?2,?3)",
                params![id, text(&action.history())?, utc],
            )
            .map_err(db)?;
            // Carry a verified checkpoint only within the same connection and consent chain.
            if matches!(g.operation.as_str(), "STOP" | "RESUME") {
                if let Some(mut p) = progress(tx, &ctx)?.filter(|p| Some(&p.control) == g.previous.as_ref()) {
                    p.control = id.clone();
                    p.round = id.clone();
                    write_progress(tx, &ctx, &p)?;
                }
            }
            Ok((id, g))
        })
    }
    pub fn garmin_personal_view(&mut self, s: &Session, clock: &dyn Clock) -> Result<Value> {
        let active = self.garmin_personal_authority(s, clock)?;
        let ctx = self.context(s)?;
        self.audited(s,"PAGE","GARMIN_PERSONAL_STATUS",&clock.utc(),|c|{
            let last:Option<(String,String)>=c.query_row("SELECT f.request_id,f.recorded_at FROM confirmation f JOIN receipt r USING(request_id)
                JOIN confirmation g ON g.request_id=json_extract(f.body,'$.authority')
                WHERE json_extract(f.body,'$.operation')='GARMIN_PERSONAL_SAVE' AND json_extract(g.body,'$.payload.connection')=?1
                ORDER BY CAST(json_extract(r.body,'$.data_revision') AS INTEGER) DESC LIMIT 1",
                [active.as_ref().map(|a|a.1.connection.as_str())],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;
            let p=progress(c,&ctx)?.filter(|p|active.as_ref().is_some_and(|a|a.0==p.control));
            Ok(json!({"connected":active.as_ref().is_some_and(|a|a.1.connected()),"enabled":active.as_ref().is_some_and(|a|a.1.enabled()),
                "control":active.as_ref().map(|a|&a.0),"start_year":active.as_ref().and_then(|a|a.1.start_year.as_deref()),"span":active.as_ref().map_or("7",|a|a.1.span.as_str()),
                "last":last.map(|(id,at)|json!({"id":id,"at":at})),"progress":p}))
        })
    }
    pub fn garmin_personal_round(
        &mut self,
        s: &Session,
        control: &str,
        today: &str,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Progress> {
        self.require_owner_access(s, clock)?;
        let ctx = self.context(s)?;
        self.transact(|tx| {
            check_context(tx, s, &ctx.space, &ctx.principal)?;
            let (id, g) = authority(tx, &ctx, i64::MAX)?.ok_or_else(stale)?;
            if !g.enabled() || id != control {
                return Err(stale());
            }
            let span = g.span.parse().map_err(|_| invalid())?;
            let prior = progress(tx, &ctx)?.filter(|p| p.control == control);
            if let Some(p) = &prior {
                if !p.remaining.is_empty() && (g.start_year.is_none() || p.today == today) {
                    let valid = if p.history_page {
                        let from = p.covered_from.as_deref().ok_or_else(corrupt)?;
                        let year = g.history_year()?.ok_or_else(corrupt)?;
                        ptds_app::garmin_personal::older_interval(from, year)?.as_slice() == p.remaining
                    } else { intervals(&p.today, span)?.ends_with(&p.remaining) };
                    if !valid { return Err(corrupt()); }
                    return Ok(p.clone());
                }
            }
            let recent = intervals(today, span)?;
            let covered_from = prior.and_then(|p| {
                let prior_end = ptds_app::provider_api::date(&p.today).ok()?.next_day()?;
                (prior_end.to_string() >= recent[0].start && p.today.as_str() <= today)
                    .then_some(p.covered_from).flatten()
            });
            let p = Progress {
                control: id, round: ids.next()?, today: today.into(), remaining: recent,
                covered_from, history_page: false,
                outcome: "FETCHING".into(), checked_unix: None,
            };
            write_progress(tx, &ctx, &p)?;
            Ok(p)
        })
    }
    pub fn garmin_personal_pending(&self, s: &Session, control: &str, clock: &dyn Clock) -> Result<Option<Progress>> {
        let active = self.garmin_personal_authority(s, clock)?;
        if !active.is_some_and(|a| a.0 == control && a.1.enabled()) { return Err(stale()); }
        Ok(progress(&self.conn, &self.context(s)?)?.filter(|p| p.control == control && !p.remaining.is_empty()))
    }
    pub fn garmin_personal_result(
        &mut self,
        s: &Session,
        plan: &Progress,
        interval: &Interval,
        result: Result<&[Day]>,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Option<String>> {
        let attested = result.map(DailyPage::from_days);
        self.record_daily_page(s, plan, interval, attested.as_ref().map_err(Clone::clone), false, ids, clock, &clock.utc())
    }

    pub fn garmin_personal_page_result(
        &mut self, s: &Session, plan: &Progress, interval: &Interval, result: Result<&DailyPage>,
        ids: &dyn Ids, clock: &dyn Clock,
    ) -> Result<Option<String>> {
        self.garmin_personal_page_finished(s,plan,interval,result,ids,clock,&clock.utc())
    }

    pub fn garmin_personal_page_finished(
        &mut self, s:&Session, plan:&Progress, interval:&Interval, result:Result<&DailyPage>,
        ids:&dyn Ids, clock:&dyn Clock, started_at:&str,
    )->Result<Option<String>>{
        self.record_daily_page(s,plan,interval,result,true,ids,clock,started_at)
    }

    fn record_daily_page(
        &mut self, s: &Session, plan: &Progress, interval: &Interval, result: Result<&DailyPage>,
        from_response: bool, ids: &dyn Ids, clock: &dyn Clock, started_at:&str,
    ) -> Result<Option<String>> {
        self.require_owner_access(s, clock)?;
        let ctx = self.context(s)?;
        let profile = crate::retirement::profile(&self.conn)?;
        self.transact(|tx| {
            check_context(tx, s, &ctx.space, &ctx.principal)?;
            let (id, g) = authority(tx, &ctx, i64::MAX)?.ok_or_else(stale)?;
            let mut p = progress(tx, &ctx)?.ok_or_else(stale)?;
            if !g.enabled()
                || id != plan.control
                || p.control != id
                || p.round != plan.round
                || p.remaining.first() != Some(interval)
            {
                return Err(stale());
            }
            p.checked_unix = Some(ptds_app::connect_contract::unix(clock)?.to_string());
            let attempt = ids.next()?;
            let zone = clock.oura_zone().ok();
            let at = clock.utc();
            let page = match result {
                Ok(r) => r,
                Err(e) => {
                    p.outcome = match e.code {
                        "REAUTH_REQUIRED"
                        | "PROVIDER_ACCESS_DENIED"
                        | "PROVIDER_RATE_LIMITED"
                        | "GARMIN_NETWORK"
                        | "PROVIDER_SCHEMA"
                        | "GARMIN_PERSONAL_CONFLICT" => e.code,
                        _ => "GARMIN_SERVICE_UNAVAILABLE",
                    }
                    .into();
                    crate::day_receipts::garmin_result(tx,&ctx,&g.connection,&attempt,interval,
                        Err(&e),None,zone.as_deref(),started_at,&at)?;
                    write_progress(tx, &ctx, &p)?;
                    return Ok(None);
                }
            };
            let rows = page.days();
            let saved = save_days(tx, s, &ctx, &g, &id, interval, page, from_response, ids, &profile, clock)?;
            crate::day_receipts::garmin_result(tx,&ctx,&g.connection,&attempt,interval,
                Ok(page),saved.as_deref(),zone.as_deref(),started_at,&at)?;
            p.remaining.remove(0);
            if let Some(year) = g.history_year()? {
                // Empty pages advance exactly like populated pages. Failures leave the page pending.
                let covered = p.covered_from.as_ref().map_or(&interval.start, |d| d.min(&interval.start)).clone();
                p.covered_from = Some(covered.clone());
                if let Some(next) = ptds_app::garmin_personal::older_interval(&covered, year)? {
                    p.remaining.push(next);
                }
                p.history_page = !p.remaining.is_empty();
            }
            p.outcome = if !p.remaining.is_empty() {
                "PARTIAL"
            } else if rows.is_empty() {
                "EMPTY"
            } else if rows.iter().all(|d| d.steps.is_none()) {
                "MISSING_STEPS"
            } else if saved.is_some() {
                "SAVED"
            } else {
                "UP_TO_DATE"
            }
            .into();
            write_progress(tx, &ctx, &p)?;
            Ok(saved)
        })
    }
}

fn row(
    day: &Day,
    connection: &str,
    fetch: &str,
    locator_id: String,
    ordinal: usize,
    nature: &str,
) -> Result<ObservationData> {
    let location = Locator::GarminPersonalDay {
        connection_id: connection.into(),
        fetch_request_id: fetch.into(),
        vendor_day: day.day.clone(),
    };
    location.validate(0, None)?;
    let value = day.steps.map(|n| n.to_string());
    Ok(ObservationData {
        metric_id: ptds_app::garmin_personal::METRIC.into(),
        value_state: if value.is_some() { "EXACT" } else { "MISSING" }.into(),
        value: value.clone().unwrap_or_default(),
        canonical_value: value,
        unit: "count".into(),
        time_kind: "UNKNOWN".into(),
        observed_at: String::new(),
        observed_date: String::new(),
        utc_offset: String::new(),
        time_key: "UNKNOWN".into(),
        nature: nature.into(),
        trust_tier: "UNASSESSED".into(),
        trust_basis: String::new(),
        note: String::new(),
        location,
        ordinal: ordinal.to_string(),
        locator_id,
    })
}
pub(crate) fn source_day_hashes(page: &DailyPage) -> Result<std::collections::BTreeMap<String, String>> {
    let mut groups = std::collections::BTreeMap::<String, Vec<&Value>>::new();
    for row in page.source() {
        let date = row["calendarDate"].as_str().ok_or_else(invalid)?;
        groups.entry(date.into()).or_default().push(row);
    }
    groups.into_iter().map(|(day, rows)| {
        let bytes = serde_json::to_vec(&rows).map_err(|_| invalid())?;
        Ok((day, canonical::sha256(&bytes)))
    }).collect()
}

fn source_changed(tx: &Connection, connection: &str, days: &std::collections::BTreeMap<String, String>) -> Result<bool> {
    let mut latest = tx.prepare("SELECT j.value FROM confirmation f
        JOIN confirmation g ON g.request_id=json_extract(f.body,'$.authority')
        JOIN json_each(f.body,'$.source_days') j
        WHERE json_extract(f.body,'$.operation')='GARMIN_PERSONAL_SAVE'
        AND json_extract(g.body,'$.payload.connection')=?1 AND j.key=?2
        ORDER BY f.rowid DESC LIMIT 1").map_err(db)?;
    for (day, digest) in days {
        let old: Option<String> = latest.query_row(params![connection, day], |r| r.get(0)).optional().map_err(db)?;
        if old.as_ref() != Some(digest) { return Ok(true); }
    }
    Ok(false)
}

fn save_days(
    tx: &Connection,
    s: &Session,
    ctx: &Context,
    g: &Grant,
    control: &str,
    interval: &Interval,
    page: &DailyPage,
    from_response: bool,
    ids: &dyn Ids,
    profile: &ptds_app::provider_admission::AssetProfile,
    clock: &dyn Clock,
) -> Result<Option<String>> {
    interval.validate()?;
    let days = page.days();
    if days.is_empty() { return Ok(None); }
    if days.len() > 28 {
        return Err(invalid());
    }
    let mut changes = Vec::new();
    let mut previous_day = None;
    for day in days {
        ptds_app::provider_api::date(&day.day)?;
        if day.day < interval.start
            || day.day > interval.end
            || day.steps.is_some_and(|v| v > i32::MAX as u32)
            || previous_day.is_some_and(|p: &String| p >= &day.day)
        {
            return Err(invalid());
        }
        previous_day = Some(&day.day);
        let prior:Option<(String,i64,Option<String>)>=tx.query_row("SELECT observation_id,revision,json_extract(row_json,'$.canonical_value') FROM observation
            WHERE json_extract(row_json,'$.location.type')='GARMIN_PERSONAL_DAY' AND json_extract(row_json,'$.location.connection_id')=?1
            AND json_extract(row_json,'$.location.vendor_day')=?2 ORDER BY revision DESC LIMIT 1",
            params![g.connection,day.day],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(db)?;
        if prior
            .as_ref()
            .is_some_and(|v| day.steps.is_none() || v.2 == day.steps.map(|n| n.to_string()))
        {
            continue;
        }
        changes.push((day, prior));
    }
    let source_days = source_day_hashes(page)?;
    if days.iter().all(|d| d.steps.is_none()) {
        // A source-only receipt preserves explicit null or omitted counts without inventing measurements.
        changes.clear();
    }
    if changes.is_empty() && (!from_response || !source_changed(tx, &g.connection, &source_days)?) {
        return Ok(None);
    }
    business(tx)?;
    let request = ids.next()?;
    let source = ids.next()?;
    opaque(&request)?;
    opaque(&source)?;
    let utc = clock.utc();
    let version = revision(tx)? + 1;
    let mut items = Vec::new();
    let mut refs = Vec::new();
    for (i, (day, prior)) in changes.into_iter().enumerate() {
        let (oid, rev) = match prior {
            Some((id, n, _)) => (id, n + 1),
            None => (ids.next()?, 1),
        };
        opaque(&oid)?;
        let data = row(
            day,
            &g.connection,
            &request,
            ids.next()?,
            i + 1,
            &profile.nature,
        )?;
        data.validate_for_profile(&ptds_app::definitions()?, profile)?;
        refs.push(ObservationRef {
            observation_id: oid,
            revision: rev.to_string(),
        });
        items.push(data);
    }
    let original = serde_json::to_vec(page.source()).map_err(|_| invalid())?;
    let proof = json!({"operation":SAVE,"context":ctx,"request":request,"authority":control,"interval":interval,
        "source_sha256":canonical::sha256(&original),"source_days":source_days,
        "entries_digest":canonical::digest("input/1",&canonical::value(&items)?)?});
    append_api_rows(tx,s,ctx,SAVE,PURPOSE,request.clone(),source,&utc,version,refs,items,&proof,Some(original))?;
    Ok(Some(request))
}
pub(crate) use history::{verify_control_history, verify_save};

pub(super) fn append_api_rows(tx:&Connection,s:&Session,ctx:&Context,operation:&str,format:&str,request:String,source:String,
    utc:&str,version:i64,refs:Vec<ObservationRef>,items:Vec<ObservationData>,proof:&Value,original:Option<Vec<u8>>)->Result<()> {
    let locations = json!({"format":format,"coordinates":items.iter().map(|r|&r.location).collect::<Vec<_>>(),"ids":items.iter().map(|r|&r.locator_id).collect::<Vec<_>>()});
    let (hash,length,availability)=match original.as_deref(){
        Some(bytes)=>(canonical::sha256(bytes),bytes.len() as i64,"AVAILABLE"),
        None=>(String::new(),0,"UNAVAILABLE"),
    };
    tx.execute("INSERT INTO source VALUES(?1,'PROVIDER_API',?2,?3,?4,?5,?6,0,NULL,?7)",
        params![source,hash,length,original,availability,text(&locations)?,utc]).map_err(db)?;
    for (i, (r, data)) in refs.iter().zip(&items).enumerate() {
        let rev: i64 = r.revision.parse().map_err(|_| invalid())?;
        tx.execute("INSERT INTO observation(observation_id,revision,source_id,record_ordinal,status,previous_revision,recorded_at,row_json)
            VALUES(?1,?2,?3,?4,'ACTIVE',?5,?6,?7)",params![r.observation_id,rev,source,(i+1) as i64,(rev>1).then_some(rev-1),utc,text(&canonical::value(data)?)?]).map_err(db)?;
    }

    let digest = canonical::digest("command/1", &proof)?;
    let n = tx
        .execute(
            "UPDATE space SET data_revision=?1,version_count=version_count+?2,raw_bytes=raw_bytes+?3,history_dirty=1
        WHERE version_count+?2<=1000000 AND raw_bytes+?3<=104857600 AND raw_bytes+?3+metadata_bound<=535822336",
            params![version, refs.len() as i64,length],
        )
        .map_err(db)?;
    if n != 1 {
        return Err(Error::new("LIMIT_EXCEEDED"));
    }
    let seq = audit(
        tx,
        ctx,
        operation,
        &request,
        "BUSINESS",
        s.release_channel()?,
        utc,
    )?;
    let receipt = Receipt {
        space: ctx.space.clone(),
        principal: ctx.principal.clone(),
        branch_id: ctx.branch.clone(),
        request_id: request.clone(),
        source_id: source,
        command_digest: digest.clone(),
        status: "COMMITTED".into(),
        observations: refs,
        data_revision: version.to_string(),
        history_revision: (history_revision(tx)? + 1).to_string(),
        audit_seq: seq.to_string(),
    };
    crate::commit::finish(
        tx,
        &request,
        &digest,
        &text(&proof)?,
        &text(&canonical::value(&receipt)?)?,
        utc,
    )?;
    Ok(())
}
