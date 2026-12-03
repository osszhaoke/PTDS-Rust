#![cfg(feature = "live-oura")]
use ptds_app::{
    Error, Result,
    ports::{Clock, Ids, Review, ReviewKind},
};
use ptds_cli::oura_callback::Callback;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{
    io::Write,
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};
fn call(query: &str) -> bool {
    let c = Callback::bind(0).unwrap();
    let redirect = c.redirect();
    let url = oauth2::url::Url::parse(&redirect).unwrap();
    let addr = format!("127.0.0.1:{}", url.port().unwrap());
    let a = addr.clone();
    let request = format!("GET /oauth/oura/callback?{query} HTTP/1.1\r\nHost: {addr}\r\n\r\n");
    let h = thread::spawn(move || {
        let mut s = TcpStream::connect(a).unwrap();
        s.write_all(request.as_bytes()).unwrap();
    });
    let r = c.receive(Duration::from_secs(1), &|| false);
    h.join().unwrap();
    assert!(TcpListener::bind(addr).is_ok());
    r.is_ok()
}
#[test]
fn complete_callback_and_duplicate_denied() {
    assert!(call("state=SYNTHETIC-state&code=SYNTHETIC-code"));
    assert!(!call("state=x&code=y&state=x"));
    assert!(!call("error=access_denied&state=x"));
    assert!(!call("code=x"));
}
#[test]
fn cancel_and_timeout_release_listener() {
    for cancel in [true, false] {
        let c = Callback::bind(0).unwrap();
        let u = oauth2::url::Url::parse(&c.redirect()).unwrap();
        let addr = format!("127.0.0.1:{}", u.port().unwrap());
        assert!(c.receive(Duration::from_millis(30), &|| cancel).is_err());
        assert!(TcpListener::bind(addr).is_ok());
    }
}
#[test]
fn unauthorized_browser_target_never_opens() {
    use ptds_cli::{
        oura_browser::{Browser, PlatformBrowser},
        oura_credentials::Secret,
    };
    assert!(
        PlatformBrowser
            .open(&Secret::new(b"https://invalid.example/".to_vec()).unwrap())
            .is_err()
    );
}
#[test]
fn secret_input_rejects_pipe_instead_of_plaintext_fallback() {
    use ptds_cli::oura_secure_input::{SecretInput, TerminalSecretInput};
    use std::io::IsTerminal;
    assert!(
        !std::io::stdin().is_terminal(),
        "registered test requires pipes"
    );
    assert!(TerminalSecretInput.read_secret().is_err());
}
#[test]
fn recovery_requires_two_equal_secrets_without_fallback() {
    use ptds_cli::{
        oura_credentials::Secret,
        oura_secure_input::{SecretInput, recovery_key},
    };
    struct Input(std::collections::VecDeque<Vec<u8>>);
    impl SecretInput for Input {
        fn read_secret(&mut self) -> Result<Secret> {
            Secret::new(self.0.pop_front().ok_or_else(|| Error::new("CANCELLED"))?)
        }
    }
    let first = b"SYNTHETIC recovery media 123456789".to_vec();
    let second = b"SYNTHETIC different media 123456789".to_vec();
    assert!(recovery_key(&mut Input([first.clone(), first.clone()].into())).is_ok());
    assert_eq!(
        recovery_key(&mut Input([first.clone(), second].into()))
            .unwrap_err()
            .code,
        "RECOVERY_SECRET_MISMATCH"
    );
    assert_eq!(
        recovery_key(&mut Input([first].into())).unwrap_err().code,
        "CANCELLED"
    );
}

struct TestIds(AtomicU64);
impl Ids for TestIds {
    fn next(&self) -> Result<String> {
        Ok(format!("{:032x}", self.0.fetch_add(1, Ordering::SeqCst)))
    }
}
struct TestClock(std::time::Instant);
impl Clock for TestClock {
    fn millis(&self) -> u64 {
        self.0.elapsed().as_millis() as u64
    }
    fn utc(&self) -> String {
        "2026-11-12T00:00:00Z".into()
    }
}
struct TestReview;
impl Review for TestReview {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Ok(ReviewKind::Engineering)
    }
}
#[derive(Default)]
struct TestVault(std::collections::BTreeMap<String, Vec<u8>>);
impl ptds_cli::oura_credentials::Vault for TestVault {
    fn load(&self, k: &str) -> Result<ptds_cli::oura_credentials::Secret> {
        ptds_cli::oura_credentials::Secret::new(
            self.0
                .get(k)
                .ok_or_else(|| Error::new("CREDENTIAL_MISSING"))?
                .clone(),
        )
    }
    fn save(&mut self, k: &str, s: &ptds_cli::oura_credentials::Secret) -> Result<()> {
        self.0.insert(k.into(), s.0.to_vec());
        Ok(())
    }
    fn erase(&mut self, k: &str) -> Result<()> {
        self.0.remove(k);
        Ok(())
    }
}
struct SyntheticBrowser;
impl ptds_cli::oura_browser::Browser for SyntheticBrowser {
    fn open(&mut self, secret: &ptds_cli::oura_credentials::Secret) -> Result<()> {
        let u = oauth2::url::Url::parse(std::str::from_utf8(&secret.0).unwrap()).unwrap();
        let q = u
            .query_pairs()
            .into_owned()
            .collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(q["scope"], "daily");
        assert_eq!(q["code_challenge_method"], "S256");
        let mut callback = oauth2::url::Url::parse(&q["redirect_uri"]).unwrap();
        callback
            .query_pairs_mut()
            .append_pair("state", &q["state"])
            .append_pair("code", "SYNTHETIC-code");
        let host = format!("127.0.0.1:{}", callback.port().unwrap());
        let mut s = TcpStream::connect(&host).unwrap();
        write!(
            s,
            "GET {}?{} HTTP/1.1\r\nHost: {}\r\n\r\n",
            callback.path(),
            callback.query().unwrap(),
            host
        )
        .unwrap();
        Ok(())
    }
}
#[test]
fn shared_flow_callback_http_permission_save_and_same_request() {
    use ptds_cli::{
        oura::{Binding, Client},
        oura_credentials::Secret,
        oura_flow::{Flow, authorize, sync_authorized},
        oura_live_http::LiveWire,
    };
    use ptds_sqlite::{HostStorageScope, encryption::DataKey};
    use std::io::Read;
    let scope = HostStorageScope::o3_synthetic(std::path::Path::new(
        "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/real-implement-20261113-r01",
    ))
    .unwrap();
    let path = scope
        .target("spaces", &format!("oauth-flow-{}", std::process::id()))
        .unwrap();
    let ids = TestIds(AtomicU64::new(u64::from(std::process::id()) << 32));
    let clock = TestClock(std::time::Instant::now());
    let key = DataKey::local(vec![81; 32]).unwrap();
    let mut flow = Flow::create(scope.clone(), &path, &key, &mut TestReview, &ids, &clock).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let server = thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/r02/oura-provider.json"
        ))
        .unwrap();
        let mut count = 0;
        while count < 3 {
            let (mut stream, _) = match listener.accept() {
                Ok(x) => x,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "owned HTTP fixture deadline"
                    );
                    thread::sleep(Duration::from_millis(5));
                    continue;
                }
                Err(_) => panic!("fixture accept"),
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut header = Vec::new();
            while !header.ends_with(b"\r\n\r\n") {
                let mut b = [0];
                stream.read_exact(&mut b).unwrap();
                header.push(b[0]);
                assert!(header.len() < 8192);
            }
            let h = String::from_utf8(header).unwrap();
            assert!(h.to_lowercase().contains("user-agent: ptds/0.7.0"));
            let len = h
                .lines()
                .find_map(|l| {
                    l.to_lowercase()
                        .strip_prefix("content-length: ")
                        .map(|n| n.parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            let mut body = vec![0; len];
            stream.read_exact(&mut body).unwrap();
            let response = if count == 0 {
                assert!(h.starts_with("POST /oauth/token "));
                r#"{"access_token":"SYNTHETIC-ACCESS","refresh_token":"SYNTHETIC-REFRESH","token_type":"bearer","expires_in":3600}"#.to_owned()
            } else {
                let collection = if h.starts_with("GET /v2/usercollection/daily_activity?") {
                    "daily_activity"
                } else {
                    assert!(h.starts_with("GET /v2/usercollection/sleep?"));
                    "sleep"
                };
                assert!(h.contains("Bearer SYNTHETIC-ACCESS"));
                fixture["pages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|p| p["collection"] == collection)
                    .unwrap()["raw"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            };
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",response.len(),response).unwrap();
            count += 1;
        }
        count
    });
    let callback = Callback::bind(0).unwrap();
    let redirect = callback.redirect();
    let client = Client {
        client_id: "SYNTHETIC-client".into(),
        secret: Secret::new(b"SYNTHETIC-secret".to_vec()).unwrap(),
        registered_redirect: redirect.clone(),
    };
    let binding = Binding {
        context: flow.session.context().unwrap().clone(),
        connection_id: ids.next().unwrap(),
        generation: "1".into(),
    };
    let request = ids.next().unwrap();
    let mut vault = TestVault::default();
    let wire = LiveWire::synthetic_loopback(endpoint).unwrap();
    let authorized = authorize(
        &mut flow,
        &client,
        callback,
        &binding,
        &request,
        &mut SyntheticBrowser,
        &mut vault,
        &wire,
        &clock,
        &|| false,
    )
    .unwrap();
    assert_eq!(authorized["state"], "PUBLISHED");
    assert_eq!(authorized["scope_evidence"], "REQUESTED_DAILY_RFC6749_5_1");
    assert_eq!(
        flow.store
            .page(&flow.session, 0, &clock.utc())
            .unwrap()
            .len(),
        0
    );
    let window = ptds_app::provider_api::Window {
        start_day: "2026-11-05".into(),
        end_day: "2026-11-11".into(),
        last_completed_vendor_day: "2026-11-11".into(),
    };
    flow.allow(
        &binding.connection_id,
        "1",
        window,
        &mut TestReview,
        &ids,
        &clock,
    )
    .unwrap();
    let saved =
        sync_authorized(&mut flow, &binding, &vault, &wire, &ids, &clock, &|| false).unwrap();
    assert_eq!(saved["state"], "COMMITTED");
    assert_eq!(flow.query(&clock).unwrap(), saved);
    assert_eq!(server.join().unwrap(), 3);
    assert!(TcpListener::bind(endpoint).is_ok());
    let u = oauth2::url::Url::parse(&redirect).unwrap();
    assert!(TcpListener::bind(("127.0.0.1", u.port().unwrap())).is_ok());
    flow.close().unwrap();
    let mut reopened = Flow::open(scope, &path, &key, &ids).unwrap();
    assert_eq!(reopened.query(&clock).unwrap(), saved);
    assert_eq!(reopened.status()["state"], "NO_LOCAL_PERMISSION");
    reopened.close().unwrap();
}

#[test]
fn callback_malformed_headers_and_occupied_port_fail_closed() {
    for kind in [
        "method",
        "path",
        "host",
        "duplicate-host",
        "body",
        "oversize",
    ] {
        let c = Callback::bind(0).unwrap();
        let u = oauth2::url::Url::parse(&c.redirect()).unwrap();
        let addr = format!("127.0.0.1:{}", u.port().unwrap());
        assert!(Callback::bind(u.port().unwrap()).is_err());
        let mut request = format!(
            "GET /oauth/oura/callback?state=SYNTHETIC-s&code=SYNTHETIC-c HTTP/1.1\r\nHost: {addr}\r\n"
        );
        match kind {
            "method" => request = request.replacen("GET", "POST", 1),
            "path" => request = request.replacen("/oauth/oura/callback", "/wrong", 1),
            "host" => request = request.replace(&format!("Host: {addr}"), "Host: invalid.example"),
            "duplicate-host" => request.push_str(&format!("Host: {addr}\r\n")),
            "body" => request.push_str("Content-Length: 0\r\n"),
            "oversize" => request.push_str(&format!("X: {}\r\n", "a".repeat(9000))),
            _ => unreachable!(),
        };
        request.push_str("\r\n");
        let a = addr.clone();
        let h = thread::spawn(move || {
            let mut s = TcpStream::connect(a).unwrap();
            s.set_write_timeout(Some(Duration::from_secs(1))).unwrap();
            let _ = s.write_all(request.as_bytes());
        });
        assert!(c.receive(Duration::from_secs(2), &|| false).is_err());
        h.join().unwrap();
        assert!(TcpListener::bind(addr).is_ok());
    }
}
#[test]
fn connected_idle_callback_cancels_and_releases_owned_socket() {
    let c = Callback::bind(0).unwrap();
    let u = oauth2::url::Url::parse(&c.redirect()).unwrap();
    let addr = format!("127.0.0.1:{}", u.port().unwrap());
    let peer = TcpStream::connect(&addr).unwrap();
    let start = std::time::Instant::now();
    let r = c.receive(Duration::from_secs(1), &|| {
        start.elapsed() > Duration::from_millis(40)
    });
    assert_eq!(r.err().unwrap().code, "CANCELLED");
    assert!(start.elapsed() < Duration::from_secs(2));
    drop(peer);
    assert!(TcpListener::bind(addr).is_ok());
}

fn fix_scope(label: &str) -> (ptds_sqlite::HostStorageScope, std::path::PathBuf) {
    let root = std::path::Path::new(
        "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/real-implement-20261113-r01",
    );
    for p in ["spaces", "backups", "exports"] {
        std::fs::create_dir_all(root.join(p)).unwrap();
    }
    let scope = ptds_sqlite::HostStorageScope::o3_synthetic(root).unwrap();
    let target = scope
        .target(
            "spaces",
            &format!(
                "key-{}-{}-{label}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ),
        )
        .unwrap();
    (scope, target)
}
#[test]
fn fix_create_cancel_then_same_name_confirm_and_reopen() {
    use ptds_cli::{oura_credentials::local_data_key, oura_flow::Flow};
    struct No;
    impl Review for No {
        fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
            Err(Error::new("CANCELLED"))
        }
    }
    let (scope, p) = fix_scope("cancel");
    let mut vault = TestVault::default();
    let ids = TestIds(AtomicU64::new(10000));
    let c = TestClock(std::time::Instant::now());
    assert_eq!(
        Flow::create_with_vault(scope.clone(), &p, &mut vault, &mut No, &ids, &c)
            .err()
            .unwrap()
            .code,
        "CANCELLED"
    );
    assert!(vault.0.is_empty());
    assert!(!p.exists());
    Flow::create_with_vault(scope.clone(), &p, &mut vault, &mut TestReview, &ids, &c)
        .unwrap()
        .close()
        .unwrap();
    let before = vault.0.clone();
    let key = local_data_key(&mut vault, &p, false).unwrap();
    Flow::open(scope.clone(), &p, &key, &ids)
        .unwrap()
        .close()
        .unwrap();
    assert!(Flow::create_with_vault(scope, &p, &mut vault, &mut TestReview, &ids, &c).is_err());
    assert_eq!(before, vault.0);
}
#[test]
fn fix_owned_key_lifecycle_not_error_code_cleanup() {
    use ptds_cli::oura_credentials::{DataKeyAttempt, namespace};
    for mode in [
        "preflight",
        "cancel",
        "partial",
        "unknown",
        "existing",
        "twice",
    ] {
        let (scope, target) = fix_scope(mode);
        let mut vault = TestVault::default();
        let slot = namespace(target.to_str().unwrap(), "LOCAL_SPACE", "DATA_KEY");
        if mode == "existing" {
            vault.0.insert(slot.clone(), vec![42; 32]);
        }
        let mut attempt = DataKeyAttempt::new(&mut vault, &scope, &target).unwrap();
        if mode == "preflight" {
            assert!(
                attempt
                    .finish::<()>(Err(Error::new("STORAGE_CORRUPT")))
                    .is_err()
            );
        } else if mode == "existing" {
            assert_eq!(
                attempt.supply().unwrap_err().code,
                "CREDENTIAL_ALREADY_EXISTS"
            );
        } else {
            attempt.supply().unwrap();
            if mode == "twice" {
                assert_eq!(
                    attempt.supply().unwrap_err().code,
                    "KEY_SUPPLIER_ALREADY_USED"
                );
            }
            if mode == "partial" {
                std::fs::create_dir(&target).unwrap();
                std::fs::write(target.join("CREATE_INCOMPLETE"), b"").unwrap();
            }
            assert!(
                attempt
                    .finish::<()>(Err(Error::new(if mode == "unknown" {
                        "UNKNOWN"
                    } else {
                        "CANCELLED"
                    })))
                    .is_err()
            );
        }
        drop(attempt);
        assert_eq!(
            vault.0.contains_key(&slot),
            ["partial", "unknown", "existing"].contains(&mode),
            "{mode}"
        );
        if mode == "existing" {
            assert_eq!(vault.0[&slot], vec![42; 32]);
        }
        if mode == "cancel" {
            let mut retry = DataKeyAttempt::new(&mut vault, &scope, &target).unwrap();
            retry.supply().unwrap();
            retry
                .finish::<()>(Err(Error::new("CANCELLED")))
                .unwrap_err();
        }
    }
}
#[test]
fn fix_key_unknown_save_readback_and_cleanup_preserve_uncertainty() {
    use ptds_cli::oura_credentials::{DataKeyAttempt, Secret, Vault};
    struct V {
        inner: TestVault,
        mode: &'static str,
        saved: bool,
        erases: usize,
    }
    impl Vault for V {
        fn load(&self, k: &str) -> Result<Secret> {
            if self.saved && self.mode == "read" {
                return Err(Error::new("CREDENTIAL_STORE_UNAVAILABLE"));
            }
            self.inner.load(k)
        }
        fn save(&mut self, k: &str, s: &Secret) -> Result<()> {
            self.inner.save(k, s)?;
            self.saved = true;
            if self.mode == "save" {
                Err(Error::new("CREDENTIAL_SAVE_UNKNOWN"))
            } else {
                Ok(())
            }
        }
        fn erase(&mut self, k: &str) -> Result<()> {
            self.erases += 1;
            if self.mode == "erase" {
                Err(Error::new("CREDENTIAL_ERASE_UNKNOWN"))
            } else {
                self.inner.erase(k)
            }
        }
    }
    for mode in ["save", "read", "erase"] {
        let (scope, target) = fix_scope(mode);
        let mut v = V {
            inner: TestVault::default(),
            mode,
            saved: false,
            erases: 0,
        };
        let mut attempt = DataKeyAttempt::new(&mut v, &scope, &target).unwrap();
        let result = attempt.supply().map(|_| ());
        if mode == "erase" {
            result.unwrap();
            assert_eq!(
                attempt
                    .finish::<()>(Err(Error::new("CANCELLED")))
                    .unwrap_err()
                    .code,
                "CREDENTIAL_RELEASE_UNKNOWN"
            );
        } else {
            assert!(result.is_err());
            assert!(attempt.finish(result).is_err());
        }
        drop(attempt);
        assert!(!target.exists());
        assert_eq!(v.inner.0.len(), 1);
        assert_eq!(v.erases, if mode == "erase" { 1 } else { 0 });
    }
}
