use super::*;
use personal::http::{AuthFields, ClientAccount, Profile, identifier, unix_time};
use personal::node_profile::NodeProfile;
use ptds_app::eight_sleep::compat::{self, Account, ImportWindow, WindowRows};
use ptds_cli::eight_sleep::personal::{
    self, AccountToken, Diagnostic, LoginAttempt, Session, Stage,
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    version: String,
    #[serde(default)]
    manual_token_only: bool,
    user: String,
    devices: Vec<String>,
    zone: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    discovery_denials: Vec<DiscoveryDenial>,
}

// The bound account stores only the allowlisted codes from an actual discovery
// 403. The common parser also validates these fields when an old vault is reopened.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DiscoveryDenial {
    oauth: Option<String>,
    provider: Option<String>,
}
impl DiscoveryDenial {
    fn diagnostic(&self) -> Diagnostic {
        let reply = personal::Reply {
            status: 403,
            json: Some(json!({"error":self.oauth,"code":self.provider})),
            retry_after: None,
        };
        Diagnostic::from_reply(&reply, Stage::DeviceDiscovery, 0)
    }
}
pub(super) struct Connected {
    binding: Binding,
    account: Account,
    client: ClientAccount,
    wire: Session,
}
pub(super) type ReadResult = std::result::Result<(ImportWindow, Option<Diagnostic>), Failure>;

#[derive(Debug)]
pub(super) struct Failure {
    pub code: &'static str,
    pub diagnostic: Option<Diagnostic>,
    auth_fields: Option<AuthFields>,
}
impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        Self {
            code: e.code,
            diagnostic: None,
            auth_fields: None,
        }
    }
}
impl From<Diagnostic> for Failure {
    fn from(d: Diagnostic) -> Self {
        Self {
            code: d.reason,
            diagnostic: Some(d),
            auth_fields: None,
        }
    }
}

pub fn key(s: &ConnectService, g: &Grant) -> Result<String> {
    let ctx = s.flow.session.context()?;
    personal::slot(
        &ctx.space,
        &ctx.branch,
        &ctx.epoch,
        &ctx.principal,
        &g.connection,
        &g.personal.as_ref().ok_or_else(invalid)?.subject,
    )
}

fn owner_and_devices(me: &Value, subject: &str, utc: &str) -> Result<Binding> {
    let raw = me.get("user").unwrap_or(me);
    let id = raw
        .get("userId")
        .or_else(|| raw.get("id"))
        .ok_or_else(invalid)?;
    if compat::subject_id(id)? != subject {
        return Err(Error::new("EIGHT_ACCOUNT_MISMATCH"));
    }
    let zone = raw
        .get("timezone")
        .or_else(|| raw.get("timeZone"))
        .and_then(Value::as_str)
        .ok_or_else(|| Error::new("EIGHT_ZONE_REQUIRED"))?;
    fields::account_day(utc, Some(zone))?;
    let mut ids = std::collections::BTreeSet::new();
    if let Some(id) = raw.get("currentDeviceId").filter(|v| !v.is_null()) {
        ids.insert(identifier(id)?);
    }
    if let Some(list) = raw.get("devices").filter(|v| !v.is_null()) {
        let devices = list
            .as_array()
            .filter(|v| v.len() <= 32)
            .ok_or_else(|| Error::new("EIGHT_SCHEMA"))?;
        for v in devices {
            ids.insert(identifier(
                v.get("deviceId").or_else(|| v.get("id")).unwrap_or(v),
            )?);
        }
    }
    Ok(Binding {
        version: String::new(),
        manual_token_only: false,
        user: identifier(id)?,
        devices: ids.into_iter().collect(),
        zone: zone.to_owned(),
        discovery_denials: Vec::new(),
    })
}

fn device_body(id: &str, v: Value) -> Result<Value> {
    let mut d = v
        .get("result")
        .or_else(|| v.get("device"))
        .cloned()
        .unwrap_or(v);
    if !d.is_object() {
        return Err(Error::new("EIGHT_SCHEMA"));
    }
    if let Some(returned) = d.get("deviceId").or_else(|| d.get("id")) {
        if identifier(returned)? != id {
            return Err(Error::new("EIGHT_DEVICE_CHANGED"));
        }
    }
    // This identifier was requested on the authenticated account's device URL.
    d["deviceId"] = json!(id);
    Ok(d)
}

pub(super) struct Authenticated {
    client: ClientAccount,
    token: AccountToken,
}

impl Authenticated {
    fn sign_in(profile: Profile, input: Secret, cancel: &AtomicBool) -> std::result::Result<Self, Failure> {
        let mut client = ClientAccount::new(profile, input)?;
        let token = LoginAttempt::default().submit(&client.request("", None, None, cancel)).map_err(|mut diag| {
            diag.status = diag.status.or(client.last_auth_http());
            Failure { code: diag.reason, diagnostic: Some(diag), auth_fields: client.auth_fields() }
        })?;
        client.discard_password()?;
        Ok(Self {client, token})
    }
    fn discover(self, clock: &NativeClock, cancel: &AtomicBool) -> std::result::Result<Connected, Failure> {
        let mut connected = Connected::from_token(self.client, self.token, clock, cancel, true)?;
        connected.discover_sides(cancel)?;
        Ok(connected)
    }
}

impl Connected {
    #[cfg(all(test, feature = "engineering"))]
    pub fn open(
        profile: Profile,
        input: Secret,
        clock: &NativeClock,
        cancel: &AtomicBool,
    ) -> std::result::Result<Self, Failure> {
        let client = ClientAccount::new(profile, input)?;
        let request = client.request("", None, None, cancel);
        let token = LoginAttempt::default().submit(&request)?;
        Self::from_token(client, token, clock, cancel, false)
    }
    fn from_token(client: ClientAccount, token: AccountToken, clock: &NativeClock,
                  cancel: &AtomicBool, manual: bool) -> std::result::Result<Self, Failure> {
        let request = client.request("", None, None, cancel);
        let subject = token.subject.clone();
        let wire = Session::new(1, token);
        let wire = if manual { wire.manual_token_only() } else { wire };
        let me = wire.read(&request, 1, Stage::Account, &unix_time)?;
        let mut binding = owner_and_devices(&me, &subject, &clock.utc())?;
        binding.version = client.profile.identity()?;
        binding.manual_token_only = manual;
        // Device-state requests are made only on demand. Account sleep is already independently attributable.
        let account =
            Account::discover(&json!(binding.user), &json!({"userId":binding.user}), &[])?;
        Ok(Self {
            binding,
            account,
            client,
            wire,
        })
    }
    pub fn grant(&self, previous: Option<&Authority>) -> Result<Grant> {
        Ok(Grant {
            personal: Some(self.account.clone()),
            operation: "CONNECT".into(),
            previous: previous.map(|p| p.0.clone()),
            connection: NativeIds.next()?,
            side: "account".into(),
            zone: Some(self.binding.zone.clone()),
            start_year: None,
            recent_days: None,
        })
    }
    pub fn revoke(&self) {
        self.wire.revoke();
    }
    pub fn encode(&self) -> Result<Secret> {
        let (token, cooldown, halted) = self.wire.checkpoint()?;
        let bytes = serde_json::to_vec(&(
            &self.binding,
            &self.account,
            self.client.credentials().0.as_slice(),
            token.0.as_slice(),
            cooldown,
            halted,
        ))
        .map_err(|_| invalid())?;
        Secret::new(bytes)
    }
    pub fn restore(profile: Profile, g: &Grant, secret: Secret) -> Result<Self> {
        let (binding, account, login, token, cooldown, halted): (
            Binding,
            Account,
            Vec<u8>,
            Vec<u8>,
            u64,
            bool,
        ) = serde_json::from_slice(&secret.0).map_err(|_| invalid())?;
        if binding.discovery_denials.len() > binding.devices.len()
            || binding.version != profile.identity()?
            || g.personal.as_ref() != Some(&account)
            || g.zone.as_ref() != Some(&binding.zone)
            || compat::subject_id(&json!(binding.user))? != account.subject
        {
            return Err(Error::new("EIGHT_ACCOUNT_MISMATCH"));
        }
        let wire = Session::from_vault(
            1,
            AccountToken {
                subject: account.subject.clone(),
                token: Secret::new(token)?,
            },
            cooldown,
            halted,
        );
        let manual = binding.manual_token_only || cfg!(feature = "owner-acceptance");
        let wire = if manual { wire.manual_token_only() } else { wire };
        let mut client = ClientAccount::new(profile, Secret::new(login)?)?;
        if manual { client.discard_password()?; }
        Ok(Self {
            client,
            binding,
            account,
            wire,
        })
    }
    pub fn read(&self, kind: &'static str, clock: &NativeClock, cancel: &AtomicBool) -> ReadResult {
        let b = &self.binding;
        let day = fields::account_day(&clock.utc(), Some(&b.zone))?;
        let period = intervals(&day, 7)?.remove(0);
        let request = self.client.request(
            &b.user,
            None,
            Some((&period.start, &period.end, &b.zone)),
            cancel,
        );
        if kind == "sleep" {
            let body = self.wire.read(&request, 1, Stage::Trends, &unix_time)?;
            return Ok((
                compat::trends(&self.account, &self.account.subject, &period, &body)?
                    .with_transport_completion(request.complete_trends_response())
                    .prepare(&period, kind)?,
                None,
            ));
        }
        let mut readings = WindowRows::default();
        readings.outcome = "IDENTITY_INSUFFICIENT";
        let mut denied = None;
        for id in b
            .devices
            .iter()
            .filter(|id| self.account.beds.iter().any(|(device, _)| device == *id))
        {
            let request = self.client.request(&b.user, Some(id), None, cancel);
            let value = match self.wire.read(&request, 1, Stage::Device, &unix_time) {
                Ok(value) => value,
                Err(d) if d.stage == Stage::Device && d.status == Some(403) => {
                    denied.get_or_insert(d);
                    continue;
                }
                Err(d) => return Err(d.into()),
            };
            let d = device_body(id, value)?;
            let discovered = Account::discover(
                &json!(b.user),
                &json!({"userId":b.user}),
                std::slice::from_ref(&d),
            )?;
            // Only sides the user approved on this connection may reach the Store.
            let account = Account {
                subject: self.account.subject.clone(),
                beds: self
                    .account
                    .beds
                    .intersection(&discovered.beds)
                    .cloned()
                    .collect(),
            };
            let selected = compat::snapshot(&account, &period, &day, &d)?;
            readings.sources.extend(selected.sources);
            if selected.outcome == "UNSUPPORTED_FIELDS" && readings.rows.is_empty() {
                readings.outcome = "UNSUPPORTED_FIELDS";
            }
            if !selected.rows.is_empty() {
                readings.outcome = "READ";
                readings.rows.extend(selected.rows);
            }
        }
        let denied = denied.or_else(|| self.discovery_warning());
        if let Some(d) = &denied {
            if readings.rows.is_empty() {
                return Err(denied.unwrap().into());
            }
            readings.outcome = match d.reason {
                "EIGHT_SCOPE_DENIED" => "PARTIAL_DEVICE_SCOPE",
                "EIGHT_SUBSCRIPTION_REQUIRED" => "PARTIAL_DEVICE_SUBSCRIPTION",
                _ => "PARTIAL_DEVICE_FORBIDDEN",
            };
        }
        Ok((readings.prepare(&period, kind)?, denied))
    }
    pub fn discover_sides(&mut self, cancel: &AtomicBool) -> std::result::Result<(), Failure> {
        let mut beds = std::collections::BTreeSet::new();
        let mut denials = Vec::new();
        for id in &self.binding.devices {
            let r = self
                .client
                .request(&self.binding.user, Some(id), None, cancel);
            let value = match self.wire.read(&r, 1, Stage::DeviceDiscovery, &unix_time) {
                Ok(v) => v,
                Err(d) if d.stage == Stage::DeviceDiscovery && d.status == Some(403) => {
                    denials.push(DiscoveryDenial {
                        oauth: d.oauth,
                        provider: d.provider,
                    });
                    continue;
                }
                Err(d) => return Err(d.into()),
            };
            let d = device_body(id, value)?;
            beds.extend(
                Account::discover(
                    &json!(self.binding.user),
                    &json!({"userId":self.binding.user}),
                    &[d],
                )?
                .beds,
            );
        }
        self.account.beds = beds;
        self.account.validate()?;
        self.binding.discovery_denials = denials;
        Ok(())
    }
    fn discovery_warning(&self) -> Option<Diagnostic> {
        self.binding
            .discovery_denials
            .first()
            .map(DiscoveryDenial::diagnostic)
    }
    fn confirmation(&self, id: &str) -> Value {
        let reasons: std::collections::BTreeSet<_> = self
            .binding
            .discovery_denials
            .iter()
            .map(|denial| denial.diagnostic().reason)
            .collect();
        json!({"id":id,"sides":self.sides(),"zone":self.binding.zone,
            "discovery_reasons":reasons})
    }
    pub fn sides(&self) -> Vec<&str> {
        self.account
            .beds
            .iter()
            .map(|(_, side)| side.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }
}

pub(super) enum Work {
    #[cfg(not(feature = "engineering"))]
    ProfileInput(Result<(NodeProfile, Option<Secret>)>),
    Credentials(Result<(Profile, Secret)>),
    Authenticate(std::result::Result<Authenticated, Failure>),
    Login(std::result::Result<Connected, Failure>),
    Read(Arc<Connected>, ReadResult),
}
#[derive(Serialize, Deserialize)]
struct Gate {
    reason: String,
    retry_at: u64,
}
impl Gate {
    fn reason(&self) -> Option<&'static str> {
        if self.retry_at > unix_time() {
            return Some("EIGHT_COOLDOWN");
        }
        match self.reason.as_str() {
            "EIGHT_INVALID_CLIENT" => Some("EIGHT_INVALID_CLIENT"),
            "EIGHT_INVALID_REQUEST" => Some("EIGHT_INVALID_REQUEST"),
            "EIGHT_UNSUPPORTED_GRANT" => Some("EIGHT_UNSUPPORTED_GRANT"),
            "EIGHT_UNAUTHORIZED_CLIENT" => Some("EIGHT_UNAUTHORIZED_CLIENT"),
            _ => None,
        }
    }
}
fn gate_key(s: &ConnectService, profile: &Profile) -> Result<String> {
    let c = s.flow.session.context()?;
    ptds_app::canonical::digest(
        "input/1",
        &json!([
            "EIGHT_PERSONAL_PROFILE_ATTEMPT",
            &c.space,
            &c.branch,
            &c.principal,
            &c.epoch,
            profile.identity()?
        ]),
    )
}
fn prior_gate(v: &dyn Vault, slot: &str) -> Result<Option<Gate>> {
    match v.load(slot) {
        Ok(data) => serde_json::from_slice(&data.0)
            .map(Some)
            .map_err(|_| invalid()),
        Err(e) if e.code == "CREDENTIAL_MISSING" => Ok(None),
        Err(e) => Err(e),
    }
}

struct Flight {
    context: String,
    gate: String,
    prior: Option<Authority>,
    cancel: Arc<AtomicBool>,
    worker: JoinHandle<Work>,
}
struct AwaitingDiscovery {
    auth: Authenticated,
    context: String,
    prior: Option<Authority>,
    gate: String,
    id: String,
}
struct Pending {
    device: Connected,
    context: String,
    prior: Option<Authority>,
    id: String,
}
pub(super) struct PersonalLane {
    active: Option<(String, String, Arc<Connected>)>,
    flight: Option<Flight>,
    pending: Option<Pending>,
    verified: Option<AwaitingDiscovery>,
    auth_receipt: Option<Value>,
    receipt_context: Option<String>,
    #[cfg(not(feature="engineering"))]
    cached_profile: Option<(String, Option<Profile>)>,
    pub import: Option<(Authority, ImportWindow)>,
    pub diagnostic: Option<Diagnostic>,
    pub error: Option<&'static str>,
    #[cfg(feature = "engineering")]
    pub(super) fixture: Option<personal::fixture::Server>,
}
impl PersonalLane {
    pub fn new() -> Self {
        Self {
            active: None,
            flight: None,
            pending: None,
            verified: None,
            auth_receipt: None,
            receipt_context: None,
            #[cfg(not(feature="engineering"))]
            cached_profile: None,
            import: None,
            diagnostic: None,
            error: None,
            #[cfg(feature = "engineering")]
            fixture: None,
        }
    }
    pub fn running(&self) -> bool {
        self.flight.is_some() || self.import.is_some()
    }
    pub fn waiting(&self) -> bool {
        self.pending.is_some() || self.verified.is_some()
    }
    pub fn cancel(&mut self) {
        if let Some(f) = &self.flight {
            f.cancel.store(true, Ordering::Release);
        }
        if let Some((_, _, a)) = self.active.take() {
            a.revoke();
        }
        self.pending = None;
        self.verified = None;
        self.auth_receipt = None;
        self.receipt_context = None;
        self.import = None;
        self.error = None;
        self.diagnostic = None;
    }
    pub fn verified_view(&self) -> Option<&str> {
        self.verified.as_ref().map(|v| v.id.as_str())
    }
    pub fn receipt(&self) -> Option<&Value> { self.auth_receipt.as_ref() }

    fn receipt_slot(gate: &str) -> Result<String> {
        ptds_app::canonical::digest("input/1", &json!(["EIGHT_OWNER_AUTH_ATTEMPT_0270", gate]))
    }
    fn load_profile_receipt(&mut self, s: &ConnectService, vault: &dyn Vault, profile: &Profile) -> Result<()> {
        if !cfg!(feature="owner-acceptance") { return Ok(()); }
        let slot=Self::receipt_slot(&gate_key(s,profile)?)?;
        if self.receipt_context.as_ref() == Some(&slot) { return Ok(()); }
        self.auth_receipt=match vault.load(&slot) {
            Ok(raw)=>Some(serde_json::from_slice(&raw.0).map_err(|_|invalid())?),
            Err(e) if e.code=="CREDENTIAL_MISSING"=>None,
            Err(e)=>return Err(e),
        };
        self.receipt_context=Some(slot);
        Ok(())
    }
    fn store_receipt(&mut self, vault: &mut dyn Vault, gate: &str, receipt: Value) -> Result<()> {
        if cfg!(feature="owner-acceptance") {
            let slot=Self::receipt_slot(gate)?;
            vault.save(&slot,&Secret::new(serde_json::to_vec(&receipt).map_err(|_|invalid())?)?)?;
            self.receipt_context=Some(slot);
        }
        self.auth_receipt=Some(receipt);
        Ok(())
    }
    pub fn pending_view(&self) -> Option<Value> {
        self.pending.as_ref().map(|p| p.device.confirmation(&p.id))
    }
    #[cfg(not(feature = "engineering"))]
    fn node_profile(&mut self, s: &ConnectService, vault: &dyn Vault, with_key: bool) -> Result<Option<Profile>> {
        if !s.flow.store.scope().is_production() { return Ok(None); }
        if !cfg!(feature="owner-acceptance") { return Profile::product(); }
        let ctx = s.flow.session.context()?;
        let slot = NodeProfile::slot(&ctx)?;
        if !with_key {
            if let Some((key, profile)) = &self.cached_profile {
                if key == &slot { return Ok(profile.clone()); }
            }
        }
        let profile = match NodeProfile::load(vault, &ctx)? {
            Some(local) => Some(local),
            None => Profile::product()?,
        };
        self.cached_profile = Some((slot, profile.as_ref().map(Profile::descriptor)));
        Ok(profile)
    }

    pub fn profile_status(&mut self, s: &ConnectService, vault: &dyn Vault, read_receipt: bool) -> Result<(&'static str, Option<String>)> {
        #[cfg(feature = "engineering")]
        let profile: Result<Option<Profile>> = Ok(exercise_scope(s.flow.store.scope()).then(|| Profile::fixture(1)));
        #[cfg(not(feature = "engineering"))]
        let profile = self.node_profile(s, vault, false);
        let status = match profile {
            Ok(Some(p)) => {
                if read_receipt { self.load_profile_receipt(s, vault, &p)?; }
                let source = p.node_source().map(|source| format!("{} / {}", source, p.version));
                return Ok((if cfg!(feature="engineering") { "EXERCISE" } else { "READY" }, source));
            }
            Ok(None) => "MISSING",
            Err(e) if e.code == "EIGHT_PROFILE_INVALID" => "INVALID",
            Err(_) => "UNAVAILABLE",
        };
        if read_receipt {
            self.auth_receipt = None;
            self.receipt_context = None;
        }
        Ok((status, None))
    }

    #[cfg(not(feature = "engineering"))]
    pub fn choose_profile(&mut self, s: &ConnectService, prior: &Option<Authority>) -> Result<()> {
        if !cfg!(feature="owner-acceptance") || !s.flow.store.scope().is_production() || self.running() || self.waiting()
            || prior.as_ref().is_some_and(|a| a.1.connected()) { return Err(invalid()); }
        let ctx = s.flow.session.context()?;
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        self.flight = Some(Flight {
            context: ctx.session.clone(), gate: NodeProfile::slot(&ctx)?, prior: prior.clone(), cancel,
            worker: std::thread::spawn(move || Work::ProfileInput(crate::secure_input::eight_node_profile(&|| flag.load(Ordering::Acquire)))),
        });
        self.error=None;
        self.diagnostic=None;
        Ok(())
    }

    fn profile(&mut self, s: &ConnectService, vault: &dyn Vault) -> Result<Profile> {
        #[cfg(feature = "engineering")]
        {
            let _ = vault;
            if !exercise_scope(s.flow.store.scope()) { return Err(invalid()); }
            if self.fixture.is_none() { self.fixture = Some(personal::fixture::Server::start()?); }
            Ok(self.fixture.as_ref().unwrap().profile.clone())
        }
        #[cfg(not(feature = "engineering"))]
        { self.node_profile(s, vault, true)?.ok_or_else(|| Error::new("EIGHT_PERSONAL_UNCONFIGURED")) }
    }
    pub fn connect(
        &mut self,
        s: &ConnectService,
        vault: &mut dyn Vault,
        prior: &Option<Authority>,
        _clock: &NativeClock,
    ) -> Result<()> {
        if self.running() || self.waiting() || prior.as_ref().is_some_and(|a| a.1.connected()) {
            return Err(invalid());
        }
        let mut profile = self.profile(s, vault)?;
        let gate = gate_key(s, &profile)?;
        self.load_profile_receipt(s, vault, &profile)?;
        if cfg!(feature="owner-acceptance") && self.auth_receipt.is_some() {
            return Err(Error::new("EIGHT_ATTEMPT_RECORDED"));
        }
        if let Some(code) = prior_gate(vault, &gate)?.and_then(|g| g.reason()) {
            self.error = Some(code);
            return Err(Error::new(code));
        }
        let context=s.flow.session.context()?;
        profile.bind_installation(vault,&context.space,&context.principal)?;
        self.error = None;
        self.diagnostic = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let c = cancel.clone();
        let context = s.flow.session.context()?.session.clone();
        self.flight = Some(Flight {
            context,
            gate,
            prior: prior.clone(),
            cancel,
            worker: std::thread::spawn(move || {
                let result = (|| {
                    #[cfg(feature = "engineering")]
                    let input = personal::fixture::login()?;
                    #[cfg(not(feature = "engineering"))]
                    let input =
                        crate::secure_input::eight_account_login(&|| c.load(Ordering::Acquire))?;
                    Ok((profile, input))
                })();
                Work::Credentials(result)
            }),
        });
        Ok(())
    }
    pub fn discover(&mut self, s: &ConnectService, prior: &Option<Authority>, id: &str, clock: NativeClock) -> Result<()> {
        if self.running() { return Err(invalid()); }
        let session = s.flow.session.context()?.session.clone();
        let v = self.verified.as_ref().ok_or_else(invalid)?;
        if v.context != session || &v.prior != prior || v.id != id { return Err(invalid()); }
        let v = self.verified.take().ok_or_else(invalid)?;
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        self.flight = Some(Flight {context: session, gate: v.gate, prior: prior.clone(), cancel,
            worker: std::thread::spawn(move || Work::Login(v.auth.discover(&clock, &flag))),
        });
        Ok(())
    }
    pub fn confirm(
        &mut self,
        s: &mut ConnectService,
        vault: &mut dyn Vault,
        prior: &Option<Authority>,
        id: &str,
        clock: &NativeClock,
    ) -> Result<Authority> {
        let p = self.pending.take().ok_or_else(invalid)?;
        if p.id != id || p.context != s.flow.session.context()?.session || &p.prior != prior {
            return Err(invalid());
        }
        let g = p.device.grant(prior.as_ref())?;
        let slot = key(s, &g)?;
        vault.save(&slot, &p.device.encode()?)?;
        match control(s, &g, clock) {
            Ok(a) => {
                self.active = Some((p.context, a.0.clone(), Arc::new(p.device)));
                Ok(a)
            }
            Err(e) => {
                vault.erase(&slot)?;
                Err(e)
            }
        }
    }
    pub fn start(
        &mut self,
        s: &ConnectService,
        vault: &dyn Vault,
        a: &Authority,
        kind: &'static str,
        clock: NativeClock,
    ) -> Result<()> {
        if !a.1.enabled() || self.running() || self.waiting() {
            return Err(invalid());
        }
        let ctx = s.flow.session.context()?.session.clone();
        let agent = if let Some((_, _, x)) = self
            .active
            .as_ref()
            .filter(|(session, control, _)| session == &ctx && control == &a.0)
        {
            x.clone()
        } else {
            let p = self.profile(s, vault)?;
            let x = Arc::new(Connected::restore(p, &a.1, vault.load(&key(s, &a.1)?)?)?);
            self.active = Some((ctx.clone(), a.0.clone(), x.clone()));
            x
        };
        self.error = None;
        self.diagnostic = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let c = cancel.clone();
        self.flight = Some(Flight {
            context: ctx,
            gate: gate_key(s, &agent.client.profile)?,
            prior: Some(a.clone()),
            cancel,
            worker: std::thread::spawn(move || {
                let result = agent.read(kind, &clock, &c);
                Work::Read(agent, result)
            }),
        });
        Ok(())
    }
    pub fn poll(
        &mut self,
        s: &mut ConnectService,
        vault: &mut dyn Vault,
        clock: &NativeClock,
    ) -> Result<()> {
        if let Some((a, plan)) = self.import.take() {
            let batch =
                s.flow
                    .store
                    .eight_personal_batch(&s.flow.session, &a, &plan, &NativeIds, clock)?;
            if batch.next < batch.total {
                self.import = Some((a, plan));
            }
            return Ok(());
        }
        if !self.flight.as_ref().is_some_and(|f| f.worker.is_finished()) {
            return Ok(());
        }
        let f = self.flight.take().unwrap();
        let current = s.flow.store.eight_authority(&s.flow.session, clock)?;
        if f.cancel.load(Ordering::Acquire)
            || f.context != s.flow.session.context()?.session
            || current != f.prior
        {
            return Ok(());
        }
        let result = match f.worker.join().map_err(|_| invalid())? {
            #[cfg(not(feature = "engineering"))]
            Work::ProfileInput(result) => {
                let ctx = s.flow.session.context()?;
                if NodeProfile::slot(&ctx)? != f.gate { return Ok(()); }
                match result {
                    Ok((settings, key)) => {
                        settings.install(vault, &ctx, key.as_ref())?;
                        self.cached_profile = None;
                        self.receipt_context = None;
                        self.auth_receipt = None;
                        let installed = self.profile(s, vault)?;
                        self.load_profile_receipt(s, vault, &installed)?;
                    }
                    Err(e) => self.error = Some(e.code),
                }
                return Ok(());
            }
            Work::Credentials(result) => {
                // A cancelled local prompt consumes no request. Reserve the attempt
                // in this node before any worker can send the single POST.
                let (profile, input) = match result {
                    Ok(v) => v,
                    Err(e) => {self.error = Some(e.code); return Ok(());}
                };
                if gate_key(s, &profile)? != f.gate { return Err(invalid()); }
                if cfg!(feature="owner-acceptance") {
                    let provenance=json!({"source":profile.node_source(),"revision":profile.version,"binding_sha256":profile.identity()?});
                    self.store_receipt(vault, &f.gate, json!({"id":NativeIds.next()?,"at":clock.utc(),"outcome":"EIGHT_AUTH_RESULT_UNKNOWN","route":compat::ROUTE,"profile":provenance}))?;
                }
                let flag = f.cancel.clone();
                self.flight = Some(Flight {
                    worker: std::thread::spawn(move || Work::Authenticate(Authenticated::sign_in(profile, input, &flag))),
                    context: f.context, prior: f.prior, gate: f.gate, cancel: f.cancel,
                });
                return Ok(());
            }
            Work::Authenticate(result) => {
                let (outcome, status, oauth, provider, fields) = match &result {
                    Ok(auth) => ("AUTHENTICATED", auth.client.last_auth_http(), None, None, auth.client.auth_fields()),
                    Err(failure) => { let d=failure.diagnostic.as_ref();
                        (failure.code, d.and_then(|v|v.status), d.and_then(|v|v.oauth.as_ref()), d.and_then(|v|v.provider.as_ref()), failure.auth_fields)
                    }
                };
                let id = match self.auth_receipt.as_ref().and_then(|a|a["id"].as_str()) {
                    Some(id)=>id.to_owned(),None=>NativeIds.next()?,
                };
                let provenance=self.auth_receipt.as_ref().and_then(|r|r.get("profile")).cloned();
                self.store_receipt(vault, &f.gate, json!({"id":id, "at":clock.utc(), "outcome":outcome, "http_status":status, "oauth":oauth, "provider":provider, "fields":fields, "route":compat::ROUTE, "profile":provenance}))?;
                result.map(|auth| {
                    self.verified = Some(AwaitingDiscovery {auth, id, context:f.context, prior:current, gate:f.gate.clone()});
                })
            }
            Work::Login(r) => r.and_then(|device| {
                self.diagnostic = device.discovery_warning();
                self.pending = Some(Pending {
                    device,
                    prior: current,
                    context: f.context,
                    id: NativeIds.next()?,
                });
                Ok(())
            }),
            Work::Read(agent, r) => {
                let a = current.filter(|x| x.1.enabled()).ok_or_else(invalid)?;
                vault.save(&key(s, &a.1)?, &agent.encode()?)?;
                r.map(|(plan, warning)| {
                    self.diagnostic = warning;
                    self.import = Some((a, plan));
                })
            }
        };
        if let Err(e) = result {
            let gate = Gate {
                reason: e.code.into(),
                retry_at: e.diagnostic.as_ref().and_then(|d| d.retry_at).unwrap_or(0),
            };
            if gate.reason().is_some() {
                vault.save(
                    &f.gate,
                    &Secret::new(serde_json::to_vec(&gate).map_err(|_| invalid())?)?,
                )?;
            }
            self.error = Some(e.code);
            self.diagnostic = e.diagnostic;
        }
        Ok(())
    }
}
impl Drop for PersonalLane {
    fn drop(&mut self) {
        self.cancel();
        if let Some(f) = self.flight.take() {
            let _ = f.worker.join();
        }
    }
}

#[cfg(all(test, feature = "engineering"))]
#[test]
fn denied_password_reauthentication_stays_an_account_failure() {
    let cancel=AtomicBool::new(false);
    let clock=NativeClock::default();
    let mut stages=Vec::new();
    for during_discovery in [true,false] {
        let fixture=personal::fixture::Server::with_reauthentication_denial(during_discovery).unwrap();
        let mut connection=Connected::open(fixture.profile.clone(),personal::fixture::login().unwrap(),&clock,&cancel).unwrap();
        let discovery=connection.discover_sides(&cancel);
        let failure=if during_discovery {
            discovery.err()
        } else {
            discovery.unwrap();
            connection.read("device",&clock,&cancel).err()
        };
        stages.push(failure.and_then(|f|f.diagnostic).map(|d|(d.stage,d.status)));
    }
    assert_eq!(stages,vec![Some((Stage::PasswordReauthentication,Some(403)));2]);
}
#[cfg(all(test, feature = "engineering"))]
#[test]
fn discovery_denial_survives_confirmation_and_reopen() {
    let cancel = AtomicBool::new(false);
    let clock = NativeClock::default();
    for (body, expected, sibling) in [
        (
            json!({"error":"insufficient_scope"}),
            "EIGHT_SCOPE_DENIED",
            true,
        ),
        (
            json!({"code":"SUBSCRIPTION_REQUIRED"}),
            "EIGHT_SUBSCRIPTION_REQUIRED",
            false,
        ),
        (
            json!({"error":"private-marker","message":"untrusted detail"}),
            "EIGHT_FORBIDDEN_UNKNOWN",
            false,
        ),
    ] {
        let fixture = personal::fixture::Server::with_discovery_denial(sibling, body).unwrap();
        let mut local = Connected::open(
            fixture.profile.clone(),
            personal::fixture::login().unwrap(),
            &clock,
            &cancel,
        )
        .unwrap();
        local.discover_sides(&cancel).unwrap();
        let confirm = local.confirmation("example");
        assert_eq!(confirm["discovery_reasons"], json!([expected]));
        assert_eq!(
            confirm["sides"],
            if sibling { json!(["left"]) } else { json!([]) }
        );
        let grant = local.grant(None).unwrap();
        let encoded = local.encode().unwrap();
        let mut legacy: Value = serde_json::from_slice(&encoded.0).unwrap();
        legacy[0]
            .as_object_mut()
            .unwrap()
            .remove("discovery_denials");
        let old = Connected::restore(
            fixture.profile.clone(),
            &grant,
            Secret::new(serde_json::to_vec(&legacy).unwrap()).unwrap(),
        )
        .unwrap();
        assert!(old.discovery_warning().is_none());
        let restored = Connected::restore(fixture.profile.clone(), &grant, encoded).unwrap();
        let denied = if sibling {
            let (read, warning) = restored.read("device", &clock, &cancel).unwrap();
            assert_eq!(read.rows().len(), 2);
            assert_eq!(read.outcome(), "PARTIAL_DEVICE_SCOPE");
            warning.unwrap()
        } else {
            let failure = restored.read("device", &clock, &cancel).err().unwrap();
            assert_eq!(failure.code, expected);
            failure.diagnostic.unwrap()
        };
        assert_eq!(denied.reason, expected);
        assert_eq!(denied.status, Some(403));
        assert_eq!(denied.stage, Stage::DeviceDiscovery);
        let public_view = serde_json::to_string(&denied).unwrap();
        assert!(
            !public_view.contains("private-marker") && !public_view.contains("untrusted detail")
        );
        let (sleep, warning) = restored.read("sleep", &clock, &cancel).unwrap();
        assert_eq!(sleep.rows().len(), 6);
        assert!(warning.is_none());
    }
}
#[cfg(all(test, feature = "engineering"))]
#[test]
fn personal_device_one_forbidden_another_allowed() {
    let fixture = personal::fixture::Server::with_limited_device().unwrap();
    let cancel = AtomicBool::new(false);
    let clock = NativeClock::default();
    let mut local = Connected::open(
        fixture.profile.clone(),
        personal::fixture::login().unwrap(),
        &clock,
        &cancel,
    )
    .unwrap();
    local.discover_sides(&cancel).unwrap();
    assert_eq!(local.account.beds.len(), 2);
    let (status, warning) = local.read("device", &clock, &cancel).unwrap();
    assert_eq!(status.rows().len(), 2);
    assert!(
        status
            .rows()
            .iter()
            .all(|r| r.evidence.as_ref().unwrap().device.as_deref() == Some("exercise-pod"))
    );
    assert_eq!(status.outcome(), "PARTIAL_DEVICE_SCOPE");
    assert_eq!(warning.unwrap().status, Some(403));
    let (sleep, warning) = local.read("sleep", &clock, &cancel).unwrap();
    assert_eq!(sleep.rows().len(), 6);
    assert!(warning.is_none());
}
#[cfg(all(test, feature = "engineering"))]
#[test]
fn personal_connection_round_trip() {
    let fixture = personal::fixture::Server::start().unwrap();
    let cancel = AtomicBool::new(false);
    let clock = NativeClock::default();
    let refused = Secret::new(br#"["fiction@example.invalid","incorrect"]"#.to_vec()).unwrap();
    let err = Connected::open(fixture.profile.clone(), refused, &clock, &cancel)
        .err()
        .unwrap();
    assert_eq!(err.code, "EIGHT_INVALID_GRANT");
    assert_eq!(err.diagnostic.unwrap().status, Some(400));
    let mut local = Connected::open(
        fixture.profile.clone(),
        personal::fixture::login().unwrap(),
        &clock,
        &cancel,
    )
    .unwrap();
    local.discover_sides(&cancel).unwrap();
    assert_eq!(local.sides(), vec!["left"]);
    let grant = local.grant(None).unwrap();
    let credential = local.encode().unwrap();
    let restored = Connected::restore(fixture.profile.clone(), &grant, credential).unwrap();
    let (sleep, _) = restored.read("sleep", &clock, &cancel).unwrap();
    assert_eq!(sleep.rows().len(), 6);
    let (status, _) = restored.read("device", &clock, &cancel).unwrap();
    assert_eq!(status.rows().len(), 2);
    assert!(status.rows().iter().all(|row| row.side == "left"));
    assert!(Profile::product().unwrap().is_none());
}

#[cfg(all(test, feature="engineering"))]
#[test]
fn one_sign_in_stops_before_discovery_and_never_replays_an_expired_token() {
    use personal::fixture;
    let stop=AtomicBool::new(false);
    let server=fixture::Server::with_reauthentication_denial(true).unwrap();
    let auth=Authenticated::sign_in(server.profile.clone(),fixture::login().unwrap(),&stop).unwrap();
    assert_eq!(auth.client.last_auth_http(),Some(200));
    assert_eq!(auth.client.credentials().0.as_slice(),b"[]");
    assert_eq!(server.counts(),[1,0]);
    let denial=auth.discover(&NativeClock::default(),&stop).err().unwrap();
    assert_eq!(denial.diagnostic.unwrap().status,Some(401));
    assert_eq!(server.counts(),[1,2]);
    let rejection=fixture::Server::start().unwrap();
    let invalid=Secret::new(br#"["fixture@example.invalid","wrong"]"#.to_vec()).unwrap();
    let d=Authenticated::sign_in(rejection.profile.clone(),invalid,&stop).err().unwrap();
    assert_eq!(d.diagnostic.unwrap().oauth.as_deref(),Some("invalid_grant"));
    assert_eq!(rejection.counts(),[1,0]);
}


#[cfg(all(test, feature="owner-acceptance", not(feature="engineering")))]
mod node_setup_tests {
    use super::*;
    use ptds_app::connect_contract::{RuntimeAdmission, unhex};
    use std::path::PathBuf;

    #[derive(Default)]
    struct TestVault(std::collections::HashMap<String,Vec<u8>>, Option<String>);
    impl Vault for TestVault {
        fn save(&mut self,k:&str,v:&Secret)->Result<()> {self.0.insert(k.into(),v.0.to_vec());Ok(())}
        fn load(&self,k:&str)->Result<Secret> {
            if self.1.as_deref()==Some(k) { return Err(Error::new("CREDENTIAL_UNAVAILABLE")); }
            Secret::new(self.0.get(k).ok_or_else(||Error::new("CREDENTIAL_MISSING"))?.clone())
        }
        fn erase(&mut self,k:&str)->Result<()> {self.0.remove(k);Ok(())}
    }
    struct TestReview;
    impl Review for TestReview {
        fn confirm(&mut self,op:&str,_:&str,_:&str)->Result<ReviewKind>{
            assert_eq!(op,"CREATE_SPACE"); Ok(ReviewKind::InteractiveUnverified)
        }
    }

    #[test]
    fn owner_command_commits_local_profile_only_after_context_check() {
        let root=PathBuf::from(std::env::var_os("PTDS_EIGHT_TEST_ROOT").unwrap());
        std::fs::create_dir(root.join("spaces")).unwrap();
        let release=std::fs::read(std::env::var_os("PTDS_EIGHT_TEST_RELEASE").unwrap()).unwrap();
        let trust=unhex(env!("PTDS_PRODUCTION_VERIFY_KEY")).unwrap();
        let admission=RuntimeAdmission::historical_configuration(&release,&trust,&"1".repeat(32)).unwrap();
        let clock=NativeClock::default();
        let scope=HostStorageScope::connect_production(&root).unwrap();
        let target=scope.target("spaces","local-assets").unwrap();
        let mut vault=TestVault::default();
        let mut service=ConnectService::create_desktop(scope.clone(),&target,admission.clone(),&mut vault,&mut TestReview,&NativeIds,&clock).unwrap();
        let mut lane=Lane::new();
        let state=lane.action(&mut service,&mut vault,&clock,"EIGHT_STATE",&json!({})).unwrap();
        assert_eq!(state["eight_sleep"]["compat_ready"],false);
        assert_eq!(state["eight_sleep"]["can_install_profile"],true);
        assert_eq!(state["eight_sleep"]["compat_profile_state"],"MISSING");
        assert!(lane.action(&mut service,&mut vault,&clock,"EIGHT_PERSONAL_CONNECT",&json!({})).is_err());
        let ctx=service.flow.session.context().unwrap().clone();
        let key=NodeProfile::slot(&ctx).unwrap();
        for (blocked, expected) in [(true, "UNAVAILABLE"), (false, "INVALID")] {
            vault.0.insert(key.clone(), b"invalid synthetic descriptor".to_vec());
            vault.1 = blocked.then(|| key.clone());
            let mut recovering = Lane::new();
            let snapshot = recovering.action(&mut service, &mut vault, &clock, "EIGHT_STATE", &json!({})).unwrap();
            assert_eq!(snapshot["eight_sleep"]["compat_profile_state"], expected);
            assert_eq!(snapshot["eight_sleep"]["compat_ready"], false);
            assert!(snapshot["eight_sleep"]["auth_receipt"].is_null());
            vault.erase(&key).unwrap();
            vault.1 = None;
            let recovered = recovering.action(&mut service, &mut vault, &clock, "EIGHT_STATE", &json!({})).unwrap();
            assert_eq!(recovered["eight_sleep"]["compat_profile_state"], "MISSING");
            assert!(recovered["eight_sleep"]["error"].is_null());
        }
        for revoked in [true,false] {
            let p=NodeProfile::parse(br#"{"format":"PTDS_EIGHT_NODE_CLIENT_1","client_id":"synthetic-owner","auth_method":"client_secret_post","source":"isolated-test","revision":"1"}"#).unwrap();
            lane.personal.flight=Some(Flight {
                context:ctx.session.clone(),prior:None,gate:key.clone(),cancel:Arc::new(AtomicBool::new(revoked)),
                worker:std::thread::spawn(move||Work::ProfileInput(Ok((p, Some(Secret::new(b"test-key".to_vec()).unwrap()))))),
            });
            while !lane.personal.flight.as_ref().unwrap().worker.is_finished() { std::thread::yield_now(); }
            lane.personal.poll(&mut service,&mut vault,&clock).unwrap();
            assert_eq!(vault.0.contains_key(&key),!revoked);
        }
        let state=lane.action(&mut service,&mut vault,&clock,"EIGHT_STATE",&json!({})).unwrap();
        let e=&state["eight_sleep"]; assert_eq!(e["compat_ready"],true);
        assert_eq!(e["compat_source"],"isolated-test / 1"); assert!(e["auth_receipt"].is_null());
        assert!(!e.to_string().contains("test-key"));
        let profile=lane.personal.profile(&service,&vault).unwrap();
        lane.personal.flight=Some(Flight {
            context:ctx.session.clone(),prior:None,gate:gate_key(&service,&profile).unwrap(),cancel:Arc::new(AtomicBool::new(false)),
            worker:std::thread::spawn(||Work::Credentials(Err(Error::new("CANCELLED")))),
        });
        while !lane.personal.flight.as_ref().unwrap().worker.is_finished() {std::thread::yield_now();}
        lane.personal.poll(&mut service,&mut vault,&clock).unwrap();
        assert!(lane.personal.receipt().is_none() && !lane.personal.running());
        drop(lane);service.close().unwrap();
        let mut reopened=ConnectService::open_desktop(scope,&target,admission,&mut vault,&NativeIds,&clock).unwrap();
        let e=Lane::new().action(&mut reopened,&mut vault,&clock,"EIGHT_STATE",&json!({})).unwrap();
        assert_eq!(e["eight_sleep"]["compat_ready"],true);
        assert_eq!(e["eight_sleep"]["compat_profile_state"],"READY");
        assert!(e["eight_sleep"]["auth_receipt"].is_null());
        reopened.close().unwrap();
    }
}
