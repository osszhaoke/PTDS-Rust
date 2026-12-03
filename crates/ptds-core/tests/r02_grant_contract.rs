use ptds_core::grant::{Control, GrantError, Limits, Progress, State};
fn limits() -> Limits {
    Limits {
        duration_ms: 1000,
        events: 64,
        raw_bytes: 1000,
    }
}
fn start() -> Progress {
    Progress::start(limits(), "generation-1", 10).unwrap()
}
#[test]
fn bounded_scope_and_overflow_are_rejected() {
    for l in [
        Limits {
            duration_ms: 0,
            ..limits()
        },
        Limits {
            duration_ms: 600001,
            ..limits()
        },
        Limits {
            events: 0,
            ..limits()
        },
        Limits {
            events: 10001,
            ..limits()
        },
        Limits {
            raw_bytes: 0,
            ..limits()
        },
        Limits {
            raw_bytes: 10485761,
            ..limits()
        },
    ] {
        assert_eq!(
            Progress::start(l, "g", 1).unwrap_err(),
            GrantError::InvalidLimits
        );
    }
    assert_eq!(
        Progress::start(limits(), "g", u64::MAX).unwrap_err(),
        GrantError::Overflow
    );
    assert_eq!(
        Progress::start(limits(), "", 1).unwrap_err(),
        GrantError::BindingMismatch
    );
}
#[test]
fn pause_resume_never_renews_duration_and_rejects_old_work() {
    let original = start();
    let paused = original
        .control(Control::Pause, "generation-1", 30)
        .unwrap();
    assert_eq!(original.state(), State::Active);
    assert_eq!(paused.state(), State::Paused);
    assert!(paused.commit_batch("generation-1", 31, 2, 1, 1, 2).is_err());
    let resumed = paused.control(Control::Resume, "generation-1", 40).unwrap();
    assert_eq!(resumed.deadline_ms(), 1010);
    assert_eq!(
        resumed
            .commit_batch("generation-1", 41, 1, 1, 1, 2)
            .unwrap_err(),
        GrantError::BindingMismatch
    );
    assert!(resumed.commit_batch("generation-1", 41, 3, 1, 1, 2).is_ok());
    assert_eq!(
        resumed
            .control(Control::Resume, "generation-1", 42)
            .unwrap_err(),
        GrantError::InvalidTransition
    );
}
#[test]
fn wrong_generation_and_monotonic_regression_fail() {
    let p = start().control(Control::Pause, "generation-1", 40).unwrap();
    assert_eq!(
        p.control(Control::Resume, "generation-2", 41).unwrap_err(),
        GrantError::BindingMismatch
    );
    assert_eq!(
        p.control(Control::Resume, "generation-1", 39).unwrap_err(),
        GrantError::ClockRegression
    );
}
#[test]
fn exact_quota_commit_expires_after_accepted_batch_not_before() {
    let p = Progress::start(
        Limits {
            events: 2,
            raw_bytes: 100,
            ..limits()
        },
        "g",
        1,
    )
    .unwrap();
    assert_eq!(
        p.commit_batch("g", 2, 1, 1, 3, 6).unwrap_err(),
        GrantError::QuotaExceeded
    );
    assert_eq!(p.used(), (0, 0));
    let committed = p.commit_batch("g", 2, 1, 1, 2, 4).unwrap();
    assert_eq!(committed.used(), (2, 4));
    assert_eq!(committed.state(), State::Expired);
    assert_eq!(
        committed.commit_batch("g", 3, 2, 1, 1, 2).unwrap_err(),
        GrantError::Expired
    );
    let p = Progress::start(
        Limits {
            events: 10,
            raw_bytes: 4,
            ..limits()
        },
        "g",
        1,
    )
    .unwrap();
    assert_eq!(
        p.commit_batch("g", 2, 1, 1, 2, 4).unwrap().state(),
        State::Expired
    );
}
#[test]
fn deadline_and_terminal_states_never_resume() {
    let p = start();
    assert!(p.commit_batch("generation-1", 1009, 1, 1, 1, 2).is_ok());
    assert_eq!(
        p.commit_batch("generation-1", 1010, 1, 1, 1, 2)
            .unwrap_err(),
        GrantError::Expired
    );
    assert_eq!(
        p.refresh("generation-1", 1010).unwrap().state(),
        State::Expired
    );
    for control in [Control::Revoke, Control::Interrupt] {
        let t = p.control(control, "generation-1", 20).unwrap();
        for c in [
            Control::Pause,
            Control::Resume,
            Control::Revoke,
            Control::Disconnect,
        ] {
            assert!(t.control(c, "generation-1", 21).is_err());
        }
        assert!(t.commit_batch("generation-1", 21, 2, 1, 1, 2).is_err());
    }
}
#[test]
fn disconnect_changes_generation_and_requires_explicit_resume() {
    let p = start()
        .control(Control::Disconnect, "generation-1", 20)
        .unwrap();
    assert_eq!(p.connection_generation(), 2);
    assert_eq!(p.state(), State::Paused);
    let p = p.control(Control::Resume, "generation-1", 21).unwrap();
    assert!(p.commit_batch("generation-1", 22, 3, 1, 1, 2).is_err());
    assert!(p.commit_batch("generation-1", 22, 3, 2, 1, 2).is_ok());
}
#[test]
fn revoke_order_and_batch_shape_are_explicit() {
    let p = start();
    let committed = p.commit_batch("generation-1", 20, 1, 1, 32, 64).unwrap();
    let revoked = committed
        .control(Control::Revoke, "generation-1", 21)
        .unwrap();
    assert_eq!(revoked.used(), (32, 64));
    assert!(
        revoked
            .commit_batch("generation-1", 22, 2, 1, 1, 2)
            .is_err()
    );
    for (events, bytes) in [(0, 0), (33, 66), (2, 1), (1, 513)] {
        assert_eq!(
            p.commit_batch("generation-1", 20, 1, 1, events, bytes)
                .unwrap_err(),
            GrantError::InvalidLimits
        );
    }
    assert_eq!(p.used(), (0, 0));
}
