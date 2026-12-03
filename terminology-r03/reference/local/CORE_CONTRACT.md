# 最小核心契约｜当前真实模式合成候选增量（D-040）

**当前增量 C-PN**　适用[宪法 P11](CONSTITUTION.md#p11)。宿主验证发布者签名和厂商端点，Vault 按节点与连接保存个人凭据。Store 在提交和恢复时核对主体、空间、代次、许可与原请求。适配器只向现有保存管线提交候选。产品状态区分配置、厂商接受、本人授权、本地许可、保存回执和可查历史，分别注明证据。以下旧版条款依各自的版本阅读。

D-040 阶段的增量为文末D-040：新空间contract0.7.0/schema6/包6；历史正文保留其原范围，旧空间不迁移。真实启用、CHECK/SAVE与本人验收仍需另行授权；既有独审回执按准确范围保留。

# 最小核心契约 文档v0.2.2｜R01_AUDIT_FIX_D006

候选：R01-AUDIT-FIX-01，2026-11-11（Asia/Shanghai）。R00原候选已由D-005获批实施；文档v0.2.2追加D-006独审修复澄清；持久化contract及公开包字段仍为0.2.1、schema=1，无迁移，具体运行权仍由ACTIVE_TASK与test-plan限定。宪章 P01–P10 不变；R01 仅人为构造数据。C01–C12 编号沿用，验收 A01–A27/L01–L04 沿用。准确版本见本轮 delivery 的 candidate-manifest.json。

## C01 边界与支持域

一个主体、一个本地数据空间、一个可写宿主、一个 SQLite 正式权威。CLI 调用同一应用层；无旧 API/schema/消费者兼容义务。首期支持 aarch64 macOS、本地 APFS 普通目录；网络盘、同步目录、硬链接数据库、任意外部数据库、移动平台均拒绝或不支持，不自动发现空间。

本地主体是建库时随机生成的 principal_id，不是姓名、账户或 OS UID；宿主只在明确选择该合成空间后建立本地会话。OS 用户权限是首期信任边界，不声称抵抗同用户恶意进程、管理员或证明操作者真人身份。文件权限目录 0700、文件 0600 是防误用措施，不是加密。

首期不做 Electron、医疗规则、OCR、OAuth、设备、MCP、LLM、云同步、任意脚本、工作流/插件市场、旧产品切换。真实数据加密/密钥/擦除 L01、外部授权 L02、持续摄入 L03、移动宿主 L04 保留门禁，不计完成。

正例：两份虚构时长/长度数据经同一核心保存和换算。反例：品牌或医疗阈值决定 core 分支；普通 SQLite 被称为已加密。验收 A01/A26/A27/L01–L04。

## C02 模块与权威方向

推荐四个职责 crate：纯核心 `ptds-core`（仅 std）、应用 `ptds-app`（命令/窄端口/CSV与JSON边界）、`ptds-sqlite`（实现存储端口）、宿主 `ptds-cli`（装配、文件、随机ID、时钟、租约、终端）。依赖为 CLI → app/core/sqlite，sqlite → app/core，app → core；core 不反向导入，也不见文件、SQL、网络、品牌或终端。`time` 适配在 app 外围，core 接收已校验时间整数和角色；资源由 app 验证后转为 core 的受限定义。

只建首条旅程用到的对象；实体不是建表任务单。拟议文件、线程/事务图和分片见 [R01 实施方案](docs/decisions/R01_IMPLEMENTATION_PROPOSAL.md)。正例：只更换定义资源完成第二例。反例：adapter 私藏第二套事实或 CLI 绕过确认写 SQL。A01/A02/A26。

## C03 对象、版本与最小状态

所有引用带 space_id；不透明 ID 为宿主 OS 随机源生成的 128 bit 十六进制串，碰撞检测失败即拒绝，不以值/时间/Hash 生成身份。revision 为正整数，增长溢出拒绝。

| 对象 | 必须表达 | R01 落点 |
| --- | --- | --- |
| DataSpace | space/principal、schema/contract/policy、固定时区、data_revision、policy_epoch | 一条元数据；数据变化递增 data_revision，审计写不递增它 |
| SourceOccurrence / Content | source_id、方式、选入事件、完整原字节Hash/长度、可用性 | 每次选入独立 source 行和 BLOB，不先做跨来源内容去重 |
| Preview | 冻结字节、候选、位置、选中集合、版本、诊断、TTL | 内存最多2份，非正式数据，退出全部失效 |
| ObservationVersion | obs_id/revision、原来源位置、raw/规范值、时间、性质、信度及依据、前版引用 | 追加；首次 revision=1；更正/撤回用 expected_revision CAS |
| Confirmation / Receipt | 操作、主体、会话代次、候选/集合/策略/request绑定、观察到的交互种类；命令摘要及提交结果 | 与正式写入同事务；不持久可复用授权令牌 |
| DefinitionVersion | 通用操作、量纲/单位、p/q、数值/时间/选择策略版本、内容摘要 | 每版本不可变；首期内置两个外部资源，无动态脚本 |
| CalculationRun / Inputs | 完整输入版本/集合、定义版本、状态、结果、快照版本、计算执行授权引用 | 历史追加；current 是可重建投影 |
| AccessEvent | actor、purpose、scope、op/channel、epoch、snapshot、决定/释放意图 | 持久审计；无原文/数值/内容Hash/个人路径 |
| Retraction / future Grant / ErasureIntent | 分开的状态与影响 | 首期撤回事件和会话撤销；外部grant/擦除只定义拒绝接口，不建空表 |

事实是“来源声明的观测”，不是客观认证。派生不能伪装原始事实；解释层首期只有类型边界和拒绝写入测试，无 AI/解释生产器。任务、回执进度和 current 可受控更新；历史观测、定义、确认、已提交结果不可静默覆写。

更正命令只处理单个指定 obs@revision，沿用其 observation_id；追加 correction source，保留旧来源并关联 replaces。更正的原始请求文本以受限 UTF-8 字节保存，使用与 CSV 相同的值/时间/性质校验。首期禁止更正 nature，须撤回并新建来源；禁止跨空间更正。撤回追加 RETRACTED revision，不删旧值。A02/A03/A04/A17/A20。

## C04 CSV、来源与四种身份

### C04.1 四种关系

- 幂等键：`(space_id, principal_id, request_id)`；同键同 command_digest 查询原 receipt，异摘要 REQUEST_CONFLICT，不覆盖。
- 来源身份：一次明确选入分配 source_id；同字节文件再次主动选入是新来源，文件内两条同值行是两条观测。
- 内容相等：只用于比较，不能推断来源同一、人工确认或幂等。
- 原件 Hash：SHA-256 对完整原字节（含 BOM/空行/换行）做完整性校验，不匿名化、不授权、不当 observation 唯一键。

每一来源内 `(source_id, data_record_ordinal)` 唯一绑定新观测；重新导入不能自动更正旧观测。Hash 相同但 source_id 不同必须都可追溯。A03/A04/A10。

### C04.2 CSV/1 准确输入

第一条非空物理记录必须是下列**准确顺序和大小写**表头，无重复、缺列或额外列：

```text
metric_id,value_state,value,unit,time_kind,observed_at,observed_date,utc_offset,nature,trust_tier,trust_basis,note
```

| 列 | 支持值与空值规则 |
| --- | --- |
| metric_id | ASCII `[A-Z][A-Z0-9_.]{0,63}`，必须存在本批已绑定字典 |
| value_state | EXACT / MISSING / UNKNOWN；EXACT 必须有 value，其他必须为空 |
| value | C05 十进制字面；不裁剪空格，不接受逗号小数/指数/比较符/区间 |
| unit | 字典中的准确单位；即使值缺失仍必填；不猜缩写 |
| time_kind | INSTANT / DATE / UNKNOWN |
| observed_at | INSTANT 必填严格 RFC3339 子集；其余为空 |
| observed_date | DATE 必填 `YYYY-MM-DD`；其余为空 |
| utc_offset | DATE 必填 `Z` 或 `±HH:MM`；其余为空，INSTANT 用自身显式offset |
| nature | 明填 SYNTHETIC / REAL / UNKNOWN；R01 运行 admission 仅 SYNTHETIC，其他整批拒绝 |
| trust_tier | UNASSESSED / DECLARED；不接受 VERIFIED；不由 nature 推断 |
| trust_basis | UNASSESSED 必须为空；DECLARED 必填1–256 UTF-8字节，仅保留声明，不认证其内容 |
| note | 可空，最多1024 UTF-8字节，允许带引号换行；不是可执行内容 |

`source_kind=CSV` 来自实际适配器，不占用户可伪造的 CSV 列；更正为 MANUAL_CORRECTION。字面 raw 值和原字节分别保留。列不匹配、未知枚举、未支持语义、单位错或任一坏数据行均**整批不形成可保存预览**；诊断最多100条，带位置/错误类别、不在日志打印内容。不能靠取消选中坏行跳过校验；修文件后重新选入。合法子集选择支持明确 include/exclude record ordinal，默认全部，空集合拒绝；显示总数、选中、排除、空行数，变化即新候选代次。

UTF-8 严格解码，可有仅开头的 BOM；拒绝 UTF-16、NUL、非法UTF-8和孤立 CR。分隔逗号，引号 `"`，字段内引号用 `""`；引号只能在字段起始，闭引号后只能分隔/终止，反斜杠不是转义。接受 LF、CRLF、末行无终止符和引号内 LF/CRLF，原字节不改写。不支持注释；全空物理行（仅终止符）作为 gap 记录，非数据，不静默吞证据；含空格的行不是空行。只含表头/空行拒绝 EMPTY_INPUT。

支持域：文件≤10 MiB，数据记录≤10,000，物理行≤50,000（含gap和引号内换行），单逻辑记录含终止符≤64 KiB，单字段≤4 KiB；note/trust_basis 另受更小限制。先读最多上限+1字节，超限即拒绝；每256记录或64 KiB检查取消。只接收用户明确选定的普通文件；拒特殊文件/软链，持打开句柄，读取前后核文件身份/大小/mtime，变化则拒绝。冻结后的预览/提交均用同一内存字节，不重读路径；不声称能捕获恶意并发改写下的 OS 原子快照。

### C04.3 精确定位与规范摘要

byte_start/byte_end 为完整文件中零基、半开区间，包含该记录终止符，排除开头BOM；raw span 解引用必须等于原字节切片。physical_line_start/end 从1计数，CRLF算一次换行，end 为最后一个实际占用物理行（尾部终止符不额外占行）。data_record_ordinal 从1计，仅数据记录；表头/gap另存类型、范围和物理行，所有范围加 BOM 必须恰好覆盖完整字节，无遗漏/重叠。CSV库逻辑行数不能代替该索引；薄适配器保留词法边界并与库解析结果交叉核对。

摘要协议 `PTDS-C14N/1`：UTF-8 JSON，无BOM/空白；对象键限制ASCII并按字节升序；数组按契约稳定排序（记录ordinal、选中ordinal、实体ID+revision）；null显式保留；字符串不做Unicode归一化，控制字符用小写 `\u00xx`，双引号/反斜杠转义，其他Unicode按UTF-8输出；不得依赖 serializer 默认转义。数值/时间戳/版本/计数均用规范十进制字符串；布尔为JSON布尔，无 JSON Number。重复键、未知字段、非法Unicode、深度>16拒绝。摘要为 SHA-256(`用途ASCII前缀 + 0x00 + 规范字节`)，用途 preview/command/definition/input/export 各带 `/1`。

preview 摘要包含冻结原件Hash、候选字段和定位、排序选择集、space/principal、候选代次、字典/策略/数值/时间版本；command 摘要再含操作、request_id、source_id、expected_revision、计算意图。session/epoch/确认时刻另由确认包绑定；原 receipt 回查不因重启 session 改变 command 摘要。A06/A08/A10/A22。

显示原文须将ESC和其他终端控制字符以可见转义显示，不执行控制序列；原字节保持不变。

正例：BOM+CRLF+quoted多行+空行，按 span 可逐字节还原；换路径文件不改变已展示候选。反例：非法尾引号被容错吞掉、空行消失、保存重读新内容。A06/A07/A23。

## C05 数值、时间与性质闭集

### C05.1 NUM-DEC18-S6/1

输入语法 `-?(0|[1-9][0-9]{0,11})(\.[0-9]{1,6})?`；数值绝对值≤999999999999.999999。允许负数的通用核心，具体两个例子的规则拒负；禁止+号/前导零/空格/指数/NaN/Infinity。输入无舍入，多于6位小数即拒绝，即使尾位全0。规范字符串去小数尾零、负零归0，原字面不变。正式数值用字符串/整数系数，不用 f32/f64 或 SQLite REAL。

核心存 value=c×10^-6，|c|≤10^18−1，以 checked i128 运算。首期唯一数值操作 SCALE_RATIO：p/q 均为1…10^6整数（q=0为DIVISION_BY_ZERO），规则单位量纲必须一致；中间 c×p 最大<10^24，精确求商余。**只在输出 S6 一次 ROUND_HALF_EVEN**，由有理数直接判半点；再核 |c_out|≤10^18−1，越界 OVERFLOW，无截断/饱和/补零。记录 rounded=true/false；不提供通用四则DSL或链式中间舍入。示范 p/q 可约分但必须等值。

锁定向量：1500 ms→1.5 s；123.45 cm→1.2345 m；0.0005 ms→0 s（rounded=true）；0.0015 ms→0.000002 s；核心负半点 −0.0015×1/1000→−0.000002；p=10^6放大最大值须 OVERFLOW；q=0拒绝；输入0.0000001拒绝精度。不能借零结果抹去 rounded 标志。A15。

### C05.2 缺失、冲突与选择

MISSING 为明确缺测；UNKNOWN 为值未知声明；均无数值。未命中任何输入也返回 MISSING；恰一条候选时传播其状态或计算；两条及以上有效独立观测返回 CONFLICT（即使数值相同），保留全部refs，不任取最新。历史撤回不入当前候选。

默认规则以 `(metric_id, nature, observed时间键)` 作**查询分组键，不是观测身份**；INSTANT键按UTC微秒，DATE键为原日期+offset，UNKNOWN键为UNKNOWN。只支持明确组内 REQUIRE_SINGLE/1，或者用户明确选定单个 obs@revision 的 EXPLICIT_REF/1（记录未选择refs与选择依据），无跨组自动聚合。选中一条不删除另条；相同source内两行也冲突。区间、比较符和不确定性范围首期在导入时 UNSUPPORTED_INTERVAL/COMPARATOR，整批拒绝；以后需新profile，不把“<5”解析为5。A16。

### C05.3 TIME-FIXED-OFFSET/1

INSTANT：年0001–9999、合法公历、秒00–59、0–6位小数、`T`、末尾 `Z` 或±HH:MM（绝对offset≤14:00）；拒闰秒、24:00、无offset、-00:00未知offset、时区名、相对时间。按UTC微秒比较，不按字符串排序；跨边界UTC超年域拒绝。DATE：只表示日期，无时刻，offset明确；不暗添午夜。UNKNOWN：两观测时间列与utc_offset均空；不以 recorded_at 补齐。

recorded_at 为宿主保存UTC时间，只标记录行为；TTL用单调时钟，不被系统时钟回拨续命。空间显示时区首期固定UTC，DATE原日期不被转换；不支持IANA/DST日归属或跨日聚合，两转换示例不依赖日期。若后续规则要求日归属，需新时间profile。A18。

source_kind / nature / trust 独立；CSV、SYNTHETIC、DECLARED可同时成立，信度不因合成自动改写。核心类型支持三种nature，合成向量可模拟REAL枚举作策略测试；运行入口拒非SYNTHETIC。计算必须同nature分区，混合规则首期拒绝。A05/A18。

## C06 确认、会话与人工/工程证据

流程：选文件→冻结校验→预览→选集→核对→新鲜确认→原子保存→回执。只允许会话内命令；无可持久 `--yes`、confirmed=true 或可重放确认文件。预览TTL为创建后15分钟（不因重绘延长），确认在最终提交复核前最多60秒、只能消费一次。会话为随机session_id+host_generation，另有policy_epoch；重启/退出/撤销会话令其失效。

确认包逐项绑定：space、principal、session、host_generation、preview_id/revision、preview_digest、精确选中集合及摘要、dictionary/rule/numeric/time/selection/policy版本、policy_epoch、operation、request_id、source_id、expected_revision（适用时）、是否附带计算命令。任一不同、TTL过期、撤销、请求冲突须拒绝；入队时有效不代表事务开始时有效。确认包是宿主私有对象，不是 bearer token 或人类证明。

终端模式要求stdin和stdout均为TTY，展示合成标识、来源/选中排除统计、raw与规范差异/时间未知/舍入预告，可逐页查看全部行（200/页）；最后显示精确请求及摘要并由操作者键入 `SAVE <request_id短码>`。显示摘要是绑定工具，不代替可读预览。TTY只是交互条件，记录 `INTERACTIVE_UNVERIFIED`，不自动签发 HUMAN；自动TTY驱动也只能在验证报告记 ENGINEERING。只有 Oss 实际操作与反馈并绑定receipt，另登记本人验收。A25。

工程注入编译在测试 harness 内，不进入发行CLI，无TTY只可 validate/纯compute或明确拒绝；工程持久测试使用独立合成根与 ENGINEERING 确认来源。类型边界和SQL约束共同禁止 candidate/解释冒充事实。更正、撤回、导出/恢复的确认使用相同绑定协议但 operation不同，SAVE不得授权EXPORT/RESTORE。L03持续admission首期接口返回 NOT_SUPPORTED，不创建许可。A07/A08/A14/A25。

## C07 事务、资源与计算发布

原件小BLOB、来源、选中观测、确认事件、request receipt、data_revision及可选计算job在**同一短 SQLite 事务**提交。未选行保留在完整原件但不形成正式观测；预览必须说明“保存整个原件，只有选中行成为观测”，避免误解隐私范围。receipt保存确认依据，不保存可重放令牌。

宿主持生命周期OS租约；单写执行者拥有SQLite连接与事务；纯解析、摘要、用户等待、文件编码、数值计算都锁外。数据库事务内只做有界读写、版本/确认有效性复核和约束，不回调终端。内存队列锁仅操作队列，不与DB事务交叠。SQLite配置 WAL、foreign_keys=ON、synchronous=FULL，读回核对；一台本机单写者不代表WAL无故障，版本须按A26准入。

计算捕获从同一快照获得完整候选内容+refs+data_revision+定义版本+policy_epoch；内部数据读取也按 C09 审计。释放事务后仅把不可变输入交给一个计算worker。发布短事务重核输入各revision/撤回状态、定义版本、选择集合和policy_epoch，且全局data_revision相等；首期可保守地把无关数据变更也判为 STALE。陈旧run保留历史但不更新current；新增来源即使旧refs未变也能使默认单值选择陈旧。

保存后计算失败不回滚保存。首期只执行显式计算或保存确认中明确包含的两个固定规则；job最多一个批任务，分批256条处理，不每条建独立常驻worker。重启将已提交未完job标 INTERRUPTED，**不自动重算**；用户重新发起compute，绑定现会话计算授权，保留旧attempt。取消结果发布前生效，发布后不能假称未发布。A11/A17/A23。

## C08 失败、UNKNOWN、取消与真退出

| 观察/状态 | 对外语义与下一步 |
| --- | --- |
| 校验/确认拒绝、未提交且回滚已证 | NOT_COMMITTED；正式数据无变化；修候选后新鲜确认 |
| COMMIT成功 | COMMITTED；receipt含原件/来源/obs refs；后续计算独立状态 |
| 回滚/提交结果无法判定，或响应断管 | UNKNOWN；不声称失败，不自动换ID/重发；只查原request_id |
| 健康同库独占打开后receipt存在 | 返回原COMMITTED，不重用旧确认、不新增来源 |
| 原请求已排空/原进程结束、完整性检查通过且receipt不存在 | ABSENT_CONFIRMED；可重新预览并新确认，禁止自动重演 |
| 库不可用/校验失败/原写者仍在途 | 仍UNKNOWN；空查询结果不当作允许重试 |
| 提交前接受cancel且回滚已证 | CANCELLED_NOT_COMMITTED；无正式数据 |
| 已提交再cancel | TOO_LATE_COMMITTED；可取消未发布计算，不撤回观测 |
| 计算失败/取消/陈旧 | FAILED / CANCELLED / STALE；保存回执仍COMMITTED |

命令错误含 code、stage、commit_status、retry_action、opaque request_id，不含原值/路径。最小类别：INVALID_INPUT、LIMIT_EXCEEDED、CONFIRMATION_EXPIRED、REQUEST_CONFLICT、VERSION_CONFLICT、AUDIT_UNAVAILABLE、BUSY、STORAGE_FULL、STORAGE_IO、UNSUPPORTED_SCHEMA、SOURCE_UNAVAILABLE。它们不是旧错误码兼容表。

BUSY最多总250 ms可取消等待，不无限退避；明确回滚后才报未提交。磁盘满/IO必须检查事务结果；事务后仍不明即停止新写并保持UNKNOWN。任何再发保存都先查原请求，已存在的同摘要直接回receipt，即使原确认已过期；这只是读取，不是重新授权。

正常quit/EOF：拒新命令→使未消费确认失效→取消未提交工作→收束正在提交事务并确定/保留UNKNOWN→把未完任务置终态→join worker→关闭游标/连接→释放租约→真实进程退出。5秒是拟目标，不可用SIGKILL冒充成功；超时报告未正常退出，保留证据。Ctrl-C/崩溃/强杀单独视异常，OS释放锁后新进程恢复SQLite并只查已提交记录；旧preview/确认不恢复。A09/A10/A11/A12/A13/A14/A23。

## C09 访问、审计和三种权利动作

| 类型 | 操作及范围 | 审计与输出 |
| --- | --- | --- |
| READ | help/能力/不含数据的会话与任务状态；无自动重算/摄入 | 不暴露数据、来源路径、原值或业务计数，无审计写 |
| WRITE | create、confirm-save、correct、retract、compute、cancel、session-revoke | 接纳/拒绝事件按操作持久；正式变更与receipt同事务 |
| READ_WITH_AUDIT | 数据/来源/原件/receipt详情、计算输入捕获、导出/备份 | 每个语义请求/每页/每个原件读取必须持久审计，失败不交给worker/TTY/文件sink |

内部SQL查询并非豁免：同一操作内有界多条SQL归一个事件，绑定完整范围和snapshot；新增查询、分页、重试重新取数据是新事件。WRITE内所需数据读取包含在其同事务事件中。预览文件读取由明确选文件动作授权，事件在会话内记录，保存时与确认落库；未保存预览不写正式观测，退出不恢复确认。

获准数据页上限200条/1 MiB；单原件读取独立上限10MiB并按该source一次审计，不能借分页截断冒完整原件。单计算选择组上限10,000条，超过返回LIMIT_EXCEEDED，不丢多余refs凑单值。Tread先取得一致DTO，Twrite核epoch与data_revision并持久写 `RELEASE_INTENT` 后才能交付；变更则丢弃并最多重取一次，之后显式STALE。审计不能证明已看到/送达；输出失败记DELIVERY_UNKNOWN（追加失败也失败时仍不编造已送达）。拒绝尝试记理由/不透明ID，审计不可用时不给任何数据，只显示固定错误。禁止抽样、异步补记后先放行。审计记录本身的内部插入不递归审计。

同一会话中30秒内重复渲染**同一不可变DTO**、同一用途/通道/epoch不新增数据访问，可复用原事件；到期、分页、刷新取库、切主体、撤销或新通道必须重新审计。首期CLI不建立持久显示缓存；host每次释放前串行核epoch，session-revoke与下一次释放具有确定先后。已进入TTY/OS缓冲的数据不能收回。

R01只开放当前本地TTY与用户确认的本轮本地导出/备份文件sink；不向pipe、HTTP、模型、设备或第三方应用释放，自动测试sink只在隔离harness内。EXPORT须独立确认完整范围和目标能力，不能从READ推导。文件sink仅能在获准运行根的exports/backups下create-new，不覆写/不跟随软链；首期外部通道关闭。

撤回观测：追加RETRACTED、失效current、保留历史和原件。撤销许可：首期撤销本地会话/epoch并丢弃待释放DTO，不删观测；外部grant撤销 L02 尚未实现。擦除原件：首期返回 NOT_SUPPORTED；后续独立影响预览/确认→持久intent→阻断读取→按覆盖范围处理→最小回执，恢复只完成已提交intent中的机器步骤，不能扩大范围/重新作人的决定。WAL、备份、快照、SSD残留及已导出副本明确列为覆盖验证，物理不可恢复性 UNKNOWN。A19/A20/A24/L01/L02。

## C10 导出、重建、schema与备份

### C10.1 JSON-PACKAGE/1 完整包

目录为 `manifest.json`、`data.json`、`originals/<source_id>.bin`，相对路径封闭、不可含链接/遍历；data采用C14N。manifest含format/contract/schema/numeric/time版本、package_id、space/principal、data_revision和审计截止序号、scope、完整性状态、各文件bytes/sha256。自身不递归列Hash，发布receipt另绑定manifest摘要。全部原件按source_id分别列出，不能因同Hash丢独立来源。

data含空间元数据、全部来源及定位、全部观测版本/更正撤回关系、定义、全部run+input refs+状态、确认的历史证据（无可用确认能力）、命令receipt、任务终态/历史、截至cutoff的访问事件。current不作为权威，重建时重算索引/投影；活动session/确认/租约/凭据不导出。无解释对象时明确空集合，不造已实现解释。

原件不可用时列availability及原因，不伪造空文件；此时只能称 `COMPLETE_METADATA_ORIGINALS_UNAVAILABLE`，不能标 `COMPLETE_WITH_ORIGINALS`。原件应有却损坏/Hash不符则导出失败 SOURCE_INTEGRITY_ERROR，不能悄悄降级。R01没有擦除入口，但合成损坏/不可用夹具仍须验证边界。

导出进入有界维护模式暂停新业务写（取消/退出仍可达），各页短快照同data_revision，审计事件独立追加不改变它。私有staging文件不是已释放包；所有内容写入、flush/fsync、清单核对及最终授权审计持久后，才原子rename到确认的create-new目标。导出自身事件在cutoff之后，单列导出receipt以避免自引用；有任一步失败不得出现“完整包”目标。中断留下自有.partial，显示INCOMPLETE，重启不自动发布。审计提交后输出失败仍可能UNKNOWN，不能声称已交付。

### C10.2 CSV-PROJECTION/1 有限投影

`observations.csv`为全版本观测投影，列固定：`space_id,observation_id,revision,status,source_id,record_ordinal,metric_id,value_state,raw_value,canonical_value,unit,time_kind,observed_at,observed_date,utc_offset,nature,trust_tier,recorded_at`；`manifest.json`说明scope、各列含义、编码、遗漏项、文件Hash、snapshot、canonical profile和spreadsheet_safe=false。CSV无隐藏公式改写，面向机器，不自动打开表格程序；展示/打开电子表格的安全策略另定。所有数值文本准确保留。

单独CSV+manifest**有限**：遗漏完整原件、定义/run、确认/回执/审计与全部关系，不可恢复空间。若用户选择完整携带，必须同时产出JSON完整包并在CSV清单引用其manifest摘要；不把有限CSV宣传成备份或假装和CSV/1导入格式相同。

### C10.3 对照与恢复

R01-C提供工程离线重建验证器，仅读取本轮受控导出包，不暴露通用生产导入命令。校验清单/Hash/引用闭包/唯一性/版本链后，在隔离新目标重建逻辑模型并比：space/principal、source集合、每个原件字节、定位、obs各revision及状态、前版关系、run inputs/定义/状态、确认/receipt与审计cutoff。比较规范字段和关系，不比较SQLite文件字节；不得把历史确认当新授权。损坏/缺文件/重复ID/跨空间引用/将解释塞事实都拒绝。A22。

`create`只创建不存在的新空间目录，初始化schema=1、application_id=0x50544453、contract=0.2.1、policy profile并原子建立；中断的CREATE_INCOMPLETE保留，不冒充成功、不覆盖。`open-existing`禁止CREATE flags；先取租约并无写检查header/application_id/user_version，schema≠1拒绝。只读schema核对若因WAL恢复等需要写就拒绝预检；已识别schema1才允许正常SQLite恢复，恢复后重核完整元数据/外键/完整性，出现不一致停止写。未知schema测试须验证DB/WAL原字节不变，不调PRAGMA journal_mode后才拒绝。

R01包含同schema合成备份/恢复：维护模式+SQLite backup API生成新文件并校验完整性/manifest，不能裸拷活跃.db遗漏WAL。恢复需独立确认、只到不存在的新目录、验证同schema/完整性/原件/receipt，旧空间不覆写；新会话，不恢复人的决定，恢复副本是隔离恢复分支，不宣称与仍活跃原空间同步。旧库自动迁移、新schema升级/降级不做；以后独占、先校验备份、版本化迁移和回退另立任务。A21/A22。

## C11 两种非医疗例子

| 资源 | 语义 | 规则/例值 | 共同机制与反例 |
| --- | --- | --- | --- |
| EXAMPLE.DURATION / duration-seconds@1 | 一次虚构工序持续时长 | ms→s，p/q=1/1000，1500→1.5 | SCALE_RATIO、NUM-DEC18-S6/1；负值拒绝，不含睡眠/品牌 |
| EXAMPLE.LENGTH / length-meters@1 | 一段虚构材料的长度 | cm→m，p/q=1/100，123.45→1.2345 | 同算子；把cm当ms拒量纲不符 |

两例字典/规则放核心外受控resources。规则只含metric/维度/单位/p/q/允许状态/非负约束及版本，不允许SQL/脚本/网络。同值不同来源仍保留、多候选返回CONFLICT；转换输出是派生对象。两例通过只证明该安全算子和profile，不代表所有领域已适配。A01/A02/A15/A16。

## C12 验收、收敛与后续门禁

[验收矩阵](ACCEPTANCE_MATRIX.md)与[机器清单](tests/acceptance-cases.json)定义每项正例、有效反例、证据及分片；原R01 A01–A27作者成绩为历史；D-006仅受影响项重新验证，完整状态分层见本轮矩阵，L01–L04仍NOT_IMPLEMENTED_NOT_RUN；准确实现/接入/运行/独审/本人状态以同版清单为准。R00环境/文档自检不充当产品证据。

[待决登记](.ai-context/OPEN_QUESTIONS.md)给OQ-001–009逐项推荐与限制；无待用户选择的内部函数名。Owner一次集中决定候选契约、R01范围/目标/依赖准入流程和Writer/独立运行根。产品编写/运行仅在该决定落盘后成立；独审无指定人员则NOT_RUN，不能把作者复核叫独审。


## C09.1 R01 审计容量修订（D-005已授权）

普通业务审计与维护导出审计在同一SQLite内以class区分，不增加数据库。BUSINESS事件上限1,000,000；到预警阈值后拒绝新增业务写入，但允许本地主体重新建立仅维护会话并执行已确认的导出/备份。预警阈值为上限减去队列最大已接纳32命令的最坏审计成本；每命令最多1个事务事件，故阈值999,968。已接纳且在域内的在途命令仍须原子复核；不把拒绝审计刷入普通预算直至挤掉退出能力。

维护导出采用等效的**单操作原子审计**：一个maintenance operation绑定确认、完整scope、snapshot/data_revision、导出格式/目标不透明ID以及最大范围；同事务提交一个MAINTENANCE RELEASE_INTENT审计事件和一个有界操作状态行后，方可读取/编码该快照及发布目标。内部各页是该完整操作的有界子读取，不对每页重复消耗事件；范围/快照/主体/会话变更必须终止原操作，不能复用授权扩域。最大512MiB包，无论页数（最多512个1MiB输出块加有限表游标），所需审计数恒为**1个完整操作事件**，依据为固定scope的全部子读取都被同一已提交授权审计覆盖，而非采样丢事件。原子状态行承载PENDING/PUBLISHED/FAILED/INTERRUPTED，是受控任务状态，不覆写历史审计。

MAINTENANCE事件不计入普通事件条数上限，但仍受实际磁盘、单空间/单操作支持域与本轮运行预算限制。每次先实际提交所需审计/状态资源，提交失败则完全不释放；并不承诺有限磁盘可无限导出。活跃维护操作最多1；第二操作在获取维护槽前明确BUSY，不能共享确认或跳过审计。失败/中断后的历史事件保留，重开将未终结操作标INTERRUPTED，清理只限自有临时句柄，不自动发布或重放确认；新鲜确认的重试重新分配MAINTENANCE事件，不受BUSINESS条数耗尽阻断。

业务满时仍可使用维护模式，不靠删除历史/绕过审计/不透明固定预留量腾挪。实际磁盘/元数据写入资源耗尽，明确AUDIT_UNAVAILABLE或STORAGE_FULL；无完整目标发布。目标已原子发布但状态写回失败时只报DELIVERY_UNKNOWN，依据持久RELEASE_INTENT和目标身份回查，不能谎称未发布或自动重发。备份属于同等维护操作；恢复到新根仍须独立确认，不借旧授权。

A19/A22/A23增验：999,967/999,968/1,000,000临界，业务容量满下仍能受审计导出；并发第二导出BUSY；审计事务FULL时零释放；staging中断不自动发布；重启后新确认可再次维护导出；真正存储不足仍失败。R00封存证据不改。


## D-006 独审修复澄清（不改变存储schema/包格式）

### C10.4 完整性证据分层

文件字节完整性：公开包文件的字节数/SHA与清单一致，仅证明相对于该清单。包内关系一致性：确认与保存/更正/撤回回执、每个观测版本、来源创建者、data_revision连续提交、计算job/run及完整结果分组/输入选集、维护确认/job、RESTORE确认、必要审计的双向闭包；审计序列1..audit_cutoff无缺口。PUBLISHED/STALE计算任务必须有run；其结果集合必须等于按该次快照、性质/时间/metric及显式选择重建的全部分组，不仅逐条检查现存结果。拒绝孤儿、重复、缺失或错误替换。

导出是manifest给定data_revision和audit_cutoff的完整历史快照；当前导出操作的确认/job及该操作审计在cutoff之后，按原格式不包含在本包。过去维护操作、RESTORE及其审计必须闭合，不能把这一准确边界当任意省略记录的理由。CANCELLED计算可在纯计算取消时没有run，也可在已算完但取消发布时有完整run；此差异仅靠现有job状态不能证明是否曾丢失run，需要可信源对照。

相对于可信源的集合完整性：仅有自声明Hash和关系不能证明整包没有被一致重写。重建器无外部可信摘要时只报告INTERNAL_CONSISTENCY_ONLY，source_set_integrity=UNVERIFIED_TRUSTED_SOURCE_REQUIRED；不得标完整恢复PASS。调用者独立取得原包manifest SHA-256后，匹配才报告PASS_TRUSTED_MANIFEST / MATCHES_CALLER_TRUSTED_MANIFEST；该信任前提必须来自包外可信来源，而非从待验包现算再自证。此匹配证明对应原包，不能自行证明原包相对于数据库/现实世界完整、签名者可信或操作者真人；必要时需另做源数据库对照。首期不新增签名/密钥/分布式平台。

### C09.2 请求结果回查

Store::request_status为READ_WITH_AUDIT，查同一正式SQLite中的receipt、job、confirmation；仅三者都不存在、查询与审计都成功才ABSENT_CONFIRMED。旧receipt接口仅保存/更正/撤回回执；命中维护或仅确认记录时明确REQUEST_KIND_REQUIRES_STATUS，None不定义跨类型请求缺席。

统一状态包括COMMITTED、PENDING、PUBLISHED、FAILED、INTERRUPTED、DELIVERY_UNKNOWN、ABSENT_CONFIRMED、UNKNOWN；保留已有正常关闭取消的CANCELLED。计算job ID不冒充提交请求，查询返回UNKNOWN并标kind及job_state。维护结果含持久job_state、operation、target_id、target_state；目标只从已确认历史取准确路径，在受控根下只读检查manifest身份。MATCHING_MANIFEST仅表明可能已释放，不代表目标所有字节或最终状态更新已核验。已持久PUBLISHED作为历史发布记录保留，即使目标后被删除也不改成ABSENT。

目标存在匹配清单而持久状态未记PUBLISHED，保守报DELIVERY_UNKNOWN（包括重启后的INTERRUPTED/CANCELLED）；目标无法核实则UNKNOWN，不能由普通receipt缺行推断未执行。发布后最终状态写失败，CLI携原request_id报告DELIVERY_UNKNOWN。审计失败不释放查询DTO，CLI仅回UNKNOWN、原请求ID及错误码，不自动换请求重试或重放发布。

### C10.5 同schema备份身份

restore在创建目标/消耗新确认前，从只读备份数据库独立读取space_id、principal_id、data_revision、contract及PRAGMA user_version，与manifest逐项比较；文件Hash、schema/preflight/integrity另行成立。会话即使由manifest构造也不能代替数据库权威身份核对。不符为BACKUP_IDENTITY_MISMATCH（不支持schema仍UNSUPPORTED_SCHEMA）；目标不存在。保留新确认、只到新目录、policy_epoch递增/旧任务中断及隔离分支规则。

D-006另批准RUN_ROOT唯一切换为/Users/osszhaoke/Downloads/PTDS-Rust-R01-Audit-Fix-Run-01；原R01运行根只作冻结历史，不追加。独立复审NOT_RUN，HUMAN NOT_RUN，无正式签收/R02/真实数据许可。


## R02 / D-009、D-013：schema2 / contract0.3.0实施差量（候选，验证中）

P01–P10及R01封存对象不变。新CLI与Store仅接纳本轮新隔离根下的schema2空间；schema1不迁移、不升级，原二进制及封存证据只读。具体批准语义见docs/contracts/R02_INGEST_CONTRACT_DRAFT.md I01–I04、I08–I12的A/B0/B1部分；I05–I07、移动实现、真实资料均未激活。

- Candidate/ObservationData为共同结构，CSV适配器保留严格原字节与物理定位；IMAGE_OCR/GENERATED_DOCUMENT保存原PNG、独立original/locator/extraction身份、原token/映射及完整候选/编辑链。来源身份与请求/内容Hash分离。数量坐标沿PTDS-C14N/1以十进制字符串编码。
- 图像解码由可信宿主负责，应用层交叉核PNG头、独立尺寸及半开坐标/旋转逆映射；A只使用明确标记的解码/OCR mock，不能代替B0引擎实测或B1实际解码。UNRESOLVED候选可以核对/更正，但不得被选中签发保存能力；置信度不升级信度。
- BeginReview/ReviewResponse绑定单次challenge、候选revision/digest、全集选择摘要、操作、请求、空间/分支/主体与会话；能力只在应用层私有生成。编辑/选择/会话变化使旧决定无效，现有15分钟/60秒期限继续。适配器不能自行提交人工编辑历史。
- HostStorageScope由可信启动入口选择获准A/B0/B1子根，所有Store、输入、目标、备份和恢复使用同一范围；普通命令不能扩大根。仍是单物理空间OS锁Owner，可信同用户工作区，不宣称OS沙箱。
- history_revision每个含可导出历史变更的短事务增加一次；schema内部history_dirty由触发器置位，Owner提交前结算。纯访问审计追加不增加版本。事实data_revision独立；保存回执明确绑定分支、提交history_revision和audit_seq。
- JSON-PACKAGE/2与SQLITE-BACKUP/2使用POST_INTENT_SNAPSHOT/1，包含自身PENDING job、确认及必要审计；各类型实体全集含原件、定位、提取和编辑。最终状态与发布摘要在S之后，进度只在内存。数据页及最终发布重核两revision/epoch/分支；取消/撤权与不覆盖rename共享短临界段，编码/fsync不持SQLite写事务。
- 恢复先核七项DB权威身份、原件与关系闭包；检查至复制保留同一文件内容/身份，create-new分支记录origin_snapshot，原会话不恢复。计算历史以原快照重算对照。包内Hash/关系一致与包外可信来源集合完整性分列；独立发布回执摘要只锚定所发布包，不自动证明与独立源DB全集相同。
- RequestStatus检查正式回执、维护任务和本代次尚未提交的候选请求；后者PENDING/VOLATILE而非持久接纳。查询需审计成功；UNKNOWN不换新ID重复操作。

当前产品独审与HUMAN均NOT_RUN。作者运行证据以D-013最终准确候选清单为准；实现中间版本的PASS不能继承给变更后源码。

### R02 A容量实施细则（D-013，作者验证）
原件raw与所有可导出行的保守JSON上界同事务计量；source三倍、其他实体两倍覆盖派生键集合及清单条目，控制字符按C14N最坏展开补计。固定头部预留1MiB，包仍<=512MiB；普通写入在502MiB计量值处提前拒绝，保留10MiB：维护确认/任务/审计/终态替换四个<=1MiB记录各按两倍计量，加固定头部和定界余量。维护历史/上下文/摘要及审计字段单独限长。维护容量仍可能耗尽，失败不释放；不保证无限次导出。导出清单读取沿用总包512MiB上界，避免普通输入10MiB限制误用于大清单。62次真实大提取候选保存后新增被原子拒绝，260444458字节完整包仍发布；这是有界容量反例，不是M4性能目标通过。身份和结果见本轮A-slice/ENGINEERING_GATE.json。

### R02 B1宿主实施细则（作者工程验证，待独审）

HOST/1当前采用私有继承管道：4字节大端长度，显式hello版本，C14N输入<=10MiB/输出<=24MiB，队列4、片段/输出5秒截止。Swift拥有一个窗口/一个选定worker及管道；Rust子进程拥有唯一Store和当前会话。能力不可从wire反序列化。LOCAL_HOST_UI在建立新随机session/generation时固定，不把既有TTY能力改标签；正式保存/新来源读取/页/回执查询须持久审计。未提交候选只在本代次报告PENDING/VOLATILE，重启不恢复。

ImageIO先独立解码固定合成PNG并核像素上限，Rust核原件Hash/头尺寸，worker给出的尺寸/矩形/旋转再交叉核对。用户选定的外部合成输入属于尚未正式保存的摄入预览；正式Store原件再读统一SOURCE审计，未提供正式原件再OCR的旁路。SOURCE返回完整commit原识别/编辑/回执，单次追溯<=8MiB，超限明确拒绝而不截断；完整导出通道仍受既有总包预算。PNG原字节以base64传输，CSV保持严格UTF8，Hash错误与“不适用UTF8”不混淆。

原字段UNRESOLVED，必须明确核对/编辑并在选中集合中有效后才能保存。窗口更改文本时清除本地确认；应用编辑使核心旧challenge失效。未映射项目不默认选择已知定义。明确新鲜确认仍60秒；自动化按钮操作只记ENGINEERING。取消丢弃候选/worker结果，已提交报告TOO_LATE_COMMITTED；响应丢失先查询原request_id。退出等待本进程终态，不能仅根据EXIT_READY自称退出。

FramedChild只控制自己创建的进程/组，先核父退出，再核组；残留TERM250ms→KILL→有界核实。清理或未知终态不得称正常；worker无Store权，SBPL拒绝网络及无关用户目录。调用者可信/非恶意换链前提不变，不声明任意OS隔离。

B0精确准入/对照见本轮B0门禁。Paddle仅桌面B1临时选择，内存目标未达；Tesseract保留测试基线，移动ONNX运行时未准入。R02最终作者/产物/运行身份、相关重用范围及开放限制以本轮candidate-manifest、B1-slice门禁和REPORT为准；C/D/真实数据/发布不在范围。

### D-015 / B1-IR-001 请求回查澄清（不改schema及wire版本）

HOST/1 request与TTY receipt共用Store::request_status的READ_WITH_AUDIT。持久回执/任务/确认先于Session预览；保留的预览不是持久请求状态权威，不能据它短路回查。只有Store经审计返回ABSENT_CONFIRMED且本宿主确有该OCR工作job时，才补充PENDING/VOLATILE、kind=OCR_WORKER、stage=OCR_PENDING。尚未提交的候选由Store返回PREVIEW_UNCOMMITTED；这不是保存任务正在执行或自动重试许可。提交前失败并成功回滚可保留候选，旧确认已消耗，须新的明确确认；取消候选后原请求ABSENT_CONFIRMED。正式回查审计/存储失败不释放DTO，不以候选回退成PENDING，也不生成新ID重试；UNKNOWN沿原请求在恢复后回查。正常保存后同一会话立即、page/source后、清除预览及新进程重开均须返回同一COMMITTED回执。原件、更正链及事务语义不变。

## D-018｜C0批准版本差量（实施中，未运行验收）

负责人已批准R02-C-SYNTHETIC-INGEST-01：仅新C/schema3空间，contract0.4.0、JSON-PACKAGE/3、CSV-PROJECTION/3、SQLITE-BACKUP/3；这取代旧草案C的0.3.1及把未来C关系装入包2的拟议说明。A/B0/B1已封存schema2/0.3.0/包2不改变、不迁移。准确写集、14组C用例与停止独审门禁见delivery/r02-b1-human-next-20261111-r01/C_*及本轮delivery/r02-c-synthetic-20261111-r01/C0_VERSION_DELTA.md。新版本的批准不等于已经实现或运行通过。

C0的HRS规范使用许可尚缺适用依据，协议分支停在准入，继续独立的纯许可部分；不得把公开可读或合成输入当授权证明。B1真人反馈已按USER_REPORTED_SYNTHETIC_JOURNEY_PASS接收，旧文档NOT_RUN是历史，不再要求重跑。Paddle内存目标及D/真实数据/设备/发布门禁不变。

D018负责人追加批准：本轮C使用自定义PTDS-SYNTHETIC-EVENT/1，严格四字段JSON（format/metric_id/value/unit），复用EXAMPLE.DURATION/ms与EXAMPLE.LENGTH/cm；来源SYNTHETIC_EVENT，宿主事件ID/顺序及实际取得时间单独保留，不称设备身份/序号/时间。HRS适配器不创建，HRS_LICENSE_PENDING是后续设备接入前置而非本轮C门禁。三文件替换和去除心率资源已准确批准，其他schema/容量/许可/审计/完整集合/恢复/独审要求不变。

## D-018｜C最终实施差量（作者工程验证，待独审）

本节在本轮C范围取代此前C0“未实现”措辞，保持历史原文。新C/schema3、存储contract0.4.0、JSON-PACKAGE/3、CSV-PROJECTION/3、SQLITE-BACKUP/3已接入独立CLI产物target/r02-c/debug/ptds。旧schema2/0.3.0/B1产物不迁移、不替换；HOST/1仍只提供已实现CSV/图像核对能力，不宣称已提供持续摄入wire或移动宿主。

C源为自有PTDS-SYNTHETIC-EVENT/1：UTF-8严格JSON，恰为format、metric_id、value、unit四个字符串；重复/多余字段、JSON数字、未知定义/单位及不支持数值语义拒绝。仅EXAMPLE.DURATION/ms和EXAMPLE.LENGTH/cm。每次接收独立32位十六进制event_id、observation_id和单调receive_index；source_id=event_id，完整原字节（含行分隔符）保留。宿主UTC和本会话monotonic_ms独立保存，观测时间仍UNKNOWN；device_id/device_time/device_sequence为null及NOT_APPLICABLE_TO_SYNTHETIC_SOURCE，不伪装CSV或HRS。

GrantScope冻结space/principal/session/generation/epoch/branch、stream、adapter/format、metric集合、purpose、nature、操作、原件保留、持续时间/事件/原字节配额；新鲜明确确认只签私有能力。一个空间至多一个ACTIVE/PAUSED许可；10分钟、10000事件、10MiB任何先到截止。单调起点/截止点与SESSION_HOST_MONOTONIC进入历史，恢复不得跨会话重用。暂停/恢复不延长截止；断连使代次递增并暂停；撤销/失效/关闭/重启不自动续权。工程PTY确认均HUMAN=NOT_RUN。

一Store/OS锁Owner；内存队列2批，每批≤32事件、原件≤512字节/事件、元数据加原件≤64KiB。队满暂停生产，不丢样本冒充成功；仅内存接纳不算持久。每个grant最多一个持久PENDING意图，先持久审计再进入短事务。提交同事务写原件/事实/事件/回执/必要审计与data/history revision。解析和序列化锁外；锁内重核上下文、当前有效许可/代次/单调时钟/限额、取消与意图状态。相同批请求及摘要回查原回执；同事件ID重投指向原批，同值不同ID独立保存；混合重复/冲突明确拒绝且要求查原请求。

RequestStatus统一检查receipt/job/grant_control/batch_intent；各类逻辑Owner请求ID必须互斥，confirmation/batch_receipt为从属记录。旧SAVE/AMEND/COMPUTE/维护/RESTORE也复用命名空间检查；碰撞拒绝REQUEST_CONFLICT，已污染集合拒绝REQUEST_NAMESPACE_CORRUPT，不以表优先级遮蔽结果。持久状态先于预览，统一回查和grant_status使用READ_WITH_AUDIT的MAINTENANCE容量，审计失败无DTO；这不改变读权限。未执行不等于未知：只有成功查全范围并成功审计才ABSENT_CONFIRMED，UNKNOWN不自动新ID重试。

grant_history、grant_control、batch_intent、batch_receipt、ingest_event进入版本3包的全集和双向闭包；观测/来源/确认/任务/计算结果/审计均保留并验证。POST_INTENT_SNAPSHOT/1包含当前导出自己的PENDING任务，最终发布在快照外。删除、重复、替换并重算文件Hash和集合自声明仍须拒绝关系错误；完全一致重写只凭内部数据无法证明相对于可信源完整。文件字节、内部关系、包外可信摘要三层分列。版本2重建分派保留，已用只读旧合成包验证，不运行旧产品或数据库。

恢复逐项核数据库权威space/principal/data_revision/history_revision/contract/schema/branch，目标创建前拒绝错配/已用请求；恢复到新分支、旧确认和活动许可均不复活，遗留PENDING变INTERRUPTED。真实正常退出须exit0、wait及自有进程组不存在；断响应/故障exit86/101只算异常恢复证据。CLI普通队列32与优先暂停/撤销槽分开，接纳/提交与有效控制使用同一短发布互斥边界；控制生效前完成的提交仍COMMITTED，之后禁止新提交，已退出队列不重放。

业务审计预警999904=1000000−32×3；普通计量预警524573088字节=512MiB−10MiB维护导出预留−1812064字节C控制预留。C控制预留按34个槽、每槽3个≤4096字节记录和2个最坏7175字节审计记录、每行2倍计量加4推导。完整证明见delivery/r02-c-synthetic-20261111-r01/AUDIT_CAPACITY_PROOF.md。真实资源耗尽仍失败，无无限导出承诺，不删历史腾空间。

作者证据见delivery/r02-c-synthetic-20261111-r01/REPORT.md、EXECUTION_RESULTS.json、candidate-manifest.json及AUDITOR_HANDOFF.md；只到READY_FOR_C_INDEPENDENT_REVIEW，独审/HUMAN NOT_RUN。HRS_LICENSE_PENDING只阻断后续设备适配，真实数据/实机/移动/发布未获准；不改变Paddle历史内存目标未达及B1真人限定接受。

## D-023｜Oura O1/O2 差量，contract0.5.0 / schema4 / 包4

只适用新Oura合成空间；不迁移/重开C/B1真人空间。详细语义见 [Oura契约](docs/contracts/R02_OURA_CONTRACT.md)。PROVIDER_API保留字段投影响应原字节、页链、JSON定位、vendor ID和内容版本；同值不同ID独立，同ID当前同版本复用观测，每次原页仍独立。两集合七日窗口完整后原子提交；不是BLE或完整厂商传感原件。

PermissionScope绑定上下文、连接/代次、窗口、原件保留、600000ms/2000记录/10MiB上限；每集合32页、单页1MiB。单调起止与提交时间持久化，恢复/重建核时效、提交前最新有效许可修订及累计用量，不恢复计时或许可能力。job同一命名空间承载PROVIDER_CONTROL/SYNC/TOKEN；UNKNOWN先查原请求，令牌轮换不盲重试。OAuth不等于本地保存许可。

唯一Store采用SQLCipher4.20.0/SQLite3.54.1，schema4拒绝无密钥打开。平台密钥与独立备份密钥分离；恢复前核manifest与库内space/principal/data_revision/history_revision/contract/schema/branch，新分支和新密钥，旧会话/许可中断。普通包不带令牌、client secret、state或密钥。合成CLI恢复口令是公开固定夹具，不是实际用户密钥方案。

包4在包3上增加provider_permissions/pages/versions/receipts；原字节、实体全集、双向引用均检查。自声明Hash不能证明相对可信源完整，需包外可信摘要。JSON导出是明确受审计的明文释放，不等同加密备份。审计容量、预留及耗尽失败门禁不降；新增历史纳入同一计量，控制/查询用维护预留。

服务可由非CLI调用并返回结构化状态；Core未加Oura/系统/网络分支。后续Windows/macOS采用Tauri2+单一前端，平台路径/凭据/回调/生命周期薄适配。本片没有GUI、Windows运行或真实HTTP适配/监听，O3另立任务。OA16/OA17/独审/本人反馈均NOT_RUN；N-015厂商依据和E17真实安全准入仍独立。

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


## D-040｜真实模式及合成工程支持


本轮只使用自造数据和虚构凭据。data nature=REAL的测试记录仅验证类型传播，environment=SYNTHETIC_TEST、证据ENGINEERING_SYNTHETIC；不能把它们称为真实Oura资料。旧schema1–5 SQL、二进制、空间及封存对象不迁移。

## 同一正式权威

AssetProfile/2严格区分合成域与生产REAL域。模拟REAL使用专属purpose=SIMULATED_REAL_TYPE_COVERAGE，不能通过只翻转nature取得生产准入。SQL observation触发器与space.admission的权威nature一致；REAL仅允许PROVIDER_API和人工更正。普通CSV/OCR/合成事件入口仍只接受合成资料。批准的第51/52项补充复用ObservationData/Candidate及CSV解析器，人工更正保持原字节REAL与原版本，不复制解析机制。Core未加入品牌、网络或指标分支。

首次七天只是回填窗口；默认retention deadline为空。同空间后续手动前台同步按连接/集合/vendor ID/current version确定性追加；无新事实时仍保留同步原件与回执。OAuth过期、暂停、断开不删除历史。旧定义、时间、来源、修订和计算引用保留，恢复不激活旧许可。

## CHECK与SAVE

非CLI Flow.check先复核当前准入并取得单次确认，完整取齐两集合才形成Conformity。Conformity只含非正文计划；不含响应、数值、数量、内容Hash或游标。Store保存独立PROVIDER_CHECK job/confirmation/audit，state=COMMITTED，语义CHECK_PASSED_NO_SAVE_PERMISSION。未完成网络/解析检查不产生健康事实或半包，原请求仍由审计查询裁定，ABSENT_CONFIRMED只适用于已核正式Store的结果。

REAL保存必须同时具有当前Store会话中的检查能力、已提交检查事实、同一主体/空间/branch/session/连接代次/窗口/profile、检查后600秒内，以及独立GRANT_START确认和有效SAVE操作范围。声明profile/Readiness、复制历史CHECK、移植JSON不能取得上述能力。重新检查先失效旧结果；取消先关闭易失能力，再记录CANCELLED及必要审计。审计失败不能继续使用旧结果。历史已使用的检查取消不抹去此前合法保存依据；双向关系核对控制发生在取消前。重启不重建任何检查或保存能力。

SAVE重新抓取并复验，终页与当前许可核验后一次事务提交；网络/解析在写事务外。结果未知沿原request查询；不会自动生成新ID重发。CHECK/SAVE及维护的查询仍READ_WITH_AUDIT。原件缓存有界，ResponsePage及直接持有原字节在结束时清理；不声称能证明OS、内存分配器或解析器所有临时副本物理不可恢复。正式健康响应不进日志或临时文件。

## 生产入口与工程入口

`oura-o3 create-real-fixture <本轮合成根> <标签>`只用于自造类型覆盖，不能选择个人根或生产Vault。`oura-real create|authorize-existing|open-existing <工程治理根> <标签>`为本人入口：固定平台个人根、独立生产Vault service、同一前台线程/有界队列/Store流程；无URL、CA、代理、fixture或Vault替换参数。生产库不接受合成profile，工程scope不接管生产profile。

OwnerOperation.load读取已有D032人工登记链，校验ACTIVE/grant/DECISIONS/plan、当前执行文件、准确候选及独审、G01–G05和CHECK/SAVE各自条件；复核期间所依赖登记变化会失效。生产候选manifest另含production_entrypoint（准确ptds路径），独立回执classification=INDEPENDENT_REVIEW、verdict=ACCEPT_OURA_REAL_IMPLEMENTATION且candidate_manifest_sha256相同。测试二进制及工程审阅夹具不能铸造生产能力。OwnerOperation.inspect仅返回声明profile，用于非授权检查，不能构造LiveWire或生产保存许可。

登记Hash只是防漂移，不证明许可、法律权利或操作者身份。依据仍为负责人真实批准及独立审阅；同用户可信机器是边界，不宣称抵抗恶意改代码/伪造全套登记。当前D040为real_data_authorized=false，独审未运行，故生产网络不能启用。非秘密G03证据包含client_id和registered_redirect；当前支持的回调只有http://127.0.0.1:8765/oauth/oura/callback，其可登记性仍外部门禁。client secret、token、code及带秘密的URL不能出现在这些文件中。

生产Wire只允许固定官方两集合与TOKEN端点，检查有效时间、窗口、字段和当前登记；禁止测试CA/任意URL/重定向/环境代理。官方登录使用本人本机无回显输入及薄浏览器适配；测试入口只能发送SYNTHETIC凭据到自有短时loopback。credential service为PERSONAL-v6，与旧合成service隔离；恢复branch不能查得可用账号绑定。

## 包与恢复

JSON/CSV/BACKUP均标版本6；包5不能携带REAL。JSON显式包含全部provider集合及CHECK/许可/确认/回执/版本/审计，保留entity_sets闭包。重建器保留包2–5分支，包6检查profile权威及关系，支持本人显式指定`--owner-package-root`，不打印logical_model。文件字节一致、包内关系闭合、外部可信来源集合完整性三者分开；整体一致重写仍需外部可信摘要，普通自声明Hash不证明真实来源。

备份manifest中的schema/contract/身份/profile/revisions继续与解密数据库独立权威逐项对照；错误口令、身份或确认在供钥与目标创建前失败。生产/测试scope不跨域恢复；同schema6隔离分支保留nature/history，不迁移token/client secret/OAuth state/活动许可。本人主动清退沿已受审日志3和供钥生命周期，未另造擦除平台。

## 支持域与限制

当前Mac Apple Silicon、串行、一个本人账号、一个新正式空间，前台手动两集合两指标。每页1MiB、每集合32页、每窗10MiB/2000条、空间原件100MiB、观测版本100000、业务审计1000000、完整包512MiB均不扩大。历史365/3650规模结果仅有界引用，42.42倍增长/617.3MiB限制不豁免，不称任意长期容量已证明。未运行Windows、真实网络或真人操作；不启动GUI、后台服务、其他Agent或清理。

## D-046｜有限产品化合成接入（工程实施中）
新空间采用schema7/contract0.8.0/包7/profile3。CONNECT/1运行准入、app/policy/connection版本关系、有限认证服务与宿主接口见 docs/contracts/CONNECT_V1.md。正式事实/来源/确认/审计/回执仍只有原Rust Store；Core未增加品牌、网络或GUI依赖。旧空间和包2–6语义及冻结身份不改。当前只有独占合成工程入口，REAL/HUMAN/Windows运行未发生。Tauri单前端菜单分析→数据→接入，默认分析；分析卡片未实施。

## D-052｜CONNECT生产路径有限实施差量（尚未工程收口）
新空间schema8/contract0.9.0/包8/profile4，HOST/1消息和确认/审计语义不变。空间权威的schema_marker/user_version/contract/policy/admission必须一致；维护快照同事务读取并核验，不依据调用者标签。共同常量见host_contract.rs；旧空间、旧格式和封存候选不迁移或重标。
生产发行配置采用签名Release/2、AppPolicy/2，固定官方Oura端点；签名和rights_basis引用不能替代适用权利与实际启用授权。工程Release/1仍仅自造响应。原生编译信任根与工程密钥隔离，生产默认缺配置拒绝；CHECK与SAVE继续独立有效确认，健康正文不经过认证服务。七日仅回填，长期累积/携带/隔离恢复义务不降级。
当前新实现和作者证据详见delivery/r02-connect-real-implement-20261113-r01/REPORT.md：原生凭据启动停滞阻断，完整产品旅程及独审未完成，不称真实连接已可用。版本8内部关系与外部可信源完整性明确区分。

## D-070　健康用途原空间的本地存储契约

普通空间继续使用 schema8 / 0.9.0。健康存储使用 schema9 / 0.10.0、profile4。在同一空间验证已签补充件、空间身份、存储结构、当前版本、一次性升级确认和受控副本条件后，单个 SQLCipher 事务提交新标记、表和迁移凭证。空间、主体、分支、唯一 ADMISSION 和原 OAuth 历史保持。普通旧入口须在写入或释放内容前拒绝新版本。包8、旧备份和公共重建协议只处理其原版本组合。

选定连接的健康历史使用同库擦除事务和独立删除请求号。逻辑事务清除目标事实、修订、原页和含正文的回执，旧请求保留最小终态关联。受控读者、WAL 或受控副本未收束时回查显示 CLEANUP_PENDING。续行只处理已确认的同一请求；完成后回查为 ERASED。新摄入需要新的 CHECK 和独立 SAVE。实施、支持域及证据见本轮交付目录。
