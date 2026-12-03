"""Verify distribution provenance and generated P0 resources without writing sources."""
import copy
import csv
import hashlib
import json
import os
import stat
import tarfile
from collections import Counter
from pathlib import PurePosixPath

import generate_p0 as gen


def check(value, description):
    if not value:
        raise ValueError(description)
    return description


def verify_original_records(path, terms, field, reference):
    expected = {
        term[field]["record"]: (code, term[field]) for code, term in terms.items()
        if term[field] is not None
    }
    if len(expected) != sum(t[field] is not None for t in terms.values()):
        raise ValueError(f"two terms cite the same {field} record")
    with path.open(encoding="utf-8-sig", newline="") as stream:
        rows = csv.reader(stream)
        headers = next(rows)
        for number, cells in enumerate(rows, 2):
            if number in expected:
                code, row = expected.pop(number)
                original = dict(zip(headers, cells, strict=True))
                citation = terms[code]["source_refs"][reference]
                check(original["LOINC_NUM"] == code and original == row["fields"] and
                      citation["record"] == number and citation["LOINC_NUM"] == code,
                      f"incorrect official record reference for {field} {code}")
    if expected:
        raise ValueError(f"{field} cites missing source records")


def verify_archives(directory):
    descriptors = json.loads((directory / "ARCHIVES.json").read_bytes())
    checked = {}
    restored = {}
    for kind, live in (("module", gen.WORK), ("reproduction", gen.ROOT)):
        ref = descriptors[kind]
        archive = directory / ref["archive"]
        index = directory / ref["manifest"]
        check(gen.checksum(archive) == ref["archive_sha256"] and gen.checksum(index) == ref["manifest_sha256"],
              f"{kind} archive and manifest identity")
        expected = json.loads(index.read_bytes())
        seen = set()
        with tarfile.open(archive, "r:gz") as package:
            for member in package:
                key = PurePosixPath(member.name)
                check(not key.is_absolute() and ".." not in key.parts and str(key) == member.name and
                      member.isfile() and member.name in expected and member.name not in seen,
                      f"unexpected {kind} archive member {member.name}")
                if kind == "module":
                    check(key.is_relative_to("crates/ptds-medical-normalization"), "module import boundary")
                else:
                    check(key.parts[0] in {"workspace", "outputs", "docs", "prompts"}, "reproduction boundary")
                seen.add(member.name)
                meta = expected[member.name]
                with package.extractfile(member) as stream:
                    digest = hashlib.file_digest(stream, "sha256").hexdigest()
                path = live / member.name
                check((member.size, member.mode, digest) == (meta["size"], meta["mode"], meta["sha256"])
                      and not path.is_symlink() and stat.S_ISREG(path.lstat().st_mode)
                      and stat.S_IMODE(path.stat().st_mode) == meta["mode"] and gen.checksum(path) == digest,
                      f"{kind} stored or live member differs: {member.name}")
                restored[("workspace/" if kind == "module" else "") + member.name] = meta
        check(seen == set(expected) and len(seen) == ref["members"], f"{kind} member set")
        if kind == "module":
            live_files = {p.relative_to(gen.WORK).as_posix() for p in gen.CRATE.rglob("*") if not p.is_dir()}
            check(live_files == seen, "entire live crate matches the archive")
        checked[kind] = len(seen)
    # The small r03 reproduction overlay reuses the verified r02 toolchain inputs and vendor.
    base = descriptors["base_reproduction"]
    old = gen.ROOT / "releases/r02"
    check(gen.checksum(old / base["archive"]) == base["archive_sha256"] and
          gen.checksum(old / base["manifest"]) == base["manifest_sha256"],
          "pinned predecessor reproduction bytes")
    inherited = json.loads((old / base["manifest"]).read_bytes())
    combined = inherited | restored
    for key, meta in combined.items():
        path = gen.ROOT / key
        check(not path.is_symlink() and stat.S_ISREG(path.lstat().st_mode)
              and (path.stat().st_size, stat.S_IMODE(path.stat().st_mode), gen.checksum(path)) ==
              (meta["size"], meta["mode"], meta["sha256"]), f"composite restore differs: {key}")
    live_workspace = {p.relative_to(gen.ROOT).as_posix() for p in gen.WORK.rglob("*") if not p.is_dir()}
    check(live_workspace == {k for k in combined if k.startswith("workspace/")}, "entire restorable workspace")
    checked["composite_workspace"] = len(live_workspace)
    return checked


def verify_ast_difference(resource):
    old, _ = gen.predecessor()
    prior = old["terms"]["1920-8"]
    changed = copy.deepcopy(resource["terms"])
    ast = changed["1920-8"]
    rule = ast["mapping"]["unit_rules"].pop()
    ref = ast["source_refs"]["local_units"]["ids"].pop()
    check(rule == {"id": "ast-microkatal-per-liter", "metrics": ["AST"],
                   "aliases": ["ukat/L", "µkat/L", "μkat/L"], "canonical": "U/L",
                   "factor": ["60", "1"], "offset": ["0", "1"], "places": 6,
                   "basis": None, "property": None, "loinc": None} and ref == rule["id"], "exact AST-only rule")
    check(ast == prior and changed == old["terms"], "all other P0 mappings and official records match r02")
    prior_units = json.loads((gen.ROOT / old["sources"]["unit_rules"]["path"]).read_bytes())
    current_units = json.loads((gen.ROOT / resource["sources"]["unit_rules"]["path"]).read_bytes())
    check(current_units == {**prior_units, "version": "P0-UNITS/2", "rules": prior_units["rules"] + [rule]},
          "unit table differs only by version and one AST rule")
    unchanged = set(old) - {"version", "edition", "sources", "terms", "baseline_module_sha256"}
    check(set(old) == set(resource) and all(resource[k] == old[k] for k in unchanged)
          and resource["sources"] == {**old["sources"], "unit_rules": resource["sources"]["unit_rules"]},
          "source, review and inventory stability across r02 and r03")
    delta = gen.difference(resource)
    check((gen.OUT / "difference-from-r02.json").read_bytes() == gen.encoded(delta)
          and [t["code"] for t in delta["candidate_changes"]] == ["1920-8"], "published r02-to-r03 difference")


def main():
    first = gen.build()
    second = gen.build()
    data = gen.encoded(first)
    checks = [check(data == gen.encoded(second), "two independent builds are byte-identical")]
    for path in (gen.OUT / gen.NAME, gen.CRATE / "resources" / gen.NAME):
        checks.append(check(path.read_bytes() == data, f"generated bytes match {path.relative_to(gen.ROOT)}"))
    lock = json.loads(gen.PINS.read_bytes())
    changed = copy.deepcopy(lock)
    changed["files"]["p0_axes"]["sha256"] = "0" * 64
    try:
        gen.checked_inputs(changed)
    except ValueError as err:
        checks.append(check("source hash mismatch" in str(err), "a changed pinned input is rejected"))
    else:
        raise ValueError("changed pinned input was accepted")
    root = gen.ROOT / lock["expanded_root"]
    files = sorted(p for p in root.rglob("*") if p.is_file())
    manifest = "".join(f"{gen.checksum(p)}  {p.relative_to(root).as_posix()}\n" for p in files)
    checks.append(check(len(files) == 76 and hashlib.sha256(manifest.encode()).hexdigest() == lock["expanded_tree_sha256"],
                        "all 76 original files match the registered, path-sorted digest"))
    for path, source_key in [("license.txt", "loinc_license"), ("UCUM-2.2-LICENSE.md", "ucum_license")]:
        checks.append(check(gen.checksum(gen.CRATE / "resources" / "licenses" / path) == lock["files"][source_key]["sha256"],
                            f"bundled {path} matches source bytes"))
    terms = first["terms"]
    verify_ast_difference(first)
    checks.append("exact 60/1 AST-only addition; all other candidate records, including LDH, match r02")
    for source, field, reference in (("loinc", "official", "english"), ("zh", "zh_CN_5", "chinese")):
        verify_original_records(gen.ROOT / lock["files"][source]["path"], terms, field, reference)
        checks.append(f"every cited {source} record, original column and row key matches the distribution")
    counts = Counter(t["disposition"] for t in terms.values())
    checks.append(check(counts == {"CANDIDATE_ONLY": 10, "HOLD_OFFICIAL_STATUS": 1} and len(terms) == 11,
                        "11 r01 codes retained across 10 numeric metrics"))
    held = terms["2532-0"]
    checks.append(check(held["official"]["fields"]["STATUS"] == "DISCOURAGED" and
                        {r["fields"]["MAP_TO"] for r in held["official_map_to"]} == {"14804-9", "14805-6"}
                        and not ({"14804-9", "14805-6"} & terms.keys()),
                        "LDH retains the official warning and two unselected MapTo records"))
    checks.append(check(len(first["manual_only"]) == 9 and first["approved_coding_count"] == 0 and
                        all(not t["approved_coding"] and t["professional_status"] == "PENDING" for t in terms.values()),
                        "manual fields and professional review remain independent"))
    ferr = terms["2276-4"]
    expected = [ferr["axes_expected_by_local_candidate"][key] for key in gen.AXES]
    def variant(english, chinese):
        return gen.term_record("2276-4", ferr["mapping"], expected, english, chinese, [])
    missing_zh = variant(ferr["official"], None)
    checks.append(check(missing_zh["translation_row"] == "MISSING" and missing_zh["zh_CN_5"] is None and
                        missing_zh["display"] == {"language": "en", "field": "LONG_COMMON_NAME",
                                                   "text": ferr["official"]["fields"]["LONG_COMMON_NAME"]},
                        "missing Chinese row retains the English source and explicit missing state"))
    blank_zh = copy.deepcopy(ferr["zh_CN_5"])
    for key in ("LONG_COMMON_NAME", "LinguisticVariantDisplayName"):
        blank_zh["fields"][key] = ""
    checks.append(check(variant(ferr["official"], blank_zh)["display"]["language"] == "en" and
                        variant(ferr["official"], blank_zh)["translation_row"] == "PRESENT", "blank Chinese names differ from a missing row"))
    for key, bad in (("SYSTEM", "Urine"), ("METHOD_TYP", "Other")):
        different = copy.deepcopy(ferr["official"])
        different["fields"][key] = bad
        item = variant(different, ferr["zh_CN_5"])
        checks.append(check(item["disposition"] == "HOLD_AXIS_MISMATCH" and key in item["axis_differences"],
                            f"contradictory official {key} is held"))
    checks.append(check(variant(None, blank_zh)["disposition"] == "HOLD_MISSING_TERM", "missing official row is held"))
    try:
        gen.select_rows(iter([ferr["official"], ferr["official"]]), {"2276-4"})
    except ValueError as err:
        checks.append(check("duplicate LOINC_NUM" in str(err), "duplicate source code is rejected"))
    else:
        raise ValueError("duplicate LOINC_NUM was accepted")
    release = gen.ROOT / "releases/r03"
    if os.environ.get("PTDS_P0_VERIFY_STAGING") == "1":
        release = gen.ROOT / "runtime/tmp/freeze-r03"
    archives = None
    if (release / "ARCHIVES.json").is_file() or os.environ.get("PTDS_P0_VERIFY_STAGING") == "1":
        archives = verify_archives(release)
        checks.append("frozen archives match both member manifests and the live registered inputs")
    print(json.dumps({"checks": checks, "count": len(checks), "archives": archives, "dispositions": dict(counts),
                      "locale_rows": sum(bool(t["zh_CN_5"]) for t in terms.values()),
                      "chinese_long_names": sum(t["official_zh_long_name_present"] for t in terms.values()),
                      "display_languages": dict(Counter(t["display"]["language"] if t["display"] else "missing" for t in terms.values())),
                      "resource_sha256": hashlib.sha256(data).hexdigest()},
                     indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
