# 验收矩阵｜机器清单派生视图

由 tests/acceptance-cases.json 生成；禁止双份手改。历史结论和准确证据仍在清单及冻结包，针对性独审不等于整项全覆盖。

| ID | 主题 | 正例 | 反例 | 本轮状态 | 复审 | 本人 |
| --- | --- | --- | --- | --- | --- | --- |
| A01 | 核心与终端/领域解耦 | 两个非医疗资源分别1500ms→1.5s、123.45cm→1.2345m，同算子；离线运行核心 | 插入设备/医疗专用core分支或core网络/SQLite/UI依赖，依赖图/静态边界断言必须拒绝 | HISTORICAL_R01_ENGINEERING | NOT_RUN | NOT_RUN |
| A02 | 事实/派生/解释分层 | CSV候选、正式observation、SCALE_RATIO run类型和引用分明；解释生产器明确未实现 | typed DTO将候选/interpretation送formal save，缺确认或错误层级必须拒绝；不能只靠UI遮挡 | HISTORICAL_R01_ENGINEERING | NOT_RUN | NOT_RUN |
| A03 | 不同来源同值保留 | 两次选同字节CSV、同文件两同值记录均有独立source/obs；显式correct仅追加所指obs revision | 故意Hash或metric+time去重、隐式修订跨来源记录，计数与ref断言抓住 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A04 | 请求重试与主动重复导入分开 | 同request同command摘要两次调用仍一receipt；主动新选入新request形成新source | 将新选入当重试吞掉，或同request再造来源，断言失败 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A05 | 方式/性质/信度独立 | CSV+SYNTHETIC+DECLARED组合保留三维；纯策略用合成对象模拟REAL/UNKNOWN并明确分区 | 文件名REAL/DEMO诱导nature、trust随SYNTHETIC改写、运行入口接收REAL，均拒绝 | HISTORICAL_R01_ENGINEERING | NOT_RUN | NOT_RUN |
| A06 | 原字节和真实位置 | BOM+CRLF/LF+quoted多行+空行+末行无换行，spans加BOM恰好覆盖全部字节；冻结后换文件保存仍原字节 | 库逻辑行冒物理行、尾引号容错、UTF16/非法UTF8/NUL/孤CR、保存重读新文件，均拒绝 | HISTORICAL_R01_ENGINEERING | NOT_RUN | NOT_RUN |
| A07 | 未经确认不写正式数据 | 预览/取消无formal行；合法子集只写选择obs但完整BLOB保留且预览明示；确认后同事务写入 | 一坏行即整批拒绝不能排除坏行后保存；空选集、自动preview-save、未展示完整原件保留范围均失败 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A08 | 过期确认拒绝 | 主体/会话/代次/候选/选集/字典/策略/epoch/request/操作/TTL均绑定，排队后提交重核 | 逐一替换任一绑定、创建15分钟/确认60秒到期、系统时钟回拨或confirmed=true均不得通过 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A09 | 提交后响应丢失 | COMMIT成功后harness断响应，新进程原request查到同receipt，计算失败仍显示已保存 | 自动换ID重发或误报未保存导致重复；查询不可用却把空值当可重试，断言失败 | TARGETED_REGRESSION_PASS | ACCEPT_TARGETED_FIXES_ONLY | NOT_RUN |
| A10 | 同ID异内容 | 同ID同摘要只读原结果；同ID改选集/字段为REQUEST_CONFLICT，原receipt不变 | 覆盖旧receipt或已提交后因原确认过期而重新执行，均失败 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A11 | 原子提交 | 正常一次事务含BLOB/source/obs/confirmation/receipt/data_revision；注入前中断回滚无半包 | 真实SQLite页上限FULL、独立连接BUSY、约束失败、COMMIT结果不明，必须分别NOT_COMMITTED或UNKNOWN而非假成功 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A12 | 单空间单写者 | 两个真实子进程同物理空间第二宿主拒绝，软链别名同样拒绝/归一；旧进程退出后新宿主可取锁 | PID文件代锁、锁文件删除替换、硬链接DB或别名绕过，必须拒绝 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A13 | 正常退出与真重开 | quit及EOF分别排空join/close/unlock，wait真退出；新PID同库原件/来源/obs/receipt/run读回一致 | Store对象重建、只换session、SIGKILL=-9冒正常退出、残留自有worker均不得通过 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A14 | 崩溃恢复不恢复授权 | 合成进程崩溃后SQLite恢复已提交receipt；未完job为INTERRUPTED；旧preview/confirm失效 | 重启自动SAVE/EXPORT/RESTORE、恢复授权token、自动重算冒新许可，均失败 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A15 | 精确计算与规则版本 | 1500→1.5、123.45→1.2345；0.0005ms→0且rounded、0.0015ms→0.000002；负半点core正确；版本refs完整 | 输入7位小数拒绝；q=0除零、最大值乘1e6溢出；二次舍入/float/隐藏rounded必须被断言抓住 | HISTORICAL_R01_ENGINEERING | NOT_RUN | NOT_RUN |
| A16 | 缺失/冲突/未知/区间 | 无输入/MISSING/UNKNOWN无数值；两独立同值也CONFLICT并留全部refs；明确选一ref可计算 | 缺失填0、取最新、UNKNOWN当False、把<5/[1,2]变5/1，必须拒绝；区间首期整批UNSUPPORTED | HISTORICAL_R01_ENGINEERING | NOT_RUN | NOT_RUN |
| A17 | 快照与陈旧结果 | 同快照取内容和revision；发布前无变化才current；更正/撤回/新增候选交错使旧run STALE | 内容与版本分时取、只查旧refs漏新来源、旧run覆盖current、撤销后发布，均失败 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A18 | 时间与性质分区 | INSTANT按UTC微秒比较，DATE原日期+offset独立；UNKNOWN不补时间；同nature计算 | offset字符串排序、DATE当午夜、缺观测时间补recorded_at、-00:00/闰秒/DST命名时区/跨nature混算拒绝 | HISTORICAL_R01_ENGINEERING | NOT_RUN | NOT_RUN |
| A19 | 本地访问与审计边界 | 数据页/原件/receipt/内部计算捕获各有scope与持久事件；同DTO30秒同epoch重绘可复用；外部通道拒绝；D-005：BUSINESS预算满仍可新鲜确认MAINTENANCE原子审计导出 | 审计写失败仍交TTY/worker/sink、越scope、revoke先执行仍释放、刷新当重绘豁免或采样均失败；999968阈值、并发第二导出、审计FULL零释放、staging中断及恢复新确认必须验证 | TARGETED_REGRESSION_PASS | ACCEPT_TARGETED_FIXES_ONLY | NOT_RUN |
| A20 | 三种撤销动作有别 | 撤回追加版本保历史，session-revoke不删观测且阻未释放DTO；erase/external-grant为NOT_SUPPORTED | 撤回显示已物理擦除、撤权删除obs、擦除intent伪完成/重放授权，接口和状态断言拒绝 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A21 | schema身份与打开 | create-only与open-existing分离；schema1同库重开；同schema backup恢复到新目录逻辑一致 | 缺库open暗建、未来schema先写PRAGMA再拒、只拷.db漏WAL、覆盖原目录恢复均失败 | TARGETED_REGRESSION_PASS | ACCEPT_TARGETED_FIXES_ONLY | NOT_RUN |
| A22 | 公开导出与重建对照 | 完整JSON包重建obs全部版本/source/refs/原件/定义/run/receipt/audit cutoff；CSV+manifest标有限且可绑定JSON包；D-005：BUSINESS预算满仍可新鲜确认MAINTENANCE原子审计导出 | 丢来源/历史/关系、损坏原件Hash降级、缺清单/路径遍历/重复ID、把CSV当完整恢复、恢复人的授权均拒绝；999968阈值、并发第二导出、审计FULL零释放、staging中断及恢复新确认必须验证 | TARGETED_REGRESSION_PASS | ACCEPT_TARGETED_FIXES_ONLY | NOT_RUN |
| A23 | 有界资源与10倍规模 | 固定1k/10k和累计100k测量；支持域内队列/预览/worker有界，cancel/quit达终态，报全部样本；D-005：BUSINESS预算满仍可新鲜确认MAINTENANCE原子审计导出 | 上限+1字节/记录、超字段、队列第33条、审计上限、锁内长计算/无界全历史读取必须拒绝或暴露目标失败；999968阈值、并发第二导出、审计FULL零释放、staging中断及恢复新确认必须验证 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A24 | 日志最小披露 | 日志/审计仅必要阶段/类别/不透明ID；CLI授权显示原值与非敏感日志分流 | 合成哨兵原文/数值/token/完整路径/内容Hash嵌入错误、panic或trace，日志泄漏即失败 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A25 | 人与工程确认区分 | 无TTY拒人工保存；TTY交互只记INTERACTIVE_UNVERIFIED；工程驱动全记ENGINEERING；Oss实际反馈单列 | script/PTY/自动SAVE或TTY存在就标HUMAN，或发行CLI暴露工程绕过，均失败 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A26 | 独立依赖与许可 | 精确版本/feature/锁文件/包校验/许可NOTICE与build脚本可核；首次联网准入与后续locked offline分开 | 未审直接/传递依赖、滚动latest、旧Python回退、缺包自动联网、SQLite内嵌未达修复门槛均阻止准入 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| A27 | 批准与证据层次 | Writer/写集/合成run根/命令白名单和同版manifest绑定；实现/运行/作者/独审/本人分列 | 文档/安装PASS或旧结果冒Rust产品完成、未知session用任务标签代替、未批准执行必须阻断 | TARGETED_REGRESSION_PASS | NOT_RUN | NOT_RUN |
| L01 | 真实数据加密/密钥/备份与擦除覆盖验证 | 单独获准后按准确契约和真实平台验证 | 不得由R01合成CLI结果推导完成 | NOT_IMPLEMENTED_NOT_RUN | NOT_RUN | NOT_RUN |
| L02 | 外部grant撤销与已释放响应竞态 | 单独获准后按准确契约和真实平台验证 | 不得由R01合成CLI结果推导完成 | NOT_IMPLEMENTED_NOT_RUN | NOT_RUN | NOT_RUN |
| L03 | 持续设备摄入许可、断开与逐批对账 | 单独获准后按准确契约和真实平台验证 | 不得由R01合成CLI结果推导完成 | NOT_IMPLEMENTED_NOT_RUN | NOT_RUN | NOT_RUN |
| L04 | 移动本地宿主、离线和挂起恢复 | 单独获准后按准确契约和真实平台验证 | 不得由R01合成CLI结果推导完成 | NOT_IMPLEMENTED_NOT_RUN | NOT_RUN | NOT_RUN |
| OA01 | explicit scope and separate OAuth/local-save permission | explicit scope and separate OAuth/local-save permission | cancel, missing scope, omitted scope all-request prevented; no implicit save | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| OA02 | state/PKCE/target binding | state/PKCE/target binding | wrong/reused/expired state, incorrect verifier, changed space/generation rejected without token request | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| OA03 | single-use refresh ownership | single-use refresh ownership | one owner only; lost response or save failure UNKNOWN/reauth required, no blind old-token retry | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| OA04 | minimal projection and source bytes | minimal projection and source bytes | only requested fields; unexpected sensitive fields not logged or silently saved; exact projected response bytes and locators | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| OA05 | source and retry identity | source and retry identity | same vendor ID/version no duplicate; changed version append; different IDs with same value distinct; new connection not auto-merged | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| OA06 | complete window | complete window | cursor loop, page cap, truncated body, second-page error, empty page with nonempty cursor cannot report full success | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| OA07 | atomic commit and unified query | atomic commit and unified query | wrong kind request collision including early-retry branch rejects; committed response loss returns original receipt after recovery | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| OA08 | pause/revoke race | pause/revoke race | permit invalidation before publication rejects late response; no later commit; no resumed authorization after restore | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| OA09 | audit release gate | audit release gate | audit unavailable hides receipt/source/export; warning allows necessary audited status within reserve | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| OA10 | encrypted persistence | encrypted persistence | synthetic canaries absent from DB/WAL/SHM/temp/backup/log bytes; wrong key and tamper reject; this is bounded evidence not all OS-memory proof | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| OA11 | isolated restore and key ownership | isolated restore and key ownership | manifest values vs internal authorities, broken key media, branch isolation; old OAuth/confirmations inactive | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| OA12 | erasure and portable data rights | erasure and portable data rights | approved artifact/key/backup inventory, no false universal erase, allowed retention/export matches confirmed vendor basis | ENGINEERING_SYNTHETIC_INVENTORY_ONLY | NOT_RUN | NOT_RUN |
| OA13 | whole-set export | whole-set export | remove/duplicate/replace source, vendor history, grant, task, receipt or audit rejects; external trusted digest conditions explicit | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| OA14 | true resource exit | true resource exit | foreground process/owned receiver/HTTP cancellation terminal, no service auto-restart or late writes | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| OA15 | bounded first journey | bounded first journey | synthetic two-field seven-day fixture, explicit save/read/source/export/restore/reopen; targeted affected shared checks only | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| OA16 | real enable gate | real enable gate | O1/O2 and independent review pass plus actual owner scope/registration/retention/callback; login by person, no secrets or health values to AI | NOT_RUN | NOT_RUN | NOT_RUN |
| OA17 | human usability | human usability | clear required action/confirmation value, auto receipt lookup; feedback closes C-UX-001 only within new interaction scope | NOT_RUN | NOT_RUN | NOT_RUN |
| OA18 | new path performance evidence | new path performance evidence | bound raw/page/event memory and cancellation latency on fixed fixtures; measured results only; not old C/Paddle/OpenWearables PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A01 | 人工真实登记与Agent执行分离 | 真实本人任务只有明确批准+独审/门禁/准确对象时可登记；Agent产品执行关闭 | 缺决定/旧权限/借合成命令真实运行/伪填false/Agent写或调用API均拒绝 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A02 | 依赖准入与产物身份 | 精确lock/features/license/NOTICE/build/advisory验证，锁定离线构建再绑定消费产物 | 未知许可/版本漂移/缺包联网/旧二进制消费/新增ignore拒绝 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A03 | 新空间与admission | create-new schema5/0.6.0，独立根/profile/有依据的义务正确 | 旧schema4/C/B1根不写；软链/翻转nature/CSV或OCR借REAL准入拒绝 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A04 | TLS/端点/头/大小 | 受控本地TLS fixture证书验证、正确方法端点与User-Agent、边界大小通过 | 坏证书/host/重定向/代理/额外端点/大body/压缩扩展拒绝；无凭据出域 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A05 | 超时/取消/单Owner退出 | 正常200、非200、慢DNS/慢body取消达到终态，进程真实退出 | 超时后晚到写、残留owned任务、默认HTTP重试均失败；强清理不当正常 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A06 | OAuth回调 | 本人触发/工程虚构state，正确单次回调可进入换票；取消关闭listener | 错误/过期/重复state、重复参数、错误Host/path/method、超头、端口被占：换票调用0次 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A07 | scope与客户端认证 | 明确daily+S256；显式返回daily或RFC缺省推定分开记录，secret本机Vault | 漏scope/扩大scope/从callback猜权限/PKCE当免secret/默认全部scope拒绝 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A08 | 安全输入与opener | 虚构secret/recovery双输入、取消/EOF恢复echo；URL内存交OS，不入argv | 无TTY/明文fallback/不匹配口令/固定合成口令到REAL/诊断含秘密哨兵失败 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A09 | 令牌结果未知 | 持久intent→Vault写/读回→PUBLISHED；提交后审计恢复可查原请求 | 换票/refresh断响应、Vault保存失败、审计失败：不重试旧token、不假成功、不换ID | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A10 | 字段与日期 | 两集合准确fields，vendor day/原offset/逐段睡眠保留；边界七日和完整空结果有正例 | extra字段/duplicate key/越窗/未知日边界不正式保存，不全文日志、不补午夜/零值/合主睡眠 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A11 | 完整分页集合 | 两集合终页、含空完整窗口，先完整再一次原子保存 | 页2失败/循环cursor/32页+1/10MiB+1/2000+1/缺集合/截断不能报告完整且无半包 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A12 | 独立保存许可 | 官方登录不取数不保存；另行明确许可绑定准确window/profile/截止 | 无许可/过期/旧session/跨profile许可/变更范围的晚到发布拒绝 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A13 | 身份与版本幂等 | 同vendorID同版本不重复观测；变化/回到旧值追加；不同ID同值独立 | 跨操作request冲突含提前返回分支拒绝，不造别名/吞独立来源 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A14 | 保存后原请求状态 | COMMITTED后立即同会话/重开均同一回执，持久优先 | 响应未知不变PENDING/ABSENT假结论；审计失败无DTO，沿原请求恢复 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A15 | 控制竞态 | 先有成功提交正对照；暂停/撤销/断开已生效后零新提交 | 延迟响应/旧许可/重开自动同步拒绝；控制审计失败关闭能力并显式UNKNOWN | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A16 | 恢复与凭据隔离 | 新密钥/branch/epoch，A合法重开、B明确新授权互不影响；新库元数据来自权威 | 复制改写旧TOKEN/不同scope/旧代次/历史状态不明/审计失败拒绝；不影响原分支凭据 | ENGINEERING_FIXED_AWAITING_REAUDIT | NOT_RUN | NOT_RUN |
| O3A17 | manifest独立交叉验证 | profile/nature/有依据的义务/space/principal/revisions/contract/schema/branch与DB逐项一致 | 每项篡改/替换、重算包内Hash仍拒绝；目标创建前失败；恢复不续有依据的义务/许可 | ENGINEERING_FIXED_AWAITING_REAUDIT | NOT_RUN | NOT_RUN |
| O3A18 | 包5完整集合 | 正常导出重建与可信源对照通过，旧包4只读结果不变 | 删改重复source/page/version/permit/admission/receipt/job/audit/历史链拒绝；一致重写无可信源只能UNVERIFIED | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A19 | 审计与必要容量 | 新增元数据实际最坏成本计量，边界普通写拒绝、必要维护回查可用 | 注入审计/存储满零未审计释放；真实磁盘耗尽未跑则不报已验证 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A20 | 秘密/备份/携带 | SQLCipher DB/WAL/临时/备份/日志虚构秘密哨兵及普通包无账号能力 | 错误恢复介质/篡改/丢钥拒绝，无明文兜底；新平台不恢复凭据许可 | ENGINEERING_FIXED_AWAITING_REAUDIT | NOT_RUN | NOT_RUN |
| O3A21 | 长期资产与明确删除义务 | 超过首次提交七天、重开、重新授权及恢复后历史仍可审计读取；用户主动清退有独立确认与原请求回查 | 默认七天TTL、OAuth过期删历史、撤销同步许可禁止正常历史读取、未获确认清退均拒绝 | ENGINEERING_FIXED_AWAITING_REAUDIT | NOT_RUN | NOT_RUN |
| O3A22 | 合成完整前台旅程 | 新空间→秘密哨兵→callback→另行许可→完整sync→query→export/backup/restore→退出/新PID读回 | 退出有returncode+owned group终态；旧许可不恢复；工程PTY不标HUMAN | ENGINEERING_FIXED_AWAITING_REAUDIT | NOT_RUN | NOT_RUN |
| O3A23 | 非CLI结构化复用 | 同一库flow由非TTY测试调用，状态/action/request绑定一致 | 禁止GUI解析打印、复制OAuth/保存规则，平台适配可替换且无明文fallback | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A24 | 有界资源测量 | 固定Mac/编译/fixture量度大小上限、取消≤2s/退出≤5s目标与最坏观测 | 未达目标如实FAIL/未达；不用旧Paddle/C性能顶替或无限扩大基准 | ENGINEERING_FIXED_AWAITING_REAUDIT | NOT_RUN | NOT_RUN |
| O3A25 | 有限独立审阅 | 独立Auditor核新网络/回调/秘密/profile/包/人工登记及必要旧修复消费者 | Writer不自签独审；重要越权/恢复/一致性缺陷不得进真人 | NOT_RUN | NOT_RUN | NOT_RUN |
| O3A26 | 实际连接与投影/日期 | 本人私有操作新应用/空间，核正确两集合七日/投影，回传状态/计数 | G01-G05未通过不启用；G06未核不称完整；Agent不读真实响应/截图/secret | NOT_RUN | NOT_RUN | NOT_RUN |
| O3A27 | 本人旅程和资产边界 | 本人核COMMITTED/本机值/重开/停止/断开/获准备份恢复及清退，反馈可理解性 | 登录成功或空页面不能替代正式保存；未实际触发厂商异常保持NOT_RUN，不强凑账号故障 | NOT_RUN | NOT_RUN | NOT_RUN |
| O3A28 | 连续历史与增量 | 首批七已结束日；后续新日期/重叠窗口同空间累积，同ID同版本幂等，改变追加，不同来源独立；缺日不补零 | 重开重置、增量覆盖旧事实、按日期吞独立ID、未知提交换ID拒绝 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A29 | 长期查询分析基础 | 分页稳定覆盖全集，按字典/规则版本引用历史观测；同快照重建及分析输入一致 | 只保留最新卡片值、历史页遗漏、旧定义被覆盖拒绝 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| O3A30 | 累积容量与恢复 | 合成N=365个日窗、10N=3650个日窗串行累积，记录总页/版本/原字节/审计大小与资源耗时；完整导出恢复核全集 | 容量阈值先拒绝新增写但保留旧数据与必要审计导出；超过512MiB支持域必须显式报告范围不足，不删旧数据或分割后冒称完整 | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA01 | 准入拒绝 | 缺依据/过期或换候选/仅profile与Readiness=true，网络调用0、健康写入0；有效已审范围加本人动作正对照 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA02 | CHECK与SAVE | CHECK可授权访问但Store commit拒绝；无CHECK结果/移植结果/旧会话SAVE拒绝；同会话匹配检查+确认正对照 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA03 | 生产测试隔离 | 生产禁止自造凭据/测试CA/URL override；fixture不能读生产Vault或指向私有根；记录哨兵0调用 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA04 | 登录与回调 | 取消、拒绝、超时、错state/重复/超限/精确Host-path-port不符无换票；PKCE及正常回调 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA05 | scope | 缺daily/显式不足拒绝；文档允许省略scope只按已请求daily和TOKEN来源记录，不伪称厂商显式返回；CHECK再核实际可访问范围 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA06 | 检查不留正文 | 虚构敏感哨兵遍历本任务文件、stdout/stderr/日志/异常；CHECK只有非正文状态和必要凭据，零观测/原件；退出清除受控buffer | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA07 | 严格投影与日期 | 两集合字段、日期端点、缺失/空页、超范围字段、非法数值；超域拒绝，不过滤后声称完整；七个已结束厂商日期无接收时刻补造 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA08 | 完整窗 | 分页重复游标/顺序/超页超字节/末页失败不半包；完整空窗正确不补零 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA09 | 确定性版本 | 同当前版本不增观测、变化追加、回旧值追加、不同连接同值独立；重授权不重置历史 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA10 | 未知结果 | 提交前故障回滚，提交后断响应同原request回查；token单次刷新未知不重发；不能自动换ID | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA11 | 许可竞态 | 过期/暂停/撤销后晚到页不能提交；网络与解析不持写锁 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA12 | 正常退出重开 | 小旅程真实进程exit/wait/组终态；历史保留、旧许可不自动恢复；强清理另记失败 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA13 | 性质闭包 | REAL模拟类型经事实/更正/纯计算/结果/JSON/CSV/备份恢复一致，REAL/SYNTHETIC不混组；不改变测试数据自造分类 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA14 | 版本兼容 | 旧5空间误开新生产入口在写PRAGMA前拒绝，旧SQL/旧包保护保持；包6不能冒称5 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA15 | 集合完整性 | 正常包及未改副本通过；删除/替换确认、CHECK结果、许可、回执、版本、审计，重算自声明仍关系拒绝，具体原因核验；外部摘要另测 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA16 | 恢复隔离 | manifest真实权威身份/profile/版本交叉核验；新branch/epoch/session；旧token/state/活动许可不能复活 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA17 | 密钥消费者 | 错误口令/取消供钥0、合法1；同目标重试；未知/已有目标不误删密钥；仅新域适配影响的回归 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA18 | 历史权利 | OAuth失效/本地暂停/断开不删历史不禁读；明确删除与合同义务独立操作，不自动TTL | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA19 | 清退消费者 | profile2/schema6下已接受日志3正反例少量回归，无重做平台；原数据/包物理身份保护 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA20 | 容量维护 | 沿原上限与预留公式做边界夹具，新增拒绝、受审计旧查询和携带可用，无全规模重测 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA21 | 测试与工具 | 准确新根/新产物/固定工具锁图、fmt与Clippy；新storage测试必须实际被执行，旧全量配方不启动 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| RA22 | 独立审阅 | 对新准入/生产fixture隔离、性质/schema6包、CHECK/SAVE及安全输入直接消费者有限独审 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | NOT_RUN | NOT_RUN | NOT_RUN |
| RA23 | 本人真实CHECK | 外部门禁与准确候选独审已通过，负责人另批范围并亲自登录；实际返回符合性，只回非敏感状态 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | NOT_RUN | NOT_RUN | NOT_RUN |
| RA24 | 本人真实SAVE | 另行明确保存→回查→本机查看→退出重开→后续增量→暂停/断开不删历史；授权范围内携带/隔离恢复 | 同一验收范围的失败/越权/篡改拒绝；具体反例及证据边界见ACCEPTANCE_RESULTS.json | NOT_RUN | NOT_RUN | NOT_RUN |
| CP01 | 从无开发目录的隔离安装目录运行合成合法发行 | 从无开发目录的隔离安装目录运行合成合法发行；本地主体名不为Oss，原审计文件改名/不在机器仍可合法用产品；未签/篡改/过期发行配置不能获得新访问权。不得仅因为找不到测试文件提前拒绝就算新准入正确 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP02 | 普通用户路径没有secret、开发者后台或Agent改JSON | 普通用户路径没有secret、开发者后台或Agent改JSON；管理员配置一次后两个合成本地用户独立登录。安装包/JS/argv/log无共享secret；BYO必须显式标签，不计普通路径通过 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP03 | 外部浏览器OAuth，返回Rust验state/issuer/provider/app/redi | 外部浏览器OAuth，返回Rust验state/issuer/provider/app/redirect/attempt/session；错误/重复/过期回调、取消、scope不足零保存。检查真实触达相应分支，非只收到事件 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP04 | OAuth成功但本地保存未同意：CHECK可在明确访问许可下运行，正文只在内存，Store无观测 | OAuth成功但本地保存未同意：CHECK可在明确访问许可下运行，正文只在内存，Store无观测/原件、临时文件与日志无正文；未检查、失败检查、历史检查、10分钟边界拒绝SAVE | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP05 | 当前CHECK后产品内明确点击产生一次性Action，绑定摘要/范围/上下文 | 当前CHECK后产品内明确点击产生一次性Action，绑定摘要/范围/上下文；前端伪造confirmed=true、跨窗口挑战、换日期/连接/策略或二次消费均拒绝；重新合法检查/确认正例成功 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP06 | 复用D042失效顺序反例：Flow/宿主/Store各前置失败清旧CHECK | 复用D042失效顺序反例：Flow/宿主/Store各前置失败清旧CHECK；最终审计回查失败不发布新能力；别人的Session不能清当前人的能力 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP07 | 保存后立即同会话回查原请求为原COMMITTED完整回执 | 保存后立即同会话回查原请求为原COMMITTED完整回执；内存预览/新动作不覆盖。提交前故障无半窗；提交后断响应沿原ID回查、不新建单 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP08 | 网络超时、限流、部分分页/循环游标/范围外字段/错性质/超支持域，UI区分失败、暂停、部分完成。 | 网络超时、限流、部分分页/循环游标/范围外字段/错性质/超支持域，UI区分失败、暂停、部分完成。当前窗失败零半包，前窗已提交保留，只有终页+提交推进进度 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP09 | 一轮refresh一个Owner，换票前intent。服务已得token但响应丢失沿原ID查 | 一轮refresh一个Owner，换票前intent。服务已得token但响应丢失沿原ID查；厂商消耗而服务未落结果返回DELIVERY_UNKNOWN，禁止再使用旧refresh；新登录恢复为新代次而不清历史 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP10 | 不同主体/空间/provider/app版本/连接代次/恢复branch互换token槽位、确认 | 不同主体/空间/provider/app版本/连接代次/恢复branch互换token槽位、确认或尝试ID，拒绝并保持原对象。同refresh链续接正例；新OAuth无可靠subject不合并，有可靠subject的WHOOP合成正例可明确续接 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP11 | 暂停、撤销、过期、断开期间到达最后一页不得发布 | 暂停、撤销、过期、断开期间到达最后一页不得发布；同值不同来源保留；重开旧许可不自动激活，历史查询可用；新明确前台许可后重复当前版本无新增，变更及回到旧值均追加 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP12 | READ_WITH_AUDIT失败时回执/数据不释放 | READ_WITH_AUDIT失败时回执/数据不释放；查询不能误报不存在。容量预警后必要查询/携带仍按已有保留机制可用；记录实际测试支持域，不声称真实磁盘耗尽已测 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP13 | 包7正对照重建 | 包7正对照重建；删/重复/替换policy/app/connection、确认、job、receipt、page、version、audit的闭包反例，即使重算自声明Hash仍拒绝；整体一致重写只能靠外部可信全集对照，不虚假PASS | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP14 | 备份manifest对源库权威身份/profile/schema/contract交叉核验，正确 | 备份manifest对源库权威身份/profile/schema/contract交叉核验，正确恢复新branch重开可读；错口令/错身份/无效确认供钥0次，合法1次，供钥未知不建库；恢复不继承token/CHECK/活动许可/服务持有秘密 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP15 | 创建取消后同名新确认成功 | 创建取消后同名新确认成功；恢复错口令后同目标新确认成功；已存在目标或可能在用密钥不覆盖/误删；清退早期失败沿原请求恢复；不扩展为重新设计清退 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP16 | UI状态覆盖规格全部状态 | UI状态覆盖规格全部状态；检查DTO内state/receipt/allowed_actions，不仅事件名。超时提示“重新检查”并可恢复；取消不冒成功、迟到事件不覆盖终态；进度/实际记录集一致 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP17 | 关闭窗口/正常退出有进程终态、监听关闭、Store解锁 | 关闭窗口/正常退出有进程终态、监听关闭、Store解锁；重新进程能读同数据/回执。无残留任务，强制杀进程只作故障注入，不能计正常退出PASS | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP18 | 服务只能固定token端点，不可通用代理 | 服务只能固定token端点，不可通用代理；错持有证明、串app、旧state、重放拒绝；断连/取消/缓存过期/结果未知可解释；日志无token/code/响应正文。服务不可用时本地历史/获准导出仍可用 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP19 | WHOOP自造响应及token旋转、scope/稳定subject/分页差异经相同Connect | WHOOP自造响应及token旋转、scope/稳定subject/分页差异经相同Connect/Sync/Store流程；错把Oura字段送WHOOP拒绝，真实WHOOP入口始终禁用；Garmin按档位显示未实施，不显示虚假可连接 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP20 | 新依赖真实激活图覆盖Tauri/库/服务、锁不变、许可证/NOTICE/脚本与四项政策通过 | 新依赖真实激活图覆盖Tauri/库/服务、锁不变、许可证/NOTICE/脚本与四项政策通过；新功能独有依赖banned负对照必须有正确诊断。发行配置来源与程序/前端构建绑定，测试CA/任意URL/fixture profile不能激活生产入口 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PASS_ENGINEERING_BOUNDED | NOT_RUN | NOT_RUN |
| CP21 | 本人作为管理员一次准备实际主体/app/回调/服务运营和N015，作为用户独立完成官方登录→CH | 本人作为管理员一次准备实际主体/app/回调/服务运营和N015，作为用户独立完成官方登录→CHECK→另行明确SAVE→结果→正常退出重开→同空间后续同步。Agent不读正文、秘密或代点确认 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | NOT_RUN | NOT_RUN | NOT_RUN |
| CP22 | 第二位非开发者不进后台/不填secret/不找Agent，独立完成连接 | 第二位非开发者不进后台/不填secret/不找Agent，独立完成连接；记录帮助步骤，需开发者手动切权限则普通用户体验未通过 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | NOT_RUN | NOT_RUN | NOT_RUN |
| CP23 | macOS Apple Silicon与Windows x64分别实际安装/启动/授权模拟/凭据 | macOS Apple Silicon与Windows x64分别实际安装/启动/授权模拟/凭据/退出；本片Mac工程结果只标Mac。若Windows主机不可用标NOT_RUN，不能签双平台完成 | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | PARTIAL_ENGINEERING | NOT_RUN | NOT_RUN |
| CP24 | 将实际试点问题转成自造合成回归，更新版本化契约/管理员说明/用户步骤/厂商接入检查表 | 将实际试点问题转成自造合成回归，更新版本化契约/管理员说明/用户步骤/厂商接入检查表；保留真实步骤与人工帮助的非敏感记录，不复制健康响应成fixture | 按上述准确条件与本轮ACCEPTANCE_RESULTS分层核验；未运行项不得推定PASS | NOT_RUN | NOT_RUN | NOT_RUN |
| PUI01 | 操作名称与确认 | 通用确认显示本次对象和动作，默认取消。只有明确提交能增加一笔。 | 空手填、取消确认和取消列映射均零新增。再次选择时采用新的原件。 | PASS_ENGINEERING | LIMITED_ACCEPT | NOT_RUN |
| PUI02 | 后台、等待及回显恢复 | 已有本地持续许可且宿主可用时允许后台运行。丢回显按原请求查回。 | 无任务与宿主失联的禁用原因不同。切到 WHOOP 后，异源手填回查不改变前台品牌。 | PASS_ENGINEERING | LIMITED_ACCEPT | NOT_RUN |
| PUI03 | 一级首页与逐级返回 | 同一资产从筛选目录或趋势进入，分别回到原关键词／日期。设备卡的资料列表还可回原卡。 | 在品牌、手填、更正和文件预览中点一级数源时可重新开始。跳到数据后迟到腕带响应无法覆盖当前目录。 | PASS_ENGINEERING | REVISE_REQUIRED | NOT_RUN |
| PUI04 | 设备身份与接入引导 | 四品牌在未连、已连未首存、暂停和授权结果待核对时使用与状态相符的主操作。 | 第二只腕带的保存号独立。WHOOP 设置缺失显示准备方和重新检查，授权结果未知时查询同一次授权。 | PASS_ENGINEERING | LIMITED_ACCEPT | NOT_RUN |
| PUI05 | 真实空态、零和来源点回 | 空库、纯文字、时间范围外与明确零分别展示，按原号、观测日期和修订查回。 | 搜索无匹配不宣称空间空，零步数不变成缺测。正常退出后中英文仍能查回同一笔。 | PASS_ENGINEERING | LIMITED_ACCEPT | NOT_RUN |
| PUI06 | 双语、两种模式和窄窗 | 同包八个组合。每种语言四种筛选的宽度固定，窄窗搜索另起一行，返回与标题对齐。 | 较长的英文选项和箭头各有可见空间。同一套弹窗阻止背景操作，错误提示出现在可见表单。 | PASS_ENGINEERING | LIMITED_ACCEPT | NOT_RUN |
| PUI07 | 跨语言返回原分析点与筛选结果 | 双向切语后返回带原关键词与焦点的文件目录项或零值日期点。 | 在有多个原号时不可退回“所有”，不新增入库或授权。 | PASS_ENGINEERING | LIMITED_ACCEPT | NOT_RUN |
| PUI08 | 公开复演接受 Mac 默认临时目录 | 从默认 /var 临时目录启动本地供数，关闭并重开后查同号。 | 已占用的回环端口不加入其他会话，不重发保存。 | PASS_ENGINEERING | LIMITED_ACCEPT | NOT_RUN |
| DSG01 | 设备接入使用图形确认，免输固定口令 | 所有接入来源在条件就绪后按需输入必要信息，以按钮连接、配对、停止、恢复或取消。产品侧图形准备设置；同一 App 中英文两种模式均可完成。 | 设置缺失、到期或不匹配时先显示原因及责任方。禁止要求键入 SIGN 等固定确认词、打开终端或自行签发。切换模式、取消或未作官方同意均不授予接入权限。 | PASS_ENGINEERING_MAC_SYNTHETIC | LIMITED_ACCEPT | NOT_RUN |
| WCS01 | WHOOP 官方授权返回可带本次申请的权限集合 | 正常浏览器返回完整或重新排序的权限，或省略该字段。正常换证后从同一库三处离线查回首次保存的原号。 | 错误会话、重复字段、缺少、重复或超出的权限均不得换证或入库。Oura 的权限和签发方校验继续生效。 | PASS_ENGINEERING_MAC_SYNTHETIC | LIMITED_ACCEPT | OWNER_REAL_SAVE_AND_OFFLINE_LOOKUP_VERIFIED_0259 |
| DAD01 | 来源名称跟随实际接入方式 | 以品牌名或完整 API 名搜索原记录，在目录、保存和分析核对来源。 | 同品牌的文件、SDK、推送及手工名称各有自己的展示。 | PASS_ENGINEERING_MAC_SYNTHETIC | LIMITED_ACCEPT | NOT_RUN |
| DAD02 | 数字与图点可点回同一生理周期 | WHOOP 显示可点击步数，本地时刻、时区及进行中状态在持久记录的详情可读。 | 跨日周期保留原归属；详情切换语言后返回原图。 | PASS_ENGINEERING_MAC_SYNTHETIC | LIMITED_ACCEPT | NOT_RUN |
| DAD03 | 睡眠按段显示时分并保留精度 | 保存摘要和图表按最近整分钟显示，记录详情保留精确秒数，每段都可点开。 | 保留零、正值不足一分钟、小数、同日多段及无类型的历史记录。 | PASS_ENGINEERING_MAC_SYNTHETIC | LIMITED_ACCEPT | NOT_RUN |
| DAD04 | 设备图表以 Mac 本地今天结束 | 各来源共用七个日历日，跨月、闰日、跨午夜和时区转换后按原号读取。 | 无回传、已回传缺测、真实零分别展示。保留厂商归属日。 | PASS_ENGINEERING_MAC_SYNTHETIC | LIMITED_ACCEPT | NOT_RUN |
| R2683UI | 宽屏、深色和实际取得的设备指标 | 宽屏的首末日期及点值同轴，窄窗只滚动图内。主题按选择和电脑时间生效。消费者只见原笔实际指标。 | 相同空间后台刷新保持焦点、选项及模式。未取得的指标不作为已收数据。 | MAC_SYNTHETIC_ENGINEERING_VERIFIED | LIMITED_ACCEPT_268R3_CANDIDATE05 | NOT_RUN |
| R2683REPORT | 本机报告识别、取消和原文核验 | 进行中可查询页数、取消；多版式识别项目结果和原行位置；同类同值日期分组保留全部出处。 | 取消、退出及切换空间不能提交旧任务。疑项须核实，零值、界限及不同时间原样保留。 | MAC_SYNTHETIC_ENGINEERING_VERIFIED | LIMITED_ACCEPT_268R3_CANDIDATE05 | NOT_RUN |
| R2683EIGHT | Eight Sleep 正式产品身份与本人边界 | 官方授权后按本人床侧、账号时区读七天，设备、数据、分析及离线详情同号。 | 产品身份缺失时显示配置原因；合成、另一床侧及真实字段待证情况分别登记。 | LOCAL_SYNTHETIC_VERIFIED_OFFICIAL_IDENTITY_PENDING | LIMITED_ACCEPT_268R3_CANDIDATE05 | NOT_RUN |
| PN-A | 独立个人节点 | 两处独立安装及正式 Store，使用同一公开配置，自行保存与回查 | 跨安装借凭据、借许可、读另一节点原号均须拒绝 | PASS_ENGINEERING_BOUNDED | OUTSIDE_C04_TARGETED_REVIEW | NOT_RUN |
| PN-B | 脱离开发者环境 | 独立 HOME 和临时凭据库从产品入口进入合法配置 | 缺少单一厂商配置不要求逐安装签发，也不阻止使用本地历史 | PASS_ENGINEERING_BOUNDED | OUTSIDE_C04_TARGETED_REVIEW | NOT_RUN |
| PN-C | 来源按契约接入 | 逐项核准 WHOOP/Oura/Eight Sleep/Garmin/Soma Loop/文件的实际入口 | 合成身份、格式有效、未配 SDK 均不能冒充厂商或真机成功 | PASS_ENGINEERING_BOUNDED | OUTSIDE_C04_TARGETED_REVIEW | NOT_RUN |
| PN-D | 登记拒绝就地收口 | 读已归档 HTTP 400 并检查两种语言下可继续的动作 | 不发邮件，不猜新端口，不再次登记，不把配置问题引到密码或商务 | PASS_ENGINEERING_BOUNDED | OUTSIDE_C04_TARGETED_REVIEW | NOT_RUN |
| PN-E | 停止、恢复与原号 | 有效确认或持续许可内按原请求提交、断回显、离线回查 | 重试重复、迟到提交、撤销复活和断连抹历史必须被捕获 | PASS_ENGINEERING_BOUNDED | OUTSIDE_C04_TARGETED_REVIEW | NOT_RUN |
| PN-E8-A | 八眠独立身份与认证恢复 | 按接入方式、本人和连接代次验证认证、单次恢复及冷却 | 四类 400、未决 POST、二次 401、受限设备与其他能力、两种 Retry-After 和撤权后的回包，首次识别设备被拒与密码重新认证被拒分开呈现 | PASS_ENGINEERING_BOUNDED | LIMITED_ACCEPT_C04_TARGETED | NOT_RUN |
| PN-E8-D | 八眠七天数据与原号 | 本人睡眠日、会话、时点和设备快照按实际归属落入正式 Store | UTC 与等价偏移、同值异时、伴侣与未知侧、本人双侧、旧缺失原号检查点、空窗、同值重放与跨连接来源更正 | PASS_ENGINEERING_BOUNDED | LIMITED_ACCEPT_C04_TARGETED | NOT_RUN |
| GOV-OWNER-BODY | 正式汇报的实际正文 | 报告和可见正文分别校验五栏、顺序及每栏内容 | 候选三实发漏栏，即使原结构化报告合格仍判失败；空栏、倒序、引用或隐藏栏目均拒绝 | PASS_AUTHOR_BODY_REGRESSION | HISTORICAL_COUNTEREXAMPLE_AND_ROUTES_ACCEPTED | NOT_RUN |
| MED-P0-M1 | P0 合成报告候选 | 19 类输入、三个边界、乱序候选稳定，预览零写入 | 错误单位、时点、归属、过界和旧资源不能误采纳 | ENGINEERING_SYNTHETIC_LIMITED_ACCEPT_CANDIDATE02 | LIMITED_ACCEPT_CANDIDATE02 | NOT_RUN |
| MED-P0-M2 | P0 观测采纳与同号恢复 | 报告与选中语义同一事务、不同请求重放零新增、备份重开同号 | 确认过期、撤销、跨主体、损坏恢复必须拒绝 | ENGINEERING_SYNTHETIC_LIMITED_ACCEPT_CANDIDATE02 | LIMITED_ACCEPT_CANDIDATE02 | NOT_RUN |
| MED-P0-M3 | P0 三规则与回溯 | 固定版本的三规则能回查合成报告和人工条件 | 过时快照、错日、资源更换和未知条件不能成为当前结论 | ENGINEERING_SYNTHETIC_LIMITED_ACCEPT_CANDIDATE02 | LIMITED_ACCEPT_CANDIDATE02 | NOT_RUN |
| JOINT-270-APPEARANCE | 太阳和月亮切换外观 | 同一组图标响应鼠标及原生键盘，切换两语后有名称，按本地 07:00 和 19:00 切换，手动设置及恢复自动能跨进程保存 | 重复选中恢复自动，窄窗口提示完整，切换后图表更新；多次选择以最后一次为准 | INDEPENDENT_THEME_NATIVE_SYNTHETIC_PASS | PASS_OWNER_SHELL_AND_SAMPLE_MOUSE_KEYBOARD_RESTART_AND_CLOCK_COMPONENT | NOT_RUN |
| JOINT-270-SINGLE-LOGIN | 认证、床侧确认与手动七天 | 本机替身一次认证应答，点设备发现、确认床侧、单独手动七天，断网重开查回首笔同号 | 配置缺失在个人数据访问前停止，认证回执出现前零次读取，取消或未确认时无首存 | LIMITED_ACCEPT_SYNTHETIC_ONLY | PASS_MANUAL_SEVEN_DAYS_AND_ORIGINAL_ID_REAL_CLIENT_UNAVAILABLE | NOT_RUN |
| JOINT-270-OCR-FIELDS | 报告、三规则与来源字段核对 | 核实混合报告和扫描报告；原窗将十项报告观测和九项人工条件一次保存，断网重开回查原行与规则输入；按号核对字段 | 取消确认无保存，目录中的公开字段和待实现指标不能当成真实入库 | LIMITED_ACCEPT_SYNTHETIC_ONLY | PASS_PACKAGED_OCR_AND_NATIVE_STORE_RULES_AND_FIELD_PROVENANCE | NOT_RUN |
| NODE-271-UPGRADE | 跨版本接续本人节点 | 0.2.70 写非空隔离库；0.2.71 原设备、许可及离线同号 | 占用、路径异常或凭据丢失不重建 | LIMITED_ACCEPT_070_TO_071_SYNTHETIC | PASS_SAME_PROCESS_DEVICE_DATA_ANALYSIS_OFFLINE | NOT_RUN |
| NODE-271-FIELDS | 实返原件及来源字段 | 按类型、来源、数组位置和原号查回；语义重放不重复 | 越权字段和陌生主体不得保存 | QUALIFIED_PROVIDER_FIELDS_SYNTHETIC | PASS_OWN_EIGHT_AND_GARMIN_SCOPE_STRUCTURED_PATHS | NOT_RUN |
| NODE-271-EIGHT | Eight Sleep 本人接入 | 前台单次认证、明确床侧和七天同步；重开同号 | 缺应用身份或有效授权时不发认证、不自动取数 | MANUAL_SYNTHETIC_PASS_PERSONAL_SIGN_IN_UNCONFIGURED | PASS_MANUAL_WINDOW_AND_CONFIGURATION_GUARD | NOT_RUN |
| NODE-271-TERM | 术语 r02 | 逐件导入 r02，未核编码和原始字段可分别回查 | DISCOURAGED 不自动替代；旧结果不重算 | R02_IMPORTED_CANDIDATE_CODES_PENDING | LIMITED_ACCEPT_FROZEN_R02_INTEGRITY | NOT_RUN |
| NODE-271-UX | 本机操作及交付 | 设备卡、手工保存、日夜和模式可由用户操作；成品验签 | 样例与本人节点互不接入 | SIGNED_LOCAL_OWNER_COPY | LIMITED_ACCEPT_NATIVE_CONTROLS_AND_SIGNED_PUBLIC_PASS | NOT_RUN |
| EIGHT-271-LOCAL-AUTH | Eight Sleep 本机外部配置与单次产品认证回执 | 本人空间的配置可独立导入、重开；提交一次认证后可见 HTTP、必要字段和解析结果。床侧发现、确认和手动七天独立启动。 | 外部探针回执不可作为产品认证；缺主体或非预期令牌不建立连接；节点凭据不串用，未确认不取数。 | LIMITED_ACCEPT_LOCAL_ENGINEERING | COMPONENT_IMPORT_AND_ORDINARY_SAMPLE_WINDOW_PASS_OWNER_WINDOW_IMPORT_NOT_VERIFIED | NOT_RUN |
| PN271-C04-SPACE | 同一正式库与归集前差异 | 两份同主体非空库逐号比对，同源超集暂存演练、回退原库后验证原号和暂停状态 | 另一库繁忙、存在待恢复日志、主体未核实时中止；不自动迁移 | TWO_STORES_SYNTHETIC_REHEARSAL_PASS | SEE_C04_INDEPENDENT_SCOPE | NOT_RUN |
| PN271-C04-LOGIN | 正常窗口 Eight Sleep 单次认证 | 本机客户端就绪时由本人一次提交，HTTP 与主体分别显示，先停在回执页 | 缺适用客户端时不发送；不重试密码；外部 HTTP 200 单独登记 | SYNTHETIC_ONLY_PRODUCT_REAL_AUTH_UNCONFIGURED | SEE_C04_INDEPENDENT_SCOPE | NOT_RUN |
| PN271-C04-SLEEP | 确认床侧、手动七天和禁网原号 | 合成窗口手动确认、首存、退出；不同禁网进程在数据页按同一号回原字段 | 确认前不保存，空窗或拒绝不冒充实收 | NATIVE_SAMPLE_OFFLINE_PASS | SEE_C04_INDEPENDENT_SCOPE | NOT_RUN |
| PN271-C04-DAY | Garmin、Oura、WHOOP 的逐日同步回执 | 日期与本次请求号、原保存号关联；真零与无返回分开 | 历史缺回执或请求失败不推断厂商空日；保留后续补取号 | THREE_BRAND_COMPONENTS_VERIFIED_REAL_DATES_UNREAD | REVISE_REQUIRED_WHOOP_PAUSED_DAY | NOT_RUN |
| PN271-C04-OPEN | 打开已有空间与重试 | 两种已有位置可选，记住目标；阻点保留同窗重试 | 连续操作受前后台双重限制；目标不可用不默建新空间 | ORDINARY_OWNER_SHELL_SYNTHETIC_MARKERS_PASS | SEE_C04_INDEPENDENT_SCOPE | NOT_RUN |
| PN271-C04-UI | 普通入口与按原号回查 | 普通窗口隐藏旧联合验收，数据页可直接按原号回查 | 样例与正式库保持隔离，原号不跨主体 | ORDINARY_SHELL_AND_SAMPLE_LOOKUP_PASS | SEE_C04_INDEPENDENT_SCOPE | NOT_RUN |
| PN271-C05-WHOOP | WHOOP 前台暂停与迟到回执 | 暂停或恢复后，按原检查号和保存号查七天各自的终态；新请求可完成，重开可按号复核。 | 无虚构返回条数或保存号，迟到回包不改变既有观测、较新授权或另一请求。 | INDEPENDENT_SYNTHETIC_PASS | LIMITED_ACCEPT_SYNTHETIC_SCOPE | NOT_RUN |
| PN272-EIGHT-OWNER-RELEASE | 0.2.72 本机签发与密码客户端配置核实 | 准确主件、样例与用户可见版本均为 0.2.72；核实名义客户端和授权类型，获准的节点配置可单次认证，手动七天后另一禁网进程查回首号。 | 无适用客户端时不索取邮箱密码、不发认证；公开浏览器授权与已成功的工程外移动端各按实际来源。 | ISSUED_SIGNED_LOCAL_PRODUCT_PERSONAL_AUTH_PENDING | LIMITED_ACCEPT; PASS_LOCAL_SIGNED_PUBLIC | NOT_RUN_REAL_SIGN_IN_AND_FIRST_SAVE |

三项独立复审接受仅见清单 independent_review_receipts 的候选、报告Hash和finding范围；旧作者运行及旧性能不自动升级。L01–L04维持后续门禁。
