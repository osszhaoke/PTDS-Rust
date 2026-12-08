# PTDS · 0.3.0-preview.1

Owner 已公开 `osszhaoke/PTDS-Rust`，云端研发使用 `candidate/0.3.0-preview.1`。在源码 `ec78bc31b1acdab3187983313ad6ab37c5e0a384` 上，CW01 从新建的合成 SQLCipher Store 取得 DTO，在中文、英文宿主下完成整个组件旅程（PASS）。Architect 独立恢复了 277 件工程文件。其独审环境访问官方依赖源返回 403，实收原包 0/178，独立生成新 DTO 及双宿主完整正例均为 NOT_RUN。已签 Mac Build 30017 的包内源码为 `aab4e4d75cc4ed5fdf6c3332772120f204aab2e2`。[固定 Linux 恢复配方 r02](https://github.com/osszhaoke/PTDS-Rust/blob/d65937594aac81b9130a8ff54427af84657b7078/cloud-authority/2026-12-06/current-inputs-r02/README.md) · [作者与独审回执](https://github.com/osszhaoke/PTDS-Rust/pull/11#issuecomment-7458375861) · [现行架构与权限](docs/handoff/CW01-STOCK-ARCHITECTURE.md) · [输入与干净恢复](docs/handoff/cloud-recovery.md)

[Mac 离线样例与导出 / Mac sample and export guide](docs/preview-quickstart.md)

PTDS 在本机保存记录及其来源。这个预览的桌面目标是 Apple Silicon Mac。Linux x86_64 用于核心开发和 SQLCipher 验证。Windows、Android 与报告 AST 采纳均未列入此次桌面试用。

PTDS keeps records and their sources together on your device. The desktop preview targets Apple Silicon Macs. Linux x86_64 supports core development and SQLCipher verification. Report AST adoption stays disabled.

## 用两条合成记录试用 · Try two synthetic records

1. 在候选 Mac 应用中打开单独的试用空间。在「来源」的文件导入入口选择 `examples/preview-steps.csv`。两行分别是 11 月 1 日的 1,200 步与 11 月 2 日的 2,300 步，均为虚构数据。
2. 将读取结果与原 CSV 对照，选择「核对并保存这份文件」，完成原生确认。打开已保存的资产，点选一条记录查看原始单元格。
3. 退出并重新打开同一空间，以相同日期、值和原始行核对来源。桌面输出入口和具体包摘要以同一 build 的发布记录为准。Linux 的开发验收另覆盖可读导出、加密备份、隔离恢复与再次打开。

Open a separate sample space in the candidate Mac app. From Sources, import `examples/preview-steps.csv`. Compare the two rows against the original, choose **Review and save file**, then confirm in the native dialog. Open the saved asset and select a record to see its original cell. Quit and reopen the same space. Look for 1,200 steps on November 1 and 2,300 on November 2, each with its source row. Use the release record for the output action verified in your Mac build. The encrypted Store integration test also exercises export, backup, isolated restore and reopen.

## 核心开发 · Build the core

Use Rust and Cargo 1.99.1 from `rust-toolchain.toml`, the tracked `Cargo.lock`, and a Cargo home seeded with the exact registry index and archives. Linux needs a C/C++ compiler, linker, CMake, Perl, OpenSSL development files, GNU `/bin/date` and IANA tzdata in `/usr/share/zoneinfo`. macOS uses its system BSD date utility. Run from the source root.

```sh
cargo build --locked --offline -p ptds-cli --features storage --bin ptds
cargo run --locked --offline -p ptds-cli --bin ptds -- validate examples/preview-steps.csv
python3 -B tools/accept_linux.py CW01 "$NEW_WORK_DIR" --cargo-home "$CARGO_HOME"
```

第二条命令只校验样例。第三条在源码之外的全新目录运行，使用空的构建输出与合成空间。保留 `commands.json`、各步骤日志及 `evidence/`。W1 的故意中断预期返回 73，之后须由新进程恢复。普通 SQLite 不能打开这些 SQLCipher 测试库。

The second command validates the sample without saving it. Give the acceptance runner a new output directory outside the checkout. Keep the command log and stage receipts. W1 deliberately exits with 73 during interruption, then verifies recovery in another process. The key controls check correct, missing and incorrect keys against the encrypted Store.

### 合成测试目录 · Synthetic test directories

When compiling the historical Oura integration suites, set `PTDS_R02_SYNTHETIC_PARENT` to the absolute path of the launcher's isolated fixture directory inside the test container. The build binds two children there. The legacy launcher uses `PTDS-Rust-R02-Oura-Synthetic-Run-01`. O3 accepts one preallocated child of `PTDS-Rust-R02-Oura-O3-Synthetic-Run-01`. Set `PTDS_O3_TEST_ROOT` to that child and create `spaces/`, `fixtures/`, `exports/` and `backups/` in it. Omitting the build binding disables both historical entry points. The ordinary Linux acceptance command above creates its own Connect test space.

The frozen B1 OCR selection in `adapters/ocr/selected-engine.json` records the engine, corpus and file hashes. Paths in its historical selection are relative to the recorded source or synthetic fixture root. The provenance identifies the historical engine selection by commit, path and Git blob. The public candidate tree also contains the corpus manifest at `tests/fixtures/r02/report-corpus.json`. Git archives omit the corpus manifest under its `export-ignore` rule. The current CLI rejects B1 before opening a space. This record grants no worker or file access.

旧私有工程的三件平台测试和冻结的 OCR 语料清单，现均保存在公开候选树中。四件原始文件为 `crates/ptds-cli/tests/` 下的 `connect_platform.rs`、`r02_oura_o3_flow.rs`、`r02_oura_real_flow.rs`，以及 `tests/fixtures/r02/report-corpus.json`。这四个路径的 `export-ignore` 属性使 `git archive` 在生成归档时省略它们。原始 Git blob 可按准确提交与路径取回。[导出规则](.gitattributes)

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
