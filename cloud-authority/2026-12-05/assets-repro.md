# 存量工程资产线上覆盖、版本差量与复现

**收尾增量 · 2026-12-05T21:03:36+07:00（清迈）**。本页从原 VERSION-COVERAGE、RELEASE-RECORD 和已收到的 ASSET-CAPACITY 数据派生。逐项 Git 身份、正文 SHA-256、原场景、剩余消费者及解除条件见同一提交的[机器可读视图](assets-repro.json)。[Local 两账固定交件](https://github.com/osszhaoke/PTDS-Rust/blob/c26b2ba54b2c8deb2eb841dfaccf5ac0c8d6699f/cloud-authority/2026-12-05/local-version-release-view.json)

ASSET-CAPACITY 的本轮来源、对象范围和原账摘要见下方实物覆盖。
原 Inspector 已于 2026-12-05 18:31:00 清迈时间从私仓取回首版 Markdown 与 JSON，各自的 Git blob、字节数及 SHA-256 均与交件相符。[首版交件](https://github.com/osszhaoke/PTDS-Rust/pull/11#issuecomment-7437107817)
全历史工程资产的唯一件分母仍待逐族对齐。234 个 App 根、27 项工作方向、27 条净变更路径和 26 行来源分别计量，不计算全局迁移率。

## 收尾交件与独审范围

原 Auditor 对 `7466c18bf3794a6e33c2908a8835bc076c551688` 的裁决为 **PARTIAL**。原 Auditor 从固定提交取回三件并核对摘要，三件取回 PASS；整体 PARTIAL。原裁决列出全历史分母、七族及现场快照、历史缺件、30016 许可、当前导航与新 Mac 平台验证六项。后到交件按下列范围分别登记。 原件 `AUDITOR_R04_CLOUD_CLOSURE_7466c18b.json`，SHA-256 `b6bfbcaa33d4cb53d4a0a81c0ca61e5ca5990c6a31f3c7ab4e71fedbcbc972ed`。

Operations 已将本页七族派生逐项对照原账两份镜像。15 个人工候选、214 个暂留、2 个现役、1 个回退、2 个已不存在，均绑定 18:04:17 实物快照。[Operations 原回执](https://github.com/osszhaoke/PTDS-Rust/pull/11#issuecomment-7439122401)

C03 原始 SOURCE_MEMBERS.json 共 70,691 B，SHA-256 `9dfca14524b9aa547f49f798633f43ada29623ef15d3fe978e5318280f1fcdc9`。CW01 从干净私仓克隆读取 `c6b0daab3d538f6722a761429e2d164445282aaf`，按原相对路径逐件核对 418 个成员的长度、正文 SHA-256 和 Git 模式，共 4,983,820 B。这个范围仅证明源码可恢复。[C03 原清单](https://github.com/osszhaoke/PTDS-Rust/blob/90286b86c22fffba3e61528727c1396a0ad86933/cloud-authority/2026-12-05/local-closure/C03-SOURCE_MEMBERS.json) · [准确源码提交](https://github.com/osszhaoke/PTDS-Rust/commit/c6b0daab3d538f6722a761429e2d164445282aaf)

0272 的 12 行、C02 的 3 行，以及 0263.3 reports.rs 和 0264 recovery.rs 合计 17 行、15 个不同历史摘要。16 个获准版本路径已存入私仓，共 14 个不同正文、286,555 B。CW01 逐件复算，原 Auditor 独立重开裁决为 **PASS_PRIVATE_HISTORY_READBACK**，核验件 SHA-256 `87a89264dc00806f503a6d2c886eeda3c4edd063a2643b6e49edebf7addf6872`。0272 有 11/12 行已归档，另 1 个 3516 B 夹具仅保留元数据；C02 三行和两件旧报告/恢复源码均已归档。30016 ZIP 保持 HOLD，传输 0 B。[版本、消费者及例外](https://github.com/osszhaoke/PTDS-Rust/blob/90286b86c22fffba3e61528727c1396a0ad86933/cloud-authority/2026-12-05/local-closure/index.json) · [逐件正文映射](https://github.com/osszhaoke/PTDS-Rust/blob/f0c02a8b5f066d9baa514bd98c91539a4340696e/cloud-authority/2026-12-05/local-closure/source-history/mapping.json) · [Local 具名交件](https://github.com/osszhaoke/PTDS-Rust/pull/11#issuecomment-7439192647)

[18:52 原综合视图](https://github.com/osszhaoke/PTDS-Rust/blob/7466c18bf3794a6e33c2908a8835bc076c551688/cloud-authority/2026-12-05/assets-repro.md) · [收尾交接与后续具名结论](https://github.com/osszhaoke/PTDS-Rust/pull/11)

## 现行版本与可复现边界


| 版本或成果 | 准确来源 | 已证范围 |
| --- | --- | --- |
| 已签 macOS 30017 | `aab4e4d75cc4ed5fdf6c3332772120f204aab2e2` | 草稿 Release 468379126、asset 829136165，43,168,878 B。[签名包记录](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/release-asset.json) |
| 已验 Linux 核心 | `e2ed27c7e272e77e5e8c3fc4bed2609ba0c0eb68` | Rust/Cargo 1.99.1，空依赖目录恢复后离线运行。22 条命令符合预期，W1 十二阶段，异钥恢复 1/1。原 Auditor 回读证据。[原独审范围](https://github.com/osszhaoke/PTDS-Rust/blob/695fe15221784322bf14ad9794f879b0780d753b/cloud-authority/2026-12-05/handoff-after-pr9.json) |
| 现行候选 | `6c9c3a3a2c1308838f227267553da109beca9653` | 与已签源码相差 14 个可达提交、27 条净路径。Linux 已验点之后只改六份文档。PR9、10、11 已合入；当前源码的新 Mac 签名包待实机。 |
| 历史导出 aeb / c1df | 各 457 个成员，分别以自己的 manifest 和 recover.py 复原 | 两份 tar 摘要分别记录。[aeb 原索引](https://github.com/osszhaoke/PTDS-Rust/blob/e2bd38fa9ef468147bcaabddb85b85e03799ba4a/source-export/aeb546f70522/index.json) · [c1df 原索引](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/source-export/c1df2baf9dbb/index.json) |
| 0263/0264 指定 OCR 正文 | cc15171b 归档 12 件共 144,794 B，0264 report_page.m 复用原 Git 对象 | 13/13 已有受管正文。原 Auditor 对 12 件远端复开通过，旧整版构建 NOT_RUN。[准确归档及裁决](https://github.com/osszhaoke/PTDS-Rust/blob/bb2e00e12f3c30a1422982ab02f18673af7624fe/cloud-authority/2026-12-05/index.json) |

30017 的历史 Mac 合成观察器达成 12/12 阶段，正确密钥重开、错钥及无钥拒绝按原运行回执核对。另一次具名普通启动记录 1 次启动、窗口数 0、原因 UNKNOWN。两项分别保留日期、原件指纹与独审范围。当前候选的新 Mac 成品仍待单独验证。

## 平台验证和最小保留


| 平台与提交 | 实测状态 | 范围及剩余动作 |
| --- | --- | --- |
| Linux x86_64 核心/Store `e2ed27c7e272` | PASS（作者）；原 Auditor 回读证据 | 22 条命令、W1 十二阶段、异钥恢复 1/1；正确钥与独立合成空间执行。 日常核心可从云端锁记录恢复。目录、包号或平台改变后按当前任务重验。 [固定证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/commands.json) |
| Linux x86_64 桌面/工程 OCR `c1df2baf9dbb` | 工程 OCR 已验；默认桌面单测 17/19 | 工程图像 3/3、普通提交图像 0/3；两个失败分别指向医学预览资源摘要和签名配置夹具。 有对应准确资源与获准合成配置后复测这两项。部署或产品验收另核。 [固定证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| macOS arm64 `aab4e4d75cc4` | 30017 已签包可取；当前新包 NOT_RUN | 30017 冷种子可由草稿 Release 取回。历史 W1 与普通首开记录分别保留。 最小本机区保留 SDK/WebKit/Vision、获准签名身份、隔离工作目录与实机。由 Local 在两次稳定的 20 GiB 缓冲及阶段预算下从固定 Git/ZIP 出包，再验首次打开、保存、重开、输出。 [固定证据](https://github.com/osszhaoke/PTDS-Rust/blob/6c9c3a3a2c1308838f227267553da109beca9653/docs/handoff/cloud-recovery.md) |
| Windows `6c9c3a3a2c13` | NOT_RUN | 原版本图中没有该候选的 Windows 构建或实机回执。 若启用该目标，使用获准 Windows 执行区核对目标工具链、构建及干净安装，按同一 commit 记录合成保存/重开与输出。 [固定证据](https://github.com/osszhaoke/PTDS-Rust/blob/6c9c3a3a2c1308838f227267553da109beca9653/docs/handoff/CW01-STOCK-ARCHITECTURE.md) |
| Android `6c9c3a3a2c13` | NOT_RUN | 原版本图中没有该候选的 Android 构建或实机回执。 若启用该目标，由平台方绑定实际 ABI、SDK/NDK 和获准测试设备，核 APK 安装、空间重开和输出。 [固定证据](https://github.com/osszhaoke/PTDS-Rust/blob/6c9c3a3a2c1308838f227267553da109beca9653/docs/handoff/CW01-STOCK-ARCHITECTURE.md) |


## 工程资产和本地消费者

下表计量 17 个具名用途组。同一工程中不同用途可引用同一实物。远端同体 7 组、精简替代 2 组、可再生 2 组、仅定位 3 组、未覆盖 1 组、明确例外 2 组。

| 版本或用途 | 线上状态 | 必要输入与复现证据 | 剩余消费者、解除条件与责任方 |
| --- | --- | --- | --- |
| 0.3.0-preview.1 / 6c9c3a3a | 远端同体 | 受管 Git 对象、九个现役 crate、工程契约和冻结输入。 准确 tree 可检出。与 e2ed27c7 相差六个文档路径。新候选签名及端到端产品验收待验。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/6c9c3a3a2c1308838f227267553da109beca9653/docs/handoff/cloud-recovery.md) | CW01 日常研发，Local 平台出包。 平台用例和新成品按准确提交另证。 CW01 / Local / Auditor |
| 0.3.0-preview.1 / Build 30017 | 远端同体 | 已签 aab4e4d75cc4ed5fdf6c3332772120f204aab2e2；私有草稿 Release 468379126 的资产 829136165。 43,168,878 B 签名 ZIP，SHA-256 2c280746e88e6ccbebbd313157814bb275a7debd1ed9f7b0fd185e76bcf0ccfc。相同包已取回。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/release-asset.json) | 日常 Mac 与普通打包冷种子。 当前成品持续保管。后继成品须有单独的原生构建与签发回执。 Local Rust / Operations |
| 0.3.0-preview.1 / PR9 | 精简替代 | 复用 30017 ZIP 中签名连接配置 1,205 B 与合成 PDF 9,988 B，固定 mac-seed-30017-members.json 共 384 B。 旧 warm 另需 743/743/225 项目标索引和五件冷输入。 普通构建入口验证两件及源包。五件历史 warm 需不同清单，原独审 WARM_REFERENCE_MISMATCH。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/mac-members.json) | 普通 Mac 构建已可离开 C03 旧 App 的固定展开路径。 用新提交实际出包并建立其 warm 对照，再复演 warm。 Local Rust / Auditor |
| e2ed27c7 / Linux 核心 | 可再生 | Cargo.lock、官方原包校验和、已验 Rust/Cargo 1.99.1、C/C++ 链接器。 空 Cargo home 取回 98 个公开包 23,869,855 B。隔离、离线核心 22 条命令、W1 十二阶段和异钥恢复 1/1。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/core-registry.json) | 云端核心及合成测试。 保留锁和可信取回配方。其他平台需分别核对依赖图。 CW01 |
| 0.3.0-preview.1 / WebView | 可再生 | TypeScript 5.9.3、npm 锁 integrity、官方原包及受管前端源码。 编译器包 4,377,468 B。源与配方可取，Mac GUI 由平台验证。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/public-tools.json) | CW01 前端工程与 Local WebView。 按锁重新生成产物，确认所选提交及平台。 CW01 / Local |
| aeb546f7052262a96066c65ddcb728e0a9063718 | 远端同体 | 该版 457 项清单、同提交 recover.py、准确源码树。 完整导出可恢复。tar SHA-256 82cb1253864c3bcdb861b14abff753876fce2881f4110d99cfd56cfa15a4fb85，原包已有独审。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/e2bd38fa9ef468147bcaabddb85b85e03799ba4a/source-export/aeb546f70522/index.json) | 历史工程与独审。 按此版固定索引复原，复用原回执。 CW01 / Auditor |
| c1df2baf9dbbe8dba489c3c95b4b45f103b75474 | 远端同体 | 该版 457 项清单、同提交 recover.py、准确源码树。 CW01 已复得 tar SHA-256 111c600c1753b67eb344c5b6748adf04277ed69236f769f7fec5db5213064038。Directory 独立核过清单。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/source-export/c1df2baf9dbb/index.json) | 历史工程与独审。 使用 c1df 对应清单；保留该版独审范围。 CW01 / Auditor |
| 0.2.63 build263.3 / 0.2.64 | 远端同体 | 12 件固定归档 144,794 B，0264 report_page.m 另复用既存 4,978 B。 13/13 选定正文可恢复。原独审 PASS_PRIVATE_ARCHIVE_12_OF_12 仅覆盖该归档。旧版整套构建 NOT_RUN。 本次另外两件旧报告/恢复特征源码已有独立的私仓取回回执。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/bb2e00e12f3c30a1422982ab02f18673af7624fe/cloud-authority/2026-12-05/index.json) | 历史版本复演；当前 Linux/Mac OCR 各有独立路径。 历史全版另核输入，原 303/305 项冷归档继续由 Ops 保管。 Local / Operations / Auditor |
| 0.3.0-preview.1 / aeb、c1df | 远端同体 | 受管源码、合成像素和工程配方；Linux 为 Tesseract/英语数据与 GTK/WebKit，Mac 为系统 Vision。 aeb 工程 Chromium + 适配 IPC；c1df 普通版构建、工程版 GTK/WebKit 3/3 张图，普通版送图 0/3，Store 0 写入。桌面单测 17/19。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/ee211b91a93052c9ebfe6bad124290a07ac27625/engineering/ocr/aeb546f70522/index.json) | Linux 工程预览；Local 单独验新签名 Mac 及首次打开。 两项原失败和 Mac 平台用例按各自范围记录。OCR-8 STOP_ATTACH_NO_REPLAY。 CW01 / Local / Auditor |
| 旧任务与发布事实 | 仅定位 | 原批准、签发及精确恢复锚点；当前已发布的精简治理导航。 当前导航可读。仅留原 Mac/TSF 相对引用的历史正文尚不能从云端恢复。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/6c9c3a3a2c1308838f227267553da109beca9653/docs/handoff/CW01-STOCK-ARCHITECTURE.md) | 重放批准边界或历史签发的原执行方。 由 Directory/Local 提供必要原文或可验证精简替代及摘要；由原 Auditor 核范围。 Directory / Local / Auditor |
| D-070/2918 · 0.2.72 build272 candidate01 / 414项 | 仅定位 | 准确冻件与实际供体—受益映射；原 Git HEAD UNKNOWN。 18 时限定搜索 402/414。12 个待定位项中，11 个历史正文已有私仓版本路径及独审，剩余 3516 B 夹具仅保留元数据。单向供体与原路径消费者按 Operations 原账办理。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/90286b86c22fffba3e61528727c1396a0ad86933/cloud-authority/2026-12-05/local-closure/index.json) | 旧平台打包和历史回退中的实际供体。 使用具名索引核独有正文和供体映射，保留未解除的旧消费者。 Local / Operations / Directory |
| R04 C01/C02/C03 | 仅定位 | 冻结源码清单、C01/C03 历史重链接、目标索引与原生属性。 C03 原清单以及同一私仓提交的 418 个源成员均可按原路径、长度、SHA-256 与 Git 模式取回。原 C02 三个定位缺口已归档；历史库重链接、原位属性及旧整版构建待验。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/90286b86c22fffba3e61528727c1396a0ad86933/cloud-authority/2026-12-05/local-closure/C03-SOURCE_MEMBERS.json) | 旧 warm/原位恢复及故障复演。 原角色给具名数据流、必要属性与可复现配方，普通冷种子已可独立使用。 Local / Operations / Auditor |
| Build 30016 / APP-160 | 未覆盖 | 319,049,218 B，SHA-256 f1a1a08a1345c629916a322539b8dcd1180703a14ddd1f20cdab37c3efcf1609；原址与 TSF 精确 ZIP。 归档传输 0 B。第三方包分发、fixture 来源及随包材料的处置待证；旧回退保留。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/bb2e00e12f3c30a1422982ab02f18673af7624fe/cloud-authority/2026-12-05/index.json) | 30017 人工回退，APP-160 原址。 Local 核准确包的再分发、notices 与夹具来源，Auditor 对匹配项裁定；APP160 和原 TSF 回退保管继续。 Local / Operations / Auditor |
| 6c9c3a3a 后继 Mac 签名包 | 明确例外 | Mac SDK、WebKit、Vision、获准签名身份与隔离合成工作区。 平台签名、普通 GUI 首开及新包实机验收待验。云端继续做源码、Linux 和合成验证。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/695fe15221784322bf14ad9794f879b0780d753b/cloud-authority/2026-12-05/handoff-after-pr9.json) | Local 受管 Mac 的签名与实机 GUI。 稳定 20 GiB 加任务预算后，从云端固定提交和 30017 种子实际出包；密钥保持本机。 Local Rust / Auditor |
| Terminology R03 · 26模块 | 精简替代 | 专项公共契约、治理映射、分集源码与许可证；专业采纳保留原批准路线。 记录 36 项术语/契约合成通过；原 97 例 DO_NOT_ACCEPT 和专业采纳 0 继续保留。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/c26b2ba54b2c8deb2eb841dfaccf5ac0c8d6699f/cloud-authority/2026-12-05/local-version-release-view.json) | 术语专项、核心只读展示、人工批准。 26 模块职责和专业结论分别由专项及原 Auditor 核对。 原术语 Writer / Local / Auditor |
| R04 云端权威原决议 / 工程契约 | 远端同体 | Owner 增补原文、当前任务角色及工程契约。既有迁移基线 c6b0daab 指向独立的新 Git 线，旧 Git HEAD UNKNOWN。 从固定 Git 提交可取回原决议全文、当前契约，以及含 418 件 C03 manifest 与 freeze 摘要的版本锚点。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/6c9c3a3a2c1308838f227267553da109beca9653/docs/governance/OWNER_CLOUD_AUTHORITY_22H_ADDENDUM_20261205.md) | CW01 日常接任；Local/Directory 仍保管原始旧票。 具体旧批准/签发仍需原票，可有效精简者由原角色按实际许可交接。 CW01 / Directory / Local |
| C03 源许可、旧 OCR 分发与后继平台 | 明确例外 | 原工作区的完整 LOINC 2.83、UCUM 2.2 原件、旧 OCR 模型及必要分发/原生库 notices 按原许可保管。 云端有已准入的表、来源、许可及历史 worker 摘要。公开/内部进一步传输按具体输入另核。Windows/Android 无本轮平台运行回执。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/6c9c3a3a2c1308838f227267553da109beca9653/inputs/version-anchor.json) | 旧版精确复演、模型分发与新平台执行。 Local 给仍有消费者的最小件及许可，Auditor 按该版裁决。公开依赖按锁取回。 Local / 原专项保管人 / Auditor |


## 按原版本行对照

Local 以 82 个可达提交和原冻结路径比对 23 条清单引用。CW01 另从干净私仓对象库读到 83 个可达提交，核对 52 次现行特征引用、31 个不同正文。原账特征摘要有 9 次与现行正文不同，旧摘要和可取回位置逐项保留。计入本次私仓正文归档后，52 次引用中有历史摘要的逐体结果为 21 次可取回、18 次未定位；另有 13 次没有历史摘要。
将有历史 SHA-256 的引用去重，得到 34 个准确旧正文，其中 17 个有远端取回位置，17 个尚未按这些摘要定位。机器视图把每个摘要连回原版本、路径和全部出现行。
按每次历史特征引用与现行候选比较，有 12 次正文相同、27 次正文不同、13 次缺历史摘要。该比较与上文旧登记特征的 9 次差异使用不同字段。
下表的已定位数沿用 Local 冻结清单搜索口径；各版有重叠成员。原验证栏取自原版回执，15 行原场景为 NOT_RUN。

| 行 / 版本 | 历史处置 | 已定位／原清单成员 | 原场景或原验证范围 |
| --- | --- | --- | --- |
| 1 · 0.2.59 WHOOP 回流 | 差量并入 | 199/278 | WHOOP v2 4 项解析及分页合成用例通过；授权与真实回流待验。 |
| 2 · 0.2.60 设备显示 | 差量并入 | 206/280 | NOT_RUN |
| 3 · 0.2.61 设备清单与 Garmin | 差量并入 | 209/284 | NOT_RUN |
| 4 · 0.2.62 设备维护 | 已继承 | 212/285 | NOT_RUN |
| 5 · 0.2.63 build263.2 地区与路由 | 差量并入 | 215/290 | NOT_RUN |
| 6 · 0.2.63 build263.3 OCR | 差量并入 | 231/303 | PARTIAL_LINUX_IMAGE_OCR_SIGNED_MAC_R02_NOT_RUN |
| 7 · 0.2.64 OCR 与迁移 | 已继承 | 233/305 | PARTIAL_SIGNED_NEW_ID_PAGE1_AND_PAGE7_AND_SYNTHETIC_RESTORE |
| 8 · 0.2.65 Garmin 中国个人路径 | 差量并入 | 232/312 | NOT_RUN |
| 9 · 0.2.66 设备统一体验 | 差量并入 | 232/316 | NOT_RUN |
| 10 · 0.2.67 来源字典 | 差量并入 | 232/318 | PARTIAL_COMPONENT_VERIFIED_SIGNED_GUI_CAPACITY_HOLD |
| 11 · 0.2.67 build267.2 时间定义 | 差量并入 | 232/318 | Linux 与 Mac 测试构建分别完成 W1 的 12 个合成阶段。Mac 另核 UTC 排序、时间角色、跨日和缺失时区。四个恢复指标逐项定义与签名 GUI 日历待验。 |
| 12 · 0.2.68 分支一 Eight Sleep 数据域 | 差量并入 | 241/330 | Eight Sleep 三项侧别与数据粒度合成用例通过；实际账户接入待验。 |
| 13 · 0.2.68 分支二 显示与接入 | 已继承 | 250/330 | NOT_RUN |
| 14 · 0.2.68 分支三 报告显示 | 已继承 | 258/341 | 同一合成保存号的签名界面在中英两种语言均显示文件来源、保存时间标签、同一完整保存号及已核报告行。两次点按定位原行后均显示第 7 页图像，切回英文仍为同号，应用正常退出。 |
| 15 · 0.2.69 候选一 账号入口 | 差量并入 | 260/341 | NOT_RUN |
| 16 · 0.2.69 候选2 个人节点 | 差量并入 | 283/351 | NOT_RUN |
| 17 · 0.2.69 候选3 个人节点 | 差量并入 | 283/351 | NOT_RUN |
| 18 · 0.2.69 候选4 个人节点 | 差量并入 | 283/351 | NOT_RUN |
| 19 · 0.2.70 联合验收 | 已继承 | 337/399 | PARTIAL_SIGNED_SAMPLE_CSV_STORE_REOPEN_EXPORT |
| 20 · 0.2.71 升级、空间选择、兼容和术语 | 差量并入 | 357/408 | 同提交 Mac 合成库以正确密钥重开后读回原保存，错钥及无钥均拒绝。空间选择与升级界面待验。 |
| 21 · 0.2.72 build272 / R04 C01 | 已继承 | 402/414 | NOT_RUN |
| 22 · R04 C01 云切点 | 差量并入 | 未绑定整版清单 | NOT_RUN |
| 23 · R04 C02 条件守卫 | 差量并入 | 415/418 | NOT_RUN |
| 24 · R04 C03 报告 AST 暂停 | 已继承 | 418/418 | NOT_RUN |
| 25 · OCR unified candidate01 | 差量并入 | 未绑定整版清单 | PARTIAL_LINUX_IMAGE_OCR_SIGNED_MAC_R02_NOT_RUN |
| 26 · Terminology R03 26 模块 | 差量并入 | 未绑定整版清单 | 术语规范化与契约的 36 项合成用例通过；全 26 模块复核与专业批准仍分别登记。 |


## 旧账正文与现行差量的取回

原账点名的历史回执按 SHA-256 去重共 66 份。原件状态为 ORIGINAL_LOCATOR_ONLY 66。Local 导出保留各行可核的事实摘要及指纹。原版本表的 23 条冻结清单引用按路径和 SHA-256 均归并为 22 份不同 SOURCE_MEMBERS 正文，18 时原检查范围命中 0/22。计入本轮具名交付的 C03 原清单后，现可按原 SHA-256 取回 1/22 份。
来源行 10, 11 共用 `source-dictionary-0267-r01/handoff/candidate03/SOURCE_MEMBERS.json`，有 318 项，SHA-256 `87266dc2c648618b7cefe3f25648bdcd7bc6e2903a3bf0d648755bfe983ddbf8`。两行均保留各自的版本职责。
旧账与候选不同的 9 次特征引用归并为 5 个旧正文。已从新检出的私仓按旧指纹逐一取回，取回命令可用 git show 后核 SHA-256。

| 来源行 | 旧正文路径 | 旧字节 | 准确 Git blob / 可取回对象 |
| --- | --- | --- | --- |
| 6, 14, 25 | crates/ptds-desktop/src/commands/reports.rs | 18101 | [133c77b76ff7292f8c3ed218767004cef5390792](https://github.com/osszhaoke/PTDS-Rust/blob/070ce9f3b227dff39ff20fe0b117534ab885519d/crates/ptds-desktop/src/commands/reports.rs) |
| 19 | crates/ptds-desktop/src/joint.rs | 4331 | [caf3412c19c88b4e4e43d01b921514053a113ab9](https://github.com/osszhaoke/PTDS-Rust/blob/070ce9f3b227dff39ff20fe0b117534ab885519d/crates/ptds-desktop/src/joint.rs) |
| 19, 21 | desktop/src/joint_acceptance.ts | 6682 | [907939b0cd6a7a0c03a21c7376053f7ac5e9c9c3](https://github.com/osszhaoke/PTDS-Rust/blob/070ce9f3b227dff39ff20fe0b117534ab885519d/desktop/src/joint_acceptance.ts) |
| 21, 22 | crates/ptds-desktop/src/main.rs | 10284 | [ae0736ca3b13e03066ca92e014da9b6164bd6185](https://github.com/osszhaoke/PTDS-Rust/blob/070ce9f3b227dff39ff20fe0b117534ab885519d/crates/ptds-desktop/src/main.rs) |
| 22 | crates/ptds-sqlite/src/scope.rs | 7769 | [453bea4e64396fa004c466d43fb1c5120e5c4073](https://github.com/osszhaoke/PTDS-Rust/blob/070ce9f3b227dff39ff20fe0b117534ab885519d/crates/ptds-sqlite/src/scope.rs) |


## 30017 至现行候选的净差量

14 个提交逐一核对父提交、tree 与第一父节点路径差异。27 条净路径按主用途为功能与界面 10、平台与构建输入 8、文档与治理 9。每行均已重算候选正文摘要。

| 提交 | 相对第一父提交的路径数 | 主用途 | 验证口径 |
| --- | --- | --- | --- |
| [3d50099032f3](https://github.com/osszhaoke/PTDS-Rust/commit/3d50099032f35622196a3f0100fd79d226e984d0) | 16 | 功能与界面、平台与构建输入、文档与治理 | 提交和路径已核；具体行为沿对应源码与证据提交核读。 |
| [373c546456a3](https://github.com/osszhaoke/PTDS-Rust/commit/373c546456a3cad22138e8320d02d4cfdd2383ec) | 16 | 功能与界面、平台与构建输入、文档与治理 | 提交和路径已核；具体行为沿对应源码与证据提交核读。 |
| [7e3fc92477a5](https://github.com/osszhaoke/PTDS-Rust/commit/7e3fc92477a52f1ed0ac3bac0456ebb5dccc7ae5) | 1 | 平台与构建输入 | 提交和路径已核；具体行为沿对应源码与证据提交核读。 |
| [06e0807049f4](https://github.com/osszhaoke/PTDS-Rust/commit/06e0807049f42c02659266eb74af4f75b0f1aa8b) | 1 | 平台与构建输入 | 提交和路径已核；具体行为沿对应源码与证据提交核读。 |
| [ac436b4c07a1](https://github.com/osszhaoke/PTDS-Rust/commit/ac436b4c07a129de4d40e4460b192517d3821709) | 2 | 平台与构建输入 | 提交和路径已核；具体行为沿对应源码与证据提交核读。 |
| [6d20cbbc4675](https://github.com/osszhaoke/PTDS-Rust/commit/6d20cbbc4675251fa70a070558e437cf3d1b04c5) | 2 | 平台与构建输入 | 提交和路径已核；具体行为沿对应源码与证据提交核读。 |
| [aeb546f70522](https://github.com/osszhaoke/PTDS-Rust/commit/aeb546f7052262a96066c65ddcb728e0a9063718) | 2 | 平台与构建输入 | 457 项源码导出取回并经独审；Linux 工程 OCR 链 |
| [ff689e11cea4](https://github.com/osszhaoke/PTDS-Rust/commit/ff689e11cea431b3414a3738c6b98454e4cfc03a) | 2 | 功能与界面、平台与构建输入 | 提交和路径已核；具体行为沿对应源码与证据提交核读。 |
| [c1df2baf9dbb](https://github.com/osszhaoke/PTDS-Rust/commit/c1df2baf9dbbe8dba489c3c95b4b45f103b75474) | 2 | 功能与界面、平台与构建输入 | Linux 桌面构建与原生工程窗口、17/19 单测 |
| [c49e15544816](https://github.com/osszhaoke/PTDS-Rust/commit/c49e155448162112ff195d528ae91814e3b5687b) | 3 | 平台与构建输入、文档与治理 | 提交和路径已核；具体行为沿对应源码与证据提交核读。 |
| [e2ed27c7e272](https://github.com/osszhaoke/PTDS-Rust/commit/e2ed27c7e272e77e5e8c3fc4bed2609ba0c0eb68) | 3 | 平台与构建输入、文档与治理 | 冷建核心、W1、异钥恢复；原 Auditor 回读证据 |
| [37db5ecc2b3f](https://github.com/osszhaoke/PTDS-Rust/commit/37db5ecc2b3ff83de55859204bcbe7fdb9ffc3f8) | 6 | 文档与治理 | 提交和路径已核；具体行为沿对应源码与证据提交核读。 |
| [45223c46fa20](https://github.com/osszhaoke/PTDS-Rust/commit/45223c46fa20f741ce7f6f9c923289ceade73f7c) | 1 | 文档与治理 | 提交和路径已核；具体行为沿对应源码与证据提交核读。 |
| [6c9c3a3a2c13](https://github.com/osszhaoke/PTDS-Rust/commit/6c9c3a3a2c1308838f227267553da109beca9653) | 6 | 文档与治理 | Directory 的现行导航及导出清单回读 |

逐路径列出相对三个实测点的正文关系。aeb 为 Chromium 工程链，c1df 为 Linux 原生工程窗口，e2ed 为 Linux 核心与 W1。正文相同能绑定版本，实际覆盖的行为限于最后一栏的用例。

| 路径 | 用途 | aeb / c1df / e2ed 正文 | 实际验证或剩余边界 |
| --- | --- | --- | --- |
| `AGENTS.md` | 文档与治理 | 异 / 异 / 异 | 导航或治理正文已核。Directory 对两份历史清单及已具名入口有单独回读。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/49cf301a4ff78ed9a004af08ca3e6f2ee5fa24f4/cloud-authority/2026-12-05/directory-merged-navigation.json) |
| `README.md` | 文档与治理 | 异 / 异 / 异 | 导航或治理正文已核。Directory 对两份历史清单及已具名入口有单独回读。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/49cf301a4ff78ed9a004af08ca3e6f2ee5fa24f4/cloud-authority/2026-12-05/directory-merged-navigation.json) |
| `THIRD_PARTY_NOTICES.md` | 文档与治理 | 同 / 同 / 同 | 已核文档正文与前版差量。许可索引和操作说明分别保留原权利及平台执行边界。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/6c9c3a3a2c1308838f227267553da109beca9653/docs/handoff/cloud-recovery.md) |
| `crates/ptds-desktop/build.rs` | 平台与构建输入 | 同 / 同 / 同 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `crates/ptds-desktop/src/commands.rs` | 功能与界面 | 异 / 同 / 同 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `crates/ptds-desktop/src/commands/ocr_preview.rs` | 功能与界面 | 同 / 同 / 同 | 旧 aeb 工程链和 c1df Linux 工程版原生窗口覆盖实际像素、空页与预览。普通版提交图像 0/3，工程版 3/3，Store 新写 0；新签 Mac 未验。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/ee211b91a93052c9ebfe6bad124290a07ac27625/engineering/ocr/aeb546f70522/index.json) |
| `crates/ptds-desktop/src/commands/report_page.m` | 平台与构建输入 | 同 / 同 / 同 | Mac Vision 源码可取。此桥的新 arm64 签名包、首次打开和像素结果待平台执行。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `crates/ptds-desktop/src/commands/reports.rs` | 功能与界面 | 同 / 同 / 同 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `crates/ptds-desktop/src/main.rs` | 功能与界面 | 同 / 同 / 同 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `crates/ptds-desktop/src/platform.rs` | 平台与构建输入 | 异 / 同 / 同 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `crates/ptds-desktop/src/report_ocr.rs` | 功能与界面 | 同 / 同 / 同 | 旧 aeb 工程链和 c1df Linux 工程版原生窗口覆盖实际像素、空页与预览。普通版提交图像 0/3，工程版 3/3，Store 新写 0；新签 Mac 未验。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/ee211b91a93052c9ebfe6bad124290a07ac27625/engineering/ocr/aeb546f70522/index.json) |
| `crates/ptds-desktop/src/report_ocr_linux.rs` | 平台与构建输入 | 同 / 同 / 同 | 旧 aeb 工程链和 c1df Linux 工程版原生窗口覆盖实际像素、空页与预览。普通版提交图像 0/3，工程版 3/3，Store 新写 0；新签 Mac 未验。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/ee211b91a93052c9ebfe6bad124290a07ac27625/engineering/ocr/aeb546f70522/index.json) |
| `desktop/src/catalog_common.ts` | 功能与界面 | 同 / 同 / 同 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `desktop/src/experimental_report.ts` | 功能与界面 | 同 / 同 / 同 | 旧 aeb 工程链和 c1df Linux 工程版原生窗口覆盖实际像素、空页与预览。普通版提交图像 0/3，工程版 3/3，Store 新写 0；新签 Mac 未验。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/ee211b91a93052c9ebfe6bad124290a07ac27625/engineering/ocr/aeb546f70522/index.json) |
| `desktop/src/report_view.ts` | 功能与界面 | 同 / 同 / 同 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `desktop/src/sources_ui.ts` | 功能与界面 | 同 / 同 / 同 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `desktop/src/styles.css` | 功能与界面 | 同 / 同 / 同 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `docs/governance/LEGACY_INHERITANCE.md` | 文档与治理 | 异 / 异 / 异 | 导航或治理正文已核。Directory 对两份历史清单及已具名入口有单独回读。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/49cf301a4ff78ed9a004af08ca3e6f2ee5fa24f4/cloud-authority/2026-12-05/directory-merged-navigation.json) |
| `docs/governance/OWNER_CLOUD_AUTHORITY_22H_ADDENDUM_20261205.md` | 文档与治理 | 无 / 无 / 无 | 导航或治理正文已核。Directory 对两份历史清单及已具名入口有单独回读。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/49cf301a4ff78ed9a004af08ca3e6f2ee5fa24f4/cloud-authority/2026-12-05/directory-merged-navigation.json) |
| `docs/handoff/CW01-STOCK-ARCHITECTURE.md` | 文档与治理 | 无 / 无 / 无 | 导航或治理正文已核。Directory 对两份历史清单及已具名入口有单独回读。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/49cf301a4ff78ed9a004af08ca3e6f2ee5fa24f4/cloud-authority/2026-12-05/directory-merged-navigation.json) |
| `docs/handoff/cloud-recovery.md` | 文档与治理 | 无 / 无 / 无 | 导航或治理正文已核。Directory 对两份历史清单及已具名入口有单独回读。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/49cf301a4ff78ed9a004af08ca3e6f2ee5fa24f4/cloud-authority/2026-12-05/directory-merged-navigation.json) |
| `docs/handoff/experimental-ocr-mac-r02.json` | 平台与构建输入 | 同 / 同 / 同 | 已核打包契约、30017 源包及两件冷种子。新 warm 引用及签名整包仍待 Mac。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/mac-members.json) |
| `docs/handoff/mac-seed-30017-members.json` | 平台与构建输入 | 无 / 无 / 同 | 已核打包契约、30017 源包及两件冷种子。新 warm 引用及签名整包仍待 Mac。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/mac-members.json) |
| `docs/handoff/mac-seed-30017.md` | 文档与治理 | 无 / 无 / 同 | 已核打包契约、30017 源包及两件冷种子。新 warm 引用及签名整包仍待 Mac。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/mac-members.json) |
| `docs/preview-quickstart.md` | 文档与治理 | 同 / 同 / 同 | 已核文档正文与前版差量。许可索引和操作说明分别保留原权利及平台执行边界。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/6c9c3a3a2c1308838f227267553da109beca9653/docs/handoff/cloud-recovery.md) |
| `tools/build-preview-macos-30017.py` | 平台与构建输入 | 无 / 无 / 同 | 已核打包契约、30017 源包及两件冷种子。新 warm 引用及签名整包仍待 Mac。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/mac-members.json) |
| `tools/build-preview-macos.py` | 平台与构建输入 | 同 / 同 / 同 | 已核打包契约、30017 源包及两件冷种子。新 warm 引用及签名整包仍待 Mac。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/mac-members.json) |


## 按准确版本取回

从获准的私仓干净克隆读取。在隔离工作目录中设定 `dest`，将 `repo` 设为该克隆路径。旧工程原址仅按下表所列例外调用。

```sh
git clone --bare https://github.com/osszhaoke/PTDS-Rust.git ptds-history.git
repo="$PWD/ptds-history.git"
git -C "$repo" rev-parse 6c9c3a3a2c1308838f227267553da109beca9653^{tree}
git -C "$repo" show cc15171b35d8132e4eb7b55e8057cb825081e158:archive/ocr-source-history/0263/adapters/ocr/report_fields.py | sha256sum
# SHA-256 a05cb1ee1f16cc7789649f13adcb879efda71c888d7f4642ab7ee8493d139953
```

复原 457 件源码导出时，从所选索引同一提交的目录取 manifest.json 与 recover.py。两个版本分别执行索引给出的恢复和校验命令。Linux 核心从 e2ed 私仓提交、锁定公开依赖和隔离合成空间运行。[aeb 恢复命令](https://github.com/osszhaoke/PTDS-Rust/blob/e2bd38fa9ef468147bcaabddb85b85e03799ba4a/source-export/aeb546f70522/index.json) · [c1df 恢复命令](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/source-export/c1df2baf9dbb/index.json) · [Linux 与 Mac 分平台配方](https://github.com/osszhaoke/PTDS-Rust/blob/6c9c3a3a2c1308838f227267553da109beca9653/docs/handoff/cloud-recovery.md)

<details><summary>从干净私仓复核 27 条净差量及 5 个旧正文</summary>

将同一固定提交中的 assets-repro.json 下载到当前目录，再使用上面的裸克隆。CW01 在第二个私仓对象库实测输出为 `PASS 27 net paths, 5 distinct old ledger bodies`。

```sh
python3 - "$repo" assets-repro.json <<'PY'
import hashlib
import json
import subprocess
import sys
from pathlib import Path

repo = sys.argv[1]
view = json.loads(Path(sys.argv[2]).read_bytes())
def git(*args):
    return subprocess.check_output(["git", "--no-replace-objects", "-C", repo, *args])

delta = view["git_delta"]
for name in ("from", "to"):
    tree = git("rev-parse", delta[name] + "^{tree}").decode().strip()
    if tree != delta[name + "_tree"]:
        sys.exit("tree mismatch: " + name)
actual = set(git("diff", "--name-only", "-z", delta["from"], delta["to"]).split(b"\0")[:-1])
declared = {row["path"].encode() for row in delta["net_paths"]}
if actual != declared:
    sys.exit("net path set mismatch")
def verify(commit, path, blob, sha):
    spec = commit + ":" + path
    actual_oid = git("rev-parse", spec).decode().strip()
    actual_sha = hashlib.sha256(git("cat-file", "blob", spec)).hexdigest()
    if (actual_oid, actual_sha) != (blob, sha):
        sys.exit("body mismatch: " + spec)
for row in delta["net_paths"]:
    verify(delta["to"], row["path"], row["after_blob"], row["after_sha256"])
old = view["targeted_clean_verification"]["unique_older_ledger_bodies_verified"]
for row in old:
    obj = row["locator"]
    verify(obj["commit"], obj["path"], obj["git_blob"], row["recorded_sha256"])
print("PASS", len(actual), "net paths,", len(old), "distinct old ledger bodies")
PY
```

</details>

## 实物覆盖与人工交接

原 Operations 已从 7466c18b 回读取回七族派生，与原 ASSET-CAPACITY 两份镜像逐项核对。

原 ASSET-CAPACITY SHA-256 `630897bdb5cac75ed873491a7afeb6723538a68eb575672e55633f352324c3a9`。七族的必要输入、供体、消费者、解除条件及验证范围经具名确认。人工根范围沿用 18:04:17 物理快照；21:30 现场交回由 Operations 单列。

[私仓实物账的工程交件](https://github.com/osszhaoke/PTDS-Rust/pull/11#issuecomment-7439122401)

| 原 Ops 版本族 | 原物、线上替代或供体 | 实际消费者 | 解除条件及现有核验 |
| --- | --- | --- | --- |
| 0263/0264 | candidate10 / candidate04 源码归档及303/305成员表 TSF两份原tar与清单；私仓cc15171b35d8132e4eb7b55e8057cb825081e158含12件，070ce9f3复用1件 | 0270 freeze读取两份原址SOURCE_MEMBERS；OCR-8工程失败封套 | 保留固定清单；OCR-8隔离APFS恢复与原布局核验待合法挂载入口 正文已取回；历史整版构建未验证 |
| 0268 | candidate02–04分角色BUILD、plist配方、主件、属性与presign 同角色candidate13；016–020各自TSF主件；021 measure-target-before/debug/ptds-desktop | 旧工程/生产树复演，candidate04生产冻结和签前试次 | 复演前按原址恢复并核BUILD树；保留供体及回执 六根保管已独审；远端正文覆盖待核 |
| 0272 | candidate01锁定源码、registry、原生库、生成OUT、编译指纹 0272 registry为C01/C02/C03旧源码单向供体，保留16570路径映射 | 三根旧Cargo .d及复演输入，受管签发回退 | 替代供体独立取回核属性并承接49710映射后复核 本地恢复映射已核；远端逐包覆盖待核 |
| R04 C01/C02/C03 | 各根源码、锁、配方、.d/指纹，C03签发种子清单 各根保管件；C03六个固定/ABI库冷正文及路径属性 | D07/D23重链接；C03五个原位传递库；2918回退 | 保留固定库及原生搜索路径；复演前补核两份第三方固定输入 历史库冷件已核；全量远端重链接未验证 |
| 30016 | 原签名App、ZIP、属性及快速回退登记 APP160原址和TSF原ZIP | 30017人工快速回退 | 第三方再分发及fixture来源/密钥材料处置逐项核准；回退替换须独审 远端传输0，原址保留 |
| 30017 | aab4e4d75cc4ed5fdf6c3332772120f204aab2e2，签名ZIP、五件warm输入、C03签发清单 草稿Release 468379126 ZIP 2c280746e88e6ccbebbd313157814bb275a7debd1ed9f7b0fd185e76bcf0ccfc；受管TSF预热槽 | 现役Mac和平台构建，SDK/GUI/Vision/签名 | 必要输入清洁取回；新Mac包须满足20GiB守卫并绑定准确源码 已签包与远端草稿对应；6c9c源码尚无同版本签名包 |
| 现行云主线 | candidate/0.3.0-preview.1 @ 6c9c3a3a2c1308838f227267553da109beca9653 默认入口070ce9f3b227dff39ff20fe0b117534ab885519d；证据索引 bb2e00e12f3c30a1422982ab02f18673af7624fe | CW01唯一研发；Local必要Mac接口 | 逐项核14提交/27净变更的验证覆盖及平台例外 Linux e2ed27c7已有22步骤、W1十二阶段及异钥恢复；独审审阅记录 |

实物快照 2026-12-05T18:04:17.910390+07:00。原账 234 根之外，另有 42 条具名保护记录。

| 原账类别 | 根数 | 受管工程 ID |
| --- | --- | --- |
| TEMP_HOLD_WITH_REASON | 214 | 逐项原因与路径由原 Ops 保管 |
| MANUAL_READY | 15 | APP-003, APP-004, APP-005, APP-006, APP-016, APP-017, APP-018, APP-019, APP-020, APP-021, APP-049, APP-050, APP-090, APP-091, APP-097 |
| ALREADY_ABSENT | 2 | APP-100, APP-102 |
| KEEP_ROLLBACK | 1 | APP-160 |
| KEEP_CURRENT | 2 | APP-161, APP-174 |

候选根涉及 894,427,136 B，已授权执行 0，实际新增退出 0。22:00后仅限已独审核准且Ops已停写交回的精确路径；交接复核身份、保护、冷件可读、占用和冲突。

Local 的 17 行具名历史元数据及消费者已从私仓取回。 [固定交件](https://github.com/osszhaoke/PTDS-Rust/blob/90286b86c22fffba3e61528727c1396a0ad86933/cloud-authority/2026-12-05/local-closure/index.json)

获准的 16 个版本路径对应 14 个不同正文，原 Auditor 的私仓独立取回裁决为 PASS_PRIVATE_HISTORY_READBACK。 [固定交件](https://github.com/osszhaoke/PTDS-Rust/blob/f0c02a8b5f066d9baa514bd98c91539a4340696e/cloud-authority/2026-12-05/local-closure/source-history/mapping.json)

## 剩余材料和最短动作


| 事项 | 状态 | 责任人 | 缺证及下一步 |
| --- | --- | --- | --- |
| physical-denominator | 七族已由原 Ops 具名核对 | Operations | 234 个根的快照为 18:04:17。全历史唯一件分母及 21:30 原机人工交回另核。 沿 Operations 原表办具名交回；七族确认有独立的 PR #11 回执。 |
| historical-source-gaps | 16 行已归档；1 行限元数据 | Local Rust / Directory / CW01 | 0272 的 12 行中 11 行有准确归档，1 份夹具仅元数据；C02 的 3 行均有准确归档。旧库原位重链接、供体属性仍按原 Ops/Local 保管。 按准确映射取回获准正文；该夹具继续限域，其他旧库仅在具名历史复演需要时调用。 |
| 0263-0264-feature-bodies | DONE_PRIVATE_HISTORY | Local Rust / CW01 / 原 Auditor | 0263.3 reports.rs 与 0264 recovery.rs 已在专用私仓按旧 SHA-256 取回，计入 16 行版本路径。 历史整版或平台运行仍需对应输入及具名实测。 |
| mac-signing | PLATFORM_NOT_RUN | Local Rust / Auditor | 当前 6c9c 的签名 arm64 成品、普通版首开、Vision、GUI 与新 warm 回执。 20 GiB 稳定缓冲和任务预算达到后在最小 Mac 执行区核查。 |
| 30016 | HOLD | Local Rust / Operations / Auditor | 第三方打包分发权、fixture 来源与随包材料处置。 沿原票逐项核清，保留原 APP160 与 TSF 精确 ZIP，当前上传 0 B。 |
| old-scenarios | NOT_RUN | Local / CW01 / Auditor | 15 个来源行原场景未跑；旧版全套构建及平台复演未证。 按仍有独有恢复职责的版本取必要输入；优先具名合成或恢复验证。 |
| navigation-independent | PARTIAL | Directory / original Auditor | 原 Auditor 从固定提交取回三件并核对摘要，三件取回 PASS；整体 PARTIAL。原裁决列出全历史分母、七族及现场快照、历史缺件、30016 许可、当前导航与新 Mac 平台验证六项。后到交件按下列范围分别登记。 原 Directory 回读默认 README 的准确入口；原 Auditor 按本次新增材料另核。 |

21:30 复核原交回写集。原 Inspector 负责 21:55 目标晚报；22:00 为交接截止。物理路径与保管交回只取原 Ops 和 Auditor 的具名记录。
