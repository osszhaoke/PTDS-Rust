//! Fixed-host, bounded transport contract; O2 has no live socket implementation.
use crate::oura_credentials::Secret;
use oauth2::{HttpRequest, HttpResponse, http, url::Url};
use ptds_app::{
    Error, Result,
    provider_api::{PageRequest, Transport},
};
#[derive(Debug)]
pub struct TransportFailure;
impl std::fmt::Display for TransportFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TRANSPORT_UNKNOWN")
    }
}
impl std::error::Error for TransportFailure {}
/// Implementations must honor a total deadline, byte cap, cancellation, and no redirects.
/// No diagnostic may retain request headers/body or server error bodies.
pub trait Wire {
    fn send(
        &self,
        request: HttpRequest,
        max_bytes: usize,
        timeout_ms: u64,
        cancel: &dyn Fn() -> bool,
    ) -> std::result::Result<HttpResponse, TransportFailure>;
}
pub const USER_AGENT: &str = "PTDS-Connect/0.2";

pub fn token_call(
    wire: &dyn Wire,
    mut request: HttpRequest,
    cancel: &dyn Fn() -> bool,
) -> std::result::Result<HttpResponse, TransportFailure> {
    if cancel()
        || request.uri() != "https://api.ouraring.com/oauth/token"
        || request.method() != http::Method::POST
    {
        return Err(TransportFailure);
    }
    request.headers_mut().insert(
        http::header::CACHE_CONTROL,
        http::HeaderValue::from_static("no-store"),
    );
    request.headers_mut().insert(
        http::header::USER_AGENT,
        http::HeaderValue::from_static(USER_AGENT),
    );
    let response = wire.send(request, 65536, 30000, cancel)?;
    if cancel() || response.body().len() > 65536 || response.status().is_redirection() {
        return Err(TransportFailure);
    }
    Ok(response)
}
pub struct Pages<'a> {
    pub wire: &'a dyn Wire,
    pub access: &'a Secret,
}
impl Transport for Pages<'_> {
    fn page(&mut self, r: PageRequest<'_>, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        r.plan.validate()?;
        if r.fields != r.collection.fields()
            || r.max_bytes != ptds_app::provider_api::MAX_PAGE_BYTES
            || r.next_token
                .is_some_and(|v| v.is_empty() || v.len() > 1024 || v.chars().any(char::is_control))
        {
            return Err(Error::new("PROJECTION_NOT_ADMITTED"));
        }
        let mut url = Url::parse(&format!(
            "https://api.ouraring.com/v2/usercollection/{}",
            r.collection.label()
        ))
        .map_err(|_| Error::new("ENDPOINT"))?;
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("start_date", &r.plan.window.start_day)
                .append_pair("end_date", &r.plan.window.end_day)
                .append_pair("fields", r.fields);
            if let Some(t) = r.next_token {
                q.append_pair("next_token", t);
            }
        }
        let token =
            std::str::from_utf8(&self.access.0).map_err(|_| Error::new("CREDENTIAL_FORMAT"))?;
        let request = http::Request::builder()
            .method("GET")
            .uri(url.as_str())
            .header("authorization", format!("Bearer {token}"))
            .header("accept", "application/json")
            .header("user-agent", USER_AGENT)
            .body(Vec::new())
            .map_err(|_| Error::new("CREDENTIAL_FORMAT"))?;
        let response = self
            .wire
            .send(request, r.max_bytes, 30000, cancel)
            .map_err(|_| Error::new("TRANSPORT_UNKNOWN"))?;
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        if response.body().len() > r.max_bytes {
            return Err(Error::new("PAGE_LIMIT"));
        }
        // No automatic retries, including 401/429: status is distinct from a complete empty window.
        match response.status().as_u16() {
            200 => Ok(response.into_body()),
            401 | 403 => Err(Error::new("PROVIDER_SCOPE_OR_AUTH")),
            429 => Err(Error::new("PROVIDER_RATE_LIMIT")),
            _ => Err(Error::new("PROVIDER_HTTP_FAILED")),
        }
    }
}

#[cfg(test)]
mod connect_production_http_tests {
    use super::*;
    use std::cell::Cell;
    struct Sentinel {
        calls: Cell<usize>,
        status: u16,
    }
    impl Wire for Sentinel {
        fn send(
            &self,
            r: HttpRequest,
            _: usize,
            _: u64,
            _: &dyn Fn() -> bool,
        ) -> std::result::Result<HttpResponse, TransportFailure> {
            self.calls.set(self.calls.get() + 1);
            assert_eq!(r.headers()[http::header::USER_AGENT], USER_AGENT);
            assert!(!USER_AGENT.contains('@'));
            Ok(http::Response::builder()
                .status(self.status)
                .body(Vec::new())
                .unwrap())
        }
    }
    #[test]
    fn token_user_agent_and_cancel_do_not_call_unapproved_endpoint() {
        let w = Sentinel {
            calls: Cell::new(0),
            status: 200,
        };
        let req = || {
            http::Request::builder()
                .method("POST")
                .uri("https://api.ouraring.com/oauth/token")
                .body(Vec::new())
                .unwrap()
        };
        assert!(token_call(&w, req(), &|| false).is_ok());
        assert_eq!(w.calls.get(), 1);
        assert!(token_call(&w, req(), &|| true).is_err());
        let bad = http::Request::builder()
            .method("POST")
            .uri("https://example.com/oauth/token")
            .body(Vec::new())
            .unwrap();
        assert!(token_call(&w, bad, &|| false).is_err());
        assert_eq!(w.calls.get(), 1);
    }
}
