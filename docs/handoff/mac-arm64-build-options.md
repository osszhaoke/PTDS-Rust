# Mac A · 按需原生构建与签名

Owner 已选择 Mac A。CW01 从唯一候选交准确源码和受管输入。原 Ops 仅在登记的 arm64 Mac 窗口做原生构建、验签和获准运行。原机使用根外单次工作区，按既有预算和签名权限办理。独立云 Mac 的额度、磁盘和签名资格仍待证。[当前产品与候选状态](owner-workbench.md)

| 路线 | 已核能力与增量费用 | 仍需满足的条件 |
| --- | --- | --- |
| 已有原生 Mac，由原 Ops 托管 | arm64、macOS 27.2.1、Xcode 27.2（27B52）、SDK 27.2。30019 以源 `5882a33a` 在该路线完成构建及三层验签，新增费用 0。 | 每次从线上准确提交和受管种子开始，重新核对本次预算与窗口。私钥由原签名端保管。 |
| GitHub 公共仓库标准 arm64 runner | 官方规格为 Apple M1、3 核、7 GB 内存、14 GB SSD，标签含 `macos-15` 和 `macos-26`。标准 runner 在公共仓库的计算免费。 | 公布的磁盘规格低于当前打包器的 20 GiB 启动门槛。此仓未实跑 Mac 作业，也未取得合规同证书签名路线。大型 runner 对公共仓库也计费，本批费用为 0。[规格](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) · [计费](https://docs.github.com/en/billing/concepts/product-billing/github-actions) |
| 既有独立云 Mac 或已有 Apple 配额 | 09:35 本仓自托管 runner 的认证查询返回 403。已连接设备仅核到受控原机。09:51 核完本工作区 2 个可运行云配置，目录未列系统架构、可用磁盘、签名或费用资格。Apple Developer Program 会员包含每月 25 个 Xcode Cloud 计算小时，本项目的既有权益与余量尚无回执。 | 独立云路线待原保管人交回同一资源的 ARM64 架构、可调度时段和磁盘实测，并确认增量费用为 0 及签名兼容性。Apple 的云托管分发证书须核签名用途、身份和当前打包器兼容性。既有私钥留在原保管域。[Xcode Cloud 配额](https://developer.apple.com/xcode-cloud/) · [云托管证书适用流程](https://developer.apple.com/help/account/certificates/cloud-managed-certificates/) |

## 变更范围

本轮起点 `b909afa71b7f5159eaaf53c1343086a15710cd4d` 相对已签 30017 源码 `aab4e4d75cc4ed5fdf6c3332772120f204aab2e2` 增加 21 件、修改 18 件、删除 0 件。相对 30019 的准确构建源 `5882a33a8ccef627666bd7ba3a13dc8504858139`，该起点只变动阶段报告和派生工作台两件。后续研发使用候选分支的具名提交。[30017 源码差量](https://github.com/osszhaoke/PTDS-Rust/compare/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2..b909afa71b7f5159eaaf53c1343086a15710cd4d) · [30019 至本轮起点](https://github.com/osszhaoke/PTDS-Rust/compare/5882a33a8ccef627666bd7ba3a13dc8504858139..b909afa71b7f5159eaaf53c1343086a15710cd4d)

```sh
git diff --no-renames --name-status aab4e4d75cc4ed5fdf6c3332772120f204aab2e2 b909afa71b7f5159eaaf53c1343086a15710cd4d
```

## 构建预算与签名交件

固定 Rust/Cargo 1.99.1、TypeScript 5.9.3。现行打包器要求 arm64 Darwin、干净的已跟踪源码，使用 `cargo build --offline --locked -j 2`。启动可用空间至少为 20 GiB，运行中保留 10 GiB 底线和 3 GiB 交换预留。普通冷建入场另验 4 GiB 预留，即启动时同时满足 20 和 17 GiB 两道检查。20 GiB 是准入读数，当前源码的冷建峰值仍待现场记录。旧预热记录的 1.5 GiB 额度仅适用于当时的五件固定输入。[准确打包器](https://github.com/osszhaoke/PTDS-Rust/blob/5882a33a8ccef627666bd7ba3a13dc8504858139/tools/build-preview-macos.py) · [历史预热范围](experimental-ocr-mac-r02.json)

本轮已从既有发布对象取回 30017 种子 ZIP 的 43,168,878 B，SHA-256 为 `2c280746e88e6ccbebbd313157814bb275a7debd1ed9f7b0fd185e76bcf0ccfc`。Git 清单固定的两件资源分别为 9,988 B 和 1,205 B，长度、模式和摘要均吻合。Ops 已在根外用原入口验过种子。Mac 专属部分为原生 SDK、当次工作区和受托签名。[受管资源清单](mac-seed-30017-members.json) · [种子取回与打包](mac-seed-30017.md)

原 Ops 在既有授权窗口使用新的私有暂存目录，将已核 ZIP 解到当次目录后调用仓内入口。以下变量分别指本次受管 ZIP 和新建的空暂存目录。

```sh
/usr/bin/ditto -x -k "$ZIP" "$MAC_SCRATCH"
python3 tools/build-preview-macos-30017.py --seed-zip "$ZIP" \
    --seed-app "$MAC_SCRATCH/PTDS Preview.app" --verify-only
```

30019 包级和隔离合成旅程已独审通过。常规系统执行评估对原主 App 与内嵌示例均返回拒绝（退出 3），原 Architect 已撤回该准确包本轮待冻结资格。常规首开、主窗按钮经系统启动示例及 Owner 验收为 `NOT_RUN`。[同一工作台](owner-workbench.md)
