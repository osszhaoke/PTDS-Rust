#[allow(dead_code)]
#[path = "../src/terminal.rs"]
mod terminal;
use std::sync::atomic::Ordering;
#[test]
fn priority_control_invalidates_queued_work_and_cannot_overwrite_pending() {
    let c = terminal::Control::new();
    assert!(!c.cancelled(0));
    c.priority_ingest("grant-pause").unwrap();
    assert!(c.cancelled(0));
    assert!(!c.cancelled(1));
    assert!(c.ingest_blocked.load(Ordering::SeqCst));
    assert_eq!(
        c.priority_ingest("grant-revoke").unwrap_err().code,
        "CONTROL_PENDING"
    );
    assert_eq!(
        c.ingest_control.lock().unwrap().take().unwrap(),
        "grant-pause"
    );
    c.priority_ingest("grant-revoke").unwrap();
    assert_eq!(
        c.ingest_control.lock().unwrap().take().unwrap(),
        "grant-revoke"
    );
    assert!(c.priority_ingest("grant-resume").is_err());
}
#[test]
fn commit_release_and_revocation_have_one_order() {
    let c = terminal::Control::new();
    let mut committed = false;
    c.release(0, || {
        committed = true;
        Ok(())
    })
    .unwrap();
    assert!(committed);
    c.priority_ingest("grant-revoke").unwrap();
    assert_eq!(c.release(0, || Ok(())).unwrap_err().code, "CANCELLED");
    assert!(committed);
}
