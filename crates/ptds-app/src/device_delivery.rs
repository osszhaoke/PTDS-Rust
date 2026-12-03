//! Source adapters for the isolated push and paired-device delivery path.
//! Transport authentication supplies the binding. An event cannot choose its owner.
use crate::{Error, Result, canonical, commands::Context, grants::GrantScope};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const FORMAT: &str = "PTDS-DEVICE-DELIVERY/1";
pub const SOMA: &str = "SOMA_LOCAL_SDK";
pub const SPO2: &str = "OXYGEN.SATURATION";
pub const GARMIN: &str = "GARMIN_DAILY_PUSH";

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeliveryTicket {
    pub stream:String,
    pub grant:String,
    pub revision:u64,
    pub generation:u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub adapter: String,
    pub device: String,
    pub event: String,
    pub day: String,
    pub offset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instant: Option<String>,
}

fn label(value: &str) -> Result<()> {
    if value.is_empty() || value.len()>64 || !value.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c,b'_'|b'-'|b'.')) {
        return Err(Error::new("DEVICE_INPUT_INVALID"));
    }
    Ok(())
}

pub fn metric(adapter:&str)->Result<(&'static str,&'static str)> {
    match adapter {
        SOMA => Ok((SPO2, "%")),
        GARMIN => Ok(("ACTIVITY.STEPS","count")),
        _ => Err(Error::new("DEVICE_SOURCE_UNKNOWN")),
    }
}

pub fn check_scope(adapter:&str, format:&str, metrics:&[String])->bool {
    format==FORMAT && metric(adapter).is_ok_and(|(id,_)| metrics.len()==1 && metrics[0]==id)
}

pub fn check_event(scope:&GrantScope, payload:&crate::synthetic_events::Payload)->Result<()> {
    match &payload.origin {
        Some(origin) if check_scope(&scope.adapter,&scope.format,&scope.metric_ids)
            && origin.adapter==scope.adapter && stream(&scope.context,&origin.adapter,&origin.device)?==scope.stream_id => Ok(()),
        None if scope.adapter==crate::synthetic_events::ADAPTER && scope.format==crate::synthetic_events::FORMAT => Ok(()),
        _=>Err(Error::new("GRANT_SCOPE_MISMATCH"))
    }
}

pub fn stream(ctx:&Context, adapter:&str, device:&str)->Result<String> {
    metric(adapter)?;
    label(device)?;
    let hash=canonical::digest("input/1",&json!(["device-stream/1",ctx.space,ctx.principal,ctx.branch,adapter,device]))?;
    Ok(hash[..32].to_owned())
}

pub fn scope(ctx:&Context, adapter:&str, device:&str)->Result<GrantScope> {
    Ok(GrantScope {context:ctx.clone(), stream_id:stream(ctx,adapter,device)?, adapter:adapter.into(), format:FORMAT.into(),
        metric_ids:vec![metric(adapter)?.0.into()], purpose:"LOCAL_SYNTHETIC_INGEST".into(), nature:"SYNTHETIC".into(),
        operation:"INGEST_BATCH".into(), preserve_original:true, duration_ms:"600000".into(),
        max_events:"1000".into(), max_raw_bytes:"512000".into()})
}

impl Origin {
    pub fn validate(&self,value:&str,metric_id:&str,unit:&str)->Result<()> {
        label(&self.device)?;
        label(&self.event)?;
        crate::provider_api::date(&self.day)?;
        crate::time_profile::offset(&self.offset)?;
        if metric(&self.adapter)?!=(metric_id,unit) {return Err(Error::new("DEVICE_INPUT_INVALID"));}
        let quantity=value.parse::<u64>().map_err(|_|Error::new("DEVICE_INPUT_INVALID"))?;
        if quantity.to_string()!=value {return Err(Error::new("DEVICE_INPUT_INVALID"));}
        if self.adapter==SOMA {
            let at=self.instant.as_deref().ok_or(Error::new("INVALID_INSTANT"))?;
            crate::time_profile::key("INSTANT",at,"","")?;
            if !(1..=100).contains(&quantity) || !at.starts_with(&self.day) || !at.ends_with(&self.offset) {
                return Err(Error::new("DEVICE_INPUT_INVALID"));
            }
        } else if self.instant.is_some(){return Err(Error::new("DEVICE_INPUT_INVALID"));}
        Ok(())
    }
    pub fn key(&self,stream:&str,kind:&str)->Result<String> {
        crate::grants::id(stream)?;
        Ok(canonical::digest("input/1",&json!(["device-event/1",kind,stream,self.event]))?[..32].to_owned())
    }
    pub fn encode(&self,value:u64)->Result<Vec<u8>> {
        let (id,unit)=metric(&self.adapter)?;
        self.validate(&value.to_string(),id,unit)?;
        canonical::bytes(&json!({"format":FORMAT,"metric_id":id,"value":value.to_string(),"unit":unit,"origin":self}))
    }
}

/// Narrow summary projection from a Garmin Health daily delivery. The authenticated
/// subscription is outside this payload. Missing steps do not produce a zero fact.
pub fn garmin_daily(device:&str, bytes:&[u8])->Result<Option<Vec<u8>>> {
    if bytes.len()>65536 {return Err(Error::new("DEVICE_INPUT_INVALID"));}
    #[derive(Deserialize)]
    #[serde(rename_all="camelCase")]
    struct Daily {
        summary_id:String,
        calendar_date:String,
        start_time_offset_in_seconds:i32,
        #[serde(rename="totalSteps", alias="steps")]
        steps:Option<u64>,
    }
    let daily:Daily=serde_json::from_slice(bytes).map_err(|_|Error::new("DEVICE_INPUT_INVALID"))?;
    // The receiver supplies an opaque local subscription identifier. It removes
    // transport identifiers and credentials before passing a daily summary here.
    label(device)?;
    let seconds=daily.start_time_offset_in_seconds;
    if !(-50400..=50400).contains(&seconds)||seconds%60!=0 {return Err(Error::new("INVALID_OFFSET"));}
    let abs=seconds.unsigned_abs();
    let origin=Origin{adapter:GARMIN.into(),device:device.into(),event:daily.summary_id,day:daily.calendar_date,
        offset:format!("{}{:02}:{:02}",if seconds<0{'-'}else{'+'},abs/3600,abs/60%60),instant:None};
    crate::provider_api::date(&origin.day)?;
    label(&origin.event)?;
    daily.steps.map(|steps|origin.encode(steps)).transpose()
}


/// Projection supplied by the locally paired SDK bridge. The acquisition envelope
/// carries one host receipt instant and capture ID across retries. The SDK does
/// not report a per-sample clock or durable realtime packet ID.
pub fn soma_spo2(paired_device:&str, bytes:&[u8])->Result<Option<Vec<u8>>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Frame {
        format:String, device:String, capture:String, received_at:String,
        packet_kind:String, quality:String, unit:String, value:Option<u64>,
    }
    if bytes.len()>4096 {return Err(Error::new("DEVICE_INPUT_INVALID"));}
    let f:Frame=serde_json::from_slice(bytes).map_err(|_|Error::new("DEVICE_INPUT_INVALID"))?;
    label(paired_device)?;
    label(&f.capture)?;
    if f.device!=paired_device {return Err(Error::new("GRANT_BINDING_MISMATCH"));}
    if f.format!="PTDS-SOMA-REALTIME/1" || f.unit!="percent" || f.packet_kind!="realtime" {
        return Err(Error::new("DEVICE_INPUT_INVALID"));
    }
    crate::time_profile::key("INSTANT",&f.received_at,"","")?;
    let offset=if f.received_at.ends_with('Z') {"Z"} else {&f.received_at[f.received_at.len()-6..]};
    match (f.quality.as_str(),f.value) {
        ("zeroUnclassified"|"outsideNominalRange",None)=>Ok(None),
        ("raw",Some(n @ 1..=100))=>{
            let origin=Origin{adapter:SOMA.into(),device:f.device,event:f.capture,
                day:f.received_at[..10].into(),offset:offset.into(),instant:Some(f.received_at)};
            origin.encode(n).map(Some)
        }
        _=>Err(Error::new("DEVICE_INPUT_INVALID"))
    }
}
