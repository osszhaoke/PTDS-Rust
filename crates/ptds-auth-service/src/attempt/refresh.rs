//! Reserve a single refresh generation before releasing the journal owner.
use super::*;

impl Service {
    pub(super) fn prepare_refresh(&mut self, e: &ProofEnvelope, vendor_available: bool) -> Result<Prepared> {
        let id = &e.request.attempt;
        let a = &self.state.attempts[id];
        if a.state != "CHALLENGE" {
            return self.status(id).map(Prepared::Immediate);
        }
        let old = self
            .state
            .connections
            .get(&a.binding.connection)
            .ok_or_else(|| Error::new("REAUTH_REQUIRED"))?;
        let b = &a.binding;
        if old.revoked
            || old.pending.is_some()
            || old
                .active_generation
                .checked_add(1)
                .map(|v| v.to_string())
                .as_deref()
                != Some(&b.generation)
            || [
                &old.binding.installation_key,
                &old.binding.provider,
                &old.binding.app_id,
                &old.binding.app_version,
                &old.binding.space,
                &old.binding.principal,
                &old.binding.branch,
            ] != [
                &b.installation_key,
                &b.provider,
                &b.app_id,
                &b.app_version,
                &b.space,
                &b.principal,
                &b.branch,
            ]
        {
            return Err(Error::new("REFRESH_OWNER"));
        }
        if e.request.body.as_object().map(|v| v.len()) != Some(1) {
            return Err(Error::new("AUTH_MESSAGE"));
        }
        let refresh = Zeroizing::new(
            e.request.body["refresh_token"]
                .as_str()
                .filter(|s| self.config.credential(s))
                .ok_or_else(|| Error::new("TOKEN_NOT_ADMITTED"))?
                .to_owned(),
        );
        if canonical::sha256(refresh.as_bytes()) != old.refresh_digest {
            return Err(Error::new("REFRESH_OWNER"));
        }
        let provider = b.provider.clone();
        let connection = b.connection.clone();
        if !vendor_available {
            return Err(Error::new("SERVICE_BUSY"));
        }
        let work = self.token_work(id, &provider, &[
            ("grant_type", "refresh_token"), ("refresh_token", &refresh),
        ])?;
        let a = self.state.attempts.get_mut(id).unwrap();
        a.state = "REFRESH_IN_FLIGHT".into();
        a.operation = "REFRESH".into();
        self.state.connections.get_mut(&connection).unwrap().pending = Some(id.clone());
        self.persist()?;
        Ok(Prepared::Vendor(work))
    }
}
