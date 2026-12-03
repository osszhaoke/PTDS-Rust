use crate::Error;
pub const PREVIEW_TTL_MS: u64 = 900_000;
pub const CONFIRM_TTL_MS: u64 = 60_000;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub space: String,
    pub principal: String,
    pub session: String,
    pub generation: String,
    pub preview: String,
    pub preview_revision: u64,
    pub preview_digest: String,
    pub selected: Vec<u64>,
    pub policy: String,
    pub policy_epoch: u64,
    pub dictionary: String,
    pub rules: String,
    pub numeric: String,
    pub time_profile: String,
    pub selection_profile: String,
    pub operation: String,
    pub request: String,
    pub source: String,
    pub expected_revision: Option<u64>,
    pub compute: bool,
}
impl Binding {
    pub fn validate_shape(&self) -> Result<(), Error> {
        if self.selected.is_empty()
            || self.selected.windows(2).any(|w| w[0] >= w[1])
            || self.selected[0] == 0
            || self.preview_revision == 0
        {
            return Err(Error::BindingMismatch);
        }
        for v in [
            &self.space,
            &self.principal,
            &self.session,
            &self.generation,
            &self.preview,
            &self.preview_digest,
            &self.policy,
            &self.dictionary,
            &self.rules,
            &self.numeric,
            &self.time_profile,
            &self.selection_profile,
            &self.operation,
            &self.request,
            &self.source,
        ] {
            if v.is_empty() {
                return Err(Error::BindingMismatch);
            }
        }
        Ok(())
    }
}
/// Created by the trusted application session, never accepted as a wire boolean.
#[derive(Debug)]
pub struct Confirmation {
    binding: Binding,
    preview_at: u64,
    issued_at: u64,
    consumed: bool,
}
impl Confirmation {
    pub fn issue(binding: Binding, preview_at: u64, now: u64) -> Result<Self, Error> {
        binding.validate_shape()?;
        if now
            .checked_sub(preview_at)
            .ok_or(Error::ConfirmationExpired)?
            >= PREVIEW_TTL_MS
        {
            return Err(Error::ConfirmationExpired);
        }
        Ok(Self {
            binding,
            preview_at,
            issued_at: now,
            consumed: false,
        })
    }
    pub fn check(&self, current: &Binding, now: u64) -> Result<(), Error> {
        if self.consumed {
            return Err(Error::ConfirmationExpired);
        }
        if &self.binding != current {
            return Err(Error::BindingMismatch);
        }
        if now
            .checked_sub(self.preview_at)
            .ok_or(Error::ConfirmationExpired)?
            >= PREVIEW_TTL_MS
            || now
                .checked_sub(self.issued_at)
                .ok_or(Error::ConfirmationExpired)?
                >= CONFIRM_TTL_MS
        {
            return Err(Error::ConfirmationExpired);
        }
        Ok(())
    }
    pub fn consume(&mut self, current: &Binding, now: u64) -> Result<(), Error> {
        self.check(current, now)?;
        self.consumed = true;
        Ok(())
    }
}
