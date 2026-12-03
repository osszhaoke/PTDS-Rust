//! Bounded HTTP owner. No retries, redirects, proxy inheritance or response logging.
use crate::oura_http::{TransportFailure, Wire};
use oauth2::{HttpRequest, HttpResponse, http};
use std::{net::SocketAddr, time::Duration};

pub struct LiveWire {
    fixture: Option<SocketAddr>,
    tls_fixture: Option<(String, Vec<u8>)>,
    production: Option<(
        std::time::Instant,
        Duration,
        ptds_app::provider_admission::OwnerOperation,
    )>,
}
impl Default for LiveWire {
    fn default() -> Self {
        Self::new()
    }
}
impl LiveWire {
    pub fn new() -> Self {
        Self {
            fixture: None,
            tls_fixture: None,
            production: None,
        }
    }
    /// Only a loopback fixture endpoint. Requests must use fictional credentials.
    /// This does not authorize real provider calls or production credentials.
    pub fn synthetic_loopback(addr: SocketAddr) -> Result<Self, TransportFailure> {
        if !addr.ip().is_loopback() {
            return Err(TransportFailure);
        }
        Ok(Self {
            fixture: Some(addr),
            tls_fixture: None,
            production: None,
        })
    }
    /// Explicit private test CA; normal certificate and hostname validation remain enabled.
    pub fn synthetic_tls(
        addr: SocketAddr,
        host: &str,
        certificate: Vec<u8>,
    ) -> Result<Self, TransportFailure> {
        if !matches!(host, "localhost" | "127.0.0.1") || certificate.len() > 65536 {
            return Err(TransportFailure);
        }
        reqwest::Certificate::from_pem(&certificate).map_err(|_| TransportFailure)?;
        let mut result = Self::synthetic_loopback(addr)?;
        result.tls_fixture = Some((host.into(), certificate));
        Ok(result)
    }
    pub fn production(
        owner: &ptds_app::provider_admission::OwnerOperation,
        clock: &dyn ptds_app::ports::Clock,
    ) -> Result<Self, TransportFailure> {
        owner.current(clock).map_err(|_| TransportFailure)?;
        Ok(Self {
            fixture: None,
            tls_fixture: None,
            production: Some((
                std::time::Instant::now(),
                Duration::from_millis(owner.remaining_ms(clock).map_err(|_| TransportFailure)?),
                owner.clone(),
            )),
        })
    }
    fn endpoint(&self, request: &HttpRequest) -> Result<String, TransportFailure> {
        let uri = request.uri();
        let token = uri.path() == "/oauth/token" && request.method() == http::Method::POST;
        let page = matches!(
            uri.path(),
            "/v2/usercollection/daily_activity" | "/v2/usercollection/sleep"
        ) && request.method() == http::Method::GET;
        if uri.scheme_str() != Some("https")
            || uri.authority().map(|a| a.as_str()) != Some("api.ouraring.com")
            || !(token || page)
            || (token && uri.query().is_some())
        {
            return Err(TransportFailure);
        }
        if let Some(addr) = self.fixture {
            // Never use this injection seam to send an actual token to a test server.
            if request
                .headers()
                .get(http::header::AUTHORIZATION)
                .is_some_and(|v| {
                    v.to_str()
                        .map_or(true, |s| !s.starts_with("Bearer SYNTHETIC-"))
                })
                || (token && !fictional_token_form(request.body()))
            {
                return Err(TransportFailure);
            }
            let base = match &self.tls_fixture {
                Some((host, _)) => format!("https://{host}:{}", addr.port()),
                None => format!("http://{addr}"),
            };
            Ok(format!(
                "{base}{}",
                uri.path_and_query().ok_or(TransportFailure)?
            ))
        } else {
            let (issued, duration, owner) = self.production.as_ref().ok_or(TransportFailure)?;
            owner.verify_registration().map_err(|_| TransportFailure)?;
            let window = owner.window();
            if issued.elapsed() >= *duration {
                return Err(TransportFailure);
            }
            if page {
                let query = uri.query().ok_or(TransportFailure)?;
                let pairs = oauth2::url::form_urlencoded::parse(query.as_bytes())
                    .into_owned()
                    .collect::<Vec<_>>();
                let values = pairs
                    .iter()
                    .cloned()
                    .collect::<std::collections::BTreeMap<_, _>>();
                let fields = if uri.path().ends_with("daily_activity") {
                    ptds_app::provider_api::Collection::DailyActivity.fields()
                } else {
                    ptds_app::provider_api::Collection::Sleep.fields()
                };
                if pairs.len() != values.len()
                    || values.len() < 3
                    || values.len() > 4
                    || values.get("start_date") != Some(&window.start_day)
                    || values.get("end_date") != Some(&window.end_day)
                    || values.get("fields").map(String::as_str) != Some(fields)
                    || values.keys().any(|k| {
                        !["start_date", "end_date", "fields", "next_token"].contains(&k.as_str())
                    })
                    || request
                        .headers()
                        .get(http::header::AUTHORIZATION)
                        .is_none_or(|v| {
                            v.to_str().map_or(true, |s| {
                                !s.starts_with("Bearer ") || s.starts_with("Bearer SYNTHETIC-")
                            })
                        })
                {
                    return Err(TransportFailure);
                }
            } else if fictional_token_form(request.body()) {
                return Err(TransportFailure);
            }
            Ok(uri.to_string())
        }
    }
}
impl Wire for LiveWire {
    fn send(
        &self,
        request: HttpRequest,
        max_bytes: usize,
        timeout_ms: u64,
        cancel: &dyn Fn() -> bool,
    ) -> Result<HttpResponse, TransportFailure> {
        let endpoint = self.endpoint(&request)?;
        send_bounded(request, &endpoint, max_bytes, timeout_ms, self.fixture.is_none(),
            self.fixture.zip(self.tls_fixture.as_ref()), cancel)
    }
}

// Both callers authorize their own exact endpoint before entering the network transport.
pub(crate) fn send_bounded(
    request: HttpRequest, endpoint: &str, max_bytes: usize, timeout_ms: u64,
    https_only: bool, fixture_tls: Option<(SocketAddr, &(String, Vec<u8>))>,
    cancel: &dyn Fn() -> bool,
) -> Result<HttpResponse, TransportFailure> {
        if cancel() || max_bytes == 0 || max_bytes > 1_048_576 || timeout_ms == 0 || timeout_ms > 30_000 {
            return Err(TransportFailure);
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| TransportFailure)?;
        runtime.block_on(async {
            let mut builder = reqwest::Client::builder()
                .no_proxy().https_only(https_only)
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .connect_timeout(Duration::from_secs(5))
                .read_timeout(Duration::from_secs(5))
                .timeout(Duration::from_millis(timeout_ms))
                .min_tls_version(reqwest::tls::Version::TLS_1_2)
                .user_agent("PTDS/0.7.0");
            if let Some((addr,(host,pem)))=fixture_tls {
                builder=builder.tls_certs_only([reqwest::Certificate::from_pem(pem).map_err(|_|TransportFailure)?]).resolve(host,addr);
            }
            let client=builder.build().map_err(|_| TransportFailure)?;
            let work = async {
                let (parts, body) = request.into_parts();
                let mut response = client.request(parts.method, endpoint).headers(parts.headers).body(body)
                    .send().await.map_err(|_| TransportFailure)?;
                if response.status().is_redirection() || response.content_length().is_some_and(|n| n > max_bytes as u64) {
                    return Err(TransportFailure);
                }
                let mut output = http::Response::builder().status(response.status());
                for (k,v) in response.headers() {
                    // Response headers are bounded by the HTTP implementation; only needed protocol headers escape.
                    if k == http::header::CONTENT_TYPE || k == http::header::RETRY_AFTER { output = output.header(k,v); }
                }
                let mut bytes = Vec::new();
                while let Some(chunk) = response.chunk().await.map_err(|_| TransportFailure)? {
                    if cancel() || bytes.len().checked_add(chunk.len()).is_none_or(|n| n > max_bytes) { return Err(TransportFailure); }
                    bytes.extend_from_slice(&chunk);
                }
                if cancel() { return Err(TransportFailure); }
                output.body(bytes).map_err(|_| TransportFailure)
            };
            tokio::pin!(work);
            let deadline = tokio::time::sleep(Duration::from_millis(timeout_ms));
            tokio::pin!(deadline);
            loop {
                tokio::select! {
                    result = &mut work => return result,
                    _ = &mut deadline => return Err(TransportFailure),
                    _ = tokio::time::sleep(Duration::from_millis(10)) => if cancel() { return Err(TransportFailure); }
                }
            }
        })
}

fn fictional_token_form(body: &[u8]) -> bool {
    if body == b"SYNTHETIC-TOKEN-REQUEST" {
        return true;
    }
    if body.len() > 65536 {
        return false;
    }
    let mut fields = std::collections::BTreeMap::new();
    for (k, v) in oauth2::url::form_urlencoded::parse(body) {
        if fields.insert(k.into_owned(), v.into_owned()).is_some() {
            return false;
        }
    }
    if !["client_id", "client_secret"]
        .iter()
        .all(|k| fields.get(*k).is_some_and(|v| v.starts_with("SYNTHETIC-")))
    {
        return false;
    }
    match fields.get("grant_type").map(String::as_str) {
        Some("authorization_code") => {
            let valid = fields
                .get("code")
                .is_some_and(|v| v.starts_with("SYNTHETIC-"))
                && fields.get("code_verifier").is_some_and(|v| {
                    (43..=128).contains(&v.len())
                        && v.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
                })
                && fields
                    .get("redirect_uri")
                    .and_then(|v| oauth2::url::Url::parse(v).ok())
                    .is_some_and(|u| {
                        u.scheme() == "http"
                            && u.host_str() == Some("127.0.0.1")
                            && u.path() == "/oauth/oura/callback"
                            && u.query().is_none()
                            && u.fragment().is_none()
                    });
            valid && fields.len() == 6
        }
        Some("refresh_token") => {
            fields
                .get("refresh_token")
                .is_some_and(|v| v.starts_with("SYNTHETIC-"))
                && fields.len() == 4
        }
        _ => false,
    }
}
