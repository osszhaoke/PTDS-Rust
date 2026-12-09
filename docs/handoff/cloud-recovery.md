# 云端输入与干净恢复

日常开发沿唯一产品候选。Linux Store 到共享前端旅程固定源码 `ec78bc31b1acdab3187983313ad6ab37c5e0a384`、配方交件 `d65937594aac81b9130a8ff54427af84657b7078`。本页分别登记作者实测、独立固定范围和平台交付。[固定恢复配方与命令](https://github.com/osszhaoke/PTDS-Rust/blob/d65937594aac81b9130a8ff54427af84657b7078/cloud-authority/2026-12-06/current-inputs-r02/README.md) · [交付与验收](owner-workbench.md)

该源码提交的完整候选树在线保存 602 件、7,551,453 B。r02 从中选取 67 个清单入口，展开为本次旅程所需的 277 个工程文件、3,443,637 B。其余 325 件也在同一线上候选树中，可按原路径和 Git 对象定位。[完整候选树](https://github.com/osszhaoke/PTDS-Rust/tree/ec78bc31b1acdab3187983313ad6ab37c5e0a384) · [r02 工程输入清单](https://github.com/osszhaoke/PTDS-Rust/blob/d65937594aac81b9130a8ff54427af84657b7078/cloud-authority/2026-12-06/current-inputs-r02/inputs.json)

PR #17 合入时，候选 `af89adb18702fa98b3db2da44abb201f39dac812`（tree `502aa784daa9b2a969a6bed5d2f4cb976d0906e1`）有 602 个文件。日常开发按 `git show <commit>:<仓库相对路径>` 读取对应版本。94 件历史原文在该候选中均有同路径的现行文件，其中 69 件在 r02 的 277 件内，另外 25 件在投影外，可从同一候选树按路径取回。[PR #17 合入时的候选树](https://github.com/osszhaoke/PTDS-Rust/tree/af89adb18702fa98b3db2da44abb201f39dac812)

原 Ops 私有冷保管这 94 件历史原文。原 Architect 已完成对其消费者和保管范围的限定静态独审。12 月 10 日原 Reviewer 已从具名私域对象回读 G01 的 525,052 B 封套，覆盖本组 94 件、1,906,391 B。原三账记录同一回执，原 Architect 核过原包与取回摘要。其他历史资产仍按原版本和用途向 Ops 核取。[G01 取回记录](lifecycle/report.json)历史 `tools/` 中依赖固定根目录的脚本只用于对应的历史任务，日常开发从候选树进入。当前已证必需的源码补件为 **0 件**。

| 验证者 | 固定源码与配方上的实际结果 |
| --- | --- |
| CW01 作者 | 完整旅程 **PASS**。空构建目录断网编译 169 个外部包，另备 9 个锁内预取原包。新建 SQLCipher Store 经保存、查询、导出、恢复与重开，生成 11,630 B 合成 DTO。中文及英文宿主上的完整中文版组件套件均通过。[作者核验](https://github.com/osszhaoke/PTDS-Rust/blob/d65937594aac81b9130a8ff54427af84657b7078/cloud-authority/2026-12-06/current-inputs-r02/checks.json) |
| Architect 早期独审 | 独立恢复 277 件并核对锁记录，环境返回 403，原包 0/178。该次新 DTO、双宿主完整正例为 NOT_RUN。[当次回执](https://github.com/osszhaoke/PTDS-Rust/pull/11#issuecomment-7458375861) |
| Architect · 12 月 9 日 | **PASS，限固定 Linux x86_64 合成旅程。** 空缓存校验 178 个原包（31,527,360 B），断网编译 169 个，另有 9 个预取包。新建、保存、查询、导出、恢复、重开 SQLCipher Store，生成独立 DTO。中文、英文宿主完整正例均退出 0，六个拒绝对照按预期退出 1。[逐件实证](lifecycle/linux-r02-independent.json) |

<a id="linux-r02-independent"></a>

## 取回 Linux 独审实证

[可取回的工程摘录](lifecycle/linux-r02-independent.json) 包含固定源码与配方、178 行原包身份和检查退出码、SQLCipher 用例、独立 DTO 摘要、双宿主正反例与日志摘要。其 Git blob 为 `fc8fb54f7f6812fc02bc523be1f83b0b6a76138b`，文件 SHA-256 为 `bd2a8fd656d2cc659dacf56144e87b9983e97655f1724292c1a2888f8cb82a25`。用已含本版本的干净检出可直接核原字节。[固定 Git 对象](https://api.github.com/repos/osszhaoke/PTDS-Rust/git/blobs/fc8fb54f7f6812fc02bc523be1f83b0b6a76138b)

```sh
git cat-file blob fc8fb54f7f6812fc02bc523be1f83b0b6a76138b > linux-r02-independent.json
printf '%s  %s\n' bd2a8fd656d2cc659dacf56144e87b9983e97655f1724292c1a2888f8cb82a25 linux-r02-independent.json | sha256sum -c -
```

原 Architect 私票回执 SHA-256 为 `49a6f572adfeaff2c15cafd2144f77548dee41c0f56d47ae66ac8f6af35a384e`。原证据 ZIP 共 46 个成员、80,449 B，摘要 `4830dfe6399e8a5fa8a6e21c001e8d5b2ef9fb41082c392425511916f57ff011`。原 Architect 在原环境重新取回此 ZIP 以及单独的 12,499 B 摘要报告，核对了 45 个清单成员及索引。摘要报告 SHA-256 为 `c5778f1129a721acd4ad953fe564cc59c65bef5b356177961dd2c85f3a0459d0`。原环境丢失后能否从持久保管取回整个封套仍待验证。公开 Git 保管上面的逐件实测摘录。Mac 签名、真实账号、真实数据及原生窗口分别按平台记录验收。

## 输入清单

| 对象、内容身份 | 用途、保管与取回 |
| --- | --- |
| 公开候选的 Git commit/tree | 项目源码、Tauri 外壳、合成夹具、字典及已准入资源由 Git 管理。按项目 LICENSE、NOTICE、第三方原许可及受限工程范围使用。9 个现役 crate 取根 workspace，实际版本由本次 checkout 的 commit/tree 回读。[成员](../../Cargo.toml) · [许可](../../THIRD_PARTY_NOTICES.md) |
| `rust-toolchain.toml`，86 B，SHA-256 `d13306be0ecda81ce779baa290ffb417380d525928477f16200884b5169cca33` | Linux x86_64 使用 Rust/Cargo 1.99.1、对应 rust-std 与 GNU 工具链。Rust 官方发行清单 SHA-256 `fb152be80975c194aa5fc684b2aec3a6e14e2b855efe2faa4e5f8ae6e590f463`。按组件许可从 2026-10-15 发行目录取原包。三件的准确长度、摘要和直接来源见[组件实收表](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/public-tools.json)。[固定版本](../../rust-toolchain.toml) · [官方清单](https://static.rust-lang.org/dist/channel-rust-1.99.1.toml) |
| `Cargo.lock`，134,034 B，SHA-256 `17d7b0aba44869bcae58b38c64ab20d6be9144e54e61c52397c5c559af8aa8b2` | crates.io 官方 sparse 索引与原包依锁中的 name、version、checksum 解析，按实际目标和 features 取用。原 A 的 Linux 核心 / CLI 配方从空 Cargo home 实取 98 个公开原包、23,869,855 B，逐包摘要与锁记录一致。现行 r02 准备 169 个图内原包，另取 9 个解析预取原包。各版原件的版本、长度、摘要和官方获取地址按对应清单核对。存储使用 rusqlite 与 bundled SQLCipher。历史 `inputs/public-dependencies.json` 是当时的获取清单。Linux 核心使用 C/C++、链接器、CMake、Perl、OpenSSL 开发文件、GNU date、IANA 时区。桌面另需 GTK/WebKitGTK；工程图像预览另需系统 Tesseract 与英语数据。[原 A 的 98 件原包与许可](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/core-registry.json) · [r02 的 169 件图内原包](https://github.com/osszhaoke/PTDS-Rust/blob/d65937594aac81b9130a8ff54427af84657b7078/cloud-authority/2026-12-06/current-inputs-r02/registry-live-oura.json) · [r02 的 9 件预取原包](https://github.com/osszhaoke/PTDS-Rust/blob/d65937594aac81b9130a8ff54427af84657b7078/cloud-authority/2026-12-06/current-inputs-r02/cargo-prefetch.json) · [锁记录](../../Cargo.lock) · [Store features](../../crates/ptds-sqlite/Cargo.toml) |
| `desktop/package-lock.json`，743 B，SHA-256 `853630b88e7e20d5a2efc09ac03fc786eddf56d09bea895fd67df471cd84de69` | WebView 编译器为 TypeScript 5.9.3。从 npm 官方取回的原包 4,377,468 B，SHA-256 `10e108c9cf7d5f2879053dff18515fb405abf2ccef63eaaf017d9c571687a1d3`，已对上锁内 SHA-512 integrity。沿用 Apache-2.0 许可。前端产物按同一 commit 生成。[前端锁](../../desktop/package-lock.json) |
| 受管私有草稿 Release `468379126`、asset `829136165`，43,168,878 B，SHA-256 `2c280746e88e6ccbebbd313157814bb275a7debd1ed9f7b0fd185e76bcf0ccfc` | 已签日常包为 Build 30017，来源 `aab4e4d75cc4ed5fdf6c3332772120f204aab2e2`。普通 Mac 打包读取这一个现有 ZIP 和其中已签 App。覆盖包取回和两项资源，许可范围为既有私包及此次受管工程使用。PR #17 合入点的 Mac 签名成品及实机回证为 **NOT_RUN**。[私有资产元数据](https://api.github.com/repos/osszhaoke/PTDS-Rust/releases/assets/829136165) |
| `docs/handoff/mac-seed-30017-members.json`，384 B，SHA-256 `f9243751139a044bb40f235b4c670616bd8a626f7b994afd6c5c790ce8a44e40` | Git 保管两项路径、长度、模式和正文摘要。ZIP 内签名连接配置 1,205 B、合成 PDF 9,988 B，均为 0644。两项由既有受管 ZIP 供应。普通入口核实整包、App、主程序和两件资源后调用原打包器。[逐件清单](mac-seed-30017-members.json) · [实际入口](../../tools/build-preview-macos-30017.py) |
| 历史 warm 的五件输入及三份索引指向的目标文件 | 旧回执绑定完整 C03 清单 `30ba060c26676302ca8757faea705b2d26537433964255f5281b76cd2c9c7ae0`。旧五件合集 `d4ea766d7a4529470a26adb7fbed8c4ceb533dc2f756e019d1e51f3d5a5960ee` 依原 TSF 保管；目标文件 743/743/225 项。它们仅供该预热配方和历史复演。普通冷构建使用上行的双资源清单。[历史输入索引](experimental-ocr-mac-r02.json) · [种子与预热原独审讨论](https://github.com/osszhaoke/PTDS-Rust/pull/9) |

<a id="verification"></a>

## Linux 核心与合成恢复

**12 月 5 日历史核验。** 当日在远端检出的 `e2ed27c7e272e77e5e8c3fc4bed2609ba0c0eb68` 上，以新 Cargo home、空 target 和隔离合成空间运行。核心验收 22/22 个步骤符合预期，W1 包含 12 个阶段，SQLCipher 为 4.20.0 community。另行运行的异钥备份恢复用例通过 1/1。下列固定证据含实际挂载、命令、退出码和取回清单。[证据索引](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/index.json) · [逐条退出码](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/commands.json) · [隔离恢复结果](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/isolated-restore.log)

下列命令用于复演上述历史核验。从空目录检出公开候选，将 `APPROVED_COMMIT` 设为该次回执的完整提交，并记录实际回读的 commit 与 tree。现行 Store 旅程按页首固定 r02 配方执行。

```sh
umask 077
git clone --branch candidate/0.3.0-preview.1 https://github.com/osszhaoke/PTDS-Rust.git core
git -C core switch --detach "$APPROVED_COMMIT"
git -C core rev-parse HEAD 'HEAD^{tree}'
```

使用空的 `CARGO_HOME` 从官方公开源准备本次图，再在无网络的 Linux x86_64 环境运行。将工具链、系统编译工具、核准源码、该 registry 和新输出目录挂入隔离环境。验收入口自行建立合成空间和空 Cargo target。各阶段的命令和退出码见输出的 `commands.json`。W1 的故意中断预期退出 73，随后由新进程恢复。[验收入口](../../tools/accept_linux.py) · [W1 观察器](../../verification/w1_test.rs) · [错误密钥与重开](../../verification/cipher_keys.rs)

```sh
cd core
cargo tree --locked --target x86_64-unknown-linux-gnu -p ptds-cli -p ptds-core -p ptds-app -p ptds-sqlite -p ptds-medical-rules -p ptds-medical-contract -p ptds-medical-normalization --features ptds-cli/storage
python3 -B tools/accept_linux.py CW01 "$NEW_WORK_DIR" --cargo-home "$CARGO_HOME"
```

独立恢复用例在全新合成目录运行。先把 `PTDS_R02_SYNTHETIC_PARENT` 设为隔离环境中预留的绝对路径，再编译。用例覆盖独立恢复口令、错误目标钥、按授权建新分支和重开。[平台绑定](../../crates/ptds-sqlite/src/scope.rs) · [恢复断言](../../crates/ptds-sqlite/tests/r02_oura_security.rs)

```sh
export PTDS_O3_TEST_ROOT="$PTDS_R02_SYNTHETIC_PARENT/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/restore"
for part in spaces fixtures exports backups; do mkdir -p "$PTDS_O3_TEST_ROOT/$part"; done
cargo test --locked --offline -p ptds-sqlite --test r02_oura_security portable_backup_different_key_identity_and_restore_isolation -- --exact --test-threads=1
```

恢复历史源码导出时，从所选索引的同一提交、同一目录取 `manifest.json` 和 `recover.py`，使用索引指定的源码 Git 对象。恢复后核对 tar 的 SHA-256。

- **`aeb546f7` 已独审导出**共 457 项，tar SHA-256 为 `82cb1253864c3bcdb861b14abff753876fce2881f4110d99cfd56cfa15a4fb85`。[该版本的固定恢复索引](https://github.com/osszhaoke/PTDS-Rust/blob/e2bd38fa9ef468147bcaabddb85b85e03799ba4a/source-export/aeb546f70522/index.json)
- **`c1df2baf` 后续导出**共 457 项，tar SHA-256 为 `111c600c1753b67eb344c5b6748adf04277ed69236f769f7fec5db5213064038`。CW01 已在当时的受管仓库从 Git 对象恢复并核对该摘要。[该版本的固定恢复索引](https://github.com/osszhaoke/PTDS-Rust/blob/a313bce3265dc07c8edc4e274972480dfc22d540/source-export/c1df2baf9dbb/index.json)

<a id="mac"></a>

## Mac 执行区与旧路径解绑

现由 Ops 负责本地 Mac 平台执行及历史实物保管，取回既有资产到新的私有工作目录，先核 ZIP。macOS 使用 ditto 解出 `PTDS Preview.app`。执行受管入口的 `--verify-only` 后再依实际批准的 build number、容量和签名身份打包。签名密钥、用户库、GUI 和系统 Vision 实机验证均留在 Mac。12 月 5 日的原回执由 Local 和 Auditor 署名，二者已在 PR #9 的准确 head `c49e155448162112ff195d528ae91814e3b5687b` 验证资源和 Mac 验签。独审件 `AUDITOR_CLOUD_AUTHORITY_PR9_MANAGED_SEED_REOPEN.json` SHA-256 为 `ee798bac05f789eddffa771104909c6dd6eed850249d4fb7f4421eed4e4f8353`。[参数、资源与签名边界](mac-seed-30017.md)

```sh
gh api -H 'Accept: application/octet-stream' repos/osszhaoke/PTDS-Rust/releases/assets/829136165 > PTDS-30017.zip
printf '%s  %s\n' 2c280746e88e6ccbebbd313157814bb275a7debd1ed9f7b0fd185e76bcf0ccfc PTDS-30017.zip | shasum -a 256 -c -
ditto -x -k PTDS-30017.zip seed
python3 tools/build-preview-macos-30017.py --seed-zip PTDS-30017.zip --seed-app 'seed/PTDS Preview.app' --verify-only
```

普通构建的资源消费者已可脱离旧 C03 App 的固定展开路径。C03 的历史签发、0263/0264 的原版本复演、0272 的独有差量和选定回退由 Ops 沿原三账核对，历史签发和独审保留 Local、Ops 和 Auditor 的原署名。现行交件由 Architect 独审并回避本人写项，Inspector 登记裁决。旧 warm 对双资源清单的独审反例为 `WARM_REFERENCE_MISMATCH`，回执 SHA-256 `e84b588f69d6e290573bcf9398f484967acb87fd6996f93640c17064348ffb94`。保留例外须给出消费者及解除条件，12 月 5 日 22:00 的历史人工交回以当日具名完整路径清单为准。

### 当前源码到 Mac 包

受管种子沿 Build 30017 的准确 ZIP、资源清单和打包器取得。原包的签名与来源保持原绑定。首次同源交付须对新源码、配方、包内来源及新包 SHA-256 立票，在 arm64 macOS 上核 Xcode/SDK、可用字节和当次峰值预算、获准签名身份及原生首开、保存、重开与输出，再形成唯一待验候选。按固定种子选择兼容签名身份，原私钥由原保管域控制。[种子与签名配方](mac-seed-30017.md) · [平台核查及阶段报告](lifecycle/report.json)

过渡本机已核为 arm64、macOS 27.2.1、Xcode 27.2（27B52）、macOS SDK 27.2，系统有 codesign。候选仓的 Actions 工作流数为 0，查询自托管 runner 清单返回 403。尚未核到能在原机离线时同时满足架构、存储、签名和种子取回条件的既有云 Mac。原生窗口规划 20 GiB、保留线 10 GiB，实际打包采用配方的更严格下限。若先使用原机，须由 Ops 按准确提交、唯一写集、当次预算和结束条件交回。此路径保留本机平台依赖。

下一项由 CW01 沿同一候选接续。取得上述受托原生窗口后，先绑定当时的源码、打包配方与种子，再核回产品保存、重开、输出和归档字节，交原 Architect 审准确对象。工作台只在实际冻结后登记新待验包。
