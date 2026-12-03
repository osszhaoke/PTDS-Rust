//! Pure, domain-independent continuous-ingest rules.
//!
//! A `Progress` is a proposed state, never an authorization capability. The single
//! application/store owner must bind the live session, confirm a new grant, persist
//! a transition and its audit atomically, and only then install the returned state.
//! Revocation failures must leave its separate in-memory admission gate blocked.

pub const MAX_DURATION_MS: u64 = 600_000;
pub const MAX_EVENTS: u64 = 10_000;
pub const MAX_RAW_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_BATCH_EVENTS: u64 = 32;
pub const MAX_EVENT_BYTES: u64 = 512;
pub const MAX_BATCH_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantError {
    InvalidLimits,
    InvalidTransition,
    BindingMismatch,
    ClockRegression,
    Expired,
    QuotaExceeded,
    Overflow,
}
impl GrantError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidLimits => "GRANT_INVALID_LIMITS",
            Self::InvalidTransition => "GRANT_INVALID_TRANSITION",
            Self::BindingMismatch => "GRANT_BINDING_MISMATCH",
            Self::ClockRegression => "GRANT_CLOCK_REGRESSION",
            Self::Expired => "GRANT_EXPIRED",
            Self::QuotaExceeded => "GRANT_QUOTA_EXCEEDED",
            Self::Overflow => "GRANT_OVERFLOW",
        }
    }
}
type Result<T> = std::result::Result<T, GrantError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub duration_ms: u64,
    pub events: u64,
    pub raw_bytes: u64,
}
impl Limits {
    pub fn validate(self) -> Result<Self> {
        if self.duration_ms == 0
            || self.duration_ms > MAX_DURATION_MS
            || self.events == 0
            || self.events > MAX_EVENTS
            || self.raw_bytes == 0
            || self.raw_bytes > MAX_RAW_BYTES
        {
            return Err(GrantError::InvalidLimits);
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Active,
    Paused,
    Revoked,
    Expired,
    Interrupted,
}
impl State {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Paused => "PAUSED",
            Self::Revoked => "REVOKED",
            Self::Expired => "EXPIRED",
            Self::Interrupted => "INTERRUPTED",
        }
    }
    pub const fn terminal(self) -> bool {
        matches!(self, Self::Revoked | Self::Expired | Self::Interrupted)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Pause,
    Resume,
    Revoke,
    Disconnect,
    Interrupt,
}

/// Immutable proposed progress. Cloning/reading this does not issue a live grant.
/// Deliberately no deserializer or historical-active-to-capability conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    limits: Limits,
    state: State,
    revision: u64,
    started_ms: u64,
    deadline_ms: u64,
    last_ms: u64,
    generation: String,
    connection_generation: u64,
    events: u64,
    raw_bytes: u64,
}
impl Progress {
    pub fn start(limits: Limits, generation: &str, now_ms: u64) -> Result<Self> {
        let limits = limits.validate()?;
        if generation.is_empty() || generation.len() > 128 {
            return Err(GrantError::BindingMismatch);
        }
        let deadline_ms = now_ms
            .checked_add(limits.duration_ms)
            .ok_or(GrantError::Overflow)?;
        Ok(Self {
            limits,
            state: State::Active,
            revision: 1,
            started_ms: now_ms,
            deadline_ms,
            last_ms: now_ms,
            generation: generation.into(),
            connection_generation: 1,
            events: 0,
            raw_bytes: 0,
        })
    }
    pub const fn state(&self) -> State {
        self.state
    }
    pub const fn revision(&self) -> u64 {
        self.revision
    }
    pub const fn connection_generation(&self) -> u64 {
        self.connection_generation
    }
    pub const fn used(&self) -> (u64, u64) {
        (self.events, self.raw_bytes)
    }
    pub const fn started_ms(&self) -> u64 {
        self.started_ms
    }
    pub const fn deadline_ms(&self) -> u64 {
        self.deadline_ms
    }
    fn checked(&self, generation: &str, now_ms: u64) -> Result<Self> {
        if generation != self.generation {
            return Err(GrantError::BindingMismatch);
        }
        if now_ms < self.last_ms {
            return Err(GrantError::ClockRegression);
        }
        let mut next = self.clone();
        next.last_ms = now_ms;
        if !next.state.terminal()
            && (now_ms >= next.deadline_ms
                || next.events >= next.limits.events
                || next.raw_bytes >= next.limits.raw_bytes)
        {
            next.state = State::Expired;
            next.revision = next.revision.checked_add(1).ok_or(GrantError::Overflow)?;
        }
        Ok(next)
    }
    /// Owner persists an expiry transition even when there is no next batch.
    pub fn refresh(&self, generation: &str, now_ms: u64) -> Result<Self> {
        self.checked(generation, now_ms)
    }
    pub fn control(&self, control: Control, generation: &str, now_ms: u64) -> Result<Self> {
        let mut next = self.checked(generation, now_ms)?;
        if next.state.terminal() {
            return Err(GrantError::InvalidTransition);
        }
        next.state = match (next.state, control) {
            (State::Active, Control::Pause) => State::Paused,
            (State::Paused, Control::Resume) => State::Active,
            (_, Control::Revoke) => State::Revoked,
            (_, Control::Interrupt) => State::Interrupted,
            (_, Control::Disconnect) => {
                next.connection_generation = next
                    .connection_generation
                    .checked_add(1)
                    .ok_or(GrantError::Overflow)?;
                State::Paused
            }
            _ => return Err(GrantError::InvalidTransition),
        };
        next.revision = next.revision.checked_add(1).ok_or(GrantError::Overflow)?;
        Ok(next)
    }
    /// Computes the next counters; no side effect on a failed/rolled-back transaction.
    /// `expected_revision` and connection generation reject work parsed before controls.
    pub fn commit_batch(
        &self,
        generation: &str,
        now_ms: u64,
        expected_revision: u64,
        connection_generation: u64,
        events: u64,
        raw_bytes: u64,
    ) -> Result<Self> {
        let mut next = self.checked(generation, now_ms)?;
        if next.state == State::Expired {
            return Err(GrantError::Expired);
        }
        if next.state != State::Active {
            return Err(GrantError::InvalidTransition);
        }
        if expected_revision != next.revision || connection_generation != next.connection_generation
        {
            return Err(GrantError::BindingMismatch);
        }
        if events == 0
            || events > MAX_BATCH_EVENTS
            || raw_bytes < events
            || raw_bytes > events * MAX_EVENT_BYTES
        {
            return Err(GrantError::InvalidLimits);
        }
        next.events = next
            .events
            .checked_add(events)
            .ok_or(GrantError::Overflow)?;
        next.raw_bytes = next
            .raw_bytes
            .checked_add(raw_bytes)
            .ok_or(GrantError::Overflow)?;
        if next.events > next.limits.events || next.raw_bytes > next.limits.raw_bytes {
            return Err(GrantError::QuotaExceeded);
        }
        // A batch that exactly consumes the remaining quota is committed, then terminal.
        if next.events == next.limits.events || next.raw_bytes == next.limits.raw_bytes {
            next.state = State::Expired;
            next.revision = next.revision.checked_add(1).ok_or(GrantError::Overflow)?;
        }
        Ok(next)
    }
}
