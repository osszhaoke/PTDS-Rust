# PTDS 交付与验收

只读工作台 · 本期核对 2026-12-10T01:18:17.977+08:00。内部提交经明确冻结后才进入 Owner 待验区。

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
| 一个现用 App | 现用 Build 30017。后继桌面源码与签名种子已有准确差量和原生验收范围。[D07 资源选项卡](mac-arm64-build-options.md) |
| 一条云端研发主线 | PR #19 已合入唯一研发候选。原 Architect 已接受切换目标，实际默认设置为 HOLD。当前仍从迁移分支导航。[裁定与回滚](CW01-STOCK-ARCHITECTURE.md#default-entry) |
| 回收空间 | APP174 已单独退出 2,047 个成员，卷窗口 +175,390,720 B，独占净释放量未知。以下单列先前 B 验证槽。 成员 19,662 个，卷可用量区间变化 +1,090,412,544 B。可归因的独占释放量未知。Data 卷实测可用 68,508,368,896 B（2026-12-10T01:11:24+08:00）。 |

Linux 独审于 2026-12-09T19:15:32.997+08:00 登记为 **PASS**。原包 178 个，实际编译 169 个。独立新建 SQLCipher Store、生成 DTO，中文与英文宿主的完整合成旅程均通过。[实测及取回](cloud-recovery.md#linux-r02-independent)

当前源码 Mac 成品 **NOT_RUN**。标准公共 ARM64 runner 的公布磁盘为 14 GB，打包器启动须至少 20 GiB。其他既有云 Mac 的可用容量和签名路线待核。

<details><summary>阶段回执、验收真源与核验时间</summary>

- 当前情况　PR #19 已合入唯一候选。现用 Build 30017，暂无新 Owner 待验包。
- 业务影响　工作台已收 APP174 单独结账。D07 已定位源码差量、打包空间下限与既有资源的缺口。
- AI 建议　继续沿候选研发。原具名管理员只需核实默认设置与回滚能力、外部消费者影响。D07 优先采用原 Ops 可控原生窗口。
- 需要你做什么　无需重新批准默认分支目标或验收产品。如由 Owner 保管仓库设置，请只在既有官方入口核实设置能力和外部消费者影响。
- 技术债自查　待核独立云 Mac 的实测容量与合规签名路线、完整 Linux 独审封套离开原环境后的取回，以及默认设置的实际执行权限。

机器验收真源共有 172 个不同编号。原字段 human_acceptance 为 NOT_RUN 的有 170 项，independent_reaudit 为 NOT_RUN 的有 119 项。其他状态按具体用例及版本解释。[验收用例](../../tests/acceptance-cases.json) · [阶段 report.json](lifecycle/report.json)

- 规划目标为常驻 5 GiB、可用 100 GiB。原生窗口暂按 20 GiB 估算，最低保留 10 GiB。具体构建预算另核。
- 验证槽独立后验 · 2026-12-09T23:59:17.056+08:00 · SHA-256 `10f7c7a75344681a975c47a789f9ceae889fd75a63ba000141827c1d2cae970d`
- ASSET-CAPACITY.json · 核读 2026-12-10T01:11:24+08:00 · SHA-256 `848600a57dbf98a76a871c03114f62e998e70c5076744bb59b8ed3b12fd9b713`
- VERSION-COVERAGE.json · 核读 2026-12-10T01:11:24+08:00 · SHA-256 `035b4ddf2e7eb6624c8014c239be35acdcf4cd79c4018b7bdbafba94545457e9`
- RELEASE-RECORD.json · 核读 2026-12-10T01:11:24+08:00 · SHA-256 `14327df2eed0a4a5508222686d2d07666d626c17dff142e406ea517cc7181fba`

</details>

## 历史恢复

原保管域核回 94/94 件历史原文，共 1,906,391 B（回执核至 2026-12-10T00:20:41+08:00）。原 Reviewer 已从具名私域对象回读 G01，原 Architect 据回执核对原包与取回摘要。该结论仅覆盖本组。 取回 525,052 B，时间 2026-12-10T00:06:11.479546+08:00。回执 SHA-256 `fe0fc1979878f24ffd726d60edb538449bc953377fc42c51ea7ef4cc2472fabe`。 当前必需源码补件为 0 件。

滚动冷回退职责指向 Build 30016。一个滚动冷回退职责；实际切换须按版本及保管资格核实。 [候选树、历史输入与 Mac 种子](cloud-recovery.md) · [阶段纪律](../governance/ENGINEERING.md#stage-close)
