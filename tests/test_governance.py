#!/usr/bin/env python3
"""D-007 governance contract tests; isolated temporary fixtures, no product execution."""
from pathlib import Path
import copy
import hashlib
import json
import os
import sys
import tempfile
import unittest
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from governance import validate_task, admit_command, registered_writer, validate_report, validate_delivery_body, matrix_text, local_path


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n")


class GovernanceTests(unittest.TestCase):
    def setUp(self):
        parent = Path(os.environ.get("PTDS_TEST_ROOT", ROOT / ".tooling/quality/tmp"))
        parent.mkdir(parents=True, exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(prefix="governance-test-", dir=parent)
        self.addCleanup(self.temp.cleanup)  # Only this test's newly created fixture.
        self.root = Path(self.temp.name)
        self.command = {"id": "ISOLATED-TEST", "argv": ["python3", "-B", "tests/example.py"], "requires": ["test_execution", "evidence_write", "product_execution"], "scope": "product", "timeout_seconds": 20}
        caps = dict(product_write=False, product_execution=True, governance_write=False, test_execution=True, evidence_write=True, network=False)
        self.grant = {"schema_version": 2, "decision_id": "D-998", "task_id": "FUTURE-TASK", "role": "auditor", "actor": "INDEPENDENT-AUDITOR", "capabilities": caps, "writeset": ["delivery/new-audit/**"], "evidence_root": "delivery/new-audit", "run_root": str(self.root / "runtime"), "commands": [self.command]}
        self.active = {"schema_version": 2, "phase": "ANY_FUTURE_PHASE", "task_id": "FUTURE-TASK", "role": "auditor", "actor": "INDEPENDENT-AUDITOR", "status": "IN_PROGRESS", "risk": "CRITICAL", "maintenance_writer": None, "product_writer": None, "product_writes_authorized": False, "product_execution_authorized": True, "real_data_authorized": False, "legacy_writes_authorized": False, "capabilities": caps.copy(), "writeset": self.grant['writeset'][:], "evidence_root": self.grant['evidence_root'], "run_root": self.grant['run_root'], "authorization_decision": "D-998", "authorization_manifest": "delivery/new-audit/authorization.json", "debt_ids": []}
        self.plan = {"version": 4, "task_id": "FUTURE-TASK", "authorization_decision": "D-998", "evidence_root": self.active['evidence_root'], "run_root": self.active['run_root'], "execution_authorized": True, "product_execution_authorized": True, "commands": [copy.deepcopy(self.command)]}
        self.active['change_impact'] = {'affected_contracts': ['test fixture'], 'selected_tests': ['ISOLATED-TEST'], 'omitted_tests_reason': 'Only isolated test fixture', 'stop_conditions': ['test complete']}
        self.bind_grant()
        self.report = {"task_id": "FUTURE-TASK", "risk": "NORMAL", "current": "完成局部验证", "impact": "数据边界不变", "recommendation": "按计划交接", "owner_action": "暂无", "tech_debt_check": {"status": "CHECKED", "scope": "本轮修改文件及消费者", "items": [], "note": "未发现新增"}}

    def bind_grant(self):
        p = self.root / self.active['authorization_manifest']
        write(p, self.grant)
        self.active['authorization_sha256'] = hashlib.sha256(p.read_bytes()).hexdigest()
        d = self.root / '.ai-context/DECISIONS.md'; d.parent.mkdir(parents=True, exist_ok=True)
        d.write_text('## D-998｜用户测试夹具授权\nAuthorization-Manifest: ' + self.active['authorization_manifest'] + '\nAuthorization-SHA256: ' + self.active['authorization_sha256'] + '\n')
        write(self.root / '.ai-context/ACTIVE_TASK.json', self.active)
        write(self.root / 'tests/test-plan.json', self.plan)

    def assert_denied(self, code, active=None, plan=None):
        with self.assertRaisesRegex(ValueError, code):
            validate_task(self.root, active or self.active, plan or self.plan)

    def debt(self):
        return {"id": "TD-001", "severity": "P1", "state": "OPEN", "impact": "复发风险", "owner": "Writer", "trigger": "下一相关功能前", "evidence": "case-1"}

    def test_future_decision_without_checker_patch(self):
        a, _, _ = validate_task(self.root)
        self.assertEqual(a['authorization_decision'], 'D-998')

    def test_auditor_executes_without_product_write(self):
        a, c = admit_command(self.root, 'ISOLATED-TEST')
        self.assertFalse(a['capabilities']['product_write']); self.assertEqual(c['id'], 'ISOLATED-TEST')

    def test_registered_writer_has_separate_workspace_and_verification(self):
        session = "fixture-writer"
        grant = dict(self.active, decision_id="D-998", task_id="SPECIALTY", parent_task_id=self.active["task_id"],
                     binding_decision="D-998/2", role="writer", actor="SPECIALTY-WRITER", platform_session_id=session,
                     run_root=str(self.root / "specialty/workspace"), evidence_root="specialty/verification",
                     writeset=["specialty/verification/**"], commands=[self.command],
                     workspace_verification_layout={"project_root": "specialty", "workspace": "workspace",
                                                    "verification": "verification"})
        del grant["authorization_manifest"], grant["authorization_sha256"]
        manifest = "delivery/new-audit/specialty.json"
        write(self.root / manifest, grant)
        digest = hashlib.sha256((self.root / manifest).read_bytes()).hexdigest()
        binding = dict(platform_session_id=session, workspace="specialty/workspace", binding_decision="D-998/2",
                       evidence_root=grant["evidence_root"], authorization_manifest=manifest, authorization_sha256=digest)
        assignment = dict(self.plan, **binding, task_id=grant["task_id"], run_root=grant["run_root"],
                          active_binding=["roles", "specialty"])
        with (self.root / ".ai-context/DECISIONS.md").open("a") as decisions:
            decisions.write(f"Authorization-Manifest: {manifest}\nAuthorization-SHA256: {digest}\n")
        write(self.root / ".ai-context/ACTIVE_TASK.json", dict(self.active, roles={"specialty": binding}))
        write(self.root / "tests/test-plan.json", dict(self.plan, writer_assignments={session: assignment}))
        profile, plan = registered_writer(self.root, session)
        self.assertEqual(admit_command(self.root, self.command["id"], profile, plan)[0]["task_id"], "SPECIALTY")
        self.assertEqual(validate_task(self.root)[0]["task_id"], self.active["task_id"])
        with self.assertRaisesRegex(ValueError, "WRITER_ASSIGNMENT_REQUIRED"):
            registered_writer(self.root, "another-writer")
        detached = copy.deepcopy(plan)
        detached["commands"][0]["argv"].append("other")
        self.assert_denied("WRITER_ASSIGNMENT_SUPERSEDED_OR_CHANGED", profile, detached)
        sealed = self.root / grant["evidence_root"] / "SEAL.json"
        write(sealed, {})
        self.assert_denied("FROZEN_EVIDENCE_TARGET", profile, plan)

    def test_unregistered_decision_rejected(self):
        (self.root / '.ai-context/DECISIONS.md').write_text('## D-997\n')
        self.assert_denied('DECISION_NOT_REGISTERED')

    def test_changed_grant_rejected(self):
        p = self.root / self.active['authorization_manifest']; p.write_text(p.read_text() + ' ')
        self.assert_denied('AUTHORIZATION_HASH_MISMATCH')

    def test_unbound_hash_rejected(self):
        (self.root / '.ai-context/DECISIONS.md').write_text('## D-998\nNo exact binding\n')
        self.assert_denied('DECISION_MANIFEST_NOT_BOUND')

    def test_capability_escalation_rejected(self):
        self.active['capabilities']['network'] = True
        self.assert_denied('CAPABILITY_ESCALATION')

    def test_auditor_cannot_write_even_when_bad_grant_claims_it(self):
        self.grant['capabilities']['product_write'] = True; self.active['capabilities']['product_write'] = True
        self.active['product_writes_authorized'] = True; self.bind_grant()
        self.assert_denied('AUDITOR_CANNOT_WRITE')

    def test_write_scope_escalation_rejected(self):
        self.active['writeset'].append('crates/**')
        self.assert_denied('WRITESET_ESCALATION')

    def test_role_swap_rejected(self):
        self.active['role'] = 'writer'
        self.assert_denied('GRANT_MISMATCH:role')

    def test_run_root_swap_rejected(self):
        self.plan['run_root'] = '/tmp/not-owned'
        self.assert_denied('PLAN_ROOT_MISMATCH')

    def test_exact_command_args_required(self):
        self.plan['commands'][0]['argv'].append('--unsafe')
        self.assert_denied('COMMAND_NOT_EXACTLY_GRANTED')

    def test_unknown_command_rejected(self):
        with self.assertRaisesRegex(ValueError, 'COMMAND_NOT_ALLOWLISTED'):
            admit_command(self.root, 'UNDECLARED')

    def test_frozen_evidence_rejected(self):
        (self.root / 'delivery/new-audit/SEAL.json').write_text('{}')
        self.assert_denied('FROZEN_EVIDENCE_TARGET')

    def test_released_task_does_not_execute(self):
        self.active['status'] = 'COMPLETE'; self.active['capabilities'] = dict.fromkeys(self.active['capabilities'], False)
        self.active['product_execution_authorized'] = False; self.plan['product_execution_authorized'] = False; self.plan['execution_authorized'] = False
        validate_task(self.root, self.active, self.plan)
        with self.assertRaisesRegex(ValueError, 'TASK_RELEASED_EXECUTION_DENIED'):
            admit_command(self.root, 'ISOLATED-TEST', self.active, self.plan)

    def test_released_task_cannot_keep_rights(self):
        self.active['status'] = 'COMPLETE'; self.assert_denied('RELEASED_TASK_HAS_CAPABILITIES')

    def test_product_command_without_execution_capability_rejected(self):
        self.grant['commands'][0]['requires'].remove('product_execution')
        self.plan['commands'] = copy.deepcopy(self.grant['commands']); self.bind_grant()
        self.assert_denied('PRODUCT_COMMAND_REQUIRES_EXECUTION')

    def test_path_traversal_rejected(self):
        with self.assertRaisesRegex(ValueError, 'UNSAFE_RELATIVE_PATH'):
            local_path(self.root, '../outside')

    def test_symlink_rejected(self):
        (self.root / 'linked').symlink_to(self.root / 'delivery', target_is_directory=True)
        with self.assertRaisesRegex(ValueError, 'SYMLINK_NOT_ADMITTED'):
            local_path(self.root, 'linked/new-audit')

    def test_real_data_flag_rejected(self):
        self.active['real_data_authorized'] = True; self.assert_denied('REAL_OR_LEGACY_DATA')

    def test_fifth_field_required_even_after_a_completed_check(self):
        with self.assertRaisesRegex(ValueError, 'DEBT_SUMMARY_REQUIRED'):
            validate_report(self.report, self.active, '')
        self.report['debt_summary'] = '已检查本轮提交和直接调用方，未发现新增技术债。'
        text = validate_report(self.report, self.active, '')
        validate_delivery_body(text)
        self.assertEqual(len(text.splitlines()), 6)

    def test_visible_delivery_order_content_and_optional_material(self):
        lines = ['### 当前情况\n\n候选已冻结。', '**业务影响**  \n可以离线回查。', 'AI 建议：复验首次拒绝。',
                 '**需要你做什么**：本轮无需操作。', '技术债自查：已查设备识别，首次拒绝待独审。']
        validate_delivery_body('\n\n'.join(lines) + '\n\n## 操作卡\n\n[查看证据](local)')
        for body in (
            lines[:4], lines + lines[:1], [lines[1], lines[0], *lines[2:]], [*lines[:4], '技术债自查：'],
            [*lines[:4], '技术债自查：\n## 附件\n报告已提供。'],
            [*lines[:4], '> ' + lines[4]], [*lines[:4], '```\n' + lines[4] + '\n```'],
            [*lines[:4], '<!-- ' + lines[4] + ' -->'], [*lines[:4], '<details>\n' + lines[4] + '\n</details>'],
            [*lines[:3], '需要我做什么：暂无。', lines[4]], [*lines[:4], '技术债自查：[附件](example)'],
        ):
            with self.subTest(body=body), self.assertRaisesRegex(ValueError, 'REPORT_BODY_'):
                validate_delivery_body('\n\n'.join(body))

    def test_missing_required_field_rejected(self):
        del self.report['impact']
        with self.assertRaisesRegex(ValueError, 'REPORT_FIELD_REQUIRED:impact'):
            validate_report(self.report, self.active, '')

    def test_unperformed_selfcheck_cannot_hide(self):
        self.report['tech_debt_check'].update(status='NOT_CHECKED', note='受阻')
        with self.assertRaisesRegex(ValueError, 'DEBT_SUMMARY_REQUIRED'):
            validate_report(self.report, self.active, '')
        self.report['debt_summary'] = '自查未完成：受阻，不作零债声明'
        self.assertIn('技术债自查', validate_report(self.report, self.active, ''))

    def test_registered_existing_debt_cannot_hide_as_no_new(self):
        self.active['debt_ids'] = ['TD-001']
        with self.assertRaisesRegex(ValueError, 'RELATED_REGISTERED_DEBT_OMITTED'):
            validate_report(self.report, self.active, 'TD-001')

    def test_new_debt_requires_visible_summary(self):
        self.report['tech_debt_check']['items'] = [self.debt()]
        with self.assertRaisesRegex(ValueError, 'DEBT_SUMMARY_REQUIRED'):
            validate_report(self.report, self.active, 'TD-001')
        self.report['debt_summary'] = 'TD-001/P1：相关功能前关闭，Writer负责'
        self.assertIn('技术债自查', validate_report(self.report, self.active, 'TD-001'))

    def test_closed_debt_requires_evidence(self):
        item = self.debt(); item.update(state='CLOSED', evidence=''); self.report['tech_debt_check']['items'] = [item]
        with self.assertRaisesRegex(ValueError, 'DEBT_CLOSURE_EVIDENCE_REQUIRED'):
            validate_report(self.report, self.active, 'TD-001')

    def test_unregistered_debt_rejected(self):
        self.report['tech_debt_check']['items'] = [self.debt()]
        with self.assertRaisesRegex(ValueError, 'DEBT_NOT_REGISTERED'):
            validate_report(self.report, self.active, '')

    def test_matrix_derived_from_json_not_independent_truth(self):
        obj = {'cases': [{'id': 'A01', 'title': '来源', 'positive': '保留', 'negative': '不能吞并', 'status': 'NOT_RUN'}]}
        first = matrix_text(obj); self.assertIn('NOT_RUN', first)
        obj['cases'][0]['status'] = 'PASS_ENGINEERING'
        self.assertNotEqual(first, matrix_text(obj)); self.assertIn('PASS_ENGINEERING', matrix_text(obj))

    def test_missing_change_impact_rejected(self):
        del self.active['change_impact']
        self.assert_denied('CHANGE_IMPACT_REQUIRED')

    def test_inactive_test_capability_denied_without_product_write_requirement(self):
        self.active['capabilities']['test_execution'] = False; self.plan['execution_authorized'] = False
        with self.assertRaisesRegex(ValueError, 'COMMAND_CAPABILITY_DENIED'):
            admit_command(self.root, 'ISOLATED-TEST', self.active, self.plan)

    def test_invalid_boolean_cannot_grant_permission(self):
        self.active['capabilities']['test_execution'] = 'true'
        self.assert_denied('CAPABILITIES_EXPLICIT_BOOL_REQUIRED')


    def owner_fixture(self, mode='CONFORMITY_CHECK'):
        evidence=self.root/'delivery/new-audit/gate.json';write(evidence,{'fixture':'SYNTHETIC_NOT_REAL_AUTHORIZATION'})
        ref={'path':'delivery/new-audit/gate.json','sha256':hashlib.sha256(evidence.read_bytes()).hexdigest()}
        self.active['owner_operation']={'format':'PTDS-OWNER-OPERATION/1','actor':'Oss','mode':mode,'formal_save':mode=='SAVE','candidate':ref,'independent_review':ref,'gates':{**{g:{'status':'SATISFIED','evidence':ref} for g in ['G01','G02','G03','G04','G05']},'G06':{'status':'NOT_RUN'}},'scope':{'nature':'REAL','purpose':'LOCAL_PERSONAL_OURA','collections':['daily_activity','sleep'],'fields':{'daily_activity':['id','day','steps','timestamp'],'sleep':['id','day','total_sleep_duration','bedtime_start','bedtime_end','type']},'foreground_only':True,'log_response_body':False,'start_day':'2026-11-05','end_day':'2026-11-11','last_completed_vendor_day':'2026-11-11'}}
        self.active['real_data_authorized']=True
        self.active['capabilities']=dict.fromkeys(self.active['capabilities'],False)
        self.active['product_execution_authorized']=False;self.plan['product_execution_authorized']=False;self.plan['execution_authorized']=False
        self.active['commands']=[];self.plan['commands']=[]
        self.bind_owner()

    def bind_owner(self):
        self.grant.update(owner_operation=copy.deepcopy(self.active['owner_operation']),real_data_authorized=True,capabilities=self.active['capabilities'].copy(),commands=[])
        self.bind_grant()
        digest=hashlib.sha256(json.dumps(self.active['owner_operation'],sort_keys=True,separators=(',',':')).encode()).hexdigest()
        with (self.root/'.ai-context/DECISIONS.md').open('a') as f:f.write('Owner-Operation-SHA256: '+digest+'\n')

    def test_owner_check_precedes_g06_without_agent_execution(self):
        self.owner_fixture();validate_task(self.root)
        with self.assertRaisesRegex(ValueError,'COMMAND_NOT_ALLOWLISTED'):admit_command(self.root,'REAL-API')

    def test_owner_save_requires_actual_conformity_reference(self):
        self.owner_fixture('SAVE');self.assert_denied('CONFORMITY_REQUIRED_BEFORE_SAVE')
        op=self.active['owner_operation'];op['gates']['G06']={'status':'PASS','evidence':op['candidate']};self.bind_owner();validate_task(self.root)

    def test_owner_registration_cannot_enable_agent_capabilities(self):
        for cap in ['product_write','product_execution','network']:
            self.owner_fixture();self.active['capabilities'][cap]=True;self.bind_owner();self.assert_denied('OWNER_OPERATION_AGENT_CAPABILITY_DENIED')

    def test_owner_registration_cannot_hide_real_flag(self):
        self.owner_fixture();self.active['real_data_authorized']=False;self.bind_owner();self.assert_denied('OWNER_OPERATION_REAL_FLAG_REQUIRED')

    def test_owner_evidence_and_decision_are_bound(self):
        self.owner_fixture();(self.root/'delivery/new-audit/gate.json').write_text('{}');self.assert_denied('OWNER_EVIDENCE_IDENTITY')
        self.owner_fixture();self.bind_grant();self.assert_denied('OWNER_DECISION_BINDING_REQUIRED')

    def test_owner_check_does_not_grant_save_or_wider_fields(self):
        self.owner_fixture();self.active['owner_operation']['formal_save']=True;self.bind_owner();self.assert_denied('CHECK_CANNOT_IMPLY_SAVE')
        self.owner_fixture();self.active['owner_operation']['scope']['fields']['sleep'].append('unapproved');self.bind_owner();self.assert_denied('OWNER_OPERATION_SCOPE')

    def test_owner_missing_external_gate_and_window_rejected(self):
        self.owner_fixture();self.active['owner_operation']['gates']['G01']['status']='PENDING';self.bind_owner();self.assert_denied('OWNER_GATE_UNSATISFIED:G01')
        self.owner_fixture();self.active['owner_operation']['scope']['end_day']='2026-11-12';self.bind_owner();self.assert_denied('OWNER_WINDOW_REQUIRED')

    def test_owner_private_root_and_commands_not_agent_grants(self):
        self.owner_fixture();self.active['writeset'].append(str(self.root/'private/**'));self.grant['writeset']=self.active['writeset'][:];self.bind_owner();self.assert_denied('OWNER_PRIVATE_ROOT_NOT_AGENT_WRITESET')
        self.owner_fixture();self.plan['commands']=[self.command];self.bind_owner();self.assert_denied('OWNER_OPERATION_NO_AGENT_COMMANDS')


if __name__ == '__main__':
    unittest.main(verbosity=2)
