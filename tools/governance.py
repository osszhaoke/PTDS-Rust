#!/usr/bin/env python3
"""Task-scoped governance checks, not an OS sandbox or proof of human consent.
Python standard library only; no product imports, DB opens or network.
"""
from pathlib import Path
import argparse
import fnmatch
import hashlib
import json
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
CAPS = {"product_write", "product_execution", "governance_write", "test_execution", "evidence_write", "network"}
ROLES = {"writer", "auditor", "governance_writer"}
RISK = {"LIGHT", "NORMAL", "CRITICAL"}


def require(ok, code):
    if not ok:
        raise ValueError(code)


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def load(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def local_path(root, name):
    p = Path(name)
    require(not p.is_absolute() and ".." not in p.parts and str(p) != ".", "UNSAFE_RELATIVE_PATH")
    candidate = root / p
    require(candidate.resolve().is_relative_to(root.resolve()), "PATH_ESCAPES_ROOT")
    for parent in [candidate, *candidate.parents]:
        if parent == root.parent:
            break
        require(not parent.is_symlink(), "SYMLINK_NOT_ADMITTED")
    return candidate


def covered(name, writeset):
    return any(name == pat or (pat.endswith("/**") and name == pat[:-3])
               or fnmatch.fnmatchcase(name, pat) for pat in writeset)


def validate_owner_operation(root, active, plan, grant, decision_section):
    """Registration only: no credentials, response bodies or product invocation."""
    require(not active.get('legacy_writes_authorized'), 'REAL_OR_LEGACY_DATA_NOT_ADMITTED')
    op = active.get('owner_operation')
    require(isinstance(op, dict) and op == grant.get('owner_operation')
            and grant.get('real_data_authorized') is True, 'OWNER_OPERATION_EXACT_GRANT_REQUIRED')
    require(active.get('real_data_authorized') is True, 'OWNER_OPERATION_REAL_FLAG_REQUIRED')
    require(set(op) == {'format','actor','mode','formal_save','candidate','independent_review','gates','scope'} and op.get('format') == 'PTDS-OWNER-OPERATION/1' and op.get('actor') == 'Oss'
            and op.get('mode') in ['CONFORMITY_CHECK', 'SAVE'], 'OWNER_OPERATION_SCOPE')
    require(not any(active['capabilities'][k] for k in ['product_write', 'product_execution', 'network'])
            and not active.get('product_writer'), 'OWNER_OPERATION_AGENT_CAPABILITY_DENIED')
    require(not plan.get('commands') and not grant.get('commands') and not active.get('commands'),
            'OWNER_OPERATION_NO_AGENT_COMMANDS')
    require(not any(Path(x.removesuffix('/**')).is_absolute() for x in active['writeset']),
            'OWNER_PRIVATE_ROOT_NOT_AGENT_WRITESET')
    binding = hashlib.sha256(json.dumps(op, sort_keys=True, separators=(',', ':')).encode()).hexdigest()
    require('Owner-Operation-SHA256: ' + binding in decision_section, 'OWNER_DECISION_BINDING_REQUIRED')
    gates = op.get('gates', {})
    require(set(gates) == {'G01', 'G02', 'G03', 'G04', 'G05', 'G06'}, 'OWNER_GATES_REQUIRED')
    def reference(ref):
        require(isinstance(ref, dict) and set(ref) == {'path', 'sha256'}, 'OWNER_EVIDENCE_REQUIRED')
        p = local_path(root, ref['path'])
        require(p.is_relative_to(root / 'delivery') and p.is_file() and sha(p) == ref['sha256'],
                'OWNER_EVIDENCE_IDENTITY')
    for key in ['candidate', 'independent_review']:
        reference(op.get(key))
    for key in ['G01', 'G02', 'G03', 'G04', 'G05']:
        gate = gates[key]
        require(isinstance(gate, dict) and gate.get('status') == 'SATISFIED', 'OWNER_GATE_UNSATISFIED:' + key)
        reference(gate.get('evidence'))
    g06 = gates['G06']
    if op['mode'] == 'SAVE':
        require(isinstance(g06, dict) and g06.get('status') == 'PASS', 'CONFORMITY_REQUIRED_BEFORE_SAVE')
        reference(g06.get('evidence'))
    else:
        require(g06 == {'status': 'NOT_RUN'} and op.get('formal_save') is False,
                'CHECK_CANNOT_IMPLY_SAVE')
    scope = op.get('scope', {})
    require(set(scope) == {'nature','purpose','collections','fields','foreground_only','log_response_body','start_day','end_day','last_completed_vendor_day'} and scope.get('nature') == 'REAL' and scope.get('purpose') == 'LOCAL_PERSONAL_OURA'
            and scope.get('collections') == ['daily_activity', 'sleep']
            and scope.get('fields') == {'daily_activity': ['id', 'day', 'steps', 'timestamp'],
                'sleep': ['id', 'day', 'total_sleep_duration', 'bedtime_start', 'bedtime_end', 'type']}
            and scope.get('foreground_only') is True and scope.get('log_response_body') is False,
            'OWNER_OPERATION_SCOPE')
    import datetime
    try:
        start = datetime.date.fromisoformat(scope['start_day'])
        end = datetime.date.fromisoformat(scope['end_day'])
        anchor = datetime.date.fromisoformat(scope['last_completed_vendor_day'])
    except (ValueError, KeyError, TypeError):
        raise ValueError('OWNER_WINDOW_REQUIRED') from None
    require(start.isoformat() == scope['start_day'] and end.isoformat() == scope['end_day']
            and 0 <= (end - start).days <= 6 and end <= anchor, 'OWNER_WINDOW_REQUIRED')
    require(op.get('formal_save') is (op['mode'] == 'SAVE'), 'OWNER_SAVE_FLAG')


def registered_writer(root, session):
    assignment = load(root / "tests/test-plan.json").get("writer_assignments", {}).get(session)
    require(isinstance(assignment, dict) and assignment.get("platform_session_id") == session,
            "WRITER_ASSIGNMENT_REQUIRED")
    path = assignment.get("active_binding")
    require(isinstance(path, list) and path and all(isinstance(key, str) and key for key in path),
            "ACTIVE_WRITER_BINDING_REQUIRED")
    binding = load(root / ".ai-context/ACTIVE_TASK.json")
    for key in path:
        binding = binding.get(key) if isinstance(binding, dict) else None
    require(isinstance(binding, dict) and all(binding.get(key) == assignment.get(key) for key in (
        "platform_session_id", "binding_decision", "authorization_manifest", "authorization_sha256", "evidence_root")),
        "ACTIVE_WRITER_BINDING_MISMATCH")
    require(local_path(root, binding["workspace"]) == Path(assignment["run_root"]), "WRITER_WORKSPACE_MISMATCH")
    grant_path = local_path(root, binding["authorization_manifest"])
    require(grant_path.is_relative_to(root / "delivery") and grant_path.is_file()
            and sha(grant_path) == binding["authorization_sha256"], "AUTHORIZATION_HASH_MISMATCH")
    grant = load(grant_path)
    require(grant.get("platform_session_id") == session and grant.get("binding_decision") == binding["binding_decision"],
            "WRITER_GRANT_BINDING_MISMATCH")
    return dict(grant, authorization_manifest=binding["authorization_manifest"],
                authorization_sha256=binding["authorization_sha256"]), assignment


def validate_task(root, active=None, plan=None):
    root = Path(root)
    a = load(root / ".ai-context/ACTIVE_TASK.json") if active is None else active
    p = load(root / "tests/test-plan.json") if plan is None else plan
    require(a.get("schema_version") == 2, "TASK_SCHEMA_REQUIRES_EXPLICIT_MIGRATION")
    require(a.get("role") in ROLES, "INVALID_ROLE")
    require(a.get("risk") in RISK, "RISK_CLASSIFICATION_REQUIRED")
    impact = a.get("change_impact", {})
    require(isinstance(impact.get("affected_contracts"), list) and isinstance(impact.get("selected_tests"), list)
            and isinstance(impact.get("omitted_tests_reason"), str) and impact["omitted_tests_reason"].strip()
            and isinstance(impact.get("stop_conditions"), list) and impact["stop_conditions"], "CHANGE_IMPACT_REQUIRED")
    require(isinstance(a.get("actor"), str) and bool(a["actor"]), "ACTOR_REQUIRED")
    decision = a.get("authorization_decision", "")
    require(bool(re.fullmatch(r"D-[0-9]+", decision)), "DECISION_ID_REQUIRED")
    ap = local_path(root, a.get("authorization_manifest", ""))
    require(ap.is_relative_to(root / "delivery") and ap.is_file(), "AUTHORIZATION_MANIFEST_REQUIRED")
    actual = sha(ap)
    require(actual == a.get("authorization_sha256"), "AUTHORIZATION_HASH_MISMATCH")
    text = (root / ".ai-context/DECISIONS.md").read_text(encoding="utf-8")
    found = re.search(r"^## " + re.escape(decision) + r"(?:｜|\s|$).*?(?=^## |\Z)", text, re.M | re.S)
    require(found is not None, "DECISION_NOT_REGISTERED")
    section = found.group(0)
    require("Authorization-Manifest: " + a["authorization_manifest"] in section
            and "Authorization-SHA256: " + actual in section, "DECISION_MANIFEST_NOT_BOUND")
    grant = load(ap)
    require(grant.get("schema_version") == 2 and grant.get("decision_id") == decision, "GRANT_SCHEMA_OR_DECISION")
    for key in ["task_id", "role", "actor", "evidence_root", "run_root"]:
        require(a.get(key) == grant.get(key), "GRANT_MISMATCH:" + key)
    for owner in [a, grant]:
        c = owner.get("capabilities", {})
        require(set(c) == CAPS and all(type(v) is bool for v in c.values()), "CAPABILITIES_EXPLICIT_BOOL_REQUIRED")
    run_root = Path(a["run_root"])
    require(run_root.is_absolute() and ".." not in run_root.parts and run_root.resolve() == run_root, "UNSAFE_RUN_ROOT")
    caps = a["capabilities"]
    require(all(not v or grant["capabilities"][k] for k, v in caps.items()), "CAPABILITY_ESCALATION")
    if a.get("owner_operation") is not None:
        validate_owner_operation(root, a, p, grant, section)
    else:
        require(not a.get("real_data_authorized") and not a.get("legacy_writes_authorized"), "REAL_OR_LEGACY_DATA_NOT_ADMITTED")
    require(isinstance(a.get("writeset"), list) and a["writeset"], "WRITESET_REQUIRED")
    require(set(a["writeset"]) <= set(grant.get("writeset", [])), "WRITESET_ESCALATION")
    for name in a["writeset"]:
        require(isinstance(name, str) and ".." not in Path(name).parts, "UNSAFE_WRITESET")
    require(a.get("product_writes_authorized") is caps["product_write"], "PRODUCT_WRITE_FLAG_MISMATCH")
    require(a.get("product_execution_authorized") is caps["product_execution"], "PRODUCT_EXECUTION_FLAG_MISMATCH")
    if a["role"] == "auditor":
        require(not caps["product_write"] and not caps["governance_write"] and not a.get("product_writer"), "AUDITOR_CANNOT_WRITE_PRODUCT_OR_GOVERNANCE")
    if a["role"] == "governance_writer":
        require(not caps["product_write"] and not caps["product_execution"], "GOVERNANCE_CANNOT_RUN_PRODUCT")
    if caps["product_write"]:
        require(a["role"] == "writer" and a.get("product_writer") == a["actor"], "UNIQUE_PRODUCT_WRITER_REQUIRED")
    if caps["governance_write"]:
        require(a.get("maintenance_writer") == a["actor"], "MAINTENANCE_WRITER_REQUIRED")
    if a.get("status") != "IN_PROGRESS":
        require(not any(caps.values()) and not a.get("product_writer") and not a.get("maintenance_writer"), "RELEASED_TASK_HAS_CAPABILITIES")
    require(p.get("version") == 4 and p.get("task_id") == a["task_id"]
            and p.get("authorization_decision") == decision, "PLAN_TASK_AUTHORIZATION_MISMATCH")
    require(p.get("execution_authorized") is caps["test_execution"], "TEST_EXECUTION_FLAG_MISMATCH")
    require(p.get("product_execution_authorized") is caps["product_execution"], "PLAN_PRODUCT_EXECUTION_MISMATCH")
    require(p.get("evidence_root") == a["evidence_root"] and p.get("run_root") == a["run_root"], "PLAN_ROOT_MISMATCH")
    evidence = local_path(root, a["evidence_root"])
    allowed_evidence = evidence.is_relative_to(root / "delivery")
    layout = grant.get("workspace_verification_layout")
    if grant.get("parent_task_id") and grant["role"] == "writer":
        session = grant.get("platform_session_id")
        assignment = load(root / "tests/test-plan.json").get("writer_assignments", {}).get(session, {})
        if layout is not None or assignment.get("active_binding"):
            live, registered = registered_writer(root, session)
            require(a.get("platform_session_id") == session and a["authorization_sha256"] == live["authorization_sha256"]
                    and p == registered, "WRITER_ASSIGNMENT_SUPERSEDED_OR_CHANGED")
            if layout is not None:
                require(isinstance(layout, dict) and layout.get("workspace") == "workspace"
                        and layout.get("verification") == "verification", "INVALID_WRITER_WORKSPACE_LAYOUT")
                project = local_path(root, layout["project_root"])
                verification = project / "verification"
                if "verification_child" in layout:
                    child = layout["verification_child"]
                    require(isinstance(child, str) and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", child),
                            "INVALID_VERIFICATION_CHILD")
                    require(not covered(str(verification.relative_to(root) / "attempts/new"), a["writeset"]),
                            "SCOPED_VERIFICATION_PARENT_NOT_AUTHORIZED")
                    verification = local_path(root, str((verification / child).relative_to(root)))
                require(run_root == project / "workspace" and evidence == verification,
                        "WRITER_WORKSPACE_LAYOUT_MISMATCH")
                allowed_evidence = True
    require(allowed_evidence and covered(a["evidence_root"] + "/attempts/new", a["writeset"]), "EVIDENCE_WRITESET_MISSING")
    if a.get("status") == "IN_PROGRESS":
        require(not (evidence / "evidence-manifest.json").exists() and not (evidence / "SEAL.json").exists(), "FROZEN_EVIDENCE_TARGET")
    granted = {x["id"]: x for x in grant.get("commands", [])}
    commands = p.get("commands", [])
    require(len({x.get("id") for x in commands}) == len(commands), "DUPLICATE_COMMAND")
    for e in commands:
        require(e.get("id") in granted and e == granted[e["id"]], "COMMAND_NOT_EXACTLY_GRANTED")
        require(isinstance(e.get("argv"), list) and e["argv"] and all(isinstance(x, str) and x for x in e["argv"]), "INVALID_ARGV")
        req = set(e.get("requires", []))
        require(req <= CAPS and {"test_execution", "evidence_write"} <= req, "COMMAND_CAPABILITIES_REQUIRED")
        require(e.get("scope") in {"product", "governance", "dependency"}, "COMMAND_SCOPE_REQUIRED")
        if e["scope"] == "product":
            require("product_execution" in req, "PRODUCT_COMMAND_REQUIRES_EXECUTION")
        require(type(e.get("timeout_seconds")) is int and 1 <= e["timeout_seconds"] <= 1800, "COMMAND_TIMEOUT_REQUIRED")
    return a, p, grant


def admit_command(root, command_id, active=None, plan=None):
    a, p, grant = validate_task(root, active, plan)
    require(a["status"] == "IN_PROGRESS", "TASK_RELEASED_EXECUTION_DENIED")
    entry = next((e for e in p["commands"] if e["id"] == command_id), None)
    require(entry is not None, "COMMAND_NOT_ALLOWLISTED")
    require(all(a["capabilities"][c] for c in entry["requires"]), "COMMAND_CAPABILITY_DENIED")
    return a, entry


def matrix_text(cases):
    rows = ["# 验收矩阵｜机器清单派生视图", "", "由 tests/acceptance-cases.json 生成；禁止双份手改。历史结论和准确证据仍在清单及冻结包，针对性独审不等于整项全覆盖。", "", "| ID | 主题 | 正例 | 反例 | 本轮状态 | 复审 | 本人 |", "| --- | --- | --- | --- | --- | --- | --- |"]
    def cell(v):
        return str(v).replace("|", "\\|").replace("\n", " ")
    for c in cases["cases"]:
        fields = [c["id"], c["title"], c["positive"], c["negative"], c["status"], c.get("independent_reaudit", "NOT_RUN"), c.get("human_acceptance", "NOT_RUN")]
        rows.append("| " + " | ".join(cell(x) for x in fields) + " |")
    rows += ["", "三项独立复审接受仅见清单 independent_review_receipts 的候选、报告Hash和finding范围；旧作者运行及旧性能不自动升级。L01–L04维持后续门禁。", ""]
    return "\n".join(rows)


REPORT_FIELDS = (
    ("current", "当前情况"),
    ("impact", "业务影响"),
    ("recommendation", "AI 建议"),
    ("owner_action", "需要你做什么"),
    ("debt_summary", "技术债自查"),
)
FIELD_LABELS = tuple(label for _, label in REPORT_FIELDS)
BODY_LABEL = re.compile(
    r"^(?:#{1,6}\s+|[-*+]\s+)?(?P<bold>\*\*|__)?(?P<label>"
    + "|".join(map(re.escape, FIELD_LABELS))
    + r")(?P<punct>[：:]?)(?(bold)(?P=bold))(?P<suffix>[：:]?)(?P<rest>.*)$"
)


def validate_delivery_body(body):
    """Check the visible delivered text, independently of the engineering report."""
    body = re.sub(r"<!--.*?(?:-->|$)", "", body, flags=re.S)
    body = re.sub(r"<oai-mem-citation>.*?(?:</oai-mem-citation>|$)", "", body, flags=re.S)
    body = re.sub(r"<(details|pre|script|style|template)\b[^>]*>.*?(?:</\1\s*>|$)",
                  "", body, flags=re.I | re.S)
    sections = []
    fence = None
    supplement = False
    for raw_line in body.splitlines():
        line = raw_line.strip()
        if fence:
            if re.fullmatch(re.escape(fence[0]) + "{%d,}" % len(fence), line):
                fence = None
            continue
        marker = re.match(r"^(`{3,}|~{3,})", line)
        if marker:
            fence = marker[1]
            continue
        if raw_line.startswith(("    ", "\t")) or line.startswith((">", "|", "<")):
            continue
        match = BODY_LABEL.match(line)
        if match and (not match["rest"] or match["punct"] or match["suffix"] or match["bold"]):
            sections.append((match["label"], [match["rest"]]))
            supplement = False
        elif sections:
            if re.match(r"^#{1,6}\s+|^(?:---+|___+|\*\*\*+)$", line):
                supplement = True
            if not supplement:
                sections[-1][1].append(line)
    require(tuple(label for label, _ in sections) == FIELD_LABELS, "REPORT_BODY_FIVE_FIELDS_IN_ORDER")
    for label, lines in sections:
        value = " ".join(s.strip() for s in lines if s.strip())
        value = re.sub(r"!?\[[^\]]*\]\([^)]*\)", "", value).strip()
        require(re.search(r"\w", value) and value not in {"…", "TODO", "TBD", "待填", "见附件", "见链接", "无"},
                "REPORT_BODY_CONTENT_REQUIRED:" + label)


def validate_report(report, task, ledger_text):
    require(report.get("task_id") == task["task_id"], "REPORT_TASK_MISMATCH")
    require(report.get("risk") in RISK, "REPORT_RISK_REQUIRED")
    for k in ["current", "impact", "recommendation", "owner_action"]:
        require(isinstance(report.get(k), str) and bool(report[k].strip()), "REPORT_FIELD_REQUIRED:" + k)
    debt = report.get("tech_debt_check", {})
    require(debt.get("status") in {"CHECKED", "NOT_CHECKED"}, "DEBT_SELFCHECK_REQUIRED")
    require(isinstance(debt.get("scope"), str) and debt["scope"].strip(), "DEBT_SCOPE_REQUIRED")
    items = debt.get("items")
    require(isinstance(items, list), "DEBT_ITEMS_REQUIRED")
    ids = [x.get("id") for x in items]
    require(len(set(ids)) == len(ids), "DUPLICATE_DEBT_ID")
    if debt["status"] == "CHECKED":
        require(set(task.get("debt_ids", [])) <= set(ids), "RELATED_REGISTERED_DEBT_OMITTED")
    else:
        require(bool(debt.get("note")), "UNCHECKED_REASON_REQUIRED")
    for item in items:
        for key in ["id", "impact", "owner", "trigger"]:
            require(isinstance(item.get(key), str) and item[key].strip(), "DEBT_DETAIL_REQUIRED:" + key)
        require(item["id"] in ledger_text, "DEBT_NOT_REGISTERED")
        require(item.get("severity") in {"P0", "P1", "P2", "P3"}, "DEBT_SEVERITY_REQUIRED")
        require(item.get("state") in {"OPEN", "RECURRED", "CLOSED"}, "DEBT_STATE_REQUIRED")
        if item["state"] == "CLOSED":
            require(bool(item.get("evidence")), "DEBT_CLOSURE_EVIDENCE_REQUIRED")
    require(isinstance(report.get("debt_summary"), str) and report["debt_summary"].strip(), "DEBT_SUMMARY_REQUIRED")
    text = ["【进度汇报｜R02】"]
    for k, label in REPORT_FIELDS:
        text.append(label + "：" + report[k])
    if report.get("next"):
        text.extend(["", report["next"]])
    return "\n".join(text)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    check = sub.add_parser("task-check")
    check.add_argument("--writer-session", help="Validate the bound writer assignment in the current test plan")
    p = sub.add_parser("report"); p.add_argument("path"); p.add_argument("--body", type=Path)
    p.add_argument("--writer-session", help="Check the report against the current assigned writer's evidence root")
    p = sub.add_parser("report-body"); p.add_argument("path", type=Path)
    p = sub.add_parser("matrix"); g = p.add_mutually_exclusive_group(required=True); g.add_argument("--check", action="store_true"); g.add_argument("--write", action="store_true")
    args = parser.parse_args()
    try:
        if args.action == "report":
            report_path = Path(args.path)
            if not report_path.is_absolute(): report_path = ROOT / report_path
            if args.writer_session:
                task, _, _ = validate_task(ROOT, *registered_writer(ROOT, args.writer_session))
                report_path = local_path(ROOT, report_path.relative_to(ROOT))
                evidence_root = local_path(ROOT, task["evidence_root"])
            else:
                task = load(ROOT / ".ai-context/ACTIVE_TASK.json")
                evidence_root = ROOT / "delivery"
            require(report_path.resolve().is_relative_to(evidence_root), "REPORT_OUTSIDE_EVIDENCE")
            card = validate_report(load(report_path), task, (ROOT / ".ai-context/OPEN_QUESTIONS.md").read_text())
            if args.body:
                validate_delivery_body(args.body.read_text(encoding="utf-8"))
            print(card)
            if args.body:
                print(json.dumps({"status": "PASS", "scope": "REPORT_AND_BODY_FORMAT", "body_sha256": sha(args.body)}))
        elif args.action == "report-body":
            validate_delivery_body(args.path.read_text(encoding="utf-8"))
            print(json.dumps({"status": "PASS", "scope": "BODY_FORMAT_ONLY", "body_sha256": sha(args.path)}))
        elif args.action == "matrix":
            expected = matrix_text(load(ROOT / "tests/acceptance-cases.json"))
            if args.write:
                a, _, _ = validate_task(ROOT)
                require(a["status"] == "IN_PROGRESS" and a["capabilities"]["governance_write"] and covered("ACCEPTANCE_MATRIX.md", a["writeset"]), "MATRIX_WRITE_NOT_AUTHORIZED")
                (ROOT / "ACCEPTANCE_MATRIX.md").write_text(expected, encoding="utf-8")
            else:
                require((ROOT / "ACCEPTANCE_MATRIX.md").read_text(encoding="utf-8") == expected, "MATRIX_DRIFT")
            if args.check:
                # Discovery and reference integrity, never a product or evidence verdict.
                require((ROOT / 'tools/experience.py').is_file(), 'EXPERIENCE_TOOL_MISSING')
                sys.path.insert(0, str(ROOT / 'tools'))
                from experience import catalog, inspect_entrypoints
                inspect_entrypoints()
                index, _, _ = catalog((ROOT / "tests/acceptance-cases.json").read_bytes())
                print(json.dumps({"status": "PASS", "scope": "MATRIX_STRUCTURE_ONLY",
                                  "experience": {"version": index["version"],
                                                 "groups": list(index["groups"]),
                                                 "next": "python3 -IB tools/experience.py plan",
                                                 "product_accepted": False}}))
            else:
                print(json.dumps({"status": "PASS", "scope": "MATRIX_STRUCTURE_ONLY"}))
        else:
            profile = registered_writer(ROOT, args.writer_session) if args.writer_session else ()
            a, _, _ = validate_task(ROOT, *profile)
            print(json.dumps({"status": "PASS", "task": a["task_id"], "scope": "GOVERNANCE_ONLY_NOT_PRODUCT_OR_CONSENT_PROOF"}))
        return 0
    except (ValueError, KeyError, TypeError, OSError) as exc:
        print(json.dumps({"status": "FAIL", "error": str(exc)}, ensure_ascii=False))
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
