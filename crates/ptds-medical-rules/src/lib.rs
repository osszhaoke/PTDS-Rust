//! Deterministic selection and evaluation of the frozen synthetic rule pack.
use ptds_medical_contract::{ClinicalValue, Error, Operator, Rational, Result, TypedValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const PACK: &str = include_str!("../resources/sjia-rulepack-0.1.json");
pub const UNITS: &str =
    include_str!("../../ptds-medical-normalization/resources/restricted-units-v1.json");
pub const PACK_ID: &str = "sjia-mas/0.1";
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DailySelection {
    Candidate01,
    Current,
}
impl DailySelection {
    pub fn id(self) -> &'static str {
        match self {
            Self::Candidate01 => "P0-DAILY-SELECTION/1",
            Self::Current => "P0-DAILY-SELECTION/2",
        }
    }
}
pub fn resources(normalization: &str) -> Value {
    resources_for(normalization, DailySelection::Current)
}
pub fn resources_for(normalization: &str, selection: DailySelection) -> Value {
    json!({"pack":PACK_ID,"pack_sha256":ptds_medical_contract::sha256(PACK.as_bytes()),"raw_pack":PACK,
        "units_sha256":ptds_medical_contract::sha256(UNITS.as_bytes()),"normalization":normalization,
        "selection":selection.id(),"expert_review":"PENDING"})
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Fact {
    pub id: String,
    pub revision: String,
    pub confirmation: String,
    pub original: Option<String>,
    pub transcription: Option<String>,
    pub key: String,
    pub typed: TypedValue,
    pub unit: Option<String>,
    pub time: Option<String>,
    pub precision: String,
    pub timezone: String,
    pub active: bool,
}
#[derive(Clone)]
struct Selected<'a> {
    value: Option<&'a ClinicalValue>,
    unit: Option<&'a str>,
    used: Vec<&'a Fact>,
    reason: &'static str,
}
fn err() -> Error {
    Error::new("RULE_RESOURCE_INVALID")
}
fn precision() -> Error {
    Error::new("RULE_PRECISION_LIMIT")
}
fn decimal(s: &str) -> Result<Rational> {
    let negative = s.starts_with('-');
    let raw = s.strip_prefix('-').unwrap_or(s);
    let (whole, frac) = raw.split_once('.').unwrap_or((raw, ""));
    if whole.is_empty()
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|x| x.is_ascii_digit())
    {
        return Err(err());
    }
    let n = format!("{whole}{frac}")
        .parse::<i128>()
        .map_err(|_| precision())?;
    let d = 10i128
        .checked_pow(frac.len() as u32)
        .ok_or_else(precision)?;
    Rational::reduced(if negative { -n } else { n }, d)
}
fn multiply(a: &Rational, b: &Rational) -> Result<Rational> {
    let (a, c) = a.components()?;
    let (b, d) = b.components()?;
    let (a, d) = Rational::reduced(a, d)?.components()?;
    let (b, c) = Rational::reduced(b, c)?.components()?;
    Rational::reduced(
        a.checked_mul(b).ok_or_else(precision)?,
        c.checked_mul(d).ok_or_else(precision)?,
    )
}
fn add(a: &Rational, b: &Rational) -> Result<Rational> {
    let (a, c) = a.components()?;
    let (b, d) = b.components()?;
    let (left, right) = Rational::reduced(c, d)?.components()?;
    let n = a
        .checked_mul(right)
        .and_then(|x| x.checked_add(b.checked_mul(left)?))
        .ok_or_else(precision)?;
    Rational::reduced(n, c.checked_mul(right).ok_or_else(precision)?)
}
fn cmp(a: &Rational, b: &Rational) -> Result<std::cmp::Ordering> {
    let (a, c) = a.components()?;
    let (b, d) = b.components()?;
    let (c, d) = Rational::reduced(c, d)?.components()?;
    Ok(a.checked_mul(d)
        .ok_or_else(precision)?
        .cmp(&b.checked_mul(c).ok_or_else(precision)?))
}
fn select<'a>(id: &str, items: Vec<&'a Fact>, selection: DailySelection) -> Result<Selected<'a>> {
    let chosen = |used: Vec<&'a Fact>, reason| Selected {
        value: used.first().map(|r| &r.typed.value),
        unit: used.first().and_then(|r| r.unit.as_deref()),
        used,
        reason,
    };
    let absent = |reason| Selected {
        value: None,
        unit: None,
        used: vec![],
        reason,
    };
    if items.is_empty() {
        return Ok(absent("NO_INPUT"));
    }
    if !items[0].typed.metric_id.is_numeric() {
        for state in [Some(true), Some(false), None] {
            let used = items
                .iter()
                .copied()
                .filter(|r| matches!(r.typed.value,ClinicalValue::Flag{state:s,..} if s==state))
                .collect::<Vec<_>>();
            if !used.is_empty() {
                return Ok(chosen(
                    used,
                    if state.is_some() {
                        "ANY_TRUE"
                    } else {
                        "REPORTED_UNKNOWN"
                    },
                ));
            }
        }
    }
    let mut values: Vec<_> = items
        .iter()
        .copied()
        .filter(|r| !matches!(r.typed.value, ClinicalValue::Missing { .. }))
        .collect();
    if values.is_empty() {
        return Ok(chosen(items, "REPORTED_MISSING"));
    }
    if values.len() == 1 {
        return Ok(chosen(values, "SINGLE"));
    }
    if id == "TEMP" {
        let mut best = vec![];
        let mut top: Option<&Rational> = None;
        for r in values {
            let ClinicalValue::Exact { amount } = &r.typed.value else {
                return Ok(absent("BOUNDED_MAX_CONFLICT"));
            };
            match top.map(|prior| cmp(amount, prior)).transpose()? {
                None | Some(std::cmp::Ordering::Greater) => {
                    best.clear();
                    best.push(r);
                    top = Some(amount);
                }
                Some(std::cmp::Ordering::Equal) => best.push(r),
                _ => {}
            }
        }
        return Ok(chosen(best, "MAX"));
    }
    if values
        .iter()
        .any(|r| !matches!(r.precision.as_str(), "MINUTE" | "SECOND"))
    {
        return Ok(absent("TIME_NOT_COMPARABLE"));
    }
    // Project-owned source times use a fixed local timezone. A minute denotes an interval.
    let minute = |r: &Fact| {
        r.time
            .as_deref()
            .unwrap_or("")
            .replace('T', " ")
            .chars()
            .take(16)
            .collect::<String>()
    };
    values.sort_by_key(|r| minute(r));
    let last = minute(values.last().unwrap());
    values.retain(|r| minute(r) == last);
    if values.len() > 1 {
        if values.iter().any(|r| r.precision == "MINUTE") {
            return Ok(absent("LATEST_TIE"));
        }
        // The day, local timezone and minute already match. Compare only seconds.
        // Historical backups reproduce candidate one's original selection before being recalculated.
        let key = |r: &'a Fact| {
            let t = r.time.as_deref()?;
            match selection {
                DailySelection::Candidate01 => Some(t),
                DailySelection::Current => t.get(17..19).filter(|s| s.bytes().all(|b| b.is_ascii_digit()) && *s <= "59"),
            }
        };
        if values.iter().any(|r| key(r).is_none()) {
            return Ok(absent("TIME_NOT_COMPARABLE"));
        }
        let max = values.iter().filter_map(|r| key(r)).max();
        values.retain(|r| key(r) == max);
    }
    Ok(if values.len() == 1 {
        chosen(values, "LATEST")
    } else {
        absent("LATEST_TIE")
    })
}
fn unit_threshold(units: &Value, id: &str, from: &str, n: &str, to: &str) -> Result<Rational> {
    let row = units["rules"]
        .as_array()
        .ok_or_else(err)?
        .iter()
        .find(|r| {
            r["metrics"]
                .as_array()
                .is_some_and(|v| v.iter().any(|m| m == id))
                && r["aliases"]
                    .as_array()
                    .is_some_and(|v| v.iter().any(|u| u == from))
                && r["canonical"] == to
        })
        .ok_or_else(err)?;
    let ratio = |key: &str| -> Result<Rational> {
        let a = &row[key];
        Rational::reduced(
            a[0].as_str().and_then(|x| x.parse().ok()).ok_or_else(err)?,
            a[1].as_str().and_then(|x| x.parse().ok()).ok_or_else(err)?,
        )
    };
    add(
        &multiply(&decimal(n)?, &ratio("factor")?)?,
        &ratio("offset")?,
    )
}
fn compare(value: &ClinicalValue, op: &str, t: &Rational) -> Result<Option<bool>> {
    use std::cmp::Ordering::*;
    let (a, bound) = match value {
        ClinicalValue::Exact { amount } => (amount, None),
        ClinicalValue::Bound { operator, amount } => (amount, Some(*operator)),
        _ => return Ok(None),
    };
    let order = cmp(a, t)?;
    let truth = |o| match op {
        "<" => o == Less,
        "<=" => o != Greater,
        ">" => o == Greater,
        ">=" => o != Less,
        _ => false,
    };
    if !matches!(op, "<" | "<=" | ">" | ">=") {
        return Err(err());
    }
    let possibilities = match bound {
        None => vec![order],
        Some(Operator::Lt | Operator::Le) => {
            let mut p = vec![Less];
            if order == Greater {
                p.extend([Equal, Greater]);
            } else if order == Equal && bound == Some(Operator::Le) {
                p.push(Equal);
            }
            p
        }
        Some(Operator::Gt | Operator::Ge) => {
            let mut p = vec![Greater];
            if order == Less {
                p.extend([Equal, Less]);
            } else if order == Equal && bound == Some(Operator::Ge) {
                p.push(Equal);
            }
            p
        }
    };
    let first = truth(possibilities[0]);
    Ok(possibilities
        .into_iter()
        .all(|x| truth(x) == first)
        .then_some(first))
}
fn quorum(items: &[Option<bool>], k: usize) -> Option<bool> {
    let yes = items.iter().filter(|x| **x == Some(true)).count();
    let unknown = items.iter().filter(|x| x.is_none()).count();
    if yes >= k {
        Some(true)
    } else if yes + unknown < k {
        Some(false)
    } else {
        None
    }
}
struct Evaluator<'a> {
    selected: BTreeMap<String, Selected<'a>>,
    units: Value,
}
impl Evaluator<'_> {
    fn term(&self, node: &Value, trace: &mut Vec<Value>) -> Result<Option<bool>> {
        if let Some(children) = node["any"].as_array() {
            return Ok(quorum(&self.group(children, trace)?, 1));
        }
        if let Some(children) = node["items"].as_array() {
            return Ok(quorum(
                &self.group(children, trace)?,
                node["k_of"].as_u64().ok_or_else(err)? as usize,
            ));
        }
        let id = node["flag"]
            .as_str()
            .or(node["code"].as_str())
            .ok_or_else(err)?;
        let selected = self.selected.get(id);
        let result = match selected.and_then(|s| s.value) {
            Some(ClinicalValue::Flag { state, .. }) => *state,
            Some(v) if node["code"].is_string() => {
                let threshold = unit_threshold(
                    &self.units,
                    id,
                    node["unit"].as_str().ok_or_else(err)?,
                    node["value"].as_str().ok_or_else(err)?,
                    selected.and_then(|s| s.unit).ok_or_else(err)?,
                )?;
                compare(v, node["op"].as_str().ok_or_else(err)?, &threshold)?
            }
            _ => None,
        };
        trace.push(json!({"criterion":node,"metric":id,"outcome":result}));
        Ok(result)
    }
    fn group(&self, nodes: &[Value], trace: &mut Vec<Value>) -> Result<Vec<Option<bool>>> {
        nodes.iter().map(|n| self.term(n, trace)).collect()
    }
}
pub fn evaluate(facts: &[Fact], day: &str, zone: &str) -> Result<Value> {
    replay(facts, day, zone, DailySelection::Current)
}
pub fn replay(facts: &[Fact], day: &str, zone: &str, selection: DailySelection) -> Result<Value> {
    let pack: Value = serde_json::from_str(PACK).map_err(|_| err())?;
    let mut by_metric: BTreeMap<String, Vec<&Fact>> = BTreeMap::new();
    let mut seen = BTreeMap::new();
    let mut exclusions = BTreeMap::new();
    for f in facts {
        f.typed.validate()?;
        if let Some(prior) = seen.insert((&f.id, &f.revision), f) {
            if prior == f {
                continue;
            }
            return Err(Error::new("CONFLICTING_OBSERVATION_REVISION"));
        }
        let why = if !f.active {
            Some("EVIDENCE_SUPERSEDED")
        } else if f.time.is_none() {
            Some("CLINICAL_DAY_UNKNOWN")
        } else if f.timezone != zone {
            Some("TIMEZONE_NOT_COMPARABLE")
        } else if f.time.as_deref().and_then(|v| v.get(..10)) != Some(day) {
            Some("OTHER_CLINICAL_DAY")
        } else {
            None
        };
        if let Some(r) = why {
            exclusions.insert((&f.id, &f.revision), r);
            continue;
        }
        let id = serde_json::to_value(f.typed.metric_id)
            .map_err(|_| err())?
            .as_str()
            .ok_or_else(err)?
            .to_owned();
        by_metric.entry(id).or_default().push(f);
    }
    let selected = by_metric
        .into_iter()
        .map(|(id, group)| Ok((id.clone(), select(&id, group, selection)?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let e = Evaluator {
        selected,
        units: serde_json::from_str(UNITS).map_err(|_| err())?,
    };
    let mut results = serde_json::Map::new();
    for (id, rule) in pack["rules"].as_object().ok_or_else(err)? {
        let mut trace = Vec::new();
        let mut score = None;
        let gates = e.group(
            rule["gate"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default(),
            &mut trace,
        )?;
        let gate = quorum(&gates, gates.len());
        let outcome = match rule["kind"].as_str() {
            Some("GATED_REQUIRED_K_OF_N") => {
                let required = e.group(rule["required"].as_array().ok_or_else(err)?, &mut trace)?;
                let additional =
                    e.group(rule["additional"].as_array().ok_or_else(err)?, &mut trace)?;
                quorum(
                    &[
                        quorum(&required, required.len()),
                        quorum(
                            &additional,
                            rule["additional_min"].as_u64().ok_or_else(err)? as usize,
                        ),
                    ],
                    2,
                )
            }
            Some("K_OF_N") => quorum(
                &e.group(rule["criteria"].as_array().ok_or_else(err)?, &mut trace)?,
                rule["min_met"].as_u64().ok_or_else(err)? as usize,
            ),
            Some("LINEAR_SCORE") => {
                let mut total = Some(decimal("0")?);
                for term in rule["terms"].as_array().ok_or_else(err)? {
                    let metric = term["flag"]
                        .as_str()
                        .or(term["code"].as_str())
                        .ok_or_else(err)?;
                    let sel = e.selected.get(metric);
                    let x = match sel.and_then(|s| s.value) {
                        Some(ClinicalValue::Exact { amount })
                            if sel.and_then(|s| s.unit) == term["unit"].as_str() =>
                        {
                            Some(amount.clone())
                        }
                        Some(ClinicalValue::Flag { state: Some(v), .. }) => {
                            Some(decimal(if *v { "1" } else { "0" })?)
                        }
                        _ => None,
                    };
                    let coef = decimal(term["coef"].as_str().ok_or_else(err)?)?;
                    let term_value = x.map(|v| multiply(&v, &coef)).transpose()?;
                    trace.push(
                        json!({"metric":metric,"coefficient":term["coef"],"term":term_value}),
                    );
                    total = total
                        .zip(term_value)
                        .map(|(a, b)| add(&a, &b))
                        .transpose()?;
                }
                if gate == Some(true) {
                    score = total;
                }
                score
                    .as_ref()
                    .map(|a| {
                        compare(
                            &ClinicalValue::Exact { amount: a.clone() },
                            ">=",
                            &decimal(rule["cutoff"]["value"].as_str().ok_or_else(err)?)?,
                        )
                    })
                    .transpose()?
                    .flatten()
            }
            _ => return Err(err()),
        };
        let status = match (gate, outcome) {
            (Some(false), _) => "NOT_APPLICABLE",
            (None, _) | (_, None) => "INDETERMINATE",
            (_, Some(true)) => "MET",
            (_, Some(false)) => "NOT_MET",
        };
        let mut evidence = Vec::new();
        for t in &trace {
            let metric = t["metric"].as_str().ok_or_else(err)?;
            if evidence.iter().any(|v: &Value| v["metric"] == metric) {
                continue;
            }
            let picked = e.selected.get(metric);
            let refs=picked.into_iter().flat_map(|s|s.used.iter()).map(|r|json!({"observation":r.id,"revision":r.revision,
                "original":r.original,"transcription":r.transcription,"confirmation":r.confirmation,"key":r.key})).collect::<Vec<_>>();
            evidence.push(
                json!({"metric":metric,"reason":picked.map_or("NO_INPUT",|s|s.reason),"refs":refs}),
            );
        }
        results.insert(id.clone(),json!({"status":status,"expert_review":rule["expert_review"],"source":rule["source"],"gate":gate,"trace":trace,"score":score,"evidence":evidence}));
    }
    let mut input_refs = Vec::new();
    for ((id, rev), fact) in seen {
        let metric = fact.typed.metric_id;
        let name = serde_json::to_value(metric).map_err(|_| err())?;
        let selected = e.selected.get(name.as_str().ok_or_else(err)?);
        let used =
            selected.is_some_and(|s| s.used.iter().any(|r| &r.id == id && &r.revision == rev));
        let reason = exclusions
            .get(&(id, rev))
            .copied()
            .or_else(|| selected.map(|s| s.reason))
            .unwrap_or("NO_INPUT");
        input_refs.push(json!({"id":id,"revision":rev,"disposition":if used{"USED"}else{"EXCLUDED"},"reason":reason}));
    }
    Ok(
        json!({"schema":"P0-RUN/1","clinical_day":day,"timezone":zone,"rulepack":PACK_ID,"results":results,"inputs":input_refs}),
    )
}
