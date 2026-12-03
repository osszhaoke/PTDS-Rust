//! WHOOP companion configuration. The Oura release and its credential slot
//! remain the original space authority. No OAuth transaction is started here.
use super::*;
use ptds_app::connect_contract::{InstallationKey, RuntimeAdmission, whoop_local::{LocalWhoopGrant, LocalWhoopBinding}};
use ptds_app::ports::Review;
use ptds_cli::oura_credentials::{namespace, Secret};
use std::path::Path;

pub(super) fn execute(name: &str, root: &Path, target: &Path, base: &RuntimeAdmission,
    s: &mut ConnectService, vault: &mut dyn Vault, bridge: &mut Bridge, clock: &dyn Clock,
    ids: &dyn Ids, cancel: &dyn Fn() -> bool) -> Result<Value> {
    let now = || ptds_app::connect_contract::unix(clock);
    let checked = || crate::platform::check_health_bytes(root, base, now()?);
    checked()?;
    let ctx = s.flow.session.context()?;
    let (space,schema)=s.flow.store.configuration_space_identity(target)?;
    if space!=ctx.space || !ptds_app::host_contract::is_health_schema(schema) {
        return Err(Error::new("WHOOP_SUPPLEMENT_BINDING"));
    }
    let slot = namespace(base.installation(), &ctx.space, "WHOOP_LOCAL_INSTALLATION_PROOF/1");
    let req = ids.next()?;
    let prepare = name == "WHOOP_LOCAL_BIND";
    bridge.provider = Some("WHOOP".into());
    if prepare { bridge.confirm(name, &req, "{}")?; }
    if cancel() { return Err(Error::new("CANCELLED")); }
    let proof = match vault.load(&slot) {
        Ok(existing) => existing,
        Err(e) if prepare && e.code == "CREDENTIAL_MISSING" => {
            let generated = Secret::new(InstallationKey::generate()?)?;
            vault.save(&slot, &generated)?;
            let saved = vault.load(&slot)?;
            if saved.0 != generated.0 { return Err(Error::new("CREDENTIAL_SAVE_UNKNOWN")); }
            saved
        }
        Err(e) if name=="WHOOP_LOCAL_STATUS" && e.code=="CREDENTIAL_MISSING" => {
            if crate::platform::installed_whoop_supplement(root,&space)?.is_some(){return Err(Error::new("WHOOP_SUPPLEMENT_BINDING"));}
            let mut state=s.state();
            state["whoop_local"]=json!({"supplement_installed":false});
            return Ok(state);
        }
        Err(e) => return Err(e),
    };
    let binding = LocalWhoopBinding::from_session(base, ctx, InstallationKey::restore(&proof.0)?.public());
    drop(proof);
    let mut state = s.state();
    if prepare {
        let _lock = crate::platform::checked_health_base(root, base, now()?)?;
        if cancel() { return Err(Error::new("CANCELLED")); }
        let path = crate::platform::deliver_whoop_binding(root, &req, &binding)?;
        state["whoop_local"] = json!({"binding_file":path});
    } else if name == "WHOOP_LOCAL_STATUS" {
        let _lock = crate::platform::checked_health_base(root, base, now()?)?;
        let raw = crate::platform::installed_whoop_supplement(root, &binding.space)?;
        if let Some(raw) = raw {
            LocalWhoopGrant::verify(&raw, base, &binding, now()?)?;
            state["whoop_local"] = json!({"supplement_installed":true});
        } else { state["whoop_local"] = json!({"supplement_installed":false}); }
    } else if name=="WHOOP_LOCAL_UPGRADE" {
        let raw=crate::platform::installed_whoop_supplement(root,&space)?.ok_or_else(||Error::new("WHOOP_SUPPLEMENT_REQUIRED"))?;
        let proof=&binding.installation_public_key;
        let preview=s.flow.store.local_whoop_upgrade_preview(&s.flow.session,&raw,proof,clock)?;
        let mut action=s.flow.session.prepare_profile_action(name,preview,&base.profile(),bridge,ids,clock)?;
        if cancel(){return Err(Error::new("CANCELLED"));}
        checked()?;
        let receipt=s.flow.store.upgrade_local_whoop(&s.flow.session,&raw,proof,&mut action,clock)?;
        s.health7_query(clock)?;
        state=s.state();
        state["whoop_local"]=json!({"supplement_installed":true,"upgrade":receipt});
        state["whoop_standing"]=s.flow.store.standing_state_for(&s.flow.session,"WHOOP",&clock.utc())?;
    } else {
        let raw = crate::platform::whoop_supplement_file(bridge)?;
        let grant = LocalWhoopGrant::verify(&raw, base, &binding, now()?)?;
        bridge.confirm(name, &req, &serde_json::to_string(&grant).map_err(|_| Error::new("WHOOP_SUPPLEMENT_FORMAT"))?)?;
        let _lock = crate::platform::checked_health_base(root, base, now()?)?;
        LocalWhoopGrant::verify(&raw, base, &binding, now()?)?;
        if cancel() { return Err(Error::new("CANCELLED")); }
        crate::platform::install_whoop_supplement(root, &binding.space, &req, &raw)?;
        state["whoop_local"] = json!({"supplement_installed":true});
    }
    Ok(state)
}

pub(super) fn oauth(s:&ConnectService,base:&RuntimeAdmission,vault:&mut dyn Vault,enroll:bool,
    clock:&dyn Clock,cancel:&dyn Fn()->bool)->Result<LocalOAuth>{
    let settings=client_settings(s,base,vault,clock)?;
    let browser=browser_for(base,&settings)?;
    LocalOAuth::local_whoop(base.clone(),settings,vault,enroll,browser,cancel,
        ||crate::secure_input::application_secret("WHOOP",cancel))
}

fn browser_for(base:&RuntimeAdmission,settings:&ptds_sqlite::LocalWhoopClient)->Result<Box<dyn ptds_cli::connect_auth_transport::Browser>>{
    let browser:Box<dyn ptds_cli::connect_auth_transport::Browser>=Box::new(ptds_cli::oura_browser::WhoopLocalBrowser(base.clone(),settings.clone()));
    #[cfg(feature="engineering")]
    let browser:Box<dyn ptds_cli::connect_auth_transport::Browser>=if option_env!("PTDS_LOCAL_WHOOP_REHEARSAL")==Some("1"){
        if base.is_production(){return Err(Error::new("ENGINEERING_FIXTURE_REQUIRED"));}
        Box::new(RehearsalBrowser{origin:base.release().vendor_origin.clone(),provider:"WHOOP",child:None})
    }else{browser};
    Ok(browser)
}

pub(super) fn client_settings(s:&ConnectService,base:&RuntimeAdmission,vault:&dyn Vault,clock:&dyn Clock)->Result<ptds_sqlite::LocalWhoopClient>{
    let ctx=s.flow.session.context()?;
    let proof=vault.load(&namespace(base.installation(),&ctx.space,"WHOOP_LOCAL_INSTALLATION_PROOF/1"))?;
    let public=InstallationKey::restore(&proof.0)?.public();
    drop(proof);
    s.flow.store.local_whoop_client(&s.flow.session,public,clock)
}

#[cfg(feature="engineering")]
pub(super) struct RehearsalBrowser {pub(super) origin:String,pub(super) provider:&'static str,pub(super) child:Option<std::process::Child>}
#[cfg(feature="engineering")]
impl ptds_cli::connect_auth_transport::Browser for RehearsalBrowser{
    fn open(&mut self,url:&str,cancel:&dyn Fn()->bool)->Result<()>{
        use std::{io::Write,process::{Command,Stdio}};
        if self.child.is_some() || cancel(){return Err(Error::new("CANCELLED"));}
        let expected=format!("{}/oauth/{}/authorize?",self.origin,self.provider);
        if !url.starts_with(&expected) || !self.origin.starts_with("http://127.0.0.1:"){return Err(Error::new("AUTHORIZATION_URL"));}
        let exe=std::env::current_exe().map_err(|_|Error::new("BROWSER_UNAVAILABLE"))?;
        let helper=exe.parent().and_then(Path::parent).ok_or_else(||Error::new("BROWSER_UNAVAILABLE"))?.join("Helpers/ptds-fictional-whoop-browser");
        let mut child=Command::new(helper).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|_|Error::new("BROWSER_UNAVAILABLE"))?;
        let result=child.stdin.take().ok_or_else(||Error::new("BROWSER_UNAVAILABLE"))?.write_all(url.as_bytes());
        self.child=Some(child);
        result.map_err(|_|Error::new("BROWSER_UNAVAILABLE"))
    }
}
#[cfg(feature="engineering")]
impl Drop for RehearsalBrowser{
    fn drop(&mut self){if let Some(mut child)=self.child.take(){
        if !matches!(child.try_wait(),Ok(Some(_))){let _=child.kill();}
        let _=child.wait();
    }}
}

pub(super) fn prepare_settings(s:&mut ConnectService,base:&RuntimeAdmission,vault:&mut dyn Vault,
    root:&Path,target:&Path,clock:&dyn Clock)->Result<(String,LocalWhoopBinding)> {
    base.check_local_whoop_upgrade()?;
    let _guard=crate::platform::checked_health_base(root,base,ptds_app::connect_contract::unix(clock)?)?;
    let ctx=s.flow.session.context()?;
    let (space,schema)=s.flow.store.configuration_space_identity(target)?;
    if space!=ctx.space || !(schema == ptds_app::host_contract::STORAGE_SCHEMA || ptds_app::host_contract::is_health_schema(schema)){return Err(Error::new("WHOOP_SUPPLEMENT_BINDING"));}
    let slot=namespace(base.installation(),&space,"WHOOP_LOCAL_INSTALLATION_PROOF/1");
    let proof=match vault.load(&slot) {
        Ok(secret)=>secret,
        Err(e) if e.code=="CREDENTIAL_MISSING"=>{
            let generated=Secret::new(InstallationKey::generate()?)?;
            vault.save(&slot,&generated)?;
            let saved=vault.load(&slot)?;
            if saved.0!=generated.0{return Err(Error::new("CREDENTIAL_SAVE_UNKNOWN"));}saved
        }
        Err(e)=>return Err(e),
    };
    let b=LocalWhoopBinding::from_session(base,ctx,InstallationKey::restore(&proof.0)?.public());
    Ok((space,b))
}

fn settings_bytes(root: &Path, space: &str) -> Result<Vec<u8>> {
    let raw = match crate::platform::installed_whoop_supplement(root, space)? {
        Some(installed) => installed,
        None => match crate::platform::prepared_whoop_settings(root, space) {
            Ok(legacy) => legacy,
            Err(e) if e.code == "WHOOP_SUPPLEMENT_REQUIRED" => crate::platform::product_settings("whoop-application.json")?
                .ok_or_else(|| Error::new("WHOOP_APP_NOT_CONFIGURED"))?,
            Err(e) => return Err(e),
        },
    };
    Ok(raw)
}

/// Resolve signed software settings or an existing installation-specific pilot.
/// This step never prompts for a secret, opens a browser, or grants collection.
pub(super) fn check_setup(s: &mut ConnectService, base: &RuntimeAdmission, vault: &mut dyn Vault,
    root: &Path, target: &Path, clock: &dyn Clock) -> Result<LocalWhoopGrant> {
    let raw = settings_bytes(root, &s.flow.session.context()?.space)?;
    let (_, binding) = prepare_settings(s, base, vault, root, target, clock)?;
    let now = ptds_app::connect_contract::unix(clock)?;
    let _lock = crate::platform::checked_health_base(root, base, now)?;
    LocalWhoopGrant::verify(&raw, base, &binding, now)
}

pub(super) fn admit_setup(s:&mut ConnectService,base:&RuntimeAdmission,vault:&mut dyn Vault,
    root:&Path,target:&Path,bridge:&mut Bridge,clock:&dyn Clock,ids:&dyn Ids,cancel:&dyn Fn()->bool)->Result<()> {
    let (space,binding)=prepare_settings(s,base,vault,root,target,clock)?;
    let now=||ptds_app::connect_contract::unix(clock);
    let raw={
        let _lock=crate::platform::checked_health_base(root,base,now()?)?;
        let raw=settings_bytes(root,&space)?;
        LocalWhoopGrant::verify(&raw,base,&binding,now()?)?;
        if cancel(){return Err(Error::new("CANCELLED"));}
        crate::platform::install_whoop_supplement(root,&space,&ids.next()?,&raw)?;
        raw
    };
    if !s.flow.store.local_storage_version()?["schema"].as_i64().is_some_and(ptds_app::host_contract::is_dual_schema) {
        let key=&binding.installation_public_key;
        let preview=s.flow.store.local_whoop_upgrade_preview(&s.flow.session,&raw,key,clock)?;
        let mut action=s.flow.session.prepare_profile_action("WHOOP_LOCAL_UPGRADE",preview,&base.profile(),bridge,ids,clock)?;
        if cancel(){return Err(Error::new("CANCELLED"));}
        crate::platform::check_health_bytes(root,base,now()?)?;
        s.flow.store.upgrade_local_whoop(&s.flow.session,&raw,key,&mut action,clock)?;
        s.health7_query(clock)?;
    }
    Ok(())
}
/// A single native input result. Querying it never prompts or performs OAuth.
pub(super) struct Draft {
    request: String,
    context: ptds_app::commands::Context,
    epoch: u64,
    completed: std::time::Instant,
    result: Result<(String, Secret)>,
}

impl Draft {
    pub(super) fn open(s: &ConnectService, base: &RuntimeAdmission, ids: &dyn Ids,
        request: &str, epoch: u64, cancel: &dyn Fn() -> bool) -> Result<Self> {
        base.check_local_whoop_upgrade()?;
        let context = s.flow.session.context()?.clone();
        let result = (|| {
            let secret = crate::secure_input::whoop_setup_secret(cancel)?;
            LocalOAuth::validate_secret(base, &secret)?;
            if cancel() { return Err(Error::new("CANCELLED")); }
            Ok((ids.next()?, secret))
        })();
        Ok(Self { request: request.to_owned(), context, epoch, completed: std::time::Instant::now(), result })
    }

    pub(super) fn obsolete(&self, epoch: u64) -> bool {
        self.epoch != epoch || self.completed.elapsed() >= std::time::Duration::from_secs(600)
    }

    pub(super) fn requested(&self, request: &str) -> bool { self.request == request }

    fn check(&self, s: &ConnectService, epoch: u64) -> Result<&str> {
        if self.obsolete(epoch) || self.context != *s.flow.session.context()? {
            return Err(Error::new("WHOOP_SETUP_EXPIRED"));
        }
        self.result.as_ref().map(|(ticket, _)| ticket.as_str()).map_err(Clone::clone)
    }

    pub(super) fn status(&self, s: &ConnectService, request: &str, epoch: u64) -> Result<Value> {
        if !self.requested(request) { return Err(Error::new("WHOOP_SETUP_EXPIRED")); }
        let mut state = s.state();
        state["whoop_secret_ticket"] = json!(self.check(s, epoch)?);
        state["whoop_secret_request"] = json!(request);
        Ok(state)
    }

    pub(super) fn validate_ticket(&self, s: &ConnectService, query: &Value, epoch: u64) -> Result<()> {
        if query["ticket"].as_str() != Some(self.check(s, epoch)?) {
            return Err(Error::new("WHOOP_SETUP_EXPIRED"));
        }
        Ok(())
    }
}

/// One Connect click authorises auto-sync only for the WHOOP token produced by that click.
struct SyncConsent<'a>{request:&'a str, installation:&'a str, digest:&'a str, used:bool}
impl Review for SyncConsent<'_>{
    fn confirm(&mut self,op:&str,_:&str,summary:&str)->Result<ptds_app::ports::ReviewKind>{
        let scope:ptds_app::provider_api::StandingControl=serde_json::from_str(summary)
            .map_err(|_|Error::new("STANDING_BINDING"))?;
        if self.used || op!="GRANT_START" || !scope.enabled || scope.token_request!=self.request ||
            scope.installation!=self.installation || scope.release_sha256!=self.digest {
            return Err(Error::new("STANDING_BINDING"));
        }
        self.used=true;
        Ok(ptds_app::ports::ReviewKind::InteractiveUnverified)
    }
}

pub(super) fn connect_setup(draft:&mut Option<Draft>,query:&Value,s:&mut ConnectService,
    base:&RuntimeAdmission,vault:&mut dyn Vault,ids:&dyn Ids,clock:&dyn Clock,
    epoch:u64, cancel:&dyn Fn()->bool,after_callback:Box<dyn Fn()+Send>) -> Result<Value> {
    base.check_local_whoop_upgrade()?;
    let pending=draft.take().ok_or_else(||Error::new("WHOOP_SETUP_EXPIRED"))?;
    pending.validate_ticket(s,query,epoch)?;
    if cancel(){return Err(Error::new("CANCELLED"));}
    let (_,secret)=pending.result?;
    let settings=client_settings(s,base,vault,clock)?;
    if query["client_id"].as_str()!=Some(settings.client_id()){return Err(Error::new("WHOOP_CLIENT_ID"));}
    let slot=namespace(base.installation(),settings.space(),&settings.secret_purpose());
    s.select_connection("WHOOP")?;
    let before=s.state()["providers"]["WHOOP"].clone();
    if before["connected"]==true{return Err(Error::new("ALREADY_CONNECTED"));}
    let mut client=LocalOAuth::with_whoop_credential(base.clone(),settings.clone(),
        Secret::new(secret.0.to_vec())?,browser_for(base,&settings)?,after_callback)?;
    let reply=s.authorize(&mut client,vault,ids,clock,cancel)?;
    let provider=&reply["providers"]["WHOOP"];
    let request=provider["request_id"].as_str().filter(|r|Some(*r)!=before["request_id"].as_str())
        .ok_or_else(||Error::new("QUERY_ORIGINAL_AUTH_FIRST"))?;
    if provider["connected"]!=true || provider["receipt_state"]!="PUBLISHED" || cancel(){
        return Err(Error::new("QUERY_ORIGINAL_AUTH_FIRST"));
    }
    settings.current(base,ptds_app::connect_contract::unix(clock)?)?;
    vault.save(&slot,&secret)?;
    if vault.load(&slot)?.0!=secret.0{return Err(Error::new("CREDENTIAL_SAVE_UNKNOWN"));}
    let mut consent=SyncConsent{request,installation:base.installation(),digest:base.file_digest(),used:false};
    let standing=s.local_whoop_control(true,&mut consent,ids,clock)?;
    let mut result=s.state();
    result["whoop_standing"]=standing;
    Ok(result)
}
