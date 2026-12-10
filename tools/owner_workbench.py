#!/usr/bin/env python3
"""Render the read-only Owner view from the project report and frozen evidence."""
import argparse
import hashlib
import json
import re
import subprocess
import sys
from datetime import datetime
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from governance import REPORT_FIELDS

ROOT = Path(__file__).resolve().parents[1]
PROFILE = "docs/governance/lifecycle-profile.json"
OUTPUT = "docs/handoff/owner-workbench.md"
REPO = "https://github.com/osszhaoke/PTDS-Rust"
FIELDS = ("version", "build", "source", "recipe_commit", "recipe_path", "archive_sha256", "scope")
OWNER_DECISION_CHANNEL = "private_ticket"


def read_json(path):
    return json.loads(path.read_bytes())


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def hex_id(value, size):
    return isinstance(value, str) and re.fullmatch(r"[0-9a-f]{%d}" % size, value) is not None


def timestamp(value):
    require(isinstance(value, str) and datetime.fromisoformat(value).utcoffset() is not None,
            "核验时间须包含时区")
    return value


def binding(item):
    require(isinstance(item, dict), "每个交付位置只可登记一个对象")
    require(all(item.get(k) for k in FIELDS), "冻结对象缺少版本、源码、配方、包摘要或验证范围")
    require(type(item["build"]) is int and item["build"] > 0, "无效 build")
    require(hex_id(item["source"], 40) and hex_id(item["recipe_commit"], 40)
            and hex_id(item["archive_sha256"], 64), "版本绑定须用完整摘要")
    path = item["recipe_path"]
    require(re.fullmatch(r"[a-zA-Z0-9_./-]+", path) and not path.startswith("/")
            and all(p not in ("", ".", "..") for p in path.split("/")), "配方须为仓内相对路径")
    raw = json.dumps({k: item[k] for k in FIELDS}, sort_keys=True,
                     ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(raw).hexdigest()


def validate_delivery(delivery):
    adopted = binding(delivery["adopted"])
    candidate = delivery["candidate"]
    past = delivery["previous_candidates"]
    seen = {adopted}
    previous = set()
    for item in past:
        key = binding(item)
        require(key not in previous, "历史候选重复")
        require(item.get("closed_as") in {"adopted", "withdrawn", "superseded"}
                and hex_id(item.get("closure_receipt_sha256"), 64), "旧候选需要结项回执")
        previous.add(key)
    seen.update(previous)
    if candidate is not None:
        key = binding(candidate)
        require(key not in seen and hex_id(candidate.get("freeze_receipt_sha256"), 64),
                "待验对象须有独立冻结回执及唯一绑定")
        timestamp(candidate["frozen_at"])
        seen.add(key)
    successors = [item.get("replaces") for item in past]
    if candidate is not None:
        successors.append(candidate.get("replaces"))
    for item in past:
        if item["closed_as"] == "superseded" and item.get("freeze_receipt_sha256"):
            require(successors.count(binding(item)) == 1, "已替换的冻结须有唯一具名后继")
    for group in ("feedback", "owner_decisions"):
        for event in delivery[group]:
            require(event["binding"] in seen, "反馈或决定没有对应的冻结对象")
            require(hex_id(event.get("receipt_sha256"), 64), "缺少已登记的实际回执")
            require(event.get("channel") in {"private_ticket", "github_pr"}, "未知登记通道")
            if group == "owner_decisions":
                require(event["channel"] == OWNER_DECISION_CHANNEL, "Owner 决定须经配置的认证私票登记")
                require(event.get("role") == "Owner" and event.get("kind") in
                        {"accepted", "withdrawn", "changes_requested"}, "Owner 决定须具名登记")
            else:
                require(event.get("kind") in {"engineering_feedback", "owner_feedback"}, "未知反馈类别")
            timestamp(event["at"])
    timestamp(delivery["installed"]["observed_at"])


def validate_transition(previous, current):
    """Keep a frozen candidate and its feedback attributable across a refresh."""
    validate_delivery(previous)
    validate_delivery(current)
    for group in ("feedback", "owner_decisions"):
        for event in previous[group]:
            require(event in current[group], "原反馈或决定须保留原绑定")
    for old_entry in previous["previous_candidates"]:
        require(old_entry in current["previous_candidates"], "须保留已有冻结的结项归属")
    old, new = previous["candidate"], current["candidate"]
    adoption_changed = binding(previous["adopted"]) != binding(current["adopted"])
    if adoption_changed:
        require(old is not None and binding(old) == binding(current["adopted"])
                and any(e["kind"] == "accepted" and e["binding"] == binding(old)
                        for e in current["owner_decisions"]), "采用须由上次冻结的候选及其 Owner 决定支持")
    if old is None:
        return
    old_key = binding(old)
    if new is not None and binding(new) == old_key:
        require(new["freeze_receipt_sha256"] == old["freeze_receipt_sha256"]
                and new["frozen_at"] == old["frozen_at"], "不得覆盖已冻结回执")
        return
    closed = {binding(i): i for i in current["previous_candidates"]}
    require(old_key in closed, "候选结束或替换须保留原对象和结项回执")
    archived = closed[old_key]
    require(archived.get("freeze_receipt_sha256") == old["freeze_receipt_sha256"]
            and archived.get("frozen_at") == old["frozen_at"], "结项须保留原冻结时间和回执")
    require(archived.get("replaces") == old.get("replaces"), "结项须保留前序冻结绑定")
    if archived["closed_as"] == "superseded":
        require(new is not None and new.get("replaces") == old_key, "替换结项时须同时登记具名后继")
    if adoption_changed:
        require(archived["closed_as"] == "adopted", "采用的候选须按采用结项")
    if new is not None and not adoption_changed:
        require(new.get("replaces") == old_key and closed[old_key]["closed_as"] == "superseded",
                "替换候选须明确前一绑定")
        require(new["freeze_receipt_sha256"] != old["freeze_receipt_sha256"], "新对象须重新冻结")
    if archived["closed_as"] == "adopted":
        require(binding(current["adopted"]) == old_key and any(
            e["binding"] == old_key and e["kind"] == "accepted" for e in current["owner_decisions"]),
            "采用新版本须有匹配的 Owner 决定")


def view(root, profile):
    sources = profile["sources"]
    report = read_json(root / sources["report"])
    proof_path, cases_path = root / sources["independent"], root / sources["acceptance"]
    proof = read_json(proof_path)
    cases = read_json(cases_path)["cases"]
    provenance = report["provenance"]
    require(digest(proof_path) == provenance["independent_view_sha256"]
            and digest(cases_path) == provenance["acceptance_cases_sha256"], "工程证据或用例真源已变化")
    require(provenance["authority_sha256"] == profile["decision"]["sha256"],
            "阶段报告与生效项目配置须绑定同一决定")
    require(set(sources["ledgers"]) == {r["name"] for r in provenance["ledgers"]}
            and len(provenance["ledgers"]) == len(sources["ledgers"]), "缺原三账来源")
    for source in provenance["ledgers"]:
        require(hex_id(source["sha256"], 64), "缺来源摘要")
        timestamp(source["read_at"])
    require(tuple(profile["feedback"]["binding_fields"]) == FIELDS and profile["candidate_limit"] == 1,
            "冻结契约或单候选配置不匹配")
    require(profile["feedback"]["owner_decision_channel"] == OWNER_DECISION_CHANNEL,
            "Owner 决定通道与认证登记规则不符")
    require(len({c["id"] for c in cases}) == len(cases), "验收真源编号重复")
    validate_delivery(report["delivery"])
    return render(profile, report, proof, cases), report


def linux_summary(proof):
    label = f"Linux 独审于 {timestamp(proof['observed_at'])} 登记"
    status = proof["status"]
    if status in {"NOT_RUN", "FAIL", "BLOCKED"}:
        return f"{label}为 **{status}**。本期没有固定范围的完整通过结论。"
    require(status == "PASS_INDEPENDENT_FIXED_R02_LINUX_SYNTHETIC", "未知 Linux 独审状态")
    store, hosts, controls = proof["sqlcipher"], proof["positive_by_host"], proof["negative_by_host"]
    require(store["passed"] == 1 and store["failed"] == store["offline_exit"] == 0
            and store["created_by_independent_store"] is True and store["dto_bytes"] > 0
            and hex_id(store["dto_sha256"], 64), "Linux PASS 缺少独立 SQLCipher Store 或 DTO 实测")
    for host in ("zh_CN", "en_US"):
        result = hosts[host]
        require(result["full_exit"] == result["display_exit"] == 0, f"Linux PASS 缺少 {host} 成功结果")
        for case in ("missing-dto", "missing-loader", "no-import"):
            rejection = controls[f"{host}/{case}"]
            require(rejection["exit"] == rejection["expected_exit"] == 1, "Linux PASS 缺少预期拒绝结果")
    registry = proof["registry"]
    rows = registry["rows"]
    require(len(rows) == registry["locked_archives"] == registry["compiled"] + registry["prefetched"]
            and registry["compiled"] > 0 and len({(row[0], row[1]) for row in rows}) == len(rows)
            and sum(row[2] for row in rows) == registry["verified_bytes"]
            and all(row[4] == 0 and hex_id(row[3], 64) for row in rows),
            "Linux PASS 缺少锁定原包检查")
    return (f"{label}为 **PASS**。原包 {registry['locked_archives']} 个，实际编译 {registry['compiled']} 个。"
            "独立新建 SQLCipher Store、生成 DTO，中文与英文宿主的完整合成旅程均通过。")


def asset_progress(stage):
    if "retirement" in stage:
        retirement = stage["retirement"]
        total, covered, removed = (retirement[k] for k in ("scope_count", "disposition_rows", "owner_confirmed_exits"))
        require(all(type(n) is int for n in (total, covered, removed))
                and total > 0 and 0 <= removed <= covered <= total, "人工退役计数不一致")
        require(type(retirement["parent_ready"]) is bool, "缺父工程人工交回状态")
        parent = "父工程已具备人工交回条件" if retirement["parent_ready"] else "父工程尚未具备整体交回条件"
        review = retirement.get("technical_disposition")
        reviewed = ""
        if review is not None:
            eligible, exceptions = review["eligible_for_manual_list"], review["exceptions"]
            require(all(type(n) is int and n >= 0 for n in (eligible, exceptions))
                    and eligible + exceptions == covered, "独审分类与覆盖数不一致")
            reviewed = f"独审确认 {eligible} 项具备列入人工清单的技术条件，具体消费者待证 {exceptions} 项。"
        return (f"| 人工退役准备 | 处置表覆盖 {covered}/{total} 项，已收到 Owner 手工退出回执 {removed} 项。"
                f"{reviewed}{parent}。{retirement['summary']} |")
    settlement = stage["settlement"]
    attributed = settlement["attributed_release_bytes"]
    attributed_text = "可归因的独占释放量未知" if attributed is None else f"可归因释放 {attributed:,} B"
    return (f"| 回收空间 | {stage['space']} 成员 {settlement['members_removed']:,} 个，卷可用量区间变化 "
            f"{settlement['window_delta_bytes']:+,} B。{attributed_text}。Data 卷实测可用 {stage['capacity_free_bytes']:,} B"
            f"（{stage['capacity_observed_at']}）。 |")


def mac_package_summary(base, mac, candidate):
    require(hex_id(base, 40), "Mac 成包视图缺少准确源码基线")
    baseline = f"本期源码基线 `{base}`"
    package = mac.get("signed_package")
    if package is None:
        require(mac["state"] != "PACKAGED", "PACKAGED 缺少具名签名包")
        return f"{baseline} 未见同基线成包回执。Mac 成包状态 **{mac['state']}**。"

    build, source = package["build"], package["source"]
    require(type(build) is int and build > 0 and hex_id(source, 40)
            and hex_id(package["archive_sha256"], 64), "签名包须绑定 Build、源码和包摘要")

    def same_package(record):
        return record is not None and all(
            record.get(k) == package[k] for k in ("build", "source", "archive_sha256"))

    review = mac.get("short_term_review")
    if same_package(review) and review["status"] == "WITHDRAWN_BEFORE_OWNER_FREEZE":
        qualification = "该件的待冻结资格已撤回。"
    elif same_package(candidate):
        qualification = "该件已冻结，进入 Owner 待验区。"
    else:
        qualification = "本期待验区未登记此件。"
    receipt = "已有同基线成包回执" if base == source else "未见同基线成包回执"
    return f"已签名的 Mac 包为 Build {build}，来源 `{source}`。{qualification}{baseline} {receipt}。"


def render(profile, report, proof, cases):
    d, stage, history = report["delivery"], report["stage"], report["history"]
    current, installed, candidate = d["adopted"], d["installed"], d["candidate"]
    focus = candidate if candidate is not None else current
    kind = "待验候选" if candidate is not None else "现用包"
    key = binding(focus)
    human_not_run = sum(c.get("human_acceptance") == "NOT_RUN" for c in cases)
    independent_not_run = sum(c.get("independent_reaudit") == "NOT_RUN" for c in cases)
    budget = profile["planning_gib"]
    settlement = stage["settlement"]
    lines = ["# PTDS 交付与验收", "",
             f"只读工作台 · 本期核对 {timestamp(report['as_of'])}。内部提交经明确冻结后才进入 Owner 待验区。", "",
             "## 当前使用", "", f"**{d['adoption_policy']} · {current['version']} · Build {current['build']}**",
             "", f"最近核到的安装包为 Build {installed['build']}，包内来源 `{installed['source']}`。"
             f"核验时间 {installed['observed_at']}。", "", "## 唯一待验候选", ""]
    if candidate is None:
        lines.append("**尚无可验对象。** 本期无需 Owner 验收或切换安装。")
    else:
        lines += [f"**{candidate['version']} · Build {candidate['build']}**，冻结于 {candidate['frozen_at']}。",
                  "", f"验证范围为{candidate['scope']} 请按下方绑定反馈。"]
    lines += ["", "## 反馈与 Owner 决定", "",
              f"当前反馈对象为{kind} Build {focus['build']}，绑定键 `{key}`。",
              "", "公开工程反馈可登录既有 PR 讨论区，填写绑定键、结果和可公开的复现条件。"
              "涉及私有材料或 Owner 决定时，在原 R04 已认证私票填写同一绑定键，由 Inspector 把实际回执登记原账。"
              f"[已有反馈通道]({profile['feedback']['public_discussion']}#issuecomment-new)",
              "", "<details><summary>本次反馈对象和登记记录</summary>", "",
              f"- 源码 [`{focus['source']}`]({REPO}/tree/{focus['source']})",
              f"- 配方 [`{focus['recipe_path']}`]({REPO}/blob/{focus['recipe_commit']}/{focus['recipe_path']})",
              f"- 包 SHA-256 `{focus['archive_sha256']}`", f"- 验证范围　{focus['scope']}", ""]
    for e in d["feedback"] + d["owner_decisions"]:
        label = "Owner 决定" if e in d["owner_decisions"] else "反馈"
        lines += [f"- {e['at']} · {label} · {e['summary']} 绑定 `{e['binding']}`，回执 `{e['receipt_sha256']}`。"]
    if not d["owner_decisions"]:
        lines += ["- 本期尚无已登记的 Owner 决定。"]
    lines += ["", "</details>", "", "## 阶段成果与三目标", "",
              "| 目标 | 已核事实与下一步 |", "| --- | --- |",
              f"| 一个现用 App | {stage['product']} |",
              f"| 一条云端研发主线 | {stage['cloud']} |",
              asset_progress(stage), "",
              linux_summary(proof) + "[实测及取回](cloud-recovery.md#linux-r02-independent)", "",
              mac_package_summary(report["base_commit"], report["mac"], candidate)
              + report["mac"]["cloud_arch_capacity_signing"], "",
              "<details><summary>阶段回执、验收真源与核验时间</summary>", ""]
    lines += [f"- {label}　{report[field]}" for field, label in REPORT_FIELDS]
    lines += ["", f"机器验收真源共有 {len(cases)} 个不同编号。原字段 human_acceptance 为 NOT_RUN 的有 {human_not_run} 项，"
              f"independent_reaudit 为 NOT_RUN 的有 {independent_not_run} 项。其他状态按具体用例及版本解释。"
              "[验收用例](../../tests/acceptance-cases.json) · [阶段 report.json](lifecycle/report.json)", ""]
    planning = ("本轮以具名人工交接和控制状态核验结案，卷容量仅作附记。" if "retirement" in stage
                else f"规划目标为常驻 {budget['resident_target']} GiB、可用 {budget['free_target']} GiB。")
    lines += [f"- {planning}"
              f"原生窗口暂按 {budget['native_job_estimate']} GiB 估算，最低保留 {budget['minimum_free']} GiB。具体构建预算另核。"]
    lines += [f"- 验证槽独立后验 · {settlement['observed_at']} · SHA-256 `{settlement['independent_postcheck_sha256']}`"]
    lines += [f"- {s['name']} · 核读 {s['read_at']} · SHA-256 `{s['sha256']}`"
              for s in report["provenance"]["ledgers"]]
    readback = history.get("private_readback")
    custody = history["cloud_private_retrieval"]
    if readback is not None:
        require(readback["status"] == "PRIVATE_CLOUD_SAVE_AND_READBACK_PASS"
                and hex_id(readback["receipt_sha256"], 64) and readback["ledger_bindings"] == 3
                and readback["retrieved_bytes"] == history["transfer_package"]["bytes"]
                and readback["payload_count"] == history["private_verified"]
                and readback["payload_bytes"] == history["private_bytes"], "私域回读取证与原封套不匹配")
        custody += (f" 取回 {readback['retrieved_bytes']:,} B，时间 {timestamp(readback['at'])}。"
                    f"回执 SHA-256 `{readback['receipt_sha256']}`。")
    lines += ["", "</details>", "", "## 历史恢复", "",
              f"原保管域核回 {history['private_verified']}/{history['members']} 件历史原文，"
              f"共 {history['private_bytes']:,} B（回执核至 {history['verified_at']}）。{custody}"
              f" 当前必需源码补件为 {history['required_product_source_additions']} 件。", "",
              f"滚动冷回退职责指向 Build {history['cold_rollback_build']}。{history['cold_rollback_status']} "
              "[候选树、历史输入与 Mac 种子](cloud-recovery.md) · [阶段纪律](../governance/ENGINEERING.md#stage-close)", ""]
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    flags = parser.add_mutually_exclusive_group(required=True)
    flags.add_argument("--check", action="store_true")
    flags.add_argument("--write", action="store_true")
    parser.add_argument("--base-ref", help="审读或更新既有冻结时，比较准确的上次提交")
    args = parser.parse_args()
    profile = read_json(ROOT / PROFILE)
    output, report = view(ROOT, profile)
    if args.base_ref:
        require(hex_id(args.base_ref, 40), "基线须为完整提交")
        old = subprocess.check_output(["git", "show", args.base_ref + ":" + profile["sources"]["report"]],
                                      cwd=ROOT)
        validate_transition(json.loads(old)["delivery"], report["delivery"])
    target = ROOT / OUTPUT
    if args.write:
        target.write_text(output, encoding="utf-8")
    else:
        require(target.read_text(encoding="utf-8") == output, "工作台需从本期输入重新生成")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, TypeError, OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(str(error)) from error
