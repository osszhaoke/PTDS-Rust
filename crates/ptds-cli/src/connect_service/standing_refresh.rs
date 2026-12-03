//! The Store owner retains the original token request. Only transport leaves its thread.
use super::*;
use crate::oura_credentials::Secret;

pub struct RefreshReceipt {
    binding: Binding,
    request: String,
    unsubmitted: bool,
}
impl RefreshReceipt {
    pub fn request(&self) -> &str { &self.request }
}

pub struct StandingRefresh {
    admission: RuntimeAdmission,
    receipt: RefreshReceipt,
    secret: Secret,
}
impl StandingRefresh {
    pub fn request(&self) -> &str { self.receipt.request() }

    pub fn exchange(mut self, auth: Result<&mut dyn Authenticator>, cancel: &dyn Fn() -> bool)
        -> (RefreshReceipt, Result<TokenResponse>) {
        let result=auth.and_then(|a| {
            if a.provider()!="WHOOP" {return Err(Error::new("PROVIDER_BINDING"));}
            let delivery=a.refresh(&self.admission,&self.receipt.binding,&self.receipt.request,&self.secret,cancel);
            self.receipt.unsubmitted=a.exchange_unsubmitted();
            delivery
        });
        (self.receipt,result)
    }
}
impl ConnectService {
    pub fn prepare_standing_refresh(&mut self, vault:&dyn Vault, ids:&dyn Ids, clock:&dyn Clock)->Result<StandingRefresh> {
        if !self.admission.profile().whoop_standing() && !self.flow.store.local_whoop_available(&self.flow.session,clock)? {return Err(Error::new("STANDING_PROFILE_REQUIRED"));}
        self.select_connection("WHOOP")?;
        let (binding,request,secret)=self.prepare_rotation("WHOOP",vault,ids,clock,false)?;
        Ok(StandingRefresh {admission:self.admission.clone(),receipt:RefreshReceipt {binding,request,unsubmitted:true},
            secret:secret.ok_or(Error::new("CREDENTIAL_MISSING"))?})
    }
    pub fn finish_standing_refresh(&mut self,receipt:RefreshReceipt,delivery:Result<TokenResponse>,
        vault:&mut dyn Vault,clock:&dyn Clock)->Result<()> {
        self.select_connection("WHOOP")?;
        if self.auth_request.as_deref()!=Some(receipt.request()) ||
            self.flow.session.context()? != &receipt.binding.context ||
            self.connection.as_ref().is_none_or(|c| c.connection_id!=receipt.binding.connection_id ||
                ptds_app::grants::uint(&c.generation).ok().and_then(|v|v.checked_add(1)).map(|v|v.to_string()).as_ref()!=Some(&receipt.binding.generation)) {
            return Err(Error::new("CREDENTIAL_BINDING"));
        }
        let token=match delivery {
            Ok(t)=>t,
            Err(e)=>{
                self.handle_transport_failure(receipt.unsubmitted,receipt.request(),&e,clock)?;
                return Err(e);
            }
        };
        self.publish_rotation(token,receipt.binding,&receipt.request,vault,clock,&||false)
    }
    pub fn acknowledge_standing_refresh(&mut self,request:&str)->Result<()>{
        self.select_connection("WHOOP")?;
        if self.auth_request.as_deref()!=Some(request)||self.phase!="ACK_PENDING"{return Err(Error::new("CREDENTIAL_BINDING"));}
        self.auth_request=None;
        self.phase="AUTHORIZED_NOT_SAVED";
        Ok(())
    }
    /// A fresh, explicitly confirmed sync instruction may reference the still-published
    /// connection during a known rotation. Data fetching waits until rotation settles.
    pub fn prepare_restart_during_standing_refresh(&mut self,request:&str,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock)->Result<ptds_app::access::Action>{
        self.select_connection("WHOOP")?;
        if (!self.admission.profile().whoop_standing() && !self.flow.store.local_whoop_available(&self.flow.session,clock)?)
            || self.auth_request.as_deref()!=Some(request) || !matches!(self.phase,"REFRESHING"|"ACK_PENDING"){
            return Err(Error::new("QUERY_ORIGINAL_AUTH_FIRST"));
        }
        let preview=self.flow.store.standing_after_refresh_preview(&self.flow.session,request,clock)?;
        self.flow.session.prepare_action("GRANT_START",ptds_app::canonical::value(&preview)?,review,ids,clock)
    }
}
