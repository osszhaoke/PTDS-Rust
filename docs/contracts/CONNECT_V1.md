# CONNECT/1 — D-046 合成产品化契约

本版落实[宪法 P11](../../CONSTITUTION.md#p11)。连接层分别持有不可由 UI 替换的软件配置、节点 Vault 及 Store 许可回执。缺配置按来源返回；跨节点的连接号和代次不能放行读取或提交。

本片仅独占合成环境。真实服务、真实 Oura/WHOOP、本人试点、第二用户及发行均未启用。普通宿主通过 Rust ConnectService 和结构化 DTO 调用；前端不解析 CLI、不保存正式健康事实、不持有共享 client secret。

## 空间及关系

新空间 schema7 / contract0.8.0 / JSON-PACKAGE7 / BACKUP7 / AssetProfile3。connect_app、connect_policy 为不可变版本快照；connect_connection 按 TOKEN 任务绑定 provider/app/policy/installation/connection/generation。旧 schema6 及历史候选不迁移。空间 profile 必须与已验证宿主发行配置一致；单独构造 JSON profile 不取得运行许可。

连接代次、数据来源及健康记录版本分别管理。相同当前版本不增加观测，变化追加版本，不同连接同值不合并。Oura 新登录无可靠 subject 时产生独立连接。WHOOP 本轮仅自造睡眠投影响应，通过稳定合成 subject 与刷新链验证身份；真实 WHOOP 无启用入口。WHOOP 原始毫秒字段严格转换为秒，保留原响应字节与 /records 定位，不伪装 Oura 或 CSV。

CHECK 首先撤销本会话旧检查能力，再做凭据、配置和网络前置核验；成功只形成无正文检查结果。SAVE 需要当前检查和本人动作经可信 Rust 宿主转换的准确一次性 Action。自动窗口点击仅 ENGINEERING，不能登记本人验收。有效期届满引导重新 CHECK，不静默延时。

## 两条网络路径

授权码和令牌只走有限认证服务；健康正文仅从固定合成厂商直接到本机 Rust。服务只接受固定认证端点，不提供健康代理或任意 URL。服务接触令牌，不能宣传为技术上没有数据访问能力。生产 HTTPS 回调、运营主体、真实应用配置和 N015 在部署前另决。

安装持有证明使用已准入 AWS-LC Ed25519，请求签名绑定操作、服务尝试 ID/nonce、provider/app/version、安装公钥、空间/主体/分支、连接代次及本地请求。服务只在先持久化消费意图后调用厂商一次。令牌交付先加密落盘；ACK 绑定摘要后清除交付缓存。结果未知只查原尝试，不能盲重放 code/refresh。刷新验证上一代凭据摘要和安装/空间/连接所有权。

认证服务使用 AES-256-GCM 有界日志（单实例 Owner；非健康 Store），禁止明文兜底。认证等待 5 分钟、交付最多10分钟、防重放记录24小时；这些期限不是健康资产TTL。精确计时、撤销与重启例外以最终受测运行证据为准，不凭本说明宣称已完成。

## 读回、携带及恢复

所有敏感查询仍 READ_WITH_AUDIT。OAuth、运行配置或同步许可失效不能删除历史或关闭已获准导出。包7包含 app/policy/connection 与既有来源、原件、确认、任务、回执、事实版本、审计的完整集合。SHA-256只能检验字节或相对可信源身份，不能证明整包及全部自声明摘要均被重写后仍为原始全集。

加密备份恢复复用原供钥预检流程：错误口令/身份/确认供钥零次；通过预检后、创建目标前一次供钥和读回核验。新分支只恢复资产，不恢复 token、OAuth state、CHECK 或活动许可。平台本地保护与独立恢复介质分开；当前窗口使用明确标记的虚构恢复介质，仅合成工程。

## 宿主和界面

Tauri 单一共享前端，菜单分析→数据→接入，默认分析。本片仅菜单壳、连接、确认、回查和资产操作；分析未实现时明确显示未实施。UI调用固定 IPC 动作，挑战绑定主窗口、operation/request/challenge；不接受 confirmed=true 或调用者提供任意数据库路径。

宿主有一个 Store Owner、容量8的动作队列、取消标记和正常退出 join 条件。网络有截止、字节上限及取消轮询；平台凭据不进入 JS/argv/普通日志。Mac 实际窗口、服务、进程终态与 Windows 验证分列。Windows 当前 NOT_RUN，不能以 Mac 构建或截图代签。

## 当前支持域

沿用512MiB受控存储、单窗最多7日/2000记录/总响应10MiB/单页1MiB/每集合32页。前端只读有界页；不重跑3650日窗，也不引用旧性能作为新候选性能通过。认证尝试总数1000、在途64、每安装在途1；来源每分钟10新尝试、应用100。单令牌响应64KiB；服务本机单进程串行，不宣称分布式限流、恶意同用户沙箱或公网运营能力。

## 本轮有限状态差量
新 OAuth 的 WHOOP 同主体续接明确标为 REAUTHORIZE，服务核对既有安装/连接与已得 subject 后才交付新代次。Oura 不做此合并。原请求 PENDING 可在同会话用 STATUS 取得已缓存交付再正式发布；本地终态 DELIVERY_UNKNOWN 不被篡改为成功，须先回查再明确重新认证。ACK 仅在本地凭据读回且 TOKEN PUBLISHED 后发送。
每次重新 CHECK 先失效旧检查；仍存在旧前台保存许可时，复用明确 GRANT_REVOKE 确认后再检查新范围，不默续旧许可。窗口保存失败不制造半包，历史不变；查询以原正式请求为准。
服务空闲也执行到期清除；无变化时不反复写加密日志。最多1000连接元数据，活动连接保留至撤销，撤销后24小时清除；过期尝试不能重生。旧尝试过期后的断开通过同持有证明的新撤销挑战完成，不换票。
当前实现和验证状态以本轮 EXECUTION_RESULTS/验收映射为准；此契约文件不是独审接受。

原服务尝试墓碑已过期/不存在的STATUS明确为DELIVERY_UNKNOWN，不推导未发生。本地TOKEN已PUBLISHED而远程ACK墓碑过期时，本地原回执不变，额外标记service_delivery_ack=EXPIRED_OR_UNKNOWN；不冒称ACK成功、不重放换票。最终本机网络组件和当前profile恢复回归见本轮执行结果；网络版原生窗口仍待验证。

## D-058｜Provider字段投影共同规则
每个Provider的可用集合和请求字段由其版本化能力契约决定；共同传输层校验Provider × Collection准确获准投影，不能默认某一品牌、合并白名单或采信调用者任意字段。PROVIDER-SERVICE/1本次仅收敛既有规则：Oura activity=id,day,steps,timestamp；Oura sleep=id,day,total_sleep_duration,bedtime_start,bedtime_end,type；WHOOP合成sleep=id,day,start,end,sleep_duration_milli。WHOOP activity、Garmin和未知厂商拒绝；WHOOP真实模式仍拒绝。严格字符串投影拒绝遗漏、重复、额外字段及注入。
新增厂商必须同时验证集合/字段、对应解析器、合成或真实准入、请求许可与保存范围一致，以及错厂商/集合/字段反例。字段生成与传输校验共用provider_api::requested_fields；Oura-only fields兼容入口仍仅供既有Oura解析/传输使用。此规则不改变scope、保存指标、schema8/contract0.9.0/包8/profile4或认证权威，不提前实现Garmin。

## D063｜有限生产安装与非秘密日期挑战

release/2、schema8、profile4和包8不变。离线签名工具使用既有AWS-LC及canonical规范字节，不复用InstallationKey的ProofRequest协议。配置安装仅验真/预览/明确确认/原子发布，不代表外部权利或CHECK/SAVE。不同app/policy/service关系不能自动迁移；旧空间不被配置重标。正式公钥另行批准，工程钥被拒绝。

INPUT_COMPLETED_DAY只承载非秘密YYYY-MM-DD，以challenge/request/operation绑定一次当前宿主输入，120秒上限，错绑定/取消/过期不生效。CHECK先调用共同cancel_check，再显示日期；Rust验证日期后生成原CHECK确认，SAVE语义不变。口令不进入此IPC。配置安装后退出重开，旧CHECK/保存许可不自动恢复。管理员输入Owner/权限见CONNECT_PRODUCTION；实际部署未运行。
