//! A read-only account transport and single-flight credential lifecycle. The
//! engineering transport has its own identity and carries synthetic data only.
use crate::oura_credentials::Secret;
use ptds_app::eight_sleep::compat::ROUTE;
use ptds_app::{Error, Result, canonical};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, Condvar, Mutex};
use std::time::UNIX_EPOCH;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Stage {
    PasswordLogin,
    PasswordReauthentication,
    Account,
    Trends,
    DeviceDiscovery,
    Device,
}
impl Stage {
    fn auth(self) -> bool {
        matches!(self, Self::PasswordLogin | Self::PasswordReauthentication)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub stage: Stage,
    pub status: Option<u16>,
    pub oauth: Option<String>,
    pub provider: Option<String>,
    pub retry_at: Option<u64>,
    pub reason: &'static str,
}
pub struct Reply {
    pub status: u16,
    pub json: Option<Value>,
    pub retry_after: Option<String>,
}
fn code(v: Option<&Value>, allowed: &[&str]) -> Option<String> {
    v.and_then(Value::as_str)
        .filter(|v| allowed.contains(v))
        .map(str::to_owned)
}
fn wait_until(header: Option<&str>, now: u64) -> Option<u64> {
    let text = header?.trim();
    if text.len() > 128 {
        return None;
    }
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
        return Some(now.saturating_add(text.parse().unwrap_or(u64::MAX)));
    }
    httpdate::parse_http_date(text)
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}
impl Diagnostic {
    fn new(stage: Stage, reason: &'static str) -> Self {
        Self {
            stage,
            status: None,
            oauth: None,
            provider: None,
            retry_at: None,
            reason,
        }
    }
    pub fn from_reply(r: &Reply, stage: Stage, now: u64) -> Self {
        let b = r.json.as_ref();
        let oauth = code(
            b.and_then(|v| v.get("error")),
            &[
                "invalid_grant",
                "invalid_client",
                "invalid_request",
                "unsupported_grant_type",
                "unauthorized_client",
                "invalid_token",
                "insufficient_scope",
                "access_denied",
            ],
        );
        let provider = code(
            b.and_then(|v| v.get("code"))
                .or_else(|| b.and_then(|v| v.pointer("/error/code"))),
            &[
                "TOKEN_EXPIRED",
                "INVALID_TOKEN",
                "INSUFFICIENT_SCOPE",
                "SUBSCRIPTION_REQUIRED",
                "MEMBERSHIP_REQUIRED",
                "ACCESS_DENIED",
            ],
        );
        let reason = match (r.status, oauth.as_deref(), provider.as_deref()) {
            (400 | 401, Some("invalid_grant"), _) => "EIGHT_INVALID_GRANT",
            (400 | 401, Some("invalid_client"), _) => "EIGHT_INVALID_CLIENT",
            (400, Some("invalid_request"), _) => "EIGHT_INVALID_REQUEST",
            (400, Some("unsupported_grant_type"), _) => "EIGHT_UNSUPPORTED_GRANT",
            (400, Some("unauthorized_client"), _) => "EIGHT_UNAUTHORIZED_CLIENT",
            (401, Some("invalid_token"), _) | (401, _, Some("TOKEN_EXPIRED" | "INVALID_TOKEN"))
                if !stage.auth() =>
            {
                "EIGHT_TOKEN_EXPIRED"
            }
            (403, Some("insufficient_scope"), _) | (403, _, Some("INSUFFICIENT_SCOPE")) => {
                "EIGHT_SCOPE_DENIED"
            }
            (403, _, Some("SUBSCRIPTION_REQUIRED" | "MEMBERSHIP_REQUIRED")) => {
                "EIGHT_SUBSCRIPTION_REQUIRED"
            }
            (403, _, _) => "EIGHT_FORBIDDEN_UNKNOWN",
            (429, _, _) => "EIGHT_COOLDOWN",
            (500..=599, _, _) if stage.auth() => "EIGHT_AUTH_RESULT_UNKNOWN",
            (500..=599, _, _) => "EIGHT_SERVICE",
            (_, Some("access_denied"), _) => "EIGHT_USER_DENIED",
            (_, _, _) => "EIGHT_PROTOCOL_REJECTED",
        };
        let retry_at = (r.status == 429).then(|| {
            wait_until(r.retry_after.as_deref(), now).unwrap_or_else(|| now.saturating_add(60))
        });
        Self {
            stage,
            status: Some(r.status),
            oauth,
            provider,
            retry_at,
            reason,
        }
    }
}

impl Diagnostic {
    pub fn missing_response(stage: Stage) -> Self {
        Self::new(
            stage,
            if stage.auth() {
                "EIGHT_AUTH_RESULT_UNKNOWN"
            } else {
                "EIGHT_NETWORK"
            },
        )
    }
    pub fn bad_response(stage: Stage) -> Self {
        Self::new(
            stage,
            if stage.auth() {
                "EIGHT_AUTH_RESULT_UNKNOWN"
            } else {
                "EIGHT_SCHEMA"
            },
        )
    }
}
/// A single user decision grants at most one initial attempt, including an
/// ambiguous result. A later retry requires a fresh, explicit user action.
pub struct LoginAttempt {
    used: std::sync::atomic::AtomicBool,
}
impl Default for LoginAttempt {
    fn default() -> Self {
        Self { used: false.into() }
    }
}
impl LoginAttempt {
    pub fn submit(&self, net: &dyn ReadTransport) -> std::result::Result<AccountToken, Diagnostic> {
        if self.used.swap(true, std::sync::atomic::Ordering::AcqRel) {
            return Err(Diagnostic::new(
                Stage::PasswordLogin,
                "EIGHT_LOGIN_ALREADY_ATTEMPTED",
            ));
        }
        net.password(Stage::PasswordLogin)
    }
}

#[cfg(any(test, feature = "garmin-exercise"))]
pub mod fixture;
pub mod http;
pub mod node_profile;

pub struct AccountToken {
    pub subject: String,
    pub token: Secret,
}
/// Implementations perform one operation per call; they must never retry an authentication POST.
pub trait ReadTransport: Sync {
    fn password(&self, stage: Stage) -> std::result::Result<AccountToken, Diagnostic>;
    fn resource(&self, stage: Stage, token: &Secret) -> std::result::Result<Value, Diagnostic>;
}
struct State {
    generation: u64,
    subject: String,
    version: u64,
    token: Option<Arc<Secret>>,
    renewing: bool,
    stopped: bool,
    cooldown: u64,
    auth_error: Option<Diagnostic>,
}
pub struct Session {
    manual_token_only: bool,
    state: Mutex<State>,
    changed: Condvar,
}
impl Session {
    pub fn new(generation: u64, auth: AccountToken) -> Self {
        Self {
            manual_token_only: false,
            state: Mutex::new(State {
                generation,
                subject: auth.subject,
                version: 0,
                token: Some(Arc::new(auth.token)),
                renewing: false,
                stopped: false,
                cooldown: 0,
                auth_error: None,
            }),
            changed: Condvar::new(),
        }
    }
    /// Explicit one-time sign-in disables password reauthentication during reads.
    pub fn manual_token_only(mut self) -> Self {
        self.manual_token_only = true;
        self
    }

    pub fn from_vault(generation: u64, auth: AccountToken, cooldown: u64, halted: bool) -> Self {
        let result = Self::new(generation, auth);
        {
            let mut state = result.state.lock().unwrap();
            state.cooldown = cooldown;
            if halted {
                state.auth_error = Some(Diagnostic::new(
                    Stage::PasswordReauthentication,
                    "EIGHT_LOGIN_REVIEW_REQUIRED",
                ));
            }
        }
        result
    }
    pub fn checkpoint(&self) -> Result<(Secret, u64, bool)> {
        let state = self.state.lock().unwrap();
        if state.stopped {
            return Err(Error::new("EIGHT_REVOKED"));
        }
        let token = state
            .token
            .as_ref()
            .ok_or_else(|| Error::new("EIGHT_REVOKED"))?;
        Ok((
            Secret::new(token.0.to_vec())?,
            state.cooldown,
            state.auth_error.is_some(),
        ))
    }

    pub fn revoke(&self) {
        let mut g = self.state.lock().unwrap();
        g.stopped = true;
        g.token = None;
        self.changed.notify_all();
    }
    pub fn read(
        &self,
        transport: &dyn ReadTransport,
        generation: u64,
        stage: Stage,
        now: &dyn Fn() -> u64,
    ) -> std::result::Result<Value, Diagnostic> {
        if stage.auth() {
            return Err(Diagnostic::new(stage, "EIGHT_WRONG_OPERATION"));
        }
        for attempt in 0..2 {
            let (version, token) = {
                let mut g = self.state.lock().unwrap();
                while g.renewing && !g.stopped {
                    g = self.changed.wait(g).unwrap();
                }
                self.check(&g, generation, stage, now())?;
                (
                    g.version,
                    g.token
                        .as_ref()
                        .cloned()
                        .ok_or_else(|| Diagnostic::new(stage, "EIGHT_REVOKED"))?,
                )
            };
            let response = transport.resource(stage, &token);
            let mut g = self.state.lock().unwrap();
            if g.stopped || g.generation != generation {
                return Err(Diagnostic::new(stage, "EIGHT_REVOKED"));
            }
            let err = match response {
                Ok(v) => return Ok(v),
                Err(e) => e,
            };
            if let Some(until) = err.retry_at {
                g.cooldown = g.cooldown.max(until);
            }
            if err.reason != "EIGHT_TOKEN_EXPIRED" {
                return Err(err);
            }
            if self.manual_token_only || attempt == 1 {
                g.auth_error = Some(err.clone());
                return Err(err);
            }
            while g.renewing && !g.stopped {
                g = self.changed.wait(g).unwrap();
            }
            self.check(&g, generation, stage, now())?;
            if g.version != version {
                continue;
            }
            g.renewing = true;
            drop(g);
            let renewal = transport.password(Stage::PasswordReauthentication);
            let mut g = self.state.lock().unwrap();
            g.renewing = false;
            self.changed.notify_all();
            if g.stopped || g.generation != generation {
                return Err(Diagnostic::new(stage, "EIGHT_REVOKED"));
            }
            match renewal {
                Ok(t) if t.subject == g.subject => {
                    g.token = Some(Arc::new(t.token));
                    g.version += 1;
                }
                other => {
                    let e = other.err().unwrap_or_else(|| {
                        Diagnostic::new(Stage::PasswordReauthentication, "EIGHT_ACCOUNT_MISMATCH")
                    });
                    if let Some(until) = e.retry_at {
                        g.cooldown = g.cooldown.max(until);
                    }
                    // A result-unknown POST or a credential rejection never issues a second POST.
                    g.auth_error = Some(e.clone());
                    return Err(e);
                }
            }
        }
        Err(Diagnostic::new(stage, "EIGHT_TOKEN_EXPIRED"))
    }
    fn check(
        &self,
        g: &State,
        generation: u64,
        stage: Stage,
        now: u64,
    ) -> std::result::Result<(), Diagnostic> {
        if g.stopped || g.generation != generation {
            return Err(Diagnostic::new(stage, "EIGHT_REVOKED"));
        }
        if now < g.cooldown {
            let mut d = Diagnostic::new(stage, "EIGHT_COOLDOWN");
            d.retry_at = Some(g.cooldown);
            return Err(d);
        }
        if let Some(e) = &g.auth_error {
            return Err(e.clone());
        }
        Ok(())
    }
}
pub fn slot(
    space: &str,
    branch: &str,
    epoch: &str,
    principal: &str,
    connection: &str,
    subject: &str,
) -> Result<String> {
    for id in [space, branch, principal, connection] {
        ptds_app::grants::id(id)?;
    }
    ptds_app::grants::uint(epoch)?;
    if subject.len() != 64 || !subject.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::new("EIGHT_ACCOUNT_MISMATCH"));
    }
    canonical::digest(
        "input/1",
        &json!([ROUTE, space, branch, epoch, principal, connection, subject]),
    )
}

#[cfg(test)]
mod tests;
