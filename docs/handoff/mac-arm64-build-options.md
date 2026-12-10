# D07 · 同源 Mac 包的资源选项

**推荐沿原 Ops 排一个受控的 arm64 原生窗口，取得首个现行源码签名包。** 普通云端研发继续沿唯一候选。过渡日常包仍为 Build 30017，本期没有新的 Owner 待验包。下一具名工程项为 **D07-NATIVE-01**。CW01 交准确源码和配方。北京时间 12 月 10 日 09:34，原 Ops 已核原机容量和回退，接收了晨间基线。独占时段、新构建号和当窗签名尚待绑定。签名、首次打开及合成保存、重开、输出同时具证后，交原 Architect 审准确包。等待窗口期间使用 30017。

| 路线 | 已核能力与增量费用 | 仍需满足的条件 |
| --- | --- | --- |
| 已有原生 Mac，由原 Ops 托管 | arm64、macOS 27.2.1、Xcode 27.2（27B52）、SDK 27.2。09:34 原 Ops 实测 Data 可用 67,637,178,368 B，高于 20 GiB 启动门槛。该路线使用现有设备，新增费用 0。 | 原 Ops 尚无登记的独占时段，发布账尚未分配新构建号，原签名路线在本窗口的可用性待证。开工前重测目标卷并核冻结提交、受管种子和离线依赖。现用 APP161／30017，原机 APP160／30016 是当前唯一人工热回退。原 ZIP 与属性图已保管，冷回退待独立取回及具名承接，热包继续保留。 |
| GitHub 公共仓库标准 arm64 runner | 官方规格为 Apple M1、3 核、7 GB 内存、14 GB SSD，标签含 `macos-15` 和 `macos-26`。标准 runner 在公共仓库的计算免费。 | 公布的磁盘规格低于当前打包器的 20 GiB 启动门槛。此仓未实跑 Mac 作业，也未取得合规同证书签名路线。大型 runner 对公共仓库也计费，本批费用为 0。[规格](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) · [计费](https://docs.github.com/en/billing/concepts/product-billing/github-actions) |
| 既有独立云 Mac 或已有 Apple 配额 | 09:35 本仓自托管 runner 的认证查询返回 403。已连接设备仅核到受控原机。09:51 核完本工作区 2 个可运行云配置，目录未列系统架构、可用磁盘、签名或费用资格。Apple Developer Program 会员包含每月 25 个 Xcode Cloud 计算小时，本项目的既有权益与余量尚无回执。 | 独立云路线待原保管人交回同一资源的 ARM64 架构、可调度时段和磁盘实测，并确认增量费用为 0 及签名兼容性。Apple 的云托管分发证书须核签名用途、身份和当前打包器兼容性。既有私钥留在原保管域。[Xcode Cloud 配额](https://developer.apple.com/xcode-cloud/) · [云托管证书适用流程](https://developer.apple.com/help/account/certificates/cloud-managed-certificates/) |

## 变更范围

对比已签 30017 的源码 `aab4e4d75cc4ed5fdf6c3332772120f204aab2e2` 与晨间候选 `96620c150de72e4e45072def39040183af283263`。完整 Git 树由 588 件变为 609 件，新增 21 件、修改 18 件、删除 0 件。与前次取证头 `3c402c63` 相比，PR #20 只变更 4 份工程文档，其中新增 1 份资源卡。桌面 Rust 有 9 路径，桌面前端及其测试有 9 路径。需回到原生平台核验的变更包含 Vision/OCR、报告页和资源打包。根 Cargo 清单、锁文件、Rust 工具链文件、前端依赖锁均保持相同 Git 对象。[源码差量](https://github.com/osszhaoke/PTDS-Rust/compare/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2..96620c150de72e4e45072def39040183af283263)

```sh
git diff --no-renames --name-status aab4e4d75cc4ed5fdf6c3332772120f204aab2e2 96620c150de72e4e45072def39040183af283263
```

## 构建预算与签名交件

固定 Rust/Cargo 1.99.1、TypeScript 5.9.3。现行打包器要求 arm64 Darwin、干净的已跟踪源码，使用 `cargo build --offline --locked -j 2`。启动可用空间至少为 20 GiB，运行中保留 10 GiB 底线和 3 GiB 交换预留。普通冷建入场另验 4 GiB 预留，即启动时同时满足 20 和 17 GiB 两道检查。20 GiB 是准入读数，当前源码的冷建峰值仍待现场记录。旧预热记录的 1.5 GiB allowance 仅适用于其受核输入。[准确打包器](https://github.com/osszhaoke/PTDS-Rust/blob/96620c150de72e4e45072def39040183af283263/tools/build-preview-macos.py) · [历史预热范围](experimental-ocr-mac-r02.json)

受管种子 ZIP 共 43,168,878 B，SHA-256 为 `2c280746e88e6ccbebbd313157814bb275a7debd1ed9f7b0fd185e76bcf0ccfc`。现行入口核 ZIP、已签主程序与两件资源，并用已验种子的公开证书身份调用原签名路线。交件须同时定位源码、配方、包 SHA-256、包内源码标记、签名验证、Vision 链接、首次打开及合成保存、重开、输出。当前源码签名成品及 Owner 产品验收均为 **NOT_RUN**。[受管入口](../../tools/build-preview-macos-30017.py) · [种子取回](mac-seed-30017.md)
