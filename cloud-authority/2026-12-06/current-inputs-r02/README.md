# PTDS 0.3.0-preview.1 · Linux Store 到前端的可复现旅程

本交件从固定候选 `ec78bc31b1acdab3187983313ad6ab37c5e0a384`、tree `afbb9262181e645b698adb52da5ca21a45616771` 开始。在空目录恢复 277 个工程文件，共 3,443,637 B。只用随源码提交的合成夹具，在新建的 SQLCipher Store 中保存、查询、导出、恢复和重开，生成本次运行自己的前端输入，再运行桌面共享组件。全套检查使用中文产品偏好，分别从中文、英文宿主启动。另有两个独立 Node 进程按系统语言检查实际 Connect.poll 的中、英文显示。范围到合成 DOM 和 Store；原生 WebView、实机发行与真实数据另按其验收记录办理。

## 来源和差量

| 对象 | 固定输入 |
| --- | --- |
| 原 A 包 | A 交件 `764da72567740a7e0785f6f32760a34ebf4ed9f8`，原源码 `6c9c3a3a2c1308838f227267553da109beca9653`。267 个文件的旧 CLI/Web 冷建、98 个原包和原组件失败留在[原核验记录](https://github.com/osszhaoke/PTDS-Rust/blob/764da72567740a7e0785f6f32760a34ebf4ed9f8/cloud-authority/2026-12-06/current-inputs/checks.json)。 |
| 桌面组件 | [PR 14](https://github.com/osszhaoke/PTDS-Rust/pull/14) 的合入点 `6f4a97f1e6e077411e4befc1891185a5fcc58bf0`，更新原清单中的 connect.test.ts，纳入 connect-display.test.ts 和 fake-element.ts。[PR 15](https://github.com/osszhaoke/PTDS-Rust/pull/15) 的受审提交 `b120eec9ca3532a5c47b17d4826c324ef664798e` 增加 load-service.mjs，174 B，SHA-256 `2b436d0e960f5e5ff1f3f0d26617b37c25d82a7724f8efa1e28cda52622594f5`。候选合入后的 tree 与受审 tree 相同。 |
| Rust 测试输入 | 7 个既有文件共 105,597 B，逐件路径、Git 身份、字节和摘要见[输入清单](inputs.json)。包括 r02_oura_journey.rs、o3_scope.rs、oura-provider.json、oura.json、provider-apps.json、production-profile-template-v2.json 和 release-v3.json。测试按 path 引入的 files.rs、oura.rs、oura_credentials.rs、oura_http.rs、terminal.rs 均由 crates/ptds-cli/src 原子树恢复，v4 模板沿用 A 的固定文件。 |
| Rust 依赖 | [live-oura 图](registry-live-oura.json) 含 169 个锁内原包，共 29,575,733 B；其中[超出原 A 的 72 件](registry-live-oura-minus-A.json) 共 5,731,022 B。单用图内包在断网解析时遇到 cfg_aliases 0.2.2，退出 101。Cargo 1.99.1 在线解析时还取了[9 个图外原包](cargo-prefetch.json)，共 1,951,627 B，其中 time-macros 0.2.27 已在 A。实证可用的离线输入为 178 个锁内原包。每件有名称、版号、官方 URL、SHA-256、长度及 sparse 索引位置。 |
| 数据范围 | 只有准确源码清单、工程资源和合成夹具参与恢复。测试自己写入 DTO、空间和备份。不要从另一运行或机器复制这些产物。 |

## 在新的 Linux x86_64 目录恢复

从原 PR 11 回执的固定交件提交取回本目录，以此目录为当前工作目录。需要 Git、Python 3.11+、C/C++、GNU 链接器、make、Perl、pkg-config、OpenSSL 开发文件、CMake、Rust/Cargo 1.99.1 和 Node 24.22.3/npm 11.19.1。TypeScript 5.9.3 锁由 npm 核对。Rust 官方日期清单及 rustc、cargo、rust-std 原包摘要见[工具链回执](https://github.com/osszhaoke/PTDS-Rust/blob/b76f42909f827bdb1026bec331890e9796bb177d/cloud-authority/2026-12-05/public-tools.json)。本轮的工具值、CMake 原包及执行结果见[作者核验记录](checks.json)。

先联网恢复工程正向清单，只从官方 registry 取得锁定公共依赖。cargo tree 使用全新的 Cargo home。准备 npm 的副本只需两个包清单。

```sh
set -eu
pack=$(pwd -P)
work=$(mktemp -d)
python3 -IB "$pack/recover.py" "$work/src"
export CARGO_HOME="$work/seed" CARGO_REGISTRIES_CRATES_IO_PROTOCOL=sparse
(cd "$work/src" && cargo tree --locked --target x86_64-unknown-linux-gnu -p ptds-cli \
    --features live-oura --edges normal,build,dev --prefix none --format '{p}' > "$work/live-tree.txt")
mkdir "$work/npm-seed" "$work/output"
cp "$work/src/desktop/package.json" "$work/src/desktop/package-lock.json" "$work/npm-seed/"
(cd "$work/npm-seed" && npm ci --ignore-scripts --no-audit --no-fund --cache "$work/npm-cache")
python3 -IB "$pack/prepare-offline.py" "$work/src" "$work/seed" "$work/cargo-offline"
```

prepare-offline.py 对当前 Cargo.lock、每个原包及对应 sparse 版本记录核验；新 Cargo home 中只复制确切 178 个归档及 Cargo 已获取的官方 sparse 索引。Cargo 解析跨平台工作区锁还会查询其他包的索引记录，需保留该次获取的 config.json 和 .cache 层级。缓存中已有的解包目录、target 和成品不参与恢复。索引可随 registry 增长，固定版号与 checksum 必须仍与锁一致。

下列命令在没有外网、只读源码、空 target 的 Bubblewrap 命名空间中执行。给三个工具前缀传入各自实际的目录，其中应分别存在 bin/rustc、bin/cmake、bin/node 及 bin/npm；Rust 前缀应为真实工具链 sysroot。在同类 Linux 镜像中运行下列示例。

```sh
rust_prefix=$(rustc --print sysroot)
cmake_prefix=$(dirname "$(dirname "$(readlink -f "$(command -v cmake)")")")
node_prefix=$(dirname "$(dirname "$(readlink -f "$(command -v node)")")")
sh "$pack/run-isolated.sh" "$work/src" "$work/cargo-offline" "$work/npm-cache" \
    "$work/output" "$rust_prefix" "$cmake_prefix" "$node_prefix" > "$work/offline.log" 2>&1
cat "$work/offline.log"
```

在已有独立断网 Linux 容器中，也可依次执行以下两个入口，输出目录须是全新的。

```sh
sh "$pack/run-journey.sh" "$work/src" "$work/output" "$work/cargo-offline"
sh "$pack/run-components.sh" "$work/src" "$work/output" "$work/npm-cache"
```

Rust 只运行具名 m1 测试，成功为 1 passed、0 failed。本次 Store 新产生 service/m1-frontend-input.json，完整组件在两种宿主 locale 均须到达 M1_SERVICE_TO_SHARED_FRONTEND_PASS 及 HEALTH7_FRONTEND_PASS。两个显示语言的定点检查分别核对提交状态、来源日期与本地化时长。三个拒绝对照分别移除注入、指向缺失加载器和保留加载器但移除 DTO；每项必须退出 1，并命中自身的错误原因。DTO 只在本地临时目录生成，回执保留该次的字节数与摘要；合成运行标识可能导致跨运行摘要不同。
