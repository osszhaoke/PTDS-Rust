use ptds_app::connect_contract::{AuthBinding, InstallationKey, ProofRequest};
use ptds_auth_service::{attempt::Service, config::Config};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
fn root(name: &str) -> PathBuf {
    let p = PathBuf::from(std::env::var("PTDS_CONNECT_TEST_ROOT").unwrap()).join(name);
    std::fs::create_dir(&p).unwrap();
    p
}
fn config(vendor: &str) -> Config {
    Config {
        oura_client_id: String::new(),
        whoop_client_id: String::new(),
        format: "PTDS-AUTH-SYNTHETIC/1".into(),
        listen: "127.0.0.1:31001".into(),
        origin: "http://127.0.0.1:31001".into(),
        vendor_origin: vendor.into(),
        app_id: "ptds.connect.synthetic".into(),
        app_version: "1".into(),
        oura_client_secret: "SYNTHETIC-SECRET-O".into(),
        whoop_client_secret: "SYNTHETIC-SECRET-W".into(),
    }
}
fn binding(key: &InstallationKey) -> AuthBinding {
    AuthBinding {
        provider: "OURA".into(),
        app_id: "ptds.connect.synthetic".into(),
        app_version: "1".into(),
        installation_key: key.public(),
        space: "01".repeat(16),
        principal: "02".repeat(16),
        branch: "03".repeat(16),
        connection: "04".repeat(16),
        generation: "1".into(),
        local_request: "05".repeat(16),
    }
}
fn sign(
    key: &InstallationKey,
    b: &AuthBinding,
    c: &Value,
    op: &str,
    body: Value,
) -> ptds_app::connect_contract::ProofEnvelope {
    key.sign(ProofRequest {
        operation: op.into(),
        attempt: c["attempt"].as_str().unwrap().into(),
        nonce: c["nonce"].as_str().unwrap().into(),
        binding: b.clone(),
        body,
    })
    .unwrap()
}
fn vendor(replies: Vec<Option<Value>>) -> (String, Arc<AtomicUsize>, std::thread::JoinHandle<()>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", l.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    let thread = std::thread::spawn(move || {
        for reply in replies {
            let (mut s, _) = l.accept().unwrap();
            s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut data = Vec::new();
            let mut b = [0; 1024];
            loop {
                let n = s.read(&mut b).unwrap();
                assert_ne!(n, 0);
                data.extend_from_slice(&b[..n]);
                if let Some(i) = data.windows(4).position(|x| x == b"\r\n\r\n") {
                    let header = std::str::from_utf8(&data[..i]).unwrap();
                    let length = header
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix("content-length: ")
                                .map(|v| v.parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    if data.len() >= i + 4 + length {
                        assert!(
                            header.starts_with("POST /oauth/OURA/token ")
                                || header.starts_with("POST /oauth/WHOOP/token ")
                        );
                        assert!(header.to_lowercase().contains("authorization: basic "));
                        break;
                    }
                }
            }
            seen.fetch_add(1, Ordering::SeqCst);
            if let Some(reply) = reply {
                let bytes = serde_json::to_vec(&reply).unwrap();
                write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",bytes.len()).unwrap();
                s.write_all(&bytes).unwrap();
            }
        }
    });
    (addr, count, thread)
}
fn token() -> Value {
    json!({"access_token":"SYNTHETIC-ACCESS-SENTINEL","refresh_token":"SYNTHETIC-REFRESH-SENTINEL","token_type":"Bearer","scope":"daily","expires_in":3600})
}
async fn start(
    s: &mut Service,
    k: &InstallationKey,
    b: &AuthBinding,
    c: &Value,
    now: u64,
) -> String {
    let v = s
        .signed(sign(k, b, c, "START", json!({})), now)
        .await
        .unwrap();
    let u = reqwest::Url::parse(v["authorize_url"].as_str().unwrap()).unwrap();
    let q = u
        .query_pairs()
        .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(q["scope"], "daily");
    assert_eq!(q["code_challenge_method"], "S256");
    q["state"].to_string()
}
#[tokio::test(flavor = "current_thread")]
async fn exchange_ack_refresh_and_restart_are_bound() {
    let (v, calls, thread) = vendor(vec![Some(token()), Some(token())]);
    let r = root("exchange");
    let raw = InstallationKey::generate().unwrap();
    let k = InstallationKey::restore(&raw).unwrap();
    let b = binding(&k);
    let mut s = Service::open(config(&v), &r, &[8; 32]).unwrap();
    let c = s.challenge(b.clone(), "owner", 100).unwrap();
    let mut bad = sign(&k, &b, &c, "START", json!({}));
    bad.signature = "00".repeat(64);
    assert_eq!(
        s.signed(bad, 100).await.unwrap_err().code,
        "INSTALLATION_PROOF"
    );
    let state = start(&mut s, &k, &b, &c, 100).await;
    assert!(
        s.callback("WHOOP", &state, "SYNTHETIC-CODE", 101)
            .await
            .is_err()
    );
    s.callback("OURA", &state, "SYNTHETIC-CODE", 101)
        .await
        .unwrap();
    assert!(
        s.callback("OURA", &state, "SYNTHETIC-CODE", 101)
            .await
            .is_err()
    );
    let got = s
        .signed(sign(&k, &b, &c, "STATUS", json!({})), 102)
        .await
        .unwrap();
    assert_eq!(got["state"], "DELIVERY_READY");
    assert_eq!(got["token"]["access_token"], "SYNTHETIC-ACCESS-SENTINEL");
    let encrypted = std::fs::read(r.join("attempts.aead")).unwrap();
    let needle = b"SYNTHETIC-ACCESS-SENTINEL";
    assert!(!encrypted.windows(needle.len()).any(|w| w == needle));
    for _ in 0..2 {
        let ack = s
            .signed(
                sign(
                    &k,
                    &b,
                    &c,
                    "ACK",
                    json!({"delivery_digest":got["delivery_digest"]}),
                ),
                103,
            )
            .await
            .unwrap();
        assert_eq!(ack["state"], "ACKED");
    }
    drop(s);
    let mut s = Service::open(config(&v), &r, &[8; 32]).unwrap();
    let old = s
        .signed(sign(&k, &b, &c, "STATUS", json!({})), 104)
        .await
        .unwrap();
    assert_eq!(old["state"], "ACKED");
    assert!(old["token"].is_null());
    let mut b2 = b.clone();
    b2.generation = "2".into();
    b2.local_request = "06".repeat(16);
    b2.branch = "07".repeat(16);
    let bad_c = s.challenge(b2.clone(), "owner", 105).unwrap();
    assert_eq!(
        s.signed(
            sign(
                &k,
                &b2,
                &bad_c,
                "REFRESH",
                json!({"refresh_token":"SYNTHETIC-REFRESH-SENTINEL"})
            ),
            105
        )
        .await
        .unwrap_err()
        .code,
        "REFRESH_OWNER"
    );
    s.signed(sign(&k, &b2, &bad_c, "CANCEL", json!({})), 106)
        .await
        .unwrap();
    b2.branch = b.branch.clone();
    let next = s.challenge(b2.clone(), "owner", 107).unwrap();
    for _ in 0..2 {
        let result = s
            .signed(
                sign(
                    &k,
                    &b2,
                    &next,
                    "REFRESH",
                    json!({"refresh_token":"SYNTHETIC-REFRESH-SENTINEL"}),
                ),
                108,
            )
            .await
            .unwrap();
        assert_eq!(result["state"], "DELIVERY_READY");
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    thread.join().unwrap();
}
#[tokio::test(flavor = "current_thread")]
async fn consumed_response_loss_does_not_retry_and_cancel_expiry_reject() {
    let (v, calls, thread) = vendor(vec![None]);
    let r = root("unknown");
    let k = InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
    let b = binding(&k);
    let mut s = Service::open(config(&v), &r, &[9; 32]).unwrap();
    let c = s.challenge(b.clone(), "owner", 100).unwrap();
    let state = start(&mut s, &k, &b, &c, 100).await;
    s.callback("OURA", &state, "SYNTHETIC-CODE", 101)
        .await
        .unwrap();
    let status = s
        .signed(sign(&k, &b, &c, "STATUS", json!({})), 102)
        .await
        .unwrap();
    assert_eq!(status["state"], "DELIVERY_UNKNOWN");
    assert!(status["token"].is_null());
    drop(s);
    let mut s = Service::open(config(&v), &r, &[9; 32]).unwrap();
    assert!(
        s.callback("OURA", &state, "SYNTHETIC-CODE", 103)
            .await
            .is_err()
    );
    assert_eq!(
        s.signed(sign(&k, &b, &c, "STATUS", json!({})), 104)
            .await
            .unwrap()["state"],
        "DELIVERY_UNKNOWN"
    );
    let c2 = s.challenge(b.clone(), "owner", 105).unwrap();
    s.signed(sign(&k, &b, &c2, "CANCEL", json!({})), 106)
        .await
        .unwrap();
    assert!(
        s.signed(sign(&k, &b, &c2, "START", json!({})), 106)
            .await
            .is_err()
    );
    let c3 = s.challenge(b.clone(), "owner", 107).unwrap();
    assert!(
        s.signed(sign(&k, &b, &c3, "START", json!({})), 407)
            .await
            .is_err()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    thread.join().unwrap();
}
#[tokio::test(flavor = "current_thread")]
async fn stale_cache_scope_revoke_and_foreign_installation_are_rejected() {
    let (v, calls, t) = vendor(vec![Some(token())]);
    let r = root("isolation");
    let k = InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
    let b = binding(&k);
    let mut s = Service::open(config(&v), &r, &[6; 32]).unwrap();
    let c = s.challenge(b.clone(), "one", 100).unwrap();
    let state = start(&mut s, &k, &b, &c, 100).await;
    s.callback("OURA", &state, "SYNTHETIC-CODE", 101)
        .await
        .unwrap();
    let other = InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
    let mut foreign = b.clone();
    foreign.installation_key = other.public();
    let fc = s.challenge(foreign.clone(), "two", 102).unwrap();
    assert_eq!(
        s.signed(sign(&other, &foreign, &fc, "REVOKE", json!({})), 103)
            .await
            .unwrap_err()
            .code,
        "REFRESH_OWNER"
    );
    s.signed(sign(&other, &foreign, &fc, "CANCEL", json!({})), 104)
        .await
        .unwrap();
    let expired = s
        .signed(sign(&k, &b, &c, "STATUS", json!({})), 701)
        .await
        .unwrap();
    assert_eq!(expired["state"], "EXPIRED");
    assert!(expired["token"].is_null());
    let mut wrong = b.clone();
    wrong.generation = "2".into();
    let wc = s.challenge(wrong.clone(), "one", 702).unwrap();
    assert_eq!(
        s.signed(
            sign(
                &k,
                &wrong,
                &wc,
                "REFRESH",
                json!({"refresh_token":"SYNTHETIC-OTHER-CONNECTION"})
            ),
            703
        )
        .await
        .unwrap_err()
        .code,
        "REFRESH_OWNER"
    );
    s.signed(sign(&k, &wrong, &wc, "REVOKE", json!({})), 704)
        .await
        .unwrap();
    assert!(s.state.connections[&b.connection].revoked);
    assert!(
        s.signed(sign(&k, &b, &c, "STATUS", json!({})), 86501)
            .await
            .is_err()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    t.join().unwrap();
}
#[tokio::test(flavor = "current_thread")]
async fn startup_inflight_is_unknown_and_rate_capacity_are_bounded() {
    let r = root("inflight");
    let v = "http://127.0.0.1:31002";
    let k = InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
    let b = binding(&k);
    let mut s = Service::open(config(v), &r, &[5; 32]).unwrap();
    let c = s.challenge(b.clone(), "one", 100).unwrap();
    s.state
        .attempts
        .get_mut(c["attempt"].as_str().unwrap())
        .unwrap()
        .state = "EXCHANGING".into();
    let state = std::mem::take(&mut s.state);
    drop(s);
    let journal = ptds_auth_service::token::Journal::open(&r, &[5; 32]).unwrap();
    journal.save(&state).unwrap();
    drop(journal);
    let mut s = Service::open(config(v), &r, &[5; 32]).unwrap();
    assert_eq!(
        s.signed(sign(&k, &b, &c, "STATUS", json!({})), 101)
            .await
            .unwrap()["state"],
        "DELIVERY_UNKNOWN"
    );
    for n in 0..9 {
        let mut b = b.clone();
        b.local_request = format!("{n:032x}");
        let x = s.challenge(b.clone(), "one", 102).unwrap();
        s.signed(sign(&k, &b, &x, "CANCEL", json!({})), 103)
            .await
            .unwrap();
    }
    assert_eq!(
        s.challenge(b.clone(), "one", 104).unwrap_err().code,
        "AUTH_RATE_LIMIT"
    );
    let c2 = s.challenge(b.clone(), "one", 200).unwrap();
    assert_eq!(
        s.challenge(b.clone(), "one", 201).unwrap_err().code,
        "AUTH_CAPACITY"
    );
    s.signed(sign(&k, &b, &c2, "CANCEL", json!({})), 202)
        .await
        .unwrap();
    let mut bad = b.clone();
    bad.app_version = "2".into();
    assert!(s.challenge(bad, "one", 203).is_err());
}
#[test]
fn journal_owner_ciphertext_and_target_link_rejection() {
    let r = root("journal");
    let j = ptds_auth_service::token::Journal::open(&r, &[4; 32]).unwrap();
    assert!(ptds_auth_service::token::Journal::open(&r, &[4; 32]).is_err());
    j.save(&json!({"synthetic":"SYNTHETIC-JOURNAL"})).unwrap();
    drop(j);
    assert!(
        ptds_auth_service::token::Journal::open(&r, &[3; 32])
            .unwrap()
            .load()
            .is_err()
    );
    #[cfg(unix)]
    {
        let link = root("link");
        std::os::unix::fs::symlink(r.join("owner.lock"), link.join("owner.lock")).unwrap();
        assert!(ptds_auth_service::token::Journal::open(&link, &[4; 32]).is_err());
    }
}

#[tokio::test(flavor = "current_thread")]
async fn whoop_explicit_reauthorization_checks_authoritative_subject_and_idle_expiry() {
    let mut good = token();
    good["scope"] = json!("offline read:sleep");
    good["subject"] = json!("SYNTHETIC-SUBJECT-A");
    let mut bad = good.clone();
    bad["subject"] = json!("SYNTHETIC-SUBJECT-B");
    let (v, calls, t) = vendor(vec![Some(good.clone()), Some(good), Some(bad)]);
    let r = root("whoop-subject");
    let k = InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
    let mut b = binding(&k);
    b.provider = "WHOOP".into();
    let mut s = Service::open(config(&v), &r, &[2; 32]).unwrap();
    for generation in 1..=3 {
        b.generation = generation.to_string();
        b.local_request = format!("{generation:032x}");
        let c = s
            .challenge(b.clone(), "whoop-owner", 100 + generation)
            .unwrap();
        let op = if generation == 1 {
            "START"
        } else {
            "REAUTHORIZE"
        };
        let ready = s
            .signed(sign(&k, &b, &c, op, json!({})), 100 + generation)
            .await
            .unwrap();
        let u = reqwest::Url::parse(ready["authorize_url"].as_str().unwrap()).unwrap();
        let fields = u
            .query_pairs()
            .collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(fields["scope"], "offline read:sleep");
        s.callback(
            "WHOOP",
            &fields["state"],
            "SYNTHETIC-CODE",
            101 + generation,
        )
        .await
        .unwrap();
        let status = s
            .signed(sign(&k, &b, &c, "STATUS", json!({})), 102 + generation)
            .await
            .unwrap();
        if generation < 3 {
            assert_eq!(status["state"], "DELIVERY_READY");
            s.signed(
                sign(
                    &k,
                    &b,
                    &c,
                    "ACK",
                    json!({"delivery_digest":status["delivery_digest"]}),
                ),
                103 + generation,
            )
            .await
            .unwrap();
        } else {
            assert_eq!(status["state"], "DELIVERY_UNKNOWN");
            assert!(status["token"].is_null());
        }
    }
    assert_eq!(s.state.connections[&b.connection].active_generation, 2);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    t.join().unwrap();
    s.maintain(200).unwrap();
    let before = std::fs::read(r.join("attempts.aead")).unwrap();
    s.maintain(201).unwrap();
    assert_eq!(before, std::fs::read(r.join("attempts.aead")).unwrap());
}

// Independent D048 cross-attempt revocation probes. All tokens are fictional.
fn audit_vendor() -> (
    String,
    Arc<AtomicUsize>,
    Arc<std::sync::atomic::AtomicBool>,
    std::thread::JoinHandle<()>,
) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ending = stop.clone();
    let t = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !ending.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            let (mut s, _) = match l.accept() {
                Ok(v) => v,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    continue;
                }
                Err(e) => panic!("{e}"),
            };
            // Darwin may inherit O_NONBLOCK from the polling listener.
            // Each accepted fixture connection is bounded blocking I/O.
            s.set_nonblocking(false).unwrap();
            s.set_read_timeout(Some(std::time::Duration::from_secs(2)))
                .unwrap();
            let mut data = Vec::new();
            let mut b = [0; 2048];
            loop {
                let n = s.read(&mut b).unwrap();
                assert!(n > 0);
                data.extend_from_slice(&b[..n]);
                if let Some(i) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = std::str::from_utf8(&data[..i]).unwrap();
                    let len = head
                        .lines()
                        .find_map(|x| {
                            x.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .and_then(|v| v.parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if data.len() >= i + 4 + len {
                        break;
                    }
                }
            }
            let n = seen.fetch_add(1, Ordering::SeqCst) + 1;
            let whoop = data.starts_with(b"POST /oauth/WHOOP/token ");
            let mut v = token();
            v["access_token"] = json!(format!("SYNTHETIC-AUDIT-ACCESS-{n}"));
            v["refresh_token"] = json!(format!("SYNTHETIC-AUDIT-REFRESH-{n}"));
            if whoop {
                v["scope"] = json!("offline read:sleep");
                v["subject"] = json!("SYNTHETIC-SUBJECT-A")
            };
            let raw = serde_json::to_vec(&v).unwrap();
            write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                raw.len()
            )
            .unwrap();
            s.write_all(&raw).unwrap();
        }
    });
    (url, count, stop, t)
}
async fn audit_start(
    s: &mut Service,
    k: &InstallationKey,
    b: &AuthBinding,
    c: &Value,
    op: &str,
    now: u64,
) -> String {
    let v = s.signed(sign(k, b, c, op, json!({})), now).await.unwrap();
    let u = reqwest::Url::parse(v["authorize_url"].as_str().unwrap()).unwrap();
    u.query_pairs()
        .find(|(k, _)| k == "state")
        .unwrap()
        .1
        .into_owned()
}
#[tokio::test(flavor = "current_thread")]
async fn audit_revoke_must_block_pending_callback_and_cached_delivery() {
    let mut results = vec![];
    for mode in [
        "healthy-reauthorize",
        "revoke-before-callback",
        "revoke-after-refresh-ready",
    ] {
        let (v, calls, stop, t) = audit_vendor();
        let r = root(mode);
        let k = InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
        let mut b = binding(&k);
        if mode != "revoke-after-refresh-ready" {
            b.provider = "WHOOP".into();
        }
        let mut s = Service::open(config(&v), &r, &[44; 32]).unwrap();
        let c = s.challenge(b.clone(), "owner", 100).unwrap();
        let state = audit_start(&mut s, &k, &b, &c, "START", 101).await;
        s.callback(&b.provider, &state, "SYNTHETIC-CODE-FIRST", 102)
            .await
            .unwrap();
        let first = s
            .signed(sign(&k, &b, &c, "STATUS", json!({})), 103)
            .await
            .unwrap();
        s.signed(
            sign(
                &k,
                &b,
                &c,
                "ACK",
                json!({"delivery_digest":first["delivery_digest"]}),
            ),
            104,
        )
        .await
        .unwrap();
        let mut b2 = b.clone();
        b2.generation = "2".into();
        b2.local_request = "06".repeat(16);
        let c2 = s.challenge(b2.clone(), "owner", 105).unwrap();
        let mut callback_error: Option<String> = None;
        if mode == "revoke-after-refresh-ready" {
            let ready = s
                .signed(
                    sign(
                        &k,
                        &b2,
                        &c2,
                        "REFRESH",
                        json!({"refresh_token":"SYNTHETIC-AUDIT-REFRESH-1"}),
                    ),
                    106,
                )
                .await
                .unwrap();
            assert_eq!(ready["state"], "DELIVERY_READY");
            s.signed(sign(&k, &b, &c, "REVOKE", json!({})), 107)
                .await
                .unwrap();
        } else {
            let next = audit_start(&mut s, &k, &b2, &c2, "REAUTHORIZE", 106).await;
            if mode == "revoke-before-callback" {
                s.signed(sign(&k, &b, &c, "REVOKE", json!({})), 107)
                    .await
                    .unwrap();
                assert!(s.state.connections[&b.connection].revoked);
            }
            callback_error = s
                .callback(&b2.provider, &next, "SYNTHETIC-CODE-LATE", 108)
                .await
                .err()
                .map(|e| e.code.to_string());
        }
        let status = s
            .signed(sign(&k, &b2, &c2, "STATUS", json!({})), 109)
            .await
            .unwrap();
        let revoked = s.state.connections[&b.connection].revoked;
        let released = !status["token"].is_null();
        let generation = s.state.connections[&b.connection].active_generation;
        stop.store(true, Ordering::SeqCst);
        t.join().unwrap();
        results.push(json!({"case":mode,"callback_error":callback_error,"connection_revoked":revoked,"generation":generation,"pending_status":status["state"],"token_delivered_after_revoke":released,"vendor_token_calls":calls.load(Ordering::SeqCst)}));
        if mode == "healthy-reauthorize" {
            assert!(!revoked && released && generation == 2);
        }
    }
    println!("IR48_REVOCATION {}", json!(results));
    assert!(
        results
            .iter()
            .filter(|v| v["case"] != "healthy-reauthorize")
            .all(|v| v["connection_revoked"] == true && v["token_delivered_after_revoke"] == false),
        "revocation must close all associated pending/cached delivery capability; delayed callback cannot resurrect it"
    );
}

// D049: cancellation is attempt-scoped; revocation is connection-scoped and durable.
#[tokio::test(flavor = "current_thread")]
async fn revoke_restart_tombstone_and_cancel_preserve_other_connections() {
    let (v, calls, stop, thread) = audit_vendor();
    let r = root("revoke-restart");
    let k = InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
    let mut b = binding(&k);
    b.provider = "WHOOP".into();
    let other_key = InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
    let mut other = binding(&other_key);
    other.connection = "19".repeat(16);
    let mut s = Service::open(config(&v), &r, &[45; 32]).unwrap();
    let c = s.challenge(b.clone(), "first", 100).unwrap();
    let state = audit_start(&mut s, &k, &b, &c, "START", 101).await;
    s.callback("WHOOP", &state, "SYNTHETIC-CODE", 102)
        .await
        .unwrap();
    let first = s
        .signed(sign(&k, &b, &c, "STATUS", json!({})), 103)
        .await
        .unwrap();
    s.signed(
        sign(
            &k,
            &b,
            &c,
            "ACK",
            json!({"delivery_digest":first["delivery_digest"]}),
        ),
        104,
    )
    .await
    .unwrap();
    let oc = s.challenge(other.clone(), "second", 105).unwrap();
    let os = audit_start(&mut s, &other_key, &other, &oc, "START", 106).await;
    s.callback("OURA", &os, "SYNTHETIC-CODE", 107)
        .await
        .unwrap();
    let mut b2 = b.clone();
    b2.generation = "2".into();
    b2.local_request = "08".repeat(16);
    let cancelled = s.challenge(b2.clone(), "first", 108).unwrap();
    let cs = audit_start(&mut s, &k, &b2, &cancelled, "REAUTHORIZE", 109).await;
    s.signed(sign(&k, &b2, &cancelled, "CANCEL", json!({})), 110)
        .await
        .unwrap();
    assert!(!s.state.connections[&b.connection].revoked);
    assert!(s.state.connections[&b.connection].pending.is_none());
    assert!(
        s.callback("WHOOP", &cs, "SYNTHETIC-LATE", 111)
            .await
            .is_err()
    );
    let pending = s.challenge(b2.clone(), "first", 112).unwrap();
    let ps = audit_start(&mut s, &k, &b2, &pending, "REAUTHORIZE", 113).await;
    for now in [114, 115] {
        s.signed(sign(&k, &b, &c, "REVOKE", json!({})), now)
            .await
            .unwrap();
    }
    assert_eq!(s.state.connections[&b.connection].revoked_at, Some(114));
    drop(s);
    let mut s = Service::open(config(&v), &r, &[45; 32]).unwrap();
    assert!(
        s.callback("WHOOP", &ps, "SYNTHETIC-LATE", 116)
            .await
            .is_err()
    );
    let got = s
        .signed(sign(&k, &b2, &pending, "STATUS", json!({})), 117)
        .await
        .unwrap();
    assert_eq!(got["state"], "CANCELLED");
    assert!(got["token"].is_null());
    assert_eq!(s.state.connections[&b.connection].active_generation, 1);
    assert!(s.state.connections[&b.connection].revoked);
    assert!(s.state.connections[&b.connection].pending.is_none());
    assert!(s.state.connections[&b.connection].refresh_digest.is_empty());
    let unrelated = s
        .signed(sign(&other_key, &other, &oc, "STATUS", json!({})), 118)
        .await
        .unwrap();
    assert_eq!(unrelated["state"], "DELIVERY_READY");
    assert!(!unrelated["token"].is_null());
    // A genuinely new explicit connection is allowed; the revoked identity is not revived.
    let mut fresh = b.clone();
    fresh.connection = "20".repeat(16);
    fresh.local_request = "21".repeat(16);
    let fc = s.challenge(fresh.clone(), "first", 119).unwrap();
    let fs = audit_start(&mut s, &k, &fresh, &fc, "START", 120).await;
    s.callback("WHOOP", &fs, "SYNTHETIC-NEW", 121)
        .await
        .unwrap();
    assert!(s.state.connections[&b.connection].revoked);
    assert!(!s.state.connections[&fresh.connection].revoked);
    s.maintain(86515).unwrap();
    assert!(
        s.signed(sign(&k, &b, &c, "START", json!({})), 86516)
            .await
            .is_err()
    );
    assert!(
        s.callback("WHOOP", &ps, "SYNTHETIC-LATE", 86516)
            .await
            .is_err()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    stop.store(true, Ordering::SeqCst);
    thread.join().unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn revoked_or_stale_authority_never_releases_persisted_cache() {
    for mode in ["revoked", "stale"] {
        let (v, calls, stop, t) = audit_vendor();
        let r = root(&format!("cache-{mode}"));
        let k = InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
        let b = binding(&k);
        let mut s = Service::open(config(&v), &r, &[46; 32]).unwrap();
        let c = s.challenge(b.clone(), "owner", 100).unwrap();
        let state = audit_start(&mut s, &k, &b, &c, "START", 101).await;
        s.callback("OURA", &state, "SYNTHETIC-CODE", 102)
            .await
            .unwrap();
        // Isolated crash-state fixture: cached delivery cannot overrule connection authority.
        let connection = s.state.connections.get_mut(&b.connection).unwrap();
        if mode == "revoked" {
            connection.revoked = true;
            connection.revoked_at = Some(103);
        } else {
            connection.active_generation = 2;
        }
        let saved = std::mem::take(&mut s.state);
        drop(s);
        let journal = ptds_auth_service::token::Journal::open(&r, &[46; 32]).unwrap();
        journal.save(&saved).unwrap();
        drop(journal);
        let mut s = Service::open(config(&v), &r, &[46; 32]).unwrap();
        let got = s
            .signed(sign(&k, &b, &c, "STATUS", json!({})), 104)
            .await
            .unwrap();
        assert_eq!(got["state"], "CANCELLED");
        assert!(got["token"].is_null());
        assert!(got["delivery_digest"].is_null());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        stop.store(true, Ordering::SeqCst);
        t.join().unwrap();
    }
}

#[tokio::test(flavor = "current_thread")]
async fn revoke_closes_owned_inflight_attempts_before_restart() {
    for phase in ["EXCHANGING", "REFRESH_IN_FLIGHT"] {
        let (v, calls, stop, t) = audit_vendor();
        let r = root(&format!("inflight-revoke-{phase}"));
        let k = InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
        let mut b = binding(&k);
        b.provider = "WHOOP".into();
        let mut s = Service::open(config(&v), &r, &[47; 32]).unwrap();
        let c = s.challenge(b.clone(), "owner", 100).unwrap();
        let state = audit_start(&mut s, &k, &b, &c, "START", 101).await;
        s.callback("WHOOP", &state, "SYNTHETIC-CODE", 102)
            .await
            .unwrap();
        let first = s
            .signed(sign(&k, &b, &c, "STATUS", json!({})), 103)
            .await
            .unwrap();
        s.signed(
            sign(
                &k,
                &b,
                &c,
                "ACK",
                json!({"delivery_digest":first["delivery_digest"]}),
            ),
            104,
        )
        .await
        .unwrap();
        let mut next = b.clone();
        next.generation = "2".into();
        next.local_request = "23".repeat(16);
        let pending = s.challenge(next.clone(), "owner", 105).unwrap();
        let late = audit_start(&mut s, &k, &next, &pending, "REAUTHORIZE", 106).await;
        // Controlled in-flight snapshot; this is not a concurrent HTTP race claim.
        let a = s
            .state
            .attempts
            .get_mut(pending["attempt"].as_str().unwrap())
            .unwrap();
        a.state = phase.into();
        if phase == "REFRESH_IN_FLIGHT" {
            a.operation = "REFRESH".into();
        }
        s.signed(sign(&k, &b, &c, "REVOKE", json!({})), 107)
            .await
            .unwrap();
        let a = &s.state.attempts[pending["attempt"].as_str().unwrap()];
        assert_eq!(a.state, "CANCELLED");
        assert!(a.token.is_none());
        assert!(a.verifier.is_empty());
        assert!(a.oauth_state.is_empty());
        drop(s);
        let mut s = Service::open(config(&v), &r, &[47; 32]).unwrap();
        let got = s
            .signed(sign(&k, &next, &pending, "STATUS", json!({})), 108)
            .await
            .unwrap();
        assert_eq!(got["state"], "CANCELLED");
        assert!(got["token"].is_null());
        assert!(
            s.callback("WHOOP", &late, "SYNTHETIC-LATE", 109)
                .await
                .is_err()
        );
        assert!(s.state.connections[&b.connection].revoked);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        stop.store(true, Ordering::SeqCst);
        t.join().unwrap();
    }
}

/// A vendor response may outlive its local authorization. Perform a normal
/// signed status lookup and cancellation while the fictional vendor is paused.
#[tokio::test(flavor = "current_thread")]
async fn status_and_cancel_finish_before_vendor_replies() {
    use axum::{Router, routing::post};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    use tokio::sync::Notify;

    let reached_vendor = Arc::new(Notify::new());
    let release_vendor = Arc::new(Notify::new());
    let calls = Arc::new(AtomicUsize::new(0));
    let synthetic_vendor = Router::new().route("/oauth/OURA/token", post({
        let reached = reached_vendor.clone();
        let release = release_vendor.clone();
        let calls = calls.clone();
        move || {
            let (reached, release, calls) = (reached.clone(), release.clone(), calls.clone());
            async move {
                calls.fetch_add(1, Ordering::SeqCst);
                reached.notify_one();
                release.notified().await;
                axum::Json(token())
            }
        }
    }));
    let vendor_socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let vendor_url = format!("http://{}", vendor_socket.local_addr().unwrap());
    let (vendor_stop, vendor_end) = tokio::sync::oneshot::channel::<()>();
    let vendor_job = tokio::spawn(async move {
        axum::serve(vendor_socket, synthetic_vendor)
            .with_graceful_shutdown(async { let _ = vendor_end.await; }).await.unwrap()
    });
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let key = InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
    let binding = binding(&key);
    let mut service = Service::open(config(&vendor_url), &root("inflight-control"), &[28; 32]).unwrap();
    let ch = service.challenge(binding.clone(), "owner", now).unwrap();
    let state = start(&mut service, &key, &binding, &ch, now).await;
    let router = ptds_auth_service::router(service)
        .into_make_service_with_connect_info::<std::net::SocketAddr>();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (stop, done) = tokio::sync::oneshot::channel::<()>();
    let host = tokio::spawn(async move {
        axum::serve(listener, router).with_graceful_shutdown(async { let _ = done.await; }).await.unwrap()
    });
    let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(10)).build().unwrap();
    let mut callback_url = reqwest::Url::parse(&format!("{origin}/callback/OURA")).unwrap();
    callback_url.query_pairs_mut().append_pair("state", &state).append_pair("code","SYNTHETIC-VENDOR-CODE");
    let callback = client.get(callback_url);
    let waiting = tokio::spawn(async move { callback.send().await.unwrap().status() });
    tokio::time::timeout(Duration::from_secs(5), reached_vendor.notified()).await.unwrap();
    let operation = |op| {
        let message = serde_json::to_vec(&sign(&key, &binding, &ch, op, json!({}))).unwrap();
        let request = client.post(format!("{origin}/v1/operation")).body(message);
        async move {
            let response = request.send().await.unwrap();
            let bytes = response.bytes().await.unwrap();
            serde_json::from_slice::<Value>(&bytes).unwrap()
        }
    };
    let observed = operation("STATUS").await;
    let cancelled = operation("CANCEL").await;
    release_vendor.notify_one();
    let callback_status = waiting.await.unwrap();
    let final_status = operation("STATUS").await;
    stop.send(()).unwrap();
    vendor_stop.send(()).unwrap();
    host.await.unwrap();
    vendor_job.await.unwrap();
    assert_eq!(observed["state"], "EXCHANGING", "status must progress before the vendor is released");
    assert_eq!(cancelled["state"], "CANCELLED");
    assert_eq!(final_status["state"], "CANCELLED");
    assert!(final_status["token"].is_null() && !callback_status.is_success());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "current_thread")]
async fn first_generation_connection_has_one_exchange_owner() {
    let mut service = Service::open(config("http://127.0.0.1:32003"), &root("same-connection"), &[19; 32]).unwrap();
    let first = InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
    let second = InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
    let (a, b) = (binding(&first), binding(&second));
    let one = service.challenge(a.clone(), "local-a", 100).unwrap();
    let two = service.challenge(b.clone(), "local-b", 100).unwrap();
    start(&mut service, &first, &a, &one, 100).await;
    let competing = service.signed(sign(&second, &b, &two, "START", json!({})), 100).await;
    assert!(competing.is_err(), "one uncommitted connection generation has one owner");
    assert_eq!(service.state.attempts[two["attempt"].as_str().unwrap()].state, "CHALLENGE");
}
#[tokio::test(flavor = "current_thread")]
async fn four_vendor_waits_leave_control_capacity_and_keep_callback_languages_separate() {
    use axum::{Router, routing::post};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    use tokio::sync::Semaphore;
    let grants = Arc::new(Semaphore::new(0));
    let reached = Arc::new(Semaphore::new(0));
    let vendor = Router::new().route("/oauth/OURA/token",post({
        let grants=grants.clone(); let reached=reached.clone();
        move || {
            let grants=grants.clone(); let reached=reached.clone();
            async move { reached.add_permits(1);grants.acquire().await.unwrap().forget();axum::Json(token()) }
        }
    }));
    let vendor_socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let vendor_origin=format!("http://{}",vendor_socket.local_addr().unwrap());
    let (vendor_stop,vendor_done)=tokio::sync::oneshot::channel::<()>();
    let vendor_job=tokio::spawn(async move {axum::serve(vendor_socket,vendor).with_graceful_shutdown(async{let _=vendor_done.await;}).await.unwrap()});
    let path=root("independent-vendor-capacity");
    let service=Service::open(config(&vendor_origin),&path,&[83;32]).unwrap();
    let service=Arc::new(tokio::sync::Mutex::new(service));
    let router=ptds_auth_service::router_shared(service.clone()).into_make_service_with_connect_info::<std::net::SocketAddr>();
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin=format!("http://{}",socket.local_addr().unwrap());
    let (stop,done)=tokio::sync::oneshot::channel::<()>();
    let server=tokio::spawn(async move{axum::serve(socket,router).with_graceful_shutdown(async{let _=done.await;}).await.unwrap()});
    let client=reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(12)).build().unwrap();
    let mut attempts=Vec::new();let mut jobs=Vec::new();
    let callback=|state:&str|{
        let mut u=reqwest::Url::parse(&format!("{origin}/callback/OURA")).unwrap();
        u.query_pairs_mut().append_pair("state",state).append_pair("code","SYNTHETIC-CODE");u
    };
    // Pre-existing published connection is owned by a sixth, independently signed installation.
    let prior_key=InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
    let prior_binding=binding(&prior_key);
    let (prior_ch,prior_state)={
        let mut journal=service.lock().await;
        let now=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let ch=journal.challenge(prior_binding.clone(),"127.0.0.1",now).unwrap();
        let state=start(&mut journal,&prior_key,&prior_binding,&ch,now).await;
        (ch,state)
    };
    grants.add_permits(1);
    assert!(client.get(callback(&prior_state)).send().await.unwrap().status().is_success());
    reached.acquire().await.unwrap().forget();
    for i in 0..5 {
        let key=InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
        let mut b=binding(&key);b.connection=format!("{:032x}",i+1);
        let raw=client.post(format!("{origin}/v1/challenge")).header("accept-language",if i%2==0 {"zh"}else{"en"})
            .body(serde_json::to_vec(&b).unwrap()).send().await.unwrap().bytes().await.unwrap();
        let challenge:Value=serde_json::from_slice(&raw).unwrap();
        let now=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let state={let mut s=service.lock().await;start(&mut s,&key,&b,&challenge,now).await};
        if i<4 {
            let request=client.get(callback(&state));jobs.push(tokio::spawn(async move{request.send().await.unwrap().bytes().await.unwrap()}));
            tokio::time::timeout(Duration::from_secs(4),reached.acquire()).await.unwrap().unwrap().forget();
        }else{
            assert_eq!(client.get(callback(&state)).send().await.unwrap().status().as_u16(),429);
            assert_eq!(reached.available_permits(),0);
        }
        attempts.push((key,b,challenge,state));
    }
    let operation=|i:usize,cmd:&str|{
        let (key,b,ch,_) = &attempts[i];let payload=serde_json::to_vec(&sign(key,b,ch,cmd,json!({}))).unwrap();
        let req=client.post(format!("{origin}/v1/operation")).body(payload);
        async move{let bytes=req.send().await.unwrap().bytes().await.unwrap();serde_json::from_slice::<Value>(&bytes).unwrap()}
    };
    assert_eq!(operation(4,"STATUS").await["state"],"PREPARED");
    assert_eq!(operation(0,"STATUS").await["state"],"EXCHANGING");
    assert_eq!(operation(0,"CANCEL").await["state"],"CANCELLED");
    let revoke=sign(&prior_key,&prior_binding,&prior_ch,"REVOKE",json!({}));
    let result=client.post(format!("{origin}/v1/operation")).body(serde_json::to_vec(&revoke).unwrap()).send().await.unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&result.bytes().await.unwrap()).unwrap()["state"],"CANCELLED");
    assert_eq!(grants.available_permits(),0);
    grants.add_permits(4);
    for (i,j) in jobs.into_iter().enumerate(){
        let value:Value=serde_json::from_slice(&j.await.unwrap()).unwrap();
        if i==0 {assert!(value.get("code").is_some());continue;}
        let expected=if i%2==0 {"授权页面已返回"}else{"Authorization returned"};
        assert!(value["message"].as_str().unwrap().contains(expected));
    }
    assert_eq!(operation(0,"STATUS").await["state"],"CANCELLED");
    assert_eq!(operation(1,"REVOKE").await["state"],"CANCELLED");
    let request=client.get(callback(&attempts[4].3));grants.add_permits(1);
    assert!(request.send().await.unwrap().status().is_success());
    assert_eq!(reached.available_permits(),1);
    let unbound=client.get(callback("synthetic-unbound")).send().await.unwrap();
    let raw=unbound.bytes().await.unwrap();let reason:Value=serde_json::from_slice(&raw).unwrap();
    assert!(reason["message"].as_str().unwrap().contains("无法核对")&&reason["message"].as_str().unwrap().contains("could not be verified"));
    stop.send(()).unwrap();vendor_stop.send(()).unwrap();server.await.unwrap();vendor_job.await.unwrap();
}

#[tokio::test(flavor="current_thread")]
async fn incomplete_request_bodies_release_all_slots_and_preserve_signed_control() {
    use std::time::{Duration,SystemTime,UNIX_EPOCH};
    use tokio::io::{AsyncReadExt,AsyncWriteExt};
    let vendor=TcpListener::bind("127.0.0.1:0").unwrap();
    let mut service=Service::open(config(&format!("http://{}",vendor.local_addr().unwrap())),&root("slow-bodies"),&[78;32]).unwrap();
    let key=InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
    let b=binding(&key);
    let ch=service.challenge(b.clone(),"127.0.0.1",SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()).unwrap();
    let router=ptds_auth_service::router(service).into_make_service_with_connect_info::<std::net::SocketAddr>();
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr=listener.local_addr().unwrap();
    let (stop,done)=tokio::sync::oneshot::channel::<()>();
    let server=tokio::spawn(async move{axum::serve(listener,router).with_graceful_shutdown(async{let _=done.await;}).await.unwrap()});
    let client=reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(2)).build().unwrap();
    let status=||client.post(format!("http://{addr}/v1/operation")).body(serde_json::to_vec(&sign(&key,&b,&ch,"STATUS",json!({}))).unwrap());
    let mut held=Vec::new();
    for n in 0..8 {
        let mut stream=tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(b"POST /v1/operation HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 15\r\n\r\n{").await.unwrap();
        held.push(stream);
        if n==0{assert!(status().send().await.unwrap().status().is_success());}
    }
    let deadline=tokio::time::Instant::now()+Duration::from_secs(2);
    loop {
        if status().send().await.unwrap().status().as_u16()==429{break}
        assert!(tokio::time::Instant::now()<deadline);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let started=tokio::time::Instant::now();
    for mut stream in held{
        let mut response=String::new();
        tokio::time::timeout(Duration::from_secs(7),stream.read_to_string(&mut response)).await.unwrap().unwrap();
        assert!(response.contains("413") && response.contains("REQUEST_LIMIT"));
    }
    assert!(started.elapsed()>=Duration::from_secs(3));
    let resp=status().send().await.unwrap();assert!(resp.status().is_success());
    let row:Value=serde_json::from_slice(&resp.bytes().await.unwrap()).unwrap();assert_eq!(row["state"],"CHALLENGE");
    stop.send(()).unwrap();server.await.unwrap();
}

/// Only a matching vendor decline before an exchange can release this request for a fresh login.
#[tokio::test(flavor = "current_thread")]
async fn provider_bound_decline_proof_survives_restart_separately_from_cancel() {
    for (name, decline) in [("declined", true), ("unclassified", false), ("caller-cancel", false)] {
        let r = root(name);
        let k = InstallationKey::restore(&InstallationKey::generate().unwrap()).unwrap();
        let mut b = binding(&k);
        b.provider = "WHOOP".into();
        let (vendor, calls, stop, worker) = audit_vendor();
        let cfg = || config(&vendor);
        let mut service = Service::open(cfg(), &r, &[51; 32]).unwrap();
        let challenge = service.challenge(b.clone(), "owner", 100).unwrap();
        let state = audit_start(&mut service, &k, &b, &challenge, "START", 101).await;
        for (provider, candidate) in [("OURA", state.as_str()), ("WHOOP", "unknown-state")] {
            assert_eq!(service.reject_callback(provider, candidate, 102, true).unwrap_err().code, "CALLBACK_BINDING");
        }
        let pending = service.signed(sign(&k, &b, &challenge, "STATUS", json!({})), 103).await.unwrap();
        assert_eq!(pending["state"], "PREPARED");
        assert_eq!(pending["denied_before_exchange"], false);
        if name == "caller-cancel" {
            service.signed(sign(&k, &b, &challenge, "CANCEL", json!({})), 104).await.unwrap();
        } else {
            service.reject_callback("WHOOP", &state, 104, decline).unwrap();
        }
        drop(service);
        let mut reopened = Service::open(cfg(), &r, &[51; 32]).unwrap();
        let result = reopened.signed(sign(&k, &b, &challenge, "STATUS", json!({})), 105).await.unwrap();
        assert_eq!(result["state"], "CANCELLED");
        assert_eq!(result["binding"], json!(b));
        assert_eq!(result["attempt"], challenge["attempt"]);
        assert_eq!(result["denied_before_exchange"], decline);
        assert!(result["token"].is_null() && result["delivery_digest"].is_null());
        assert_eq!(reopened.reject_callback("WHOOP", &state, 106, true).unwrap_err().code, "CALLBACK_BINDING");
        stop.store(true, Ordering::SeqCst);
        worker.join().unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}
