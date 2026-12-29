# PTDS · 0.3.0-preview.1

PTDS 在本机保存记录及其来源。这个预览的桌面目标是 Apple Silicon Mac。Linux x86_64 用于核心开发和 SQLCipher 验证。Windows、Android 与报告 AST 采纳均未列入此次桌面试用。

PTDS keeps records and their sources together on your device. The desktop preview targets Apple Silicon Macs. Linux x86_64 supports core development and SQLCipher verification. Report AST adoption stays disabled.

[Linux 公开样例 · Public sample](#linux-sample) · [存储验收 · Storage checks](#linux-storage) · [Mac 离线样例 · Mac app](#mac-sample) · [交付记录 · Delivery notes](#delivery-notes)

<a id="linux-sample"></a>

## 用两条合成记录试用 · Try two synthetic records

在 Linux x86_64 上，无需账户、设备或 Mac 安装包。下列步骤固定到[已复现的源码版本](https://github.com/osszhaoke/PTDS-Rust/tree/36ea8e2db9e612f20f1feae33d10235f74ad5244)，校验两天的虚构步数并在内存里计算。只看结果可在第 2 步结束。

On Linux x86_64, use the pinned source below to validate and compute two fictional daily step counts in memory. No account, device or Mac app is needed. Stop after step 2 for the sample alone.

### 1. 联网准备 · Prepare online

在同一个新的 POSIX shell 中依次执行，记下输出的工作目录。需要 Git、Python ≥ 3.9、Rust 和 Cargo 1.99.1、C/C++ 编译器、链接器、CMake、Perl、OpenSSL 开发文件、GNU `/bin/date` 和 IANA 时区数据。若使用 rustup，请先安装 [工具链配置](rust-toolchain.toml) 中的版本和组件。保留实际的 `RUSTUP_HOME`，验收脚本会重设 `HOME`。

Use one fresh POSIX shell. Install Git, Python 3.9+, Rust and Cargo 1.99.1, C/C++ compilers, a linker, CMake, Perl, OpenSSL development files, GNU `/bin/date` and IANA tzdata in `/usr/share/zoneinfo`. With rustup, first run `rustup toolchain install 1.99.1 --profile minimal --component rustfmt --component clippy`. Keep the printed work directory for the logs. The acceptance runner changes `HOME`, so export your actual `RUSTUP_HOME`.

```sh
set -eu
umask 077
R=$(mktemp -d)
echo "PTDS work directory = $R"
REV=36ea8e2db9e612f20f1feae33d10235f74ad5244
git init -q "$R/src"
cd "$R/src"
git fetch --depth=1 --no-tags https://github.com/osszhaoke/PTDS-Rust.git "$REV"
git checkout -q --detach FETCH_HEAD
test "$(git rev-parse HEAD)" = "$REV"
export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export CARGO_HOME="$R/cargo" CARGO_TARGET_DIR="$R/target"
export NEW_WORK_DIR="$R/check"
mkdir "$CARGO_HOME"
rustc --version
cargo --version
cargo tree --locked --target x86_64-unknown-linux-gnu \
  -p ptds-cli -p ptds-core -p ptds-app -p ptds-sqlite \
  -p ptds-medical-rules -p ptds-medical-contract -p ptds-medical-normalization \
  --features ptds-cli/storage
```

首次运行先让 `cargo tree` 依照 `Cargo.lock` 下载所需的索引和原包，完成后可断网。若空缓存下看到 `no matching package`，请确认准备命令在同一个 `CARGO_HOME` 成功完成。

Let `cargo tree` finish seeding the index and archives for the locked packages. If offline resolution reports `no matching package`, check that the same `CARGO_HOME` was populated. You can disconnect after this step.

### 2. 离线核对 · Check the sample offline

```sh
cargo run --locked --offline -p ptds-cli --bin ptds -- validate examples/preview-steps.csv
cargo run --locked --offline -p ptds-cli --bin ptds -- compute-ephemeral examples/preview-steps.csv
```

`validate` 应返回 `{"nature":"SYNTHETIC","records":"2","status":"VALID"}`。`compute-ephemeral` 的两个结果应与 [CSV](examples/preview-steps.csv) 一致。两条命令均不保存到数据库。

Expect two valid synthetic records and the following `EXACT` results. Both commands use the default CLI without writing to a database.

| 日期 · Date (UTC+07:00) | 时间键 · Time key | 步数 · Steps |
| --- | --- | ---: |
| 2026-11-01 | `D:2026-11-01:420` | 1,200 |
| 2026-11-02 | `D:2026-11-02:420` | 2,300 |

<a id="linux-storage"></a>

## 核心开发 · Build the core

### 3. 独立存储验收 · Separate storage checks

继续使用第 1 步的 shell，直接运行下方命令。[验收脚本](tools/accept_linux.py#L26-L52)会复制源码，在自己的目标目录编译带 `storage` 的 CLI。无需提前编译。`$NEW_WORK_DIR` 必须位于源码树外且尚未创建，每次重跑请换一个新路径。

In the shell from step 1, run the command below. The [runner](tools/accept_linux.py#L26-L52) builds the CLI with `storage` in its own target directory from a copy of the source. No separate build is required. Use a new path outside the checkout for `$NEW_WORK_DIR` on every run. Even an existing empty directory is rejected.

```sh
python3 -B tools/accept_linux.py CW01 "$NEW_WORK_DIR" --cargo-home "$CARGO_HOME"
```

脚本使用另一组合成数据验证事务、中断恢复、重复提交和密钥检查。成功时总退出码为 0，`$NEW_WORK_DIR/commands.json` 中 22 项的 `exit` 均与 `expected` 相符。只有 `w1-interrupt` 故意退出 73，随后由新进程恢复。保留命令清单、日志和 `evidence/`。

The runner uses separate synthetic fixtures. Expect exit 0 and 22 matching exit codes in `$NEW_WORK_DIR/commands.json`. Only `w1-interrupt` deliberately exits 73. A new process checks recovery. Keep the logs and `evidence/`, including `reopen-keys.json` for missing, wrong and correct keys.

**Linux 验收范围 · What the Linux checks cover**

这 22 项检查用于验证 Linux 上的底层存储行为。交互式 CLI 的 `create`、`open-existing` 和 `restore` [入口](crates/ptds-cli/src/host.rs#L646-L650)要求使用终端，存储路径须获准并位于 [Apple Silicon Mac 的本地 APFS 卷](crates/ptds-cli/src/lease.rs#L3-L42)上。即使路径获准，Linux 也无法通过该入口保存、重开、溯源和导出 `preview-steps.csv`。

Linux can test the storage library. The interactive CLI commands `create`, `open-existing` and `restore` require a terminal, an admitted path and a local APFS volume on Apple Silicon macOS. Even with an admitted path, this CLI workflow for saving, reopening, tracing and exporting `preview-steps.csv` is unavailable on Linux.

CLI 的 [`export-csv`](crates/ptds-app/src/export.rs#L311) 导出的是结构化数据，不含原件。[`export-json`](crates/ptds-app/src/export.rs#L90-L111) 会将可用原件放在包内的 `originals/` 目录。要核对步数样例的 104 字节原件，请按 [Mac 应用指南](docs/preview-quickstart.md#L3-L27)使用「导出已保存的 CSV」并比对 SHA-256。

The CLI’s `export-csv` omits originals. The `export-json` package includes available originals under `originals/`. To verify the 104-byte sample, follow the [Mac app guide](docs/preview-quickstart.md#L3-L27), choose **Export saved CSV** and compare the SHA-256 checksum.

**可选 · Optional standalone storage build**

仅在需要单独的 `storage` 可执行文件时运行。下方命令会覆盖第 2 步的同名程序。直接用该版本读取仓库样例会返回 `PATH_NOT_ADMITTED`。要重看步数，请重跑第 2 步。

Run this only if you need the standalone `storage` binary. It replaces the executable from step 2. Reading the repository sample directly with this build returns `PATH_NOT_ADMITTED`. Repeat step 2 to check the sample again.

```sh
cargo build --locked --offline -p ptds-cli --features storage --bin ptds
```

### 4. 可选的异钥恢复 · Optional restore with a different key

这是单独一个合成测试，预期 `1 passed`。请在编译前设置隔离目录。

This test runs separately from the 22 steps. Set the synthetic directory before compilation and look for one passing test.

```sh
export PTDS_R02_SYNTHETIC_PARENT="$R/synth"
export PTDS_O3_TEST_ROOT="$PTDS_R02_SYNTHETIC_PARENT/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/restore"
for part in spaces fixtures exports backups
do
  mkdir -p "$PTDS_O3_TEST_ROOT/$part"
done
cargo test --locked --offline -p ptds-sqlite --test r02_oura_security \
  portable_backup_different_key_identity_and_restore_isolation -- --exact --test-threads=1
```

### 合成测试目录 · Synthetic test directories

When compiling the historical Oura integration suites, set `PTDS_R02_SYNTHETIC_PARENT` to the absolute path of the launcher's isolated fixture directory inside the test container. The build binds two children there. The legacy launcher uses `PTDS-Rust-R02-Oura-Synthetic-Run-01`. O3 accepts one preallocated child of `PTDS-Rust-R02-Oura-O3-Synthetic-Run-01`. Set `PTDS_O3_TEST_ROOT` to that child and create `spaces/`, `fixtures/`, `exports/` and `backups/` in it. Omitting the build binding disables both historical entry points. The ordinary Linux acceptance command above creates its own Connect test space.

The frozen B1 OCR selection in `adapters/ocr/selected-engine.json` records the engine, corpus and file hashes. Paths in its historical selection are relative to the recorded source or synthetic fixture root. The provenance identifies the historical engine selection by commit, path and Git blob. The public candidate tree also contains the corpus manifest at `tests/fixtures/r02/report-corpus.json`. Git archives omit the corpus manifest under its `export-ignore` rule. The current CLI rejects B1 before opening a space. This record grants no worker or file access.

旧私有工程的三件平台测试和冻结的 OCR 语料清单，现均保存在公开候选树中。四件原始文件为 `crates/ptds-cli/tests/` 下的 `connect_platform.rs`、`r02_oura_o3_flow.rs`、`r02_oura_real_flow.rs`，以及 `tests/fixtures/r02/report-corpus.json`。这四个路径的 `export-ignore` 属性使 `git archive` 在生成归档时省略它们。原始 Git blob 可按准确提交与路径取回。[导出规则](.gitattributes)

<a id="mac-sample"></a>

## Mac 离线样例 · Mac app sample

以下步骤适用于已经持有对应 Apple Silicon 候选应用的用户。常规打包依赖受管签名资源。操作和原件摘要见 [Mac 离线样例与导出](docs/preview-quickstart.md)。

These steps require the matching Apple Silicon app. The standard packaging process uses managed signed resources. See the [Mac sample and export guide](docs/preview-quickstart.md) for the expected file checksum. macOS uses the system BSD date utility.

1. 在候选 Mac 应用中打开单独的试用空间。在「来源」的文件导入入口选择 `examples/preview-steps.csv`。两行分别是 11 月 1 日的 1,200 步与 11 月 2 日的 2,300 步，均为虚构数据。
2. 将读取结果与原 CSV 对照，选择「核对并保存这份文件」，完成原生确认。打开已保存的资产，点选一条记录查看原始单元格。
3. 退出并重新打开同一空间，以相同日期、值和原始行核对来源。桌面输出入口和具体包摘要以同一 build 的发布记录为准。

Open a separate sample space in the candidate Mac app. From Sources, import `examples/preview-steps.csv`. Compare the two rows against the original, choose **Review and save file**, then confirm in the native dialog. Open the saved asset and select a record to see its original cell. Quit and reopen the same space. Look for 1,200 steps on November 1 and 2,300 on November 2, each with its source row. Use the release record for the output action verified in your Mac build.

<a id="delivery-notes"></a>

## 交付记录 · Delivery notes

**[PTDS 交付与验收工作台](docs/handoff/owner-workbench.md)** 提供现用版本、唯一待验对象、反馈及历史恢复。Owner 已公开 `osszhaoke/PTDS-Rust`，日常研发沿 `candidate/0.3.0-preview.1`。过渡日常包为 Mac Build 30017，包内来源 `aab4e4d75cc4ed5fdf6c3332772120f204aab2e2`。固定源码 `ec78bc31b1acdab3187983313ad6ab37c5e0a384` 和 r02 配方已通过 Architect 的 Linux x86_64 独立合成验证，含 178 个锁定原包、独立新 Store DTO 与双宿主完整正例。[独审结果与取回](docs/handoff/cloud-recovery.md#linux-r02-independent) · [架构与写权](docs/handoff/CW01-STOCK-ARCHITECTURE.md#roles)

## Mac 源码入口 · Build inputs for macOS

In a clean checkout use Node.js and the locked TypeScript 5.9.3 compiler. The frontend command writes HTML, CSS, compiled modules and both JSON dictionaries to `desktop/dist/`. Existing developer caches can seed npm and Cargo. On the Mac use the Apple Silicon target, Xcode command-line tools and the admitted native dependencies.

```sh
(cd desktop && npm ci --ignore-scripts --no-audit --no-fund && npm run build)
cargo build --release --locked --offline --target aarch64-apple-darwin \
  -p ptds-desktop --features connect --message-format=json > mac-build.jsonl
```

正式配置由 build.rs 合并 `tauri.production.conf.json`，产品身份为 `org.ptds.connect`。在全新 shell 构建，沿用当前版本，避免历史 `PTDS_STANDING_SYNC`、`PTDS_DESKTOP_BUILD_VERSION` 或 `PTDS_FRONTEND_DIST` 覆盖输入。启用具体连接能力时由保管人提供与配置相匹配的公开验证材料；私钥、用户账户和个人数据均不属于构建输入。

The command produces the executable. The Mac packager records the exact commit, build number, bundle resources, notices, signature and package digest. The sample helper, when included, uses a separate identity and space. Confirm first launch, save, reopen and output on the packaged application before using it for acceptance.

普通 Mac 打包使用私有草稿 30017 的已签资源。入口固定 ZIP、主程序和两件资源，再调用原打包器。旧 warm 配方按自身清单复演。[受管 Mac 验证与打包](docs/handoff/mac-seed-30017.md)

### 必要资源 · Required resources

| 阶段 / Stage | 源码位置 / Inputs | 检查 / Check |
| --- | --- | --- |
| WebView | `desktop/index.html`, `desktop/src/`, `desktop/package-lock.json` | `desktop/dist/index.html` loads `main.js` and `styles.css`. Include the language and observation dictionaries. |
| Native shell | `crates/ptds-desktop/tauri*.json`, `capabilities/main.json`, `icons/connect.png`, native sources in the crate | Build both the Mac bridge and the Rust executable from this commit. |
| Rules, terminology, encoding | `resources/`, `crates/ptds-medical-{rules,normalization}/resources/`, `reference/licenses/` | Preserve exact resources and their upstream notices. |
| Local connection features | `resources/connect/`, `tests/fixtures/connect/` | Engineering fixtures are scoped to tests. A production-enabled route requires its admitted public verification key and signed configuration. |
| Linux acceptance | `verification/{w1_test,cipher_keys,report_host_gate}.rs`, `tests/fixtures/`, `tools/accept_linux.py` | The observer is staged in a disposable build copy. |
| Optional Apple bundle components | `Contents/Helpers/PTDS Sample.app`, `Contents/Resources/connector-release.json`, the system Vision and ImageIO frameworks for experimental OCR | The experimental Mac reader uses the installed system frameworks. Keep the native read-only preview separate from the historical Python/Paddle reader and its model inventory. |
| Licenses | `LICENSE`, `NOTICE`, `THIRD_PARTY_NOTICES.md`, `tools/collect-cargo-notices.py` | Collect the original license texts for the exact Cargo binary and any separately bundled components. |

OCR 保存和桌面实机验收以当前 Mac 候选的发布记录为准。术语候选保留原裁决，专业采纳数为零。源码内的开发验证不能替代独立审计或 Owner 整体验收。

See the build-specific release record for OCR saving and Mac hardware results. Terminology suggestions retain their historical review status. Source-side checks, independent review and Owner acceptance have separate receipts.


### 实验 OCR 研发入口 · Experimental OCR development

The browser file chooser grants access to the selected file. The view decodes bounded still images to grayscale. For PDF or HEIC on Mac it first requests one page using ImageIO/CoreGraphics. The native OCR command accepts pixels and returns text with rectangles. The Mac implementation uses system Vision. Linux development uses the distribution's `/usr/bin/tesseract` and English traineddata. A missing engine is shown in the UI. The feature runs offline and the result stays in the current window.

[Experimental preview](desktop/src/experimental_report.ts) · [Native command boundary](crates/ptds-desktop/src/commands/ocr_preview.rs) · [Recognition backends](crates/ptds-desktop/src/report_ocr.rs) · [User guide](docs/preview-quickstart.md)

The historical structured reader and its image and field handling are under `report-worker/`. Its seven source files, compatible Python environment, det/rec models and associated license inventory are inputs for reproducing that reader. The similarly named `adapters/ocr/report_worker.py` and `adapters/ocr/report_fields.py` differ. The historical ten-page worker run, Linux PDF text extraction, Mac Vision and Linux Tesseract each have separate evidence. Recognition accuracy, saved-report migration and Owner acceptance are tied to the exact tested package.
