"""Derive the P0 candidate index from pinned distribution files. Run offline."""
import csv
import hashlib
import json
import os
import tempfile
import xml.etree.ElementTree as ET
from collections import defaultdict
from pathlib import Path

WORK = Path(__file__).resolve().parents[1]
ROOT = WORK.parent
CRATE = WORK / "crates/ptds-medical-normalization"
PINS = WORK / "fixtures/p0/source-lock-r03.json"
EDITION = "loinc-2.83-zhCN5-ucum-2.2-p0-r03"
VERSION = "PTDS-P0-TERMINOLOGY/3"
NAME = "p0-terminology-r03.json"
OUT = ROOT / "outputs" / EDITION
AXES = ("COMPONENT", "PROPERTY", "TIME_ASPCT", "SYSTEM", "SCALE_TYP", "METHOD_TYP")


def encoded(obj):
    return (json.dumps(obj, ensure_ascii=False, sort_keys=True, indent=2) + "\n").encode("utf-8")


def checksum(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def checked_inputs(lock):
    inputs = {}
    for name, ref in lock["files"].items():
        path = ROOT / ref["path"]
        if not path.is_file() or checksum(path) != ref["sha256"]:
            raise ValueError(f"source hash mismatch: {name}")
        inputs[name] = path
    return inputs


def csv_rows(path, required):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        reader = csv.DictReader(stream)
        fields = reader.fieldnames or []
        if len(set(fields)) != len(fields) or not set(required) <= set(fields):
            raise ValueError(f"incompatible columns: {path.name}")
        for record, row in enumerate(reader, 2):
            if None in row or None in row.values():
                raise ValueError(f"incomplete CSV record: {path.name}:{record}")
            yield {"record": record, "fields": row}


def select_rows(rows, codes):
    selected = {}
    for row in rows:
        code = row["fields"]["LOINC_NUM"]
        if code in codes:
            if code in selected:
                raise ValueError(f"duplicate LOINC_NUM: {code}")
            selected[code] = row
    return selected


def display_name(english, chinese):
    if chinese:
        for field in ("LONG_COMMON_NAME", "LinguisticVariantDisplayName"):
            value = chinese["fields"][field]
            if value.strip():
                return {"language": "zh-CN", "field": field, "text": value}
    if english and english["fields"]["LONG_COMMON_NAME"].strip():
        return {"language": "en", "field": "LONG_COMMON_NAME",
                "text": english["fields"]["LONG_COMMON_NAME"]}
    return None


def term_record(code, mapping, expected, english, chinese, replacements):
    differences = {}
    if english:
        for key, value in zip(AXES, expected, strict=True):
            actual = english["fields"][key]
            if actual != value:
                differences[key] = {"expected": value, "official": actual}
    if not english:
        decision = "HOLD_MISSING_TERM"
    elif english["fields"]["STATUS"] != "ACTIVE":
        decision = "HOLD_OFFICIAL_STATUS"
    elif differences:
        decision = "HOLD_AXIS_MISMATCH"
    else:
        decision = "CANDIDATE_ONLY"
    return {
        "code": code, "mapping": mapping, "official": english, "zh_CN_5": chinese,
        "source_refs": {
            "english": {"file": "loinc", "LOINC_NUM": code, "record": english["record"]} if english else None,
            "chinese": {"file": "zh", "LOINC_NUM": code, "record": chinese["record"]} if chinese else None,
            "local_mapping": {"file": "local_catalog", "local_code": mapping["local_code"]},
            "local_units": {"file": "unit_rules", "ids": [r["id"] for r in mapping["unit_rules"]]},
            "replacement_records": [{"file": "map_to", "record": r["record"]} for r in replacements],
        },
        "translation_row": "PRESENT" if chinese else "MISSING",
        "official_zh_long_name_present": bool(chinese and chinese["fields"]["LONG_COMMON_NAME"].strip()),
        "display": display_name(english, chinese), "axes_expected_by_local_candidate": dict(zip(AXES, expected, strict=True)),
        "axis_differences": differences, "official_map_to": replacements,
        "disposition": decision, "professional_status": "PENDING", "approved_coding": [],
    }


def build():
    lock = json.loads(PINS.read_bytes())
    paths = checked_inputs(lock)
    catalog = json.loads(paths["local_catalog"].read_bytes())
    units = json.loads(paths["unit_rules"].read_bytes())
    basis = json.loads(paths["local_basis"].read_bytes())
    axes = json.loads(paths["p0_axes"].read_bytes())
    codes = set(axes)
    mappings = {}
    for item in catalog["numeric"]:
        by_code = defaultdict(list)
        for rule in units["rules"]:
            if item["metric"] in rule["metrics"]:
                by_code[rule["loinc"] or item["loinc"]].append(rule)
        for code, rules in by_code.items():
            if code in mappings:
                raise ValueError(f"ambiguous local candidate: {code}")
            mappings[code] = {
                "metric": item["metric"], "local_code": item["local_code"], "local_item": item,
                "catalog": catalog["version"], "dictionary": catalog["dictionary"],
                "unit_rules": rules, "input_property": rules[0]["property"] or item["property"],
                "required_calibration": basis["calibration"] if item["metric"] == "SCD25" else None,
            }
    if set(mappings) != codes or len(catalog["numeric"]) != 10 or len(catalog["manual"]) != 9:
        raise ValueError("candidate inventory differs from the pinned P0 scope")
    if basis["approved_coding_count"] or set(basis["expert_review"].values()) != {"PENDING"}:
        raise ValueError("professional review differs from the received baseline")
    english = select_rows(csv_rows(paths["loinc"], ("LOINC_NUM", "STATUS", "LONG_COMMON_NAME", *AXES)), codes)
    chinese = select_rows(csv_rows(paths["zh"], ("LOINC_NUM", "LONG_COMMON_NAME", "LinguisticVariantDisplayName", *AXES)), codes)
    locale = [r for r in csv_rows(paths["locales"], ("ID", "ISO_LANGUAGE", "ISO_COUNTRY"))
              if r["fields"]["ID"] == "5"]
    if len(locale) != 1 or (locale[0]["fields"]["ISO_LANGUAGE"], locale[0]["fields"]["ISO_COUNTRY"]) != ("zh", "CN"):
        raise ValueError("Chinese linguistic variant 5 does not match the source index")
    alternatives = defaultdict(list)
    for row in csv_rows(paths["map_to"], ("LOINC", "MAP_TO")):
        if row["fields"]["LOINC"] in codes:
            alternatives[row["fields"]["LOINC"]].append(row)
    ucum = ET.parse(paths["ucum"]).getroot()
    if ucum.get("version") != units["ucum"] or checksum(paths["ucum"]) != basis["ucum"]["sha256"]:
        raise ValueError("UCUM edition differs from the restricted unit table")
    terms = {code: term_record(code, mappings[code], axes[code], english.get(code),
                               chinese.get(code), alternatives[code]) for code in sorted(codes)}
    return {
        "version": VERSION, "loinc_version": "2.83", "edition": EDITION,
        "sources": lock["files"], "source_tree_sha256": lock["expanded_tree_sha256"],
        "baseline_module_sha256": lock["baseline_module_sha256"],
        "locale": locale[0], "ucum": ucum.attrib, "local_catalog": catalog["version"],
        "terms": terms, "manual_only": catalog["manual"], "approved_coding_count": 0,
        "rule_expert_review": basis["expert_review"],
    }


def replace_bytes(path, data):
    if path.is_file() and path.read_bytes() == data:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as stream:
        stage = Path(stream.name)
        try:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        except BaseException:
            stage.unlink(missing_ok=True)
            raise
    try:
        stage.chmod(0o644)
        os.replace(stage, path)
    finally:
        stage.unlink(missing_ok=True)


def predecessor():
    ref = json.loads(PINS.read_bytes())["predecessor_terminology"]
    data = (ROOT / ref["path"]).read_bytes()
    if hashlib.sha256(data).hexdigest() != ref["sha256"]:
        raise ValueError("r02 terminology digest differs from the input lock")
    return json.loads(data), ref["sha256"]


def difference(resource):
    old, old_sha = predecessor()
    if old["terms"].keys() != resource["terms"].keys():
        raise ValueError("r03 changed the P0 candidate inventory")
    changes = []
    for code, term in resource["terms"].items():
        prior = old["terms"][code]
        if prior != term:
            changes.append({
                "metric": term["mapping"]["metric"], "code": code,
                "before_rule_ids": prior["source_refs"]["local_units"]["ids"],
                "after_rule_ids": term["source_refs"]["local_units"]["ids"],
                "before_disposition": prior["disposition"], "after_disposition": term["disposition"],
            })
    return {
        "from_edition": old["edition"], "to_edition": resource["edition"],
        "from_module_sha256": resource["baseline_module_sha256"],
        "from_resource_sha256": old_sha, "to_resource_sha256": hashlib.sha256(encoded(resource)).hexdigest(),
        "before_unit_source": old["sources"]["unit_rules"], "after_unit_source": resource["sources"]["unit_rules"],
        "candidate_changes": changes, "approved_coding_count": resource["approved_coding_count"],
        "rule_expert_review": resource["rule_expert_review"],
    }


def main():
    resource = build()
    delta = difference(resource)
    data = encoded(resource)
    replace_bytes(OUT / NAME, data)
    replace_bytes(CRATE / "resources" / NAME, data)
    replace_bytes(OUT / "difference-from-r02.json", encoded(delta))
    print(f"{hashlib.sha256(data).hexdigest()}  {NAME}")


if __name__ == "__main__":
    main()
