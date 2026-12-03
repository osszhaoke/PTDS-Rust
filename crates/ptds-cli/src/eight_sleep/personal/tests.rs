use super::*;
use std::sync::{
    Barrier,
    atomic::{AtomicUsize, Ordering},
};

fn auth(value: u8) -> AccountToken {
    AccountToken {
        subject: "a".repeat(64),
        token: Secret::new(vec![value]).unwrap(),
    }
}
fn reject(status: u16, reason: &str, stage: Stage) -> Diagnostic {
    Diagnostic::from_reply(
        &Reply {
            status,
            json: Some(json!({"error":reason,"error_description":"synthetic-private-data"})),
            retry_after: None,
        },
        stage,
        100,
    )
}
#[test]
fn personal_http_reasons_and_cooldown_are_scoped() {
    let cases = [
        ("invalid_grant", "EIGHT_INVALID_GRANT"),
        ("invalid_client", "EIGHT_INVALID_CLIENT"),
        ("invalid_request", "EIGHT_INVALID_REQUEST"),
        ("unsupported_grant_type", "EIGHT_UNSUPPORTED_GRANT"),
        ("unauthorized_client", "EIGHT_UNAUTHORIZED_CLIENT"),
    ];
    for (code, reason) in cases {
        let detail = reject(400, code, Stage::PasswordLogin);
        assert_eq!(detail.reason, reason);
        assert!(
            !serde_json::to_string(&detail)
                .unwrap()
                .contains("private-data")
        );
    }
    assert!(
        reject(400, "unrecognised-personal-text", Stage::PasswordLogin)
            .oauth
            .is_none()
    );
    assert_eq!(
        Diagnostic::missing_response(Stage::PasswordLogin).reason,
        "EIGHT_AUTH_RESULT_UNKNOWN"
    );
    assert_eq!(
        Diagnostic::bad_response(Stage::Trends).reason,
        "EIGHT_SCHEMA"
    );
    assert_eq!(
        Diagnostic::from_reply(
            &Reply {
                status: 503,
                json: None,
                retry_after: None
            },
            Stage::PasswordReauthentication,
            5
        )
        .reason,
        "EIGHT_AUTH_RESULT_UNKNOWN"
    );
    assert_eq!(
        Diagnostic::from_reply(
            &Reply {
                status: 403,
                json: None,
                retry_after: None
            },
            Stage::Device,
            5
        )
        .reason,
        "EIGHT_FORBIDDEN_UNKNOWN"
    );
    assert_eq!(
        reject(403, "insufficient_scope", Stage::Trends).reason,
        "EIGHT_SCOPE_DENIED"
    );
    assert_eq!(
        Diagnostic::from_reply(
            &Reply {
                status: 403,
                json: Some(json!({"code":"SUBSCRIPTION_REQUIRED"})),
                retry_after: None
            },
            Stage::Trends,
            5
        )
        .reason,
        "EIGHT_SUBSCRIPTION_REQUIRED"
    );
    assert_eq!(wait_until(Some("259200"), 100), Some(259300));
    assert_eq!(
        wait_until(Some("Thu, 01 Jan 1970 03:00:00 GMT"), 100),
        Some(10800)
    );
    assert_eq!(
        wait_until(Some("1844674407370955161600"), 100),
        Some(u64::MAX)
    );
    struct Ops(AtomicUsize);
    impl ReadTransport for Ops {
        fn password(&self, _: Stage) -> std::result::Result<AccountToken, Diagnostic> {
            panic!("forbidden resource must not submit a password")
        }
        fn resource(&self, stage: Stage, _: &Secret) -> std::result::Result<Value, Diagnostic> {
            self.0.fetch_add(1, Ordering::SeqCst);
            if stage == Stage::Device {
                return Err(reject(403, "insufficient_scope", stage));
            }
            if stage == Stage::Trends {
                return Err(Diagnostic::from_reply(
                    &Reply {
                        status: 429,
                        json: None,
                        retry_after: Some("259200".into()),
                    },
                    stage,
                    100,
                ));
            }
            Ok(json!({"current":true}))
        }
    }
    let ops = Ops(0.into());
    let s = Session::new(7, auth(1));
    assert_eq!(
        s.read(&ops, 7, Stage::Device, &|| 100).unwrap_err().reason,
        "EIGHT_SCOPE_DENIED"
    );
    assert!(s.read(&ops, 7, Stage::Account, &|| 100).is_ok());
    assert_eq!(
        s.read(&ops, 7, Stage::Trends, &|| 100)
            .unwrap_err()
            .retry_at,
        Some(259300)
    );
    assert_eq!(
        s.read(&ops, 7, Stage::Account, &|| 259299)
            .unwrap_err()
            .reason,
        "EIGHT_COOLDOWN"
    );
    assert_eq!(ops.0.load(Ordering::SeqCst), 3);
    assert!(s.read(&ops, 7, Stage::Account, &|| 259300).is_ok());
}
#[test]
fn personal_renewal_single_flight_replay_and_revocation() {
    struct Net {
        calls: AtomicUsize,
        gets: AtomicUsize,
        gate: Barrier,
        fail: bool,
    }
    impl ReadTransport for Net {
        fn password(&self, stage: Stage) -> std::result::Result<AccountToken, Diagnostic> {
            assert_eq!(stage, Stage::PasswordReauthentication);
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(auth(2))
        }
        fn resource(&self, stage: Stage, t: &Secret) -> std::result::Result<Value, Diagnostic> {
            self.gets.fetch_add(1, Ordering::SeqCst);
            if t.0[0] == 1 {
                self.gate.wait();
            }
            if t.0[0] == 1 || self.fail {
                Err(reject(401, "invalid_token", stage))
            } else {
                Ok(json!(true))
            }
        }
    }
    let s = Session::new(7, auth(1));
    let net = Net {
        calls: 0.into(),
        gets: 0.into(),
        gate: Barrier::new(2),
        fail: false,
    };
    std::thread::scope(|threads| {
        let a = threads.spawn(|| s.read(&net, 7, Stage::Trends, &|| 100));
        let b = threads.spawn(|| s.read(&net, 7, Stage::Device, &|| 100));
        assert!(a.join().unwrap().is_ok());
        assert!(b.join().unwrap().is_ok());
    });
    assert_eq!(net.calls.load(Ordering::SeqCst), 1);
    assert_eq!(net.gets.load(Ordering::SeqCst), 4);
    let s = Session::new(7, auth(1));
    let failed = Net {
        calls: 0.into(),
        gets: 0.into(),
        gate: Barrier::new(1),
        fail: true,
    };
    for _ in 0..2 {
        assert_eq!(
            s.read(&failed, 7, Stage::Trends, &|| 100)
                .unwrap_err()
                .reason,
            "EIGHT_TOKEN_EXPIRED"
        );
    }
    assert_eq!(failed.calls.load(Ordering::SeqCst), 1);
    assert_eq!(failed.gets.load(Ordering::SeqCst), 2);
    struct Halt {
        start: Barrier,
        end: Barrier,
    }
    impl ReadTransport for Halt {
        fn password(&self, _: Stage) -> std::result::Result<AccountToken, Diagnostic> {
            self.start.wait();
            self.end.wait();
            Ok(auth(2))
        }
        fn resource(&self, stage: Stage, _: &Secret) -> std::result::Result<Value, Diagnostic> {
            Err(reject(401, "invalid_token", stage))
        }
    }
    let s = Session::new(3, auth(1));
    let stop = Halt {
        start: Barrier::new(2),
        end: Barrier::new(2),
    };
    std::thread::scope(|threads| {
        let reply = threads.spawn(|| s.read(&stop, 3, Stage::Trends, &|| 100));
        stop.start.wait();
        s.revoke();
        stop.end.wait();
        assert_eq!(reply.join().unwrap().unwrap_err().reason, "EIGHT_REVOKED");
    });
    assert!(s.state.lock().unwrap().token.is_none());
}
#[test]
fn personal_unknown_post_is_single_and_vault_keys_are_independent() {
    struct Lost(AtomicUsize);
    impl ReadTransport for Lost {
        fn password(&self, s: Stage) -> std::result::Result<AccountToken, Diagnostic> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(Diagnostic::missing_response(s))
        }
        fn resource(&self, s: Stage, _: &Secret) -> std::result::Result<Value, Diagnostic> {
            Err(reject(401, "invalid_token", s))
        }
    }
    let net = Lost(0.into());
    let click = LoginAttempt::default();
    assert_eq!(
        click.submit(&net).err().unwrap().reason,
        "EIGHT_AUTH_RESULT_UNKNOWN"
    );
    assert_eq!(
        click.submit(&net).err().unwrap().reason,
        "EIGHT_LOGIN_ALREADY_ATTEMPTED"
    );
    let s = Session::new(1, auth(1));
    for _ in 0..2 {
        assert_eq!(
            s.read(&net, 1, Stage::Trends, &|| 100).unwrap_err().reason,
            "EIGHT_AUTH_RESULT_UNKNOWN"
        );
    }
    assert_eq!(net.0.load(Ordering::SeqCst), 2);
    let a = "a".repeat(32);
    let b = "b".repeat(32);
    let who = "a".repeat(64);
    let ours = slot(&a, &a, "1", &a, &a, &who).unwrap();
    for other in [
        slot(&b, &a, "1", &a, &a, &who),
        slot(&a, &a, "1", &a, &b, &who),
        slot(&a, &a, "1", &a, &a, &"c".repeat(64)),
    ] {
        assert_ne!(ours, other.unwrap());
    }
    assert_ne!(
        ours,
        canonical::digest("input/1", &json!(["EIGHT_SLEEP_READ", a, a, "1", a, a])).unwrap()
    );
}
