use ptds_medical_contract::{Error, Metric, ResourceSet, Result, sha256};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::LazyLock;

const CATALOG: &str = include_str!("../resources/synthetic-catalog-v1.json");
const UNITS: &str = include_str!("../resources/restricted-units-v2.json");
const BASIS: &str = include_str!("../resources/resource-basis-v1.json");
const TERMINOLOGY: &str = include_str!("../resources/p0-terminology-r03.json");

#[derive(Deserialize)]
pub(crate) struct Item {
    pub metric: Metric,
    pub local_code: String,
    pub names: Vec<String>,
    pub specimens: Vec<String>,
    pub methods: Vec<String>,
    pub property: String,
    pub loinc: String,
}
#[derive(Deserialize)]
pub(crate) struct Named {
    pub id: String,
    pub names: Vec<String>,
}

#[derive(Deserialize)]
pub(crate) struct Catalog {
    pub version: String,
    pub dictionary: String,
    pub numeric: Vec<Item>,
    pub manual: Vec<Named>,
    pub excluded: Vec<Named>,
}
#[derive(Deserialize)]
pub(crate) struct Unit {
    pub id: String,
    pub metrics: Vec<Metric>,
    pub aliases: Vec<String>,
    pub canonical: String,
    pub factor: [String; 2],
    pub offset: [String; 2],
    pub places: u32,
    pub basis: Option<String>,
    pub property: Option<String>,
    pub loinc: Option<String>,
}
#[derive(Deserialize)]
pub(crate) struct Units {
    pub version: String,
    pub rules: Vec<Unit>,
}
#[derive(Deserialize)]
pub(crate) struct Basis {
    pub version: String,
    pub term_version: String,
    pub calibration: String,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum Disposition {
    CandidateOnly,
    HoldOfficialStatus,
    HoldAxisMismatch,
    HoldMissingTerm,
}

impl Disposition {
    pub fn review_reason(&self) -> Option<&'static str> {
        match self {
            Self::CandidateOnly => None,
            Self::HoldOfficialStatus => Some("LOINC_OFFICIAL_STATUS_REQUIRES_REVIEW"),
            Self::HoldAxisMismatch => Some("LOINC_AXIS_MISMATCH"),
            Self::HoldMissingTerm => Some("LOINC_TERM_MISSING"),
        }
    }
}

#[derive(Deserialize)]
struct Pin {
    sha256: String,
}

#[derive(Deserialize)]
struct LocalMapping {
    local_code: String,
    metric: Metric,
}

#[derive(Deserialize)]
struct OfficialFields {
    #[serde(rename = "LOINC_NUM")]
    code: String,
    #[serde(rename = "STATUS")]
    status: String,
}

#[derive(Deserialize)]
struct OfficialRecord {
    fields: OfficialFields,
}

#[derive(Deserialize)]
pub(crate) struct Term {
    pub code: String,
    pub disposition: Disposition,
    mapping: LocalMapping,
    official: Option<OfficialRecord>,
}

#[derive(Deserialize)]
pub(crate) struct Terminology {
    pub version: String,
    pub loinc_version: String,
    terms: BTreeMap<String, Term>,
    sources: BTreeMap<String, Pin>,
}

impl Terminology {
    pub fn lookup(&self, code: &str, item: &Item) -> Result<&Term> {
        let invalid = || Error::new("BUNDLED_RESOURCE_INVALID");
        let term = self.terms.get(code).ok_or_else(invalid)?;
        if term.code != code
            || term.mapping.metric != item.metric
            || term.mapping.local_code != item.local_code
        {
            return Err(invalid());
        }
        if term.disposition == Disposition::CandidateOnly
            && !term
                .official
                .as_ref()
                .is_some_and(|r| r.fields.code == code && r.fields.status == "ACTIVE")
        {
            return Err(invalid());
        }
        Ok(term)
    }
}

pub(crate) struct Tables {
    pub catalog: Catalog,
    pub units: Units,
    pub basis: Basis,
    pub terminology: Terminology,
    pub identity: ResourceSet,
}
static TABLES: LazyLock<Result<Tables>> = LazyLock::new(|| {
    fn read<T: serde::de::DeserializeOwned>(s: &str) -> Result<T> {
        serde_json::from_str(s).map_err(|_| Error::new("BUNDLED_RESOURCE_INVALID"))
    }
    let catalog: Catalog = read(CATALOG)?;
    let units: Units = read(UNITS)?;
    let basis: Basis = read(BASIS)?;
    let terminology: Terminology = read(TERMINOLOGY)?;
    if terminology.loinc_version != basis.term_version {
        return Err(Error::new("BUNDLED_RESOURCE_INVALID"));
    }
    for (source, bytes) in [
        ("local_catalog", CATALOG),
        ("unit_rules", UNITS),
        ("local_basis", BASIS),
    ] {
        if !terminology
            .sources
            .get(source)
            .is_some_and(|pin| pin.sha256 == sha256(bytes.as_bytes()))
        {
            return Err(Error::new("BUNDLED_RESOURCE_INVALID"));
        }
    }
    let mut versions = BTreeMap::new();
    let mut hashes = BTreeMap::new();
    for (key, version, bytes) in [
        ("catalog", &catalog.version, CATALOG),
        ("units", &units.version, UNITS),
        ("basis", &basis.version, BASIS),
        ("terminology", &terminology.version, TERMINOLOGY),
    ] {
        versions.insert(key.into(), version.clone());
        hashes.insert(key.into(), sha256(bytes.as_bytes()));
    }
    Ok(Tables {
        catalog,
        units,
        basis,
        terminology,
        identity: ResourceSet {
            versions,
            sha256: hashes,
        },
    })
});
pub(crate) fn tables() -> Result<&'static Tables> {
    TABLES.as_ref().map_err(|e| *e)
}

pub(crate) fn name_is(name: &str, choices: &[String]) -> bool {
    choices
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(name.trim()))
}
