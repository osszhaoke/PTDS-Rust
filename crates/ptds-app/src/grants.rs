//! Explicit review of a bounded continuous-ingest scope. No database authority.
use crate::{
    Error, Result,
    access::Action,
    canonical,
    commands::{Context, Session},
    ports::{Clock, Ids, Review},
};
use ptds_core::grant::Limits;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantScope {
    pub context: Context,
    pub stream_id: String,
    pub adapter: String,
    pub format: String,
    pub metric_ids: Vec<String>,
    pub purpose: String,
    pub nature: String,
    pub operation: String,
    pub preserve_original: bool,
    pub duration_ms: String,
    pub max_events: String,
    pub max_raw_bytes: String,
}
pub fn uint(s: &str) -> Result<u64> {
    let v = s.parse::<u64>().map_err(|_| Error::new("INVALID_UINT"))?;
    if v.to_string() != s {
        return Err(Error::new("INVALID_UINT"));
    }
    Ok(v)
}
pub fn id(s: &str) -> Result<()> {
    if s.len() != 32
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(Error::new("INVALID_ID"));
    }
    Ok(())
}
pub fn grant_error(e: ptds_core::grant::GrantError) -> Error {
    Error::new(e.code())
}
impl GrantScope {
    pub fn limits(&self) -> Result<Limits> {
        Limits {
            duration_ms: uint(&self.duration_ms)?,
            events: uint(&self.max_events)?,
            raw_bytes: uint(&self.max_raw_bytes)?,
        }
        .validate()
        .map_err(grant_error)
    }
    pub fn validate(&self, session: &Session) -> Result<()> {
        if &self.context != session.context()? {
            return Err(Error::new("GRANT_BINDING_MISMATCH"));
        }
        self.validate_shape()
    }
    /// Historical scope validation does not reactivate a capability.
    pub fn validate_shape(&self) -> Result<()> {
        for s in [
            &self.context.space,
            &self.context.principal,
            &self.context.branch,
            &self.context.session,
            &self.context.generation,
            &self.stream_id,
        ] {
            id(s)?;
        }
        if uint(&self.context.epoch)? == 0
            || self.purpose != "LOCAL_SYNTHETIC_INGEST"
            || self.nature != "SYNTHETIC"
            || self.operation != "INGEST_BATCH"
            || !self.preserve_original
            || self.metric_ids.is_empty()
            || self.metric_ids.len() > 16
            || self.metric_ids.windows(2).any(|w| w[0] >= w[1])
        {
            return Err(Error::new("GRANT_SCOPE_INVALID"));
        }
        for token in [&self.adapter, &self.format] {
            if token.is_empty()
                || token.len() > 64
                || !token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-./".contains(&b))
            {
                return Err(Error::new("GRANT_SCOPE_INVALID"));
            }
        }
        let definitions = crate::definitions()?;
        if self
            .metric_ids
            .iter()
            .any(|m| !definitions.iter().any(|d| &d.metric_id == m))
            && !crate::device_delivery::check_scope(&self.adapter,&self.format,&self.metric_ids)
        {
            return Err(Error::new("UNKNOWN_METRIC"));
        }
        self.limits()?;
        Ok(())
    }
}

/// A one-use, fresh review; this is not yet an active grant or a durable receipt.
pub struct PreparedGrant {
    scope: GrantScope,
    action: Action,
}
impl Session {
    pub fn prepare_grant(
        &self,
        scope: GrantScope,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<PreparedGrant> {
        scope.validate(self)?;
        let action =
            self.prepare_action("GRANT_START", canonical::value(&scope)?, review, ids, clock)?;
        Ok(PreparedGrant { scope, action })
    }
}
impl PreparedGrant {
    pub fn scope(&self) -> &GrantScope {
        &self.scope
    }
    pub fn request(&self) -> &str {
        self.action.request()
    }
    pub fn digest(&self) -> &str {
        self.action.digest()
    }
    pub fn history(&self) -> serde_json::Value {
        self.action.history()
    }
    /// Owner calls within its bounded start transaction, then installs live state
    /// only when confirmation, grant history, receipt and audit all commit.
    pub fn consume(&mut self, session: &Session, clock: &dyn Clock) -> Result<()> {
        self.scope.validate(session)?;
        self.action.consume(session, clock)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::ReviewKind;
    use std::cell::Cell;
    struct Seq(Cell<u64>);
    impl Ids for Seq {
        fn next(&self) -> Result<String> {
            let n = self.0.get() + 1;
            self.0.set(n);
            Ok(format!("{n:032x}"))
        }
    }
    struct C(Cell<u64>);
    impl Clock for C {
        fn millis(&self) -> u64 {
            self.0.get()
        }
        fn utc(&self) -> String {
            "2026-11-11T00:00:00Z".into()
        }
    }
    struct R(bool);
    impl Review for R {
        fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
            if self.0 {
                Ok(ReviewKind::Engineering)
            } else {
                Err(Error::new("CANCELLED"))
            }
        }
    }
    fn scope(s: &Session) -> GrantScope {
        GrantScope {
            context: s.context().unwrap().clone(),
            stream_id: format!("{:032x}", 90),
            adapter: "SYNTHETIC_TEST".into(),
            format: "INTERNAL_TEST/1".into(),
            metric_ids: vec!["EXAMPLE.DURATION".into()],
            purpose: "LOCAL_SYNTHETIC_INGEST".into(),
            nature: "SYNTHETIC".into(),
            operation: "INGEST_BATCH".into(),
            preserve_original: true,
            duration_ms: "1000".into(),
            max_events: "32".into(),
            max_raw_bytes: "1000".into(),
        }
    }
    #[test]
    fn grant_review_is_fresh_single_use_and_session_bound() {
        let ids = Seq(Cell::new(10));
        let c = C(Cell::new(1));
        let s = Session::new(format!("{:032x}", 1), format!("{:032x}", 2), 1, &ids).unwrap();
        assert!(s.prepare_grant(scope(&s), &mut R(false), &ids, &c).is_err());
        let mut p = s.prepare_grant(scope(&s), &mut R(true), &ids, &c).unwrap();
        let different =
            Session::new(format!("{:032x}", 1), format!("{:032x}", 2), 1, &ids).unwrap();
        assert_eq!(
            p.consume(&different, &c).unwrap_err().code,
            "GRANT_BINDING_MISMATCH"
        );
        p.consume(&s, &c).unwrap();
        assert_eq!(p.consume(&s, &c).unwrap_err().code, "CONFIRMATION_EXPIRED");
        let mut old = s.prepare_grant(scope(&s), &mut R(true), &ids, &c).unwrap();
        c.0.set(60_001);
        assert_eq!(
            old.consume(&s, &c).unwrap_err().code,
            "CONFIRMATION_EXPIRED"
        );
    }
    #[test]
    fn grant_scope_is_exact_bounded_and_not_a_wire_boolean() {
        let ids = Seq(Cell::new(10));
        let s = Session::new(format!("{:032x}", 1), format!("{:032x}", 2), 1, &ids).unwrap();
        let good = scope(&s);
        for f in 0..8 {
            let mut bad = good.clone();
            match f {
                0 => bad.preserve_original = false,
                1 => bad.nature = "REAL".into(),
                2 => bad.operation = "EXPORT_JSON".into(),
                3 => bad.duration_ms = "600001".into(),
                4 => bad.max_events = "10001".into(),
                5 => bad.metric_ids.push("EXAMPLE.DURATION".into()),
                6 => bad.max_raw_bytes = "01".into(),
                _ => bad.context.branch = format!("{:032x}", 400),
            };
            assert!(bad.validate(&s).is_err(), "{f}");
        }
        let mut json = canonical::value(&good).unwrap();
        json["confirmed"] = true.into();
        assert!(serde_json::from_value::<GrantScope>(json).is_err());
        let restored: GrantScope =
            serde_json::from_value(canonical::value(&good).unwrap()).unwrap();
        assert_eq!(restored, good); // Only data; no PreparedGrant deserializer exists.
    }
}
