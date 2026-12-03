use super::*;
use ptds_app::{
    eight_sleep::{self as fields, Bed, Reading},
    garmin_personal::{Interval, intervals, older_interval_to},
    ports::{Review, ReviewKind},
};
use ptds_cli::{
    eight_sleep::{ClientSession, Grant as Token},
    oura_credentials::Secret,
};
use ptds_sqlite::{
    HostStorageScope,
    eight_sleep::{Authority, CONTROL, Checkpoint, Grant},
};
use std::{
    thread::JoinHandle,
    time::{Duration, Instant},
};

mod personal_account;
#[cfg(feature="engineering")]
pub(crate) mod rehearsal;

const CADENCE: Duration = Duration::from_secs(1800);
pub fn known(op: &str) -> bool {
    matches!(
        op,
        "EIGHT_STATE"
            | "EIGHT_CONNECT" | "EIGHT_PERSONAL_PROFILE" | "EIGHT_PERSONAL_DISCOVER" | "EIGHT_PERSONAL_CONFIRM" | "EIGHT_PERSONAL_CONNECT" | "EIGHT_PERSONAL_SLEEP" | "EIGHT_PERSONAL_DEVICE"
            | "EIGHT_CONFIRM"
            | "EIGHT_CANCEL"
            | "EIGHT_SYNC"
            | "EIGHT_STOP"
            | "EIGHT_RESUME"
            | "EIGHT_DISCONNECT"
            | "EIGHT_HISTORY"
    )
}
fn invalid() -> Error {
    Error::new("EIGHT_CONNECTION_CHANGED")
}
#[cfg(feature="engineering")]
fn exercise_scope(scope: &HostStorageScope) -> bool {
    if cfg!(feature="owner-acceptance") {return !scope.is_production() && crate::imports::root()==Some(scope.root());}
    !scope.is_production() && [option_env!("PTDS_UNIFIED_OWNER_ROOT"), option_env!("PTDS_UNIFIED_AUDITOR_ROOT"), option_env!("PTDS_REPORT_UPGRADE_AUTHOR_ROOT")]
        .into_iter().flatten().any(|p| scope.root() == std::path::Path::new(p))
}

fn client(scope: &HostStorageScope) -> Result<ClientSession> {
    #[cfg(feature = "engineering")]
    {
        if !exercise_scope(scope) {
            return Err(invalid());
        }
        ClientSession::exercise()
    }
    #[cfg(not(feature = "engineering"))]
    {
        if !scope.is_production() {
            return Err(invalid());
        }
        ClientSession::official()
    }
}
fn slot(s: &ConnectService, id: &str) -> Result<String> {
    let ctx = s.flow.session.context()?;
    ptds_app::canonical::digest(
        "input/1",
        &json!([
            "EIGHT_SLEEP_READ",
            ctx.space,
            ctx.branch,
            ctx.epoch,
            ctx.principal,
            id
        ]),
    )
}
fn encode(token: &Token) -> Result<Secret> {
    let raw = |s: &Secret| {
        std::str::from_utf8(&s.0)
            .map(str::to_owned)
            .map_err(|_| invalid())
    };
    let data = json!({"client":token.client_id,"bearer":raw(&token.bearer)?,"refresh":token.refresh.as_ref().map(raw).transpose()?});
    Secret::new(serde_json::to_vec(&data).map_err(|_| invalid())?)
}
fn decode(secret: Secret) -> Result<Token> {
    let mut v: Value = serde_json::from_slice(&secret.0).map_err(|_| invalid())?;
    let text = |v: &mut Value| match v.take() {
        Value::String(s) => Ok(s),
        _ => Err(invalid()),
    };
    Ok(Token {
        client_id: text(&mut v["client"])?,
        bearer: Secret::new(text(&mut v["bearer"])?.into_bytes())?,
        refresh: if v["refresh"].is_null() {
            None
        } else {
            Some(Secret::new(text(&mut v["refresh"])?.into_bytes())?)
        },
    })
}
struct Click;
impl Review for Click {
    fn confirm(&mut self, op: &str, _: &str, _: &str) -> Result<ReviewKind> {
        if op == CONTROL {
            Ok(ReviewKind::InteractiveUnverified)
        } else {
            Err(invalid())
        }
    }
}
fn control(s: &mut ConnectService, g: &Grant, clock: &NativeClock) -> Result<Authority> {
    let mut action = s.flow.session.prepare_action(
        CONTROL,
        ptds_app::canonical::value(g)?,
        &mut Click,
        &NativeIds,
        clock,
    )?;
    s.flow
        .store
        .eight_control(&s.flow.session, &mut action, clock)
}
type PublicReturn = (Vec<Reading>,Vec<fields::owned_fields::SourceRecord>);
enum Completed {
    Login(Token, Bed),
    Fetch {
        token: Token,
        rows: Result<PublicReturn>,
    },
}
enum Job {
    Login {
        previous: Option<String>,
    },
    Fetch {
        a: Authority,
        p: Checkpoint,
        period: Interval,
    },
}
struct Flight {
    job: Job,
    context: String,
    cancel: Arc<AtomicBool>,
    thread: JoinHandle<Result<Completed>>,
}
struct Pending {
    token: Token,
    bed: Bed,
    previous: Option<String>,
    context: String,
    id: String,
}
pub struct Lane {
    personal:personal_account::PersonalLane,
    login_stage:Arc<std::sync::atomic::AtomicU8>,
    flight: Option<Flight>,
    pending: Option<Pending>,
    next: Instant,
    error: Option<&'static str>,
}
impl Drop for Lane {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl Lane {
    pub fn new() -> Self {
        Self {
            personal:personal_account::PersonalLane::new(),
            login_stage:Arc::default(),flight: None,
            pending: None,
            next: Instant::now(),
            error: None,
        }
    }
    pub fn running(&self) -> bool {
        self.personal.running() || self.flight.is_some()
    }
    fn cancel(&mut self) {
        self.personal.cancel();
        self.pending = None;
        if let Some(f) = self.flight.take() {
            f.cancel.store(true, Ordering::Release);
            let _ = f.thread.join();
        }
    }
    fn launch(
        &mut self,
        s: &ConnectService,
        job: Job,
        run: impl FnOnce(ClientSession, &AtomicBool) -> Result<Completed> + Send + 'static,
    ) -> Result<()> {
        if self.running() {
            return Err(Error::new("HOST_BUSY"));
        }
        let net = client(s.flow.store.scope())?;
        let context = s.flow.session.context()?.session.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let c = cancel.clone();
        self.flight = Some(Flight {
            job,
            context,
            cancel,
            thread: std::thread::spawn(move || run(net, &c)),
        });
        Ok(())
    }
    fn fetch(
        &mut self,
        s: &mut ConnectService,
        vault: &dyn Vault,
        clock: &NativeClock,
        a: Authority,
    ) -> Result<()> {
        if !a.1.enabled() {
            return Err(invalid());
        }
        let anchor = fields::account_day(&clock.utc(), a.1.zone.as_deref())?;
        let recent = intervals(&anchor, 7)?.remove(0);
        let mut p = s.flow.store.eight_progress(&s.flow.session, &a, clock)?;
        if p.day != anchor {
            if !ptds_app::provider_api::date(&p.day)
                .ok()
                .and_then(|d| d.next_day())
                .is_some_and(|d| d.to_string() >= recent.start)
            {
                p.covered_from = None;
            }
            p.pending = None;
        }
        if p.control!=a.0 {p.pending=None;}
        let period = p.pending.clone().unwrap_or(recent);
        p.day = anchor.clone();
        p.control = a.0.clone();
        p.pending = Some(period.clone());
        p.outcome = "FETCHING".into();
        s.flow
            .store
            .eight_checkpoint(&s.flow.session, &a, &p, clock)?;
        let mut token = decode(vault.load(&slot(s, &a.1.connection)?)?)?;
        let network_clock = *clock;
        let expected = a.1.side.clone();
        let connection = a.1.connection.clone();
        let zone =
            a.1.zone
                .clone()
                .ok_or_else(|| Error::new("EIGHT_ZONE_REQUIRED"))?;
        self.launch(
            s,
            Job::Fetch {
                a,
                p,
                period: period.clone(),
            },
            move |net, cancel| {
                let read = |token: &Token| -> Result<PublicReturn> {
                    let reader = net.reader(token, cancel)?;
                    let status = reader.read("get_device_status", json!({}), cancel)?;
                    let bound = fields::bed(&status)?;
                    if bound.side != expected {
                        return Err(Error::new("EIGHT_SIDE_CHANGED"));
                    }
                    if bound.zone != zone {
                        return Err(Error::new("EIGHT_ZONE_CHANGED"));
                    }
                    let schema = reader.tools(cancel)?;
                    let args = fields::date_args(&schema, "get_sleep_days", &period)?;
                    let days = reader.read("get_sleep_days", args, cancel)?;
                    let settings = if period.start <= anchor && anchor <= period.end {
                        reader.read("get_temperature_settings", json!({}), cancel)?
                    } else {
                        json!({})
                    };
                    let checked = fields::account_day(&network_clock.utc(), Some(&bound.zone))?;
                    let mut rows=fields::inspect(&days,&settings,&bound,&period,&checked)?;
                    let docs=fields::owned_fields::official_documents(&connection,&status,&days,&settings,&bound,&period,&checked)?;
                    rows.retain(|row|{
                        let kind=if row.tool=="get_sleep_days"{"mcp_sleep"}else{"mcp_settings"};
                        let value_path=format!("{}/value",row.path);
                        docs.iter().any(|doc|doc.kind==kind && doc.day==row.day && doc.fields.iter().any(|f|
                            (f.path==row.path || f.path==value_path) && f.value.is_number()))
                    });
                    Ok((rows,docs))
                };
                let mut rows = read(&token);
                if rows
                    .as_ref()
                    .err()
                    .is_some_and(|e| e.code == "REAUTH_REQUIRED")
                {
                    if let Some(refresh) = token.refresh.as_ref() {
                        match net.renew(&token.client_id, refresh, cancel) {
                            Ok(mut next) => {
                                if next.refresh.is_none() {
                                    next.refresh = token.refresh.take();
                                }
                                token = next;
                                rows = read(&token);
                            }
                            Err(e) => rows = Err(e),
                        }
                    }
                }
                Ok(Completed::Fetch { token, rows })
            },
        )
    }
    fn finish(
        &mut self,
        s: &mut ConnectService,
        vault: &mut dyn Vault,
        clock: &NativeClock,
    ) -> Result<()> {
        let f = self.flight.take().ok_or_else(invalid)?;
        let current = s.flow.store.eight_authority(&s.flow.session, clock)?;
        if f.context != s.flow.session.context()?.session {
            return Err(invalid());
        }
        let done = f.thread.join().map_err(|_| Error::new("EIGHT_NETWORK"))??;
        match (f.job, done) {
            (Job::Login { previous }, Completed::Login(token, bed))
                if previous.as_ref() == current.as_ref().map(|a| &a.0) =>
            {
                self.pending = Some(Pending {
                    token,
                    bed,
                    previous,
                    context: f.context,
                    id: NativeIds.next()?,
                });
                Ok(())
            }
            (Job::Fetch { a, mut p, period }, Completed::Fetch { token, rows })
                if current.as_ref() == Some(&a) && a.1.enabled() =>
            {
                vault.save(&slot(s, &a.1.connection)?, &encode(&token)?)?;
                p.at = clock.utc();
                self.next = Instant::now() + CADENCE;
                match rows {
                    Ok((rows,docs)) => {
                        let saved = s.flow.store.eight_save_public_return(
                            &s.flow.session,
                            &a.0,
                            &period,
                            &rows,
                            &docs,
                            &NativeIds,
                            clock,
                        )?;
                        p.outcome = if saved.is_some() {
                            "SAVED"
                        } else if rows.is_empty() {
                            "EMPTY"
                        } else {
                            "UNCHANGED"
                        }
                        .into();
                        let from = p
                            .covered_from
                            .as_deref()
                            .map_or(period.start.as_str(), |old| {
                                std::cmp::min(old, &period.start)
                            })
                            .to_owned();
                        p.covered_from = Some(from.clone());
                        p.pending=older_interval_to(&from,&a.1.earliest(&p.day)?)?;
                        if p.pending.is_some() {
                            self.next = Instant::now() + Duration::from_secs(12);
                        }
                    }
                    Err(e) => {
                        p.outcome = e.code.into();
                        self.error = Some(e.code);
                    }
                }
                s.flow
                    .store
                    .eight_checkpoint(&s.flow.session, &a, &p, clock)
            }
            _ => Err(invalid()),
        }
    }
    pub fn poll(&mut self, s: &mut ConnectService, vault: &mut dyn Vault, clock: &NativeClock) {
        if let Err(e)=self.personal.poll(s,vault,clock){self.personal.error=Some(e.code);}
        if self.flight.as_ref().is_some_and(|f| f.thread.is_finished()) {
            self.error = None;
            if let Err(e) = self.finish(s, vault, clock) {
                self.error = Some(e.code);
                self.next = Instant::now() + CADENCE;
            }
        }
        if cfg!(feature="owner-acceptance") || self.running() || self.pending.is_some() || self.personal.waiting() || Instant::now() < self.next {
            return;
        }
        self.next = Instant::now() + CADENCE;
        if let Ok(Some(a)) = s.flow.store.eight_authority(&s.flow.session, clock) {
            if a.1.enabled() && a.1.personal.is_none() {
                self.error = self.fetch(s, vault, clock, a).err().map(|e| e.code);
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
    ) -> Result<Value> {
        #[cfg(feature="engineering")]
        let identity_status = if exercise_scope(s.flow.store.scope()) { "ENGINEERING_FIXTURE" } else { "INVALID_CONFIGURATION" };
        #[cfg(not(feature="engineering"))]
        let identity_status = ptds_cli::eight_sleep::product_identity_status();
        let login_ready = matches!(identity_status, "CONFIGURED_UNVERIFIED" | "ENGINEERING_FIXTURE");
        let mut prior = s.flow.store.eight_authority(&s.flow.session, clock)?;
        if op == "EIGHT_STATE" && let Some(value) = q.get("coverage_day") {
            let day = value.as_str().ok_or_else(invalid)?;
            let a = prior.as_ref().ok_or_else(invalid)?;
            return s.flow.store.eight_day_history(&s.flow.session, a, day, clock);
        }
        if op=="EIGHT_PERSONAL_CONNECT" && prior.as_ref().is_some_and(|a|a.1.connected()) {return Err(invalid());}
        let body = q.as_object().ok_or_else(invalid)?;
        if body.len() != usize::from(matches!(op, "EIGHT_CONFIRM" | "EIGHT_PERSONAL_CONFIRM" | "EIGHT_PERSONAL_DISCOVER" | "EIGHT_HISTORY")) {
            return Err(invalid());
        }
        match op {
            "EIGHT_STATE" => {},
            "EIGHT_CANCEL" => {
                self.cancel();
                self.error = None;
            }
            #[cfg(not(feature="engineering"))]
            "EIGHT_PERSONAL_PROFILE" if !self.running() && self.pending.is_none() => self.personal.choose_profile(s, &prior)?,
            "EIGHT_PERSONAL_CONNECT" if !self.running() && self.pending.is_none()=>{
                self.error=None;self.personal.connect(s,vault,&prior,clock)?;
            }
            "EIGHT_PERSONAL_DISCOVER"=>{
                self.personal.discover(s,&prior,q["id"].as_str().ok_or_else(invalid)?,*clock)?;
            }
            "EIGHT_PERSONAL_CONFIRM"=>{
                prior=Some(self.personal.confirm(s,vault,&prior,q["id"].as_str().ok_or_else(invalid)?,clock)?);
            }
            "EIGHT_PERSONAL_DEVICE"|"EIGHT_PERSONAL_SLEEP" if !self.running()=>{
                let a=prior.as_ref().filter(|a|a.1.personal.is_some()).ok_or_else(invalid)?;
                self.personal.start(s,vault,a,if op=="EIGHT_PERSONAL_SLEEP"{"sleep"}else{"device"},*clock)?;
            }
            "EIGHT_CONNECT" if !self.personal.waiting() && !prior.as_ref().is_some_and(|a| a.1.connected()) => {
                if !login_ready {
                    return Err(Error::new(identity_status));
                }
                self.pending = None;
                self.error = None;
                self.login_stage.store(0,Ordering::Release);
                let stage=self.login_stage.clone();
                self.launch(
                    s,
                    Job::Login {
                        previous: prior.as_ref().map(|a| a.0.clone()),
                    },
                    move |net, cancel| {
                        let token = net.connect_with_stage(cancel,|value|stage.store(value,Ordering::Release))?;
                        let reader = net.reader(&token, cancel)?;
                        let bed =
                            fields::bed(&reader.read("get_device_status", json!({}), cancel)?)?;
                        Ok(Completed::Login(token, bed))
                    },
                )?;
            }
            "EIGHT_CONFIRM" => {
                let p = self.pending.take().ok_or_else(invalid)?;
                if q["id"] != p.id
                    || p.context != s.flow.session.context()?.session
                    || p.previous.as_ref() != prior.as_ref().map(|a| &a.0)
                {
                    return Err(invalid());
                }
                let g = Grant {
                personal:None,
                    operation: "CONNECT".into(),
                    previous: p.previous,
                    connection: p.id,
                    side: p.bed.side,
                    zone: Some(p.bed.zone),
                    start_year: None,recent_days:None,
                };
                let key = slot(s, &g.connection)?;
                vault.save(&key, &encode(&p.token)?)?;
                match control(s, &g, clock) {
                    Ok(a) => prior = Some(a),
                    Err(e) => {
                        let _ = vault.erase(&key);
                        return Err(e);
                    }
                }
                self.error = None;
                self.next = Instant::now();
            }
            "EIGHT_SYNC" => {
                let a = prior.clone().ok_or_else(invalid)?;
                if !a.1.enabled() || a.1.personal.is_some() || self.running() {
                    return Err(invalid());
                }
                self.error = None;
                self.fetch(s, vault, clock, a)?;
            }
            "EIGHT_STOP" | "EIGHT_RESUME" | "EIGHT_DISCONNECT" | "EIGHT_HISTORY" => {
                let (old, mut g) = prior.clone().ok_or_else(invalid)?;
                if op=="EIGHT_HISTORY" && g.personal.is_some(){return Err(invalid());}
                let key=if let Some(a)=&g.personal{
                    let c=s.flow.session.context()?;
                    ptds_cli::eight_sleep::personal::slot(&c.space,&c.branch,&c.epoch,&c.principal,&g.connection,&a.subject)?
                }else{slot(s,&g.connection)?};
                g.previous = Some(old);
                g.operation = op.trim_start_matches("EIGHT_").to_string();
                if op == "EIGHT_HISTORY" {
                    if let Some(days @ (7 | 14 | 30)) = q["days"].as_u64() {
                        g.start_year = None;
                        g.recent_days = Some(days.to_string());
                    }
                    else {
                    let y = q["year"]
                        .as_u64()
                        .and_then(|n| u16::try_from(n).ok())
                        .filter(|n| {
                            (1900..=fields::account_day(&clock.utc(), g.zone.as_deref())
                                .ok()
                                .and_then(|d| d[..4].parse().ok())
                                .unwrap_or(0))
                                .contains(n)
                        })
                        .ok_or_else(invalid)?;
                    g.start_year = Some(y.to_string());g.recent_days=None;
                    }
                }
                prior = Some(control(s, &g, clock)?);
                self.cancel();
                self.error = None;
                self.next = Instant::now();
                if op == "EIGHT_DISCONNECT" {
                    vault.erase(&key)?;
                }
            }
            _ => return Err(invalid()),
        }
        let mut state = s.state();
        let progress = prior
            .as_ref()
            .map(|a| s.flow.store.eight_progress(&s.flow.session, a, clock))
            .transpose()?;
        #[cfg(feature="engineering")]
        let personal_ready=exercise_scope(s.flow.store.scope());
        #[cfg(not(feature="engineering"))]
        let personal_ready=false;
        let (profile_status, compat_source) = self.personal.profile_status(s, vault, op == "EIGHT_STATE")?;
        let compat_ready = matches!(profile_status, "READY" | "EXERCISE");
        state["eight_sleep"] = json!({"manual_acceptance":cfg!(feature="owner-acceptance"),"verified_login":self.personal.verified_view(),"auth_receipt":self.personal.receipt(),"identity_status":identity_status,"compat_fixture":personal_ready,"compat_ready":compat_ready,"compat_profile_state":profile_status,"compat_source":compat_source,"can_install_profile":cfg!(all(feature="owner-acceptance",not(feature="engineering"))) && s.flow.store.scope().is_production(),"personal_pending":self.personal.pending_view(),"diagnostic":self.personal.diagnostic,
            "route":if self.personal.running() || self.personal.waiting() || prior.as_ref().is_some_and(|a|a.1.connected()&&a.1.personal.is_some()){"PERSONAL_COMPAT_V1"}else{"OFFICIAL_MCP"},
            "batches":progress.as_ref().map(|p|&p.batches),
            "login_ready":login_ready,
            "connected":prior.as_ref().is_some_and(|a|a.1.connected()),"enabled":prior.as_ref().is_some_and(|a|a.1.enabled()),
            "side":prior.as_ref().filter(|a|a.1.connected()).map(|a|&a.1.side),"year":prior.as_ref().map(|a|a.1.history_year()).transpose()?.flatten(),
            "days":prior.as_ref().and_then(|a|a.1.recent_days.as_deref()).and_then(|days|days.parse::<u8>().ok()),"login_stage":self.login_stage.load(Ordering::Acquire),"zone":prior.as_ref().filter(|a|a.1.connected()).and_then(|a|a.1.zone.as_ref()),"pending":self.pending.as_ref().map(|p|json!({"side":p.bed.side,"zone":p.bed.zone,"id":p.id})), "running":self.running(),"error":self.personal.error.or(self.error),"progress":progress});
        Ok(state)
    }
}
