use crate::{Definition, Error, Result, canonical, time_profile};
use ptds_core::{model::Nature, numeric::Decimal};
use serde::{Deserialize, Serialize};
pub const HEADER: [&str; 12] = [
    "metric_id",
    "value_state",
    "value",
    "unit",
    "time_kind",
    "observed_at",
    "observed_date",
    "utc_offset",
    "nature",
    "trust_tier",
    "trust_basis",
    "note",
];
pub const MAX_BYTES: usize = 10 * 1024 * 1024;
pub use crate::ingest::ObservationData as Row;
pub use crate::source::CsvLocation as Location;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parsed {
    #[serde(skip)]
    pub bytes: Vec<u8>,
    pub content_sha256: String,
    pub source_kind: String,
    pub bom: bool,
    pub locations: Vec<Location>,
    pub rows: Vec<Row>,
}
#[derive(Clone, Copy, PartialEq)]
enum State {
    Start,
    Plain,
    Quoted,
    Closed,
}
pub(crate) fn spans(data: &[u8], delimiter: u8, cancel: &dyn Fn() -> bool) -> Result<Vec<(usize, usize, usize, usize)>> {
    let mut i = if data.starts_with(&[239, 187, 191]) {
        3
    } else {
        0
    };
    let mut start = i;
    let mut line = 1;
    let mut first = 1;
    let mut state = State::Start;
    let mut spans = Vec::new();
    while i < data.len() {
        if i % 65536 == 0 && cancel() {
            return Err(Error::new("CANCELLED"));
        }
        if i - start >= 65536 || line > 50_000 {
            return Err(Error::new("LIMIT_EXCEEDED"));
        }
        let b = data[i];
        let newline = b == b'\n' || b == b'\r';
        let width = if b == b'\r' {
            if data.get(i + 1) != Some(&b'\n') {
                return Err(Error::new("LONE_CR").located(i, line));
            }
            2
        } else {
            1
        };
        if newline {
            if state == State::Quoted {
                line += 1;
                i += width;
                continue;
            }
            spans.push((start, i + width, first, line));
            i += width;
            start = i;
            line += 1;
            first = line;
            state = State::Start;
            continue;
        }
        state = match (state, b) {
            (State::Start, b'"') => State::Quoted,
            (State::Start, c) if c == delimiter => State::Start,
            (State::Start, _) => State::Plain,
            (State::Plain, b'"') => return Err(Error::new("CSV_QUOTE").located(i, line)),
            (State::Plain, c) if c == delimiter => State::Start,
            (State::Plain, _) => State::Plain,
            (State::Quoted, b'"') => State::Closed,
            (State::Quoted, _) => State::Quoted,
            (State::Closed, b'"') => State::Quoted,
            (State::Closed, c) if c == delimiter => State::Start,
            (State::Closed, _) => return Err(Error::new("CSV_QUOTE").located(i, line)),
        };
        i += 1;
    }
    if state == State::Quoted {
        return Err(Error::new("CSV_UNCLOSED_QUOTE").located(start, first));
    }
    if start < data.len() {
        spans.push((start, data.len(), first, line))
    }
    if spans.iter().any(|(a, b, _, _)| b - a > 65536) {
        return Err(Error::new("LIMIT_EXCEEDED"));
    }
    Ok(spans)
}
pub fn parse(data: Vec<u8>, defs: &[Definition], cancel: &dyn Fn() -> bool) -> Result<Parsed> {
    parse_nature(data, defs, "SYNTHETIC", true, cancel)
}
/// For an existing observation's reviewed correction only. General import stays synthetic.
pub fn parse_correction(
    data: Vec<u8>,
    defs: &[Definition],
    profile: &crate::provider_admission::AssetProfile,
    cancel: &dyn Fn() -> bool,
) -> Result<Parsed> {
    profile.validate()?;
    let parsed = parse_nature(data, defs, &profile.nature, false, cancel)?;
    if parsed.rows.len() != 1 {
        return Err(Error::new("CORRECTION_SINGLE_ROW_REQUIRED"));
    }
    Ok(parsed)
}
fn parse_nature(
    data: Vec<u8>,
    defs: &[Definition],
    nature: &str,
    allow_measurement: bool,
    cancel: &dyn Fn() -> bool,
) -> Result<Parsed> {
    if data.len() > MAX_BYTES {
        return Err(Error::new("LIMIT_EXCEEDED"));
    }
    if data.contains(&0) {
        return Err(Error::new("NUL"));
    }
    std::str::from_utf8(&data).map_err(|_| Error::new("INVALID_UTF8"))?;
    let spans = spans(&data, b',', cancel)?;
    let mut rows = Vec::new();
    let mut locations = Vec::new();
    let mut header = false;
    let mut measurement = false;
    for (start, end, first, last) in spans {
        if rows.len() % 256 == 0 && cancel() {
            return Err(Error::new("CANCELLED"));
        }
        let raw = &data[start..end];
        let blank = raw == b"\n" || raw == b"\r\n";
        let mut loc = Location {
            ordinal: "0".into(),
            byte_start: start.to_string(),
            byte_end: end.to_string(),
            line_start: first.to_string(),
            line_end: last.to_string(),
            kind: if blank {
                "GAP"
            } else if !header {
                "HEADER"
            } else {
                "DATA"
            }
            .into(),
        };
        if blank {
            locations.push(loc);
            continue;
        }
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(false)
            .from_reader(raw);
        let mut it = reader.records();
        let record = it
            .next()
            .ok_or_else(|| Error::new("EMPTY_RECORD"))?
            .map_err(|_| Error::new("INVALID_CSV"))?;
        if it.next().is_some() {
            return Err(Error::new("CSV_COLUMNS").at(rows.len() + 1));
        }
        if record.iter().any(|s| s.len() > 4096) {
            return Err(Error::new("FIELD_LIMIT"));
        }
        if !header {
            measurement = allow_measurement && record.iter().eq(["metric","value","unit","date","utc_offset"]);
            if !measurement && record.iter().ne(HEADER) {
                return Err(Error::new("CSV_HEADER"));
            }
            header = true;
            locations.push(loc);
            continue;
        }
        if rows.len() >= 10_000 {
            return Err(Error::new("LIMIT_EXCEEDED"));
        }
        loc.ordinal = (rows.len() + 1).to_string();
        let f: Vec<_> = if measurement {
            if record.len()!=5 {return Err(Error::new("CSV_COLUMNS").at(rows.len()+1))}
            let metric=match &record[0] {
                "Steps"|"步数"|"ACTIVITY.STEPS"=>"ACTIVITY.STEPS",
                "Sleep"|"逐段睡眠时长"|"SLEEP.PERIOD_DURATION"=>"SLEEP.PERIOD_DURATION",
                _=>return Err(Error::new("UNKNOWN_METRIC").at(rows.len()+1)),
            };
            vec![metric,"EXACT",&record[1],&record[2],"DATE","",&record[3],&record[4],"SYNTHETIC","UNASSESSED","",""]
        } else {
            if record.len()!=12 {return Err(Error::new("CSV_COLUMNS").at(rows.len()+1))}
            record.iter().collect()
        };
        let row_result: Result<Row> = (|| {
            let id = f[0].as_bytes();
            if id.is_empty()
                || id.len() > 64
                || !id[0].is_ascii_uppercase()
                || !id
                    .iter()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b"_.".contains(b))
            {
                return Err(Error::new("METRIC_ID"));
            }
            let def = defs
                .iter()
                .find(|d| d.metric_id == f[0])
                .ok_or_else(|| Error::new("UNKNOWN_METRIC"))?;
            if def.from_unit != f[3] {
                return Err(Error::new("UNIT_MISMATCH"));
            }
            let canonical_value = match f[1] {
                "EXACT" => {
                    let v = Decimal::parse(f[2])?;
                    if def.nonnegative && v.coefficient() < 0 {
                        return Err(Error::new("INVALID_INPUT"));
                    }
                    Some(v.canonical())
                }
                "MISSING" | "UNKNOWN" if f[2].is_empty() => None,
                _ => return Err(Error::new("INVALID_VALUE_STATE")),
            };
            let time_key = time_profile::key(f[4], f[5], f[6], f[7])?;
            Nature::parse(f[8])?;
            if f[8] != nature {
                return Err(Error::new("NATURE_NOT_ADMITTED"));
            }
            if !matches!((f[9], f[10]), ("UNASSESSED", ""))
                && !(f[9] == "DECLARED" && !f[10].is_empty() && f[10].len() <= 256)
            {
                return Err(Error::new("INVALID_TRUST"));
            }
            if f[11].len() > 1024 {
                return Err(Error::new("NOTE_LIMIT"));
            }
            Ok(Row {
                metric_id: f[0].into(),
                value_state: f[1].into(),
                value: f[2].into(),
                canonical_value,
                unit: f[3].into(),
                time_kind: f[4].into(),
                observed_at: f[5].into(),
                observed_date: f[6].into(),
                utc_offset: f[7].into(),
                time_key,
                nature: f[8].into(),
                trust_tier: f[9].into(),
                trust_basis: f[10].into(),
                note: f[11].into(),
                location: crate::source::Locator::CsvRecord { span: loc.clone() },
                ordinal: loc.ordinal.clone(),
                locator_id: String::new(),
            })
        })();
        rows.push(row_result.map_err(|e| e.at(rows.len() + 1).located(start, first))?);
        locations.push(loc);
    }
    if rows.is_empty() {
        return Err(Error::new("EMPTY_INPUT"));
    }
    Ok(Parsed {
        content_sha256: canonical::sha256(&data),
        source_kind: "CSV".into(),
        bom: data.starts_with(&[239, 187, 191]),
        bytes: data,
        locations,
        rows,
    })
}

impl Parsed {
    pub fn into_candidate(self) -> crate::ingest::Candidate {
        crate::ingest::Candidate {
            original: crate::source::Original {
                original_id: String::new(),
                media_type: "text/csv".into(),
                sha256: self.content_sha256,
                byte_length: self.bytes.len().to_string(),
                dimensions: None,
                availability: "AVAILABLE".into(),
            },
            bytes: self.bytes,
            source_kind: crate::source::SourceKind::Csv,
            origin_kind: "GENERATED_CSV".into(),
            base_rows: self.rows.clone(),
            rows: self.rows,
            locations: self
                .locations
                .into_iter()
                .map(|span| crate::source::Locator::CsvRecord { span })
                .collect(),
            locator_ids: vec![],
            extraction: None,
            edits: vec![],
            csv_bom: Some(self.bom),
        }
    }
}
