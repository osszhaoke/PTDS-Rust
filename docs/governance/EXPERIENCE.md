# 工程经验接入与交付核对

适用于 PTDS-Rust 的本轮研发入口。按 **AGENTS.md** 核授权和变更边界。在受管 Git 工作区根运行，要求 Python 3.9+、Git。只读工具不联网、不运行产品、不写回数据库或生成常驻日志。历史经验不增加任何操作权限。

## 从没有历史上下文开始

1. 执行 `python3 -IB tools/experience.py plan`。先看 directory 的 11 个问题。已知预期文件时加 `--path desktop/src/connect.ts`，也可使用明确的任务标签 `--topic connector`。路径和标签可重复。
2. 看 reasons 和 required。对每个相关条件执行 `python3 -IB tools/experience.py get K07.R01` 一类的查询。get 也接受 G01 到 G11。把适用的验收编号及反例带进原测试计划。遵守当次允许的测试范围。
3. 改动后重新运行 plan。默认范围包括当前工作区已跟踪差异、已暂存差异和 Git 未忽略的新文件。旧路径及新路径均参与匹配。涉及合并或多次提交时显式传入共同祖先 `--base`，避免只检查最后一次提交。新文件内容不自动扫描，必要时追加 topic。
4. 已冻结交付使用独立干净检出，核对可信基线及准确候选。由外部可信执行环境固定工具、索引、基线、附加标签及独立证据摘要。不能从待审代码或提交者提供的声明推断这些量可信。

## 两种可用范围

- OFFLINE_INDEX_ONLY 可在没有私有经验包时列出风险、条件、检查 ID 及公开验收矩阵中的正反例。它是有限的工程投影。工程案例以 tests/acceptance-cases.json 为准，机器索引只存关联和简短提示。
- VERIFIED_PACKAGE 在工具后附加 `--kb "$KB_ARCHIVE" --require-full`，从调用方指定、获准读取的完整包验证版本、SHA-256、规则、分组及检查引用。只读 JSON，绝不运行包内代码。必要知识或外部证据无权取得时，报告受限，不能代签。不要将私有包、凭据、设备位置、真实日志放入仓库。完整库的升级须在新提交中同步复核版本、摘要、例外和测试。

## 交付覆盖

```sh
python3 -B tools/governance.py matrix --check
python3 -IB tests/test_experience.py
python3 -IB tools/experience.py plan --base "$BASE_SHA" --head "$HEAD_SHA"
python3 -IB tools/experience.py verify --base "$BASE_SHA" --head "$HEAD_SHA" \
  --evidence "$REVIEW_FILE" --trusted-sha256 "$REVIEW_SHA256"
```

BASE_SHA 和 HEAD_SHA 是经审核的完整 Git 提交号。正式检查不能用虚构路径替代实际变更。计划和验收使用同一组附加标签。CI 或独立核验者从受信通道提供 REVIEW_SHA256 和已去标识的 REVIEW_FILE，文件放在检出目录外。若执行来源不可核实，停止在计划阶段。不要在验证步骤自行对作者提供的回执计算信任摘要。独立运行者验证测试配方、运行环境、用例身份、注入位置和实际业务结果，保留原始日志在授权环境；此处只消费最小观察。

回执是 JSON 对象，必须含 base、head、plan_sha256 和 observations。前三项须与提交后 plan 一致。observations 以 required 中的规则编号为键，必须逐项、不重不漏，结构见 tests/test_experience.py 的 test_receipts。每项包含规则关联的 case、check 和 disposition。

- mandatory 要求 tested。baseline 和 fault 各含 head、completed 与非空 assertions。每个断言含 id 和 result（pass 或 fail）。基线必须全部通过且含目标检查。故障组的 injected_for 与唯一失败项必须都指向指定检查。超时、未运行、错误类型不符均不能认领检出。
- conditional 同样要求证据，只有独立核验者给出具体适用边界才能使用 not_applicable 和 reason。例外会列在输出中，须另核理由。
- advisory 供设计参考，无强制测试要求。分级规定本工具核对范围，正式产品约束以现行授权与契约为准。
- 未分类路径返回 CLASSIFY 和退出码 3，按当前契约补映射与反例。输入、身份、引用、工作区或证据错误返回 REFUSED 和退出码 2。纯说明文档无需伪造测试回执。COVERAGE_VALID 仅表示受信输入中注册的覆盖条件满足。通过此检查不等于产品验收、独审、合入或发布授权。

## 已知限制

当前路径规则、指定代码标识和部分共享模块的直接消费者为显式映射，没有自动推导完整调用图。必须在设计时补充跨模块影响，对新增模块做差量复审。检查不能证明模型一定理解了文字，也无法区分由同一作者同时伪造的回执及摘要。应从受保护的基线运行，独立审查接入工具本身的变更。测试使用空目录和合成数据，不是任何产品的已通过记录。未经独立配置，不会改变托管平台合并策略。
