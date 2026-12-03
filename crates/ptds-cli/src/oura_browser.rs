//! A thin platform handoff; no authorization URL in subprocess argv or logs.
use crate::oura_credentials::Secret;
use ptds_app::{Error, Result};
pub trait Browser {
    fn open(&mut self, url: &Secret) -> Result<()>;
}
pub struct PlatformBrowser;
impl Browser for PlatformBrowser {
    fn open(&mut self, url: &Secret) -> Result<()> {
        let value = std::str::from_utf8(&url.0).map_err(|_| Error::new("AUTHORIZATION_URL"))?;
        let parsed = oauth2::url::Url::parse(value).map_err(|_| Error::new("AUTHORIZATION_URL"))?;
        if parsed.scheme() != "https"
            || parsed.host_str() != Some("cloud.ouraring.com")
            || parsed.path() != "/oauth/authorize"
            || parsed.port().is_some()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.fragment().is_some()
        {
            return Err(Error::new("AUTHORIZATION_URL"));
        }
        platform_open(value)
    }
}
#[cfg(target_os = "macos")]
pub(crate) fn platform_open(value: &str) -> Result<()> {
    use core_foundation::{
        base::{TCFType, kCFAllocatorDefault},
        string::CFString,
        url::{CFURL, CFURLCreateWithString, CFURLRef},
    };
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn LSOpenCFURLRef(url: CFURLRef, out: *mut CFURLRef) -> i32;
    }
    let s = CFString::new(value);
    // CFURL owns its create-rule reference; LaunchServices copies the URL during this call.
    let raw = unsafe {
        CFURLCreateWithString(
            kCFAllocatorDefault,
            s.as_concrete_TypeRef(),
            std::ptr::null(),
        )
    };
    if raw.is_null() {
        return Err(Error::new("BROWSER_UNAVAILABLE"));
    }
    let url = unsafe { CFURL::wrap_under_create_rule(raw) };
    let result = unsafe { LSOpenCFURLRef(url.as_concrete_TypeRef(), std::ptr::null_mut()) };
    if result == 0 {
        Ok(())
    } else {
        Err(Error::new("BROWSER_UNAVAILABLE"))
    }
}
#[cfg(not(target_os = "macos"))]
pub(crate) fn platform_open(_: &str) -> Result<()> {
    Err(Error::new("BROWSER_PLATFORM_NOT_VALIDATED"))
}

/// Engineering-only endpoint selection is supplied by a verified synthetic
/// release. It never relaxes the fixed production PlatformBrowser check above.
pub struct ConnectBrowser {
    pub admission: ptds_app::connect_contract::RuntimeAdmission,
}
impl crate::connect_auth_transport::Browser for ConnectBrowser {
    fn open(&mut self, value: &str, cancel: &dyn Fn() -> bool) -> Result<()> {
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        let u = oauth2::url::Url::parse(value).map_err(|_| Error::new("AUTHORIZATION_URL"))?;
        let admitted = if self.admission.is_production() {
            self.admission.release().app_policy.app.providers.iter().any(|p| {
                if p.status == "UNCONFIGURED" { return false; }
                if p.id != "OURA" && !self.admission.release().app_policy.provider_scoped_connections() { return false; }
                self.admission.release().oauth_targets(&p.id).is_ok_and(|(expected,_)|
                    format!("{}{}",u.origin().ascii_serialization(),u.path()) == expected &&
                    u.query_pairs().filter(|(k,_)|k=="client_id").map(|(_,v)|v.into_owned()).collect::<Vec<_>>() == [p.client_id.as_str()])
            })
        } else {
            u.origin().ascii_serialization() == self.admission.release().vendor_origin
                && ["/oauth/OURA/authorize", "/oauth/WHOOP/authorize"].contains(&u.path())
        };
        if !admitted || !u.username().is_empty() || u.password().is_some() || u.fragment().is_some()
        {
            return Err(Error::new("AUTHORIZATION_URL"));
        }
        platform_open(value)
    }
}

/// Only the host that recovered the signed WHOOP settings from its Store may
/// open a browser on behalf of this companion.
pub struct WhoopLocalBrowser(pub ptds_app::connect_contract::RuntimeAdmission,pub ptds_sqlite::LocalWhoopClient);
impl crate::connect_auth_transport::Browser for WhoopLocalBrowser {
    fn open(&mut self,value:&str,cancel:&dyn Fn()->bool)->Result<()> {
        let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_|Error::new("INVALID_CLOCK"))?.as_secs();
        self.1.current(&self.0,now)?;
        let url=oauth2::url::Url::parse(value).map_err(|_|Error::new("AUTHORIZATION_URL"))?;
        let expected=if self.0.is_production(){ptds_app::connect_contract::oauth_endpoints("WHOOP")?.0.to_owned()}
            else{format!("{}/oauth/WHOOP/authorize",self.0.release().vendor_origin)};
        let field=|key:&str|url.query_pairs().filter(|(k,_)|k==key).map(|(_,v)|v.into_owned()).collect::<Vec<_>>();
        if format!("{}{}",url.origin().ascii_serialization(),url.path())!=expected || !url.username().is_empty()
            || url.password().is_some() || url.fragment().is_some() || field("client_id")!=[self.1.client_id()]
            || field("redirect_uri")!=[self.1.redirect_uri()]
            || field("scope")!=[ptds_app::connect_contract::WHOOP_STANDING_SCOPE] || field("code_challenge_method")!=["S256"]{
            return Err(Error::new("AUTHORIZATION_URL"));
        }
        if cancel(){return Err(Error::new("CANCELLED"));}
        platform_open(value)
    }
}
