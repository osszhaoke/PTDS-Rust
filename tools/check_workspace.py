#!/usr/bin/env python3
"""Task-scoped governance checks; no product imports, DB opens or network."""
from pathlib import Path
from urllib.parse import unquote
import argparse
import hashlib
import json
import re
from governance import validate_task, matrix_text

ROOT = Path(__file__).resolve().parents[1]
REQUIRED = ["AGENTS.md", "CLAUDE.md", "README.md", "CONSTITUTION.md", "CORE_CONTRACT.md", "ACCEPTANCE_MATRIX.md", ".ai-context/PROJECT_STATE.md", ".ai-context/AGENT_REGISTRY.md", ".ai-context/TASK_HANDOFF.md", ".ai-context/DECISIONS.md", ".ai-context/VERIFICATION.md", ".ai-context/OPEN_QUESTIONS.md", ".ai-context/ACTIVE_TASK.json", "docs/governance/ENGINEERING.md", "docs/governance/REPORTING.md", "docs/governance/LEGACY_INHERITANCE.md", "docs/handoff/NEXT_AGENT.md", "docs/handoff/LEGACY_DEBT_DISPOSITION.md", "docs/ENVIRONMENT.md", "docs/reference/source-bindings.json", "tests/acceptance-cases.json", "tests/test-plan.json", "rust-toolchain.toml", ".gitignore", "tools/dev.sh", "tools/doctor.py", "tools/smoke_toolchain.py", "tools/check_workspace.py"]

def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--verify-legacy", action="store_true", help="Also rehash only the six explicitly bound original documents")
    args = parser.parse_args()
    errors = []
    for rel in REQUIRED:
        p = ROOT / rel
        if not p.is_file() or p.is_symlink():
            errors.append("Missing or redirected required file: " + rel)
    if errors:
        print(json.dumps({"status": "FAIL", "errors": errors}, ensure_ascii=False, indent=2))
        return 1
    active = json.loads((ROOT / ".ai-context/ACTIVE_TASK.json").read_text())
    plan = json.loads((ROOT / "tests/test-plan.json").read_text())
    cases = json.loads((ROOT / "tests/acceptance-cases.json").read_text())["cases"]
    bindings = json.loads((ROOT / "docs/reference/source-bindings.json").read_text())["sources"]
    r01 = (ROOT / "Cargo.toml").exists()
    if active.get("schema_version") == 2:
        try:
            validate_task(ROOT, active, plan)
        except (ValueError, KeyError, TypeError, OSError) as exc:
            errors.append("Task authorization: " + str(exc))
        expected_matrix = matrix_text(json.loads((ROOT / "tests/acceptance-cases.json").read_text()))
        if (ROOT / "ACCEPTANCE_MATRIX.md").read_text() != expected_matrix:
            errors.append("MATRIX_DRIFT: regenerate only under a governance write grant")
    elif active.get("phase") in {"R00_BOOTSTRAP", "R00_CONSTITUTION_AND_CONTRACT"}:
        # Retain the original negative protections for pre-implementation work.
        if active.get("product_writes_authorized") or plan.get("product_execution_authorized") or plan.get("product_commands"):
            errors.append("Bootstrap cannot imply product authorization")
        for rel in ["Cargo.toml", "src", "crates"]:
            if (ROOT / rel).exists():
                errors.append("Unexpected product implementation at bootstrap: " + rel)
    else:
        errors.append("TASK_SCHEMA_REQUIRES_EXPLICIT_MIGRATION")
    ids = [row["id"] for row in cases]
    if len(ids) != len(set(ids)):
        errors.append("Duplicate acceptance ID")
    covered = {p for row in cases for p in row["principles"]}
    clauses = re.findall(r"^## (P[0-9]{2})｜", (ROOT / "CONSTITUTION.md").read_text(encoding="utf-8"), re.M)
    if not clauses or len(clauses) != len(set(clauses)) or covered != set(clauses):
        errors.append("Constitution principle coverage mismatch")
    matrix = (ROOT / "ACCEPTANCE_MATRIX.md").read_text(encoding="utf-8")
    for row in cases:
        if ("| " + row["id"] + " |") not in matrix or (not r01 and (row["status"] != "NOT_IMPLEMENTED_NOT_RUN" or row["command"] is not None)):
            errors.append("Acceptance plan/status mismatch: " + row["id"])
    if "@AGENTS.md" not in (ROOT / "CLAUDE.md").read_text():
        errors.append("Claude navigation does not reference common authority")
    for rel in REQUIRED:
        if not rel.endswith(".md"):
            continue
        text = (ROOT / rel).read_text(encoding="utf-8")
        for target in re.findall(r'(?<!!)\[[^\]\n]+\]\(([^)\n]+)\)', text):
            if re.match(r'^[a-zA-Z]+:', target) or target.startswith("#"):
                continue
            target = unquote(target.split("#", 1)[0])
            resolved = (ROOT / rel).parent / target
            if not resolved.exists():
                errors.append("Broken local link: " + rel + " -> " + target)
    reference_results = []
    old = Path("/PTDS_LOCAL_HOME/Downloads/000-PTDSv0.3-StarTorchv2 - astra")
    allowed = {"AGENTS.md", "CLAUDE.md", "docs/reference/ENGINEERING_E1.source.txt", "docs/reference/OPEN_SOURCE_FIRST.source.txt", "docs/reference/AI_REPORTING_R02.source.txt", "docs/ptds_prd_v03/PTDSv0.3-StarTorchv2_开发原则与刚性准则_R02.md"}
    if len(bindings) != 6:
        errors.append("Expected exactly six bounded reference documents")
    for item in bindings:
        p = ROOT / item["snapshot_path"]
        ok = p.is_file() and not p.is_symlink() and hashlib.sha256(p.read_bytes()).hexdigest() == item["sha256"]
        row = {"snapshot": item["snapshot_path"], "snapshot_matches": ok}
        if not ok:
            errors.append("Reference snapshot changed: " + item["snapshot_path"])
        if args.verify_legacy:
            original = Path(item["source_path"])
            try:
                rel = str(original.relative_to(old))
            except ValueError:
                rel = ""
            permitted = rel in allowed and original.is_file() and not original.is_symlink() and original.resolve() == original
            original_ok = permitted and hashlib.sha256(original.read_bytes()).hexdigest() == item["sha256"]
            row["original_matches"] = original_ok
            if not original_ok:
                errors.append("Bound original changed or is outside allowlist")
        reference_results.append(row)
    print(json.dumps({"status": "PASS" if not errors else "FAIL", "scope": "TASK_GOVERNANCE_ONLY" if r01 else "BOOTSTRAP_GOVERNANCE_ONLY", "required_files_checked": len(REQUIRED), "acceptance_cases_planned": len(cases), "product_cases_executed": 0, "principles_covered": sorted(covered), "references": reference_results, "errors": errors, "limitations": ["Not an independent review", "No product or business database was executed", "No semantic completeness or runtime security proof"]}, ensure_ascii=False, indent=2))
    return 0 if not errors else 1

if __name__ == "__main__":
    raise SystemExit(main())
