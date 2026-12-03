# R02 摄入与宿主契约草案 v0.2

任务 R02-ARCH-DELTA-01 / D-009。状态：READY_FOR_GOVERNANCE_REVIEW_GATE；四项架构差量已收敛，A/B0/B1仅有条件授权，D-007独立权限/执行审阅仍NOT_RUN。本文不是当前产品执行许可。现行 CORE_CONTRACT 文档v0.2.2、存储contract 0.2.1/schema1保持不变。P01–P10不变。I01–I12为新空间拟议规格，所有新行为 NOT_IMPLEMENTED_NOT_RUN；I05–I07和移动实现仅后续C/D参考，不在本次实施范围。

## I01 适用域与复用原则

仅合成输入、单主体、单物理空间单正式Store。适配器可以不同，正式保存/幂等/请求回查/审计/导出/恢复必须走同一应用与SQLite权威。OCR、BLE解析及领域映射在核心之外，不转成伪CSV，不将识别候选或队列当成正式观测。SYNTHETIC只能来自从零构造夹具和限定宿主准入，不能把真实图片或实机信号改标签后准入。

共同类型是带判别字段的信封，而非只含value/time的贫化对象。保留CSV定位变体；新增IMAGE_REGION、PROTOCOL_FRAME变体。首片只启用CSV和图像候选接口，设备变体直到第三片才可提交；能力协商不得谎报支持。领域定义是受限资源，不可携带代码、SQL、URL或模型指令。

## I02 对象、身份与完整集合

所有持久关系绑定space_id和principal_id；运行句柄另外绑定branch_id、host_generation和session。ID由宿主可信随机源分配，碰撞拒绝。示例中的短标签只用于草案阅读，不是实际ID编码。

| 对象 | 主要字段/关系 | 权威与寿命 |
| --- | --- | --- |
| SourceOccurrence | source_id、source_kind、origin_kind、nature、selection_or_session_ref、original_refs | 每次主动选入/每个已接纳报文事件独立；Hash不作身份 |
| Original | original_id、media_type、完整字节数/Hash、availability | 完整原图或完整协议payload BLOB；与来源同正式提交 |
| ExtractionEvidence | extraction_id、engine/model/runtime/config身份、原输出、区域/token、字段映射版本 | OCR原输出和解析结果不可被人工修改覆盖；随保存成为历史证据 |
| Locator | locator_id、source_id、typed coordinates/frame spans | 与权威原件尺寸/长度交叉验证，不能仅相信适配器声明 |
| CandidateSet | candidate_id/revision、全字段集合、选择/排除集合、diagnostics、digest | 内存冻结，未确认不是事实；关闭/TTL失效 |
| CandidateEdit | edit_id、前候选revision、字段、前后字面、原因、actor/session | 修改生成新候选revision；保存时保留更正链，不改变原识别输出 |
| ObservationVersion | obs@revision、metric/value/unit/time/nature/trust、source/locator/extraction/edit refs | 追加事实历史；量值仍用NUM-DEC18-S6/1 |
| AuthorizationEvidence | 单次confirmation或持续grant revision（互斥类型） | 保存历史依据；从不导出/恢复活动能力 |
| IngestBatch | batch_id=request_id、按序event refs、输入摘要、authorization_ref、状态 | 第三片持久任务；与普通保存共用请求状态语义 |
| Receipt | request/kind/digest、精确source/obs/event集合、data_revision、audit refs | 原提交原样回查；异摘要冲突，不覆盖 |

source_kind=IMAGE_OCR表示图像提取来路，origin_kind=GENERATED_DOCUMENT说明原图来源；后续真人文件另需准入。设备为source_kind=PROTOCOL_EVENT、origin_kind=SYNTHETIC_REPLAY；协议名BLE_HRS_1_0不等于本轮发生过蓝牙传输。未来实机另用origin_kind=BLE_NOTIFICATION和REAL准入，不能复用合成回放许可。

来源出现、内容Hash、请求ID、设备物理事件四种身份独立。同图主动二次选择是两来源；同报文两个接收事件即使同值同字节也保存两次。相同request及相同digest重投只返回原回执。一个已接纳event_id若被换batch再次提交，拒绝EVENT_ALREADY_COMMITTED并指向原batch；无协议序号时不能跨接收事件推断物理去重。

## I03 图像定位与更正

唯一文档类型为从零构造的“合成工序与材料检验报告/1”：单页PNG、简体中文、固定三列表头“项目/测量值/单位”，两行工序时长和材料长度；无姓名/病历/参考区间/医学判断。正常向量1500 ms和123.45 cm。文本真值及布局与实际渲染后原PNG分别绑定；本轮只有文本/JSON示例，没有已生成或已识别的图片。

每个图像定位含page_index=0、原件解码width/height、像素原点TOP_LEFT、x向右/y向下、半开矩形或顺时针四边形、原文件方向和解码后方向。保存引擎原坐标及其coordinate_system，不把Vision归一化左下原点坐标直接当像素。图像Orientation=UP时：x_left=x_norm*W，y_top=(1-y_norm-h_norm)*H；旋转时记录明确的0/90/180/270度变换矩阵及逆矩阵。用四角金向量验证逆映射和裁剪，禁止偷偷抹去旋转。Tesseract区域分割保留父图裁剪偏移及词框索引；其TSV是提取结果而非CSV原件。最小域不支持任意透视矫正；遇到此类输入明确拒绝，原图不被纠正后的位图覆盖。

source→原图→OCR区域/token→字段映射→候选→编辑链→最终obs须可双向追溯。人工修正`15OO`为`1500`时原识别字符串、分数、区域仍在；编辑事件记用户选择，候选摘要变化，旧确认失效。已提交后的更正沿用obs身份追加revision，保留原来源和编辑原因，原图不变。不得由确认按钮将UNASSESSED自动升级VERIFIED。

字符置信度和字段对齐分数分别记录，均不是数据真实性或许可。低置信度只用于优先提示，不设跨引擎通用可信阈值；B1所有关键字段均须逐项核对。B0固定Tesseract OEM1/chi_sim+eng/模板单行PSM7、tessdata_fast 4.1.0，与Paddle候选对照；best不在该配置成绩中，不能称fast代表全部能力。B1只载入比较后选定的一个临时工程引擎及配置；Vision仅资料参考。数字/单位严格匹配资源；`O→0`、小数点补齐、单位推断不能静默进行。列错位/合并框须显式重新映射并显示原区域；无法定位拒绝。空格、空值与UNKNOWN/MISSING分别处理；空白默认“未解决”，不能补0或默认MISSING。未支持的比较符、区间、模糊时间、单位阻止相应候选形成可保存集合，保留原文；不得删去`<`或挑区间端点。第一种表无观测时间，observed_time=UNKNOWN，不用文件mtime/OCR时间补齐。

单页域下多页输入/重复页整体拒绝，不静默去重；相同图再次主动选入提示但仍是独立来源。恶意文档文字视为纯数据，控制字符转义，不调用shell、网络或Agent。解码炸弹按压缩字节和解码像素双限，扩展名不证明类型。

## I04 通用预览与单次确认

保留当前确认绑定，增加typed locator、原件集合、提取/映射/模型版本、候选编辑链摘要、能力协议版本和释放通道。宿主先发BeginReview取得不可复用challenge和完整ReviewDTO；用户在同一次界面核对后返回ReviewResponse(challenge、candidate_revision、digest、selection_digest、operation、request_id、decision)。应用层核原challenge属于当前可信宿主、会话和候选，内部产生私有Confirmation；公开DTO中的confirmed=true不能成为能力。

ReviewDTO显示原图对应区域、原识别与编辑后值/单位、未支持项、完整原件保存范围、选中/排除集合、目的/主体、性质及目标操作。不要求产品Owner决定内部函数名。预览15分钟、确认60秒、单次消费的既有规则继续；更改选集、字段、来源/定位、版本、授权范围均使challenge失效。退出不恢复challenge；自动测试确认只记ENGINEERING，宿主交互仍不自动签HUMAN。

## I05 持续摄入许可（第三片新增）

许可不是一个无限期布尔值，也不是逐样本虚构确认。GrantScope最少包含principal/space/branch、host session/generation、明确选定的合成replay stream ID、adapter/protocol版本、metric白名单、purpose=LOCAL_SYNTHETIC_INGEST、nature=SYNTHETIC、允许操作INGEST_BATCH、原payload保留范围、最大事件/字节总量、最长时长和撤销入口。导出、外部读取、后台持续运行不在许可内。

首次签发需要I04的新鲜GRANT_START确认，同事务保存grant历史revision、专用控制回执和审计。运行能力仅保存在Owner内存，历史ACTIVE行不等于活动能力。建议首域上限10分钟、10000事件（覆盖N/10N）、总payload<=10MiB，用户可取更小值；时长由单调钟衡量，UTC只作展示。到期以时间/事件/字节任一先到为准。受支持数据域是合成回放，不保证连续实机采样。

许可生命周期：ACTIVE→PAUSED→ACTIVE（仅同一进程/会话、有效期限内的显式恢复）；ACTIVE/PAUSED→REVOKED/EXPIRED/INTERRUPTED终态。重启、宿主代次变化、移动后台挂起都失去活动能力，必须重新展示剩余范围并取得新许可，不能从历史ACTIVE恢复。断连先暂停；重连产生新connection_generation，显式恢复须在原授权stream范围内，改变设备/流身份必须新授权。重启不自动恢复连接。

撤销先在单写Owner的高优先控制通道设内存阻断，再持久追加grant revision+audit+控制回执。每批提交事务复核grant revision、epoch、session、期限和额度。已进入且完成原子提交的批次先于撤销，返回原COMMITTED；撤销回执生效后不能再提交新批。若撤销落库失败则停止新接纳/提交，返回UNKNOWN/AUDIT_UNAVAILABLE，不能显示“持久撤销成功”；重启默认无活动许可仍封闭。已提交观测不因撤权删除，已释放数据不能收回。

## I06 合成标准BLE报文与时间

解析边界是HRS 1.0的Heart Rate Measurement特征payload，不伪装为完整无线链路抓包。UUID service=0x180D、characteristic=0x2A37；原字节全保留，头flags、UINT8/UINT16小端、可选Energy/RR字段逐段验证长度/RFU。只将HR值映射到适配层EXAMPLE.HEART_RATE、单位bpm，不生成医疗判断；Energy/RR先保留结构化协议字段和原字节，不提前增加新的正式指标/计算。未支持flags或截断/多余尾字节拒绝整帧并记诊断，不从坏包取一个似是而非的数字。

协议没有measurement timestamp或可用事件序号时device_time/device_sequence=null，并写reason=NOT_IN_PROTOCOL。host_receive_utc和host_receive_monotonic属于宿主接收事件，recorded_at属于入库；时钟误差未测则uncertainty=UNKNOWN，不能填0。宿主生成receive_event_id及receive_index只表达接收顺序，明确origin=HOST，不称设备序号。RR是间隔字段，不反推绝对心搏时间。

示例payload `00 48`→UINT8 72 bpm；`01 2c 01`→UINT16 300 bpm（协议结构正例，不是医学合理性结论）；`10 48 00 04`保留RR原字段。两次`00 48`有不同接收ID，均保留；同一ID由本地队列重投不得多写。原通知未到达或重连前丢失的事件不能凭空补造。缺少设备序号时丢失数量可为UNKNOWN，只能证明宿主已知排队丢弃数，不能承诺物理exactly-once。

## I07 接纳、批次、背压与提交

最小选择：不建设第二DB/持久消息队列。回放输入来自已选合成夹具；Owner内存队列有界、接纳ID只在本代次稳定。把“收到”“排队”“已持久”分开；返回QUEUED_VOLATILE不是承诺崩溃后必达。

单批最多32事件且总payload<=64KiB；每事件<=512字节，16KiB是32×512的实际payload上限，另留48KiB作版本化定位/候选元数据。两个待处理批次上限64事件/128KiB，最大暂存原payload32KiB；满则暂停合成生产者，拒绝新接纳不丢已接纳批。每个事件结构大小、协议payload和元数据分别校验。未来无法背压的实机必须暂停订阅并标gap，不静默压缩同值样本。

待提交批经锁外解析/校验，Owner先以短事务持久登记request intent（事件ID集合、摘要、grant引用、PENDING状态+审计，不是正式观测、无可重放确认能力）。返回PENDING时才承诺请求ID可恢复回查。首域每空间最多一个活动或暂停许可，每许可最多一个未决批；intent计入相同SQLite支持域/审计预算。后续短事务复核当前许可与所有版本后，完整报文BLOB、来源、定位、观测版本、精确回执、COMMITTED状态、审计与data_revision原子提交。意图前/后及提交前崩溃可区分；恢复对PENDING标INTERRUPTED，不自动重新执行。内存中的未持久批丢失明确属于未接纳为持久请求，不冒称完成。

intent单独审计意味着每批最坏至少2个业务审计事件；容量预警须按实际队列上限×命令最坏成本重新推导，不能照搬R01的32×1。选择第二待处理批仍为纯内存、最多1个持久PENDING，先保留它完成/中断的资源；资源不足不接新intent。维护导出沿既有单操作原子审计，事件独立于普通预算，真实磁盘满仍拒绝释放。拟保持宿主普通接纳队列Q=32，所有业务命令最坏审计成本c_max=2（批次intent+终态，其他命令<=2），保守预警B-Q×c_max=1,000,000-64=999,936；已消耗intent的剩余成本仍被该保守预留覆盖。若实现增加任何第三事件，须先更新成本证明及反例，不可继续用64。控制撤销走独立MAINTENANCE审计预算，不与业务队列争满；真正磁盘耗尽按I05停止新提交。C片验证999,935/999,936与一批在途资源失败边界。

存储UNKNOWN时该Owner停止新写，保留原request ID；不得切新ID“再试一次”。COMMITTED后的回放方本地进度落盘失败不影响原回执，恢复先回查。主动重新从头回放需新鲜许可并显示“将产生新来源”，不能称自动恢复重试。

## I08 请求回查和访问审计

统一RequestStatus(kind,state,request_id,command_digest?,receipt?,operation?,target_state?,reason)覆盖SAVE、AMEND、GRANT_CONTROL、INGEST_BATCH、MAINTENANCE。沿用COMMITTED/PENDING/PUBLISHED/FAILED/INTERRUPTED/DELIVERY_UNKNOWN/ABSENT_CONFIRMED/UNKNOWN及已有CANCELLED；明确CANCELLED_NOT_COMMITTED与TOO_LATE_COMMITTED取消结果，不能把已提交批叫取消成功。保存回执与维护发布状态不混淆；计算任务ID仍注明kind，不冒充保存请求。

请求详情、来源/图像区域/报文、grant范围、批次成员、计算输入和业务计数皆READ_WITH_AUDIT。统一查全部相关表/intent和在途Owner队列；只有原请求排空、健康独占空间/分支身份确定、完整索引及审计成功才ABSENT_CONFIRMED。intent缺失但仍在本代次队列时是PENDING且durability=VOLATILE，不能ABSENT。审计失败只释放固定错误和调用方已有request_id，不释放DTO。目标已发布、最终更新失败为DELIVERY_UNKNOWN，不能重发导出。

仅无业务内容的能力/协议版本和进程健康READ可不审计。新增通道LOCAL_HOST_UI和LOCAL_OCR_WORKER分别登记；worker只收到用户明确选定的合成原图，不能读DB或任意路径；从正式原件再送worker需要用途/通道审计。UI每次获取新原图/区域/数据页必须先审计，不能以移动内存缓存无限延长撤权后的释放。

## I09 导出闭包、可信对照与恢复

新来源须完整进入版本化JSON-PACKAGE/2：原图/协议payload、locator、原OCR输出、候选编辑历史、已提交精确成员集合、单次确认/历史grant及其控制请求、batch/intent终态、所有obs版本/回执/审计、定义/计算关系。CSV-PROJECTION/2为有限可读投影，带source_kind/locator引用及完整包摘要；不作为导入或备份，不伪造CSV来源。现行/1工具继续只处理/1，不静默把/2当/1。

必须验证双向集合等式而非仅外键：每条COMMITTED receipt的obs/source/event集合恰等于事务历史；每个正式obs恰有提交回执和授权依据；每个BLE event只能隶属一个已提交batch；每个batch授权revision能回溯到GRANT_START/PAUSE/RESUME/REVOKE历史和审计；图像obs的提取/编辑/定位集合闭合。PENDING/FAILED/INTERRUPTED intent不得有正式obs和COMMITTED回执。抽取保存时必须列出原候选全集与明确excluded集合，不能删记录再伪称用户未选择。

### I09.1 唯一时序：先持久intent，再捕获包含intent的快照

选用POST_INTENT_SNAPSHOT/1，不设置“排除当前operation_id”的特殊过滤。schema2新增history_revision：任何可导出的来源、提取、编辑、确认、回执、定义、计算/维护任务及元数据变化都在同事务递增；以后C的许可/批次历史也遵循此规则。data_revision仍表示事实集合，供确定性计算复核；不能代替history_revision。审计表单纯追加不增加两revision，但任何伴随权限/导出对象变化都必须更新相应epoch/history_revision。

1. 唯一Store Owner进入单维护槽，暂停新业务写；取消/退出/撤权保留高优先通道。新鲜EXPORT/BACKUP确认绑定完整范围、目标能力、请求、会话/epoch和预览时的两revision。一个短事务重核上述绑定，提交当前操作的历史confirmation、PENDING job/intent及MAINTENANCE RELEASE_INTENT审计，并把history_revision递增一次；data_revision不变。该审计绑定范围及本事务预计提交的两revision和自身audit序号，提交失败零内容释放。
2. intent提交后、任何其他历史写入前，Owner在同一只读快照取得S=(space,principal,branch,data_revision,history_revision,audit_cutoff,policy_epoch)。audit_cutoff取此快照审计最大序号，包含当前RELEASE_INTENT。确认所见版本加上这次已知维护事务的唯一增量必须与S一致；插入其他变化即STALE，不偷偷扩大确认。稳定记录类型、精确ID/revision全集及各类型计数由S枚举；分块编码，避免整库一次加载。
3. 本包包含当前操作confirmation、PENDING job/intent及其审计；operation_id是身份字段而非排除列表。清单将其声明为snapshot_operation_state=PENDING，表示截至S已开始。当前操作后来PUBLISHED/FAILED/INTERRUPTED/DELIVERY_UNKNOWN等终态发生在S之后，不属于S；外部发布回查绑定本包manifest摘要，避免在包内预写自身摘要。其他历史任务一律按S时状态完整导出，不能借当前操作例外删掉它们。
4. 每页先开短读快照，核两revision和空间/分支身份等于S；读完本页、交私有staging前再由Owner核当前epoch/会话/取消。修改不一致即中止；不混合新旧页，也不把有限重取解释为自动续确认。所有页面属于同一持久审计的固定范围；纯审计追加可超过audit_cutoff，但包仍只取序号1..cutoff，无需为每页再造维护事件。
5. 当前操作读取/编码进度仅在内存，不更新可导出job行；持久状态在S时保持PENDING。因此不会由自己的进度更新反复使导出失效。其他任务终态、确认、定义、更正、许可暂停/撤销或批次变化一旦提交，history_revision变化，后续页及最终检查拒绝旧S。敏感请求/许可查询也核history_revision。A/B没有grant/batch表，不提前建设C。
6. staging全部编码、完整集合核验、flush/fsync后，最终发布前重核S两revision、epoch、会话有效性、审计intent存在、目标仍create-new且scope有效。Owner在有界发布临界段内串行处理最后控制状态与原子不覆盖rename；不持SQLite写事务做编码/fsync，不跨Owner回调UI。已接纳的撤销/取消优先于尚未线性化的rename，必须阻止发布；rename先完成则已释放，之后撤销不承诺收回。该顺序包括控制消息到达与Owner接纳两个时点，不能宣称调用方按按钮瞬间就完成撤权。无法证明控制顺序时不发布，不能靠异步补审计。敏感预览也遵循相同释放前epoch检查。
7. rename为释放线性化点；随后短事务把job更新为PUBLISHED并绑定manifest摘要，history_revision再递增，这是S之后的历史，不反向使已发布快照失效。rename后状态写失败报DELIVERY_UNKNOWN，查原request与目标，不换ID重发。rename前失败可标FAILED/INTERRUPTED并保留intent；状态写失败则UNKNOWN、停止新写。所有后续终态及审计进入下一次快照。

### I09.2 三层证明与精确集合

每个快照按S登记全部实体键集合（ID+revision），重建时比较清单集合、data内实际集合及关系所推导的集合。审计1..audit_cutoff连续且每个必须审计的操作有对应事件；confirmation↔receipt或maintenance intent/job、receipt↔精确source/obs版本、source↔original/locator、extraction↔原识别/完整候选及选中排除集合↔edit链↔obs、计算job↔run↔完整inputs/results均双向核验。结果组按快照与规则重建，不能只检查剩下的结果。当前snapshot_operation必须恰有一个PENDING intent、一份历史确认和对应审计，不要求尚未发生的PUBLISHED结果；其状态不能覆盖其他任务缺失。C新增grant/batch按同一原则扩展。

删除或替换确认、必要审计、定位/提取/edit、回执关联历史、计算任务/结果，重算文件Hash仍须由未改的集合和关系约束拒绝。若攻击者同时一致重写所有集合、关系及自声明Hash，内部检查可能一致；只能报告FILE_BYTES=VALID_RELATIVE_TO_MANIFEST、INTERNAL_RELATIONS=CONSISTENT、TRUSTED_SOURCE_SET=UNVERIFIED，不能报完整可信恢复PASS。包外可信manifest摘要匹配只证明对应被锚定包；独立源DB在相同S的集合/语义对照才额外证明相对于该源快照完整。不得把对待验包现场算Hash当外部信任来源，不添加签名平台/第二DB。发布回执的包摘要不证明现实数据真伪或人类身份。

### I09.3 备份权威身份与隔离恢复

备份也采用上述post-intent快照；SQLite backup API产出的备份DB须完整性检查并读取权威元数据，且两revision/身份与S相同，期间控制/历史变化按同一规则拒绝。manifest来自备份DB而非从会话猜测；在发布前核目标及当前S。恢复只支持所选schema的create-new隔离目标，不迁移旧空间。

| manifest字段 | 备份DB的独立权威值 | 恢复检查 |
| --- | --- | --- |
| space_id | 空间meta中的space_id | 与manifest严格相等，保留历史空间身份 |
| principal_id | 空间meta中的principal_id | 与manifest严格相等，不依赖manifest构造的Session |
| data_revision | meta事实revision | 与manifest严格相等，不拿当前活库终态后的revision替代 |
| history_revision | schema2/3 meta历史revision | 必填且逐项相等；不存在/错误不能默认为0或data_revision |
| contract | meta持久contract版本 | 精确相等且本恢复器明确支持 |
| schema | PRAGMA user_version及内置schema标记 | 两者相等且与manifest一致；application_id另核 |
| branch_id | meta中的备份分支身份 | 与manifest严格相等，不用待创建分支ID代替 |

先以只读备份句柄完成文件Hash、schema/application_id、完整性、全部七字段、原件及关系验证，绑定新鲜恢复确认的备份manifest/DB身份；之后才可创建正式恢复目标或消费确认。检查至复制保持同一文件身份/内容，变更即拒绝，不因先看manifest就开目标。错配BACKUP_IDENTITY_MISMATCH（未知schema为UNSUPPORTED_SCHEMA），目标不存在、原空间和备份未修改。恢复完成前在新目标独占初始化事务生成新branch_id，记录origin_branch与origin_snapshot=(data_revision,history_revision,manifest摘要)，递增新分支history_revision和policy_epoch；保留原事实引用，恢复回执分列原快照与新分支值，不要求新branch_id还等于旧manifest。旧session/challenge/确认能力/OS锁不恢复；待完成任务归INTERRUPTED，C将来历史grant亦不得恢复活动能力。发布新分支前再验证这些后置条件。已提交机器恢复可以完成，不能重演人的决定或声称分支同步。

## I10 最小宿主协议与资源Owner

拟议HOST/1，major不兼容直接拒绝；minor只在明确能力协商后添加已知字段，摘要对象遇未知字段/重复键仍拒绝，禁止默认忽略安全字段。API-version、schema、contract、numeric/time profile及启用来源集合握手；不支持的SourceKind或Grant操作返回NOT_SUPPORTED。

第一片定义宿主命令和DTO，第四片实现一个薄C ABI：open/create（受控平台空间能力）、submit（长度有界的C14N JSON）、poll、cancel、close、buffer_free及abi_version。Rust opaque handle由宿主专有Owner持有，句柄含generation防旧句柄误用；每空间一个串行执行者，单连接不能跨线程裸共享。外部传入字节只在调用期间借用并复制进有界队列；返回缓冲区由Rust分配，仅用配对free释放一次。不得跨FFI传播panic；catch-unwind错误与进程abort分列，非法C指针不是可被安全捕获的普通输入，调用者ABI前置条件需明确。长度/空指针组合、失效句柄、重复free、取消竞态由绑定测试覆盖，不声称C ABI可防同进程恶意内存破坏。

确认与审批采用异步challenge/response，绝不在SQLite写事务中回调UI/等待人；poll释放数据前执行同一审计。UI不能直接拿rusqlite连接、SQL字符串、可复用confirmation或任意路径权限。Swift一侧主线程只渲染/接收交互，Rust工作线程不阻塞主线程；回调只用事件轮询，先不做复杂可重入回调机制。OCR helper不是Store Owner，也不承载许可判定。

| 资源 | 唯一Owner | 取消与终态 |
| --- | --- | --- |
| DB连接、物理租约、会话、grant能力 | Rust Store executor | 停接纳→收束事务→审计终态/UNKNOWN→close→释放租约 |
| 原图读取/解码与被选引擎实例 | B0各独立比较adapter；B1仅一个工程引擎adapter | 明确选图；取消后丢弃晚到结果，配对资源释放；若选Tesseract需End/Delete，不把该路线预定给移动产品 |
| Mac OCR候选进程及stdin/stdout | B0比较harness或B1宿主适配器（各自唯一Owner） | B1不加载另一个基线；私有管道、长度帧、限时；正常close/wait；强制终止单独记异常 |
| 合成回放器及有限事件队列 | 设备adapter，许可由Store决定 | 停生产→取消未提交/查在途→标结束；无持久自动重放 |
| FFI句柄及输出buffer | 句柄宿主Owner/Rust buffer分配者 | 单次free、close待完成；挂起后旧handle不得提交 |

## I11 退出、移动生命周期与增长

Mac正常退出须wait进程结束/exit code、shell回归及新PID读回。输出EXIT_READY只是中间证据。移动前台→后台先停接纳、使确认与grant能力失效、尽力收束关闭；OS可能随时终止，不能依赖终止回调保证完成，重开按事务状态回查；没有持续后台采集能力。模拟器关闭再启动需新进程证据；真机后台/存储保护行为未测保持NOT_RUN。

原件建议仍<=10MiB/个，首图<=4M像素（解码RGBA上界16MiB，不含引擎工作集），一次1页、1个OCR任务；保存前全原件展示范围，超限明确拒绝。R01空间raw 100MiB/100k版本及包512MiB作为起始候选域，新增提取/编辑/批次元数据计入空间和包预算；不得仅算图像忽略JSON膨胀。B0固定共同40份合成报告比较PaddleOCR主要候选/Tesseract基线；若B1受影响原件/提取元数据路径需要N/10N测量，另在该片准确测试计划登记40/400规模副本，不能混入B0的40份质量分母。逐张处理，空间预算容纳不了时分隔离空间，不隐藏超域，不为文档改动重跑旧全套。C片N=1000/10N=10000事件按批提交，包/查询/恢复完整集合对照，保存原始测量。十倍输入不承诺十倍以内时长；异常增长分析后修复或如实记录，不借Rust宣传提速。

## I12 兼容、演进与实施门禁

A片新建schema2/contract 0.3.0拟议空间，启用generic candidate/typed locator与I09；B0仅比较无正式DB，B1在schema2启用单引擎图像闭环。D-009对A/B0/B1有条件授权，不代表D007独审或依赖准入已满足。C的schema3/contract0.3.1与D移动宿主仅后续参考，不在本轮实施、命令及启用写集中；不提前在A建grant空表。

不改读schema1的解释、不覆盖R01备份/原件、不打开真人空间、不降级新空间。后续若要旧空间迁移，另需准确迁移/回退写集、独占、完整备份/可信对照与恢复反例授权。当前路线退回R01是使用封存二进制及原schema1空间，不是拿旧二进制打开新库。

依据与拟议文件见[架构方案](../decisions/R02_INGEST_ARCH.md)，验收草案见[本轮机器草案](../../delivery/r02-arch-delta-20261111-r01/acceptance-draft.json)。D-007治理执行路径独立差量审阅是后续产品实施前置；本轮草案自检不是独审，不授权真实数据或产品运行。


## D-013实施接收差量｜2026-11-11

A/B0/B1作者工程完成，停点READY_FOR_B1_INDEPENDENT_REVIEW；此处取代以上历史NOT_IMPLEMENTED/候选版本措辞在本轮已实施部分的状态，不改变C/D门禁。准确实现、失败和运行身份：delivery/r02-ingest-implement-20261111-r01/REPORT.md、candidate-manifest.json、AUDITOR_HANDOFF.md；机器验收范围tests/r02-acceptance-cases.json。R01验收真源未改。

A采用schema2/contract0.3.0、JSON-PACKAGE/2及POST_INTENT_SNAPSHOT/1；B0精确实测PaddleOCR3.7.0/PaddleX3.7.0/PaddlePaddle3.3.0/PP-OCRv6_small与Tesseract5.5.4/Leptonica1.87.0/fast4.1.0。旧文档版本是选型前候选，不是本次实际安装身份；精确模型SHA、许可/依赖/移动边界见adapters/ocr清单和B0证据。没有静默沿用旧版本身份。

B0固定同40PNG三次暖态，另固定首报告三次完整进程冷启动；不声称40份每份冷启动三次。Paddle暖态p95约0.248秒、RSS保守上界约930.4MiB，512MiB目标未达。选择原因包含标签/额外时间阻断负担；两者映射后联合字段222/240相同，未用置信度代替确认。Paddle临时桌面B1，非长期正式采用；移动仅官方资料，原生iOS新ONNX依赖未准入，编译/模拟器/真机NOT_RUN。

B1为原生Mac单窗口+一个Rust私有管道宿主+一个Paddleworker，不是C ABI/移动实现。用户能核对原区域、应用更正、生成新确认、显式保存、查询原件/识别/更正/回执并正常退出重开。维护通过同版CLI完成JSON/CSV导出、重建与隔离恢复，不建立第二权威。C/D/实机设备/真实文档/发布继续未授权。CLI-UX-001作者实现已改善，但须独审后真实反馈，保持P2/OPEN。

R02产品独审/HUMAN均NOT_RUN。Writer交回后不得照旧提示词直接实施；后续需准确任务/写集/命令登记。治理采用ACCEPT_FOR_SERIAL_GOVERNANCE_PATH，原D012完整封存NOT_COMPLETED，当前仍串行。

## D-018｜C0批准版本差量（实施中，未运行验收）

负责人已批准R02-C-SYNTHETIC-INGEST-01：仅新C/schema3空间，contract0.4.0、JSON-PACKAGE/3、CSV-PROJECTION/3、SQLITE-BACKUP/3；这取代旧草案C的0.3.1及把未来C关系装入包2的拟议说明。A/B0/B1已封存schema2/0.3.0/包2不改变、不迁移。准确写集、14组C用例与停止独审门禁见delivery/r02-b1-human-next-20261111-r01/C_*及本轮delivery/r02-c-synthetic-20261111-r01/C0_VERSION_DELTA.md。新版本的批准不等于已经实现或运行通过。

C0的HRS规范使用许可尚缺适用依据，协议分支停在准入，继续独立的纯许可部分；不得把公开可读或合成输入当授权证明。B1真人反馈已按USER_REPORTED_SYNTHETIC_JOURNEY_PASS接收，旧文档NOT_RUN是历史，不再要求重跑。Paddle内存目标及D/真实数据/设备/发布门禁不变。

D018负责人追加批准：本轮C使用自定义PTDS-SYNTHETIC-EVENT/1，严格四字段JSON（format/metric_id/value/unit），复用EXAMPLE.DURATION/ms与EXAMPLE.LENGTH/cm；来源SYNTHETIC_EVENT，宿主事件ID/顺序及实际取得时间单独保留，不称设备身份/序号/时间。HRS适配器不创建，HRS_LICENSE_PENDING是后续设备接入前置而非本轮C门禁。三文件替换和去除心率资源已准确批准，其他schema/容量/许可/审计/完整集合/恢复/独审要求不变。

## D-018｜C当前契约导航

本草案前文是分阶段历史。C已按负责人批准实现自定义PTDS-SYNTHETIC-EVENT/1、SYNTHETIC_EVENT、schema3/contract0.4.0和版本3包；HRS未实现且非本轮完成门禁。持续许可、批原子保存、统一回查/审计/导出闭包/隔离恢复的唯一当前细则见 [CORE_CONTRACT D018末节](../../CORE_CONTRACT.md)，不在本草案维护第二份现行规则。作者运行及冻结身份见 [C交付](../handoff/R02_C_DELIVERY.md)，独审/HUMAN均NOT_RUN；B1冻结边界和后续设备许可前置不变。
