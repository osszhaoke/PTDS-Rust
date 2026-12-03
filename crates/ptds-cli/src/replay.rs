//! Owned synthetic replay only. The Store remains the sole commit authority.
use crate::{
    files,
    host::{HostClock, RandomIds},
    terminal::{self, Control},
};
use ptds_app::{
    Error, Result,
    commands::Session,
    grants::GrantScope,
    ports::{Ids, Review, ReviewKind},
    synthetic_events::{self, Batch, Event, Queue},
};
use ptds_sqlite::Store;
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{Arc, atomic::Ordering},
};
#[derive(Default)]
pub(crate) struct Replay {
    pub grant: Option<String>,
    receive_index: u64,
}
struct ExplicitControl;
impl Review for ExplicitControl {
    fn confirm(&mut self, op: &str, request: &str, _: &str) -> Result<ReviewKind> {
        if !matches!(op, "GRANT_PAUSE" | "GRANT_REVOKE" | "GRANT_DISCONNECT") {
            return Err(Error::new("CONFIRMATION_REQUIRED"));
        }
        terminal::json(
            &json!({"event":"CONTROL_INTENT","operation":op,"request_id":request,"human":"NOT_RUN"}),
        )?;
        Ok(ReviewKind::InteractiveUnverified)
    }
}
impl Replay {
    pub fn start(
        &mut self,
        store: &mut Store,
        session: &Session,
        args: &[&str],
        review: &mut dyn Review,
        clock: &HostClock,
        control: &Control,
    ) -> Result<()> {
        if args.len() != 3 {
            return Err(Error::new("INVALID_COMMAND"));
        }
        let scope = GrantScope {
            context: session.context()?.clone(),
            stream_id: RandomIds.next()?,
            adapter: synthetic_events::ADAPTER.into(),
            format: synthetic_events::FORMAT.into(),
            metric_ids: vec!["EXAMPLE.DURATION".into(), "EXAMPLE.LENGTH".into()],
            purpose: "LOCAL_SYNTHETIC_INGEST".into(),
            nature: "SYNTHETIC".into(),
            operation: "INGEST_BATCH".into(),
            preserve_original: true,
            duration_ms: args[0].into(),
            max_events: args[1].into(),
            max_raw_bytes: args[2].into(),
        };
        let mut prepared = session.prepare_grant(scope, review, &RandomIds, clock)?;
        let id = prepared.request().to_owned();
        let receipt = store.start_grant(session, &mut prepared, clock)?;
        self.grant = Some(id);
        self.receive_index = 0;
        control.ingest_blocked.store(false, Ordering::SeqCst);
        terminal::json(&json!({"event":"GRANT_STARTED","receipt":receipt,"human":"NOT_RUN"}))
    }
    pub fn change(
        &mut self,
        store: &mut Store,
        session: &Session,
        op: &str,
        review: &mut dyn Review,
        clock: &HostClock,
        control: &Control,
    ) -> Result<()> {
        let id = self
            .grant
            .as_deref()
            .ok_or_else(|| Error::new("GRANT_NOT_ACTIVE"))?;
        let current = store.grant_status(session, id, clock)?;
        let payload = json!({"grant_id":id,"expected_revision":current["revision"]});
        let mut action = if op == "GRANT_RESUME" {
            session.prepare_action(op, payload, review, &RandomIds, clock)?
        } else {
            session.prepare_action(op, payload, &mut ExplicitControl, &RandomIds, clock)?
        };
        let request = action.request().to_owned();
        match store.control_grant(session, &mut action, clock) {
            Ok(receipt) => {
                control
                    .ingest_blocked
                    .store(receipt["grant_state"] != "ACTIVE", Ordering::SeqCst);
                terminal::json(
                    &json!({"event":"GRANT_CONTROL","receipt":receipt,"human":"NOT_RUN"}),
                )
            }
            Err(e) => {
                control.ingest_blocked.store(true, Ordering::SeqCst);
                terminal::json(
                    &json!({"event":"CONTROL_ERROR","code":e.code,"request_id":request,"state":"UNKNOWN_OR_REJECTED","retry_action":"QUERY_ORIGINAL_REQUEST"}),
                )
            }
        }
    }
    pub fn status(
        &self,
        store: &mut Store,
        session: &Session,
        id: Option<&str>,
        clock: &HostClock,
    ) -> Result<()> {
        let id = id
            .or(self.grant.as_deref())
            .ok_or_else(|| Error::new("GRANT_NOT_ACTIVE"))?;
        let status = store.grant_status(session, id, clock)?;
        terminal::json(
            &json!({"event":"GRANT_STATUS","history":status,"live_authority_restored":false}),
        )
    }
    fn next_batch(
        &mut self,
        input: &mut files::EventInput,
        session: &Session,
        h: &Value,
        clock: &HostClock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Option<Batch>> {
        let mut events = Vec::new();
        for _ in 0..32 {
            let Some(raw) = input.next(cancel)? else {
                break;
            };
            self.receive_index = self
                .receive_index
                .checked_add(1)
                .ok_or_else(|| Error::new("OVERFLOW"))?;
            events.push(Event::receive(
                raw,
                h["scope"]["stream_id"]
                    .as_str()
                    .ok_or_else(|| Error::new("GRANT_SCOPE_INVALID"))?,
                self.receive_index,
                &RandomIds,
                clock,
            )?);
        }
        if events.is_empty() {
            return Ok(None);
        }
        let b = Batch {
            request_id: RandomIds.next()?,
            grant_id: h["grant_id"]
                .as_str()
                .ok_or_else(|| Error::new("GRANT_SCOPE_INVALID"))?
                .into(),
            grant_revision: ptds_app::grants::uint(
                h["revision"]
                    .as_str()
                    .ok_or_else(|| Error::new("GRANT_SCOPE_INVALID"))?,
            )?,
            connection_generation: ptds_app::grants::uint(
                h["connection_generation"]
                    .as_str()
                    .ok_or_else(|| Error::new("GRANT_SCOPE_INVALID"))?,
            )?,
            context: session.context()?.clone(),
            events,
        };
        b.describe()?;
        Ok(Some(b))
    }
    pub fn run(
        &mut self,
        store: &mut Store,
        session: &Session,
        path: &Path,
        clock: &HostClock,
        control: Arc<Control>,
        generation: u64,
    ) -> Result<()> {
        if control.ingest_blocked.load(Ordering::SeqCst) {
            return Err(Error::new("GRANT_NOT_ACTIVE"));
        }
        let id = self
            .grant
            .as_deref()
            .ok_or_else(|| Error::new("GRANT_NOT_ACTIVE"))?;
        let h = store.grant_status(session, id, clock)?;
        if h["state"] != "ACTIVE" {
            return Err(Error::new("GRANT_NOT_ACTIVE"));
        }
        let mut input = files::EventInput::open(path)?;
        let mut queue = Queue::default();
        let mut eof = false;
        let mut committed = 0;
        let mut batches = 0;
        let mut max_queued = 0;
        let cancel =
            || control.cancelled(generation) || control.ingest_blocked.load(Ordering::SeqCst);
        let result = (|| -> Result<()> {
            loop {
                while !eof && queue.len() < 2 {
                    if cancel() {
                        return Err(Error::new("CANCELLED"));
                    }
                    match self.next_batch(&mut input, session, &h, clock, &cancel)? {
                        Some(b) => {
                            queue.push(b)?;
                            max_queued = max_queued.max(queue.len());
                        }
                        None => eof = true,
                    }
                }
                let Some(batch) = queue.pop() else { break };
                if cancel() {
                    return Err(Error::new("CANCELLED"));
                }
                let pending =
                    control.release(generation, || store.admit_batch(session, &batch, clock))?;
                terminal::json(&json!({"event":"BATCH_INTENT","status":pending}))?;
                let outcome = control.release(generation, || {
                    store.commit_batch(session, &batch, clock, &cancel)
                });
                let status = match outcome {
                    Ok(v) => v,
                    Err(e) => {
                        if e.code == "CANCELLED" {
                            store.cancel_batch(session, &batch.request_id, clock)?;
                        }
                        terminal::json(
                            &json!({"event":"BATCH_ERROR","request_id":batch.request_id,"code":e.code,"retry_action":"QUERY_ORIGINAL_REQUEST"}),
                        )?;
                        return Err(e);
                    }
                };
                if status["state"] != "COMMITTED" {
                    return Err(Error::new("BATCH_NOT_COMMITTED"));
                }
                committed += batch.events.len();
                batches += 1;
                terminal::json(&json!({"event":"BATCH_COMMITTED","status":status}))?;
            }
            input.finish()?;
            Ok(())
        })();
        let discarded = queue.clear();
        terminal::json(
            &json!({"event":"REPLAY_END","state":if result.is_ok(){"COMPLETED"}else{"STOPPED_QUERY_ORIGINAL_REQUESTS"},"committed_events":committed.to_string(),"committed_batches":batches.to_string(),"max_queued_batches":max_queued.to_string(),"discarded_volatile_batches":discarded.to_string(),"human":"NOT_RUN"}),
        )?;
        result
    }
}
