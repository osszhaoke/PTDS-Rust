//! Fixed-origin mainland Personal API. Secret-bearing requests never follow redirects.
use crate::oura_credentials::Secret;
use ptds_app::{
    Error, Result,
    garmin_personal::{self as contract, DailyPage, Interval},
};
use reqwest::{
    Client, RequestBuilder,
    header::{AUTHORIZATION, HeaderValue},
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use zeroize::Zeroizing;

pub struct PersonalClient {
    base: &'static str,
    http: Client,
    runtime: tokio::runtime::Runtime,
}
impl PersonalClient {
    pub fn mainland() -> Result<Self> {
        Self::new(contract::SERVICE)
    }
    #[cfg(feature = "garmin-exercise")]
    pub fn exercise() -> Result<Self> {
        Self::new("http://127.0.0.1:19765")
    }
    fn new(base: &'static str) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| Error::new("HTTP_RUNTIME"))?;
        let http = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(25))
            .build()
            .map_err(|_| Error::new("HTTP_CONFIGURATION"))?;
        Ok(Self {
            base,
            http,
            runtime,
        })
    }
    fn header(scheme: &str, secret: &Secret) -> Result<HeaderValue> {
        if secret.0.len() > 8192 || !secret.0.iter().all(|b| (33..=126).contains(b)) {
            return Err(Error::new("GARMIN_KEY_FORMAT"));
        }
        let mut bytes = Zeroizing::new(Vec::with_capacity(scheme.len() + 1 + secret.0.len()));
        bytes.extend_from_slice(scheme.as_bytes());
        bytes.push(b' ');
        bytes.extend_from_slice(&secret.0);
        let mut header =
            HeaderValue::from_bytes(&bytes).map_err(|_| Error::new("GARMIN_KEY_FORMAT"))?;
        header.set_sensitive(true);
        Ok(header)
    }
    fn read(
        &self,
        request: RequestBuilder,
        max: usize,
        cancel: &AtomicBool,
    ) -> Result<Zeroizing<Vec<u8>>> {
        self.runtime.block_on(async {
            let read=async {
                let mut response=request.send().await.map_err(|_| Error::new("GARMIN_NETWORK"))?;
                match response.status().as_u16() {
                    200=>(), 401=>return Err(Error::new("REAUTH_REQUIRED")),
                    403=>return Err(Error::new("PROVIDER_ACCESS_DENIED")),
                    429=>return Err(Error::new("PROVIDER_RATE_LIMITED")),
                    _=>return Err(Error::new("GARMIN_SERVICE_UNAVAILABLE")),
                }
                let mut body=Zeroizing::new(Vec::new());
                while let Some(chunk)=response.chunk().await.map_err(|_| Error::new("GARMIN_NETWORK"))? {
                    if body.len()+chunk.len()>max {return Err(Error::new("RESPONSE_LIMIT"));}
                    body.extend_from_slice(&chunk);
                }
                Ok(body)
            };
            tokio::pin!(read);
            loop {
                if cancel.load(Ordering::Acquire) { return Err(Error::new("CANCELLED")); }
                tokio::select!{ value=&mut read=>return value, _=tokio::time::sleep(Duration::from_millis(40))=>() }
            }
        })
    }
    pub fn exchange(&self, key: &Secret, cancel: &AtomicBool) -> Result<Secret> {
        let req = self
            .http
            .post(format!("{}{}", self.base, contract::TOKEN_PATH))
            .header(AUTHORIZATION, Self::header("ApiKey", key)?)
            .header("accept", "*/*");
        let body = self.read(req, 8192, cancel)?;
        let token = Secret::new(body.trim_ascii().to_vec())?;
        Self::header("Bearer", &token)?;
        Ok(token)
    }
    pub fn steps(
        &self,
        bearer: &Secret,
        dates: &Interval,
        cancel: &AtomicBool,
    ) -> Result<DailyPage> {
        dates.validate()?;
        let req = self
            .http
            .get(format!(
                "{}{}/{}/{}",
                self.base,
                contract::DAILY_PATH,
                dates.start,
                dates.end
            ))
            .header(AUTHORIZATION, Self::header("Bearer", bearer)?)
            .header("accept", "application/json");
        contract::daily_page(&self.read(req, contract::MAX_BYTES, cancel)?, dates)
    }
}
