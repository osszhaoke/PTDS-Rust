# 三种真实厂商接入路径

下列 Oura 与 WHOOP 试点的身份和准备材料仅在原试点使用。维护新来源时核对本安装可取得的配置、逐人授权和许可，以 P11.4 判断接口资格。[依据](../../../../CONSTITUTION.md#p11)

以下按 2026-11-24 核对公开文档。接入另一个项目时，先填写[新来源接入卡](../assets/new-source-card.md)，用该项目的地区、应用登记、权限与验收证据替换示例。厂商公开能力、项目获准、本人同意和本机提交各有自己的依据。

## Oura 有旧连接和旧记录时续接

| 项目 | 已知条件与操作 |
|---|---|
| 准入与入口 | 从「数源 → 设备 → Oura」打开原密态数据空间。历史本人应用为 E-OS Local Node，回调为 `http://localhost:8780/oauth/oura/callback`。该应用实际使用 MOI 的 `oauth-authorize` 与 `oauth-token`，换证后须具备 `extapi:daily`。通用文档中的另一组端点和 `daily` 只适用于其对应的应用。先核登记、签发方、用途与现有连接。 |
| 旧记录续行 | 按原授权号只读查状态，并从目录按旧保存号 A 查回旧记录。连接仍有效时沿用原应用和空间。同步已停止则让本人选择恢复；取消即保持停止。授权结果未定先查原请求。开启后等有值的独立记录 B，核对 B 有新号、旧 A 仍可打开，重复拉到 A 沿用旧记录。 |
| 数据与时间 | `GET /v2/usercollection/daily_activity` 取 `data[].id`、`day`、`steps`。以厂商自然日归属，零步有效。缺少有效步数时不生成零步观测。睡眠从 `/v2/usercollection/sleep` 取每段 ID、`day`、起止及 `total_sleep_duration`（秒）。同日可有多段。历史指令读取配置时区最近七个已结束厂商日。两集合各核首尾边界、次日界线与缺字段；正式验收用厂商数据，边界反例用自造数据。 |
| 分页与更新 | 响应的 `next_token` 原样放入下一请求的 `next_token`。固定本轮窗口，各集合取完合法终页再让本机提交推进进度。中途失败按窗口恢复，重复页核对记录身份。历史 .17 遇同一厂商 ID 改值会暂缓整窗，保留原记录。新候选须核自己对更正和其他同窗记录的行为。 |
| 证据 | 0.2.4 本人授权已发布，正常重开可查授权。后续 0.2.17 的本人检查点才记录真实 `Oura API / COMMITTED`、正常退出重开同号，以及分析点回索引。该检查点未单列断网验收。0.2.43 另在合成空间取得 A 与关窗后的 B，停服后从历史、目录和分析回查两号。新候选按其本人的实际记录逐项登记。 |

核对日活动、分段睡眠及翻页请查看 [Oura API v2](https://cloud.ouraring.com/v2/docs)。原应用对应的签发方及读回依据见[本人应用配置](../../../../delivery/r02-m1-oura-end-to-end-20261115-r01/owner-oura-20261117-r01/acceptance-024-20261117-r01/OWNER_START.md)、[本人后续检查点](../../../../delivery/r02-m1-oura-end-to-end-20261115-r01/writer-standing-instruction-20261120-r01/CHECKPOINT.json)、[分析与保存证据索引](../../../../delivery/r02-m1-oura-end-to-end-20261115-r01/writer-standing-instruction-20261120-r01/EVIDENCE_INDEX.json)和[0.2.43 合成续行独审](../../../../delivery/r02-m1-oura-end-to-end-20261115-r01/four-brand-rehearsal-resume-20261122-r01/independent-review/REVIEW_RECEIPT.json)。

## WHOOP 从 wtest 到本人第一笔保存

| 项目 | 已知条件与操作 |
|---|---|
| 应用与授权 | 「数源 → 设备 → WHOOP」。本试点选已登记的 wtest 与 `http://localhost:8781/oauth/whoop/callback`。本机回传地址接收此次浏览器授权结果。Client Secret 由本人在 Mac 遮盖框登记。区分已登记、空输入、取消、超时、凭据不可用及回显未确认；未知先查这次输入状态。PTDS 只需知道登记结果。 |
| 第一笔 | 核对用途与 `offline read:cycles read:sleep`。本人点「连接」，在官方页面同意。核对回流对应原授权、换证和本地持续许可后自动同步。已连接暂时无值时等待；第一次有有效睡眠或周期步数并提交后才显示「最后保存」。续期按轮换结果成对更新，避免同一连接并发刷新；停止后旧读数或刷新结果的代次须在发布前再核。 |
| 两个资源 | `GET /developer/v2/activity/sleep` 与 `GET /developer/v2/cycle` 各自遍历。读取 `records[]` 和响应 `next_token`，把游标放进下一请求的 `nextToken`。固定时间窗口，记录睡眠和周期各自的终页。 |
| 睡眠 | 主睡眠和小睡各按其 ID 与来源偏移的结束日归属。合法 `PENDING_SCORE`、`UNSCORABLE` 暂无可用时长。`SCORED` 按同一睡眠的 `score.stage_summary` 取浅睡、慢波、REM 毫秒合计并换算秒，保留精度。睡眠所需状态缺失、未知或已评分结构非法按契约报格式错误。只读取业务需要的数据，评分状态来自已有响应，无额外评分请求。 |
| 周期步数 | `read:cycles` 覆盖可空 `step_count`。周期可跨午夜，正在进行的周期可只有起点，步数可继续更新。保留来源起止、偏移、周期 ID 及更新时刻。缺字段或 `null` 表示缺测，显式 0 是有效步数。即使睡眠尚无时长，周期仍可独立贡献一笔。分析按生理周期步数展示。 |
| 证据与下一步 | 0.2.57 工程独审覆盖真实 Mac 遮盖输入控件、合成厂商首存及停供后同号。准确签后 App 的独审覆盖签名和公开配置。按本批交件时证据，本人官方同意、真实 `WHOOP API / COMMITTED`、本人离线同号均为 `NOT_RUN`。由本人在该签后 App 确认；记下回执位置，退出、离线重开，从 WHOOP 卡、数据和对应分析点核对。保留同空间旧 Oura 连接与记录。 |

厂商线参及记录定义见 [WHOOP API v2](https://developer.whoop.com/api/)、[OAuth](https://developer.whoop.com/docs/developing/oauth/)、[Cycle](https://developer.whoop.com/docs/developing/user-data/cycle/)和[Sleep](https://developer.whoop.com/docs/developing/user-data/sleep/)。本机测试范围见[0.2.57 工程回执](../../../../delivery/r02-m1-oura-end-to-end-20261115-r01/whoop-secure-input-0257-r01/independent-review/REVIEW_RECEIPT.json)和[签后回执](../../../../delivery/r02-m1-oura-end-to-end-20261115-r01/whoop-secure-input-0257-r01/independent-review/signed-r01/REVIEW_RECEIPT.json)。

## Garmin 先选项目档位，再决定数据投递路线

| 厂商档位 | 可申请或使用的路径 | 本项目要核实什么 |
|---|---|---|
| Personal | 本人在对应服务区创建个人密钥，授权 PTDS 拉取自己的数据。 | 在佳明中国选择 7、14 或 30 天每日步数。30 天按 28 天和 2 天逐段保存，第二段失败可单独补取。[本人操作与回查](garmin-configuration.md#佳明中国个人步数) |
| Business Starter | Push only。设备与 Garmin Connect 同步后，按已批准订阅推送。此档不含历史回填。 | 核企业项目、用户同意、投递地址、事件类型及重送期限。缺失的历史期记作缺口。 |
| Enterprise | 项目可约定 Push 或 Ping/Pull。历史范围取决于开通项。 | 核地区、合同和实际开通的方式／资源、回填窗口与续期条件。通知后拉取仅在获准该方式时实施。 |

厂商档位、数据交付与历史选项按 [Garmin 项目对照](https://developer.garmin.com/gc-developer-program/overview/)核对，Health API 的用户同意、设备同步及评估环境见[官方 Health API](https://developer.garmin.com/gc-developer-program/enterprise/health-api/)。

1. **接入前**　先取得该地区项目和获准资源的证据，再由用户授权 Garmin Connect 分享所选数据。登记订阅、归属与允许本地保存的节点。由项目负责人核实用户授权状态、生效时间、到期／撤权和项目停用的处理。把项目样本中的摘要 ID、设备、厂商日、时区、步数、版本或更正定义逐字段与正式字典对照。未知项记录负责人。工程夹具用 `summaryId` 标识摘要、`calendarDate` 表示厂商日、`startTimeOffsetInSeconds` 表示相对 UTC 的秒数。`totalSteps` 与 `steps` 两种拼法是 .52 的兼容约定。实际字段、类型、单位和时间窗仍须取得已开通项目的字典与合规样例并逐一匹配。
2. **正文推送**　Garmin 把正文送至该项目登记、厂商可达的接收地址。按该项目契约核验投递、订阅与授权，把它转给获准的本人 Mac。工程方案只在本人节点落盘，转交服务只转发，正文、日志和队列均不持久存健康数据。Mac 的 localhost OAuth 回调只承接本机浏览器，公网交付另有其地址。
3. **通知后拉取**　Ping 到达登记的公网接收地址后，按订阅和获准资源在许可内拉取，遍历合法页面，再交本人节点保存。通知到达、网络响应、取到资源、本机事务 `COMMITTED` 分别记结果。发送方确认的含义和时限依厂商契约填写；只有最后一步可显示「已保存到本机」。Mac 离线时，按已开通的厂商重送或拉取能力补交。若期限或补交能力未证实，标记缺口并保留最后成功进度。
4. **重复与更正**　在 .52 Mac 工程里，同一订阅、设备及摘要 A 的同内容重送沿用原号。A 改值且无可信新旧顺序时，保留当前值并持久登记待核，独立摘要 B 继续获自己的原号。取消保留待核，保留当前值生成决定回执，采用新值在原观察追加修订。旧内容迟到核对既有决定，回显丢失按原决定号只读查。零步有效，缺步数不造观测；另一设备、用户或空间有独立身份。暂停或撤权后旧票据不能提交，恢复后的有效新票据需可作新决定。
5. **验收位置**　.52 合作项目模拟覆盖同库更正、取消、断回显与离线原号。正式项目的准入与投递能力按项目证据填写。佳明中国个人线有单独的批准与资料。本人反馈已在 Garmin Connect 生成密钥，首次有效回包、Mac 真实保存和本人离线同号分别登记。各路线沿用自己的数据来源与回执。[.52 合作项目工程独审](../../../../delivery/r02-m1-oura-end-to-end-20261115-r01/garmin-summary-correction-20261123-r01/independent-review/REVIEW_RECEIPT.json) · [.65 个人接口与字段](../../../../delivery/r02-m1-oura-end-to-end-20261115-r01/garmin-cn-personal-0265-r01/inputs/GARMIN_PERSONAL_API.json)

## SDK、桥接和文件如何使用同一张卡

Soma Loop 的实物路径始于 iPhone 官方 SDK。本人选带配对、允许发往指定 Mac，经获准的本地桥提交。分别记录设备采样与宿主接收时刻、质量、桥许可与配对代次。用换带后的旧输入、无效后有效、断连重连对账。工程桥成功和真正佩戴实物的第一笔各填一格。[本机设备说明](device-entry.md)

文件路径始于用户选定的具体文件。保留原件字节、编码、选中的工作表／单元格或原行，预览核对后明确保存。重开由数据与适用的分析点定位同一原号及原文位置。卡内厂商 OAuth、推送、回填等栏注明不适用及原因。[接口与交审表](connector-contract.md)

手工填报从「数源 → 手工」开始。核对整份填报再明确保存，同一次填报的文字和数值共用原号。纯文字按数据条目查回，有分析指标的数值再按点回查。
