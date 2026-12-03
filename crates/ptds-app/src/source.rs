//! Typed provenance. Content digests never allocate occurrence identities.
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SourceKind {
    Csv,
    Xlsx,
    ImageOcr,
    SyntheticEvent,
    ProviderApi,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CsvLocation {
    pub ordinal: String,
    pub byte_start: String,
    pub byte_end: String,
    pub line_start: String,
    pub line_end: String,
    pub kind: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OuraMetricLocation {
    pub connection_id: String,
    pub fetch_request_id: String,
    pub vendor_id: String,
    pub vendor_day: String,
    pub collection: crate::provider_api::Collection,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
pub enum Locator {
    EightSleepReading { #[serde(default,skip_serializing_if="Option::is_none")] evidence:Option<crate::eight_sleep::compat::Evidence>, #[serde(default,skip_serializing_if="Option::is_none")] business_key:Option<String>, connection_id:String, fetch_request_id:String, vendor_day:String, side:String, tool:String, field:String, #[serde(default,skip_serializing_if="Option::is_none")] source_unit:Option<String>, #[serde(default,skip_serializing_if="Option::is_none")] account_zone:Option<String>, dictionary:String },
    GarminPersonalDay { connection_id: String, fetch_request_id: String, vendor_day: String },
    OuraExportRow {span: CsvLocation, vendor_day:String},
    OuraMetric { location: OuraMetricLocation },
    ProviderJson {
        location: crate::provider_api::ProviderLocation,
    },
    SyntheticEvent {
        event_id: String,
        stream_id: String,
        receive_index: String,
        host_receive_utc: String,
        host_monotonic_ms: String,
        clock_uncertainty: String,
        origin: String,
        device_id: Option<String>,
        device_time: Option<String>,
        device_sequence: Option<String>,
        absence_reason: String,
        byte_start: String,
        byte_end: String,
    },
    WorkbookCell { location: WorkbookLocation },
    MappedCsvRecord { span: CsvLocation, mapping: crate::mapped_table::Mapping, dictionary: String,
        #[serde(default,skip_serializing_if="Option::is_none")] reviewed_date:Option<String>, #[serde(default,skip_serializing_if="Option::is_none")] template_key:Option<String> },
    CsvRecord {
        span: CsvLocation,
    },
    ImageRegion {
        #[serde(with = "number")]
        page: u32,
        #[serde(with = "number")]
        width: u32,
        #[serde(with = "number")]
        height: u32,
        #[serde(with = "rectangle")]
        rect: [u32; 4],
        #[serde(with = "number")]
        rotation: u16,
        #[serde(with = "rectangle")]
        engine_rect: [u32; 4],
        engine_coordinates: String,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkbookLocation {
    pub relationship: String, pub sheet: String, pub part: String, pub date_1904: bool, #[serde(with="number")] pub header_row:u32,
    pub date: String, pub metric: String, pub value: String, pub unit: String,
    pub offset: String, pub dictionary: String,
}
impl Locator {
    pub fn validate(&self, byte_length: usize, dimensions: Option<[u32; 2]>) -> Result<()> {
        match self {
            Self::EightSleepReading {evidence,business_key,connection_id,fetch_request_id,vendor_day,side,tool,field,source_unit,account_zone,dictionary} => {
                crate::grants::id(connection_id)?;
                crate::grants::id(fetch_request_id)?;
                crate::provider_api::date(vendor_day)?;
                if let Some(e)=evidence{
                    e.validate(vendor_day,side,tool,field)?;
                    if business_key.as_deref()!=Some(crate::eight_sleep::compat::identity(vendor_day,side,field,e)?.as_str()){return Err(Error::new("INVALID_PROVIDER_LOCATOR"));}
                }else if business_key.is_some(){return Err(Error::new("INVALID_PROVIDER_LOCATOR"));}
                if account_zone.as_deref().is_some_and(|z|crate::oura_calendar::validate_name(z).is_err()) || source_unit.as_ref().is_some_and(|u|u.len()>32||u.chars().any(char::is_control)) || byte_length!=0 || dimensions.is_some() || dictionary!=crate::eight_sleep::VERSION
                    || evidence.is_none() && (!matches!(side.as_str(),"left"|"right") || !matches!(tool.as_str(),"get_sleep_days"|"get_temperature_settings"))
                    || field.is_empty() || field.len()>96 || field.chars().any(char::is_control) {return Err(Error::new("INVALID_PROVIDER_LOCATOR"));}
            }
            Self::GarminPersonalDay{connection_id,fetch_request_id,vendor_day} => {
                crate::grants::id(connection_id)?;
                crate::grants::id(fetch_request_id)?;
                crate::provider_api::date(vendor_day)?;
                if byte_length != 0 || dimensions.is_some() {return Err(Error::new("INVALID_PROVIDER_LOCATOR"));}
            }
            Self::OuraMetric {location} => {
                crate::grants::id(&location.connection_id)?;
                crate::grants::id(&location.fetch_request_id)?;
                crate::provider_api::date(&location.vendor_day)?;
                if byte_length != 0 || dimensions.is_some() || location.vendor_id.is_empty() || location.vendor_id.len()>256 || location.vendor_id.chars().any(char::is_control) {
                    return Err(Error::new("INVALID_PROVIDER_LOCATOR"));
                }
            }
            Self::ProviderJson { location } => {
                crate::grants::id(&location.connection_id)?;
                crate::grants::id(&location.fetch_request_id)?;
                crate::provider_api::date(&location.vendor_day)?;
                crate::grants::uint(&location.page_index)?;
                if dimensions.is_some()
                    || byte_length == 0
                    || location.account_identity.is_some()
                    || location.device_identity.is_some()
                    || !location.json_pointer.starts_with("/data/")
                    || location.response_sha256.len() != 64
                    || location.content_version.len() != 64
                {
                    return Err(Error::new("INVALID_PROVIDER_LOCATOR"));
                }
            }
            Self::SyntheticEvent {
                event_id,
                stream_id,
                receive_index,
                host_receive_utc,
                host_monotonic_ms,
                clock_uncertainty,
                origin,
                device_id,
                device_time,
                device_sequence,
                absence_reason,
                byte_start,
                byte_end,
            } => {
                crate::grants::id(event_id)?;
                crate::grants::id(stream_id)?;
                crate::grants::uint(host_monotonic_ms)?;
                crate::time_profile::key("INSTANT", host_receive_utc, "", "")?;
                if dimensions.is_some()
                    || crate::grants::uint(receive_index)? == 0
                    || clock_uncertainty != "UNKNOWN"
                    || origin != "HOST"
                    || device_id.is_some()
                    || device_time.is_some()
                    || device_sequence.is_some()
                    || absence_reason != "NOT_APPLICABLE_TO_SYNTHETIC_SOURCE"
                    || byte_start != "0"
                    || byte_end != &byte_length.to_string()
                {
                    return Err(Error::new("INVALID_LOCATOR"));
                }
            }
            Self::OuraExportRow{span,vendor_day}=>{crate::provider_api::date(vendor_day)?;Self::CsvRecord{span:span.clone()}.validate(byte_length,dimensions)?;}
            Self::MappedCsvRecord{span,mapping,dictionary,reviewed_date,template_key}=>{
                if template_key.as_ref().is_some_and(|k|k.len()!=64||!k.bytes().all(|c|c.is_ascii_hexdigit())){return Err(Error::new("INVALID_LOCATOR"))}
                if let Some(d)=reviewed_date{crate::provider_api::date(d)?;}
                if dictionary.len()!=64 || !matches!(mapping.delimiter,','|'\t'){return Err(Error::new("INVALID_LOCATOR"))}
                Self::CsvRecord{span:span.clone()}.validate(byte_length,dimensions)?;
            }
            Self::WorkbookCell{location}=>{
                if byte_length==0 || dimensions.is_some() || location.sheet.is_empty() || location.relationship.is_empty() || location.part.is_empty() || location.dictionary.len()!=64
                    || [&location.date,&location.metric,&location.value,&location.unit].iter().any(|s|s.is_empty()||s.len()>12){return Err(Error::new("INVALID_LOCATOR"))}
                crate::time_profile::offset(&location.offset)?;
            }
            Self::CsvRecord { span } => {
                let a = span
                    .byte_start
                    .parse::<usize>()
                    .map_err(|_| Error::new("INVALID_LOCATOR"))?;
                let b = span
                    .byte_end
                    .parse::<usize>()
                    .map_err(|_| Error::new("INVALID_LOCATOR"))?;
                let line = span
                    .line_start
                    .parse::<usize>()
                    .map_err(|_| Error::new("INVALID_LOCATOR"))?;
                let end = span
                    .line_end
                    .parse::<usize>()
                    .map_err(|_| Error::new("INVALID_LOCATOR"))?;
                if dimensions.is_some() || a >= b || b > byte_length || line == 0 || end < line {
                    return Err(Error::new("INVALID_LOCATOR"));
                }
            }
            Self::ImageRegion {
                page,
                width,
                height,
                rect,
                rotation,
                engine_rect,
                engine_coordinates,
            } => {
                if *page != 0
                    || dimensions != Some([*width, *height])
                    || *width == 0
                    || *height == 0
                    || u64::from(*width) * u64::from(*height) > 4_000_000
                {
                    return Err(Error::new("IMAGE_DIMENSION_MISMATCH"));
                }
                let [x, y, r, b] = *rect;
                if x >= r || y >= b || r > *width || b > *height {
                    return Err(Error::new("INVALID_LOCATOR"));
                }
                if engine_coordinates != "TOP_LEFT_HALF_OPEN_PIXELS"
                    || inverse_rect(*engine_rect, *width, *height, *rotation)? != *rect
                {
                    return Err(Error::new("COORDINATE_MISMATCH"));
                }
            }
        }
        Ok(())
    }
}
/// Inverse of a clockwise rotation of the original image. Coordinates are edges.
pub fn inverse_rect(r: [u32; 4], w: u32, h: u32, rotation: u16) -> Result<[u32; 4]> {
    let [x, y, a, b] = r;
    let (rw, rh) = match rotation {
        0 | 180 => (w, h),
        90 | 270 => (h, w),
        _ => return Err(Error::new("ROTATION_NOT_SUPPORTED")),
    };
    if x >= a || y >= b || a > rw || b > rh {
        return Err(Error::new("INVALID_LOCATOR"));
    }
    Ok(match rotation {
        0 => r,
        90 => [y, h - a, b, h - x],
        180 => [w - a, h - b, w - x, h - y],
        270 => [w - b, x, w - y, a],
        _ => unreachable!(),
    })
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Original {
    pub original_id: String,
    pub media_type: String,
    pub sha256: String,
    pub byte_length: String,
    #[serde(with = "dimensions")]
    pub dimensions: Option<[u32; 2]>,
    pub availability: String,
}

pub(crate) mod number {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    pub fn serialize<T: ToString, S: Serializer>(v: &T, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&v.to_string())
    }
    pub fn deserialize<'de, T: std::str::FromStr + ToString, D: Deserializer<'de>>(
        d: D,
    ) -> Result<T, D::Error> {
        let s = String::deserialize(d)?;
        let v = s.parse::<T>().map_err(|_| D::Error::custom("UINT"))?;
        if v.to_string() != s {
            return Err(D::Error::custom("UINT"));
        }
        Ok(v)
    }
}
mod rectangle {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
    pub fn serialize<S: Serializer>(v: &[u32; 4], s: S) -> Result<S::Ok, S::Error> {
        v.map(|n| n.to_string()).serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u32; 4], D::Error> {
        let values = <[String; 4]>::deserialize(d)?;
        let mut out = [0; 4];
        for (i, s) in values.iter().enumerate() {
            out[i] = s.parse().map_err(|_| D::Error::custom("UINT"))?;
            if out[i].to_string() != *s {
                return Err(D::Error::custom("UINT"));
            }
        }
        Ok(out)
    }
}
mod dimensions {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
    pub fn serialize<S: Serializer>(v: &Option<[u32; 2]>, s: S) -> Result<S::Ok, S::Error> {
        v.map(|a| a.map(|n| n.to_string())).serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[u32; 2]>, D::Error> {
        let values = Option::<[String; 2]>::deserialize(d)?;
        values
            .map(|a| {
                let mut out = [0; 2];
                for (i, s) in a.iter().enumerate() {
                    out[i] = s.parse().map_err(|_| D::Error::custom("UINT"))?;
                    if out[i].to_string() != *s {
                        return Err(D::Error::custom("UINT"));
                    }
                }
                Ok(out)
            })
            .transpose()
    }
}
