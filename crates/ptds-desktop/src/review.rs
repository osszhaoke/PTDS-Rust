//! One bounded native challenge, consumed only by its creating main window.
use ptds_app::{
    Error, Result,
    ports::{Ids, Review, ReviewKind},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, SyncSender},
};
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub challenge: String,
    pub request: String,
    pub operation: String,
    pub decision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}
pub struct Pending {
    pub response: Response,
    pub sender: SyncSender<Response>,
}
#[derive(Default)]
pub struct View {
    pub state: Value,
    pub environment: Option<String>,
    pub review: Value,
    pub pending: Option<Pending>,
    pub error: Option<String>,
    pub busy: bool,
    #[cfg(target_os="macos")]
    pub resume: Option<Arc<crate::sync::renewal::ResumeGate>>,
    pub last_health_confirmation: Option<(String,String)>,
}
pub struct Bridge {
    pub view: Arc<Mutex<View>>,
    pub cancel: Arc<AtomicBool>,
    pub provider: Option<String>,
}
impl Bridge {
    fn exchange(&mut self, operation: &str, request: &str, summary: &str) -> Result<Response> {
        let challenge = ptds_cli::connect_service::NativeIds.next()?;
        let response = Response {
            challenge: challenge.clone(),
            request: request.into(),
            operation: operation.into(),
            decision: String::new(),
            value: None,
        };
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let deadline;
        {
            let mut v = self
                .view
                .lock()
                .map_err(|_| Error::new("HOST_UNAVAILABLE"))?;
            if v.pending.is_some() {
                return Err(Error::new("REVIEW_BUSY"));
            }
            // Start the single deadline before making the prompt visible.
            deadline = std::time::Instant::now() + REVIEW_LIMIT;
            v.review = json!({"provider":self.provider,"challenge":challenge,"request":request,"operation":operation,"summary":serde_json::from_str::<Value>(summary).map_err(|_|Error::new("REVIEW_FORMAT"))?});
            v.pending = Some(Pending {
                response: response.clone(),
                sender: tx,
            });
        }
        let result = wait_until(&rx, &response, &self.cancel, deadline);
        {
            let mut v = self
                .view
                .lock()
                .map_err(|_| Error::new("HOST_UNAVAILABLE"))?;
            v.pending = None;
            v.review = Value::Null;
        }
        // Cleanup can itself wait for the view mutex. Do not release a late approval.
        let reply = result?;
        remaining(&self.cancel, deadline)?;
        Ok(reply)
    }
}
const REVIEW_LIMIT: std::time::Duration = std::time::Duration::from_secs(120);
fn remaining(cancel: &AtomicBool, deadline: std::time::Instant) -> Result<std::time::Duration> {
    if cancel.load(Ordering::SeqCst) {
        return Err(Error::new("CANCELLED"));
    }
    let left = deadline.saturating_duration_since(std::time::Instant::now());
    if left.is_zero() { return Err(Error::new("CONFIRMATION_EXPIRED")); }
    Ok(left)
}
#[cfg(test)]
fn wait(rx: &Receiver<Response>, expected: &Response, cancel: &AtomicBool) -> Result<Response> {
    wait_until(
        rx,
        expected,
        cancel,
        std::time::Instant::now() + REVIEW_LIMIT,
    )
}
fn wait_until(
    rx: &Receiver<Response>,
    expected: &Response,
    cancel: &AtomicBool,
    deadline: std::time::Instant,
) -> Result<Response> {
    loop {
        let left = remaining(cancel, deadline)?;
        let answer = rx.recv_timeout(left.min(std::time::Duration::from_millis(100)));
        // A message queued just before a deadline can still be observed too late.
        remaining(cancel, deadline)?;
        match answer {
            Ok(r)
                if r.challenge == expected.challenge
                    && r.request == expected.request
                    && r.operation == expected.operation =>
            {
                return if r.decision == "approve" {
                    Ok(r)
                } else {
                    Err(Error::new("CONFIRMATION_DECLINED"))
                };
            }
            Ok(_) => return Err(Error::new("BINDING_MISMATCH")),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err(Error::new("CANCELLED"));
            }
            Err(_) => (),
        }
    }
}

impl Bridge {
    pub fn completed_day(&mut self) -> Result<String> {
        let request = ptds_cli::connect_service::NativeIds.next()?;
        let reply = self.exchange("INPUT_COMPLETED_DAY", &request, "{}")?;
        let value = reply.value.ok_or_else(|| Error::new("INVALID_DATE"))?;
        ptds_app::provider_api::date(&value)?;
        Ok(value)
    }
}
impl Review for Bridge {
    fn confirm(&mut self, operation: &str, request: &str, summary: &str) -> Result<ReviewKind> {
        let reply = self.exchange(operation, request, summary)?;
        if reply.value.is_some() {
            return Err(Error::new("BINDING_MISMATCH"));
        }
        if matches!(operation,"HEALTH7_INSTALL"|"HEALTH7_WITHDRAW"|"HEALTH7_UPGRADE"|"PROVIDER_CHECK") {
            self.view.lock().map_err(|_|Error::new("HOST_UNAVAILABLE"))?.last_health_confirmation=Some((operation.into(),request.into()));
        }
        Ok(ReviewKind::InteractiveUnverified)
    }
}

#[cfg(test)]
mod input_tests {
    use super::*;
    #[test]
    fn date_challenge_expiry_cancel_and_wrong_request() {
        let expected = Response {
            challenge: "c".into(),
            request: "r".into(),
            operation: "INPUT_COMPLETED_DAY".into(),
            decision: "approve".into(),
            value: Some("2026-11-12".into()),
        };
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        tx.send(expected.clone()).unwrap();
        assert_eq!(
            wait_until(
                &rx,
                &expected,
                &AtomicBool::new(false),
                std::time::Instant::now()
            )
            .err()
            .unwrap()
            .code,
            "CONFIRMATION_EXPIRED"
        );
        assert_eq!(
            wait(&rx, &expected, &AtomicBool::new(true))
                .err()
                .unwrap()
                .code,
            "CANCELLED"
        );
        let mut wrong = expected.clone();
        wrong.request = "other".into();
        assert_eq!(
            wait(&rx, &wrong, &AtomicBool::new(false))
                .err()
                .unwrap()
                .code,
            "BINDING_MISMATCH"
        );
        tx.send(expected.clone()).unwrap();
        assert_eq!(
            wait(&rx, &expected, &AtomicBool::new(false)).unwrap().value,
            expected.value
        );
        let mut declined = expected.clone();
        declined.decision = "decline".into();
        tx.send(declined).unwrap();
        assert_eq!(
            wait(&rx, &expected, &AtomicBool::new(false))
                .err()
                .unwrap()
                .code,
            "CONFIRMATION_DECLINED"
        );
    }
}
