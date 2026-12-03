#![cfg(feature = "live-oura")]
use oauth2::http;
use ptds_cli::{oura_http::Wire, oura_live_http::LiveWire};
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};
fn request() -> oauth2::HttpRequest {
    http::Request::builder()
        .method("GET")
        .uri("https://api.ouraring.com/v2/usercollection/daily_activity")
        .header("authorization", "Bearer SYNTHETIC-ONLY")
        .body(vec![])
        .unwrap()
}
fn server(response: &'static [u8], delay: u64) -> (LiveWire, thread::JoinHandle<()>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let h = thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut b = [0; 8192];
        let _ = s.read(&mut b);
        thread::sleep(Duration::from_millis(delay));
        let _ = s.write_all(response);
    });
    (LiveWire::synthetic_loopback(addr).unwrap(), h)
}
#[test]
fn bounded_success_and_http_failure_are_distinct() {
    for (response, status) in [
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".as_slice(),
            200,
        ),
        (
            b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .as_slice(),
            429,
        ),
    ] {
        let (w, h) = server(response, 0);
        let r = w.send(request(), 1024, 2000, &|| false).unwrap();
        assert_eq!(r.status().as_u16(), status);
        h.join().unwrap();
    }
}
#[test]
fn redirects_declared_and_streamed_overflow_rejected() {
    for response in [
        b"HTTP/1.1 302 Found\r\nLocation: https://example.org/\r\nContent-Length: 0\r\n\r\n"
            .as_slice(),
        b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\n".as_slice(),
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n1234\r\n0\r\n\r\n".as_slice(),
    ] {
        let (w, h) = server(response, 0);
        assert!(w.send(request(), 2, 2000, &|| false).is_err());
        h.join().unwrap();
    }
}
#[test]
fn cancellation_and_deadline_end_owned_request() {
    for timeout in [false, true] {
        let (w, h) = server(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n", 300);
        let start = Instant::now();
        assert!(
            w.send(
                request(),
                1024,
                if timeout { 50 } else { 2000 },
                &|| !timeout && start.elapsed() > Duration::from_millis(50)
            )
            .is_err()
        );
        assert!(start.elapsed() < Duration::from_secs(2));
        h.join().unwrap();
    }
}
#[test]
fn invalid_endpoint_and_nonfictional_fixture_secret_rejected_before_connect() {
    let w = LiveWire::synthetic_loopback("127.0.0.1:9".parse().unwrap()).unwrap();
    let r = http::Request::builder()
        .uri("https://example.org/")
        .body(vec![])
        .unwrap();
    assert!(w.send(r, 1024, 50, &|| false).is_err());
    let mut r = request();
    r.headers_mut().insert(
        "authorization",
        http::HeaderValue::from_static("Bearer NOT-A-SYNTHETIC-CREDENTIAL"),
    );
    assert!(w.send(r, 1024, 50, &|| false).is_err());
}

#[test]
fn tls_valid_private_ca_unknown_ca_and_hostname_are_distinct() {
    use std::{
        io::{BufRead, BufReader},
        process::{Command, Stdio},
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../delivery/r02-oura-real-implement-20261113-r01");
    for (ca, host, expected) in [
        ("localhost", "localhost", true),
        ("untrusted", "localhost", false),
        ("localhost", "127.0.0.1", false),
    ] {
        let mut child=Command::new("/opt/homebrew/Cellar/python@3.14/3.14.8/Frameworks/Python.framework/Versions/3.14/bin/python3.14").args(["-B",root.join("tls-server.py").to_str().unwrap()]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let port: u16 = line.trim().parse().unwrap();
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let wire = LiveWire::synthetic_tls(
            address,
            host,
            std::fs::read(root.join("tls-fixture-r2").join(format!("{ca}.pem"))).unwrap(),
        )
        .unwrap();
        let outcome = wire.send(request(), 1024, 2000, &|| false);
        let status = child.wait().unwrap();
        assert!(status.success(), "owned fixture terminates without kill");
        assert_eq!(outcome.is_ok(), expected);
        if let Ok(r) = outcome {
            assert_eq!(r.body(), b"{}");
        }
        assert!(TcpListener::bind(address).is_ok());
    }
}
#[test]
fn unadmitted_real_wire_and_secret_form_fail_before_connection() {
    assert!(
        LiveWire::new()
            .send(request(), 1024, 50, &|| false)
            .is_err()
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let wire = LiveWire::synthetic_loopback(listener.local_addr().unwrap()).unwrap();
    for body in [
        "client_id=actual&client_secret=actual&grant_type=refresh_token&refresh_token=actual",
        "client_id=SYNTHETIC-id&client_secret=SYNTHETIC-s&grant_type=refresh_token&refresh_token=SYNTHETIC-r&extra=1",
        "client_id=SYNTHETIC-id&client_id=SYNTHETIC-id&client_secret=SYNTHETIC-s&grant_type=refresh_token&refresh_token=SYNTHETIC-r",
    ] {
        let r = http::Request::builder()
            .method("POST")
            .uri("https://api.ouraring.com/oauth/token")
            .body(body.as_bytes().to_vec())
            .unwrap();
        assert!(wire.send(r, 1024, 50, &|| false).is_err());
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}
