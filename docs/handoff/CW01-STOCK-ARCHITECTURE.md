# PTDS 0.3.0-preview.1 现行工程与架构

<a id="authority"></a>

## 唯一研发入口与权限

Owner 已公开 `osszhaoke/PTDS-Rust`。`candidate/0.3.0-preview.1` 是唯一研发候选分支，默认分支 `migration/b2plus-20261203` 提供导航。每次开工先核候选 ref、commit/tree 和在途 PR。本轮文档沿用源码 `ec78bc31b1acdab3187983313ad6ab37c5e0a384` 与固定配方 r02 的验证范围。已签 Build 30017 的包内来源为 `aab4e4d75cc4ed5fdf6c3332772120f204aab2e2`。[候选分支](https://github.com/osszhaoke/PTDS-Rust/tree/candidate/0.3.0-preview.1) · [输入与恢复](cloud-recovery.md)

12 月 5 日的历史核查从 `c1df2baf9dbbe8dba489c3c95b4b45f103b75474`、tree `2fba99ba1ac5741676c17ff90b16ec712809eeb6` 接续。PR #9 的种子入口已合入 `e2ed27c7e272e77e5e8c3fc4bed2609ba0c0eb68`，tree `4382c92e09263cc0f06fd28221ad7b9d5271ff2a`。[种子集成](https://github.com/osszhaoke/PTDS-Rust/pull/9)

本次 `R04/CLOUD-STOCK-CONTINUE/2026-12-08/CLOUD-ALIGNMENT` 只对齐现行治理文档。12 月 5 日云端接任所依原决定为 `R04/CLOUD-AUTHORITY-22H/2026-12-05`。本仓所收决议正文 10,833 B，SHA-256 `ec6336e257660f5b28f270f5c5b9b3c8c9d3029d98e4f20cce6410f3d2dec00a`。它覆盖完成云端接任所必需的迁移、提交、合入和验证。独占写集、独审、准确保管和不可重放继续生效。D04 限只读容量元数据。真实个人库、凭据、签名私钥留在本机。[Owner 增补原文](../governance/OWNER_CLOUD_AUTHORITY_22H_ADDENDUM_20261205.md) · [宪章 P11](../../CONSTITUTION.md#p11) · [工程纪律](../governance/ENGINEERING.md)

<a id="roles"></a>

CW01 维护唯一候选，在准确 head 获独审准合后集成。Ops 负责本地平台执行、历史资产保管与原三账维护（`ASSET-CAPACITY.json`、`VERSION-COVERAGE.json`、`RELEASE-RECORD.json`）。Architect 独审具名交件，回避本人写入的事项。Inspector 沿原三账登记采用、裁决及合入点，汇总交件并向 Owner 汇报。

12 月 5 日交接时，Local Rust 负责 Mac 构建、签名环境和实机取证，Directory 核入口与路径映射，Operations 保管实物并交回写集，原 Auditor 独立核对。Inspector 当日负责 22:00 唯一交件，随后由 Owner 按 Ops 停写交回且经核准的具名清单人工操作。原回执保留当时署名。[12 月 5 日职责、期限和资产条件](../governance/OWNER_CLOUD_AUTHORITY_22H_ADDENDUM_20261205.md)

<a id="architecture"></a>

## 模块、数据与实际能力

| 用户或工程动作 | 调用、持久化与边界 |
| --- | --- |
| 文件保存与重开 | WebView 提交预览与选择，Rust 宿主核对一次确认，应用层组织保存，SQLCipher Store 在同一事务落原件、行定位、观察与请求回执。重开按原请求查回。同请求不同摘要返回冲突。[宿主](../../crates/ptds-desktop/src/imports.rs) · [事务及原回执](../../crates/ptds-sqlite/src/commit.rs) |
| 覆盖与计算 | W1 读取按来源、指标、连接及日期登记的处理结果。完整窗口的空日和传输失败分别记账。派生计算取带版本的快照，发布前重核版本。[日回执](../../crates/ptds-sqlite/src/day_receipts.rs) · [快照计算](../../crates/ptds-app/src/compute.rs) |
| 授权与空间 | 认证服务处理令牌。健康正文由厂商直接到本机 Rust。宿主保管连接凭据，从平台 Vault 取得空间密钥。SQLCipher 保存资产和回执。备份恢复使用独立恢复口令和新的目标密钥，恢复后重新取得前台检查和保存许可。[认证边界](../operations/CONNECT_PRODUCTION.md) · [打开空间](../../crates/ptds-cli/src/connect_service.rs) · [恢复](../../crates/ptds-sqlite/src/backup.rs) |
| 术语和报告 | 9 个 workspace 成员由根清单定义。历史术语工作区 46 项与现行根对照为 37 同、3 异、6 项无同路径，原 97 例 DO_NOT_ACCEPT、专业采纳 0。历史结构化 OCR 7 对脚本中 5 同、2 异。当前像素预览走 macOS Vision 或 Linux Tesseract；Linux 有三张合成图原生窗口记录。预览留在窗口，报告 AST 采纳暂停。[workspace](../../Cargo.toml) · [术语锚点](../../terminology-r03/inputs/version-anchor.json) · [OCR 来源](experimental-ocr-mac-r02.json) · [Linux 工程证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |

<a id="history"></a>

## 原文、归档与复核范围

本页节选原 CW01 `evidence/CW01-STOCK-ARCHITECTURE.md`。原第 9–13 行定位基线，第 17–33 行定位模块及调用，第 39–47 行定位依赖、恢复与未知，第 53–77 行定位历史重叠及七项核对。订正稿 77 行、18,847 B，作者整稿 SHA-256 `68d3261543d544cd2ffdc9036297ee5540de3826405b562c47959505396e4b94`。原 Auditor 七项核查件摘要为 `362031831b396f76785a8195966c6949677edfb01a99b3967ddfbfe5224de74a`，第 73 行订正结项件 `AUDITOR_R04_SECTION7_CW01_LINE73_CLOSURE.json` 为 `f40f96ddbb1c27529d27a1926147d2e1111730bb3db688c3d572490e0e8d4c45`。该行记的是 12 月 4 日 20H 的仓库观测。[迁移来源锚点](../../inputs/version-anchor.json)

D-070 原件的历史保管登记署名为 Local/Directory。现由 Ops 按原账核对位置和许可。源码快照保留历史 `AGENTS.md`、Writer 指令、核心契约及来源接入 Skill。历史 `.ai-context/ACTIVE_TASK.json`、`DECISIONS.md`、`PROJECT_STATE.md`、`AGENT_REGISTRY.md`、`TASK_HANDOFF.md`、`OPEN_QUESTIONS.md`、`tests/test-plan.json` 和 `delivery/r02-m1-oura-end-to-end-20261115-r01/RELEASE3_CONTINUATION_20261115.md` 保留在来源工程的同名原位置。需要执行原任务时，按原登记的授权摘要、原测试计划和准入范围取回。当前云端权限、任务写集、验收与恢复分别由本页的决议原文及本次验证入口定位。[历史 Writer 指令](../../reference/local/docs/handoff/WRITER_GOVERNANCE_PROMPT.md) · [历史工程契约](../../reference/local/CORE_CONTRACT.md) · [任务授权格式](../governance/TASK_PROFILE.md)

<a id="legacy-bindings"></a>

原工程的 `docs/reference/source-bindings.json` 绑定六份历史原文和摘要，历史保管登记为 Local/Directory，路径沿用该相对位置。存档 Writer 指令内的旧 Owner 指令、Auditor 接任文件与 D-070 checkpoint，以及存档核心契约内的原提案、验收矩阵、用例与待决项，沿各自原件目录定位。历史来源 Skill 的 `provider-examples.md`、`real-api.md`、`adapter-evidence.md` 共 24 处证据引用指向原工程 `delivery/r02-m1-oura-end-to-end-20261115-r01/` 下的对应剩余路径。这些原件按原 Local/Directory 登记定位，由 Ops 依用途与许可核对所需单件。存档 Writer 指令中的 Auditor 绝对路径保留原保管人 `PTDS-Rust-Auditor` 的署名。存档工程纪律中的继承映射及工具边界在本仓 `docs/governance/` 下保留同名现行文件。本仓现行验收矩阵和用例可直接核读。[现行矩阵](../../ACCEPTANCE_MATRIX.md) · [验收用例](../../tests/acceptance-cases.json)

<a id="open"></a>

## 未完成与本地保留

在源码 `ec78bc31b1acdab3187983313ad6ab37c5e0a384` 上，CW01 以新建的 SQLCipher Store 生成合成 DTO，中文与英文宿主下的完整组件旅程均为 **PASS**。Architect 独立恢复了 277 件工程文件，独审实例访问官方依赖源返回 HTTP 403，原包实收 0/178。独立生成新 DTO 和双宿主完整正例均为 **NOT_RUN**，待该实例能取得锁定原包后按同一配方复验。[固定 r02 配方](https://github.com/osszhaoke/PTDS-Rust/blob/d65937594aac81b9130a8ff54427af84657b7078/cloud-authority/2026-12-06/current-inputs-r02/README.md) · [作者与独审回执](https://github.com/osszhaoke/PTDS-Rust/pull/11#issuecomment-7458375861)

旧 Linux 默认桌面的单测结果为 17/19，原失败分别涉及医学预览资源摘要和已签配置夹具。签名 30017 与后续 Vision 源码分开验收。后续包的签名、GUI、首次打开、保存、退出重开及输出由 Ops 按准确云端提交在 Mac 实机回证。Windows、Android 仍待平台验收。[默认桌面原日志](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/desktop-unit-tests.log)

Mac 的平台 SDK、获准签名身份与合成实机区按实际用途保留。共享 `org.ptds.connect`、`PTDS`、`ptds` 的实际消费者及回退归属由 Ops 沿原账核实。0263/0264 的原始版次、C03 的历史签发、0272 回退及 OCR-8 的 `STOP_ATTACH_NO_REPLAY` 仍按各自原票保管。云端日常研发依赖与 12 月 5 日 22:00 的历史人工交回清单分别记证。具体路径、device/inode、例外及停写回交只取原资产账。[Mac 种子及回退边界](cloud-recovery.md#mac) · [Owner 交接条件](../governance/OWNER_CLOUD_AUTHORITY_22H_ADDENDUM_20261205.md)
