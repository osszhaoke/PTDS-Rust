# 工程经验接入与交付核对

适用于 PTDS-Rust 的本轮研发入口。按 **AGENTS.md** 核授权和变更边界。在受管 Git 工作区根运行，要求 Python 3.9+、Git。只读工具不联网、不运行产品、不写回数据库或生成常驻日志。历史经验不增加任何操作权限。

## 从没有历史上下文开始

1. 执行 `python3 -IB tools/experience.py plan`。先看 directory 和 available_capabilities。已知预期文件时加 `--path desktop/src/connect.ts`，也可使用明确的任务标签 `--topic connector`。路径和标签可重复。
2. 看 reasons、capabilities、target_cases 和 required。对每个相关条件执行 `python3 -IB tools/experience.py get K07.R01` 一类的查询。get 也接受目录中的问题组编号。把适用的验收编号及反例带进原测试计划。遵守当次允许的测试范围。
3. 改动后重新运行 plan。默认范围包括当前工作区已跟踪差异、已暂存差异和 Git 未忽略的新文件。旧路径及新路径均参与匹配。涉及合并或多次提交时显式传入共同祖先 `--base`，避免只检查最后一次提交。新文件内容不自动扫描，必要时追加 topic。
4. 已冻结交付使用独立干净检出，核对可信基线及准确候选。由外部可信执行环境固定工具、索引、基线、附加标签及独立证据摘要。不能从待审代码或提交者提供的声明推断这些量可信。

## 按行为确定反例

| 触及的行为 | 路径或能力示例 | 必须区分的结果 |
| --- | --- | --- |
| 计算完成后更新当前结果 | `--path crates/ptds-app/src/compute.rs` 或 `--capability snapshot_publish` | K03.R02 对应 K03.T04 和 A17。旧引用没变但另有新来源时，旧结果不能覆盖当前结果。 |
| 逐日同步回执 | `--path crates/ptds-sqlite/src/day_receipts.rs` 或 `--capability day_outcomes` | K05.R03 对应 K05.T05 和 PN271-C04-DAY。只有已验证的完整窗口能证明空日。缺回执和传输失败单列。K05.R01 的 O3A11 核对分页完整性。 |
| 停止授权和迟到提交 | `--capability stop_access` | K07.R01 对应 K07.T02 和 CP11。即使响应成功到达，停止后也不得再提交。 |

目录、已登记的消费者、具体文件、任务标签和已跟踪的代码增删行共同决定检查范围。可重复指定能力。按能力指定的 target_cases 要逐项实测，即便规则通常允许登记例外。一个界面文件可能只匹配到通用界面规则。遇到无法分类的新路径，给出附加标签仍会保留 CLASSIFY。复核时要检查实际数据行为和全部受影响的消费者。命中规则数只能描述路由结果。

## 两种可用范围

- OFFLINE_INDEX_ONLY 可在没有私有经验包时列出风险、条件、检查 ID 及公开验收矩阵中的正反例。它是有限的工程投影。工程案例以 tests/acceptance-cases.json 为准，机器索引只存关联和简短提示。
- VERIFIED_PACKAGE 在工具后附加 `--kb "$KB_ARCHIVE" --require-full`，从调用方指定、获准读取的完整包验证版本、SHA-256、规则、分组及检查引用。只读 JSON，绝不运行包内代码。必要知识或外部证据无权取得时，报告受限，不能代签。不要将私有包、凭据、设备位置、真实日志放入仓库。完整库的升级须在新提交中同步复核版本、摘要、例外和测试。

## 版本与维护

逻辑库 `urn:ptds:experience` 使用独立的数据版本、结构版本、工具版本和工程映射版本。当前工具 1.1.0 支持结构 1、数据 2.x 和映射 1.x。只读取本次绑定的确切数据版本及摘要。工具从公开索引读取规则、分组、任务、能力和消费者。审核后的同结构新增条目通过同源生成两份文件生效。

- `tools/experience-index.json` 是获准公开的字段集合。生成时逐项核对主源规则、分组、检查及本仓案例。仅在完整经验库中出现的条目默认不投影。
- `tools/experience-lock.json` 绑定版本、两个来源摘要、公开索引的字节摘要和覆盖数量。两文件同时被更改时，锁无法独立证明来源。受信基线或经独立核验的离线包提供信任依据。

工程改动、实际异常、新版发布或规则修订触发一次按需复核。将受影响的条件、反例、现行验收编号和候选差异交给有权的维护者。复核同义项、例外及被替代编号，在唯一维护端重建投影后走独立审查。仓内只提交生成结果。若引用路径移动，应同步更新映射并重跑关联样例。恢复时取回同一批准版的工具、索引和锁，使用对应的可信摘要核验。

## PR 事件与人工验收

`.github/workflows/experience.yml` 仅响应 PR 事件。工作流按事件中的准确提交检出，使用只读仓库权限。它运行公开矩阵校验、登记路径核验、隔离合成测试和差量计划。只修改普通说明文档时，计划可返回 READ。治理入口和检查机制本身另按控制变更处理。若目标基线已不是候选的祖先，刷新候选和审查范围后再运行。工作流只产生工程检查结果。检查程序本身由提议方提交，仍需单独审查，不能取代外部可信证据。

## 交付覆盖

```sh
python3 -IB tools/governance.py matrix --check
python3 -IB tools/experience.py audit
python3 -IB tests/test_experience.py
python3 -IB tools/experience.py plan --base "$BASE_SHA" --head "$HEAD_SHA"
python3 -IB tools/experience.py verify --base "$BASE_SHA" --head "$HEAD_SHA" \
  --evidence "$REVIEW_FILE" --trusted-sha256 "$REVIEW_SHA256"
```

BASE_SHA 和 HEAD_SHA 是经审核的完整 Git 提交号。正式检查不能用虚构路径替代实际变更。计划和验收使用同一组附加标签及能力。CI 或独立核验者从受信通道提供 REVIEW_SHA256 和已去标识的 REVIEW_FILE，文件放在检出目录外。若执行来源不可核实，停止在计划阶段。不要在验证步骤自行对作者提供的回执计算信任摘要。独立运行者验证测试配方、运行环境、用例身份、注入位置和实际业务结果，保留原始日志在授权环境；此处只消费最小观察。

回执是 JSON 对象，必须含 base、head、plan_sha256 和 observations。前三项须与提交后 plan 一致。observations 以 required 中的规则编号为键，必须逐项、不重不漏，结构见 tests/test_experience.py 的 test_receipts。每项包含规则关联的 case、check 和 disposition。

- mandatory 要求 tested。baseline 和 fault 各含 head、completed 与非空 assertions。每个断言含 id 和 result（pass 或 fail）。基线必须全部通过且含目标检查。故障组的 injected_for 与唯一失败项必须都指向指定检查。超时、未运行、错误类型不符均不能认领检出。
- conditional 同样要求证据，没有绑定 target_cases 且独立核验者给出具体适用边界时，才能使用 not_applicable 和 reason。例外会列在输出中，须另核理由。
- advisory 供设计参考，无强制测试要求。分级规定本工具核对范围，正式产品约束以现行授权与契约为准。
- 未分类路径返回 CLASSIFY 和退出码 3，按当前契约补映射与反例。输入、身份、引用、工作区或证据错误返回 REFUSED 和退出码 2。纯说明文档无需伪造测试回执。COVERAGE_VALID 仅表示受信输入中注册的覆盖条件满足。通过此检查不等于产品验收、独审、合入或发布授权。

## 已知限制

当前路径规则、指定代码标识和部分共享模块的直接消费者为显式映射，没有自动推导完整调用图。必须在设计时补充跨模块影响，对新增模块做差量复审。检查不能证明模型一定理解了文字，也无法区分由同一作者同时伪造的回执及摘要。应从受保护的基线运行，独立审查接入工具本身的变更。测试使用空目录和合成数据，不是任何产品的已通过记录。未经独立配置，不会改变托管平台合并策略。
