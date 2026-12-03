use super::*;
use oauth2::PkceCodeVerifier;
use ptds_app::{
    eight_sleep::{account_day, bed, date_args, inspect},
    garmin_personal::intervals,
};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
};

const TEST_ID: &str = "fixture-eight-private-269";
const TEST_REDIRECT: &str = "http://127.0.0.1:19869/oauth/eight-sleep/callback";

#[test]
#[ignore = "separate build with only the previous port setting"]
fn port_only_configuration_does_not_enable_login() {
    assert!(option_env!("PTDS_EIGHT_SLEEP_CALLBACK_PORT").is_some());
    assert!(option_env!("PTDS_EIGHT_SLEEP_REDIRECT_URI").is_none());
    assert!(!product_login_ready(), "port alone enabled login");
}

#[test]
fn missing_identity_stops_before_opening_the_browser() {
    for (id, redirect_uri) in [
        (None, Some(TEST_REDIRECT)),
        (Some(TEST_ID), None),
        (Some(TEST_ID), Some("19869")),
        (Some(TEST_ID), Some("http://127.0.0.1:0/oauth/eight-sleep/callback")),
        (Some(TEST_ID), Some("http://127.0.0.1:65536/oauth/eight-sleep/callback")),
        (Some(TEST_ID), Some("http://127.0.0.1:019869/oauth/eight-sleep/callback")),
        (Some(TEST_ID), Some("http://127.0.0.1:19869/oauth/oura/callback")),
        (Some(TEST_ID), Some("http://127.0.0.1:19869/oauth/eight-sleep/callback/")),
        (Some(TEST_ID), Some("http://127.0.0.1:19869/oauth/eight-sleep/callback?x=y")),
        (Some(TEST_ID), Some("http://127.0.0.1:19869/oauth/eight-sleep/callback#x")),
        (Some(TEST_ID), Some("http://0.0.0.0:19869/oauth/eight-sleep/callback")),
        (Some(TEST_ID), Some("http://example.invalid:19869/oauth/eight-sleep/callback")),
        (Some("http://ptds.example.invalid/client.json"), Some(TEST_REDIRECT)),
        (Some("https://ptds.example.invalid/"), Some(TEST_REDIRECT)),
        (Some("https://user@ptds.example.invalid/client.json"), Some(TEST_REDIRECT)),
        (Some("https://ptds.example.invalid/client.json#frag"), Some(TEST_REDIRECT)),
    ] {
        let client =
            ClientSession::new(ISSUER, RESOURCE, ClientIdentity::Packaged { id, redirect_uri }).unwrap();
        let result = client.authorize(&AtomicBool::new(false), |_| {
            panic!("opened browser before setup")
        });
        assert_eq!(result.err().unwrap().code, "EIGHT_APP_SETUP_REQUIRED");
    }
    assert_eq!(public_app(Some(TEST_ID), Some(TEST_REDIRECT)).unwrap(), (TEST_ID, 19869));
    let issued_id = "urn:fixture:ptds-native";
    assert_eq!(public_app(Some(issued_id), Some(TEST_REDIRECT)).unwrap(), (issued_id, 19869));
}

#[test]
#[ignore = "uses an explicitly configured synthetic public identity in a separate build"]
fn configured_desktop_entry_selects_the_official_read_only_page() {
    let registered = option_env!("PTDS_EIGHT_SLEEP_REDIRECT_URI").expect("synthetic registered callback");
    assert_eq!(
        option_env!("PTDS_EIGHT_SLEEP_PUBLIC_CLIENT_ID"),
        Some(TEST_ID)
    );
    assert!(product_login_ready());
    let mut opened = false;
    let result = ClientSession::official()
        .unwrap()
        .authorize(&AtomicBool::new(false), |raw| {
            let url = Url::parse(raw).unwrap();
            assert_eq!(url.origin().ascii_serialization(), ISSUER);
            assert_eq!(url.path(), "/v1/ui/authorize");
            let values: HashMap<_, _> = url.query_pairs().into_owned().collect();
            assert_eq!(values["client_id"], TEST_ID);
            assert_eq!(values["resource"], RESOURCE);
            assert_eq!(values["scope"], SCOPES);
            assert_eq!(values["redirect_uri"], registered);
            assert!(!values.contains_key("client_secret"));
            opened = true;
            Err(Error::new("TEST_STOP_AT_BROWSER"))
        });
    assert!(opened);
    assert_eq!(result.err().unwrap().code, "TEST_STOP_AT_BROWSER");
}

// Serve one request per connection so a registration, device write or extra read fails the test.
fn exchange(listener: &TcpListener, path: &str, response: Value) -> (String, Vec<String>) {
    let (mut stream, peer) = listener.accept().unwrap();
    assert!(peer.ip().is_loopback());
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut reader = BufReader::new(&stream);
    let mut request = String::new();
    reader.read_line(&mut request).unwrap();
    assert_eq!(request.trim_end(), format!("POST {path} HTTP/1.1"));
    let mut headers = Vec::new();
    let mut length = None;
    loop {
        let mut line = String::new();
        assert!(reader.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        let (key, value) = line.trim_end().split_once(':').unwrap();
        if key.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse::<usize>().ok();
        }
        headers.push(line.trim_end().to_owned());
    }
    let size = length.unwrap();
    assert!(size < 8192);
    let mut bytes = vec![0; size];
    reader.read_exact(&mut bytes).unwrap();
    let body = response.to_string();
    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
    (String::from_utf8(bytes).unwrap(), headers)
}

#[test]
fn packaged_identity_reads_own_sleep_over_loopback_without_registering() {
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let issuer: &'static str =
        Box::leak(format!("http://{}", server.local_addr().unwrap()).into_boxed_str());
    let resource: &'static str = Box::leak(format!("{issuer}/mcp").into_boxed_str());
    let reserved = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let callback_addr = reserved.local_addr().unwrap();
    let redirect = format!("http://{callback_addr}/oauth/eight-sleep/callback");
    let identity = ClientIdentity::Packaged {
        id: Some(TEST_ID),
        redirect_uri: Some(Box::leak(redirect.clone().into_boxed_str())),
    };
    let client = ClientSession::new(issuer, resource, identity).unwrap();
    let cancel = AtomicBool::new(false);
    let busy = client.authorize(&cancel, |_| panic!("opened with occupied callback port"));
    assert_eq!(busy.err().unwrap().code, "CALLBACK_UNAVAILABLE");
    drop(reserved);

    let vendor = thread::spawn(move || {
        let tokens = json!({"token_type":"Bearer","scope":SCOPES,"access_token":"synthetic-access","refresh_token":"synthetic-refresh"});
        let (body, _) = exchange(&server, "/v1/tokens", tokens.clone());
        let form: HashMap<_, _> = oauth2::url::form_urlencoded::parse(body.as_bytes())
            .into_owned()
            .collect();
        assert_eq!(form["grant_type"], "authorization_code");
        assert_eq!(form["code"], "synthetic-code");
        assert_eq!(form["client_id"], TEST_ID);
        assert_eq!(form["resource"], resource);
        assert!(!form.contains_key("client_secret"));
        let verifier = PkceCodeVerifier::new(form["code_verifier"].clone());
        let challenge = PkceCodeChallenge::from_code_verifier_sha256(&verifier);
        let (renew, _) = exchange(&server, "/v1/tokens", tokens);
        let renewed: HashMap<_, _> = oauth2::url::form_urlencoded::parse(renew.as_bytes())
            .into_owned()
            .collect();
        assert_eq!(renewed["grant_type"], "refresh_token");
        assert_eq!(renewed["refresh_token"], "synthetic-refresh");
        assert_eq!(renewed["client_id"], TEST_ID);
        for (method, tool, result) in [
            ("initialize", "", json!({"protocolVersion":VERSION})),
            ("notifications/initialized", "", Value::Null),
            (
                "tools/call",
                "get_device_status",
                json!({"structuredContent":{"side":"right","timezone":"Pacific/Honolulu"}}),
            ),
            (
                "tools/list",
                "",
                json!({"tools":[{"name":"get_sleep_days","inputSchema":{"properties":{"startDate":{"type":"string","format":"date"},"endDate":{"type":"string","format":"date"}},"required":["startDate","endDate"]}}]}),
            ),
            (
                "tools/call",
                "get_sleep_days",
                json!({"structuredContent":{"days":[{"side":"right","date":"2026-11-26","sleepDurationSeconds":21600,"averageHeartRateBpm":50,"roomTemperatureC":25,"skinTemperatureC":25}]}}),
            ),
            (
                "tools/call",
                "get_temperature_settings",
                json!({"structuredContent":{"side":"right","currentLevel":0}}),
            ),
        ] {
            let id = match method {
                "initialize" => 1,
                "tools/list" => 2,
                _ => 3,
            };
            let (text, headers) = exchange(
                &server,
                "/mcp",
                json!({"jsonrpc":"2.0","id":id,"result":result}),
            );
            assert!(
                headers
                    .iter()
                    .any(|h| h.eq_ignore_ascii_case("authorization: Bearer synthetic-access"))
            );
            let req: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(req["method"], method);
            if method == "initialize" {
                let version = option_env!("PTDS_DESKTOP_BUILD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
                assert_eq!(req["params"]["clientInfo"]["version"], version);
            }
            if !tool.is_empty() {
                assert_eq!(req["params"]["name"], tool);
            }
            if tool == "get_sleep_days" {
                assert_eq!(
                    req["params"]["arguments"],
                    json!({"startDate":"2026-11-20","endDate":"2026-11-26"})
                );
            }
        }
        (challenge.as_str().to_owned(), form["redirect_uri"].clone())
    });

    let mut sent_challenge = String::new();
    let grant = client
        .authorize(&cancel, |url| {
            let url = Url::parse(url).unwrap();
            assert_eq!(url.path(), "/v1/ui/authorize");
            assert_eq!(url.origin().ascii_serialization(), issuer);
            let params: HashMap<_, _> = url.query_pairs().into_owned().collect();
            assert_eq!(params["client_id"], TEST_ID);
            assert_eq!(params["resource"], resource);
            assert_eq!(params["scope"], SCOPES);
            assert_eq!(params["code_challenge_method"], "S256");
            assert_eq!(params["redirect_uri"], redirect);
            assert!(!params["state"].is_empty());
            sent_challenge = params["code_challenge"].clone();
            let mut callback = Url::parse(&redirect).unwrap();
            callback.query_pairs_mut().extend_pairs([
                ("state", params["state"].as_str()),
                ("iss", issuer),
                ("code", "synthetic-code"),
            ]);
            let mut socket = TcpStream::connect(callback_addr).unwrap();
            write!(
                socket,
                "GET {}?{} HTTP/1.1\r\nHost: {}\r\n\r\n",
                callback.path(),
                callback.query().unwrap(),
                callback_addr
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
    let renewed = client
        .renew(&grant.client_id, grant.refresh.as_ref().unwrap(), &cancel)
        .unwrap();
    let reader = client.reader(&renewed, &cancel).unwrap();
    let owner = bed(&reader
        .read("get_device_status", json!({}), &cancel)
        .unwrap())
    .unwrap();
    let checked = account_day("2026-11-27T07:00:00Z", Some(&owner.zone)).unwrap();
    let period = intervals(&checked, 7).unwrap().remove(0);
    let tools = reader.tools(&cancel).unwrap();
    let args = date_args(&tools, "get_sleep_days", &period).unwrap();
    let days = reader.read("get_sleep_days", args, &cancel).unwrap();
    let settings = reader
        .read("get_temperature_settings", json!({}), &cancel)
        .unwrap();
    let observations = inspect(&days, &settings, &owner, &period, &checked).unwrap();
    assert_eq!(observations.len(), 5);
    assert!(observations.iter().all(|row| row.side == "right"));
    for metric in [
        "SLEEP.NIGHT_DURATION",
        "SLEEP.HEART_RATE",
        "BODY.SKIN_TEMPERATURE",
        "ROOM.AIR_TEMPERATURE",
    ] {
        assert!(observations.iter().any(|row| row.metric == metric));
    }
    assert!(
        observations
            .iter()
            .any(|row| row.unit == "level" && row.value == "0")
    );
    assert_eq!(vendor.join().unwrap(), (sent_challenge, redirect));
}

#[test]
fn stored_grant_requires_the_current_registered_client_before_network() {
    let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    socket.set_nonblocking(true).unwrap();
    let endpoint: &'static str =
        Box::leak(format!("http://{}", socket.local_addr().unwrap()).into_boxed_str());
    let grant = Grant {
        client_id: "different-fixture-client".into(),
        bearer: Secret::new(b"synthetic-access".to_vec()).unwrap(),
        refresh: Some(Secret::new(b"synthetic-refresh".to_vec()).unwrap()),
    };
    let cancel = AtomicBool::new(false);
    for (id, expected) in [(Some(TEST_ID), "EIGHT_APP_ID_CHANGED"), (None, "EIGHT_APP_SETUP_REQUIRED")] {
        let client = ClientSession::new(endpoint, endpoint, ClientIdentity::Packaged {
            id, redirect_uri: Some(TEST_REDIRECT),
        }).unwrap();
        assert_eq!(client.reader(&grant, &cancel).err().unwrap().code, expected);
        assert_eq!(client.renew(&grant.client_id, grant.refresh.as_ref().unwrap(), &cancel)
            .err().unwrap().code, expected);
    }
    assert_eq!(socket.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
}
