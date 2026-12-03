//! Host-neutral foreground owner. No terminal parsing, persistence mirror or background work.
use crate::oura::{Binding, Ingest};
use ptds_app::{
    Result,
    commands::Session,
    ports::{Clock, Ids, Review},
    provider_api::{Transport, Window},
};
use ptds_sqlite::{HostStorageScope, Store, encryption::DataKey};
use serde_json::Value;
use std::path::Path;
pub struct Flow {
    pub store: Store,
    pub session: Session,
    ingest: Ingest,
}
impl Flow {
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        scope: HostStorageScope,
        target: &Path,
        key: &DataKey,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Self> {
        let session = Session::new_in_branch(ids.next()?, ids.next()?, ids.next()?, 1, ids)?;
        let mut a=session.prepare_profile_action("CREATE_SPACE",serde_json::json!({"target":target.to_str().ok_or_else(||ptds_app::Error::new("PATH_NOT_ADMITTED"))?}),&ptds_app::provider_admission::AssetProfile::synthetic(),review,ids,clock)?;
        let mut store = Store::create_admitted(scope, target, ids, key, &session, &mut a, clock)?;
        let session = store.session(ids)?;
        Ok(Self {
            store,
            session,
            ingest: Ingest::default(),
        })
    }
    /// Same CREATE_SPACE confirmation and Store authority; platform key ownership
    /// starts only after review. No TTY dependency and no error-code cleanup list.
    pub fn create_with_vault(
        scope: HostStorageScope,
        target: &Path,
        vault: &mut dyn crate::oura_credentials::Vault,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Self> {
        Self::create_fixture_with_vault(
            scope,
            target,
            vault,
            &ptds_app::provider_admission::AssetProfile::synthetic(),
            review,
            ids,
            clock,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub fn create_fixture_with_vault(
        scope: HostStorageScope,
        target: &Path,
        vault: &mut dyn crate::oura_credentials::Vault,
        profile: &ptds_app::provider_admission::AssetProfile,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Self> {
        if scope.is_production() || profile.is_production() {
            return Err(ptds_app::Error::new("TEST_SCOPE_REQUIRED"));
        }
        Self::create_runtime_with_vault(scope, target, vault, profile, review, ids, clock)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn create_runtime_with_vault(
        scope: HostStorageScope,
        target: &Path,
        vault: &mut dyn crate::oura_credentials::Vault,
        profile: &ptds_app::provider_admission::AssetProfile,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Self> {
        Self::create_runtime_channel(scope,target,vault,profile,review,ids,clock,false)
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_runtime_channel(
        scope:HostStorageScope,target:&Path,vault:&mut dyn crate::oura_credentials::Vault,
        profile:&ptds_app::provider_admission::AssetProfile,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock,local_ui:bool
    )->Result<Self>{
        scope.validate_profile_creation(profile, clock)?;
        if scope.is_production() != profile.is_production() {
            return Err(ptds_app::Error::new("RUNTIME_ENVIRONMENT_MISMATCH"));
        }
        profile.validate()?;
        let session = Session::new_in_branch(ids.next()?, ids.next()?, ids.next()?, 1, ids)?;
        let mut action=session.prepare_profile_action("CREATE_SPACE",serde_json::json!({"target":target.to_str().ok_or_else(||ptds_app::Error::new("PATH_NOT_ADMITTED"))?}),profile,review,ids,clock)?;
        let mut attempt = crate::oura_credentials::DataKeyAttempt::new(vault, &scope, target)?;
        let result = (|| {
            let key = attempt.supply()?;
            let mut store =
                Store::create_admitted(scope, target, ids, &key, &session, &mut action, clock)?;
            let session = if local_ui {store.local_host_ui_session(ids)?} else {store.session(ids)?};
            Ok(Self {
                store,
                session,
                ingest: Ingest::default(),
            })
        })();
        attempt.finish(result)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn create_owner(
        scope: HostStorageScope,
        target: &Path,
        vault: &mut dyn crate::oura_credentials::Vault,
        owner: &ptds_app::provider_admission::OwnerOperation,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Self> {
        owner.current(clock)?;
        let session = Session::new_in_branch(ids.next()?, ids.next()?, ids.next()?, 1, ids)?;
        let mut action=session.prepare_profile_action("CREATE_SPACE",serde_json::json!({"target":target.to_str().ok_or_else(||ptds_app::Error::new("PATH_NOT_ADMITTED"))?}),owner.profile(),review,ids,clock)?;
        let mut attempt = crate::oura_credentials::DataKeyAttempt::new(vault, &scope, target)?;
        let result = (|| {
            let key = attempt.supply()?;
            let mut store = Store::create_with_owner(
                scope,
                target,
                ids,
                &key,
                &session,
                &mut action,
                Some(owner),
                clock,
            )?;
            let session = store.session(ids)?;
            store.activate_owner(&session, owner, clock)?;
            Ok(Self {
                store,
                session,
                ingest: Ingest::default(),
            })
        })();
        attempt.finish(result)
    }
    pub fn cancel_check(&mut self, clock: &dyn Clock) -> Result<()> {
        self.ingest.clear_check();
        self.store.invalidate_checks(&self.session, &clock.utc())
    }
    pub fn open(
        scope: HostStorageScope,
        target: &Path,
        key: &DataKey,
        ids: &dyn Ids,
    ) -> Result<Self> {
        let store = Store::open_encrypted(scope, target, key)?;
        Self::from_open_store(store,ids,false)
    }
    pub(crate) fn from_open_store(mut store: Store, ids: &dyn Ids,local_ui:bool) -> Result<Self> {
        let session = if local_ui {store.local_host_ui_session(ids)?} else {store.session(ids)?};
        Ok(Self {
            store,
            session,
            ingest: Ingest::default(),
        })
    }
    /// CHECK has its own explicit confirmation; it never creates a save permission.
    #[allow(clippy::too_many_arguments)]
    pub fn check(
        &mut self,
        connection: &str,
        generation: &str,
        window: Window,
        transport: &mut dyn Transport,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let (mut action, plan) = self.prepare_check(connection, generation, window, review, ids, clock)?;
        let result = ptds_app::provider_api::FetchService::default().fetch(plan, transport, cancel)?;
        if cancel() { return Err(ptds_app::Error::new("CANCELLED")); }
        self.complete_check(&mut action, &result, clock)
    }
    pub(crate) fn prepare_check(&mut self, connection: &str, generation: &str, window: Window,
        review: &mut dyn Review, ids: &dyn Ids, clock: &dyn Clock,
    ) -> Result<(ptds_app::access::Action, ptds_app::provider_api::FetchPlan)> {
        use ptds_app::{provider_admission::AssetProfile, provider_api::FetchPlan};
        self.cancel_check(clock)?;
        let profile: AssetProfile = serde_json::from_value(
            self.store.asset_profile(&self.session, &clock.utc())?["profile"].clone(),
        )
        .map_err(|_| ptds_app::Error::new("ASSET_PROFILE_NOT_ADMITTED"))?;
        let mut plan = FetchPlan {
            context: self.session.context()?.clone(),
            connection_id: connection.into(),
            connection_generation: generation.into(),
            request_id: "0".repeat(32),
            permission_id: "0".repeat(32),
            permission_revision: "1".into(),
            window,
            nature: profile.nature.clone(),
            admission_digest: Some(profile.digest()?),
        };
        plan.validate()?;
        self.store.require_owner(
            &self.session,
            ptds_app::provider_admission::Operation::ConformityCheck,
            Some(&plan.window),
            clock,
        )?;
        let action = self.store.prepare_provider_check(&self.session, &plan, &profile, review, ids, clock)?;
        plan.request_id = action.request().into();
        Ok((action, plan))
    }
    pub(crate) fn complete_check(&mut self, action: &mut ptds_app::access::Action,
        result: &ptds_app::provider_api::CompleteWindow, clock: &dyn Clock,
    ) -> Result<Value> {
        let check = result.conformity()?;
        let status = self.store.provider_check(&self.session, action, &check, clock)?;
        self.ingest.checked(action.request().into());
        let _ = ptds_app::canonical::value(&status)?;
        Ok(status)
    }
    pub(crate) fn prepare_foreground_save(&mut self, ids: &dyn Ids, clock: &dyn Clock) -> Result<ptds_app::provider_api::FetchPlan> {
        let plan=self.ingest.next_sync_plan(&mut self.store, &self.session, ids, clock)?;
        self.store.reserve_whoop_fetch(&self.session,&plan,clock)?;
        Ok(plan)
    }
    /// Shared foreground route: confirmation and Store intent precede construction
    /// of a transport or access to a platform credential. No TTY or UI state trust.
    #[allow(clippy::too_many_arguments)]
    pub fn health7_run<T:Transport>(
        &mut self,admission:&ptds_app::connect_contract::RuntimeAdmission,binding:&Binding,
        window:Window,save:bool,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock,cancel:&dyn Fn()->bool,
        transport:impl FnOnce(&mut Store,&Session,&ptds_sqlite::Health7Access)->Result<T>,
    )->Result<Value>{
        use ptds_app::{Error,canonical,provider_admission::Operation,provider_api::{FetchPlan,FetchService,PermissionScope,MAX_RECORDS,MAX_TOTAL_BYTES}};
        if !save {self.cancel_check(clock)?;}
        window.validate()?;
        if cancel(){self.cancel_check(clock)?;return Err(Error::new("CANCELLED"));}
        let profile=admission.profile();
        let health=self.store.health7_binding(&self.session,&binding.connection_id,&binding.generation,if save{Operation::Save}else{Operation::ConformityCheck},clock)?;
        let mut plan=FetchPlan{context:self.session.context()?.clone(),connection_id:binding.connection_id.clone(),connection_generation:binding.generation.clone(),request_id:"0".repeat(32),permission_id:"0".repeat(32),permission_revision:"1".into(),window,nature:profile.nature.clone(),admission_digest:Some(profile.digest()?)};
        let prepared=if save {
            let scope=PermissionScope{context:plan.context.clone(),connection_id:plan.connection_id.clone(),connection_generation:plan.connection_generation.clone(),window:plan.window.clone(),duration_ms:"600000".into(),max_records:MAX_RECORDS.to_string(),max_raw_bytes:MAX_TOTAL_BYTES.to_string(),nature:profile.nature.clone(),admission_digest:plan.admission_digest.clone(),preserve_projected_response:true,purpose:if profile.is_production(){"LOCAL_PERSONAL_PROVIDER_INGEST"}else{"LOCAL_SYNTHETIC_PROVIDER_INGEST"}.into()};
            self.session.prepare_action("GRANT_START",canonical::value(&scope)?,review,ids,clock)
        }else{
            self.session.prepare_profile_action("PROVIDER_CHECK",serde_json::json!({"plan":plan.check_scope(),"health7":health}),&profile,review,ids,clock)
        };
        let mut action=match prepared {Ok(a)=>a,Err(e)=>{self.cancel_check(clock)?;return Err(e);}};
        if cancel(){self.cancel_check(clock)?;return Err(Error::new("CANCELLED"));}
        let access=if save {
            plan.request_id=ids.next()?;plan.permission_id=action.request().into();
            self.store.health7_begin_save(&self.session,&plan,&mut action,clock)?
        }else{
            plan.request_id=action.request().into();
            self.store.health7_begin_check(&self.session,&plan,&mut action,clock)?
        };
        let fetched=(||{
            access.current(clock)?;
            if save {
                use ptds_app::provider_api::Collection::{DailyActivity,Sleep};
                self.store.day_provider_attempt(&self.session,&plan,"OURA",&[DailyActivity,Sleep],None,clock)?;
            }
            let mut pages=transport(&mut self.store,&self.session,&access)?;
            self.store.require_health7_access(&self.session,&access,clock)?;
            FetchService::default().fetch_health7(plan.clone(),&mut pages,&||cancel()||access.current(clock).is_err())
        })();
        if !save {return self.store.health7_finish_check(&self.session,&access,fetched,clock);}
        match fetched {
            Ok(window)=>self.store.provider_commit(&self.session,&window,ids,clock,cancel),
            Err(e)=>{
                // Only a known pre-publication failure is finished here. Publication
                // errors retain their original SYNC request for audited lookup.
                self.store.health7_end_fetch(&self.session,&access,&e,clock)?;
                use ptds_app::provider_api::Collection::{DailyActivity,Sleep};
                self.store.day_provider_attempt(&self.session,&plan,"OURA",&[DailyActivity,Sleep],Some(&e),clock)?;
                self.cancel_check(clock)?;Err(e)
            }
        }
    }
    /// Domain-profile constructor for isolated tests; production capability is separate.
    #[allow(clippy::too_many_arguments)]
    pub fn create_profile(
        scope: HostStorageScope,
        target: &Path,
        key: &DataKey,
        profile: &ptds_app::provider_admission::AssetProfile,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Self> {
        let session = Session::new_in_branch(ids.next()?, ids.next()?, ids.next()?, 1, ids)?;
        let mut a=session.prepare_profile_action("CREATE_SPACE",serde_json::json!({"target":target.to_str().ok_or_else(||ptds_app::Error::new("PATH_NOT_ADMITTED"))?}),profile,review,ids,clock)?;
        let mut store = Store::create_admitted(scope, target, ids, key, &session, &mut a, clock)?;
        let session = store.session(ids)?;
        Ok(Self {
            store,
            session,
            ingest: Ingest::default(),
        })
    }
    pub fn allow(
        &mut self,
        connection: &str,
        generation: &str,
        window: Window,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Value> {
        let binding = Binding {
            context: self.session.context()?.clone(),
            connection_id: connection.into(),
            generation: generation.into(),
        };
        self.ingest.start_connection(
            &mut self.store,
            &self.session,
            &binding,
            window,
            review,
            ids,
            clock,
        )
    }
    pub fn sync(
        &mut self,
        transport: &mut dyn Transport,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        self.ingest.sync(
            &mut self.store,
            &self.session,
            transport,
            ids,
            clock,
            cancel,
        )
    }
    pub fn status(&self) -> Value {
        self.ingest.status()
    }
    pub fn query(&mut self, clock: &dyn Clock) -> Result<Value> {
        self.ingest.query(&mut self.store, &self.session, clock)
    }
    pub fn control(
        &mut self,
        operation: &str,
        review: &mut dyn Review,
        ids: &dyn Ids,
        clock: &dyn Clock,
    ) -> Result<Value> {
        self.ingest.change(
            &mut self.store,
            &self.session,
            operation,
            review,
            ids,
            clock,
        )
    }
    pub fn standing_control(&mut self, binding: Option<(&str,&str)>, review:&mut dyn Review, ids:&dyn Ids, clock:&dyn Clock)->Result<Value>{
        let scope=self.store.standing_scope(&self.session,binding,clock)?;
        let mut action=self.session.prepare_action(if scope.enabled {"GRANT_START"} else {"GRANT_REVOKE"},
            ptds_app::canonical::value(&scope)?,review,ids,clock)?;
        self.store.standing_apply(&self.session,&mut action,clock)
    }
    pub fn close(self) -> Result<()> {
        self.store.close()
    }
}

/// An explicit foreground authorization action. The callback and opener are
/// owned by this call; no listener, URL or secret escapes to terminal output.
#[cfg(feature = "live-oura")]
#[allow(clippy::too_many_arguments)]
pub fn authorize(
    flow: &mut Flow,
    client: &crate::oura::Client,
    callback: crate::oura_callback::Callback,
    binding: &Binding,
    request: &str,
    browser: &mut dyn crate::oura_browser::Browser,
    vault: &mut dyn crate::oura_credentials::Vault,
    wire: &dyn crate::oura_http::Wire,
    clock: &dyn Clock,
    cancel: &dyn Fn() -> bool,
) -> Result<Value> {
    use ptds_app::Error;
    flow.store.require_owner_access(&flow.session, clock)?;
    if client.registered_redirect != callback.redirect()
        || flow.session.context()? != &binding.context
    {
        return Err(Error::new("BINDING_MISMATCH"));
    }
    if flow
        .store
        .request_status(&flow.session, request, &clock.utc())?["state"]
        != "ABSENT_CONFIRMED"
    {
        return Err(Error::new("QUERY_ORIGINAL_REQUEST"));
    }
    let mut oauth = crate::oura::OAuth::default();
    let outcome = (|| {
        let bound = Binding {
            context: binding.context.clone(),
            connection_id: binding.connection_id.clone(),
            generation: binding.generation.clone(),
        };
        let url = match flow.store.current_owner(&flow.session, clock)? {
            Some(owner) => oauth.begin_owner(client, bound, &owner, clock)?,
            None => oauth.begin(client, bound, clock)?,
        };
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        browser.open(&url)?;
        let response = callback.receive(std::time::Duration::from_secs(300), cancel)?;
        let state =
            std::str::from_utf8(&response.state.0).map_err(|_| Error::new("CALLBACK_FORMAT"))?;
        oauth.exchange(
            client,
            binding,
            state,
            response.code,
            &mut flow.store,
            &flow.session,
            request,
            vault,
            wire,
            clock,
            cancel,
        )
    })();
    oauth.cancel();
    outcome
}

#[allow(clippy::too_many_arguments)]
pub fn sync_authorized(
    flow: &mut Flow,
    binding: &Binding,
    vault: &dyn crate::oura_credentials::Vault,
    wire: &dyn crate::oura_http::Wire,
    ids: &dyn Ids,
    clock: &dyn Clock,
    cancel: &dyn Fn() -> bool,
) -> Result<Value> {
    if !flow.ingest.accepts_binding(binding) {
        return Err(ptds_app::Error::new("BINDING_MISMATCH"));
    }
    let access = crate::oura::access_token(binding, vault, &mut flow.store, &flow.session, clock)?;
    flow.sync(
        &mut crate::oura_http::Pages {
            wire,
            access: &access,
        },
        ids,
        clock,
        cancel,
    )
}
