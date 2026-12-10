# PTDS 交付与验收

只读工作台 · 本期核对 2026-12-10T09:53:24+08:00。内部提交经明确冻结后才进入 Owner 待验区。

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
| 一个现用 App | 现用 APP161／Build 30017。原机 APP160／Build 30016 是当前唯一人工热回退。原 ZIP 与属性图已保管，冷回退待独立取回和具名承接。D07 尚缺独占时段、新构建号及当窗签名。[D07 资源选项卡](mac-arm64-build-options.md) |
| 一条云端研发主线 | PR #20 已合入 `96620c15`。仓库管理员角色已核，实际设置入口和旧默认的仓外消费者待证，切换 HOLD。固定 Linux 独审通过，两件原始证据共 92,948 B 已提供原生入口，收件方持久版本与异环境取回待证。[合入记录](https://github.com/osszhaoke/PTDS-Rust/pull/20) · [入口与回滚](CW01-STOCK-ARCHITECTURE.md#default-entry) |
| 回收空间 | TARGET118 第 0 行已独审退出 1 件，卷可用量窗口为 −1,069,056 B，归因未知。其余 117 行仍待准入。APP174 单独退出 2,047 件，卷窗口 +175,390,720 B。下列为 APP159 B 验证槽。 成员 19,662 个，卷可用量区间变化 +1,090,412,544 B。可归因的独占释放量未知。Data 卷实测可用 67,637,178,368 B（2026-12-10T09:34:44.310325+08:00）。 |

Linux 独审于 2026-12-09T19:15:32.997+08:00 登记为 **PASS**。原包 178 个，实际编译 169 个。独立新建 SQLCipher Store、生成 DTO，中文与英文宿主的完整合成旅程均通过。[实测及取回](cloud-recovery.md#linux-r02-independent)

当前源码 Mac 成品 **NOT_RUN**。免费标准 ARM64 runner 的 14 GB SSD 低于 20 GiB 启动门槛。已核完本工作区 2 个可运行云配置，目录未给出系统架构、可用磁盘、签名或费用资格，独立云 Mac 仍待实证。

<details><summary>阶段回执、验收真源与核验时间</summary>

- 当前情况　PR #20 已合入唯一候选。现用 Build 30017，Owner 待验包为 0 个。
- 业务影响　09:00 原盘点已核入第 0 行的单项退出。Linux 独审两件证据已给出原生文件入口，收件方持久版本及异环境取回待证。
- AI 建议　沿 D07-NATIVE-01 使用原 Ops 的零新增费用路线。先在发布账分配新构建号，再绑定独占时段、冻结源码和原签名路线。
- 需要你做什么　本期无需验收产品。默认入口继续 HOLD，由既有设置保管人在原票确认切换与回滚能力，以及依赖旧默认分支的仓外消费者。
- 技术债自查　设置保管与仓外消费者、D05 收件方持久版本、D07 原机执行窗口和当窗签名均未核实。现行源码的 Mac 成品与冷建峰值待测。

机器验收真源共有 172 个不同编号。原字段 human_acceptance 为 NOT_RUN 的有 170 项，independent_reaudit 为 NOT_RUN 的有 119 项。其他状态按具体用例及版本解释。[验收用例](../../tests/acceptance-cases.json) · [阶段 report.json](lifecycle/report.json)

- 规划目标为常驻 5 GiB、可用 100 GiB。原生窗口暂按 20 GiB 估算，最低保留 10 GiB。具体构建预算另核。
- 验证槽独立后验 · 2026-12-09T23:59:17.056+08:00 · SHA-256 `10f7c7a75344681a975c47a789f9ceae889fd75a63ba000141827c1d2cae970d`
- ASSET-CAPACITY.json · 核读 2026-12-10T09:35:08+08:00 · SHA-256 `872951890c4b2662789ec3d7520e1946db18a0c4fdebe4b5a66691146130830e`
- VERSION-COVERAGE.json · 核读 2026-12-10T09:35:08+08:00 · SHA-256 `358d8956007fd470d82fe91971de89cde414a1438a1445bb85b93fccbaeb6b0a`
- RELEASE-RECORD.json · 核读 2026-12-10T09:35:08+08:00 · SHA-256 `c51d1f64d500c9f76b9f4e47756c10dfe8202bd31ed60eb9b7d5d626e7825ff1`

</details>

## 历史恢复

原保管域核回 94/94 件历史原文，共 1,906,391 B（回执核至 2026-12-10T00:20:41+08:00）。原 Reviewer 已从具名私域对象回读 G01，原 Architect 据回执核对原包与取回摘要。该结论仅覆盖本组。 取回 525,052 B，时间 2026-12-10T00:06:11.479546+08:00。回执 SHA-256 `fe0fc1979878f24ffd726d60edb538449bc953377fc42c51ea7ef4cc2472fabe`。 当前必需源码补件为 0 件。

滚动冷回退职责指向 Build 30016。当前人工回退沿原机 APP160 热包。原 ZIP 与属性图已保管，须经独立取回及具名承接才能移交冷回退职责，热包继续保留。 [候选树、历史输入与 Mac 种子](cloud-recovery.md) · [阶段纪律](../governance/ENGINEERING.md#stage-close)
