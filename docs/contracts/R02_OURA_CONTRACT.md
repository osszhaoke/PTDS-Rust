# Oura当前schema6候选与历史契约

## D-035｜失败恢复限定修订（待独立复审）

正式 schema5 / contract0.6.0 / 包5不变。新恢复供钥入口与旧restore_encrypted共享内部流程：备份解密/完整性/权威身份/请求/目标/有效确认检查后、创建目标前供钥一次；预检失败与先前取消不供钥。平台端口先保存并核读回，Store不依赖平台凭据库。确认在执行准入点消费一次，供钥后重新检查取消和路径/源对象，不重新签发确认。

CREATE_SPACE由非TTY共同Flow先明确确认，再由DataKeyAttempt管理新目标密钥。仅自己新分配且核实保存、父目录身份相同、目标没有留下资产、当前槽位字节匹配的失败尝试可收束；Store创建/恢复不自行删除目标是该判断的前提。已有或部分目标、结果未知、保存/读回未知保留密钥，禁止无条件覆盖/Drop擦除。平台擦除结果未知明确失败，不自动重发；不承诺跨进程自动回收来源不明的孤立凭据。

退出日志为user_version=2 / PTDS-RETIREMENT-INVENTORY/2，记录物理root/文件/目录身份及逐步INTENT→DONE；每次删除先持久意图、删除后同步父目录。缺席必须有原清单和持久步骤，替换/软链/未选对象拒绝。WAL/SHM关闭副作用在关闭原Store前登记意图。凭据槽位摘要在同一加密退出日志冻结，失败重试不能擦除内容已改变的槽；COMMITTED只审计回查不重删。PREPARED无原Store已提交intent仍不可执行。

新日志不是正式数据schema迁移。旧未完成日志没有足够步骤证明时明确RETIREMENT_LEGACY_RECOVERY_REQUIRED，不自动重解释或改写旧封存对象；旧COMMITTED仅可审计查询。当前Mac/串行/可信本地目录支持域不变，不声称覆盖恶意同用户替换、真实断电或Windows。

准确修复与反例见 `delivery/r02-oura-o3-audit-fix-20261113-r02/`。两finding仅工程修复待独审，HUMAN仍NOT_RUN，真实Oura仍NOT_CONNECTED。

---

以下D-032及O1/O2正文为历史依据：


## D-032｜O3长期累积候选：contract0.6.0 / schema5 / 包5

本段为当前新空间增量；旧正文按其版本作为历史契约，不迁移旧空间，不以新版本替换既有真人验收。当前只启用自造响应、虚构秘密和新合成根，独审与O3本人验收NOT_RUN，真实Oura NOT_CONNECTED。

1. 新空间由共同CREATE_SPACE一次性确认接纳严格AssetProfile。默认保留截止null；七天仅首次回填范围，后续1–7已结束厂商日的明确窗口持续累积。登录、同步许可过期/撤销与历史资产删除分离。未可靠证明同源的新连接独立保留。
2. 原页字节、字段定位、连接/集合/vendor ID及内容版本形成一条Store权威链。同一当前版本不新增观测；改变再回到旧值仍追加版本；重复同步保留此次请求/原页/审计。两集合完整到终页才可事务提交，缺日不补零。进度逐窗口关联原COMMITTED回执；未知先查原请求。
3. HistoryCursor绑定会话、data_revision和成员上界，每页200条稳定列出历史版本；不将后续新增混进旧快照。原字典/规则保留。计算仍由核心锁外确定性计算并复核发布，不在核心引入品牌、网络或界面。
4. JSON-PACKAGE/5、CSV-PROJECTION/5、SQLITE-BACKUP/5增加准入及其摘要，保留完整集合和关系。恢复在创建正式目标前逐项与加密数据库权威核对空间、主体、分支、schema/contract、data/history revision和准入；新分支不恢复OAuth、会话或保存许可。重建器区分字节完整性、内部关系、相对包外可信摘要的集合身份；自声明Hash不能抵抗整体一致重写。
5. HTTP/TLS、回调、输入和Vault为薄宿主端口；共享Flow/状态DTO不依赖TTY。当前LiveWire默认拒绝真实访问，仅允许显式loopback虚构凭据夹具；本机私有CA测试仍校验证书和主机名，无代理继承、重定向或自动重试。平台浏览器将内存URL交Mac系统API，不放argv；真正打开登录页未执行。Windows尚未验证。
6. 当前CLI为 `ptds oura-o3 create|open-existing <登记合成根> <空间标签>`；秘密不在argv/日志，无明文回退。独立恢复口令双输入，平台本地DataKey与可携带恢复介质分离。普通导出无token、client secret、OAuth state或活动能力。恢复后需要新会话和新授权。
7. RETIRE_ASSETS独立确认精确资产清单。只认当前物理空间、当前分支凭据槽及当前分支维护回执与manifest共同证明的产物。先建立加密PREPARED最小日志，再提交原Store intent/审计/确认，随后ARMED并关闭原数据连接。PREPARED只能用原DB已提交intent与身份交叉核验后续行；取消/失败沿原请求恢复。日志无观测/原件/token，是退出回执而非第二正式数据源。读取回执仍需审计，失败不释放。`oura-o3 retirement <根> <空间> <原请求>`仅进入回查；`retire-continue`才明确续行，COMMITTED不重删。无权清退恢复来源分支的产物、不猜测外部副本，不承诺APFS快照或物理不可恢复。
8. 人工CONFORMITY_CHECK与SAVE登记分开：前者允许G06 NOT_RUN且禁止正式保存；后者须另有保存授权及G06证据。登记不是运行能力，Readiness布尔值不是许可。当前SYNTHETIC profile不能翻转REAL；N-015须涵盖长期原件/版本、携带、加密备份/跨平台隔离恢复及退出义务，未明前真实路径拒绝，不能降格七天缓存。

受测边界与已知限制见本轮 `SUPPORT_DOMAIN.md`、`MEASUREMENTS.json`。单窗口两集合各32页、页1MiB、总10MiB/2000记录；空间原件100MiB/100000版本；包512MiB。现有业务审计预警及维护预留不放宽，真实磁盘耗尽未跑。长期规模不是无限容量或十年实际运行承诺。Mac串行，GUI/移动端/真实设备/发布不在本候选内。

---

以下O1/O2及D-025为历史准确范围：

# Oura O1/O2 契约｜0.5.0 / schema4 / 包4

D-023 原实施、D-024 限定独审及 D-025 凭据恢复隔离修复；修复独立复审 NOT_RUN，真实接入及本人体验 NOT_RUN。只在新 Oura 合成根运行，新版本拒绝无密钥打开。C/B1 原二进制及空间只读。

## 数据与许可

PROVIDER_API 保存字段投影响应原字节；逐页记录 collection/cursor/顺序、SHA、JSON pointer、connection、vendor ID 和内容版本。两个集合的七个已结束厂商日期全部到达终页后才允许一次原子提交。不得把部分窗口标完整。范围与厂商日历锚点由调用者显式给出，不补造账号/设备/时区。

相同连接+集合+vendor ID 的当前相同版本复用观测引用；内容变更追加观测版本；不同 ID 同值独立保留；每次完整抓取的原页独立保留。版本回到旧值仍是新一次变更。空完整窗口保存完成回执与原页，不伪造观测。

OAuth 同意不产生本地保存许可。显式本地许可绑定当前 Context、连接及代次、七日窗口、最多600000ms、2000记录、10MiB原字节总额；单页1MiB、每集合32页。约束同时生效，非吞吐承诺。C事件512字节/32条批次规则不用于HTTP页。Provider许可是应用层受约束适配，正式历史仍只在同一Store；重用确认、统一job请求命名空间、审计及事务。

同步 intent 先持久化，再拉取；拉取和解析不持写锁。发布前核当前许可、代次、时效、取消、配额与intent版本。暂停/撤销先关闭内存能力，再持久化终态；记录失败返回UNKNOWN并关闭宿主能力。重启、恢复均中断旧许可，旧确认不恢复。

所有敏感状态/回执/原件读取必须READ_WITH_AUDIT。同步和控制任务通过统一request_status结构返回；同ID异种/异内容拒绝，UNKNOWN沿原请求回查，不能自动重试令牌操作。

## 安全、恢复和接口

SQLCipher 4.20.0 / SQLite3.54.1，锁定依赖及精确包许可见本轮准入记录。数据密钥与恢复口令通过内存接口传递，不进入argv/日志/SQL文本；无明文回退。平台凭据接口可替换，合成测试不读取真实钥匙串项目。普通数据包不含令牌、client secret、OAuth state或可恢复的活动能力。

本地平台保护与便携备份分开：备份使用用户明确选择的独立恢复口令加密，恢复时同时验证密钥、manifest与数据库权威身份，再创建新分支并使用新本地密钥。口令不随包存储，丢失不能假称可恢复；弱口令不等于随机密钥。导出是明确受审计的数据释放，不等同加密备份。

来源历史、许可、intent、页集合、版本、回执、审计全部做双向闭包。文件Hash只能证明与给定清单的字节一致，集合一致性不能证明未被整体重写；相对可信源完整性需独立可信manifest摘要/原库对照。

后续 Windows x64/macOS Apple Silicon 使用 Tauri2 + 单一前端 + Rust核心。终端无关服务返回结构化状态，CLI/未来GUI均为消费者；不允许GUI解析CLI文本或写SQLite。平台路径/凭据/回调/生命周期为薄适配。当前不安装GUI，Mac验证不记Windows通过；跨平台恢复后不恢复账户登录或持续许可。

## 外部门禁

OURA_API_RETENTION_BASIS_PENDING。O1/O2自造响应与虚构凭据不证明真实API投影、注册回调、保留/导出权利成立。O3须另获真实数据与应用注册许可，登录由本人。禁止后台同步、Webhook、隧道、中继及自动续权。

## 实际入口和证据限制

FetchService/FetchPlan/PermissionScope与Store的provider_*为共同服务；CLI crate的oura模块无TTY/打印。OAuth::begin/exchange/refresh/disconnect、access_token、Ingest::start_connection/sync/change/query返回结构化结果。非CLI测试串起同一connection的OAuth→凭据取用→另行本地明确确认→两集合保存→原请求回查；修改连接元数据拒绝。OAuth本身不能提交数据。

本片仅Wire假传输，固定端点/投影、字节上限、无重试及取消语义已做合成检查；没有真实socket实现或回调监听。O3须另行落实注册/回调与网络承载，不能声称实际API已连接。Mac凭据库只访问本任务新造项目；Windows feature尚未编译/运行。

本地DataKey随机32字节，Vault保存并核读回；备份API接受独立恢复口令。CLI在SYNTHETIC_ONLY根使用公开固定恢复夹具，不能用于真实秘密；真人安全输入与便携恢复介质须O3验证。没有通用物理擦除按钮；自有凭据删除回读已测，完整资产范围见本轮ARTIFACT_AND_KEY_BOUNDARY.md，不宣称抹掉APFS快照、交换区或已释放副本。

许可起止/回执提交值为本会话单调时钟，可互相核对但不是跨系统可信时间证明。整体一致重写仍需包外可信摘要发现。


## D-025｜凭据恢复隔离定向差量

正式数据仍为 contract0.5.0/schema4/包4，无迁移、依赖或 Core 变更。仅宿主 Vault 内部凭据使用 `PTDS-OURA-CREDENTIAL/2`；旧格式不自动赋予当前分支、不读取旧无分支TOKEN键、不回退、不删除旧条目。需要重新授权时由合法当前宿主发起新的明确OAuth流程；本任务只验证合成对象。

TOKEN 的稳定权威为 `(space, principal, branch, policy epoch)`，取自当前Session，最终以Store验证的当前宿主上下文和持久TOKEN操作交叉核验。临时session与host generation不进入永久键。键为版本前缀 `PTDS-OURA-TOKEN/2\0` 加规范 `{authority, connection_id}` 字节的SHA-256：同一分支/连接只有一个当前凭据位置。连接generation保留在记录及持久操作中并严格一致；新generation明确授权替换该位置，旧generation不能凭历史PUBLISHED继续取用。恢复产生新branch/epoch，因此同connection也位于不同键。Hash只用于命名，不是授权或匿名化证明。

`request_status` 仅在 `kind=PROVIDER_TOKEN` 时新增 `authorization_context={space,principal,branch,epoch}`；来自数据库job.context，标明历史操作的原权威，不能从查询者当前上下文填充。查询仍遵守READ_WITH_AUDIT，恢复分支仍可读历史PUBLISHED，不改变其历史状态或扩大读取范围。

读取/刷新/断开共用凭据记录验证：格式、稳定权威、连接、连接代次、scope及原request_id均须与受审计持久TOKEN结果匹配且PUBLISHED。调用者构造Session不能替代Store自己的活动Session。保存令牌前先核实际PENDING intent的同一权威，写Vault并读回后才持久PUBLISHED。JSON自行声明、复制改写、只有同名键、旧格式或UNKNOWN均不能赋权；未通过审计不向消费者释放Secret、不调用Wire、不擦除凭据。

`OAuth::disconnect(binding, vault, store, session, clock)` 与读取/刷新使用同一核验，只擦除当前分支连接的已证实凭据；绑定不明、历史状态不明或审计失败时失败保留，不替用户清除未知对象。`cancel()`仅终止本OAuth Owner的内存pending状态，不触Vault。刷新仍先持久intent，再擦除本分支旧凭据，随后才调用可能消费一次性refresh token的Wire；响应丢失、保存/读回失败或终态失败均不得盲重试。若PUBLISHED已持久但最后回查审计失败，先拒绝释放，待原请求成功受审计回查后准确区分已发布历史，不谎报UNKNOWN或ABSENT。

正常退出重开只换session/host generation，稳定分支/epoch相同的合法v2凭据可继续受审计取用；本地持续保存许可仍被关闭/中断，不能因此自动同步。实际SQLCipher备份恢复使用独立恢复密钥和新本地数据密钥；旧TOKEN能力不恢复，B的新授权、刷新或断开不改变A的凭据。DATA_KEY原namespace、路径和定位算法完整保留。

以上为本地可信Vault、当前Mac、合成Wire和串行宿主边界；不证明恶意同用户进程/可任意改写Vault和数据库时的防护，也不证明厂商允许并行真实账号授权。O3及N-015/E17、Windows实测仍未放行。新源码、定向反例与失败记录见 `delivery/r02-oura-audit-fix-20261112-r01/`，作者不签独审。未来共享GUI仍为分析→数据→接入，默认分析，本轮不建设GUI。

## D-037 清退早期失败增量
正式schema5/contract0.6.0/包5不变。内部清退日志3在PREPARED同事务记录原清单WAL/SHM的close_intent；仅证明连接关闭可能移除原辅助文件，不证明清退完成或取得用户授权。原Store确认/意图未提交则PREPARED不得执行。ARMED写失败或步骤写失败后，原请求可验证原Store意图、准确身份和摘要再续行。resume本身先验证物理身份；侧文件均已依据关闭意向缺席时immutable读取主库避免新建辅助文件，仍有侧文件则读取WAL。现存同名替换、主库/其他无步骤文件缺席、软链和未选对象继续拒绝。旧未完成日志1/2明确拒绝自动解释；已COMMITTED仅审计回查。无真实断电或恶意同用户并发安全声明。


## D-040当前差量

当前优先依据CORE_CONTRACT.md文末D040及delivery/r02-oura-real-implement-20261113-r01/CONTRACT_DELTA.md。schema6 / contract0.7.0 / 包6 / AssetProfile2；旧章节仅作历史语义，不覆盖D036/D038的限定接受。数据nature、运行环境、证据分类独立；CHECK只保留非正文符合性记录，REAL SAVE绑定同会话检查和另行许可。生产/工程入口、scope和Vault隔离；重建与恢复保持整套关系和性质。真实启用仍受N015及Owner另行CHECK/SAVE门禁。

## D-042 CHECK失效顺序澄清（格式及版本不变）
可信宿主已匹配当前Flow会话的check/check-synthetic命令时即调用共同cancel_check；其后才加载Owner、读取连接或凭据。Flow.check入口重复调用同一机制，在asset_profile审计读取前关闭Ingest引用并失效Store当前能力。Store在无I/O的精确Context相等检查后先清当前能力，再执行物理/数据库上下文校验及持久取消；不同会话不清他人能力。重复入口无匹配COMMITTED历史时不追加取消审计。持久事务失败不复活易失能力，不假报持久CANCELLED。新CHECK提交后受审计回查成功，才安装Store当前能力；Flow收到成功后再安装Ingest引用。历史查询不铸造能力，既有持续许可生命周期和过去合法保存不追溯改变。信任边界仍为可信同进程宿主及既有Session/Context机制，不新增抵抗恶意本机代码的身份系统。

## D-070　单个 Oura 连接的健康历史擦除

本地健康存储 schema9 / 0.10.0 沿用 profile4。删除卡绑定当前空间、主体、选定连接、两个集合、快照和请求号。范围涵盖此连接历次窗口的每日步数与逐段睡眠时长、历史版本和对应原页。旧确认失效；重新摄入须分别确认 CHECK 和 SAVE。OAuth 连接、另一条连接及其他来源均保留。

逻辑删除提交后，原 SAVE 的同号回查显示已擦除并指向删除请求；删除请求在受控清理完成前显示 CLEANUP_PENDING，重开可按原号继续。全空间退役、外部复制品及操作系统快照不计入此支持域。七日仅限定首次回填窗口。生产升级、真实 CHECK、长期保存和删除各有独立准入。

## 本机一次七日 CHECK 与设备绑定

当前 Mac 候选识别原签发的 Oura MOI 配置原字节及 E-OS Ed25519 公钥。Rust 宿主持有物理空间、Session 和 RuntimeAdmission。采集前展示控制审计影响，批准后复核配置文件、修订和会话，将 12 个字段显示并交付到仅本机可读的新文件。字段为 schema、base_file_sha256、base_release_digest、asset_profile_digest、issuer_key_sha256、installation、space、principal、branch、epoch、revision、previous。取消、错空间、会话失效或前序变化均不给出新的绑定文件。前端不能指定目标或代填字段。

离线签发者核对本应用实际用途、可读依据以及必要控制记录的处理条件。五项 SAVE 依据均为空。签名覆盖带版本和决定引用的 check_basis。管理员决定原文和依据文件留在本机。安装、位于同物理库的升级、前台七日 CHECK 各有自己的确认。安装和升级与基础配置替换共用配置锁；Store 在消费升级确认时重核已安装原字节、签名、原空间和最新补充件。等价 JSON 重新编码也会改变原件身份。

本切片每个新 CHECK-only 补充件仅准一笔已确认的 CHECK 请求。确认前取消不会花掉这次读取。原请求已登记即以该号回查。完整通过的控制回执保持可查；重开不恢复访问许可。原控制号、升级号和 CHECK 号分开显示，回查不读取健康接口。两集合完整分页，D−6…D，正文仅内存。审核通过的新最终补充件安装使旧 CHECK 失效。未来 SAVE 需在最终绑定下重新 CHECK，同会话且严格小于 600000 毫秒再独立确认，重新抓取并复验。当前生产 SAVE 和健康擦除均关闭。
