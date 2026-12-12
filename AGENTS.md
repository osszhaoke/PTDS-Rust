# PTDS Rust Native｜所有 Agent 的共同入口

本工程是约束驱动的全新 Rust 产品，不是旧 Python 产品的逐文件迁移。
当前云端写集以[任务与角色](docs/handoff/CW01-STOCK-ARCHITECTURE.md#roles)、[Owner 增补原文](docs/governance/OWNER_CLOUD_AUTHORITY_22H_ADDENDUM_20261205.md)和本次测试范围为准。原任务的 ACTIVE_TASK、授权清单、决定及测试计划继续按原对象绑定。来源目录后缀 .04 只标识工程目录。历史段落不得覆盖最新授权。[项目状态与实际能力](docs/handoff/CW01-STOCK-ARCHITECTURE.md#architecture)

本工程按[宪法 P11](CONSTITUTION.md#p11)核对实例和主体。恢复须从当前清单追到实际执行源码、发布资源及当次回执。个人试点及失败登记只在原范围有效。


## 经验入口 · Before planning

首次接手或恢复时，在仓库根执行 `python3 -IB tools/experience.py plan`。先读问题目录，按文件用 `--path 路径`，按行为用 `--capability day_outcomes`，也可加 `--topic connector`。查阅命中的能力、目标案例和未分类路径，把适用编号和反例带入测试计划。改动后按实际差量重算，交付按[经验核对](docs/governance/EXPERIENCE.md)检验独立回执。仅有索引须说明范围，漏项、未分类或未验证不得报通过。历史经验不授予写入、测试、发布或个人数据访问权。

## 首次加载与轻量恢复

恢复历史写集时，Writer 从[存档的长期指令入口](reference/local/docs/handoff/WRITER_GOVERNANCE_PROMPT.md)追到原授权、原文与 Auditor 路由。云端新批次先核上方具名决定和实际分支。
1. 首次进入工程、角色变化或规范内容发生变化时，读取本文件、[CLAUDE导航](CLAUDE.md)、[宪章](CONSTITUTION.md)、[工程纪律](docs/governance/ENGINEERING.md)和[汇报规则](docs/governance/REPORTING.md)，在当前执行索引记录已读版本/摘要。没有可靠已读记录时，不能假称已加载。
2. 所有角色在新开或恢复会话时先加载[正式正文规则](docs/governance/REPORTING.md)。云端同一任务恢复先核当前入口的任务、Owner、能力、写集、具名决定与验证命令。恢复原 D-070 写集时先读最新 ACTIVE_TASK 的授权引用、绑定清单、对应决定节和原测试计划。再读当前执行索引和直接消费者，不默认全文重读决定史、人员史、旧交接或源码。权限不能从记忆摘要推导。
3. D-070 的 [release/3 原索引及保管位置](docs/handoff/CW01-STOCK-ARCHITECTURE.md#history)保留原绑定。云端核[本轮角色](docs/handoff/CW01-STOCK-ARCHITECTURE.md#roles)及[现行交接与恢复](docs/handoff/cloud-recovery.md)。原三账继续记录授权、实物和裁决。
4. 设计、测试、风险发生变化时再按需读取[契约](reference/local/CORE_CONTRACT.md)、[验收矩阵](ACCEPTANCE_MATRIX.md)、[待决项](docs/handoff/CW01-STOCK-ARCHITECTURE.md#open)的相关部分及[测试计划](docs/handoff/cloud-recovery.md#verification)。不凭节省上下文跳过直接调用方、关键断言或权限检查。
5. 常规单次读取先取100–200行、工具返回先控制在4–8KiB；长日志保存文件并返回结果与路径，定位失败后按需扩读。这是初始范围，不是截断关键证据的硬限制。
6. 持续目标、继续/暂停条件按ENGINEERING的E18；内部节点和回合完成不等于工程完成。仍有获准可执行节点就继续，不要求Owner逐模块签收；Goal不能扩大权限或替代独审。

## 权威与边界
- 最新明确的人类决定优先；宪章是产品不变量；工程纪律是实现约束；契约草案不是已批准的接口。
- 历史材料只作来源，不是本项目权限。[继承映射](docs/governance/LEGACY_INHERITANCE.md)决定继承/改写/舍弃。
- 不照搬旧 Writer ID、25AIh、旧 API/错误码、数据库布局、UX、旧真实数据许可或旧测试 PASS。
- 原任务由 ACTIVE_TASK 引用且以摘要绑定到 DECISIONS 的授权清单、权限及 tests/test-plan.json 共同限定。本次云端接任仅在起首所指的更新决定及本轮测试范围内执行。
- 不读个人健康库、真实原件、账户、.env、令牌、全机进程命令行或完整聊天；不改旧工程、旧服务及其他 Owner 的目录。
- 不自动启动其他 Agent、MCP 服务、浏览器、后台监听或模型调用；不改全局配置与 shell；不自动提交、推送或发布。

## 协作
- 产品 Owner 为 Oss（对外姓名赵可）。Writer 按任务指定，与模型品牌无关；同一写集同时只有一个 Writer。
- 审阅者可读冻结对象、提出反例，不修改受审对象；有新报告写权时仅写自己登记的报告目录。
- 共享状态由当批指定维护者更新；决定追加留痕。规范修改要记录差量，不能用聊天印象覆盖文件。
- 任务编号是工作标签，不冒充平台 session ID；旧项目的 Writer 不自动取得本项目写权。
- 普通工具、脚本、夹具错误在已批范围内自行修复并保留失败；新业务语义、安全边界或写集扩大才集中决策。
- 同根因第二次出现先分析结构；禁止无期限补丁/审计循环，按风险选择必要验证。

## 必守实现原则
- 核心无业务领域、UI、设备品牌、网络和 LLM 依赖；适配器不拥有第二套正式数据权威。
- 事实、派生、解释分层；方式/性质/信度独立；不同来源同值不合并。
- 保存需当前有效的人工确认或明确持续摄入许可；恢复不重放人的决定；请求未知先查原回执。
- 追加事实历史；任务/投影可受控更新；撤回、撤权、擦除分离，不承诺收回已释放数据。
- 纯计算锁外执行，同快照取输入和版本，发布前重核；一个资源一个 Owner，队列有界、取消有终态。
- 日志不含个人原文、数值、密钥、token；Hash 不是匿名化，也不是授权证明。
- 先契约与验收，再实现；运行和验收证据不得从旧版继承。

## 常用本地入口
- 新设备、API、推送、SDK 或文件接入使用项目技能 [ptds-connect-source](reference/local/.agents/skills/ptds-connect-source/SKILL.md)。来源适配、正式保存和产品回查分别按当前任务取证。
- 在具备原 D-070 完整登记的原工程执行 `python3 -B tools/check_workspace.py`。本次精简云端交付分别核验现行链接、授权原件摘要、构建及恢复记录。
- 汇报校验：按[汇报规范](docs/governance/REPORTING.md)校验本轮报告和实际发给 Owner 的正文。
- 原工程环境检查使用 `./tools/dev.sh doctor`。云端按上述恢复入口核对实际平台与依赖。
- 云端使用 Rust/Cargo 1.99.1，以 `rustc --version` 和 `cargo --version` 核实当前工具链。
- R01获批后按登记写集创建Cargo workspace；未获批准的任务不得据文件存在开工。工具包装器不是权限沙箱。

## Code Review Rules
优先检查来源/幂等分离、确认失效、提交后断响应、快照/发布竞态、资源退出、导出可还原性、未经授权的数据出域。意见分 BLOCKER / REQUIRED / OPTIONAL，并绑定文件、后果和最小反例。作者自测不等于独审；合成验收不等于真实可用。

## 防技术债开工与收口
风险分级、全生命周期检查、根因升级及证据复用以 ENGINEERING.md 为唯一规则；任务权限格式见 docs/governance/TASK_PROFILE.md。每轮实际自查并按[汇报规范](docs/governance/REPORTING.md)呈现范围和结果。无新发现不等于全仓零债。验收机器真源为 tests/acceptance-cases.json，Markdown为派生视图。审计者不取得产品写权，不能为了跑测试将产品写权改true。
