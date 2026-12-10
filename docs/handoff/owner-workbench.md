# PTDS 交付与验收

只读工作台 · 本期核对 2026-12-10T16:40:28.600704+08:00。内部提交经明确冻结后才进入 Owner 待验区。

## 当前使用

**过渡唯一日常包 · 0.3.0-preview.1 · Build 30017**

最近核到的安装包为 Build 30017，包内来源 `aab4e4d75cc4ed5fdf6c3332772120f204aab2e2`。核验时间 2026-12-10T16:08:04.392+08:00。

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
| 一个现用 App | 30017 现用，根外安装槽的签名及包身份已核。系统按同一 bundle ID 查找时，16:15 仍返回旧 30019。30016 已完成独立冷取回，由原 Ops 具名承接唯一回退，旧热槽职责终止。30019 常规系统执行评估两层均拒绝，原 Architect 已撤回该包的待冻结资格。 |
| 一条云端研发主线 | 两份现行 Rust 集成测试通过仓内夹具接入预分配的合成目录。断网 Linux 在无旧 Mac 或工程卷挂载下完成 10 项测试，错误根及未设置根各被拒绝一次。Mac A 从线上取准确源码、锁和受管种子，原机承担限时原生构建与签名。默认分支维持 HOLD，研发和工作台在候选分支。[受约束的测试入口](../../tests/fixtures/r02/o3_scope.rs) · [Mac A 配方](mac-arm64-build-options.md) |
| 人工退役准备 | 处置表覆盖 213/213 项，已收到 Owner 手工退出回执 0 项。独审确认 211 项具备列入人工清单的技术条件，具体消费者待证 2 项。父工程尚未具备整体交回条件。原 Ops 已登记人工清单，窗口尚未开启。203 项在旧主工程，10 项在其他登记位置。原已缺 19 项及 30016、30017、30019 单列。 |

Linux 独审于 2026-12-09T19:15:32.997+08:00 登记为 **PASS**。原包 178 个，实际编译 169 个。独立新建 SQLCipher Store、生成 DTO，中文与英文宿主的完整合成旅程均通过。[实测及取回](cloud-recovery.md#linux-r02-independent)

已签名的 Mac 包为 Build 30019，来源 `5882a33a8ccef627666bd7ba3a13dc8504858139`。该件的待冻结资格已撤回。本期源码基线 `b909afa71b7f5159eaaf53c1343086a15710cd4d` 未见同基线成包回执。Mac A 使用已有原机的 arm64 SDK 与受托签名，云端提供源码、锁和种子。独立云 Mac 的资源与签名资格仍待证。

<details><summary>阶段回执、验收真源与核验时间</summary>

- 当前情况　30017 是现用版本，工程根外安装槽已核包身份。原 Ops 已承接唯一冷回退 30016。原 Architect 撤回 30019 本轮待冻结资格，Owner 待验区为空。
- 业务影响　213 项处置表与原账逐件匹配，另列 19 个原已缺对象。云端两份现行合成测试的八处读取已改用受准入的测试目录，正常路径 10 项通过。Mac 种子的两件资源可从受管 ZIP 和 Git 清单恢复。
- AI 建议　开发从唯一候选检出。按 Mac A 路线，原 Ops 只在登记窗口从线上输入建立临时原生工作区。人工退出按原私票的逐项清单、排除项和停写窗口办理。
- 需要你做什么　本轮沿已批准的人工方案准备。分项交回后由 Owner 手动处理。父工程整体交回仍待实际入口、控制状态和停写条件核清。
- 技术债自查　原机系统默认解析与 30017 核准入口仍有冲突。父工程清空、原生签名所需原 Mac 和独立云 Mac 资格分别登记。30019 常规首次打开、主窗经系统启动示例及 Owner 验收均为 NOT_RUN。

机器验收真源共有 172 个不同编号。原字段 human_acceptance 为 NOT_RUN 的有 170 项，independent_reaudit 为 NOT_RUN 的有 119 项。其他状态按具体用例及版本解释。[验收用例](../../tests/acceptance-cases.json) · [阶段 report.json](lifecycle/report.json)

- 本轮以具名人工交接和控制状态核验结案，卷容量仅作附记。原生窗口暂按 20 GiB 估算，最低保留 10 GiB。具体构建预算另核。
- 验证槽独立后验 · 2026-12-09T23:59:17.056+08:00 · SHA-256 `10f7c7a75344681a975c47a789f9ceae889fd75a63ba000141827c1d2cae970d`
- ASSET-CAPACITY.json · 核读 2026-12-10T16:40:28.600704+08:00 · SHA-256 `287ad8f00dad6d45ac33d40c70906ccf875f60f1d5a15a69a0e3013a5ef7cab7`
- VERSION-COVERAGE.json · 核读 2026-12-10T16:40:28.600704+08:00 · SHA-256 `3feddffc97d5fd2ad8d38734fd55254af4c7fcd99858dd22b39df94156dacd13`
- RELEASE-RECORD.json · 核读 2026-12-10T16:40:28.600704+08:00 · SHA-256 `70df1bf9cab1937e414b09986d3d50246d116e50f54aff37206cabae7e20ab49`

</details>

## 历史恢复

原保管域核回 94/94 件历史原文，共 1,906,391 B（回执核至 2026-12-10T00:20:41+08:00）。原 Reviewer 已从具名私域对象回读 G01，原 Architect 据回执核对原包与取回摘要。该结论仅覆盖本组。 取回 525,052 B，时间 2026-12-10T00:06:11.479546+08:00。回执 SHA-256 `fe0fc1979878f24ffd726d60edb538449bc953377fc42c51ea7ef4cc2472fabe`。 当前必需源码补件为 0 件。

滚动冷回退职责指向 Build 30016。30016 的受管 ZIP 及属性索引已独立取回核对，原 Ops 已具名接任唯一冷回退。旧热槽职责终止，实物由 Owner 另账办理。完整恢复后启动仍为 NOT_RUN。 [候选树、历史输入与 Mac 种子](cloud-recovery.md) · [阶段纪律](../governance/ENGINEERING.md#stage-close)
