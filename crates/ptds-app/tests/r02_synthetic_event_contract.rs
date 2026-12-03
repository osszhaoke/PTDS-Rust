use ptds_app::{
    Result,
    commands::Context,
    ports::{Clock, Ids},
    synthetic_events::{self, Batch, Event, Queue},
};
use std::cell::Cell;
struct Seq(Cell<u64>);
impl Ids for Seq {
    fn next(&self) -> Result<String> {
        let n = self.0.get() + 1;
        self.0.set(n);
        Ok(format!("{n:032x}"))
    }
}
struct C;
impl Clock for C {
    fn millis(&self) -> u64 {
        7
    }
    fn utc(&self) -> String {
        "2026-11-11T00:00:00Z".into()
    }
}
fn bytes() -> Vec<u8> {
    br#"{"format":"PTDS-SYNTHETIC-EVENT/1","metric_id":"EXAMPLE.DURATION","value":"1025","unit":"ms"}"#.to_vec()
}
fn context() -> Context {
    Context {
        space: format!("{:032x}", 90),
        principal: format!("{:032x}", 91),
        branch: format!("{:032x}", 92),
        session: format!("{:032x}", 93),
        generation: format!("{:032x}", 94),
        epoch: "1".into(),
    }
}
fn batch(ids: &Seq, index: u64) -> Batch {
    Batch {
        request_id: ids.next().unwrap(),
        grant_id: format!("{:032x}", 98),
        grant_revision: 1,
        connection_generation: 1,
        context: context(),
        events: vec![Event::receive(bytes(), &format!("{:032x}", 97), index, ids, &C).unwrap()],
    }
}
#[test]
fn self_defined_format_strict_original_and_unknown_device_fields() {
    let ids = Seq(Cell::new(1));
    let a = Event::receive(bytes(), &format!("{:032x}", 97), 1, &ids, &C).unwrap();
    let b = Event::receive(bytes(), &format!("{:032x}", 97), 2, &ids, &C).unwrap();
    assert_ne!(a.event_id, b.event_id);
    assert_eq!(a.candidate.bytes, b.candidate.bytes);
    assert_eq!(a.candidate.bytes, bytes());
    let r = a.record().unwrap();
    assert_eq!(r["row"]["time_kind"], "UNKNOWN");
    assert_eq!(r["row"]["location"]["origin"], "HOST");
    assert!(r["row"]["location"]["device_time"].is_null());
    assert!(r["row"]["location"]["device_sequence"].is_null());
    assert!(r["row"]["location"]["device_id"].is_null());
    for raw in [br#"{"format":"PTDS-SYNTHETIC-EVENT/1","metric_id":"EXAMPLE.DURATION","value":"<5","unit":"ms"}"#.as_slice(),br#"{"format":"PTDS-SYNTHETIC-EVENT/1","metric_id":"EXAMPLE.DURATION","value":5,"unit":"ms"}"#,br#"{"format":"PTDS-SYNTHETIC-EVENT/1","metric_id":"EXAMPLE.DURATION","value":"5","unit":"ms","device_time":"today"}"#,br#"{"format":"PTDS-SYNTHETIC-EVENT/1","format":"PTDS-SYNTHETIC-EVENT/1","metric_id":"EXAMPLE.DURATION","value":"5","unit":"ms"}"#] {assert!(synthetic_events::parse(raw).is_err());}
    let mut changed = a.clone();
    changed.candidate.rows[0].value = "2000".into();
    assert!(changed.validate().is_err());
    assert!(synthetic_events::parse(&vec![b' '; 513]).is_err());
}
#[test]
fn two_batch_backpressure_retry_and_conflicting_identity() {
    let ids = Seq(Cell::new(1));
    let a = batch(&ids, 1);
    let b = batch(&ids, 2);
    let c = batch(&ids, 3);
    let mut q = Queue::default();
    assert_eq!(q.push(a.clone()).unwrap(), "QUEUED_VOLATILE");
    assert_eq!(q.push(a.clone()).unwrap(), "ALREADY_QUEUED_VOLATILE");
    assert_eq!(q.len(), 1);
    q.push(b).unwrap();
    assert_eq!(q.push(c).unwrap_err().code, "BACKPRESSURE");
    assert_eq!(q.len(), 2);
    let mut changed = a.clone();
    changed.connection_generation = 2;
    assert_eq!(q.push(changed).unwrap_err().code, "REQUEST_CONFLICT");
    assert_eq!(q.pop().unwrap().request_id, a.request_id);
    assert_eq!(q.clear(), 1);
    assert!(q.is_empty());
}
#[test]
fn metadata_inclusive_batch_and_duplicate_members_rejected() {
    let ids = Seq(Cell::new(1));
    let mut b = batch(&ids, 1);
    b.events = vec![b.events[0].clone(); 32];
    assert_eq!(b.describe().unwrap_err().code, "DUPLICATE_EVENT");
    let mut b = batch(&ids, 1);
    for index in 2..=32 {
        b.events
            .push(Event::receive(bytes(), &format!("{:032x}", 97), index, &ids, &C).unwrap());
    }
    assert!(b.describe().is_ok());
    b.events
        .push(Event::receive(bytes(), &format!("{:032x}", 97), 33, &ids, &C).unwrap());
    assert_eq!(b.describe().unwrap_err().code, "BATCH_LIMIT");
}
