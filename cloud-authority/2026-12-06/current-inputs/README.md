# 现行研发与恢复输入包 A · 2026-12-06

PTDS 0.3.0-preview.1 的源码提交为 `6c9c3a3a2c1308838f227267553da109beca9653`，根 tree 为 `7cd0b38bbc59a7b49ad68eea21cbea0f903ce0a3`。本包在这一点上恢复 Linux 核心 CLI、带 SQLCipher 的存储依赖和 WebView 静态资源。冷建使用新目录、官方公共依赖和 Linux 系统工具。逐项 Git 身份及文件摘要见[输入清单](inputs.json)，命令结果、覆盖范围和失败反例见[核验回执](checks.json)。

| 入口 | 已验证的范围 |
| --- | --- |
| 现行源码 | 固定提交的 57 个文件或目录入口展开为 267 个文件。直接取 Git 文件和子树，逐件核清单中的文件 SHA-256。9 个工作区成员中，Linux 核心解析选用 7 个。 |
| Rust 与 SQLCipher | Linux x86_64、Rust/Cargo 1.99.1。跨平台锁有 512 个 registry 包。这次在新的 Cargo home 实取 98 个原包、23,869,855 B。目标依赖图有 97 个外部包，Cargo 另缓存了锁内的 `time-macros 0.2.27`。Store 选用 `rusqlite/backup`、`bundled-sqlcipher`。 |
| 生成输入与资源 | 项目源码按 Apache-2.0，第三方沿各自许可。输入中保留 NOTICE、第三方说明、术语资源许可、数据库库说明与 CPython 许可。构建使用已提交的 GB18030 双表，按同一生成器复算可核字节。连接器的工程字段表及两个工程配置模板随源码取回。 |
| 合成运行 | 样例 CSV 来自候选的 `examples/preview-steps.csv`。最终从空 target 离线构建带 storage 的 CLI，运行两条合成记录。WebView 以 TypeScript 5.9.3 使用上锁 npm 包构建，分别在联网准备和断网重建目录生成相同的 58 件产物。 |
| 原 Linux 验收 | 从 `e2ed27c7e272e77e5e8c3fc4bed2609ba0c0eb68` 到现行点仅有 6 个治理及导航文件变化。沿用该点的 22 条命令、W1 中断恢复和 SQLCipher 异钥隔离。验收器只在其新建工作副本装入 W1 观察器；本包的常规冷建直接编译固定源码。六个相对路径见输入清单。 |

### 在新目录恢复

从同一固定交件提交取得本目录的 `recover.py`、`inputs.json`、`verify.py` 和 `checks.json`，核对 PR #11 具名回执中的摘要。以下以 Linux x86_64、Python 3.11+、Git、Node/npm、Rust/Cargo 1.99.1 为前提。Linux 编译需 C/C++、链接器、CMake、Perl、pkg-config 及 OpenSSL 开发文件。官方 Rust 清单与 rustc、cargo、rust-std 三件原包的 URL、长度、摘要见[组件回执](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/public-tools.json)。工具链文件另列 rustfmt、clippy，常规 CLI 构建不调用这两件工具。

```sh
pack="$PWD"
work=$(mktemp -d)
python3 -IB "$pack/recover.py" "$work/src"
export CARGO_HOME="$work/cargo-home" CARGO_TARGET_DIR="$work/target"
export CARGO_REGISTRIES_CRATES_IO_PROTOCOL=sparse CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cd "$work/src"
rustc -V
cargo -V
cargo tree --locked --target x86_64-unknown-linux-gnu -p ptds-core -p ptds-app -p ptds-cli -p ptds-sqlite -p ptds-medical-contract -p ptds-medical-normalization -p ptds-medical-rules --features ptds-cli/storage
curl -fsSL https://raw.githubusercontent.com/osszhaoke/PTDS-Rust/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/core-registry.json -o "$work/core-registry.json"
(cd desktop && npm ci --ignore-scripts --no-audit --no-fund --cache "$work/npm-cache")
```

从这里可断网。Cargo 使用刚准备的 sparse 索引和包缓存。npm 的第二次安装只使用准备好的内容缓存。核验器将每个 Rust 原包同时对上当前锁和已固定的逐包回执，并按路径、长度及摘要复核整个 dist。

```sh
export PTDS_R02_SYNTHETIC_PARENT="$work/synthetic"
sample_root="$PTDS_R02_SYNTHETIC_PARENT/PTDS-Rust-R02-Oura-Synthetic-Run-01"
mkdir -p "$sample_root/fixtures"
cp examples/preview-steps.csv "$sample_root/fixtures/preview-steps.csv"
cargo build --locked --offline -p ptds-cli --bin ptds --features storage
"$CARGO_TARGET_DIR/debug/ptds" validate "$sample_root/fixtures/preview-steps.csv"
(cd desktop && npm ci --offline --ignore-scripts --no-audit --no-fund --cache "$work/npm-cache" && npm run build)
python3 -IB "$pack/verify.py" "$work/src" "$CARGO_HOME" "$work/core-registry.json" "$work/src/desktop/dist"
```

带 storage 的 CLI 在编译时绑定合成根，运行时只从该根接收输入。直接向它传源码目录中的 CSV 实测返回 `PATH_NOT_ADMITTED`、退出 2。按上方配方复制同一合成样例后，JSON 返回 `nature=SYNTHETIC`、`records="2"`、`status=VALID`。自行分发二进制时，按源仓 `THIRD_PARTY_NOTICES.md` 和 `tools/collect-cargo-notices.py` 收集本次实际链接组件的许可。本包引用官方原件及其许可，不另建原包镜像。

### 复现边界和剩余本地依赖

- Web 静态产物已经逐字节复核。当前仓内 `desktop/tests/connect.test.ts` 在中文 Node 合成 DOM 下运行到 vendor day 断言退出 1。其期望含有 `3600 s · 2026-11-12`，实际渲染为 `1 时 0 分 · 2026-11-12`。日期已保留。该全套场景仍记 FAIL。Node 的默认英文环境更早停在中文提示语断言。
- 两份 GB18030 表已随包定位，临时目录用 CPython 3.12.14 执行 `tools/generate_codec.py` 重算，两件逐字节一致。普通构建直接使用 Git 内表，无需运行生成器。
- 较宽范围的术语集成测试另有夹具保管条件。此处采用精确的正向文件清单。已发表的 SQLCipher/W1 证据仅按原版本与范围复用。[Linux 原执行回执](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/linux-run.json)
- 原生 Mac 打包需要 macOS SDK、框架和 Xcode 工具。打包入口校验 30017 种子及两件准确资源，签名、GUI、Vision 与实机存储重开留在相应受控平台。现行源点未产生新的签名成品。Linux 原生桌面、Windows 和 Android 运行本轮均为 NOT_RUN。历史回退件沿原保管条件处理。


在刚完成静态构建的 Linux 目录复开上述组件反例，可执行以下原测试。其日期断言位于候选源码第 109 行。测试使用仓内 fake DOM，必要时单独核原生 WebView。

```sh
cd "$work/src/desktop"
node_modules/.bin/tsc --strict --target ES2022 --module ESNext --moduleResolution Bundler --lib ES2022,DOM --outDir component-check --rootDir . tests/connect.test.ts
env -u LC_ALL LANG=zh_CN.UTF-8 node component-check/tests/connect.test.js
```
