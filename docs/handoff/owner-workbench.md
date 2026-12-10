# PTDS 交付与验收

只读工作台 · 本期核对 2026-12-10T12:27:58.629215+08:00。内部提交经明确冻结后才进入 Owner 待验区。

## 当前使用

**过渡唯一日常包 · 0.3.0-preview.1 · Build 30017**

最近核到的安装包为 Build 30017，包内来源 `aab4e4d75cc4ed5fdf6c3332772120f204aab2e2`。核验时间 2026-12-09T23:58:06+08:00。

## 唯一待验候选

**尚无可验对象。** 本期无需 Owner 验收或切换安装。

## 反馈与 Owner 决定

当前反馈对象为现用包 Build 30017，绑定键 `05adecbe2555f5995e415409fc13f4d996a9ebd53b26cbe9758a4f4f76cadc53`。

公开工程反馈可登录既有 PR 讨论区，填写绑定键、结果和可公开的复现条件。涉及私有材料或 Owner 决定时，在原 R04 已认证私票填写同一绑定键，由 Inspector 把实际回执登记原账。[已有反馈通道](https://github.com/osszhaoke/PTDS-Rust/pull/11#issuecomment-new)

<details><summary>本次反馈对象和登记记录</summary>

- 源码 [`aab4e4d75cc4ed5fdf6c3332772120f204aab2e2`](https://github.com/osszhaoke/PTDS-Rust/tree/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2)
- 配方 [`tools/build-preview-macos.py`](https://github.com/osszhaoke/PTDS-Rust/blob/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2/tools/build-preview-macos.py)
- 包 SHA-256 `2c280746e88e6ccbebbd313157814bb275a7debd1ed9f7b0fd185e76bcf0ccfc`
- 验证范围　过渡日常包的签名与工程核验；交互首窗和 Owner 整体验收另行登记。

- 2026-12-09T23:58:06+08:00 · 反馈 · 已从登记使用入口核到 Build 30017 及包内来源。下载验证副本的交互首窗仍待具名证据。当前无新 Owner 待验包。 绑定 `05adecbe2555f5995e415409fc13f4d996a9ebd53b26cbe9758a4f4f76cadc53`，回执 `dd75096573f422c45ea1be34b2a79e865048ac9ade9a4de420065b71925c11df`。
- 本期尚无已登记的 Owner 决定。

</details>

## 阶段成果与三目标

| 目标 | 已核事实与下一步 |
| --- | --- |
| 一个现用 App | 现用 APP161／30017，唯一人工热回退为 APP160／30016。30019 来源 `5882a33a`，11:54:44 构建完成，ZIP 43,261,474 B（`85c5a115`）。主 App、示例 App、CLI 三层验签及包级独审通过（`3dbbc977`）。原 Architect 在隔离环境看到主 App 首窗，直接启动包内签名示例，保存一次、新进程重开、导出一次。104 B 输出与包内样本逐字节一致（运行独审 `f1c3c2b4`）。常规系统首次打开、主窗按钮经系统启动示例及 Owner 验收均为 NOT_RUN。 |
| 一条云端研发主线 | 原 Reviewer 从另一环境取回 D05 的 ZIP 和摘要两件 v0，共 92,948 B。原 Architect 核对冻结来源并采纳取回结果（`dd7420bc`）。默认分支切换 HOLD，默认 README 桥接到候选。工作台位于 `candidate/0.3.0-preview.1`。[默认 README](https://github.com/osszhaoke/PTDS-Rust/blob/97cbdc336c239da4654c7eabcc12d3385927a398/README.md) · [候选工作台](https://github.com/osszhaoke/PTDS-Rust/blob/candidate/0.3.0-preview.1/docs/handoff/owner-workbench.md) |
| 回收空间 | APP159 原件和 TARGET 原 1–32 行已退出，独审后验 `f481edd3`，三账一次结算 `c4720e1e`。两段卷窗口依次为 +182,497,280 B、+679,936 B，独占净释放量未知。234 根按现用、回退、暂缓、已缺、可手动执行分为 1、1、213、19、0。TARGET 其余 85 行仍待准入。以下为先前已结的 APP159 B 验证槽。 成员 19,662 个，卷可用量区间变化 +1,090,412,544 B。可归因的独占释放量未知。Data 卷实测可用 64,684,650,496 B（2026-12-10T12:15:14.330+08:00）。 |

Linux 独审于 2026-12-09T19:15:32.997+08:00 登记为 **PASS**。原包 178 个，实际编译 169 个。独立新建 SQLCipher Store、生成 DTO，中文与英文宿主的完整合成旅程均通过。[实测及取回](cloud-recovery.md#linux-r02-independent)

当前源码 Mac 成品 **PACKAGED**。本次由原 Ops 在登记的 arm64 Mac 窗口构建，新增费用为 0。独立云 Mac 的免费额度、可用磁盘及受托签名能力仍待实证。

<details><summary>阶段回执、验收真源与核验时间</summary>

- 当前情况　Build 30019 已于 11:54:44 在登记的 arm64 Mac 构建。包级独审通过，原 Architect 已在隔离环境完成首窗及合成保存、重开、输出。现用 30017，人工热回退 30016，Owner 待验区为空。
- 业务影响　D05 两件 v0 已从另一环境完整取回。APP159 原件及 TARGET 原 1–32 行均已退出，原 Ops 已在三账一次结算。两段卷可用量变化仅作观测，独占净释放量未知。
- AI 建议　通过候选分支使用工作台。30019 的工程结论按包级、隔离运行两份独审取证。待有相应回件再登记日常打开和 Owner 验收。
- 需要你做什么　本轮无需操作。默认分支切换维持 HOLD，仍由既有设置保管人确认切换与回滚能力及旧默认的仓外消费者。
- 技术债自查　30019 常规系统首次打开、主窗按钮经系统启动示例及 Owner 验收仍为 NOT_RUN。独立云 Mac 的资源与签名能力、冷建峰值及默认分支切换前置待证。两段卷窗口的独占净释放量 UNKNOWN。

机器验收真源共有 172 个不同编号。原字段 human_acceptance 为 NOT_RUN 的有 170 项，independent_reaudit 为 NOT_RUN 的有 119 项。其他状态按具体用例及版本解释。[验收用例](../../tests/acceptance-cases.json) · [阶段 report.json](lifecycle/report.json)

- 规划目标为常驻 5 GiB、可用 100 GiB。原生窗口暂按 20 GiB 估算，最低保留 10 GiB。具体构建预算另核。
- 验证槽独立后验 · 2026-12-09T23:59:17.056+08:00 · SHA-256 `10f7c7a75344681a975c47a789f9ceae889fd75a63ba000141827c1d2cae970d`
- ASSET-CAPACITY.json · 核读 2026-12-10T12:27:58.629215+08:00 · SHA-256 `fc8e8da919e73d65fb75d66f6ae714b05908e486263d2a80903a431fc6dd1cf6`
- VERSION-COVERAGE.json · 核读 2026-12-10T12:27:58.629215+08:00 · SHA-256 `8d0dd6379780a30b2dfe92f415d83c209a13c49ab7408e37c9214bd191d5ca99`
- RELEASE-RECORD.json · 核读 2026-12-10T12:27:58.629215+08:00 · SHA-256 `c4aac4305fab3b3dfd65e9edc03bffaa6de938692c0e30817d0e15d3d91c28cf`

</details>

## 历史恢复

原保管域核回 94/94 件历史原文，共 1,906,391 B（回执核至 2026-12-10T00:20:41+08:00）。原 Reviewer 已从具名私域对象回读 G01，原 Architect 据回执核对原包与取回摘要。该结论仅覆盖本组。 取回 525,052 B，时间 2026-12-10T00:06:11.479546+08:00。回执 SHA-256 `fe0fc1979878f24ffd726d60edb538449bc953377fc42c51ea7ef4cc2472fabe`。 当前必需源码补件为 0 件。

滚动冷回退职责指向 Build 30016。当前人工回退沿原机 APP160 热包。原 ZIP 与属性图已保管，须经独立取回及具名承接才能移交冷回退职责，热包继续保留。 [候选树、历史输入与 Mac 种子](cloud-recovery.md) · [阶段纪律](../governance/ENGINEERING.md#stage-close)
