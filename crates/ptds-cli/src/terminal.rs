use ptds_app::{
    Error, Result, canonical,
    ports::{Review, ReviewKind},
};
use std::{
    io::{self, IsTerminal, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::Receiver,
    },
    time::Duration,
};
pub struct Envelope {
    pub line: String,
    pub generation: u64,
}
pub struct Control {
    pub quit: AtomicBool,
    pub generation: AtomicU64,
    pub revoked: AtomicBool,
    pub release_gate: Mutex<()>,
    pub ingest_blocked: AtomicBool,
    pub ingest_control: Mutex<Option<String>>,
}
impl Control {
    pub fn new() -> Self {
        Self {
            quit: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            revoked: AtomicBool::new(false),
            release_gate: Mutex::new(()),
            ingest_blocked: AtomicBool::new(false),
            ingest_control: Mutex::new(None),
        }
    }
    pub fn priority_ingest(&self, operation: &str) -> Result<()> {
        if !matches!(
            operation,
            "grant-pause"
                | "grant-revoke"
                | "grant-disconnect"
                | "oura-pause"
                | "oura-revoke"
                | "oura-disconnect"
        ) {
            return Err(Error::new("INVALID_COMMAND"));
        }
        let _gate = self
            .release_gate
            .lock()
            .map_err(|_| Error::new("HOST_FAILED"))?;
        let mut pending = self
            .ingest_control
            .lock()
            .map_err(|_| Error::new("HOST_FAILED"))?;
        if pending.is_some() {
            return Err(Error::new("CONTROL_PENDING"));
        }
        self.ingest_blocked.store(true, Ordering::SeqCst);
        self.generation.fetch_add(1, Ordering::SeqCst);
        *pending = Some(operation.into());
        Ok(())
    }
    pub fn release<T>(&self, g: u64, operation: impl FnOnce() -> Result<T>) -> Result<T> {
        let _gate = self
            .release_gate
            .lock()
            .map_err(|_| Error::new("HOST_FAILED"))?;
        if self.cancelled(g) {
            return Err(Error::new("CANCELLED"));
        }
        operation()
    }
    pub fn cancelled(&self, g: u64) -> bool {
        self.revoked.load(Ordering::SeqCst)
            || self.quit.load(Ordering::SeqCst)
            || self.generation.load(Ordering::SeqCst) != g
    }
}
pub fn require_tty() -> Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(Error::new("TTY_REQUIRED"));
    }
    Ok(())
}
pub fn escaped(s: &str) -> String {
    s.chars()
        .flat_map(|c| {
            if c.is_control() {
                format!("\\u{{{:04x}}}", c as u32)
                    .chars()
                    .collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}
pub fn line(s: &str) -> Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{}", escaped(s))
        .and_then(|_| out.flush())
        .map_err(|_| Error::new("DELIVERY_UNKNOWN"))
}
pub fn json(value: &serde_json::Value) -> Result<()> {
    let bytes = canonical::bytes(value)?;
    let s = std::str::from_utf8(&bytes).map_err(|_| Error::new("ENCODING"))?;
    line(s)
}
pub struct Terminal<'a> {
    pub input: &'a Receiver<Envelope>,
    pub control: Arc<Control>,
    pub generation: u64,
}
impl Review for Terminal<'_> {
    fn confirm(&mut self, operation: &str, request: &str, summary: &str) -> Result<ReviewKind> {
        require_tty()?;
        line(&format!("REVIEW {summary}"))?;
        line(&format!("REQUEST {request}"))?;
        let expected = format!(
            "{operation} {}",
            request.get(..8).ok_or_else(|| Error::new("INVALID_ID"))?
        );
        line(&format!("CONFIRM {expected}"))?;
        loop {
            if self.control.cancelled(self.generation) {
                return Err(Error::new("CANCELLED"));
            }
            match self.input.recv_timeout(Duration::from_millis(25)) {
                Ok(e) => {
                    if e.generation != self.generation || e.line != expected {
                        return Err(Error::new("CONFIRMATION_DECLINED"));
                    }
                    return Ok(ReviewKind::InteractiveUnverified);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return Err(Error::new("CANCELLED")),
            }
        }
    }
}
/// Poll only the owned stdin descriptor so worker errors and quit can join promptly.
/// Layout/constants are from this target's SDK sys/poll.h; no pointer escapes.
pub fn input_ready(fd: std::os::fd::RawFd) -> Result<bool> {
    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }
    unsafe extern "C" {
        fn poll(fds: *mut PollFd, nfds: u32, timeout: i32) -> i32;
    }
    let mut p = PollFd {
        fd,
        events: 1,
        revents: 0,
    };
    // SAFETY: one live correctly aligned PollFd, length 1, bounded 25ms timeout.
    let r = unsafe { poll(&mut p, 1, 25) };
    if r < 0 {
        if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
            return Ok(false);
        }
        return Err(Error::new("INPUT_IO"));
    }
    Ok(r > 0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queue_33_is_rejected_and_cancel_is_outside_queue() {
        let (tx, rx) = std::sync::mpsc::sync_channel(32);
        for _ in 0..32 {
            tx.try_send(Envelope {
                line: "status".into(),
                generation: 0,
            })
            .unwrap()
        }
        assert!(matches!(
            tx.try_send(Envelope {
                line: "extra".into(),
                generation: 0
            }),
            Err(std::sync::mpsc::TrySendError::Full(_))
        ));
        let c = Control::new();
        c.generation.fetch_add(1, Ordering::SeqCst);
        assert!(c.cancelled(0));
        assert!(!c.cancelled(1));
        assert_eq!(rx.try_iter().count(), 32);
    }
    #[test]
    fn terminal_controls_cannot_execute() {
        assert_eq!(escaped("safe\x1b[2J\n"), "safe\\u{001b}[2J\\u{000a}");
    }
}
