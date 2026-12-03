//! Push/SDK exercises use the existing SQLCipher grant, batch, observation and receipt
//! transaction. In-flight tickets belong to one confirmed stream and one generation.
use super::*;
use ptds_app::{device_delivery as device, ports::{Clock,Ids,Review}, synthetic_events::{Batch,Event,parse}};
use rusqlite::OptionalExtension;
use serde_json::{Value,json};

pub use device::DeliveryTicket;
use ptds_app::{access::Action, grants::{GrantScope, PreparedGrant}};

// No Store or per-stream grant is borrowed while the user reads a confirmation.
pub struct DeviceChange {
    stream: String,
    intent: Intent,
}
enum Intent {
    Start(GrantScope),
    Control { operation: &'static str, payload: Value },
}
pub struct ConfirmedDeviceChange {
    stream: String,
    approval: Approval,
}
enum Approval {
    Start(PreparedGrant),
    Control(Action),
}
impl DeviceChange {
    pub fn confirm(self, session: &Session, review: &mut dyn Review, ids: &dyn Ids, clock: &dyn Clock) -> Result<ConfirmedDeviceChange> {
        let approval = match self.intent {
            Intent::Start(scope) => Approval::Start(session.prepare_grant(scope, review, ids, clock)?),
            Intent::Control { operation, payload } => Approval::Control(session.prepare_action(operation, payload, review, ids, clock)?),
        };
        Ok(ConfirmedDeviceChange { stream: self.stream, approval })
    }
}

impl Store {
    /// An offline push may be delivered under a new, explicitly confirmed grant.
    /// Both subscriptions must be consecutive for this stream; a pause, revoke,
    /// restore or intervening grant prevents using an old queued notice.
    pub fn ticket_for_offline_push(&mut self,s:&Session,device:&str,queued:&DeliveryTicket,clock:&dyn Clock)->Result<DeliveryTicket>{
        let current=self.device_ticket(s,device::GARMIN,device,clock)?;
        if queued.stream!=current.stream {return Err(Error::new("GRANT_BINDING_MISMATCH"));}
        if queued.grant==current.grant {
            if queued.revision==current.revision && queued.generation==current.generation {return Ok(current);}
            return Err(Error::new("GRANT_BINDING_MISMATCH"));
        }
        let exact:bool=self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM grant_history old
             JOIN grant_history closure ON closure.grant_id=old.grant_id AND closure.revision=old.revision+1
             JOIN access_event audit ON audit.seq=closure.audit_seq
             JOIN grant_history fresh ON fresh.grant_id=?4 AND fresh.revision=1
             WHERE old.grant_id=?1 AND old.revision=?2 AND old.state='ACTIVE'
             AND CAST(json_extract(old.body,'$.connection_generation') AS INTEGER)=?3
             AND closure.state='INTERRUPTED' AND audit.operation IN ('GRANT_CLOSE','GRANT_RESTART')
             AND json_extract(old.body,'$.scope.stream_id')=?5 AND json_extract(fresh.body,'$.scope.stream_id')=?5
             AND fresh.state='ACTIVE' AND fresh.audit_seq>closure.audit_seq
             AND NOT EXISTS(SELECT 1 FROM grant_history h WHERE json_extract(h.body,'$.scope.stream_id')=?5
               AND h.audit_seq>closure.audit_seq AND h.audit_seq<fresh.audit_seq))",
            params![queued.grant,i64::try_from(queued.revision).map_err(|_|Error::new("GRANT_BINDING_MISMATCH"))?,
                    i64::try_from(queued.generation).map_err(|_|Error::new("GRANT_BINDING_MISMATCH"))?,current.grant,current.stream],|r|r.get(0)).map_err(db)?;
        if !exact || current.revision!=1 {return Err(Error::new("GRANT_BINDING_MISMATCH"));}
        Ok(current)
    }
    fn for_device<T>(&mut self, stream:&str, run:impl FnOnce(&mut Store)->Result<T>)->Result<T>{
        let previous=self.live_grant.take();
        self.live_grant=self.device_grants.remove(stream);
        let result=run(self);
        if let Some(live)=self.live_grant.take() {
            if !live.progress.state().terminal() { self.device_grants.insert(stream.to_owned(),live); }
        }
        self.live_grant=previous;
        result
    }
    pub(crate) fn exercise_space(&self)->Result<()> {
        if self.scope.is_production() || crate::retirement::profile(&self.conn)?.nature!="SYNTHETIC" {
            return Err(Error::new("SOURCE_NOT_ADMITTED"));
        }
        Ok(())
    }
    pub fn device_change(&mut self, session: &Session, adapter: &str, unit: &str, operation: &str, clock: &dyn Clock) -> Result<DeviceChange> {
        self.exercise_space()?;
        let scope = device::scope(&self.context(session)?, adapter, unit)?;
        let stream = scope.stream_id.clone();
        let intent = match operation {
            "GRANT_START" => {
                self.require_device_slot(&stream)?;
                Intent::Start(scope)
            }
            "GRANT_PAUSE" | "GRANT_RESUME" | "GRANT_DISCONNECT" => {
                let operation = match operation {
                    "GRANT_PAUSE" => "GRANT_PAUSE",
                    "GRANT_RESUME" => "GRANT_RESUME",
                    _ => "GRANT_REVOKE",
                };
                let payload = self.for_device(&stream, |store| {
                    store.refresh_grant(session, clock)?;
                    let grant = store.live_grant.as_ref().ok_or(Error::new("GRANT_NOT_ACTIVE"))?;
                    Ok(json!({"grant_id":grant.id,"expected_revision":grant.progress.revision().to_string()}))
                })?;
                Intent::Control { operation, payload }
            }
            _ => return Err(Error::new("INVALID_QUERY")),
        };
        Ok(DeviceChange { stream, intent })
    }
    fn require_device_slot(&self, stream: &str) -> Result<()> {
        if !self.device_grants.contains_key(stream) && self.device_grants.len() >= 32 {
            return Err(Error::new("LIMIT_EXCEEDED"));
        }
        Ok(())
    }
    pub fn apply_device_change(&mut self, session: &Session, change: ConfirmedDeviceChange, clock: &dyn Clock) -> Result<Value> {
        self.exercise_space()?;
        if matches!(change.approval, Approval::Start(_)) {
            self.require_device_slot(&change.stream)?;
        }
        self.for_device(&change.stream, |store| match change.approval {
            Approval::Start(mut grant) => store.start_grant(session, &mut grant, clock),
            Approval::Control(mut action) => store.control_grant(session, &mut action, clock),
        })
    }
    pub fn start_device(&mut self,s:&Session,adapter:&str,device:&str,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock)->Result<Value>{
        let change = self.device_change(s, adapter, device, "GRANT_START", clock)?.confirm(s, review, ids, clock)?;
        self.apply_device_change(s, change, clock)
    }
    pub fn control_device(&mut self,s:&Session,adapter:&str,device:&str,operation:&str,review:&mut dyn Review,ids:&dyn Ids,clock:&dyn Clock)->Result<Value>{
        if !matches!(operation, "GRANT_PAUSE" | "GRANT_RESUME" | "GRANT_DISCONNECT") { return Err(Error::new("INVALID_QUERY")); }
        let change = self.device_change(s, adapter, device, operation, clock)?.confirm(s, review, ids, clock)?;
        self.apply_device_change(s, change, clock)
    }
    pub fn device_ticket(&mut self,s:&Session,adapter:&str,device:&str,clock:&dyn Clock)->Result<DeliveryTicket>{
        self.exercise_space()?;
        let stream=device::stream(&self.context(s)?,adapter,device)?;
        self.for_device(&stream,|st|{
            st.refresh_grant(s,clock)?;
            let live=st.live_grant.as_ref().ok_or(Error::new("GRANT_NOT_ACTIVE"))?;
            if live.blocked || live.progress.state()!=ptds_core::grant::State::Active {return Err(Error::new("GRANT_NOT_ACTIVE"));}
            Ok(DeliveryTicket{stream:stream.clone(),grant:live.id.clone(),revision:live.progress.revision(),generation:live.progress.connection_generation()})
        })
    }
    pub fn save_device_delivery(&mut self,s:&Session,ticket:&DeliveryTicket,bytes:Vec<u8>,ids:&dyn Ids,clock:&dyn Clock,cancel:&dyn Fn()->bool)->Result<Value>{
        self.exercise_space()?;
        let payload=parse(&bytes)?;
        let origin=payload.origin.as_ref().ok_or(Error::new("DEVICE_INPUT_INVALID"))?;
        let current=self.device_ticket(s,&origin.adapter,&origin.device,clock)?;
        if ticket.stream!=current.stream || ticket.grant!=current.grant || ticket.revision!=current.revision || ticket.generation!=current.generation {
            return Err(Error::new("GRANT_BINDING_MISMATCH"));
        }
        if cancel(){return Err(Error::new("CANCELLED_NOT_COMMITTED"));}
        self.for_device(&current.stream,|st|{
            let eid=origin.key(&ticket.stream,"event")?;
            let old:Option<(String,String)>=st.conn.query_row("SELECT i.batch_id,s.content_sha256 FROM ingest_event i JOIN source s ON s.source_id=i.source_id WHERE i.event_id=?1",[&eid],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;
            if let Some((request,digest))=old {
                if digest!=canonical::sha256(&bytes) {
                    if origin.adapter != device::GARMIN { return Err(Error::new("EVENT_CONFLICT")); }
                    return st.record_garmin_proposal(s, ticket, &eid, &request, bytes, ids, clock, cancel);
                }
                return st.request_status(s,&request,&clock.utc());
            }
            let next=st.live_grant.as_ref().and_then(|g|g.last_receive).map_or(1,|(i,_)|i+1);
            let event=Event::receive(bytes,&ticket.stream,next,ids,clock)?;
            let batch=Batch{request_id:ids.next()?,grant_id:ticket.grant.clone(),grant_revision:ticket.revision,
                connection_generation:ticket.generation,context:st.context(s)?,events:vec![event]};
            let admitted=st.admit_batch(s,&batch,clock)?;
            if admitted["state"]!="PENDING"{return Ok(admitted);}
            st.commit_batch(s,&batch,clock,cancel)
        })
    }
    pub fn device_view(&mut self,s:&Session,adapter:&str,device:&str,clock:&dyn Clock)->Result<Value>{
        self.exercise_space()?;
        let stream=device::stream(&self.context(s)?,adapter,device)?;
        self.for_device(&stream,|st|st.refresh_grant(s,clock))?;
        self.audited(s,"PAGE","DEVICE_DELIVERY_HISTORY",&clock.utc(),|c|{
            let state=c.query_row("SELECT state FROM grant_history WHERE json_extract(body,'$.scope.stream_id')=?1 ORDER BY audit_seq DESC LIMIT 1",[&stream],|r|r.get::<_,String>(0)).optional().map_err(db)?;
            let mut q=c.prepare("SELECT i.request_id,t.recorded_at FROM batch_intent i JOIN access_event t ON t.seq=i.terminal_audit_seq WHERE i.state='COMMITTED' AND EXISTS(SELECT 1 FROM grant_history h WHERE h.grant_id=i.grant_id AND h.revision=1 AND json_extract(h.body,'$.scope.stream_id')=?1) ORDER BY t.seq DESC LIMIT 50").map_err(db)?;
            let receipts=q.query_map([&stream],|r|Ok(json!({"request":r.get::<_,String>(0)?,"at":r.get::<_,String>(1)?,"state":"COMMITTED"}))).map_err(db)?.collect::<std::result::Result<Vec<_>,_>>().map_err(db)?;
            let state=state.as_deref().unwrap_or("UNCONNECTED");
            let pending = if adapter == device::GARMIN { crate::garmin_review::pending_originals(c,&stream)? } else { Vec::new() };
            Ok(json!({"state":if state=="REVOKED" {"DISCONNECTED"} else {state},"receipts":receipts,"pending":pending}))
        })
    }
}
