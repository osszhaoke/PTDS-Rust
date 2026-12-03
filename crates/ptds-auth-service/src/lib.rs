//! Finite authentication service: no health route and no formal health Store.
pub mod attempt;
pub mod config;
pub mod token;
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{ConnectInfo, State},
    http::{Request, Response, StatusCode},
    routing::any,
};
use ptds_app::{
    Error, Result,
    connect_contract::{AuthBinding, ProofEnvelope},
};
use serde_json::{Value, json};
use std::{net::SocketAddr, sync::Arc};
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};
use attempt::{Prepared, TokenWork};
fn now() -> Result<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| Error::new("SERVICE_CLOCK"))
}
fn response(status: StatusCode, v: Value) -> Response<Body> {
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .header("cache-control", "no-store")
        .body(Body::from(serde_json::to_vec(&v).unwrap_or_default()))
        .unwrap()
}
const VENDOR_CAPACITY: u32 = 4;

#[derive(Clone)]
pub struct HttpService {
    service: Arc<Mutex<attempt::Service>>,
    operation_bodies: Arc<Semaphore>,
    other_bodies: Arc<Semaphore>,
    controls: Arc<Semaphore>,
    vendor: Arc<Semaphore>,
}

impl HttpService {
    pub fn new(service: Arc<Mutex<attempt::Service>>) -> Self {
        Self {
            service,
            operation_bodies: Arc::new(Semaphore::new(8)),
            other_bodies: Arc::new(Semaphore::new(4)),
            controls: Arc::new(Semaphore::new(8)),
            vendor: Arc::new(Semaphore::new(VENDOR_CAPACITY as usize)),
        }
    }

    pub fn router(&self) -> Router {
        Router::new().fallback(any(route)).with_state(self.clone())
    }

    pub async fn finish_requests(&self) {
        // HTTP admission is already closed. Include vendor work whose caller disconnected.
        let _all = self.vendor.acquire_many(VENDOR_CAPACITY).await;
    }

    async fn deliver(&self, work: TokenWork, permit: OwnedSemaphorePermit) -> Result<Value> {
        let service = self.service.clone();
        tokio::spawn(async move {
            let _slot = permit;
            let reply = work.receive().await;
            let mut journal = service.lock().await;
            journal.finish_token(reply, now()?)
        }).await.map_err(|_| Error::new("DELIVERY_UNKNOWN"))?
    }

    async fn operation(&self, envelope: ProofEnvelope) -> Result<Value> {
        let is_control = matches!(envelope.request.operation.as_str(), "STATUS" | "CANCEL" | "ACK" | "REVOKE");
        if is_control {
            {
                let mut service = self.service.try_lock().map_err(|_| Error::new("SERVICE_BUSY"))?;
                service.verify_message(&envelope, now()?)?;
            }
            let _entry = self.controls.try_acquire().map_err(|_| Error::new("SERVICE_BUSY"))?;
            let mut service = self.service.lock().await;
            // Revalidate the original attempt and owner at the head of the FIFO.
            return match service.prepare_signed(envelope, now()?, false)? {
                Prepared::Immediate(value) => Ok(value),
                Prepared::Vendor(_) => Err(Error::new("AUTH_OPERATION")),
            };
        }
        let permit = if envelope.request.operation == "REFRESH" {
            self.vendor.clone().try_acquire_owned().ok()
        } else {
            None
        };
        let prepared = self.service.try_lock().map_err(|_| Error::new("SERVICE_BUSY"))?
            .prepare_signed(envelope, now()?, permit.is_some())?;
        match prepared {
            Prepared::Immediate(value) => Ok(value),
            Prepared::Vendor(work) => self.deliver(work, permit.ok_or_else(|| Error::new("SERVICE_BUSY"))?).await,
        }
    }

    async fn callback(&self, provider: &str, query: &str) -> Result<Value> {
        let url = reqwest::Url::parse(&format!("http://unused.invalid/?{query}"))
            .map_err(|_| Error::new("CALLBACK_FORMAT"))?;
        let fields: std::collections::BTreeMap<_,_> = url.query_pairs().into_owned().collect();
        if url.query_pairs().count() != fields.len() || !fields.contains_key("state")
            || fields.keys().any(|k| !matches!(k.as_str(), "state" | "code" | "scope" | "error"))
            || fields.contains_key("code") == fields.contains_key("error") {
            return Err(Error::new("CALLBACK_FORMAT"));
        }
        let (work, permit, language) = {
            let mut service = self.service.try_lock().map_err(|_| Error::new("SERVICE_BUSY"))?;
            let time = now()?;
            let language = service.state.attempts.values().find(|a|
                a.state == "PREPARED" && a.binding.provider == provider && a.oauth_state == fields["state"]
            ).and_then(|a| a.language);
            if fields.contains_key("error") {
                let declined = fields["error"] == "access_denied" && !fields.contains_key("scope");
                service.reject_callback(provider, &fields["state"], time, declined)?;
                return Ok(json!({"state":"CANCELLED","message":ptds_app::ui_locale::browser_text(language,"browser.cancel")}));
            }
            if let Some(scope) = fields.get("scope")
                && let Err(error) = service.callback_scope(provider, scope) {
                service.reject_callback(provider, &fields["state"], time, false)?;
                return Err(error);
            }
            let permit = self.vendor.clone().try_acquire_owned().map_err(|_| Error::new("SERVICE_BUSY"))?;
            (service.prepare_exchange(provider, &fields["state"], &fields["code"], time)?, permit, language)
        };
        self.deliver(work, permit).await?;
        Ok(json!({"state":"AUTHORIZATION_FINISHED","message":ptds_app::ui_locale::browser_text(language,"browser.done")}))
    }
}

pub fn router(service: attempt::Service) -> Router {
    router_shared(Arc::new(Mutex::new(service)))
}
pub fn router_shared(service: Arc<Mutex<attempt::Service>>) -> Router {
    HttpService::new(service).router()
}

async fn route(State(host): State<HttpService>, ConnectInfo(peer): ConnectInfo<SocketAddr>, req: Request<Body>) -> Response<Body> {
    if !peer.ip().is_loopback() {
        return response(StatusCode::FORBIDDEN, json!({"code":"LOCAL_TERMINATION_REQUIRED"}));
    }
    let path = req.uri().path().to_owned();
    #[cfg(feature="synthetic")]
    if std::env::var_os("PTDS_FIXTURE_ROUTE_COUNTS").is_some_and(|v|v=="1") {
        // Count fixed route categories only in the isolated service process.
        let category = match path.as_str() {
            "/v1/challenge" => "challenge",
            "/v1/operation" => "operation",
            "/callback/WHOOP" => "callback",
            p if p.starts_with("/developer/") || p.starts_with("/health/") => "health",
            _ => "other",
        };
        eprintln!("FIXTURE_ROUTE {category}");
    }

    let query = req.uri().query().unwrap_or_default().to_owned();
    let method = req.method().clone();
    let language = req.headers().get("accept-language").and_then(|v|v.to_str().ok())
        .and_then(ptds_app::ui_locale::Language::parse);
    let admissible = matches!((method.as_str(),path.as_str()),
        ("POST","/v1/operation" | "/v1/challenge") | ("GET","/callback/OURA" | "/callback/WHOOP"));
    if !admissible {
        let code = if path.starts_with("/callback/") { "CALLBACK_FORMAT" } else { "ROUTE_NOT_AVAILABLE" };
        return response(StatusCode::BAD_REQUEST,json!({"code":code}));
    }
    let slots = if path == "/v1/operation" { &host.operation_bodies } else { &host.other_bodies };
    let Ok(slot) = slots.try_acquire() else {
        return response(StatusCode::TOO_MANY_REQUESTS, json!({"code":"SERVICE_BUSY"}));
    };
    let body = match tokio::time::timeout(std::time::Duration::from_secs(5), to_bytes(req.into_body(), 65536)).await {
        Ok(Ok(bytes)) => zeroize::Zeroizing::new(bytes.to_vec()),
        _ => return response(StatusCode::PAYLOAD_TOO_LARGE, json!({"code":"REQUEST_LIMIT"})),
    };
    let result: Result<Value> = async {
        if path == "/v1/operation" && method == "POST" {
            let envelope = serde_json::from_value(ptds_app::canonical::parse(&body)?).map_err(|_| Error::new("AUTH_FORMAT"))?;
            drop(slot);
            return host.operation(envelope).await;
        }
        if path == "/v1/challenge" && method == "POST" {
            let binding: AuthBinding = serde_json::from_value(ptds_app::canonical::parse(&body)?).map_err(|_| Error::new("AUTH_FORMAT"))?;
            drop(slot);
            let mut service = host.service.try_lock().map_err(|_| Error::new("SERVICE_BUSY"))?;
            let result = service.challenge(binding, &peer.ip().to_string(), now()?)?;
            if let Some(attempt) = result["attempt"].as_str().and_then(|id|service.state.attempts.get_mut(id)) {
                attempt.language = language;
            }
            return Ok(result);
        }
        drop(slot);
        if let Some(provider) = path.strip_prefix("/callback/") {
            if method != "GET" || !body.is_empty() { return Err(Error::new("CALLBACK_FORMAT")); }
            return host.callback(provider, &query).await;
        }
        Err(Error::new("ROUTE_NOT_AVAILABLE"))
    }.await;
    match result {
        Ok(value) => response(StatusCode::OK, value),
        Err(e) => response(if e.code == "SERVICE_BUSY" { StatusCode::TOO_MANY_REQUESTS } else { StatusCode::BAD_REQUEST }, if path.starts_with("/callback/") { json!({"code":e.code,"message":ptds_app::ui_locale::browser_text(None,"browser.unknown")}) } else {json!({"code":e.code})}),
    }
}
