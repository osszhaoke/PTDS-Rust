# 复跑与交付

恢复测试使用两套隔离节点，绑定软件配置、本人授权、输入版本、原号与已撤销状态。厂商回执复用原件。[依据](../../../../CONSTITUTION.md#p11)

Rust 入口按工程根定位。宿主授权和权限在 `crates/ptds-cli/src/connect_service.rs`、`crates/ptds-app/src/connect_contract.rs`；投影与重建在 `crates/ptds-app/src/{provider_api,whoop,oura}.rs`；字段与单位在 `crates/ptds-app/src/definitions.rs`。保存取 `crates/ptds-sqlite/src/{provider_ingest,batches}.rs`，读取取 `query.rs` 及 Store 的 `request_status`。窗口动作为 `crates/ptds-desktop/src/commands.rs`、`desktop/src/{connect,assets,trends}.ts`。引用原文件和有效执行入口，按本批注册的准确命令运行。先用该测试二进制的 `--list` 查全名，再用 `--exact`；带忽略标志的夹具通过其有界 harness 运行。

| 合成条件 | 具体入口与判据 |
|---|---|
| WHOOP 无评分→同日主睡眠与小睡跨页 | `crates/ptds-cli/tests/connect_flow.rs::whoop_v2_scored_sleep_sqlcipher_save_and_offline_reopen`，运行所用脚本为本批 `whoop5-sleep-desktop-20261120-r01/whoop_store_trial.py`，`candidate-whoop-window/tests.json` 固定 `connect_flow` 的 SHA-256 为 `6d126c4d740355581c4b02f3b87f47f17e72714ff303c4a595a58f4d04f85c07`。查本批 `attempts/20261119T172138712515Z-emj0pm_m/stdout.log`。旧 0.2.16 同名脚本仅供读配方，其默认二进制为 `10b8f252…`。重跑前验证实际可执行文件摘要并登记，重新编译的程序须单独绑定。在 WAITING 期间无保存；有值后同一请求有两段；重复不增事实，关闭网络后重开查原号 |
| 分页/停止/跨午夜 | 同一测试文件 `health7::standing_signed_two_pages_sleep_stop_reopen`；检查两种晚到顺序、下一页失败不半批发布、睡眠起止和秒数 |
| 重投、乱序、撤权 | `crates/ptds-sqlite/tests/r02_batch_contract.rs` 中 `limits_order_cancellation_and_late_redelivery_after_revoke` 等是历史断言示例。当前 Store 的初始化按 `connect_storage.rs` 的 `create`、`Session::prepare_profile_action("CREATE_SPACE", …)`、`Store::create_admitted`、`HostStorageScope::connect_synthetic`。历史 Slice C 的硬编码根今天会被拒绝 |
| 停更、真实零、缺测 | `connect_storage.rs::regular_desktop_trend_and_assets_use_the_complete_saved_window`，默认周以当前来源日历为准；手选历史能找回原值；用产品渲染验证缺测与按钮点回 |
| 更正、两用户 | `connect_flow.rs::regular_historical_backfill_and_revision`、`four-device-connectors-20261119-r01/CASE_RESULTS.json` 的双空间项；同 ID 改值按该来源修订策略处理；同值跨用户、来源绝不合并 |

**虚构推送演习。** 使用 [样例](../assets/push-sample.json)，只在任务指定的新目录建 SQLCipher 空间。按受信合成配置创建并激活 Store，准备相应流的合成持续许可。稳定投递身份映射到相同的事件与原请求；用 `admit_batch` / `commit_batch`、`control_grant` 和 `request_status` 验证。重开按已保存号查询，原始快照/回显与新事件的许可分别判断。合成结果记录“重复后有效事实数、原号及开库前后终态、断开后新投递的固定结果”。实际配方入口为 `delivery/r02-m1-oura-end-to-end-20261115-r01/whoop5-sleep-desktop-20261120-r01/cold-reuse/READY.json`，从工程根依下节核对配方、有效授权和本批可执行命令。两个独立进程分别投递/正常关闭和离线重开；批流回查从 `request_status` 的 `receipt.observations` 取得观测 ID 与 revision，按引用核实对应行，并用 `receipt.sources` 回到来源。通用列表的请求号筛选没有索引这类批回执。保存前两次投递应有同一批身份，断开后的第三次投递应有新的事件身份并遭拒绝。如果当前范围的批流入口拒绝，先读精确错误、静态准入和已生效的产品路径，保留缺口；不能改用临时 JSON 或第二套 SQLite 台账作为正式保存。示例不需要厂商网络、OAuth、轮询或个人资料。

### 在本轮找到复跑命令

首次作者运行是 D-070/789 的 `C-W5-COLD-PUSH-01`，技能修订后的作者复跑是 /790 的 `C-W5-COLD-PUSH-02`。两笔的原执行记录依次为本批 `attempts/20261119T171849943726Z-a08nxrc5`、`attempts/20261119T172107760442Z-lqndscc_`。查历史结果时直接读取对应原件。

在工程根执行下列只读查询。它用工程的准入函数读取当前 ACTIVE_TASK、授权摘要及测试计划，核对 READY 的参数、配方摘要和输入输出，只打印本轮相符的命令。交回执行权后应显示零个匹配项。新演习由唯一 Writer 先登记本次租约、输入与输出，再通过正式入口运行打印的命令。正式入口还会核对全部执行绑定。

```sh
python3 -B - delivery/r02-m1-oura-end-to-end-20261115-r01/four-brand-device-entry-20261121-r01/reuse/READY.json <<'PY'
from pathlib import Path
import json, sys
from hashlib import sha256
root = Path.cwd()
sys.path.insert(0, str(root / "tools"))
from governance import admit_command, validate_task
ready = json.loads(Path(sys.argv[1]).read_bytes())
task, plan, _ = validate_task(root)
matches = []
for entry in plan["commands"]:
    if entry["argv"] != ready["argv"]:
        continue
    def canonical(path):
        return str((root / path).resolve())
    bindings = entry["execution"]["bindings"]
    bound = {canonical(item["path"]): item["sha256"] for item in bindings}
    if len(bound) != len(bindings):
        continue
    if not {canonical(p) for p in ready["inputs"]}.issubset(bound):
        continue
    executables = {canonical(item["path"]) for item in bindings if item["kind"] == "executable"}
    if not {canonical(path) for path in ready.get("executables", [])}.issubset(executables):
        continue
    if any(bound.get(canonical(path)) != digest or sha256(Path(canonical(path)).read_bytes()).hexdigest() != digest
           for path, digest in ready["recipe_sha256"].items()):
        continue
    outputs = {item["path"] for item in entry["execution"]["outputs"]}
    if not set(ready["outputs"] + ready.get("wrapper_outputs", [])).issubset(outputs):
        continue
    admit_command(root, entry["id"])
    matches.append(entry["id"])
if len(matches) == 1:
    print("python3 -B tools/r01-check.py", matches[0])
else:
    print("本批匹配配方数", len(matches), "请唯一 Writer 登记或核对本批配方。")
PY
```

每次取证都记录输入、候选/二进制、实际正常入口及环境。区分源码推断、线参的本机实测、工程窗口、签后产品、本人及第二用户。保存号与连接令牌的发布回执各自按类型核对。

### 在新会话复演虚构推送

上方选择的是四品牌批次的 `reuse/READY.json`。新来源另选自己这次的 READY，记录脚本、样例及实际 SQLCipher 可执行文件。就绪配方同时列出程序输出和执行包装器写入的 attempt、tmp。将二者一起与当前租约核对。相对与绝对工具路径应先按工程根解析。关闭旧租约后，下一次演练使用新登记及新的隔离输出目录。

Harbour Counter 演练原件为同目录 `report.json` 和 `runs/counter-w4jytfjh/result.json`。两个进程分别负责提交与重开。重复 `pulse-17` 核实原号和一个观察版本，断开后投递 `pulse-18` 被拒，按其号回查确认未提交。运行及验收从这里区分宿主脚本、正式存储调用和桌面界面。
