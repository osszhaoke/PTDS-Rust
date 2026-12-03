#![cfg(feature = "storage")]
#[path = "../src/oura.rs"]
pub mod oura;
#[path = "../src/oura_credentials.rs"]
pub mod oura_credentials;
#[path = "../src/oura_http.rs"]
pub mod oura_http;
use oauth2::{HttpRequest, HttpResponse, PkceCodeChallenge, PkceCodeVerifier, http};
use oura_credentials::{Secret, Vault};
use oura_http::{TransportFailure, Wire};
use ptds_app::{
    Error, Result,
    commands::Session,
    ports::{Clock, Ids},
    provider_api::{Collection, FetchPlan, PageRequest, Transport, Window},
};
use ptds_sqlite::{HostStorageScope, Store, encryption::DataKey};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    sync::atomic::{AtomicU64, Ordering},
};
struct I(AtomicU64);
impl Ids for I {
    fn next(&self) -> Result<String> {
        Ok(format!("{:032x}", self.0.fetch_add(1, Ordering::SeqCst)))
    }
}
struct C(Cell<u64>);
impl Clock for C {
    fn millis(&self) -> u64 {
        self.0.get()
    }
    fn utc(&self) -> String {
        "2026-11-12T00:00:00Z".into()
    }
}
#[derive(Default)]
struct V {
    items: BTreeMap<String, Vec<u8>>,
    fail: bool,
}
impl Vault for V {
    fn load(&self, key: &str) -> Result<Secret> {
        if self.fail {
            return Err(Error::new("CREDENTIAL_STORE_UNAVAILABLE"));
        }
        Secret::new(
            self.items
                .get(key)
                .ok_or_else(|| Error::new("CREDENTIAL_MISSING"))?
                .clone(),
        )
    }
    fn save(&mut self, key: &str, s: &Secret) -> Result<()> {
        if self.fail {
            return Err(Error::new("CREDENTIAL_STORE_UNAVAILABLE"));
        }
        self.items.insert(key.into(), s.0.to_vec());
        Ok(())
    }
    fn erase(&mut self, key: &str) -> Result<()> {
        if self.fail {
            return Err(Error::new("CREDENTIAL_STORE_UNAVAILABLE"));
        }
        self.items
            .remove(key)
            .ok_or_else(|| Error::new("CREDENTIAL_MISSING"))?;
        Ok(())
    }
}
struct W {
    calls: Cell<usize>,
    status: u16,
    body: Vec<u8>,
    challenge: RefCell<Option<String>>,
    lost: bool,
}
impl W {
    fn good() -> Self {
        Self{calls:Cell::new(0),status:200,body:br#"{"access_token":"SYNTHETIC-ACCESS-CANARY","refresh_token":"SYNTHETIC-REFRESH-CANARY","token_type":"bearer","scope":"daily","expires_in":3600}"#.to_vec(),challenge:RefCell::new(None),lost:false}
    }
}
impl Wire for W {
    fn send(
        &self,
        r: HttpRequest,
        max: usize,
        timeout: u64,
        cancel: &dyn Fn() -> bool,
    ) -> std::result::Result<HttpResponse, TransportFailure> {
        self.calls.set(self.calls.get() + 1);
        assert!(!cancel());
        assert!(max <= 1048576);
        assert_eq!(timeout, 30000);
        assert_eq!(r.uri().scheme_str(), Some("https"));
        assert_eq!(r.uri().host(), Some("api.ouraring.com"));
        if let Some(challenge) = self.challenge.borrow().as_ref() {
            let pairs: BTreeMap<_, _> = oauth2::url::form_urlencoded::parse(r.body())
                .into_owned()
                .collect();
            assert!(pairs.contains_key("code_verifier"));
            assert_eq!(
                PkceCodeChallenge::from_code_verifier_sha256(&PkceCodeVerifier::new(
                    pairs["code_verifier"].clone()
                ))
                .as_str(),
                challenge
            );
            assert_eq!(pairs["client_id"], "SYNTHETIC-CLIENT");
            assert_eq!(pairs["redirect_uri"], "http://127.0.0.1:8765/callback");
        }
        if self.lost {
            return Err(TransportFailure);
        }
        Ok(http::Response::builder()
            .status(self.status)
            .header("content-type", "application/json")
            .body(self.body.clone())
            .unwrap())
    }
}
static OBJECTS: AtomicU64 = AtomicU64::new(0);
fn object_label(kind: &str) -> String {
    let run = std::process::id().to_string();
    format!(
        "ofx25-{run}-{kind}-{}",
        OBJECTS.fetch_add(1, Ordering::SeqCst)
    )
}
fn setup() -> (Store, Session, I, C, oura::Client, oura::Binding) {
    let (_, store, session, ids, clock, client, binding) = setup_with_path();
    (store, session, ids, clock, client, binding)
}
fn setup_with_path() -> (
    std::path::PathBuf,
    Store,
    Session,
    I,
    C,
    oura::Client,
    oura::Binding,
) {
    let root = std::path::Path::new(
        "/Users/osszhaoke/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/real-implement-20261113-r01",
    );
    for category in ["spaces", "exports", "backups", "fixtures"] {
        std::fs::create_dir_all(root.join(category)).unwrap();
    }
    let scope = HostStorageScope::o3_synthetic(root).unwrap();
    let path = scope.target("spaces", &object_label("oauth")).unwrap();
    let ids = I(AtomicU64::new(100));
    let creation = Session::new_in_branch(
        ids.next().unwrap(),
        ids.next().unwrap(),
        ids.next().unwrap(),
        1,
        &ids,
    )
    .unwrap();
    let mut action = creation
        .prepare_profile_action(
            "CREATE_SPACE",
            serde_json::json!({"target":path.to_str().unwrap()}),
            &ptds_app::provider_admission::AssetProfile::synthetic(),
            &mut R,
            &ids,
            &C(Cell::new(1)),
        )
        .unwrap();
    let mut s = Store::create_admitted(
        scope,
        &path,
        &ids,
        &DataKey::local(vec![9; 32]).unwrap(),
        &creation,
        &mut action,
        &C(Cell::new(1)),
    )
    .unwrap();
    let session = s.session(&ids).unwrap();
    let b = oura::Binding {
        context: session.context().unwrap().clone(),
        connection_id: ids.next().unwrap(),
        generation: "1".into(),
    };
    (
        path,
        s,
        session,
        ids,
        C(Cell::new(1)),
        oura::Client {
            client_id: "SYNTHETIC-CLIENT".into(),
            secret: Secret::new(b"SYNTHETIC-CLIENT-SECRET".to_vec()).unwrap(),
            registered_redirect: "http://127.0.0.1:8765/callback".into(),
        },
        b,
    )
}
fn begin(
    o: &mut oura::OAuth,
    c: &oura::Client,
    b: &oura::Binding,
    clock: &C,
) -> BTreeMap<String, String> {
    let secret = o
        .begin(
            c,
            oura::Binding {
                context: b.context.clone(),
                connection_id: b.connection_id.clone(),
                generation: b.generation.clone(),
            },
            clock,
        )
        .unwrap();
    let u = oauth2::url::Url::parse(std::str::from_utf8(&secret.0).unwrap()).unwrap();
    assert_eq!(u.host_str(), Some("cloud.ouraring.com"));
    let pairs: BTreeMap<_, _> = u.query_pairs().into_owned().collect();
    assert_eq!(pairs["scope"], "daily");
    assert_eq!(pairs["code_challenge_method"], "S256");
    assert!(!pairs.contains_key("client_secret"));
    pairs
}
fn code() -> Secret {
    Secret::new(b"SYNTHETIC-CODE".to_vec()).unwrap()
}
#[test]
fn pkce_exchange_scope_and_refresh_are_non_cli_and_queryable() {
    let (mut s, se, ids, c, client, b) = setup();
    let mut o = oura::OAuth::default();
    let params = begin(&mut o, &client, &b, &c);
    let wire = W::good();
    *wire.challenge.borrow_mut() = Some(params["code_challenge"].clone());
    let mut vault = V::default();
    let id = ids.next().unwrap();
    assert_eq!(
        o.exchange(
            &client,
            &b,
            &params["state"],
            code(),
            &mut s,
            &se,
            &id,
            &mut vault,
            &wire,
            &c,
            &|| false
        )
        .unwrap()["state"],
        "PUBLISHED"
    );
    assert_eq!(wire.calls.get(), 1);
    assert!(
        o.exchange(
            &client,
            &b,
            &params["state"],
            code(),
            &mut s,
            &se,
            &ids.next().unwrap(),
            &mut vault,
            &wire,
            &c,
            &|| false
        )
        .is_err()
    );
    assert_eq!(wire.calls.get(), 1);
    *wire.challenge.borrow_mut() = None;
    let next = ids.next().unwrap();
    assert_eq!(
        o.refresh(
            &client,
            &b,
            &mut s,
            &se,
            &next,
            &mut vault,
            &wire,
            &c,
            &|| false
        )
        .unwrap()["state"],
        "PUBLISHED"
    );
    assert_eq!(wire.calls.get(), 2);
    o.disconnect(&b, &mut vault, &mut s, &se, &c).unwrap();
    assert!(vault.items.is_empty());
    assert!(
        o.refresh(
            &client,
            &b,
            &mut s,
            &se,
            &ids.next().unwrap(),
            &mut vault,
            &wire,
            &c,
            &|| false
        )
        .is_err()
    );
    s.close().unwrap();
}
#[test]
fn wrong_expired_reused_state_and_changed_context_call_no_wire() {
    for mode in ["wrong", "expired", "generation", "context", "cancel"] {
        let (mut s, se, ids, c, client, mut b) = setup();
        let mut o = oura::OAuth::default();
        let p = begin(&mut o, &client, &b, &c);
        let wire = W::good();
        match mode {
            "expired" => c.0.set(300001),
            "generation" => b.generation = "2".into(),
            "context" => b.context.space = "f".repeat(32),
            _ => (),
        };
        let state = if mode == "wrong" {
            "wrong"
        } else {
            &p["state"]
        };
        assert!(
            o.exchange(
                &client,
                &b,
                state,
                code(),
                &mut s,
                &se,
                &ids.next().unwrap(),
                &mut V::default(),
                &wire,
                &c,
                &|| mode == "cancel"
            )
            .is_err()
        );
        assert_eq!(wire.calls.get(), 0);
        assert!(
            o.exchange(
                &client,
                &b,
                &p["state"],
                code(),
                &mut s,
                &se,
                &ids.next().unwrap(),
                &mut V::default(),
                &wire,
                &c,
                &|| false
            )
            .is_err()
        );
        assert_eq!(wire.calls.get(), 0);
        s.close().unwrap();
    }
}
#[test]
fn scope_escalation_wrong_verifier_and_redirect_never_publish_token() {
    for mode in ["extra", "wrong-verifier", "redirect", "oversize"] {
        let (mut s, se, ids, c, client, b) = setup();
        let mut o = oura::OAuth::default();
        let p = begin(&mut o, &client, &b, &c);
        let mut wire = W::good();
        match mode{"extra"=>wire.body=br#"{"access_token":"SYNTHETIC","refresh_token":"SYNTHETIC","token_type":"bearer","scope":"daily personal"}"#.to_vec(),"wrong-verifier"=>{wire.status=400;wire.body=br#"{"error":"invalid_grant"}"#.to_vec();},"redirect"=>wire.status=302,_=>wire.body=vec![b'x';65537]};
        let mut vault = V::default();
        let id = ids.next().unwrap();
        assert!(
            o.exchange(
                &client,
                &b,
                &p["state"],
                code(),
                &mut s,
                &se,
                &id,
                &mut vault,
                &wire,
                &c,
                &|| false
            )
            .is_err()
        );
        assert!(vault.items.is_empty());
        assert_eq!(
            s.request_status(&se, &id, &c.utc()).unwrap()["state"],
            "DELIVERY_UNKNOWN"
        );
        s.close().unwrap();
    }
}
#[test]
fn refresh_response_loss_invalidates_old_secret_no_retry_even_new_owner() {
    let (mut s, se, ids, c, client, b) = setup();
    let mut o = oura::OAuth::default();
    let p = begin(&mut o, &client, &b, &c);
    let mut wire = W::good();
    let mut vault = V::default();
    o.exchange(
        &client,
        &b,
        &p["state"],
        code(),
        &mut s,
        &se,
        &ids.next().unwrap(),
        &mut vault,
        &wire,
        &c,
        &|| false,
    )
    .unwrap();
    wire.lost = true;
    let id = ids.next().unwrap();
    assert!(
        o.refresh(
            &client,
            &b,
            &mut s,
            &se,
            &id,
            &mut vault,
            &wire,
            &c,
            &|| false
        )
        .is_err()
    );
    assert_eq!(
        s.request_status(&se, &id, &c.utc()).unwrap()["state"],
        "DELIVERY_UNKNOWN"
    );
    let calls = wire.calls.get();
    assert!(
        o.refresh(
            &client,
            &b,
            &mut s,
            &se,
            &ids.next().unwrap(),
            &mut vault,
            &wire,
            &c,
            &|| false
        )
        .is_err()
    );
    assert!(
        oura::OAuth::default()
            .refresh(
                &client,
                &b,
                &mut s,
                &se,
                &ids.next().unwrap(),
                &mut vault,
                &wire,
                &c,
                &|| false
            )
            .is_err()
    );
    assert_eq!(wire.calls.get(), calls);
    assert!(vault.items.is_empty());
    s.close().unwrap();
}
#[test]
fn vault_failure_never_falls_back_or_publishes() {
    let (mut s, se, ids, c, client, b) = setup();
    let mut o = oura::OAuth::default();
    let p = begin(&mut o, &client, &b, &c);
    let wire = W::good();
    let id = ids.next().unwrap();
    let mut v = V {
        fail: true,
        ..Default::default()
    };
    assert!(
        o.exchange(
            &client,
            &b,
            &p["state"],
            code(),
            &mut s,
            &se,
            &id,
            &mut v,
            &wire,
            &c,
            &|| false
        )
        .is_err()
    );
    assert!(v.items.is_empty());
    assert_eq!(
        s.request_status(&se, &id, &c.utc()).unwrap()["state"],
        "DELIVERY_UNKNOWN"
    );
    s.close().unwrap();
}
#[test]
fn no_real_client_or_unregistered_callback_admitted() {
    let (s, _, _, c, mut client, b) = setup();
    client.client_id = "REAL-CLIENT".into();
    assert!(oura::OAuth::default().begin(&client, b, &c).is_err());
    s.close().unwrap();
}
#[test]
fn projected_get_fixed_host_limits_cancel_status_and_no_retry() {
    let (mut s, se, ids, c, _, b) = setup();
    let p = FetchPlan {
        context: b.context,
        connection_id: b.connection_id,
        connection_generation: "1".into(),
        request_id: ids.next().unwrap(),
        permission_id: ids.next().unwrap(),
        permission_revision: "1".into(),
        window: Window {
            start_day: "2026-11-05".into(),
            end_day: "2026-11-11".into(),
            last_completed_vendor_day: "2026-11-11".into(),
        },
        nature: "SYNTHETIC".into(),
        admission_digest: None,
    };
    let mut w = W::good();
    w.status = 429;
    let access = Secret::new(b"SYNTHETIC-ACCESS".to_vec()).unwrap();
    let mut pages = oura_http::Pages {
        wire: &w,
        access: &access,
    };
    let request = || PageRequest {
        plan: &p,
        collection: Collection::DailyActivity,
        next_token: Some("a&host=evil"),
        fields: Collection::DailyActivity.fields(),
        max_bytes: 1048576,
    };
    assert_eq!(
        pages.page(request(), &|| false).unwrap_err().code,
        "PROVIDER_RATE_LIMIT"
    );
    assert_eq!(w.calls.get(), 1);
    assert_eq!(
        pages.page(request(), &|| true).unwrap_err().code,
        "CANCELLED"
    );
    assert_eq!(w.calls.get(), 1);
    assert!(s.page(&se, 0, &c.utc()).unwrap().is_empty());
    s.close().unwrap();
}
#[test]
fn mac_platform_vault_own_synthetic_entry_roundtrip_and_erase() {
    let id = format!(
        "synthetic-vault-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let key = oura_credentials::namespace(&id, "TEST", "CANARY");
    let mut v = oura_credentials::PlatformVault;
    assert!(v.load(&key).is_err());
    let s = Secret::new(b"SYNTHETIC-KEYRING-CANARY".to_vec()).unwrap();
    v.save(&key, &s).unwrap();
    assert_eq!(v.load(&key).unwrap().0, s.0);
    v.erase(&key).unwrap();
    assert_eq!(v.load(&key).unwrap_err().code, "CREDENTIAL_MISSING");
}

#[test]
fn platform_failure_diagnostic_own_entry_only() {
    let key = oura_credentials::namespace(&object_label("D040-DIAGNOSTIC"), "DIAGNOSTIC", "KEY");
    let e = keyring::Entry::new("PTDS-Rust-Oura-O3-SYNTHETIC-20261112", &key).unwrap();
    let r = e.set_secret(b"SYNTHETIC-DIAGNOSTIC-CANARY");
    if let Err(err) = &r {
        eprintln!("PLATFORM_OPERATION=set_own_synthetic_entry ERROR={err}");
    }
    assert!(r.is_ok());
    e.delete_credential().unwrap();
}

#[test]
fn oauth_and_local_permission_share_a_connection_without_cli() {
    struct Review;
    impl ptds_app::ports::Review for Review {
        fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ptds_app::ports::ReviewKind> {
            Ok(ptds_app::ports::ReviewKind::Engineering)
        }
    }
    struct PW(Cell<usize>);
    impl Wire for PW {
        fn send(
            &self,
            r: HttpRequest,
            max: usize,
            timeout: u64,
            cancel: &dyn Fn() -> bool,
        ) -> std::result::Result<HttpResponse, TransportFailure> {
            assert_eq!(r.method(), http::Method::GET);
            assert_eq!(max, 1048576);
            assert_eq!(timeout, 30000);
            assert!(!cancel());
            assert_eq!(
                r.headers()["authorization"],
                "Bearer SYNTHETIC-ACCESS-CANARY"
            );
            self.0.set(self.0.get() + 1);
            let fixture: serde_json::Value = serde_json::from_str(include_str!(
                "../../../tests/fixtures/r02/oura-provider.json"
            ))
            .unwrap();
            let label = r.uri().path().rsplit('/').next().unwrap();
            let page = fixture["pages"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["collection"] == label)
                .unwrap();
            Ok(http::Response::builder()
                .status(200)
                .body(page["raw"].as_str().unwrap().as_bytes().to_vec())
                .unwrap())
        }
    }
    let (mut store, se, ids, c, client, b) = setup();
    let mut oauth = oura::OAuth::default();
    let params = begin(&mut oauth, &client, &b, &c);
    let wire = W::good();
    let mut vault = V::default();
    oauth
        .exchange(
            &client,
            &b,
            &params["state"],
            code(),
            &mut store,
            &se,
            &ids.next().unwrap(),
            &mut vault,
            &wire,
            &c,
            &|| false,
        )
        .unwrap();
    let access = oura::access_token(&b, &vault, &mut store, &se, &c).unwrap();
    let mut service = oura::Ingest::default();
    let pages = PW(Cell::new(0));
    let mut transport = oura_http::Pages {
        wire: &pages,
        access: &access,
    };
    assert!(
        service
            .sync(&mut store, &se, &mut transport, &ids, &c, &|| false)
            .is_err()
    );
    assert_eq!(pages.0.get(), 0);
    service
        .start_connection(
            &mut store,
            &se,
            &b,
            Window {
                start_day: "2026-11-05".into(),
                end_day: "2026-11-11".into(),
                last_completed_vendor_day: "2026-11-11".into(),
            },
            &mut Review,
            &ids,
            &c,
        )
        .unwrap();
    let result = service
        .sync(&mut store, &se, &mut transport, &ids, &c, &|| false)
        .unwrap();
    assert_eq!(result["state"], "COMMITTED");
    assert_eq!(result["receipt"]["plan"]["connection_id"], b.connection_id);
    assert_eq!(pages.0.get(), 2);
    assert_eq!(
        service.query(&mut store, &se, &c).unwrap()["receipt"],
        result["receipt"]
    );
    let key = token_key(&b);
    let mut raw: serde_json::Value = serde_json::from_slice(&vault.items[&key]).unwrap();
    raw["connection_id"] = serde_json::json!(ids.next().unwrap());
    vault.items.insert(key, serde_json::to_vec(&raw).unwrap());
    assert!(oura::access_token(&b, &vault, &mut store, &se, &c).is_err());
    store.close().unwrap();
}

// D025: stable account authority is checked against the Store, not credential claims.
fn token_key(b: &oura::Binding) -> String {
    oura_credentials::TokenBinding::new(&b.context, &b.connection_id, &b.generation)
        .unwrap()
        .key()
        .unwrap()
}
struct R;
impl ptds_app::ports::Review for R {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ptds_app::ports::ReviewKind> {
        Ok(ptds_app::ports::ReviewKind::Engineering)
    }
}
#[allow(clippy::too_many_arguments)]
fn authorize(
    s: &mut Store,
    se: &Session,
    ids: &I,
    c: &C,
    client: &oura::Client,
    b: &oura::Binding,
    vault: &mut dyn Vault,
    wire: &dyn Wire,
) -> String {
    let mut oauth = oura::OAuth::default();
    let p = begin(&mut oauth, client, b, c);
    let id = ids.next().unwrap();
    let status = oauth
        .exchange(
            client,
            b,
            &p["state"],
            code(),
            s,
            se,
            &id,
            vault,
            wire,
            c,
            &|| false,
        )
        .unwrap();
    assert_eq!(status["state"], "PUBLISHED");
    assert_eq!(status["authorization_context"]["branch"], b.context.branch);
    assert_eq!(status["authorization_context"]["epoch"], b.context.epoch);
    id
}
fn portable_restore(s: &mut Store, se: &Session, ids: &I, c: &C) -> (Store, Session) {
    use ptds_app::canonical;
    use serde_json::json;
    let scope = s.scope().clone();
    let label = object_label("restore");
    let dest = scope.target("backups", &label).unwrap();
    let mut action=se.prepare_action("BACKUP",json!({"scope":"COMPLETE_SPACE","target":dest.to_str().unwrap(),"data_revision":s.revision_for_confirmation().unwrap(),"history_revision":s.history_for_confirmation().unwrap()}),&mut R,ids,c).unwrap();
    let m = s.begin_maintenance(se, &mut action, c).unwrap();
    let staging = scope
        .root()
        .join("backups")
        .join(format!(".partial-{}", m.id()));
    std::fs::create_dir(&staging).unwrap();
    let portable =
        DataKey::recovery_phrase(b"SYNTHETIC D025 independent portable recovery phrase".to_vec())
            .unwrap();
    let newkey = DataKey::local(vec![29; 32]).unwrap();
    let manifest = s
        .backup_encrypted(&m, &staging, &|| false, &portable)
        .unwrap();
    let bytes = canonical::bytes(&manifest).unwrap();
    std::fs::write(staging.join("manifest.json"), &bytes).unwrap();
    std::fs::rename(&staging, &dest).unwrap();
    s.finish_maintenance(
        m,
        "PUBLISHED",
        Some(&canonical::digest("export/1", &manifest).unwrap()),
    )
    .unwrap();
    let target = scope.target("spaces", &label).unwrap();
    let mut action = se
        .prepare_action(
            "RESTORE",
            json!({"target":target.to_str().unwrap(),"manifest_sha256":canonical::sha256(&bytes)}),
            &mut R,
            ids,
            c,
        )
        .unwrap();
    Store::restore_encrypted(
        scope.clone(),
        &dest,
        &target,
        se,
        &mut action,
        c,
        &|| false,
        &portable,
        &newkey,
    )
    .unwrap();
    let mut restored = Store::open_encrypted(scope, &target, &newkey).unwrap();
    let rs = restored.session(ids).unwrap();
    assert_ne!(rs.context().unwrap().branch, se.context().unwrap().branch);
    assert_ne!(rs.context().unwrap().epoch, se.context().unwrap().epoch);
    (restored, rs)
}
fn rebound(b: &oura::Binding, se: &Session) -> oura::Binding {
    oura::Binding {
        context: se.context().unwrap().clone(),
        connection_id: b.connection_id.clone(),
        generation: b.generation.clone(),
    }
}
fn fixture() -> oura::Fixture {
    oura::Fixture::parse(include_bytes!(
        "../../../tests/fixtures/r02/oura-provider.json"
    ))
    .unwrap()
}
fn window() -> Window {
    Window {
        start_day: "2026-11-05".into(),
        end_day: "2026-11-11".into(),
        last_completed_vendor_day: "2026-11-11".into(),
    }
}
#[test]
fn restored_denial_explicit_reauthorization_and_bidirectional_isolation() {
    let (mut a, sa, ids, c, client, ba) = setup();
    let mut vault = V::default();
    let wa = W::good();
    let old = authorize(&mut a, &sa, &ids, &c, &client, &ba, &mut vault, &wa);
    let mut ingest = oura::Ingest::default();
    ingest
        .start_connection(&mut a, &sa, &ba, window(), &mut R, &ids, &c)
        .unwrap();
    let receipt = ingest
        .sync(&mut a, &sa, &mut fixture(), &ids, &c, &|| false)
        .unwrap();
    let (mut b, sb) = portable_restore(&mut a, &sa, &ids, &c);
    let bb = rebound(&ba, &sb);
    assert_ne!(token_key(&ba), token_key(&bb));
    // Restored history is readable and retains its original authority.
    let history = b.request_status(&sb, &old, &c.utc()).unwrap();
    assert_eq!(history["state"], "PUBLISHED");
    assert_eq!(
        history["authorization_context"]["branch"],
        ba.context.branch
    );
    assert_eq!(b.page(&sb, 0, &c.utc()).unwrap().len(), 4);
    assert_eq!(
        b.request_status(&sb, receipt["request_id"].as_str().unwrap(), &c.utc())
            .unwrap(),
        receipt
    );
    for row in b.page(&sb, 0, &c.utc()).unwrap() {
        assert!(
            b.source(&sb, &row.source_id, &c.utc())
                .unwrap()
                .original
                .is_some()
        );
    }
    let unchanged = vault.items.clone();
    let calls = wa.calls.get();
    let denied = ids.next().unwrap();
    assert!(oura::access_token(&bb, &vault, &mut b, &sb, &c).is_err());
    assert!(
        oura::OAuth::default()
            .refresh(
                &client,
                &bb,
                &mut b,
                &sb,
                &denied,
                &mut vault,
                &wa,
                &c,
                &|| false
            )
            .is_err()
    );
    assert!(
        oura::OAuth::default()
            .disconnect(&bb, &mut vault, &mut b, &sb, &c)
            .is_err()
    );
    assert_eq!(wa.calls.get(), calls);
    assert!(vault.items == unchanged);
    assert_eq!(
        b.request_status(&sb, &denied, &c.utc()).unwrap()["state"],
        "ABSENT_CONFIRMED"
    );
    assert!(oura::access_token(&ba, &vault, &mut a, &sa, &c).is_ok());
    assert_eq!(
        oura::OAuth::default()
            .refresh(
                &client,
                &ba,
                &mut a,
                &sa,
                &ids.next().unwrap(),
                &mut vault,
                &wa,
                &c,
                &|| false
            )
            .unwrap()["state"],
        "PUBLISHED"
    );
    // Retagging old JSON and moving it to B's key is not an authorization.
    let mut copied: serde_json::Value =
        serde_json::from_slice(&vault.items[&token_key(&ba)]).unwrap();
    copied["authority"]["branch"] = serde_json::json!(bb.context.branch);
    copied["authority"]["epoch"] = serde_json::json!(bb.context.epoch);
    vault
        .items
        .insert(token_key(&bb), serde_json::to_vec(&copied).unwrap());
    let before = vault.items.clone();
    let calls = wa.calls.get();
    assert!(oura::access_token(&bb, &vault, &mut b, &sb, &c).is_err());
    assert!(
        oura::OAuth::default()
            .refresh(
                &client,
                &bb,
                &mut b,
                &sb,
                &ids.next().unwrap(),
                &mut vault,
                &wa,
                &c,
                &|| false
            )
            .is_err()
    );
    assert!(
        oura::OAuth::default()
            .disconnect(&bb, &mut vault, &mut b, &sb, &c)
            .is_err()
    );
    assert!(vault.items == before);
    assert_eq!(wa.calls.get(), calls);
    // A new explicit OAuth flow creates B's own credential, using distinguishable canaries.
    let mut wb = W::good();
    wb.body=br#"{"access_token":"SYNTHETIC-B-ACCESS","refresh_token":"SYNTHETIC-B-REFRESH","token_type":"bearer","scope":"daily"}"#.to_vec();
    let original = vault.items[&token_key(&ba)].clone();
    let b_request = authorize(&mut b, &sb, &ids, &c, &client, &bb, &mut vault, &wb);
    assert!(vault.items[&token_key(&ba)] == original);
    assert!(
        oura::access_token(&ba, &vault, &mut a, &sa, &c).unwrap().0
            != oura::access_token(&bb, &vault, &mut b, &sb, &c).unwrap().0
    );
    let before = vault.items.clone();
    let mut cancelled = oura::OAuth::default();
    let _ = begin(&mut cancelled, &client, &bb, &c);
    cancelled.cancel();
    assert!(vault.items == before);
    assert!(
        cancelled
            .refresh(
                &client,
                &bb,
                &mut b,
                &sb,
                &ids.next().unwrap(),
                &mut vault,
                &wb,
                &c,
                &|| false
            )
            .is_err()
    );
    assert_eq!(
        oura::OAuth::default()
            .refresh(
                &client,
                &bb,
                &mut b,
                &sb,
                &ids.next().unwrap(),
                &mut vault,
                &wb,
                &c,
                &|| false
            )
            .unwrap()["state"],
        "PUBLISHED"
    );
    assert!(vault.items[&token_key(&ba)] == original);
    let restored = vault.items[&token_key(&bb)].clone();
    assert_eq!(
        oura::OAuth::default()
            .refresh(
                &client,
                &ba,
                &mut a,
                &sa,
                &ids.next().unwrap(),
                &mut vault,
                &wa,
                &c,
                &|| false
            )
            .unwrap()["state"],
        "PUBLISHED"
    );
    assert!(vault.items[&token_key(&bb)] == restored);
    let original = vault.items[&token_key(&ba)].clone();
    oura::OAuth::default()
        .disconnect(&bb, &mut vault, &mut b, &sb, &c)
        .unwrap();
    assert!(!vault.items.contains_key(&token_key(&bb)));
    assert!(vault.items[&token_key(&ba)] == original);
    assert!(oura::access_token(&ba, &vault, &mut a, &sa, &c).is_ok());
    assert_eq!(
        b.request_status(&sb, &b_request, &c.utc()).unwrap()["state"],
        "PUBLISHED"
    );
    b.close().unwrap();
    a.close().unwrap();
    println!(
        "OFX_RESTORE branch_changed=true old_capability_denied=true no_wire_or_original_mutation=true explicit_b_auth=true both_directions_isolated=true history_and_four_records_preserved=true"
    );
}
#[test]
fn same_space_reopen_keeps_token_authority_but_not_local_save_permission() {
    let (path, mut s, se, ids, c, client, b) = setup_with_path();
    let mut vault = V::default();
    let wire = W::good();
    let token_request = authorize(&mut s, &se, &ids, &c, &client, &b, &mut vault, &wire);
    let mut service = oura::Ingest::default();
    service
        .start_connection(&mut s, &se, &b, window(), &mut R, &ids, &c)
        .unwrap();
    let receipt = service
        .sync(&mut s, &se, &mut fixture(), &ids, &c, &|| false)
        .unwrap();
    let scope = s.scope().clone();
    s.close().unwrap();
    let mut s = Store::open_encrypted(scope, &path, &DataKey::local(vec![9; 32]).unwrap()).unwrap();
    let newse = s.session(&ids).unwrap();
    let newb = rebound(&b, &newse);
    assert_ne!(newb.context.session, b.context.session);
    assert_ne!(newb.context.generation, b.context.generation);
    assert_eq!(newb.context.branch, b.context.branch);
    assert_eq!(newb.context.epoch, b.context.epoch);
    assert_eq!(token_key(&newb), token_key(&b));
    assert!(oura::access_token(&newb, &vault, &mut s, &newse, &c).is_ok());
    assert_eq!(
        s.request_status(&newse, &token_request, &c.utc()).unwrap()["state"],
        "PUBLISHED"
    );
    assert!(
        service
            .sync(&mut s, &newse, &mut fixture(), &ids, &c, &|| false)
            .is_err()
    );
    assert_eq!(
        oura::Ingest::default().status()["state"],
        "NO_LOCAL_PERMISSION"
    );
    assert_eq!(s.page(&newse, 0, &c.utc()).unwrap().len(), 4);
    assert_eq!(
        s.request_status(&newse, receipt["request_id"].as_str().unwrap(), &c.utc())
            .unwrap(),
        receipt
    );
    oura::OAuth::default()
        .refresh(
            &client,
            &newb,
            &mut s,
            &newse,
            &ids.next().unwrap(),
            &mut vault,
            &wire,
            &c,
            &|| false,
        )
        .unwrap();
    s.close().unwrap();
    println!(
        "OFX_REOPEN new_session=true stable_authority=true lawful_token_available=true old_local_permission_denied=true"
    );
}
#[test]
fn changed_claims_wrong_history_legacy_and_forged_session_cannot_authorize() {
    use serde_json::json;
    let (mut s, se, ids, c, client, b) = setup();
    let wire = W::good();
    let mut vault = V::default();
    let request = authorize(&mut s, &se, &ids, &c, &client, &b, &mut vault, &wire);
    let key = token_key(&b);
    let valid = vault.items[&key].clone();
    let record: serde_json::Value = serde_json::from_slice(&valid).unwrap();
    let other = ids.next().unwrap();
    let other_conn = ids.next().unwrap();
    s.provider_token_intent(&se, &other, &other_conn, "1", "EXCHANGE", &c)
        .unwrap();
    s.provider_token_finish(&se, &other, "PUBLISHED", &c)
        .unwrap();
    let mut ingest = oura::Ingest::default();
    let control = ingest
        .start_connection(&mut s, &se, &b, window(), &mut R, &ids, &c)
        .unwrap();
    let mut cases = Vec::new();
    for field in ["space", "principal", "branch", "epoch"] {
        let mut value = record.clone();
        value["authority"][field] = if field == "epoch" {
            json!("999")
        } else {
            json!("f".repeat(32))
        };
        cases.push(value);
    }
    for field in [
        "format",
        "authority",
        "connection_id",
        "generation",
        "request_id",
    ] {
        let mut value = record.clone();
        value.as_object_mut().unwrap().remove(field);
        cases.push(value);
    }
    for (field, value) in [
        ("connection_id", json!(other_conn)),
        ("generation", json!("2")),
        ("request_id", json!(other)),
        ("request_id", control["request_id"].clone()),
        ("request_id", json!("f".repeat(32))),
        ("format", json!("PTDS-OURA-CREDENTIAL/1")),
    ] {
        let mut v = record.clone();
        v[field] = value;
        cases.push(v);
    }
    for value in &cases {
        vault
            .items
            .insert(key.clone(), serde_json::to_vec(value).unwrap());
        let snapshot = vault.items.clone();
        let calls = wire.calls.get();
        assert!(oura::access_token(&b, &vault, &mut s, &se, &c).is_err());
        assert!(
            oura::OAuth::default()
                .refresh(
                    &client,
                    &b,
                    &mut s,
                    &se,
                    &ids.next().unwrap(),
                    &mut vault,
                    &wire,
                    &c,
                    &|| false
                )
                .is_err()
        );
        assert!(
            oura::OAuth::default()
                .disconnect(&b, &mut vault, &mut s, &se, &c)
                .is_err()
        );
        assert!(snapshot == vault.items);
        assert_eq!(wire.calls.get(), calls);
    }
    // Valid bytes placed at an unscoped legacy key never get a compatibility fallback.
    vault.items.remove(&key);
    vault.items.insert(
        oura_credentials::namespace(&b.context.space, &b.connection_id, "TOKEN"),
        valid.clone(),
    );
    assert!(oura::access_token(&b, &vault, &mut s, &se, &c).is_err());
    vault.items.insert(key.clone(), valid.clone());
    // A caller can construct Session, but cannot replace the Store's live host authority.
    let fake = Session::new_in_branch(
        b.context.space.clone(),
        b.context.principal.clone(),
        b.context.branch.clone(),
        b.context.epoch.parse().unwrap(),
        &ids,
    )
    .unwrap();
    let forged = rebound(&b, &fake);
    let snapshot = vault.items.clone();
    let calls = wire.calls.get();
    assert!(oura::access_token(&forged, &vault, &mut s, &fake, &c).is_err());
    assert!(
        oura::OAuth::default()
            .refresh(
                &client,
                &forged,
                &mut s,
                &fake,
                &ids.next().unwrap(),
                &mut vault,
                &wire,
                &c,
                &|| false
            )
            .is_err()
    );
    assert!(
        oura::OAuth::default()
            .disconnect(&forged, &mut vault, &mut s, &fake, &c)
            .is_err()
    );
    assert_eq!(wire.calls.get(), calls);
    assert!(vault.items == snapshot);
    // Move and retag for another connection/generation: the old database operation still disagrees.
    for changed in [
        oura::Binding {
            context: b.context.clone(),
            connection_id: other_conn,
            generation: "1".into(),
        },
        oura::Binding {
            context: b.context.clone(),
            connection_id: b.connection_id.clone(),
            generation: "2".into(),
        },
    ] {
        let mut copied = record.clone();
        copied["connection_id"] = json!(changed.connection_id);
        copied["generation"] = json!(changed.generation);
        vault
            .items
            .insert(token_key(&changed), serde_json::to_vec(&copied).unwrap());
        assert!(oura::access_token(&changed, &vault, &mut s, &se, &c).is_err());
    }
    vault.items.insert(key, valid);
    assert!(oura::access_token(&b, &vault, &mut s, &se, &c).is_ok());
    assert_eq!(
        s.request_status(&se, &request, &c.utc()).unwrap()["state"],
        "PUBLISHED"
    );
    s.close().unwrap();
    println!(
        "OFX_WRONG_BINDING rejected_claim_variants={} legacy_denied=true forged_session_denied=true copied_retagged_denied=true original_valid=true",
        cases.len()
    );
}
#[test]
fn token_namespace_does_not_change_data_key_location_or_material() {
    let (path, s, _, _, _, _, b) = setup_with_path();
    let mut vault = V::default();
    let before = oura_credentials::namespace(path.to_str().unwrap(), "LOCAL_SPACE", "DATA_KEY");
    let expected = ptds_app::canonical::sha256(
        format!(
            "PTDS-O3-SYNTHETIC\0{}\0LOCAL_SPACE\0DATA_KEY",
            path.display()
        )
        .as_bytes(),
    );
    assert_eq!(before, expected);
    oura_credentials::local_data_key(&mut vault, &path, true).unwrap();
    let original = vault.items[&before].clone();
    assert_eq!(original.len(), 32);
    assert_ne!(before, token_key(&b));
    oura_credentials::local_data_key(&mut vault, &path, false).unwrap();
    assert!(vault.items[&before] == original);
    assert!(oura_credentials::local_data_key(&mut vault, &path, true).is_err());
    assert!(vault.items[&before] == original);
    s.close().unwrap();
}

#[test]
fn refresh_loss_save_and_readback_failures_remain_unusable_after_reopen() {
    struct FaultVault {
        base: V,
        mode: &'static str,
        saved: bool,
    }
    impl Vault for FaultVault {
        fn load(&self, key: &str) -> Result<Secret> {
            if self.saved && self.mode == "readback" {
                return Err(Error::new("CREDENTIAL_STORE_UNAVAILABLE"));
            }
            if self.saved && self.mode == "different" {
                return Secret::new(b"SYNTHETIC different readback".to_vec());
            }
            self.base.load(key)
        }
        fn save(&mut self, key: &str, value: &Secret) -> Result<()> {
            if self.mode == "save" {
                return Err(Error::new("CREDENTIAL_STORE_UNAVAILABLE"));
            }
            self.base.save(key, value)?;
            self.saved = true;
            Ok(())
        }
        fn erase(&mut self, key: &str) -> Result<()> {
            self.base.erase(key)
        }
    }
    for mode in ["response_lost", "save", "readback", "different"] {
        let (path, mut s, se, ids, c, client, b) = setup_with_path();
        let mut base = V::default();
        let mut wire = W::good();
        let original = authorize(&mut s, &se, &ids, &c, &client, &b, &mut base, &wire);
        let mut vault = FaultVault {
            base,
            mode,
            saved: false,
        };
        wire.lost = mode == "response_lost";
        let id = ids.next().unwrap();
        let before = wire.calls.get();
        assert!(
            oura::OAuth::default()
                .refresh(
                    &client,
                    &b,
                    &mut s,
                    &se,
                    &id,
                    &mut vault,
                    &wire,
                    &c,
                    &|| false
                )
                .is_err()
        );
        assert_eq!(wire.calls.get(), before + 1);
        vault.mode = "none";
        wire.lost = false;
        assert_eq!(
            s.request_status(&se, &id, &c.utc()).unwrap()["state"],
            "DELIVERY_UNKNOWN"
        );
        assert_eq!(
            s.request_status(&se, &original, &c.utc()).unwrap()["state"],
            "PUBLISHED"
        );
        let calls = wire.calls.get();
        let snapshot = vault.base.items.clone();
        assert!(oura::access_token(&b, &vault, &mut s, &se, &c).is_err());
        assert!(
            oura::OAuth::default()
                .refresh(
                    &client,
                    &b,
                    &mut s,
                    &se,
                    &ids.next().unwrap(),
                    &mut vault,
                    &wire,
                    &c,
                    &|| false
                )
                .is_err()
        );
        assert_eq!(wire.calls.get(), calls);
        assert!(vault.base.items == snapshot);
        let scope = s.scope().clone();
        s.close().unwrap();
        let mut s =
            Store::open_encrypted(scope, &path, &DataKey::local(vec![9; 32]).unwrap()).unwrap();
        let rs = s.session(&ids).unwrap();
        let rb = rebound(&b, &rs);
        assert_eq!(
            s.request_status(&rs, &id, &c.utc()).unwrap()["state"],
            "DELIVERY_UNKNOWN"
        );
        assert!(oura::access_token(&rb, &vault, &mut s, &rs, &c).is_err());
        assert!(
            oura::OAuth::default()
                .refresh(
                    &client,
                    &rb,
                    &mut s,
                    &rs,
                    &ids.next().unwrap(),
                    &mut vault,
                    &wire,
                    &c,
                    &|| false
                )
                .is_err()
        );
        assert_eq!(wire.calls.get(), calls);
        assert!(vault.base.items == snapshot);
        s.close().unwrap();
        println!(
            "OFX_UNKNOWN mode={mode} request_state=DELIVERY_UNKNOWN new_owner_denied=true reopened_denied=true no_retry=true"
        );
    }
}

#[test]
fn generation_change_must_not_leave_previous_capability_active() {
    let (mut s, se, ids, c, client, b) = setup();
    let mut vault = V::default();
    let wire = W::good();
    let first = authorize(&mut s, &se, &ids, &c, &client, &b, &mut vault, &wire);
    let next = oura::Binding {
        context: b.context.clone(),
        connection_id: b.connection_id.clone(),
        generation: "2".into(),
    };
    let second = authorize(&mut s, &se, &ids, &c, &client, &next, &mut vault, &wire);
    assert!(oura::access_token(&next, &vault, &mut s, &se, &c).is_ok());
    let old = oura::access_token(&b, &vault, &mut s, &se, &c);
    assert_eq!(
        s.request_status(&se, &first, &c.utc()).unwrap()["state"],
        "PUBLISHED"
    );
    assert_eq!(
        s.request_status(&se, &second, &c.utc()).unwrap()["state"],
        "PUBLISHED"
    );
    println!(
        "OFX_GENERATION next_usable=true previous_still_usable={} historical_receipts_preserved=true",
        old.is_ok()
    );
    s.close().unwrap();
    assert!(
        old.is_err(),
        "a new generation on the same branch/connection must supersede the previous credential slot"
    );
}

#[test]
fn requested_daily_omission_is_distinct_from_explicit_scope() {
    for omitted in [false, true] {
        let (mut s, se, ids, c, client, b) = setup();
        let mut o = oura::OAuth::default();
        let p = begin(&mut o, &client, &b, &c);
        let mut wire = W::good();
        if omitted {
            wire.body=br#"{"access_token":"SYNTHETIC","refresh_token":"SYNTHETIC","token_type":"bearer"}"#.to_vec();
        }
        let mut vault = V::default();
        let id = ids.next().unwrap();
        let result = o
            .exchange(
                &client,
                &b,
                &p["state"],
                code(),
                &mut s,
                &se,
                &id,
                &mut vault,
                &wire,
                &c,
                &|| false,
            )
            .unwrap();
        assert_eq!(result["state"], "PUBLISHED");
        assert_eq!(
            result["scope_evidence"],
            if omitted {
                "REQUESTED_DAILY_RFC6749_5_1"
            } else {
                "EXPLICIT_DAILY"
            }
        );
        assert_eq!(s.request_status(&se, &id, &c.utc()).unwrap(), result);
        s.close().unwrap();
    }
}
