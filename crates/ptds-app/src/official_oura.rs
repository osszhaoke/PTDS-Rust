//! User-selected Oura CSV. A Trends daily total is never a sleep segment.
use crate::{Error,Result,canonical,ingest::{Candidate,ObservationData},source::{Original,SourceKind,Locator,CsvLocation}};

pub const ORIGIN:&str="OWNER_OURA_EXPORT/1";

pub fn parse(bytes:Vec<u8>,nature:&str)->Result<Candidate>{
    let bad=||Error::new("OURA_EXPORT_SHAPE");
    if !matches!(nature,"REAL"|"SYNTHETIC") || bytes.is_empty() || bytes.len()>crate::csv_input::MAX_BYTES || bytes.contains(&0){return Err(bad());}
    let mut selected=None;
    for delimiter in [b',',b';']{
        let mut reader=csv::ReaderBuilder::new().delimiter(delimiter).from_reader(bytes.as_slice());
        let header=reader.headers().map_err(|_|bad())?.clone();
        if header.len()<=1{continue;}
        let headers:Vec<_>=header.iter().map(|s|s.trim().to_ascii_lowercase().replace(' ',"_")).collect();
        if headers.iter().any(String::is_empty)||headers.iter().collect::<std::collections::BTreeSet<_>>().len()!=headers.len(){return Err(bad());}
        let col=|keys:&[&str]|headers.iter().position(|s|keys.contains(&s.as_str()));
        let Some(day)=col(&["day","date","summary_date"])else{continue};
        if selected.is_some(){return Err(bad());}
        selected=Some((delimiter,day,col(&["steps","total_steps"]),col(&["total_sleep_duration"]),col(&["id"]),col(&["type"]),col(&["bedtime_start"]),col(&["bedtime_end"])));
    }
    let (delimiter,day,steps,duration,id,kind,start,end)=selected.ok_or_else(bad)?;
    let segments=duration.zip(id).zip(kind).zip(start).zip(end);
    if steps.is_none() && segments.is_none(){return Err(Error::new("OURA_EXPORT_NO_SUPPORTED_METRIC"));}
    let mut reader=csv::ReaderBuilder::new().delimiter(delimiter).from_reader(bytes.as_slice());
    reader.headers().map_err(|_|bad())?;
    let mut rec=csv::StringRecord::new();let mut rows=Vec::new();let mut locations=Vec::new();let mut seen=std::collections::BTreeSet::new();
    while reader.read_record(&mut rec).map_err(|_|bad())? {
        let vendor_day=&rec[day];crate::provider_api::date(vendor_day)?;
        let pos=rec.position().ok_or_else(bad)?;
        let span=CsvLocation{ordinal:(locations.len()+1).to_string(),byte_start:pos.byte().to_string(),byte_end:reader.position().byte().to_string(),line_start:pos.line().to_string(),line_end:pos.line().to_string(),kind:"DATA".into()};
        let mut push=|metric:&str,unit:&str,raw:&str,key:&str|->Result<()>{
            if raw.is_empty(){return Ok(());}
            let n=raw.parse::<u64>().map_err(|_|bad())?;if n.to_string()!=raw || !seen.insert((metric.to_owned(),key.to_owned()))||rows.len()>=10_000{return Err(bad());}
            let location=Locator::OuraExportRow{span:span.clone(),vendor_day:vendor_day.into()};
            if locations.last()!=Some(&location){locations.push(location.clone());}
            rows.push(ObservationData{metric_id:metric.into(),value_state:"EXACT".into(),value:n.to_string(),canonical_value:Some(n.to_string()),unit:unit.into(),
                time_kind:"UNKNOWN".into(),time_key:"UNKNOWN".into(),observed_at:String::new(),observed_date:String::new(),utc_offset:String::new(),nature:nature.into(),trust_tier:"UNASSESSED".into(),trust_basis:String::new(),note:String::new(),location,ordinal:(rows.len()+1).to_string(),locator_id:String::new()});
            Ok(())
        };
        if let Some(i)=steps{push("ACTIVITY.STEPS","count",&rec[i],vendor_day)?;}
        if let Some(((((duration,id),kind),start),end))=segments{
            if matches!(&rec[kind],"rest"|"deleted"){continue;}
            if !matches!(&rec[kind],"sleep"|"long_sleep"|"late_nap"|"nap") || rec[id].is_empty() || rec[id].len()>256 || rec[duration].is_empty(){return Err(bad());}
            for i in [start,end]{crate::time_profile::key("INSTANT",&rec[i],"","")?;}
            crate::oura::validate_sleep_interval(&rec[start], &rec[end], Some(&rec[duration]))
                .map_err(|e| match e.code {
                    "PROVIDER_INTERVAL" => Error::new("OURA_EXPORT_SLEEP_INTERVAL"),
                    "PROVIDER_DURATION_CONFLICT" => Error::new("OURA_EXPORT_SLEEP_DURATION"),
                    _ => e,
                })?;
            push("SLEEP.PERIOD_DURATION","s",&rec[duration],&rec[id])?;
        }
    }
    if rows.is_empty(){return Err(Error::new("OURA_EXPORT_NO_SUPPORTED_METRIC"));}
    let original=Original{original_id:String::new(),media_type:"text/csv".into(),sha256:canonical::sha256(&bytes),byte_length:bytes.len().to_string(),dimensions:None,availability:"AVAILABLE".into()};
    Ok(Candidate{csv_bom:Some(bytes.starts_with(&[239,187,191])),bytes,source_kind:SourceKind::Csv,origin_kind:ORIGIN.into(),original,base_rows:rows.clone(),rows,locations,locator_ids:vec![],extraction:None,edits:vec![]})
}
