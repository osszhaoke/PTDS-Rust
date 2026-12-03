# 开源检查工具准入与边界｜D-007

本批采用原生AGENTS/CLAUDE共享入口、OpenSpec的差量规格思想、Superpowers的根因优先方法；不安装整套框架、Rulesync、额外Agent、MCP或hooks。原生Cargo/rustfmt/Clippy继续使用，产品Cargo.lock不变。

## cargo-deny
固定0.20.2 / aarch64-apple-darwin，官方发布包、sidecar及API摘要交叉核验。许可证采用Apache-2.0路径，精确文本与来源记录在本批dependency-admission；二进制在.tooling/quality/cargo-deny-0.20.2，不改全局PATH。发行方摘要不是可复现构建或恶意代码安全认证；不得把工具的安装通过变成产品通过。

当前正式入口检查macOS目标aarch64-apple-darwin；D-046候选功能集合为ptds-cli/storage、ptds-cli/live-oura、ptds-desktop/connect、ptds-desktop/engineering、ptds-auth-service/synthetic，含相关构建/开发依赖。D-046七项精确例外经负责人批准后，正式Mac依赖检查通过，准确对象与后续改动验证见本轮证据。许可证/来源/依赖政策通过不等于对所有源码、NOTICE及内嵌SQLite的专项风险完整审计。产品本身尚未选择公开分发许可证，publish=false的本地workspace只做内部检查，不能称公开发布已获许可。

普通`tools/quality.py check`固定工具、配置和Cargo.lock，--locked --offline；缺包/缺通报/过期即失败，不自动联网。`refresh`只在当前任务network授权下从官方RustSec更新本地通报缓存，记录commit、获取时间和SHA；每次不超过120秒，不包含个人内容。通报缓存最多7天（工程策略而非无风险承诺），最近commit时间也受cargo-deny控制；缺失或陈旧不得报最新安全通过。

[bans]重复版本仅警告供按影响处置，不为全绿强迫大升级；未知license/source/通报错误阻断相应准入，不自动加入ignore/exception。新的检查发现登记到OPEN_QUESTIONS，原依赖不在本轮升级。

## 后续限域试点
cargo-mutants仅规划：先纯numeric/confirmation小模块，在另获准的隔离副本、预算和准确版本下验证；不默认全仓、不开无限循环、不触冻结运行根。Python导出改包反例仍保留。proptest/nextest/规则生成器均未安装；仅有已证明的瓶颈或重复成本时另行准入。

## 官方依据（安装详情以本批实际记录为准）
- https://github.com/EmbarkStudios/cargo-deny/releases/tag/0.20.2
- https://embarkstudios.github.io/cargo-deny/checks/advisories/cfg.html
- https://embarkstudios.github.io/cargo-deny/checks/licenses/cfg.html
- https://github.com/Fission-AI/OpenSpec/blob/main/docs/concepts.md
- https://github.com/obra/superpowers/blob/main/skills/systematic-debugging/SKILL.md

不复制外部技能大段正文；此文件只有本工程采用的边界，不把外部框架默认行为变成授权。

准入差量说明：首次检查提示6条私有workspace的path依赖无版本。这是当前未发布workspace的正常本地绑定，不是产品缺陷；采用cargo-deny原生allow-wildcard-paths=true，同时将registry wildcard设为deny、unknown-git仍deny。原警告保留，未修改任何产品manifest、未降低许可证/通报保护。Unicode-3.0许可为既有unicode-ident传递依赖必需，已在原锁图中，不是新增业务依赖。

## D-011执行修复差量

quality每个模式先核准确授权argv；refresh强制network能力，早于verify_tool、目录和任何调用。check与negative-control继续离线。版本查询、metadata、cargo-deny和advisory_identity的git调用统一走共同进程组与执行证据机制，不能仅凭父进程退出或一条超时布尔宣称后代结束。negative-control只有实际命令正常终止、无越界变化，且确实输出预期banned信息时才能将非零视为预期拒绝。

准确entry使用TASK_PROFILE的execution v1：绑定Python、quality/governance/execution_support、固定工具可执行文件及必要直接依赖、toolchain.json、Cargo.lock、deny.toml、rust-toolchain.toml；check额外绑定已有advisory-refresh.json与读取的通报仓库文件。实际git与Cargo/rustup工具链必须在执行清单中逐一声明；不因位于.tooling中自动信任。

命令输出精确覆盖本轮quality报告目录、run_root/tmp、.tooling/quality下home/tmp/target以及Cargo的.package-cache和.package-cache-mutate锁文件；如实际命令还需其他可变缓存须预先明确登记，不能隐含获得整个.tooling写权。refresh还需要advisory-dbs及advisory-refresh.json的维护写集；该缓存记录可在已授权范围更新，独立尝试日志仍只能新建。所有这些路径共用完整路径与现存子树检查；规范化已固定工具链的可执行路径不授权证据路径软链。

本轮只用隔离记录哨兵验证模式分派；未执行Cargo/cargo-deny/git、未更新通报、未联网，不把这些机制测试等同真实依赖检查重新通过。原工具准入和历史结果仍为历史证据，后续产品任务须登记新候选的准确工具/输入/产物身份。

## D-030 检查范围差量
metadata与cargo-deny参数、结果scope统一读取deny.toml [graph]；检查实际workspace激活功能。live-oura先定义后解析，源码获取/候选Cargo.lock不等于准入；未完成许可/安全检查不得用于产品编译运行。Mac图不代表Windows验证。原执行授权、网络、生命周期、输入绑定、写入检测及通报时效保护未改变；不得自动增加ignore/exception。

## D-046 产品化候选图覆盖

实际scope继续统一从deny.toml读取，无需修改quality.py执行保护。新增workspace桌面/服务在metadata中显式激活；初次锁定离线正式检查因七项精确许可策略拒绝；原失败保留。负责人批准后已重跑正式入口通过。Windows仅本轮独立临时配置做metadata策略预检，不变更正式Mac目标，也不冒称Windows构建/运行。TypeScript包不在Cargo图内，另行保存npm来源/integrity/许可/通报。批准例外后必须重跑正式入口。旧Rustup/许可失败与原证据保留，仍禁止自动新增ignore/exception。
