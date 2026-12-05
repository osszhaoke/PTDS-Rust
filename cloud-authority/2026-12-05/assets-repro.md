# 存量工程资产线上覆盖、版本差量与复现

**首版 · 2026-12-05T18:19:26+07:00（清迈）**。本页从原 VERSION-COVERAGE、RELEASE-RECORD 和已收到的 ASSET-CAPACITY 数据派生。逐项 Git 身份、正文 SHA-256、原场景、剩余消费者及解除条件见同一提交的[机器可读视图](assets-repro.json)。[Local 两账固定交件](https://github.com/osszhaoke/PTDS-Rust/blob/c26b2ba54b2c8deb2eb841dfaccf5ac0c8d6699f/cloud-authority/2026-12-05/local-version-release-view.json)

截至本首版，Local 两账已从私仓完整取回。Operations 的 ASSET-CAPACITY 派生正文待交，已在原 PR #11 索取。
全历史工程资产的唯一件分母仍待逐族对齐。234 个 App 根、27 项工作方向、27 条净变更路径和 26 行来源分别计量，不计算全局迁移率。

## 现行版本与可复现边界


| 版本或成果 | 准确来源 | 已证范围 |
| --- | --- | --- |
| 已签 macOS 30017 | `aab4e4d75cc4ed5fdf6c3332772120f204aab2e2` | 草稿 Release 468379126、asset 829136165，43,168,878 B。[签名包记录](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/release-asset.json) |
| 已验 Linux 核心 | `e2ed27c7e272e77e5e8c3fc4bed2609ba0c0eb68` | Rust/Cargo 1.99.1，空依赖目录恢复后离线运行。22 条命令符合预期，W1 十二阶段，异钥恢复 1/1。原 Auditor 回读证据。[原独审范围](https://github.com/osszhaoke/PTDS-Rust/blob/695fe15221784322bf14ad9794f879b0780d753b/cloud-authority/2026-12-05/handoff-after-pr9.json) |
| 现行候选 | `6c9c3a3a2c1308838f227267553da109beca9653` | 与已签源码相差 14 个可达提交、27 条净路径。Linux 已验点之后只改六份文档。PR9、10、11 已合入；当前源码的新 Mac 签名包待实机。 |
| 历史导出 aeb / c1df | 各 457 个成员，分别以自己的 manifest 和 recover.py 复原 | 两份 tar 摘要分别记录。[aeb 原索引](https://github.com/osszhaoke/PTDS-Rust/blob/e2bd38fa9ef468147bcaabddb85b85e03799ba4a/source-export/aeb546f70522/index.json) · [c1df 原索引](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/source-export/c1df2baf9dbb/index.json) |
| 0263/0264 指定 OCR 正文 | cc15171b 归档 12 件共 144,794 B，0264 report_page.m 复用原 Git 对象 | 13/13 已有受管正文。原 Auditor 对 12 件远端复开通过，旧整版构建 NOT_RUN。[准确归档及裁决](https://github.com/osszhaoke/PTDS-Rust/blob/bb2e00e12f3c30a1422982ab02f18673af7624fe/cloud-authority/2026-12-05/index.json) |


## 工程资产和本地消费者

下表计量 15 个具名用途组。同一工程中不同用途可引用同一实物。远端同体 6 组、精简替代 2 组、可再生 2 组、仅定位 3 组、未覆盖 1 组、明确例外 1 组。

| 版本或用途 | 线上状态 | 必要输入与复现证据 | 剩余消费者、解除条件与责任方 |
| --- | --- | --- | --- |
| 0.3.0-preview.1 / 6c9c3a3a | 远端同体 | 受管 Git 对象、九个现役 crate、工程契约和冻结输入。 准确 tree 可检出。与 e2ed27c7 相差六个文档路径。新候选签名及端到端产品验收待验。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/6c9c3a3a2c1308838f227267553da109beca9653/docs/handoff/cloud-recovery.md) | CW01 日常研发，Local 平台出包。 平台用例和新成品按准确提交另证。 CW01 / Local / Auditor |
| 0.3.0-preview.1 / Build 30017 | 远端同体 | 已签 aab4e4d75cc4ed5fdf6c3332772120f204aab2e2；私有草稿 Release 468379126 的资产 829136165。 43,168,878 B 签名 ZIP，SHA-256 2c280746e88e6ccbebbd313157814bb275a7debd1ed9f7b0fd185e76bcf0ccfc。相同包已取回。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/release-asset.json) | 日常 Mac 与普通打包冷种子。 当前成品持续保管。后继成品须有单独的原生构建与签发回执。 Local Rust / Operations |
| 0.3.0-preview.1 / PR9 | 精简替代 | 复用 30017 ZIP 中签名连接配置 1,205 B 与合成 PDF 9,988 B，固定 mac-seed-30017-members.json 共 384 B。 普通构建入口验证两件及源包。五件历史 warm 需不同清单，原独审 WARM_REFERENCE_MISMATCH。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/mac-members.json) | 普通 Mac 构建已可离开 C03 旧 App 的固定展开路径。 用新提交实际出包并建立其 warm 对照，再复演 warm。 Local Rust / Auditor |
| e2ed27c7 / Linux 核心 | 可再生 | Cargo.lock、官方原包校验和、已验 Rust/Cargo 1.99.1、C/C++ 链接器。 空 Cargo home 取回 98 个公开包 23,869,855 B。隔离、离线核心 22 条命令、W1 十二阶段和异钥恢复 1/1。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/core-registry.json) | 云端核心及合成测试。 保留锁和可信取回配方。其他平台需分别核对依赖图。 CW01 |
| 0.3.0-preview.1 / WebView | 可再生 | TypeScript 5.9.3、npm 锁 integrity、官方原包及受管前端源码。 编译器包 4,377,468 B。源与配方可取，Mac GUI 由平台验证。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/public-tools.json) | CW01 前端工程与 Local WebView。 按锁重新生成产物，确认所选提交及平台。 CW01 / Local |
| aeb546f7052262a96066c65ddcb728e0a9063718 | 远端同体 | 该版 457 项清单、同提交 recover.py、准确源码树。 完整导出可恢复。tar SHA-256 82cb1253864c3bcdb861b14abff753876fce2881f4110d99cfd56cfa15a4fb85，原包已有独审。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/e2bd38fa9ef468147bcaabddb85b85e03799ba4a/source-export/aeb546f70522/index.json) | 历史工程与独审。 按此版固定索引复原，复用原回执。 CW01 / Auditor |
| c1df2baf9dbbe8dba489c3c95b4b45f103b75474 | 远端同体 | 该版 457 项清单、同提交 recover.py、准确源码树。 CW01 已复得 tar SHA-256 111c600c1753b67eb344c5b6748adf04277ed69236f769f7fec5db5213064038。Directory 独立核过清单。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/source-export/c1df2baf9dbb/index.json) | 历史工程与独审。 使用 c1df 对应清单；保留该版独审范围。 CW01 / Auditor |
| 0.2.63 build263.3 / 0.2.64 | 远端同体 | 12 件固定归档 144,794 B，0264 report_page.m 另复用既存 4,978 B。 13/13 选定正文可恢复。原独审 PASS_PRIVATE_ARCHIVE_12_OF_12 仅覆盖该归档。旧版整套构建 NOT_RUN。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/bb2e00e12f3c30a1422982ab02f18673af7624fe/cloud-authority/2026-12-05/index.json) | 历史版本复演；当前 Linux/Mac OCR 各有独立路径。 历史全版另核输入，原 303/305 项冷归档继续由 Ops 保管。 Local / Operations / Auditor |
| 0.3.0-preview.1 / aeb、c1df | 远端同体 | 受管源码、合成像素和工程配方；Linux 为 Tesseract/英语数据与 GTK/WebKit，Mac 为系统 Vision。 aeb 工程 Chromium + 适配 IPC；c1df 普通版构建、工程版 GTK/WebKit 3/3 张图，普通版送图 0/3，Store 0 写入。桌面单测 17/19。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/ee211b91a93052c9ebfe6bad124290a07ac27625/engineering/ocr/aeb546f70522/index.json) | Linux 工程预览；Local 单独验新签名 Mac 及首次打开。 两项原失败和 Mac 平台用例按各自范围记录。OCR-8 STOP_ATTACH_NO_REPLAY。 CW01 / Local / Auditor |
| 旧任务与发布事实 | 仅定位 | 原批准、签发及精确恢复锚点；当前已发布的精简治理导航。 当前导航可读。仅留原 Mac/TSF 相对引用的历史正文尚不能从云端恢复。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/6c9c3a3a2c1308838f227267553da109beca9653/docs/handoff/cloud-recovery.md) | 重放批准边界或历史签发的原执行方。 由 Directory/Local 提供必要原文或可验证精简替代及摘要；由原 Auditor 核范围。 Directory / Local / Auditor |
| D-070/2918 · 0.2.72 build272 candidate01 / 414项 | 仅定位 | 准确冻件与实际供体—受益映射；原 Git HEAD UNKNOWN。 Local 限定搜索 402/414 个正文可定位，12 个未定位。不能由 6c9c 的同路径推定全部可恢复。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/c26b2ba54b2c8deb2eb841dfaccf5ac0c8d6699f/cloud-authority/2026-12-05/local-version-release-view.json) | 旧平台打包和历史回退中的实际供体。 先查12项的准确摘要、必要消费者及现行替代，仅补获准独有件。 Local / Operations / Directory |
| R04 C01/C02/C03 | 仅定位 | 冻结源码清单、C01/C03 历史重链接、目标索引与原生属性。 Local 原清单内 C02 为 415/418，C03 为 418/418 件；同体源码不覆盖旧重链接、原生属性或全版构建。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/c26b2ba54b2c8deb2eb841dfaccf5ac0c8d6699f/cloud-authority/2026-12-05/local-version-release-view.json) | 旧 warm/原位恢复及故障复演。 原角色给具名数据流、必要属性与可复现配方，普通冷种子已可独立使用。 Local / Operations / Auditor |
| Build 30016 / APP-160 | 未覆盖 | 319,049,218 B，SHA-256 f1a1a08a1345c629916a322539b8dcd1180703a14ddd1f20cdab37c3efcf1609；原址与 TSF 精确 ZIP。 归档传输 0 B。第三方包分发、fixture 来源及随包材料的处置待证；旧回退保留。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/bb2e00e12f3c30a1422982ab02f18673af7624fe/cloud-authority/2026-12-05/index.json) | 30017 人工回退，APP-160 原址。 Local/Ops 给出包内第三方许可和 fixture 来源/密钥材料处置证据，由原 Auditor 决定整包范围。 Local / Operations / Auditor |
| 6c9c3a3a 后继 Mac 签名包 | 明确例外 | Mac SDK、WebKit、Vision、获准签名身份与隔离合成工作区。 平台签名、普通 GUI 首开及新包实机验收待验。云端继续做源码、Linux 和合成验证。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/695fe15221784322bf14ad9794f879b0780d753b/cloud-authority/2026-12-05/handoff-after-pr9.json) | Local 受管 Mac 的签名与实机 GUI。 稳定 20 GiB 加任务预算后，从云端固定提交和 30017 种子实际出包；密钥保持本机。 Local Rust / Auditor |
| Terminology R03 · 26模块 | 精简替代 | 专项公共契约、治理映射、分集源码与许可证；专业采纳保留原批准路线。 记录 36 项术语/契约合成通过；原 97 例 DO_NOT_ACCEPT 和专业采纳 0 继续保留。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/c26b2ba54b2c8deb2eb841dfaccf5ac0c8d6699f/cloud-authority/2026-12-05/local-version-release-view.json) | 术语专项、核心只读展示、人工批准。 26 模块职责和专业结论分别由专项及原 Auditor 核对。 原术语 Writer / Local / Auditor |


## 按原版本行对照

Local 以 82 个可达提交和原冻结路径比对 23 份清单。CW01 另从干净私仓对象库读到 83 个可达提交，核对 52 次现行特征引用、31 个不同正文。原账特征摘要有 9 次与现行正文不同，旧摘要和可取回位置逐项保留。52 次引用中有历史摘要的逐体结果为 16 次可取回、23 次未定位；另有 13 次没有历史摘要。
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


## 30017 至现行候选的净差量

14 个提交逐一核对父提交、tree 与第一父节点路径差异。27 条净路径按主用途为功能与界面 10、平台与构建输入 8、文档与治理 9。每行均已重算候选正文摘要。

| 路径 | 用途 | 与 e2ed 同体 | 实际验证或剩余边界 |
| --- | --- | --- | --- |
| `AGENTS.md` | 文档与治理 | 否 | 导航或治理正文已核。Directory 对两份历史清单及已具名入口有单独回读。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/49cf301a4ff78ed9a004af08ca3e6f2ee5fa24f4/cloud-authority/2026-12-05/directory-merged-navigation.json) |
| `README.md` | 文档与治理 | 否 | 导航或治理正文已核。Directory 对两份历史清单及已具名入口有单独回读。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/49cf301a4ff78ed9a004af08ca3e6f2ee5fa24f4/cloud-authority/2026-12-05/directory-merged-navigation.json) |
| `THIRD_PARTY_NOTICES.md` | 文档与治理 | 是 | 已核文档正文与前版差量。许可索引和操作说明分别保留原权利及平台执行边界。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/6c9c3a3a2c1308838f227267553da109beca9653/docs/handoff/cloud-recovery.md) |
| `crates/ptds-desktop/build.rs` | 平台与构建输入 | 是 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `crates/ptds-desktop/src/commands.rs` | 功能与界面 | 是 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `crates/ptds-desktop/src/commands/ocr_preview.rs` | 功能与界面 | 是 | 旧 aeb 工程链和 c1df Linux 工程版原生窗口覆盖实际像素、空页与预览。普通版提交图像 0/3，工程版 3/3，Store 新写 0；新签 Mac 未验。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/ee211b91a93052c9ebfe6bad124290a07ac27625/engineering/ocr/aeb546f70522/index.json) |
| `crates/ptds-desktop/src/commands/report_page.m` | 平台与构建输入 | 是 | Mac Vision 源码可取。此桥的新 arm64 签名包、首次打开和像素结果待平台执行。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `crates/ptds-desktop/src/commands/reports.rs` | 功能与界面 | 是 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `crates/ptds-desktop/src/main.rs` | 功能与界面 | 是 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `crates/ptds-desktop/src/platform.rs` | 平台与构建输入 | 是 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `crates/ptds-desktop/src/report_ocr.rs` | 功能与界面 | 是 | 旧 aeb 工程链和 c1df Linux 工程版原生窗口覆盖实际像素、空页与预览。普通版提交图像 0/3，工程版 3/3，Store 新写 0；新签 Mac 未验。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/ee211b91a93052c9ebfe6bad124290a07ac27625/engineering/ocr/aeb546f70522/index.json) |
| `crates/ptds-desktop/src/report_ocr_linux.rs` | 平台与构建输入 | 是 | 旧 aeb 工程链和 c1df Linux 工程版原生窗口覆盖实际像素、空页与预览。普通版提交图像 0/3，工程版 3/3，Store 新写 0；新签 Mac 未验。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/ee211b91a93052c9ebfe6bad124290a07ac27625/engineering/ocr/aeb546f70522/index.json) |
| `desktop/src/catalog_common.ts` | 功能与界面 | 是 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `desktop/src/experimental_report.ts` | 功能与界面 | 是 | 旧 aeb 工程链和 c1df Linux 工程版原生窗口覆盖实际像素、空页与预览。普通版提交图像 0/3，工程版 3/3，Store 新写 0；新签 Mac 未验。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/ee211b91a93052c9ebfe6bad124290a07ac27625/engineering/ocr/aeb546f70522/index.json) |
| `desktop/src/report_view.ts` | 功能与界面 | 是 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `desktop/src/sources_ui.ts` | 功能与界面 | 是 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `desktop/src/styles.css` | 功能与界面 | 是 | 已核源码差量。c1df Linux 桌面构建、工程预览和原用例按记录覆盖；没有该路径全部功能、普通版 GUI 或 Mac 平台的单项通过。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/engineering/ocr/c1df2baf9dbb/index.json) |
| `docs/governance/LEGACY_INHERITANCE.md` | 文档与治理 | 否 | 导航或治理正文已核。Directory 对两份历史清单及已具名入口有单独回读。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/49cf301a4ff78ed9a004af08ca3e6f2ee5fa24f4/cloud-authority/2026-12-05/directory-merged-navigation.json) |
| `docs/governance/OWNER_CLOUD_AUTHORITY_22H_ADDENDUM_20261205.md` | 文档与治理 | 否 | 导航或治理正文已核。Directory 对两份历史清单及已具名入口有单独回读。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/49cf301a4ff78ed9a004af08ca3e6f2ee5fa24f4/cloud-authority/2026-12-05/directory-merged-navigation.json) |
| `docs/handoff/CW01-STOCK-ARCHITECTURE.md` | 文档与治理 | 否 | 导航或治理正文已核。Directory 对两份历史清单及已具名入口有单独回读。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/49cf301a4ff78ed9a004af08ca3e6f2ee5fa24f4/cloud-authority/2026-12-05/directory-merged-navigation.json) |
| `docs/handoff/cloud-recovery.md` | 文档与治理 | 否 | 导航或治理正文已核。Directory 对两份历史清单及已具名入口有单独回读。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/49cf301a4ff78ed9a004af08ca3e6f2ee5fa24f4/cloud-authority/2026-12-05/directory-merged-navigation.json) |
| `docs/handoff/experimental-ocr-mac-r02.json` | 平台与构建输入 | 是 | 已核打包契约、30017 源包及两件冷种子。新 warm 引用及签名整包仍待 Mac。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/mac-members.json) |
| `docs/handoff/mac-seed-30017-members.json` | 平台与构建输入 | 是 | 已核打包契约、30017 源包及两件冷种子。新 warm 引用及签名整包仍待 Mac。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/mac-members.json) |
| `docs/handoff/mac-seed-30017.md` | 文档与治理 | 是 | 已核打包契约、30017 源包及两件冷种子。新 warm 引用及签名整包仍待 Mac。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/mac-members.json) |
| `docs/preview-quickstart.md` | 文档与治理 | 是 | 已核文档正文与前版差量。许可索引和操作说明分别保留原权利及平台执行边界。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/6c9c3a3a2c1308838f227267553da109beca9653/docs/handoff/cloud-recovery.md) |
| `tools/build-preview-macos-30017.py` | 平台与构建输入 | 是 | 已核打包契约、30017 源包及两件冷种子。新 warm 引用及签名整包仍待 Mac。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/mac-members.json) |
| `tools/build-preview-macos.py` | 平台与构建输入 | 是 | 已核打包契约、30017 源包及两件冷种子。新 warm 引用及签名整包仍待 Mac。 [证据](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/mac-members.json) |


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

## 实物覆盖与人工交接

17:31 的原 Reviewer 记录为 14 根候选、215 根暂留、2 根当前、1 根回退及 2 根已不存在。APP021 后续终判尚需 Ops 纳入同口径汇总。本视图没有据此发布任何删除名单。

## 剩余材料和最短动作


| 事项 | 状态 | 责任人 | 缺证及下一步 |
| --- | --- | --- | --- |
| physical-denominator | PENDING_INPUT | Operations | 三账中 ASSET-CAPACITY 的可披露工程派生、资产族分母、实际消费者、当前人工保留/可退的精确范围。 经 PR #11 提供原账 SHA 与受管交件；清理资格仅取 Ops 停写交回和原 Auditor 裁决。 |
| historical-source-gaps | PARTIAL | Local Rust / Directory / CW01 | 0272 及 C02 未定位正文、必要供体映射、C01/C03 重链接与旧治理批准/签发中仍有价值的正文。 从原许可范围给成员路径、长度、摘要、消费者及必要性，先跨可达 Git 正文和归档查重，再接获准缺件。 |
| mac-signing | PLATFORM_NOT_RUN | Local Rust / Auditor | 当前 6c9c 的签名 arm64 成品、普通版首开、Vision、GUI 与新 warm 回执。 20 GiB 稳定缓冲和任务预算达到后在最小 Mac 执行区核查。 |
| 30016 | HOLD | Local Rust / Operations / Auditor | 第三方打包分发权、fixture 来源与随包材料处置。 沿原票逐项核清，保留原 APP160 与 TSF 精确 ZIP，当前上传 0 B。 |
| old-scenarios | NOT_RUN | Local / CW01 / Auditor | 15 个来源行原场景未跑；旧版全套构建及平台复演未证。 按仍有独有恢复职责的版本取必要输入；优先具名合成或恢复验证。 |
| navigation-independent | AWAITING_EXACT_VIEW | Directory / original Auditor | 本增量完整候选的入口回读及独立核验。 从 PR #11 固定提交取回矩阵，按行核对象或登记准确例外。 |

21:30 复核原交回写集。原 Inspector 负责 21:55 目标晚报；22:00 为交接截止。物理路径与保管交回只取原 Ops 和 Auditor 的具名记录。
