//! Process-owned localhost double. All identities, credentials and records below
//! are generated examples; this module is absent from the production host.
use super::{http::Profile, *};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

pub struct Server {
    pub profile: Profile,
    port: u16,
    counts: Arc<[std::sync::atomic::AtomicUsize;2]>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
pub fn login() -> Result<Secret> {
    Secret::new(br#"["fixture@example.invalid","fixture-password"]"#.to_vec())
}
enum DeviceScenario {
    Available,
    InstallationKey,
    DeniedAfterDiscovery,
    ReauthenticationDenied { during_discovery: bool },
    DeniedAtDiscovery {
        available_sibling: bool,
        body: Value,
    },
}
impl Server {
    pub fn counts(&self) -> [usize;2] { [self.counts[0].load(Ordering::Acquire), self.counts[1].load(Ordering::Acquire)] }
    pub fn start() -> Result<Self> {
        Self::serve(DeviceScenario::Available)
    }
    #[cfg(test)]
    pub(super) fn installation_key() -> Result<Self> { Self::serve(DeviceScenario::InstallationKey) }
    pub fn with_limited_device() -> Result<Self> {
        Self::serve(DeviceScenario::DeniedAfterDiscovery)
    }
    pub fn with_reauthentication_denial(during_discovery: bool) -> Result<Self> {
        Self::serve(DeviceScenario::ReauthenticationDenied { during_discovery })
    }
    pub fn with_discovery_denial(available_sibling: bool, body: Value) -> Result<Self> {
        Self::serve(DeviceScenario::DeniedAtDiscovery {
            available_sibling,
            body,
        })
    }
    fn serve(devices: DeviceScenario) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|_| Error::new("EIGHT_FIXTURE_UNAVAILABLE"))?;
        let port = listener
            .local_addr()
            .map_err(|_| Error::new("EIGHT_FIXTURE_UNAVAILABLE"))?
            .port();
        let stop = Arc::new(AtomicBool::new(false));
        let counts=Arc::new([0.into(),0.into()]);
        let observed=Arc::clone(&counts);
        let closing = Arc::clone(&stop);
        let worker = thread::spawn(move || {
            let mut restricted_reads = 0;
            for stream in listener.incoming() {
                if closing.load(Ordering::Acquire) {
                    break;
                }
                let Ok(stream) = stream else {
                    break;
                };
                let _ = request(stream, &devices, &mut restricted_reads, &observed);
            }
        });
        Ok(Self {
            profile: Profile::fixture(port),
            port,
            counts,
            stop,
            worker: Some(worker),
        })
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn request(
    mut stream: TcpStream,
    scenario: &DeviceScenario,
    restricted_reads: &mut usize,
    counts: &[std::sync::atomic::AtomicUsize;2],
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut read = BufReader::new((&stream).take(16384));
    let mut first = String::new();
    read.read_line(&mut first)?;
    let mut headers = String::new();
    let mut length = 0;
    let mut token = false;
    loop {
        headers.clear();
        if read.read_line(&mut headers)? == 0 {
            return Ok(());
        }
        if headers == "\r\n" {
            break;
        }
        if let Some((key, val)) = headers.trim_end().split_once(':') {
            if key.eq_ignore_ascii_case("content-length") {
                length = val.trim().parse::<usize>().unwrap_or(usize::MAX);
            }
            if key.eq_ignore_ascii_case("authorization") {
                token = val.trim() == "Bearer ptds-rehearsal-token";
            }
        }
    }
    if length > 8192 {
        return Ok(());
    }
    let mut body = vec![0; length];
    read.read_exact(&mut body)?;
    let request: Vec<_> = first.split_whitespace().collect();
    if request.len() != 3 {
        return Ok(());
    }
    if request[0]=="POST" {counts[0].fetch_add(1,Ordering::Relaxed);} else if request[0]=="GET" {counts[1].fetch_add(1,Ordering::Relaxed);}
    // Parse a relative request target against our own origin; no outbound connection occurs.
    let (status, value) = if request[0] == "POST" && request[1] == "/v1/tokens" {
        let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        if matches!(scenario,DeviceScenario::ReauthenticationDenied { .. }) && *restricted_reads > 0 {
            (403, json!({"error":"access_denied"}))
        } else if matches!(scenario,DeviceScenario::InstallationKey) && v["client_secret"]!="synthetic-installation-only" {
            (400,json!({"error":"invalid_client"}))
        } else if v["client_id"] != "ptds-local-fixture" {
            (400, json!({"error":"invalid_client"}))
        } else if v["username"] != "fixture@example.invalid" || v["password"] != "fixture-password"
        {
            (400, json!({"error":"invalid_grant"}))
        } else if v["grant_type"] != "password" {
            (400, json!({"error":"unsupported_grant_type"}))
        } else {
            (
                200,
                json!({"userId":"exercise-owner","access_token":"ptds-rehearsal-token"}),
            )
        }
    } else if !token {
        (401, json!({"error":"invalid_token"}))
    } else if request[0] != "GET" {
        (405, Value::Null)
    } else if request[1] == "/v1/users/me" {
        let devices = match scenario {
            DeviceScenario::Available | DeviceScenario::InstallationKey => vec!["exercise-pod"],
            DeviceScenario::DeniedAtDiscovery {
                available_sibling: false,
                ..
            } => vec!["exercise-a-limited"],
            _ => vec!["exercise-a-limited", "exercise-pod"],
        };
        (
            200,
            json!({"userId":"exercise-owner","timezone":"Etc/UTC","devices":devices}),
        )
    } else if request[1].starts_with("/v1/devices/exercise-a-limited?") {
        *restricted_reads += 1;
        match scenario {
            DeviceScenario::DeniedAtDiscovery { body, .. } => {
                let url =
                    oauth2::url::Url::parse(&format!("http://localhost{}", request[1])).unwrap();
                if url
                    .query_pairs()
                    .any(|(k, v)| k == "filter" && v == "leftUserId,rightUserId")
                {
                    (403, body.clone())
                } else {
                    (500, json!({"code":"UNCONFIRMED_DEVICE_WAS_QUERIED"}))
                }
            }
            DeviceScenario::ReauthenticationDenied { during_discovery: true } => (401,json!({"error":"invalid_token"})),
            DeviceScenario::ReauthenticationDenied { during_discovery: false } if *restricted_reads > 1 => (401,json!({"error":"invalid_token"})),
            DeviceScenario::ReauthenticationDenied { during_discovery: false } => (
                200, json!({"deviceId":"exercise-a-limited","leftUserId":"exercise-owner"}),
            ),
            DeviceScenario::DeniedAfterDiscovery if *restricted_reads == 1 => (
                200,
                json!({"deviceId":"exercise-a-limited","leftUserId":"exercise-owner"}),
            ),
            DeviceScenario::DeniedAfterDiscovery => (403, json!({"error":"insufficient_scope"})),
            DeviceScenario::Available | DeviceScenario::InstallationKey => (404, Value::Null),
        }
    } else if request[1].starts_with("/v1/devices/exercise-pod?") {
        (
            200,
            json!({"deviceId":"exercise-pod","leftUserId":"exercise-owner","rightUserId":"exercise-partner","rightHeatingLevel":99,"leftHeatingLevel":0,"leftTargetHeatingLevel":2}),
        )
    } else if request[1].starts_with("/v1/users/exercise-owner/trends?") {
        let url = oauth2::url::Url::parse(&format!("http://localhost{}", request[1])).unwrap();
        let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
        let start = params
            .get("from")
            .and_then(|s| ptds_app::provider_api::date(s).ok());
        let end = params
            .get("to")
            .and_then(|s| ptds_app::provider_api::date(s).ok());
        if let Some((a, b)) = start.zip(end).filter(|(a, b)| (*b - *a).whole_days() == 6) {
            let d = b.previous_day().unwrap().to_string();
            (
                200,
                json!({"userId":"exercise-owner","days":[{"day":b.to_string(),"sessions":[]},{"day":a.to_string(),"sessions":[]},
                {"day":d,"fixtureExtra":{"values":[0,false,null,{},[],{"unit":"ms","v":1.25}],"label":"field-test"},
                "sleepQualityScore":{"hrv":{"current":38},"respiratoryRate":{"current":15}},
                "sessions":[{"id":format!("exercise-{d}"),"processing":false,"timeseries":{"heartRate":[[format!("{d}T01:00:00Z"),59],[format!("{d}T01:01:00Z"),59]],
                "tempBedC":[[format!("{d}T01:00:00Z"),30.5]]}}]}]}),
            )
        } else {
            (400, json!({"error":"invalid_request"}))
        }
    } else {
        (404, Value::Null)
    };
    let bytes = serde_json::to_vec(&value)?;
    write!(
        stream,
        "HTTP/1.1 {status} Fixture\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        bytes.len()
    )?;
    stream.write_all(&bytes)
}
