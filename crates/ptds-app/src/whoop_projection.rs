//! The local source document contains selected fields, never the vendor envelope or cursor.
use super::*;
use crate::provider_api::{Collection, Record, Window};

const FORMAT: &str = "PTDS-WHOOP-LOCAL-FIELDS/1";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CycleInterval {
    pub start: String,
    pub end: Option<String>,
    pub offset_minutes: String,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum Sample {
    Sleep { uuid: String, nap: bool, light_ms: u64, deep_ms: u64, rem_ms: u64, in_bed_ms: u64 },
    Cycle { id: i64, steps: Option<u64> },
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Row {
    interval: CycleInterval,
    updated_at: String,
    measurement: Sample,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LocalPage {
    format: String,
    collection: Collection,
    more: bool,
    #[serde(rename="data")]
    records: Vec<Row>,
}

#[derive(Default)]
pub(crate) struct Availability { pub pending: bool, pub unscorable: bool, pub sleep_ids: SleepIds }
impl Availability {
    pub fn empty_code(&self) -> &'static str {
        if self.pending { "WHOOP_WAITING_FOR_SCORED_SLEEP" }
        else if self.unscorable { "WHOOP_SLEEP_UNSCORABLE" }
        else { "WHOOP_WAITING_FOR_DATA" }
    }
}
fn stamp(i: OffsetDateTime) -> Result<String> { i.format(&Rfc3339).map_err(|_| invalid()) }
fn local_row(e: Event, measurement: Sample) -> Result<Row> {
    Ok(Row { interval: CycleInterval { start: stamp(e.start)?, end: e.end.map(stamp).transpose()?, offset_minutes:e.offset_minutes.to_string() },
        updated_at:stamp(e.updated_at)?, measurement })
}
pub(crate) fn project(raw: &[u8], collection: Collection, owner: &mut Option<i64>, status: &mut Availability)
    -> Result<(Vec<u8>,Option<String>)> {
    if raw.len()>MAX_PAGE_BYTES {return Err(Error::new("PAGE_BYTE_LIMIT"));}
    let page: Page<serde_json::Value> = serde_json::from_slice(raw).map_err(|_|invalid())?;
    if page.records.len()>25 {return Err(Error::new("RECORD_LIMIT"));}
    let cursor=page.next_token.filter(|c|!c.is_empty());
    if cursor.as_ref().is_some_and(|c|c.len()>1024 || c.chars().any(char::is_control)) {return Err(Error::new("PROVIDER_CURSOR"));}
    let mut records=Vec::new();
    for value in page.records {
        match collection {
            Collection::Cycle => {
                let c: Cycle = serde_json::from_value(value).map_err(|_|invalid())?;
                if c.id<=0 || c.step_count.is_some_and(|n|n>i32::MAX as u64) {return Err(invalid());}
                let owner=*owner.get_or_insert(c.period.user_id);
                let event=c.period.event(owner,Measurement::Cycle{id:c.id,steps:c.step_count})?;
                records.push(local_row(event,Sample::Cycle{id:c.id,steps:c.step_count})?);
            }
            Collection::Sleep => {
                let s: Sleep = serde_json::from_value(value).map_err(|_|invalid())?;
                let owner=*owner.get_or_insert(s.period.user_id);
                let measurement=s.score.as_ref().map(|sco|{
                    let m=&sco.stage_summary;
                    Sample::Sleep{uuid:s.id.to_ascii_lowercase(),nap:s.nap,light_ms:m.total_light_sleep_time_milli,
                        deep_ms:m.total_slow_wave_sleep_time_milli,rem_ms:m.total_rem_sleep_time_milli,in_bed_ms:m.total_in_bed_time_milli}
                });
                let event=s.into_event(owner)?;
                status.sleep_ids.observe(&event.measurement)?;
                match event.measurement {
                    Measurement::Sleep{score:SleepScore::Pending,..} => status.pending=true,
                    Measurement::Sleep{score:SleepScore::Unscorable,..} => status.unscorable=true,
                    _ => records.push(local_row(event,measurement.ok_or_else(invalid)?)?),
                }
            }
            Collection::DailyActivity => return Err(Error::new("PROVIDER_BINDING")),
        }
    }
    let local=LocalPage{format:FORMAT.into(),collection,more:cursor.is_some(),records};
    Ok((serde_json::to_vec(&local).map_err(|_|invalid())?,cursor))
}
pub(crate) fn read(raw: &[u8], collection: Collection, index: usize, window: &Window) -> Result<(Vec<Record>,Option<String>)> {
    let page:LocalPage=serde_json::from_slice(raw).map_err(|_|invalid())?;
    if page.format!=FORMAT || page.collection!=collection || page.records.len()>25 {return Err(invalid());}
    let mut out=Vec::new();
    for (n,r) in page.records.into_iter().enumerate() {
        let start=instant(&r.interval.start)?;
        let end=r.interval.end.as_deref().map(instant).transpose()?;
        let minutes: i16 = r.interval.offset_minutes.parse().map_err(|_|invalid())?;
        let offset=time::UtcOffset::from_whole_seconds(i32::from(minutes)*60).map_err(|_|invalid())?;
        if minutes.to_string()!=r.interval.offset_minutes || minutes.unsigned_abs()>14*60 || end.is_some_and(|e| e<=start) {return Err(invalid());}
        instant(&r.updated_at)?;
        let start_day = start.to_offset(offset).date();
        let end_day = end.map(|e|e.to_offset(offset).date());
        if start_day>crate::provider_api::date(&window.end_day)? ||
            end_day.is_some_and(|d| crate::provider_api::date(&window.start_day).is_ok_and(|low|d<low)) {
            return Err(Error::new("OUTSIDE_WINDOW"));
        }
        let version = crate::canonical::sha256(&serde_json::to_vec(&(&r.interval,&r.measurement)).map_err(|_|invalid())?);
        let (vendor_id,day,metric,unit,value,kind,cycle)=match (&r.measurement,collection) {
            (Sample::Cycle{id,steps},Collection::Cycle) if *id>0 && steps.is_none_or(|x|x<=i32::MAX as u64) =>
                (id.to_string(),start_day,"ACTIVITY.STEPS","count",steps.map(|n|n.to_string()),None,Some(r.interval.clone())),
            (Sample::Sleep{uuid,nap,light_ms,deep_ms,rem_ms,in_bed_ms},Collection::Sleep) => {
                if uuid.len()!=36 || !uuid.bytes().enumerate().all(|(i,c)|if matches!(i,8|13|18|23){c==b'-'}else{c.is_ascii_hexdigit()&&!c.is_ascii_uppercase()}) {return Err(invalid());}
                let end=end.ok_or_else(invalid)?;
                let duration=light_ms.checked_add(*deep_ms).and_then(|n|n.checked_add(*rem_ms)).ok_or_else(invalid)?;
                if duration>*in_bed_ms || i128::from(*in_bed_ms)>(end-start).whole_milliseconds() {return Err(Error::new("PROVIDER_DURATION_CONFLICT"));}
                let value=if duration%1000==0{(duration/1000).to_string()}else{format!("{}.{:03}",duration/1000,duration%1000).trim_end_matches('0').to_owned()};
                (uuid.clone(),end.to_offset(offset).date(),"SLEEP.PERIOD_DURATION","s",Some(value),Some(if *nap{"nap"}else{"main"}.into()),None)
            }
            _=>return Err(invalid()),
        };
        out.push(Record{vendor_id,vendor_day:day.to_string(),collection,content_version:version,json_pointer:format!("/data/{n}"),
            metric_id:metric.into(),unit:unit.into(),value,provider_timestamp:Some(r.updated_at),
            bedtime_start:kind.as_ref().map(|_|r.interval.start),bedtime_end:kind.as_ref().and(r.interval.end),sleep_type:kind,cycle_interval:cycle});
    }
    Ok((out,page.more.then(||(index+1).to_string())))
}

