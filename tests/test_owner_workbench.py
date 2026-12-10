import copy
import json
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import owner_workbench as board


class TestWorkbench(unittest.TestCase):
    def setUp(self):
        self.profile = board.read_json(ROOT / board.PROFILE)
        self.output, self.report = board.view(ROOT, self.profile)
        self.live = self.report["delivery"]
        self.current = dict(self.live, candidate=None, previous_candidates=[], owner_decisions=[])
        self.current["feedback"] = [dict(kind="engineering_feedback", binding=board.binding(self.live["adopted"]),
                                         at="2026-12-10T00:00:00+08:00", channel="private_ticket",
                                         receipt_sha256="f"*64, summary="合成反馈")]

    def trial(self, build):
        candidate = dict(self.current["adopted"], build=build, archive_sha256=f"{build:064x}")
        candidate.update(frozen_at="2026-12-10T01:00:00+08:00", freeze_receipt_sha256=f"{build+1:064x}")
        return candidate

    def test_read_only_snapshot_uses_real_sources(self):
        self.assertEqual(self.output, (ROOT / board.OUTPUT).read_text())
        headings = [x[3:] for x in self.output.splitlines() if x.startswith("## ")]
        self.assertEqual(headings, ["当前使用", "唯一待验候选", "反馈与 Owner 决定", "阶段成果与三目标", "历史恢复"])
        count = len(board.read_json(ROOT / self.profile["sources"]["acceptance"])["cases"])
        self.assertIn(f"{count} 个不同编号", self.output)
        self.assertIn(self.profile["feedback"]["public_discussion"] + "#issuecomment-new", self.output)
        self.assertIn(board.binding(self.live["candidate"] or self.live["adopted"]), self.output)
        if self.live["candidate"] is None:
            self.assertIn("尚无可验对象", self.output)

    def test_retirement_coverage_does_not_grant_parent_clearance_or_count_exits(self):
        retirement = dict(scope_count=3, disposition_rows=3, owner_confirmed_exits=0,
                          parent_ready=False, summary="等待实际手工窗口。")
        result = board.asset_progress({"retirement": retirement})
        self.assertIn("覆盖 3/3 项", result)
        self.assertIn("手工退出回执 0 项", result)
        self.assertIn("尚未具备整体交回条件", result)
        retirement["technical_disposition"] = dict(eligible_for_manual_list=2, exceptions=1)
        self.assertIn("2 项具备列入人工清单的技术条件", board.asset_progress({"retirement": retirement}))
        with self.assertRaisesRegex(ValueError, "独审分类"):
            board.asset_progress({"retirement": dict(retirement, disposition_rows=2)})
        with self.assertRaisesRegex(ValueError, "人工退役计数"):
            board.asset_progress({"retirement": dict(retirement, disposition_rows=2, owner_confirmed_exits=3)})
        legacy = dict(self.report["stage"])
        legacy.pop("retirement", None)
        self.assertIn("| 回收空间 |", board.asset_progress(legacy))

    def test_mac_package_records_its_source_and_exact_freeze(self):
        report = copy.deepcopy(self.report)
        proof = board.read_json(ROOT / self.profile["sources"]["independent"])
        trial = self.trial(31001)
        package = {k: trial[k] for k in ("build", "source", "archive_sha256")}
        report["mac"].update(state="PACKAGED", signed_package=package,
                             short_term_review=dict(package, status="WITHDRAWN_BEFORE_OWNER_FREEZE"))
        report["delivery"]["candidate"] = None
        report["base_commit"] = "f" * 40

        def output():
            return board.render(self.profile, report, proof, [])

        separate = output()
        self.assertIn(f"Build {trial['build']}，来源 `{trial['source']}`", separate)
        self.assertIn(f"本期源码基线 `{report['base_commit']}` 未见同基线成包回执", separate)
        self.assertIn("该件的待冻结资格已撤回", separate)
        report["base_commit"] = trial["source"]
        self.assertIn(f"本期源码基线 `{trial['source']}` 已有同基线成包回执", output())

        report["mac"]["short_term_review"]["archive_sha256"] = "e" * 64
        self.assertIn("本期待验区未登记此件", output())
        report["delivery"]["candidate"] = dict(trial, source="d" * 40)
        self.assertIn("本期待验区未登记此件", output())
        report["delivery"]["candidate"] = trial
        self.assertIn("该件已冻结，进入 Owner 待验区", output())

        del report["mac"]["signed_package"]
        report["mac"]["state"] = "NOT_RUN"
        self.assertIn("Mac 成包状态 **NOT_RUN**", output())
        report["mac"]["state"] = "PACKAGED"
        with self.assertRaisesRegex(ValueError, "缺少具名签名包"):
            output()

    def test_trial_feedback_is_bound_to_trial_and_not_adopted_package(self):
        data = copy.deepcopy(self.report)
        data["delivery"] = copy.deepcopy(self.current)
        trial = self.trial(30028)
        data["delivery"]["candidate"] = trial
        board.validate_delivery(data["delivery"])
        board.validate_transition(self.current, data["delivery"])
        evidence = board.read_json(ROOT / self.profile["sources"]["independent"])
        output = board.render(self.profile, data, evidence, [{"id": "synthetic"}])
        self.assertIn("当前反馈对象为待验候选 Build 30028", output)
        self.assertIn(board.binding(trial), output)
        self.assertIn("最近核到的安装包为 Build " + str(self.current["installed"]["build"]), output)

    def test_origin_envelope_and_subsequent_private_readback_are_distinct(self):
        data = copy.deepcopy(self.report)
        history = data["history"]
        readback = history["private_readback"]
        self.assertFalse(history["transfer_package"]["origin_embedded_destination_id_present"])
        self.assertIn(readback["receipt_sha256"], self.output)
        self.assertIn(readback["at"], self.output)
        self.assertEqual(readback["scope"], "SOURCE94 G01")
        readback["retrieved_bytes"] -= 1
        proof = board.read_json(ROOT / self.profile["sources"]["independent"])
        with self.assertRaisesRegex(ValueError, "私域回读取证"):
            board.render(self.profile, data, proof, [])

    def test_two_candidates_or_missing_bindings_are_rejected(self):
        for invalid in ([self.trial(31000), self.trial(31001)], dict(self.trial(31000), archive_sha256=""),
                        dict(self.trial(31000), recipe_path="../old"), dict(self.trial(31000), scope="")):
            with self.subTest(invalid=type(invalid)), self.assertRaises(ValueError):
                board.validate_delivery(dict(self.current, candidate=invalid))

    def test_unknown_feedback_object_and_unreceipted_owner_decision_are_rejected(self):
        event = dict(self.current["feedback"][0], binding="0"*64)
        with self.assertRaises(ValueError):
            board.validate_delivery(dict(self.current, feedback=[event]))
        decision = dict(event, binding=board.binding(self.current["adopted"]), role="Owner", kind="accepted",
                        receipt_sha256="")
        with self.assertRaises(ValueError):
            board.validate_delivery(dict(self.current, owner_decisions=[decision]))

    def test_reviewed_candidate_cannot_be_silently_replaced(self):
        a, b = self.trial(30028), self.trial(30029)
        before = dict(self.current, candidate=a)
        with self.assertRaises(ValueError):
            board.validate_transition(before, dict(self.current, candidate=b))
        with self.assertRaises(ValueError):
            board.validate_transition(before, dict(self.current, candidate=dict(a, freeze_receipt_sha256="b"*64)))
        archived = dict(a, closed_as="superseded", closure_receipt_sha256="c"*64)
        after = dict(self.current, candidate=dict(b, replaces=board.binding(a)), previous_candidates=[archived])
        board.validate_transition(before, after)
        with self.assertRaises(ValueError):
            board.validate_transition(before, dict(after, feedback=[]))

    def test_supersession_cannot_hide_a_successor_across_two_refreshes(self):
        first, next_trial = self.trial(30028), self.trial(30029)
        pending = dict(self.current, candidate=first)
        withdrawn = dict(first, closed_as="withdrawn", closure_receipt_sha256="c"*64)
        empty = dict(self.current, previous_candidates=[withdrawn])
        board.validate_transition(pending, empty)
        board.validate_transition(empty, dict(empty, candidate=next_trial))
        orphan = dict(withdrawn, closed_as="superseded")
        with self.assertRaisesRegex(ValueError, "具名后继"):
            board.validate_transition(pending, dict(empty, previous_candidates=[orphan]))
        linked = dict(self.current, previous_candidates=[orphan],
                      candidate=dict(next_trial, replaces=board.binding(first)))
        board.validate_transition(pending, linked)
        board.validate_transition(linked, copy.deepcopy(linked))

    def test_adoption_requires_the_previously_frozen_object_and_owner_decision(self):
        a = self.trial(30028)
        with self.assertRaises(ValueError):
            board.validate_transition(self.current, dict(self.current, adopted=a))
        old = dict(self.current, candidate=a)
        closed = dict(a, closed_as="adopted", closure_receipt_sha256="d"*64)
        # Existing feedback for the previous adopted package remains addressable in release history.
        prior = dict(self.current["adopted"], closed_as="superseded", closure_receipt_sha256="a"*64)
        changed = dict(self.current, adopted=a, previous_candidates=[closed, prior])
        with self.assertRaises(ValueError):
            board.validate_transition(old, changed)
        event = dict(kind="accepted", role="Owner", binding=board.binding(a), channel="private_ticket",
                     at="2026-12-10T03:00:00+08:00", receipt_sha256="e"*64, summary="合成验收决定")
        accepted = dict(changed, owner_decisions=[event])
        board.validate_transition(old, accepted)
        with self.assertRaisesRegex(ValueError, "认证私票"):
            board.validate_transition(old, dict(changed, owner_decisions=[dict(event, channel="github_pr")]))
        public = dict(self.current["feedback"][0], channel="github_pr")
        board.validate_transition(old, dict(accepted, feedback=accepted["feedback"] + [public]))
        for error in (dict(closed, closed_as="withdrawn"), dict(closed, frozen_at=event["at"])):
            with self.subTest(closure=error), self.assertRaises(ValueError):
                board.validate_transition(old, dict(accepted, previous_candidates=[error, prior]))

    def test_evidence_rows_retain_the_measured_denominator(self):
        proof = board.read_json(ROOT / self.profile["sources"]["independent"])
        rows = proof["registry"]["rows"]
        self.assertEqual(len({(r[0], r[1]) for r in rows}), len(rows))
        self.assertEqual(len(rows), proof["registry"]["locked_archives"])
        self.assertEqual(sum(r[2] for r in rows), proof["registry"]["verified_bytes"])
        self.assertTrue(all(r[4] == 0 for r in rows))
        self.assertTrue(all(v["full_exit"] == 0 for v in proof["positive_by_host"].values()))
        self.assertEqual(len(proof["negative_by_host"]), 6)
        self.assertTrue(all(v["exit"] == v["expected_exit"] == 1 for v in proof["negative_by_host"].values()))

    def test_nonpassing_linux_evidence_never_renders_as_full_pass(self):
        sources = self.profile["sources"]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for field in ("report", "independent", "acceptance"):
                path = root / sources[field]
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes((ROOT / sources[field]).read_bytes())
            proof_path, report_path = root / sources["independent"], root / sources["report"]
            proof = board.read_json(proof_path)
            self.assertIn("完整合成旅程均通过", board.view(root, self.profile)[0])
            def use(evidence):
                proof_path.write_text(json.dumps(evidence), encoding="utf-8")
                report = board.read_json(report_path)
                report["provenance"]["independent_view_sha256"] = board.digest(proof_path)
                report_path.write_text(json.dumps(report), encoding="utf-8")
                return board.view(root, self.profile)[0]
            no_store = copy.deepcopy(proof)
            no_store["sqlcipher"]["passed"] = 0
            with self.assertRaisesRegex(ValueError, "SQLCipher"):
                use(no_store)
            no_host = copy.deepcopy(proof)
            no_host["positive_by_host"]["en_US"]["full_exit"] = 1
            with self.assertRaisesRegex(ValueError, "en_US"):
                use(no_host)
            for status in ("NOT_RUN", "FAIL", "BLOCKED"):
                failed = copy.deepcopy(no_host)
                failed["sqlcipher"]["passed"] = 0
                failed["status"] = status
                output = use(failed)
                self.assertIn(f"**{status}**", output)
                self.assertNotIn("完整合成旅程均通过", output)
                self.assertNotIn("Linux 合成阶段已有独审 PASS", output)


if __name__ == "__main__":
    unittest.main()
