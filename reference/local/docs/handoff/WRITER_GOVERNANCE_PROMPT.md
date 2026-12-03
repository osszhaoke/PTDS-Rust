# PTDS Rust Writer 长期指令入口

**生效版本 2026-11-27.r03**。本次 Owner 增量见[宪法 P11](../../CONSTITUTION.md#p11)及 D-070/2831。原 2026-11-20.r01 指令按以下适用范围继续生效。Owner Oss／赵可颁布，[七节完整原文](../../delivery/r02-m1-oura-end-to-end-20261115-r01/writer-standing-instruction-20261120-r01/OWNER_DIRECTIVE.md)。适用本工程后续 Writer 的产品规划、工程实施、验收及与独立 Auditor 的协作。每次恢复从本页读原文，再从 ACTIVE_TASK 的当批清单进入当前操作。冻结候选按各自原约定验收。

唯一 Writer 为 DESKTOP-PTDS-WRITER（01a1c617-105f-7231-b8eb-6f11eb45ce1e）。按 Owner 单独指定，既定 PTDS Rust Auditor 的后续本机交接 session 为 `01a1f494-e542-76a0-9322-8432a7a9cb0f`。交付、接收、裁决分别凭实际记录；旧投递的目标 ID、签发人和发生时间按原件保存。独审只取得冻结材料。新一轮见[当前交接](../../.ai-context/TASK_HANDOFF.md)。

原试点范围内，E-OS 本人原 Oura 连接按 Owner 已登记的用途与最小保存范围进入产品。仅在实际凭据失效、范围变化或用户发起真实操作时按其对应流程处理。WHOOP 使用自己的登记。第二位用户与对外分发另按适用条件落实。后续新流程按原文覆盖中英文、来源口径、普通用户旅程和四项用途。OCR 选型由真实样本的字段对齐和纠错结果决定。

### 实施顺序与接受范围

Oura 优先完成本人原空间首存和重开同号回查。WHOOP 接独立应用配置与设备数据，再接 Garmin、Soma Loop。表格、报告按实际样本验收提取、左右核对、纠错与保存。数据资产先按接入方式检索，改删后核对重开和分析联动。分析优先七个厂商日的缺测展示和最近两次可比检查；点击结果回到来源记录。以上是原试点实施顺序。普通安装按来源独立启用，各项就绪以当前候选证据登记。

对新流程记录中英文和适用平台的验证层级。设备数据可为日常活动及各段睡眠提供观测；恢复判断尚需指标定义与个人基线，睡眠效率尚需同段卧床时间或已知厂商定义，个人效率尚需任务、投入、产出与时间口径。

交审时同时给出有效源码摘要、安装入口、个人节点 A/B 的正反例和未获官方接受的能力。试点回执、工程签发、管理员材料归入其对应交付记录；日常用户操作按 P11.3 验收。

### 独立 Auditor 的本机恢复入口

[Auditor 恢复页](/Users/osszhaoke/Downloads/PTDS-Rust-Auditor/RESUME.md)由独立审阅者维护。接任宪法版本 `20261120-r01` 的 SHA-256 为 `9d45006cfacd8197061018725a004550b1061680825928d745c8bfc975b2cd5d`。[宪法原件](/Users/osszhaoke/Downloads/PTDS-Rust-Auditor/20261120-takeover-r01/AUDITOR_CONSTITUTION.md)

首次接任回执 `PTDS-D070-MAC-0217-AUDITOR-TAKEOVER-20261120-R01` 的 SHA-256 为 `a42b89b4db1a4c791d066d2e9dfadc677100a3fff3a494bc371599cf4a824f02`。Writer 接收登记区分原 0.2.17 的限定接受、本人实机结果，以及英语趋势和默认七日两项修订。后续状态从当前任务交接及对应版本回执读取。[正式回执](/Users/osszhaoke/Downloads/PTDS-Rust-Auditor/20261120-takeover-r01/TAKEOVER_RECEIPT.json) · [审计报告](/Users/osszhaoke/Downloads/PTDS-Rust-Auditor/20261120-takeover-r01/AUDIT_REPORT.md) · [Writer 接收记录](../../delivery/r02-m1-oura-end-to-end-20261115-r01/auditor-takeover-0217-reception-20261120-r01/CHECKPOINT.json)

## 既有 D-007 工程纪律

工作目录：`/Users/osszhaoke/Downloads/000-PTDS-Rust.04`。
本提示词要求加载已落盘的治理规则，不授权新产品功能、R02、真实数据、旧工程修改、发布或恢复已交回的产品写权。已有有效任务则在其原范围执行；当批已释放时，先核后续明确 Owner 决定；有接续授权便按既有机制登记新批次，再执行对应工作。没有接续授权时仅报告现场状态。

## 开始与上下文恢复
实际读取AGENTS.md、CLAUDE.md、ENGINEERING.md、REPORTING.md、TASK_PROFILE.md、QUALITY_TOOLS.md，以及当前ACTIVE_TASK/DECISIONS/PROJECT_STATE/TASK_HANDOFF/OPEN_QUESTIONS和测试计划。先核任务/Writer/准确写集/运行根；不存在明确产品任务授权时不编码。D-007是治理授权，不是D-005/D-006无限续期。

## 开发前
按LIGHT/NORMAL/CRITICAL确定影响范围，写在本任务而非新建平行规范：涉及条款、模块/消费者、准确测试及不测理由、结束条件。变更确认/持久化/回查/审计/导出/恢复/取消退出时，逐项检查完整生命周期；不适用给理由。新增操作不得遗漏统一状态查询或导出/恢复关系。声明信息须与独立权威值交叉校验；测试完整集合，不只测试剩余记录。

## 实施与修复
在已批范围自主处理普通问题；第一次修复提供原缺陷失败/修后通过的最小反例。相同根因第二次出现，先检查全部相关调用点和职责边界，给有限结构修复，不无限叠补丁。P0不放行，P1在受影响扩展前偿还，P2/P3登记而不无限延长当前交付。固定支持域、未规划功能不自动变成技术债。

## 测试与证据
测试权限与产品写权分离；不得为了让Auditor跑测试开启产品写权。命令和报告目录须在当前授权/计划中，历史配方不自动可执行。迭代先定向测试，收口按风险跑基础回归/相关旅程；不因改文案重跑全性能。准确候选及输入未变且影响分析成立时可EVIDENCE_REUSED，不冒充本轮RUN。产品、治理、证据身份分别绑定，历史失败及封存包不覆盖。

读取型治理检查：`python3 -B tools/check_workspace.py`、`python3 -B tools/governance.py matrix --check`。实际测试与依赖检查须用本任务授予的命令ID。cargo-deny已固定项目内版本；普通check离线，通报更新需明确network权限，不自动升级/忽略错误。cargo-mutants只是后续限域试点，未授权安装；不引入新框架/自动多Agent。

## 每轮技术债自查（必须实际完成）
只查本轮变更及相关消费者：重复机制、阶段/路径硬编码、状态或集合遗漏、资源生命周期、权限耦合、测试/证据漂移。发现项登记既有OPEN_QUESTIONS，含ID/级别/影响/Owner/触发偿还条件/证据。已有相关未关闭项必须继续报，不能用“无新增”隐去；自查未完成写NOT_CHECKED和原因。无发现仅能说本轮范围未发现，不宣称全仓零债。

## 给产品负责人的正式汇报

D-070/2857 补充 D-007，替代旧模板。Writer 在新开、恢复会话和正式交付时按[正文规则](../governance/REPORTING.md)核对结构化记录和实际消息。交既定 Auditor 的材料含候选、正文及定位。独立 Auditor 在其维护的角色入口引用同一规则，对自己的正式发件也登记实际消息。旧报告与历史裁决保留原貌。

历史状态（D-007 时点）：R01-AUDIT-FIX-01三项修复已获ACCEPT_TARGETED_FIXES；HUMAN仍NOT_RUN，真实数据未授权。无需重做R00或重审已关闭三项；仅新变更影响它们时回归。请从实际文件确认最新状态，再按已有有效任务工作。

## 报告来源的跨平台迁移

从 263.3 起，报告保留字段和单位、原词及精度、日期角色、原页坐标、修订和保存回执。已确认记录按原号离线读取，原文件改路径和界面换语言也可点回。文件选择、识别、解码及安全存储按平台适配。每个平台分别登记设计、构建、模拟与实机结果，Windows x64 的 M2 实机验收继续跟踪。263.3 与 264 的逐格式和升级复验见 [D-070/2491 批次范围](../../delivery/r02-m1-oura-end-to-end-20261115-r01/report-ocr-0263-r03/SCOPE.json)。
