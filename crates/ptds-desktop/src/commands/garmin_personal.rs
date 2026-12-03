use super::*;
use ptds_app::{
    access::Action,
    garmin_personal::{DailyPage, Interval, intervals},
    ports::{Clock, Ids, Review, ReviewKind},
};
use ptds_cli::{garmin_personal_http::PersonalClient, oura_credentials::Secret};
use ptds_sqlite::{
    HostStorageScope,
    garmin_personal::{self as store, Authority, Grant, Progress},
};
use std::{
    thread::JoinHandle,
    time::{Duration, Instant},
};
const CADENCE: Duration = Duration::from_secs(30 * 60);
pub fn known(op: &str) -> bool {
    matches!(
        op,
        "GARMIN_PERSONAL_STATE"
            | "GARMIN_PERSONAL_CONNECT"
            | "GARMIN_PERSONAL_SYNC"
            | "GARMIN_PERSONAL_HISTORY"
            | "GARMIN_PERSONAL_STOP"
            | "GARMIN_PERSONAL_RESUME"
            | "GARMIN_PERSONAL_DISCONNECT"
            | "GARMIN_PERSONAL_CANCEL"
    )
}
fn client(scope: &HostStorageScope) -> Result<PersonalClient> {
    #[cfg(feature = "engineering")]
    {
        let bound = [
            option_env!("PTDS_UNIFIED_OWNER_ROOT"),
            option_env!("PTDS_UNIFIED_AUDITOR_ROOT"),
        ];
        if scope.is_production()
            || !bound
                .iter()
                .flatten()
                .any(|p| std::path::Path::new(p) == scope.root())
        {
            return Err(Error::new("GARMIN_ROUTE_UNAVAILABLE"));
        }
        PersonalClient::exercise()
    }
    #[cfg(not(feature = "engineering"))]
    {
        if !scope.is_production() {
            return Err(Error::new("GARMIN_ROUTE_UNAVAILABLE"));
        }
        PersonalClient::mainland()
    }
}
fn region(s: &ConnectService) -> Result<String> {
    let ctx = s.flow.session.context()?;
    let scope = s.flow.store.scope();
    if !crate::regions::read(scope, ctx, "GARMIN")?.is_some_and(|c| c.service == "CN") {
        return Err(Error::new("GARMIN_ROUTE_UNAVAILABLE"));
    }
    crate::regions::generation(scope, ctx)
}
pub(super) fn background_authority(s: &ConnectService, clock: &dyn Clock) -> Option<Authority> {
    if cfg!(feature="owner-acceptance") { return None; }
    let active = s.flow.store.garmin_personal_authority(&s.flow.session,clock).ok()??;
    (active.1.enabled() && region(s).is_ok_and(|r|r==active.1.region)).then_some(active)
}
fn today(clock: &NativeClock) -> Result<String> {
    Ok(
        ptds_app::oura_calendar::vendor_today(&clock.utc(), &ptds_app::oura_calendar::mac_zone()?)?
            .to_string(),
    )
}
// This adapter consumes the explicit card button or the native masked dialog's affirmative result.
struct CardChoice;
impl Review for CardChoice {
    fn confirm(&mut self, operation: &str, _: &str, _: &str) -> Result<ReviewKind> {
        if operation != store::CONTROL {
            return Err(Error::new("ACTION_NOT_AVAILABLE"));
        }
        Ok(ReviewKind::InteractiveUnverified)
    }
}
fn prepare(s: &ConnectService, g: &Grant, clock: &NativeClock) -> Result<Action> {
    s.flow.session.prepare_action(
        store::CONTROL,
        ptds_app::canonical::value(g)?,
        &mut CardChoice,
        &NativeIds,
        clock,
    )
}
enum Credential {
    Personal(Secret),
    Bearer(Secret),
}
enum Purpose {
    Connect {
        action: Action,
        grant: Grant,
        key: Secret,
        anchor: String,
    },
    Fetch(Progress),
}
struct Flight {
    purpose: Purpose,
    started_at: String,
    region: String,
    interval: Interval,
    cancel: Arc<AtomicBool>,
    thread: JoinHandle<Result<(Secret, Result<DailyPage>)>>,
}
pub struct Lane {
    flight: Option<Flight>,
    next: Instant,
    error: Option<&'static str>,
}
impl Lane {
    pub fn new() -> Self {
        Self {
            flight: None,
            next: Instant::now(),
            error: None,
        }
    }
    pub fn running(&self) -> bool {
        self.flight.is_some()
    }
    fn cancel(&mut self) {
        if let Some(f) = self.flight.take() {
            f.cancel.store(true, Ordering::Release);
            let _ = f.thread.join();
        }
    }
    fn launch(
        &mut self,
        s: &ConnectService,
        route: String,
        purpose: Purpose,
        credential: Credential,
        interval: Interval,
    ) -> Result<()> {
        if self.running() {
            return Err(Error::new("HOST_BUSY"));
        }
        let http = client(s.flow.store.scope())?;
        let cancel = Arc::new(AtomicBool::new(false));
        let signal = cancel.clone();
        let requested = interval.clone();
        let started_at = NativeClock::default().utc();
        let thread = std::thread::Builder::new()
            .name("garmin-personal".into())
            .spawn(move || {
                let token = match credential {
                    Credential::Personal(key) => http.exchange(&key, &signal)?,
                    Credential::Bearer(token) => token,
                };
                let response = http.steps(&token, &requested, &signal);
                Ok((token, response))
            })
            .map_err(|_| Error::new("GARMIN_NETWORK"))?;
        self.flight = Some(Flight {
            purpose,
            started_at,
            region: route,
            interval,
            cancel,
            thread,
        });
        self.error = None;
        Ok(())
    }
    fn fetch(
        &mut self,
        s: &mut ConnectService,
        vault: &dyn Vault,
        clock: &NativeClock,
        authority: &Authority,
    ) -> Result<()> {
        let (id, g) = authority;
        let route = region(s)?;
        if !g.enabled() || route != g.region {
            return Err(Error::new("GARMIN_PERSONAL_CHANGED"));
        }
        let plan = s.flow.store.garmin_personal_round(
            &s.flow.session,
            id,
            &today(clock)?,
            &NativeIds,
            clock,
        )?;
        let key = vault.load(&store::credential_namespace(
            s.flow.session.context()?,
            &g.connection,
        )?)?;
        let first = plan
            .remaining
            .first()
            .cloned()
            .ok_or(Error::new("GARMIN_PERSONAL_RANGE"))?;
        self.launch(
            s,
            route,
            Purpose::Fetch(plan),
            Credential::Personal(key),
            first,
        )
    }
    fn finish(
        &mut self,
        s: &mut ConnectService,
        vault: &mut dyn Vault,
        clock: &NativeClock,
    ) -> Result<()> {
        let Some(f) = self.flight.take() else {
            return Ok(());
        };
        let result = f
            .thread
            .join()
            .unwrap_or_else(|_| Err(Error::new("GARMIN_NETWORK")));
        if region(s)? != f.region {
            return Err(Error::new("GARMIN_PERSONAL_CHANGED"));
        }
        let session = &s.flow.session;
        let plan = match f.purpose {
            Purpose::Connect {
                mut action,
                grant,
                key,
                anchor,
            } => {
                let (_, response) = result.as_ref().map_err(Clone::clone)?;
                response.as_ref().map_err(Clone::clone)?;
                let ns = store::credential_namespace(session.context()?, &grant.connection)?;
                s.flow.store.require_owner_access(session, clock)?;
                vault.save(&ns, &key)?;
                let saved = match s
                    .flow
                    .store
                    .garmin_personal_control(session, &mut action, clock)
                {
                    Ok(g) => g,
                    Err(e) => {
                        let _ = vault.erase(&ns);
                        return Err(e);
                    }
                };
                s.flow
                    .store
                    .garmin_personal_round(session, &saved.0, &anchor, &NativeIds, clock)?
            }
            Purpose::Fetch(plan) => plan,
        };
        let (token, response) = match result {
            Ok((token, response)) => (Some(token), response),
            Err(e) => (None, Err(e)),
        };
        s.flow.store.garmin_personal_page_finished(
            session,
            &plan,
            &f.interval,
            response.as_ref().map_err(Clone::clone),
            &NativeIds,
            clock,
            &f.started_at,
        )?;
        response?;
        // Persist the completed interval before issuing the next one. A later restart can resume from this checkpoint.
        if let Some(rest) = s.flow.store.garmin_personal_pending(session, &plan.control, clock)? {
            let next = rest.remaining[0].clone();
            self.launch(
                s,
                f.region,
                Purpose::Fetch(rest),
                Credential::Bearer(token.ok_or(Error::new("REAUTH_REQUIRED"))?),
                next,
            )?;
        }
        Ok(())
    }
    pub fn poll(&mut self, s: &mut ConnectService, vault: &mut dyn Vault, clock: &NativeClock) {
        if let Some(f) = self.flight.as_ref() {
            if f.thread.is_finished() {
                let result = self.finish(s, vault, clock);
                self.error = result.err().map(|e| e.code);
                self.next = Instant::now() + CADENCE;
            }
        } else if !cfg!(feature="owner-acceptance") && Instant::now() >= self.next {
            self.next = Instant::now() + CADENCE;
            if let Some(a) = background_authority(s,clock)
            {
                if let Ok(view) = s.flow.store.garmin_personal_view(&s.flow.session, clock)
                    && view["progress"]["outcome"] != "PARTIAL"
                    && let Some(last) = view["progress"]["checked_unix"]
                        .as_str()
                        .and_then(|n| n.parse::<u64>().ok())
                    && let Ok(now) = ptds_app::connect_contract::unix(clock)
                    && now >= last
                    && now - last < CADENCE.as_secs()
                {
                    self.next =
                        Instant::now() + Duration::from_secs(CADENCE.as_secs() - (now - last));
                    return;
                }
                self.error = self.fetch(s, vault, clock, &a).err().map(|e| e.code);
            }
        }
    }
    pub fn action(
        &mut self,
        s: &mut ConnectService,
        vault: &mut dyn Vault,
        clock: &NativeClock,
        op: &str,
        q: &Value,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let args = q.as_object().ok_or(Error::new("INVALID_QUERY"))?;
        let takes_span = matches!(op, "GARMIN_PERSONAL_CONNECT" | "GARMIN_PERSONAL_SYNC");
        let takes_year = op == "GARMIN_PERSONAL_HISTORY";
        let recent=op=="GARMIN_PERSONAL_SYNC" && q.get("recent").and_then(Value::as_bool)==Some(true);
        if args.len() != usize::from(takes_span || takes_year)+usize::from(recent) {
            return Err(Error::new("INVALID_QUERY"));
        }
        let route = region(s)?;
        let current = s
            .flow
            .store
            .garmin_personal_authority(&s.flow.session, clock)?;
        if takes_span && !matches!(q["span"].as_u64(), Some(7 | 14 | 30)) {
            return Err(Error::new("GARMIN_PERSONAL_RANGE"));
        }
        let span = if takes_span {
            q["span"].as_u64().unwrap() as u8
        } else {
            current
                .as_ref()
                .and_then(|a| a.1.span.parse().ok())
                .unwrap_or(7)
        };
        match op {
            "GARMIN_PERSONAL_STATE" => {
                let _ = client(s.flow.store.scope())?;
            }
            "GARMIN_PERSONAL_CANCEL" => {
                self.cancel();
                self.error = None;
                self.next = Instant::now() + CADENCE;
            }
            "GARMIN_PERSONAL_CONNECT" => {
                if self.running() {
                    return Err(Error::new("HOST_BUSY"));
                }
                let _ = client(s.flow.store.scope())?;
                let anchor = today(clock)?;
                let dates = intervals(&anchor, span)?;
                let grant = Grant::make(
                    "CONNECT",
                    current.as_ref(),
                    &NativeIds.next()?,
                    &route,
                    span,
                )?;
                let key = crate::secure_input::garmin_personal_key(span, cancel)?;
                if region(s)? != route || cancel() {
                    return Err(Error::new("CANCELLED"));
                }
                let action = prepare(s, &grant, clock)?;
                let input = Secret::new(key.0.to_vec())?;
                let first = dates
                    .into_iter()
                    .next()
                    .ok_or(Error::new("GARMIN_PERSONAL_RANGE"))?;
                self.launch(
                    s,
                    route,
                    Purpose::Connect {
                        action,
                        grant,
                        key,
                        anchor,
                    },
                    Credential::Personal(input),
                    first,
                )?;
            }
            _ => {
                let mut active = current.ok_or(Error::new("GARMIN_PERSONAL_CHANGED"))?;
                let (_, g) = &active;
                if g.region != route {
                    return Err(Error::new("GARMIN_PERSONAL_CHANGED"));
                }
                let control = match op {
                    "GARMIN_PERSONAL_HISTORY" if g.enabled() => Some("HISTORY"),
                    "GARMIN_PERSONAL_SYNC" if !g.enabled() => {
                        return Err(Error::new("GARMIN_PERSONAL_STOPPED"));
                    }
                    "GARMIN_PERSONAL_SYNC" if span.to_string() == g.span && (g.start_year.is_none() || q.get("recent").is_none()) => None,
                    "GARMIN_PERSONAL_SYNC" => Some("RANGE"),
                    "GARMIN_PERSONAL_STOP" => Some("STOP"),
                    "GARMIN_PERSONAL_RESUME" => Some("RESUME"),
                    "GARMIN_PERSONAL_DISCONNECT" => Some("DISCONNECT"),
                    _ => return Err(Error::new("INVALID_QUERY")),
                };
                if let Some(control) = control {
                    let grant = if control == "HISTORY" {
                        let max_year: u16 = today(clock)?[..4].parse().map_err(|_| Error::new("INVALID_DATE"))?;
                        let year = q["year"].as_u64().and_then(|v| u16::try_from(v).ok())
                            .filter(|y| (1900..=max_year).contains(y)).ok_or(Error::new("GARMIN_PERSONAL_RANGE"))?;
                        Grant::history(&active, year)?
                    } else { Grant::make(control, Some(&active), &g.connection, &route, span)? };
                    let mut action = prepare(s, &grant, clock)?;
                    active = s.flow.store.garmin_personal_control(
                        &s.flow.session,
                        &mut action,
                        clock,
                    )?;
                    self.cancel();
                    self.error = None;
                    if control == "DISCONNECT" {
                        vault.erase(&store::credential_namespace(
                            s.flow.session.context()?,
                            &active.1.connection,
                        )?)?;
                    }
                }
                if active.1.enabled() {
                    self.fetch(s, vault, clock, &active)?;
                }
                self.next = Instant::now() + CADENCE;
            }
        }
        let mut state = s.state();
        let mut dto = s.flow.store.garmin_personal_view(&s.flow.session, clock)?;
        dto["running"] = json!(self.running());
        dto["error"] = json!(self.error);
        state["garmin_background"] = json!(background_authority(s,clock).is_some());
        state["garmin_personal"] = dto;
        Ok(state)
    }
}
impl Drop for Lane {
    fn drop(&mut self) {
        self.cancel();
    }
}
