//! Explicit column projection. The original bytes and physical CSV record spans remain authoritative.
use crate::{
    Error, Result, canonical,
    csv_input::{self, Location, Parsed},
    ingest::ObservationData,
    source::Locator,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Encoding {
    Utf8,
    Gb18030,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    pub encoding: Encoding,
    pub delimiter: char,
    #[serde(with = "crate::source::number")]
    pub date: usize,
    #[serde(with = "crate::source::number")]
    pub metric: usize,
    #[serde(with = "crate::source::number")]
    pub value: usize,
    #[serde(with = "crate::source::number")]
    pub unit: usize,
    pub offset: String,
}
#[derive(Clone)]
struct Record {
    cells: Vec<String>,
    location: Location,
}
struct Table {
    header: Record,
    records: Vec<Record>,
    locations: Vec<Location>,
}

fn decode(bytes: &[u8], encoding: Encoding) -> Result<String> {
    if encoding == Encoding::Utf8 || bytes.is_ascii() {
        return std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| Error::new("TABLE_ENCODING"));
    }
    crate::table_encoding::decode_gb(bytes)
}
fn table(
    bytes: &[u8],
    encoding: Encoding,
    delimiter: char,
    cancel: &dyn Fn() -> bool,
) -> Result<Table> {
    if bytes.len() > csv_input::MAX_BYTES || bytes.contains(&0) {
        return Err(Error::new("LIMIT_EXCEEDED"));
    }
    if !matches!(delimiter, ',' | '\t') {
        return Err(Error::new("TABLE_DELIMITER"));
    }
    if encoding == Encoding::Gb18030 && bytes.starts_with(b"\xef\xbb\xbf") {
        return Err(Error::new("TABLE_ENCODING"));
    }
    let mut header: Option<Record> = None;
    let mut records = Vec::new();
    let mut locations = Vec::new();
    for (start, end, first, last) in csv_input::spans(bytes, delimiter as u8, cancel)? {
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        let raw = &bytes[start..end];
        let gap = matches!(raw, b"\n" | b"\r\n");
        let data = header.is_some() && !gap;
        let location = Location {
            ordinal: if data {
                (records.len() + 1).to_string()
            } else {
                "0".into()
            },
            byte_start: start.to_string(),
            byte_end: end.to_string(),
            line_start: first.to_string(),
            line_end: last.to_string(),
            kind: if gap {
                "GAP"
            } else if data {
                "DATA"
            } else {
                "HEADER"
            }
            .into(),
        };
        locations.push(location.clone());
        if gap {
            continue;
        }
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter as u8)
            .has_headers(false)
            .from_reader(raw);
        let row = reader
            .byte_records()
            .next()
            .transpose()
            .map_err(|_| Error::new("INVALID_CSV"))?
            .ok_or(Error::new("EMPTY_RECORD"))?;
        if !(4..=64).contains(&row.len())
            || row.iter().any(|s| s.len() > 4096)
            || records.len() >= 10_000
        {
            return Err(Error::new("TABLE_COLUMNS"));
        }
        let cells = row
            .iter()
            .map(|s| decode(s, encoding))
            .collect::<Result<Vec<_>>>()?;
        if let Some(h) = &header {
            if cells.len() != h.cells.len() {
                return Err(Error::new("TABLE_COLUMNS").located(start, first));
            }
            records.push(Record { cells, location });
        } else {
            header = Some(Record { cells, location })
        }
    }
    if records.is_empty() {
        return Err(Error::new("EMPTY_INPUT"));
    }
    Ok(Table {
        header: header.ok_or(Error::new("CSV_HEADER"))?,
        records,
        locations,
    })
}

pub fn columns(
    bytes: &[u8],
    encoding: Encoding,
    delimiter: char,
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<String>> {
    Ok(table(bytes, encoding, delimiter, cancel)?.header.cells)
}

pub(crate) fn day(value: &str) -> Option<String> {
    let components: Vec<_> = value.split(['-', '/', '.']).collect();
    if components.len() != 3
        || components[0].len() != 4
        || components[1..].iter().any(|s| s.is_empty() || s.len() > 2)
        || !components
            .iter()
            .all(|s| s.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let iso = format!(
        "{}-{:0>2}-{:0>2}",
        components[0], components[1], components[2]
    );
    crate::provider_api::date(&iso).ok().map(|_| iso)
}
pub type DateEdits = std::collections::BTreeMap<String, String>;
fn project(
    t: &Table,
    map: &Mapping,
    edits: &DateEdits,
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<ObservationData>> {
    if edits.len() > t.records.len()
        || edits.iter().any(|(line, date)| {
            line.parse::<usize>()
                .ok()
                .is_none_or(|n| n.to_string() != *line)
                || crate::provider_api::date(date).is_err()
        })
    {
        return Err(Error::new("TABLE_DATE_CORRECTION"));
    }
    let mut applied = 0;
    let roles = [map.date, map.metric, map.value, map.unit];
    if roles.iter().any(|i| *i >= t.header.cells.len())
        || roles.iter().collect::<BTreeSet<_>>().len() != 4
    {
        return Err(Error::new("TABLE_ROLES"));
    }
    crate::time_profile::offset(&map.offset)?;
    let defs = crate::definitions()?;
    let mut rows = Vec::with_capacity(t.records.len());
    for record in &t.records {
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        let mut parse = || -> Result<ObservationData> {
            let raw = &record.cells;
            let value = &raw[map.value];
            let label = &raw[map.metric];
            let unit = &raw[map.unit];
            let (metric, unit, method) = crate::ocr_mapping::exam_field(label, unit)
                .ok_or(Error::new("TABLE_METRIC_UNIT"))?;
            let observed_date = match (day(&raw[map.date]), edits.get(&record.location.line_start))
            {
                (Some(date), None) => date,
                (None, Some(corrected)) => {
                    applied += 1;
                    corrected.clone()
                }
                (None, None) => return Err(Error::new("INVALID_DATE")),
                (Some(_), Some(_)) => return Err(Error::new("TABLE_DATE_CORRECTION")),
            };
            let time_key = crate::time_profile::key("DATE", "", &observed_date, &map.offset)?;
            let decimal = ptds_core::numeric::Decimal::parse(value)?;
            let row = ObservationData {
                metric_id: metric.into(),
                value_state: "EXACT".into(),
                value: value.clone(),
                canonical_value: Some(decimal.canonical()),
                unit: unit.into(),
                time_kind: "DATE".into(),
                observed_at: String::new(),
                observed_date,
                utc_offset: map.offset.clone(),
                time_key,
                nature: "SYNTHETIC".into(),
                trust_tier: "UNASSESSED".into(),
                trust_basis: String::new(),
                note: method.into(),
                location: Locator::CsvRecord {
                    span: record.location.clone(),
                },
                ordinal: record.location.ordinal.clone(),
                locator_id: String::new(),
            };
            row.validate(&defs)?;
            Ok(row)
        };
        rows.push(parse().map_err(|e| {
            e.located(
                record.location.byte_start.parse().unwrap_or(0),
                record.location.line_start.parse().unwrap_or(0),
            )
        })?);
    }
    if applied != edits.len() {
        return Err(Error::new("TABLE_DATE_CORRECTION"));
    }
    Ok(rows)
}
pub fn invalid_date_row(
    bytes: &[u8],
    map: &Mapping,
    line: usize,
    cancel: &dyn Fn() -> bool,
) -> Result<serde_json::Value> {
    let t = table(bytes, map.encoding, map.delimiter, cancel)?;
    let row = t
        .records
        .iter()
        .find(|r| r.location.line_start == line.to_string())
        .ok_or(Error::new("TABLE_DATE_CORRECTION"))?;
    Ok(
        serde_json::json!({"line":line,"reported":row.cells.get(map.date),"cells":row.cells,"headers":t.header.cells}),
    )
}

fn parsed(bytes: Vec<u8>, locations: Vec<Location>, rows: Vec<ObservationData>) -> Parsed {
    Parsed {
        content_sha256: canonical::sha256(&bytes),
        source_kind: "CSV".into(),
        bom: bytes.starts_with(b"\xef\xbb\xbf"),
        bytes,
        locations,
        rows,
    }
}
pub fn parse(bytes: Vec<u8>, map: &Mapping, cancel: &dyn Fn() -> bool) -> Result<Parsed> {
    let t = table(&bytes, map.encoding, map.delimiter, cancel)?;
    let rows = project(&t, map, &DateEdits::new(), cancel)?;
    Ok(parsed(bytes, t.locations, rows))
}
pub fn candidate(
    bytes: Vec<u8>,
    map: &Mapping,
    cancel: &dyn Fn() -> bool,
) -> Result<crate::ingest::Candidate> {
    corrected_candidate(bytes, map, &DateEdits::new(), cancel)
}
pub fn corrected_candidate(
    bytes: Vec<u8>,
    map: &Mapping,
    edits: &DateEdits,
    cancel: &dyn Fn() -> bool,
) -> Result<crate::ingest::Candidate> {
    let table = table(&bytes, map.encoding, map.delimiter, cancel)?;
    let rows = project(&table, map, edits, cancel)?;
    let template_key = signature(&table, map.encoding, map.delimiter, map.unit)?;
    let mut c = parsed(bytes, table.locations, rows).into_candidate();
    let dictionary = crate::definitions::DefinitionSet::admitted()?
        .digest()
        .to_owned();
    let convert = |loc: &Locator| match loc {
        Locator::CsvRecord { span } => Locator::MappedCsvRecord {
            span: span.clone(),
            mapping: map.clone(),
            dictionary: dictionary.clone(),
            reviewed_date: edits.get(&span.line_start).cloned(),
            template_key: if span.kind == "DATA" && span.ordinal == "1" {
                template_key.clone()
            } else {
                None
            },
        },
        _ => unreachable!(),
    };
    for row in &mut c.base_rows {
        row.location = convert(&row.location)
    }
    c.rows.clone_from(&c.base_rows);
    c.locations = c.locations.iter().map(convert).collect();
    Ok(c)
}
// Structural matches include column order and all explicitly seen units in the chosen column.
fn signature(
    t: &Table,
    encoding: Encoding,
    delimiter: char,
    column: usize,
) -> Result<Option<String>> {
    if t.header.cells.iter().any(|h| h.trim().is_empty())
        || t.header.cells.iter().collect::<BTreeSet<_>>().len() != t.header.cells.len()
    {
        return Ok(None);
    }
    let units: BTreeSet<_> = t.records.iter().map(|r| r.cells[column].as_str()).collect();
    if units.is_empty() || units.iter().any(|u| !matches!(*u, "cm" | "ms")) {
        return Ok(None);
    }
    canonical::digest(
        "input/1",
        &serde_json::json!([
            "table-template/1",
            crate::definitions::DefinitionSet::admitted()?.digest(),
            encoding,
            delimiter,
            t.header.cells,
            column.to_string(),
            units
        ]),
    )
    .map(Some)
}
pub fn options(bytes: &[u8], cancel: &dyn Fn() -> bool) -> Result<serde_json::Value> {
    let mut options = Vec::new();
    for encoding in [Encoding::Utf8, Encoding::Gb18030] {
        for delimiter in [',', '\t'] {
            if cancel() {
                return Err(Error::new("CANCELLED"));
            }
            let Ok(t) = table(bytes, encoding, delimiter, cancel) else {
                continue;
            };
            let keys = (0..t.header.cells.len())
                .map(|c| signature(&t, encoding, delimiter, c))
                .collect::<Result<Vec<_>>>()?;
            options.push(serde_json::json!({"encoding":encoding,"delimiter":delimiter,"headers":t.header.cells,"sample":t.records[0].cells,"keys":keys}));
        }
    }
    if options.is_empty() {
        return Err(Error::new("TABLE_NO_LAYOUT"));
    }
    Ok(serde_json::json!({"options":options,"digest":canonical::sha256(bytes)}))
}
