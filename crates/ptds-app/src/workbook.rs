//! Engineering workbook adapter. Preserve the exact chosen file, sheet and A1 addresses.
mod package;
mod xml;
use crate::{
    Error, Result, canonical,
    ingest::{Candidate, ObservationData},
    source::{Locator, Original, SourceKind, WorkbookLocation},
};
use package::Package;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use xml::{MAIN, Node, PKG, REL};

fn bad() -> Error {
    Error::new("WORKBOOK_STRUCTURE")
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub sheet: String,
    pub header_row: u32,
    pub date: usize,
    pub metric: usize,
    pub value: usize,
    pub unit: usize,
    pub offset: String,
}
#[derive(Clone)]
struct Sheet {
    name: String,
    rid: String,
    path: String,
}
struct Book<'a> {
    package: Package<'a>,
    sheets: Vec<Sheet>,
    shared: Vec<String>,
    calendar: bool,
}
#[derive(Default)]
struct Cell {
    value: String,
    kind: String,
    formula: bool,
}
type Rows = BTreeMap<u32, BTreeMap<usize, Cell>>;
fn relationships(p: &Package, key: &str, base: &str) -> Result<BTreeMap<String, (String, String)>> {
    let xml = xml::parse(&p.read(key)?)?;
    if xml.ns != PKG || xml.name != "Relationships" {
        return Err(bad());
    }
    let mut rows = BTreeMap::new();
    for n in xml.named(PKG, "Relationship") {
        if n.attr("TargetMode") == "External" {
            continue;
        }
        let raw = n.attr("Target");
        if raw.is_empty() || raw.contains(['%', '\\', ':', '#', '?']) {
            return Err(bad());
        }
        let mut parts = if raw.starts_with('/') || base.is_empty() {
            vec![]
        } else {
            base.split('/').collect()
        };
        for s in raw.trim_start_matches('/').split('/') {
            match s {
                "." => {}
                ".." => {
                    parts.pop().ok_or_else(bad)?;
                }
                "" => return Err(bad()),
                s => parts.push(s),
            }
        }
        if n.attr("Id").is_empty()
            || rows
                .insert(
                    n.attr("Id").into(),
                    (n.attr("Type").into(), parts.join("/")),
                )
                .is_some()
        {
            return Err(bad());
        }
    }
    Ok(rows)
}
fn address(s: &str) -> Result<(usize, u32)> {
    let i = s.bytes().take_while(u8::is_ascii_uppercase).count();
    if !(1..=3).contains(&i) || !s.is_ascii() {
        return Err(bad());
    }
    let col = s.as_bytes()[..i]
        .iter()
        .fold(0usize, |n, b| n * 26 + usize::from(*b - b'A' + 1));
    let r = &s[i..];
    let row = r.parse::<u32>().map_err(|_| bad())?;
    if col > 16384 || !(1..=1048576).contains(&row) || r != row.to_string() {
        return Err(bad());
    }
    Ok((col - 1, row))
}
fn colname(mut col: usize) -> String {
    let mut c = Vec::new();
    col += 1;
    while col > 0 {
        col -= 1;
        c.push((b'A' + (col % 26) as u8) as char);
        col /= 26
    }
    c.into_iter().rev().collect()
}
fn date(c: &Cell, system1904: bool) -> Result<String> {
    if c.kind != "n" {
        return crate::mapped_table::day(&c.value).ok_or(Error::new("INVALID_DATE"));
    }
    let n = c
        .value
        .parse::<u32>()
        .map_err(|_| Error::new("INVALID_DATE"))?;
    if n > 2958465 || (!system1904 && matches!(n, 0 | 60)) {
        return Err(Error::new("INVALID_EXCEL_DATE"));
    }
    let epoch = if system1904 {
        time::Date::from_calendar_date(1904, time::Month::January, 1)
    } else {
        time::Date::from_calendar_date(1899, time::Month::December, 31)
    }
    .map_err(|_| bad())?;
    let date = epoch
        .checked_add(time::Duration::days(
            i64::from(n) - i64::from(!system1904 && n > 60),
        ))
        .ok_or(Error::new("INVALID_DATE"))?
        .to_string();
    crate::provider_api::date(&date)?;
    Ok(date)
}
impl<'a> Book<'a> {
    fn open(raw: &'a [u8]) -> Result<Self> {
        let p = Package::new(raw)?;
        let rel = relationships(&p, "_rels/.rels", "")?;
        let office: Vec<_> = rel
            .values()
            .filter(|(k, _)| k == &format!("{REL}/officeDocument"))
            .collect();
        let [(_, path)] = office.as_slice() else {
            return Err(bad());
        };
        let wb = xml::parse(&p.read(path)?)?;
        if wb.ns != MAIN || wb.name != "workbook" {
            return Err(bad());
        }
        let (base, file) = path.rsplit_once('/').unwrap_or(("", path));
        let relfile = if base.is_empty() {
            format!("_rels/{file}.rels")
        } else {
            format!("{base}/_rels/{file}.rels")
        };
        let rel = relationships(&p, &relfile, base)?;
        let calendar = match wb
            .child("workbookPr")
            .map(|n| n.attr("date1904"))
            .unwrap_or("")
        {
            "" | "0" | "false" => false,
            "1" | "true" => true,
            _ => return Err(bad()),
        };
        let mut sheets = Vec::new();
        let mut seen = BTreeSet::new();
        for s in wb.child("sheets").ok_or_else(bad)?.named(MAIN, "sheet") {
            if !matches!(s.attr("state"), "" | "visible") {
                continue;
            }
            let (ty, path) = rel.get(s.attr("r:id")).ok_or_else(bad)?;
            if ty != &format!("{REL}/worksheet")
                || s.attr("name").is_empty()
                || !seen.insert(s.attr("name"))
            {
                return Err(bad());
            }
            sheets.push(Sheet {
                name: s.attr("name").into(),
                rid: s.attr("r:id").into(),
                path: path.clone(),
            });
        }
        if sheets.is_empty() || sheets.len() > 32 {
            return Err(bad());
        }
        let mut shared = Vec::new();
        for (ty, path) in rel.values() {
            if ty == &format!("{REL}/sharedStrings") {
                let s = xml::parse(&p.read(path)?)?;
                if s.ns != MAIN || s.name != "sst" {
                    return Err(bad());
                }
                for item in s.named(MAIN, "si") {
                    let v = item.string();
                    if v.len() > 4096 || shared.len() >= 40000 {
                        return Err(bad());
                    }
                    shared.push(v)
                }
            }
        }
        Ok(Self {
            package: p,
            sheets,
            shared,
            calendar,
        })
    }
    fn rows(&self, sheet: &Sheet, cancel: &dyn Fn() -> bool) -> Result<Rows> {
        let doc = xml::parse(&self.package.read(&sheet.path)?)?;
        if doc.ns != MAIN || doc.name != "worksheet" {
            return Err(bad());
        }
        let data = doc.child("sheetData").ok_or_else(bad)?;
        let mut rows = Rows::new();
        let mut previous = 0;
        let mut count = 0;
        for r in data.named(MAIN, "row") {
            if cancel() {
                return Err(Error::new("CANCELLED"));
            }
            let n = r.attr("r").parse::<u32>().map_err(|_| bad())?;
            if n <= previous || n > 1048576 {
                return Err(bad());
            }
            previous = n;
            let mut row = BTreeMap::new();
            for c in r.named(MAIN, "c") {
                count += 1;
                if count > 40000 {
                    return Err(Error::new("WORKBOOK_CELL_LIMIT"));
                }
                let (col, r) = address(c.attr("r"))?;
                if r != n || col >= 64 {
                    return Err(Error::new("WORKBOOK_CELL_ADDRESS"));
                }
                let t = match c.attr("t") {
                    "" => "n",
                    s => s,
                };
                let v = c.child("v").map(|x| x.text.as_str()).unwrap_or("");
                let text = match t {
                    "s" => self
                        .shared
                        .get(v.parse::<usize>().map_err(|_| bad())?)
                        .ok_or_else(bad)?
                        .clone(),
                    "inlineStr" => c.child("is").map(Node::string).ok_or_else(bad)?,
                    _ => v.to_owned(),
                };
                if text.len() > 4096
                    || row
                        .insert(
                            col,
                            Cell {
                                value: text,
                                kind: t.into(),
                                formula: c.child("f").is_some(),
                            },
                        )
                        .is_some()
                {
                    return Err(bad());
                }
            }
            if row.values().any(|c| c.formula || !c.value.is_empty()) {
                rows.insert(n, row);
            }
            if rows.len() > 10001 {
                return Err(Error::new("WORKBOOK_CELL_LIMIT"));
            }
        }
        Ok(rows)
    }
}
pub fn sheet_names(raw: &[u8]) -> Result<Value> {
    let book = Book::open(raw)?;
    Ok(
        json!({"sheets":book.sheets.iter().map(|s|s.name.as_str()).collect::<Vec<_>>(),"digest":canonical::sha256(raw)}),
    )
}
/// Values are decoded from the selected immutable source, never from observations.
pub fn grid(raw: &[u8], sheet: &str, focus: &str) -> Result<Value> {
    let book = Book::open(raw)?;
    let selected = book
        .sheets
        .iter()
        .find(|s| s.name == sheet)
        .ok_or(Error::new("WORKBOOK_SHEET_REQUIRED"))?;
    let rows = book.rows(selected, &|| false)?;
    let (_, row) = address(focus)?;
    let originals=rows.range(row.saturating_sub(3)..=row.saturating_add(3)).map(|(n,cells)|
    json!({"row":n,"cells":cells.iter().map(|(i,c)|json!({"address":format!("{}{n}",colname(*i)),"value":c.value,"formula":c.formula})).collect::<Vec<_>>() })).collect::<Vec<_>>();
    if !rows
        .get(&row)
        .is_some_and(|r| address(focus).is_ok_and(|(col, _)| r.contains_key(&col)))
    {
        return Err(bad());
    }
    Ok(json!({"sheet":sheet,"focus":focus,"rows":originals}))
}
pub fn options(raw: &[u8], sheet: &str, cancel: &dyn Fn() -> bool) -> Result<Value> {
    let book = Book::open(raw)?;
    let mut sheets = Vec::new();
    for s in book.sheets.iter().filter(|s| s.name == sheet) {
        let rows = book.rows(s, cancel)?;
        let Some((&header, h)) = rows.first_key_value() else {
            continue;
        };
        let max = rows
            .values()
            .filter_map(|r| r.keys().next_back())
            .max()
            .copied()
            .unwrap_or(0);
        let head = (0..=max)
            .map(|c| {
                format!(
                    "{} · {}",
                    colname(c),
                    h.get(&c).map(|x| x.value.as_str()).unwrap_or("")
                )
            })
            .collect::<Vec<_>>();
        let example = rows.range((header + 1)..).next();
        let sample = (0..=max)
            .map(|c| {
                example
                    .and_then(|(_, r)| r.get(&c))
                    .map(|x| x.value.clone())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>();
        let example_cells=rows.iter().take(16).map(|(n,row)|json!({"row":n,"cells":row.iter().map(|(i,c)|json!({"address":format!("{}{n}",colname(*i)),"value":c.value,"formula":c.formula})).collect::<Vec<_>>()})).collect::<Vec<_>>();
        sheets.push(json!({"sheet":s.name,"header_row":header,"encoding":"Utf8","delimiter":",","headers":head,"sample":sample,"keys":[],"original":example_cells,"date_1904":book.calendar}))
    }
    if sheets.is_empty() {
        return Err(Error::new("EMPTY_INPUT"));
    }
    Ok(json!({"options":sheets,"digest":canonical::sha256(raw)}))
}
pub fn candidate(
    bytes: Vec<u8>,
    selection: &Selection,
    cancel: &dyn Fn() -> bool,
) -> Result<Candidate> {
    let book = Book::open(&bytes)?;
    let s = book
        .sheets
        .iter()
        .find(|s| s.name == selection.sheet)
        .ok_or(Error::new("WORKBOOK_SHEET_REQUIRED"))?;
    let rows = book.rows(s, cancel)?;
    if rows.first_key_value().map(|(n, _)| *n) != Some(selection.header_row) {
        return Err(Error::new("WORKBOOK_HEADER_CHANGED"));
    }
    let cols = [
        selection.date,
        selection.metric,
        selection.value,
        selection.unit,
    ];
    if cols.into_iter().collect::<BTreeSet<_>>().len() != 4 || cols.iter().any(|c| *c >= 64) {
        return Err(Error::new("TABLE_ROLES"));
    }
    let defs = crate::definitions()?;
    let dict = crate::definitions::DefinitionSet::admitted()?
        .digest()
        .to_owned();
    let mut output = Vec::new();
    let mut locations = Vec::new();
    for (&n, row) in rows.range((selection.header_row + 1)..) {
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        let get = |col: &usize| -> Result<&Cell> {
            let cell = row
                .get(col)
                .ok_or(Error::new("WORKBOOK_CELL_MISSING").at(n as usize))?;
            if cell.formula {
                return Err(Error::new("WORKBOOK_FORMULA_TARGET")
                    .at(n as usize)
                    .located(*col, n as usize));
            }
            if !matches!(cell.kind.as_str(), "n" | "inlineStr" | "str" | "s" | "d") {
                return Err(Error::new("WORKBOOK_CELL_TYPE").at(n as usize));
            }
            Ok(cell)
        };
        let dc = get(&cols[0])?;
        let label = &get(&cols[1])?.value;
        let raw = &get(&cols[2])?.value;
        let u = &get(&cols[3])?.value;
        let value = ptds_core::numeric::Decimal::parse(raw)?;
        let (metric, unit, method) = crate::ocr_mapping::exam_field(label, u)
            .ok_or(Error::new("TABLE_METRIC_UNIT").at(n as usize))?;
        let day =
            date(dc, book.calendar).map_err(|e| e.at(n as usize).located(cols[0], n as usize))?;
        let time_key = crate::time_profile::key("DATE", "", &day, &selection.offset)?;
        let [date, metric_cell, value_cell, unit_cell] = cols.map(|c| format!("{}{n}", colname(c)));
        let location = Locator::WorkbookCell {
            location: WorkbookLocation {
                relationship: s.rid.clone(),
                sheet: s.name.clone(),
                part: s.path.clone(),
                date_1904: book.calendar,
                header_row: selection.header_row,
                date,
                metric: metric_cell,
                value: value_cell,
                unit: unit_cell,
                offset: selection.offset.clone(),
                dictionary: dict.clone(),
            },
        };
        let record = ObservationData {
            metric_id: metric.into(),
            value_state: "EXACT".into(),
            value: raw.clone(),
            canonical_value: Some(value.canonical()),
            unit: unit.into(),
            time_kind: "DATE".into(),
            observed_at: String::new(),
            observed_date: day,
            utc_offset: selection.offset.clone(),
            time_key,
            nature: "SYNTHETIC".into(),
            trust_tier: "UNASSESSED".into(),
            trust_basis: String::new(),
            note: method.into(),
            location: location.clone(),
            ordinal: (output.len() + 1).to_string(),
            locator_id: String::new(),
        };
        record.validate(&defs)?;
        output.push(record);
        locations.push(location)
    }
    if output.is_empty() {
        return Err(Error::new("EMPTY_INPUT"));
    }
    Ok(Candidate {
        original: Original {
            original_id: String::new(),
            media_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".into(),
            byte_length: bytes.len().to_string(),
            sha256: canonical::sha256(&bytes),
            availability: "AVAILABLE".into(),
            dimensions: None,
        },
        bytes,
        source_kind: SourceKind::Xlsx,
        origin_kind: "GENERATED_WORKBOOK".into(),
        base_rows: output.clone(),
        rows: output,
        locations,
        locator_ids: Vec::new(),
        extraction: None,
        edits: Vec::new(),
        csv_bom: None,
    })
}
pub fn replay(bytes: Vec<u8>, loc: &WorkbookLocation) -> Result<Candidate> {
    let c = |s: &str| address(s).map(|(i, _)| i);
    candidate(
        bytes,
        &Selection {
            sheet: loc.sheet.clone(),
            header_row: loc.header_row,
            date: c(&loc.date)?,
            metric: c(&loc.metric)?,
            value: c(&loc.value)?,
            unit: c(&loc.unit)?,
            offset: loc.offset.clone(),
        },
        &|| false,
    )
}
