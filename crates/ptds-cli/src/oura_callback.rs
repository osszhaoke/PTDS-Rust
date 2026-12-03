//! One foreground callback listener, consumed on completion/cancel/timeout.
use crate::oura_credentials::Secret;
use ptds_app::connect_contract::{IssuerClass, ScopeClass};
use std::cell::Cell;
use ptds_app::{Error, Result};
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::{Duration, Instant},
};
pub(crate) const EIGHT_SLEEP_PATH: &str = "/oauth/eight-sleep/callback";

pub struct Callback {
    language: Option<ptds_app::ui_locale::Language>,
    listener: TcpListener,
    second: Option<TcpListener>,
    authority: String,
    path: &'static str,
    expected_issuer: Option<ExpectedIssuer>,
    whoop_scopes: Option<Vec<String>>,
    pub(crate) observed: Cell<(IssuerClass, ScopeClass)>,
}
/// Selected with the authorization server before the browser is opened.
/// An RFC 9207 server that advertises support must identify error responses too.
#[derive(Clone, Copy)]
pub(crate) struct ExpectedIssuer {
    pub identifier: &'static str,
    pub advertised: bool,
}
pub struct CallbackCode {
    pub state: Secret,
    pub code: Secret,
}

// Only these public categories can leave the callback parser. No value or
// arbitrary field name from the redirect is retained in a diagnostic.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum CallbackIssue {
    AdditionalField,
    SessionField,
    IssuerField,
    IssuerBinding,
    Scope,
    ProviderError,
}
impl CallbackIssue {
    fn field(name: &str) -> Self {
        match name {
            "error" => Self::ProviderError,
            "scope" => Self::Scope,
            "session_state" => Self::SessionField,
            _ => Self::AdditionalField,
        }
    }
    fn message_key(self) -> &'static str {
        match self {
            Self::AdditionalField => "browser.AdditionalField",
            Self::SessionField => "browser.SessionField",
            Self::IssuerField => "browser.IssuerField",
            Self::IssuerBinding => "browser.IssuerBinding",
            Self::Scope => "browser.Scope",
            Self::ProviderError => "browser.ProviderError",
        }
    }
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::AdditionalField => "CALLBACK_UNEXPECTED_PARAMETER",
            Self::SessionField => "CALLBACK_SESSION_PARAMETER",
            Self::IssuerField => "CALLBACK_ISSUER_PARAMETER",
            Self::IssuerBinding => "CALLBACK_ISSUER_BINDING",
            Self::Scope => "CALLBACK_SCOPE_NOT_APPROVED",
            Self::ProviderError => "CALLBACK_PROVIDER_ERROR",
        }
    }
    pub(crate) fn from_code(code: &str) -> Option<Self> {
        [Self::AdditionalField, Self::SessionField, Self::IssuerField, Self::IssuerBinding, Self::Scope, Self::ProviderError]
            .into_iter().find(|issue| issue.code() == code)
    }
}
impl Callback {
    pub fn with_language(mut self, language: Option<ptds_app::ui_locale::Language>) -> Self {
        self.language = language;
        self
    }
    pub fn bind(port: u16) -> Result<Self> {
        Self::bind_provider(port, "OURA")
    }
    pub fn bind_provider(port: u16, provider: &str) -> Result<Self> {
        Self::bind_host(port,provider,"127.0.0.1")
    }
    pub(crate) fn bind_host(port:u16,provider:&str,host:&str)->Result<Self> {
        if !matches!(host,"localhost"|"127.0.0.1") {return Err(Error::new("CALLBACK_FORMAT"));}
        let path = match provider {
            "OURA" => "/oauth/oura/callback",
            "WHOOP" => "/oauth/whoop/callback",
            "EIGHT_SLEEP" => EIGHT_SLEEP_PATH,
            _ => return Err(Error::new("PROVIDER_BINDING")),
        };
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
            .map_err(|_| Error::new("CALLBACK_UNAVAILABLE"))?;
        listener
            .set_nonblocking(true)
            .map_err(|_| Error::new("CALLBACK_UNAVAILABLE"))?;
        let address = listener
            .local_addr()
            .map_err(|_| Error::new("CALLBACK_UNAVAILABLE"))?;
        // Never bind a wildcard or resolve localhost through external DNS. Reserve
        // both loopback families before opening the browser for a hostname redirect.
        let second=if host=="localhost" {
            let v6=TcpListener::bind((std::net::Ipv6Addr::LOCALHOST,address.port()))
                .map_err(|_|Error::new("CALLBACK_UNAVAILABLE"))?;
            v6.set_nonblocking(true).map_err(|_|Error::new("CALLBACK_UNAVAILABLE"))?;Some(v6)
        } else {None};
        Ok(Self { language: None, listener, second, authority:format!("{host}:{}",address.port()), path, expected_issuer: None, whoop_scopes: None, observed: Cell::default() })
    }
    pub(crate) fn with_issuer(mut self, expected: Option<ExpectedIssuer>) -> Self {
        self.expected_issuer = expected;
        self
    }
    /// Bind an optional WHOOP scope echo to the scopes sent for this attempt.
    pub(crate) fn with_whoop_scopes(mut self, requested: &[&str]) -> Self {
        let mut scopes: Vec<_> = requested.iter().map(|name| (*name).to_owned()).collect();
        scopes.sort_unstable();
        self.whoop_scopes = Some(scopes);
        self
    }
    pub fn redirect(&self) -> String {
        format!("http://{}{}", self.authority, self.path)
    }
    /// Invalid, duplicate, denied or incomplete callbacks fail closed; no code/URL logging.
    /// Callers must still compare state, deadline and OAuth binding before exchange.
    pub fn receive(self, timeout: Duration, cancel: &dyn Fn() -> bool) -> Result<CallbackCode> {
        self.listen(timeout,cancel,None)
    }
    /// Direct OAuth binds the redirect and any denial to this exact browser attempt.
    pub fn receive_oauth(&self, timeout: Duration, cancel: &dyn Fn() -> bool, state: &[u8]) -> Result<CallbackCode> {
        self.listen(timeout,cancel,Some(state))
    }
    fn listen(&self, timeout: Duration, cancel: &dyn Fn() -> bool, expected: Option<&[u8]>) -> Result<CallbackCode> {
        if timeout.is_zero() || timeout > Duration::from_secs(300) {
            return Err(Error::new("CALLBACK_LIMIT"));
        }
        let end = Instant::now() + timeout;
        loop {
            if cancel() {
                return Err(Error::new("CANCELLED"));
            }
            if Instant::now() >= end {
                return Err(Error::new("CALLBACK_TIMEOUT"));
            }
            match self.listener.accept().or_else(|e|match (&self.second,e.kind()) {
                (Some(v6),std::io::ErrorKind::WouldBlock)=> v6.accept(), _=>Err(e)
            }) {
                Ok((mut stream, peer)) => {
                    if !peer.ip().is_loopback() {
                        return Err(Error::new("CALLBACK_PEER"));
                    }
                    // Accepted sockets inherit nonblocking mode on this Mac. Bound
                    // each read without spinning while an owned client is idle.
                    stream
                        .set_nonblocking(false)
                        .map_err(|_| Error::new("CALLBACK_IO"))?;
                    stream
                        .set_read_timeout(Some(Duration::from_millis(25)))
                        .map_err(|_| Error::new("CALLBACK_IO"))?;
                    stream
                        .set_write_timeout(Some(Duration::from_millis(100)))
                        .map_err(|_| Error::new("CALLBACK_IO"))?;
                    let mut bytes = zeroize::Zeroizing::new(Vec::new());
                    while !bytes.ends_with(b"\r\n\r\n") {
                        if cancel() {
                            return Err(Error::new("CANCELLED"));
                        }
                        if Instant::now() >= end {
                            return Err(Error::new("CALLBACK_TIMEOUT"));
                        }
                        if bytes.len() >= 8192 {
                            return Err(Error::new("CALLBACK_LIMIT"));
                        }
                        let mut one = [0];
                        match stream.read(&mut one) {
                            Ok(1) => bytes.push(one[0]),
                            Ok(_) => return Err(Error::new("CALLBACK_INCOMPLETE")),
                            Err(e)
                                if matches!(
                                    e.kind(),
                                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                                ) =>
                            {
                                continue;
                            }
                            Err(_) => return Err(Error::new("CALLBACK_IO")),
                        }
                    }
                    let parsed = self.parse(&bytes,expected);
                    // The HTTP status acknowledges the redirect. Only the parsed outcome
                    // below can supply a code to the exchange.
                    let (status, key, bound) = match &parsed {
                        Ok(_) => ("200 OK", "browser.done", expected.is_some()),
                        Err(e) if e.code == "CALLBACK_DECLINED" => ("200 OK", "browser.cancel", expected.is_some()),
                        Err(e) => match CallbackIssue::from_code(e.code) {
                            Some(issue) => ("400 Bad Request", issue.message_key(), expected.is_some()),
                            None => ("400 Bad Request", "browser.unknown", false),
                        }
                    };
                    let message = ptds_app::ui_locale::browser_text(if bound { self.language } else { None }, key);
                    let _ = write!(stream,
                        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{message}",
                        message.len());
                    return parsed;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(_) => return Err(Error::new("CALLBACK_IO")),
            }
        }
    }
    fn parse(&self, bytes: &[u8], expected: Option<&[u8]>) -> Result<CallbackCode> {
        let text = std::str::from_utf8(bytes).map_err(|_| Error::new("CALLBACK_FORMAT"))?;
        let mut lines = text.split("\r\n");
        let parts = lines.next().unwrap_or("").split(' ').collect::<Vec<_>>();
        if parts.len() != 3
            || parts[0] != "GET"
            || parts[2] != "HTTP/1.1"
            || parts[1].split_once('?').map(|(path,_)| path) != Some(self.path)
        {
            return Err(Error::new("CALLBACK_FORMAT"));
        }
        let mut host = None;
        for line in lines.filter(|s| !s.is_empty()) {
            let (k, v) = line
                .split_once(':')
                .ok_or_else(|| Error::new("CALLBACK_FORMAT"))?;
            if k.eq_ignore_ascii_case("host") && host.replace(v.trim()).is_some() {
                return Err(Error::new("CALLBACK_FORMAT"));
            }
            if k.eq_ignore_ascii_case("content-length")
                || k.eq_ignore_ascii_case("transfer-encoding")
            {
                return Err(Error::new("CALLBACK_FORMAT"));
            }
        }
        if host != Some(self.authority.as_str()) {
            return Err(Error::new("CALLBACK_HOST"));
        }
        let url = oauth2::url::Url::parse(&format!("http://{}{}", self.authority, parts[1]))
            .map_err(|_| Error::new("CALLBACK_FORMAT"))?;
        if url.fragment().is_some() || url.path() != self.path {
            return Err(Error::new("CALLBACK_FORMAT"));
        }
        let mut state = None;
        let mut code = None;
        let mut scope = None;
        let mut denial = None;
        let mut issuer = None;
        let direct_oura = expected.is_some() && self.path == "/oauth/oura/callback";
        let direct_eight = expected.is_some() && self.path == "/oauth/eight-sleep/callback";
        let whoop_scopes = self.whoop_scopes.as_deref().filter(|_| {
            expected.is_some() && (self.path == "/oauth/whoop/callback" || direct_eight)
        });
        use ptds_app::connect_contract::{OURA_API_ISSUER, OURA_API_SCOPE, OURA_MOI_ISSUER};
        let expected_scope = if self.expected_issuer.is_some_and(|pin|
            pin.advertised && matches!(pin.identifier, OURA_API_ISSUER | OURA_MOI_ISSUER)
        ) { OURA_API_SCOPE } else { "daily" };
        let mut issue = None;
        for (k, v) in url.query_pairs() {
            if v.is_empty() || v.len() > 4096 || v.chars().any(char::is_control) {
                return Err(Error::new("CALLBACK_FORMAT"));
            }
            let slot = match k.as_ref() {
                "state" => &mut state,
                "code" => &mut code,
                "iss" if direct_oura || direct_eight => &mut issuer,
                "scope" if direct_oura || whoop_scopes.is_some() => &mut scope,
                "error" if expected.is_some() && v == "access_denied" => &mut denial,
                field if direct_oura => {
                    // A vendor error or bad scope takes precedence over incidental
                    // fields, regardless of order. Classify only after checking state.
                    issue = issue.max(Some(CallbackIssue::field(field)));
                    continue;
                }
                _ => return Err(Error::new("CALLBACK_DENIED")),
            };
            if slot
                .replace(Secret::new(v.into_owned().into_bytes())?)
                .is_some()
            {
                return Err(Error::new("CALLBACK_DUPLICATE"));
            }
        }
        let state = state.ok_or_else(|| Error::new("CALLBACK_STATE_MISSING"))?;
        if expected.is_some_and(|v|v != state.0.as_slice()) { return Err(Error::new("STATE_BINDING_REJECTED")); }
        if let (Some(requested), Some(returned)) = (whoop_scopes, &scope) {
            let mut names: Vec<_> = returned.0.split(|b| *b == b' ').collect();
            names.sort_unstable();
            if !names.into_iter().eq(requested.iter().map(String::as_bytes)) {
                return Err(Error::new(CallbackIssue::Scope.code()));
            }
        }
        if direct_eight && issuer.as_ref().map(|value|value.0.as_slice()) != self.expected_issuer.map(|pin|pin.identifier.as_bytes()) {
            return Err(Error::new(CallbackIssue::IssuerBinding.code()));
        }
        if direct_oura {
            let scope_bytes = scope.as_ref().map(|v| v.0.as_slice());
            let scope_kind = scope_bytes.map_or(ScopeClass::Missing, |v| ScopeClass::classify(
                std::str::from_utf8(v).unwrap_or("").split(' ')));
            self.observed.set((IssuerClass::classify(issuer.as_ref().map(|v| v.0.as_slice())), scope_kind));
            if scope_bytes.is_some_and(|value| value != expected_scope.as_bytes()) {
                issue = issue.max(Some(CallbackIssue::Scope));
            }
            if let Some(pin) = self.expected_issuer {
                // query_pairs applied form decoding once. RFC 9207 uses simple
                // string comparison; URL normalization would change identity.
                let bound = match issuer {
                    Some(value) => value.0.as_slice() == pin.identifier.as_bytes(),
                    None => !pin.advertised,
                };
                if !bound { return Err(Error::new(CallbackIssue::IssuerBinding.code())); }
            } else if issuer.is_some() {
                issue = issue.max(Some(CallbackIssue::IssuerField));
            }
        }
        if let Some(issue) = issue {
            return Err(Error::new(issue.code()));
        }
        if denial.is_some() {
            return Err(Error::new(if code.is_none() && scope.is_none() { "CALLBACK_DECLINED" } else { "CALLBACK_FORMAT" }));
        }
        Ok(CallbackCode {
            state,
            code: code.ok_or_else(|| Error::new("CALLBACK_CODE_MISSING"))?,
        })
    }
}

#[cfg(test)]
mod whoop_scope_tests {
    use super::*;

    fn outcome(scopes: &[&str], query: &str, expected: Option<&[u8]>) -> Option<&'static str> {
        let callback = Callback::bind_provider(0, "WHOOP").unwrap().with_whoop_scopes(scopes);
        let request = format!("GET {}?{query} HTTP/1.1\r\nHost: {}\r\n\r\n", callback.path, callback.authority);
        callback.parse(request.as_bytes(), expected).err().map(|error| error.code)
    }

    #[test]
    fn echo_is_optional_and_bound_to_this_requests_scopes() {
        let requested = ["offline", "read:sleep"];
        for suffix in ["", "&scope=read%3Asleep%20offline", "&scope=offline+read%3Asleep"] {
            assert_eq!(outcome(&requested, &format!("state=test&code=sample{suffix}"), Some(b"test")), None);
        }
        for echo in ["offline", "offline+read:sleep+read:cycles", "offline+read:sleep+offline",
                     "Offline+read:sleep", "offline++read:sleep", "offline+read%253Asleep"] {
            assert_eq!(outcome(&requested, &format!("state=test&code=sample&scope={echo}"), Some(b"test")),
                       Some("CALLBACK_SCOPE_NOT_APPROVED"));
        }
    }

    #[test]
    fn echo_cannot_replace_attempt_binding_or_duplicate_a_field() {
        let requested = ["read:sleep"];
        let query = "state=test&code=sample&scope=read:sleep";
        assert_eq!(outcome(&requested, query, Some(b"other")), Some("STATE_BINDING_REJECTED"));
        assert_eq!(outcome(&requested, query, None), Some("CALLBACK_DENIED"));
        assert_eq!(outcome(&requested, &format!("{query}&%73cope=read:sleep"), Some(b"test")), Some("CALLBACK_DUPLICATE"));
        assert_eq!(outcome(&requested, "state=test&error=access_denied", Some(b"test")), Some("CALLBACK_DECLINED"));
    }
}

#[cfg(test)]
mod issuer_tests {
    use super::*;

    const ID: &str = "https://issuer.example.invalid/tenant";

    fn outcome(query: &str, pin: Option<ExpectedIssuer>) -> Option<&'static str> {
        let callback = Callback::bind(0).unwrap().with_issuer(pin);
        let request = format!("GET {}?{query} HTTP/1.1\r\nHost: {}\r\n\r\n", callback.path, callback.authority);
        callback.parse(request.as_bytes(), Some(b"attempt")).err().map(|error| error.code)
    }

    #[test]
    fn advertised_issuer_is_required_for_both_code_and_decline() {
        let pin = Some(ExpectedIssuer { identifier: ID, advertised: true });
        for (result, expected) in [("code=fictitious", None), ("error=access_denied", Some("CALLBACK_DECLINED"))] {
            let query = format!("state=attempt&{result}");
            assert_eq!(outcome(&query, pin), Some("CALLBACK_ISSUER_BINDING"));
            assert_eq!(outcome(&format!("{query}&iss=https%3A%2F%2Fissuer.example.invalid%2Ftenant"), pin), expected);
        }
    }

    #[test]
    fn exact_identifier_and_original_attempt_are_both_required() {
        let pin = Some(ExpectedIssuer { identifier: ID, advertised: true });
        for other in [
            "https://ISSUER.example.invalid/tenant", "https://issuer.example.invalid:443/tenant",
            "https://issuer.example.invalid/tenant/", "https://issuer.example.invalid/other",
            "https://issuer.example.invalid/tenant%3Fa%3Db", "https://issuer.example.invalid/tenant%23a",
            "http://issuer.example.invalid/tenant", "https%253A%252F%252Fissuer.example.invalid%252Ftenant",
        ] {
            assert_eq!(outcome(&format!("state=attempt&code=fictitious&iss={other}"), pin), Some("CALLBACK_ISSUER_BINDING"));
        }
        assert_eq!(outcome(&format!("state=other&code=fictitious&iss={ID}"), pin), Some("STATE_BINDING_REJECTED"));
        assert_eq!(outcome(&format!("state=attempt&code=fictitious&iss={ID}&%69ss={ID}"), pin), Some("CALLBACK_DUPLICATE"));
        assert_eq!(outcome("state=attempt&code=fictitious&iss=", pin), Some("CALLBACK_FORMAT"));
        assert_eq!(outcome(&format!("state=attempt&code=fictitious&iss={ID}&scope=other"), pin), Some("CALLBACK_SCOPE_NOT_APPROVED"));
        assert_eq!(outcome(&format!("state=attempt&code=fictitious&iss={ID}&unrecognized=value"), pin), Some("CALLBACK_UNEXPECTED_PARAMETER"));
    }

    #[test]
    fn unconfigured_server_cannot_learn_an_issuer_from_the_response() {
        for id in [ID, "https://api.ouraring.com", "https://moi.ouraring.com/oauth/v2/ext/oauth-anonymous"] {
            assert_eq!(outcome(&format!("state=attempt&code=fictitious&iss={id}"), None), Some("CALLBACK_ISSUER_PARAMETER"));
        }
        assert_eq!(outcome("state=attempt&code=fictitious", None), None);
    }
}
