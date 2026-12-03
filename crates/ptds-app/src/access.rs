use crate::{
    Error, Result, canonical,
    commands::{Context, Session},
    ports::{Clock, Ids, Review, ReviewKind},
};
use ptds_core::confirmation::{Binding, Confirmation};
use serde_json::Value;
/// Unforgeable outside this module; the payload and the exact sink are frozen at review.
pub struct Action {
    context: Context,
    operation: String,
    request: String,
    payload: Value,
    binding: Binding,
    confirmation: Confirmation,
    origin: ReviewKind,
}
impl Session {
    pub fn prepare_action(
        &self,
        operation: &str,
        payload: Value,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Action> {
        if ![
            "MANUAL_SAVE",
            crate::report::IMPORT,
            crate::report::AMEND,
            crate::medical_adoption::IMPORT, crate::medical_adoption::APPEND,
            "MANUAL_CORRECT",
            "GARMIN_ACCEPT",
            "GARMIN_PERSONAL_CONTROL",
            "EIGHT_SLEEP_CONTROL",
            "GARMIN_KEEP",
            "MANUAL_RETRACT",
            "CORRECT",
            "RETRACT",
            "EXPORT_JSON",
            "EXPORT_CSV",
            "BACKUP",
            "RESTORE",
            "GRANT_START",
            "GRANT_PAUSE",
            "GRANT_RESUME",
            "GRANT_REVOKE",
            "GRANT_DISCONNECT",
        ]
        .contains(&operation)
        {
            return Err(Error::new("NOT_SUPPORTED"));
        }
        self.prepare_bound_action(
            operation,
            payload,
            self.asset_policy()?.into(),
            review,
            ids,
            clock,
        )
    }
    /// Uses the same one-shot confirmation. The Store must independently compare
    /// the profile against its persisted authority before consuming the action.
    pub fn prepare_profile_action(
        &self,
        operation: &str,
        payload: Value,
        profile: &crate::provider_admission::AssetProfile,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Action> {
        if !["CREATE_SPACE", "RETIRE_ASSETS", "PROVIDER_CHECK", "HEALTH7_INSTALL", "HEALTH7_WITHDRAW",
             "FILE_SCHEMA_UPGRADE", "HEALTH7_BINDINGS", "HEALTH7_UPGRADE", "WHOOP_LOCAL_UPGRADE", "HEALTH7_ERASE"].contains(&operation) {
            return Err(Error::new("NOT_SUPPORTED"));
        }
        profile.validate()?;
        let payload = serde_json::json!({"profile":profile,"profile_digest":profile.digest()?,"scope":payload});
        self.prepare_bound_action(operation, payload, profile.policy()?, review, ids, clock)
    }
    fn prepare_bound_action(
        &self,
        operation: &str,
        payload: Value,
        policy: String,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Action> {
        if canonical::bytes(&payload)?.len() > 65536 {
            return Err(Error::new("LIMIT_EXCEEDED"));
        }
        let context = self.context()?.clone();
        let request = ids.next()?;
        let created = clock.millis();
        let digest = canonical::digest(
            "command/1",
            &serde_json::json!({"operation":operation,"payload":payload,"request":request,"space":context.space,"principal":context.principal,"branch":context.branch}),
        )?;
        let definitions =
            canonical::digest("definition/1", &canonical::value(&crate::definitions()?)?)?;
        let medical = crate::medical_adoption::is_action(operation);
        let resource = if medical {payload["resources"].as_str().ok_or(Error::new("RESOURCE_CHANGED"))?.to_owned()} else {definitions};
        let binding = Binding {
            space: context.space.clone(),
            principal: context.principal.clone(),
            session: context.session.clone(),
            generation: context.generation.clone(),
            preview: request.clone(),
            preview_revision: 1,
            preview_digest: digest,
            selected: vec![1],
            policy,
            policy_epoch: context
                .epoch
                .parse()
                .map_err(|_| Error::new("POLICY_EPOCH"))?,
            dictionary: resource.clone(),
            rules: resource,
            numeric: ptds_core::numeric::PROFILE.into(),
            time_profile: "TIME-FIXED-OFFSET/1".into(),
            selection_profile: if medical {crate::medical_adoption::PROFILE} else {"EXPLICIT_REF/1"}.into(),
            operation: operation.into(),
            request: request.clone(),
            source: request.clone(),
            expected_revision: payload
                .get("expected_revision")
                .and_then(Value::as_str)
                .map(str::parse)
                .transpose()
                .map_err(|_| Error::new("VERSION_CONFLICT"))?,
            compute: false,
        };
        let summary = String::from_utf8(canonical::bytes(&payload)?)
            .map_err(|_| Error::new("INVALID_JSON"))?;
        let origin = review.confirm(operation, &request, &summary)?;
        let confirmation = Confirmation::issue(binding.clone(), created, clock.millis())?;
        Ok(Action {
            context,
            operation: operation.into(),
            request,
            payload,
            binding,
            confirmation,
            origin,
        })
    }
}
impl Action {
    pub fn operation(&self) -> &str {
        &self.operation
    }
    pub fn request(&self) -> &str {
        &self.request
    }
    pub fn payload(&self) -> &Value {
        &self.payload
    }
    pub fn digest(&self) -> &str {
        &self.binding.preview_digest
    }
    pub fn verify_profile(&self, profile: &crate::provider_admission::AssetProfile) -> Result<()> {
        if self.binding.policy != profile.policy()?
            || self.payload["profile"] != canonical::value(profile)?
            || self.payload["profile_digest"] != profile.digest()?
        {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        Ok(())
    }
    pub fn history(&self) -> Value {
        serde_json::json!({"context":self.context,"operation":self.operation,"request":self.request,"payload_digest":self.digest(),"payload":self.payload,"policy":self.binding.policy,"numeric":self.binding.numeric,"time_profile":self.binding.time_profile,"dictionary":self.binding.dictionary,"rules":self.binding.rules,"selection_profile":self.binding.selection_profile,"expected_revision":self.binding.expected_revision.map(|n|n.to_string()),"origin":self.origin.label()})
    }
    pub fn require_health_review(&self, production:bool)->Result<()> {
        if production && self.origin != ReviewKind::InteractiveUnverified {
            return Err(Error::new("HEALTH7_INTERACTIVE_REVIEW_REQUIRED"));
        }
        Ok(())
    }
    pub fn consume(&mut self, session: &Session, clock: &dyn Clock) -> Result<()> {
        if session.context()? != &self.context {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        self.confirmation.consume(&self.binding, clock.millis())?;
        Ok(())
    }
}
pub fn unsupported_rights_operation() -> Result<()> {
    Err(Error::new("NOT_SUPPORTED"))
}
