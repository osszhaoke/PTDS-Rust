# 来源适配、产品状态与正式保存

接入层按[宪法 P11.1、P11.6](../../../../CONSTITUTION.md#p11)分别验证软件配置和节点凭据。相同客户端配置应允许不同节点独立授权；复制个人令牌、许可或异主体的登记回执须拒绝。

## 工程接口

| 层 | 进入正式产品的入口 | 工作者核对 |
|---|---|---|
| 账户与授权 | `crates/ptds-app/src/connect_contract.rs`、`crates/ptds-cli/src/connect_service/standing.rs`、`crates/ptds-auth-service/src/config.rs` | 使用签名配置声明的来源和用途，凭据按空间、安装、厂商、连接及代次绑定。桌面交给浏览器或设备界面的确认仍属于用户。 |
| 厂商拉取 | `crates/ptds-cli/src/connect_auth_transport.rs` 的 `WhoopSleepPages`、`DirectPages` 与 `crates/ptds-app/src/provider_api.rs` 的 `FetchService` | 适配器拥有端点、权限、时间边界和游标。每一页及提交前核实请求身份、终页和当前许可。 |
| 推送、设备桥或文件 | `ptds_app::grants`、`ptds_sqlite::Store`，参考 [推送实跑入口](replay.md) | 推送把厂商投递映射到稳定事件身份和明确许可；SDK 把设备标识与配对代次绑定；文件保留用户所选版本和确认。上游验真、账户映射的实跑成绩分别记录。 |
| 数据资产 | `crates/ptds-sqlite/src/provider_ingest.rs`、`batches.rs`、`query.rs` | 使用同一个 SQLCipher Store，在同一事务产生记录及原号回执。读回原号定位观察 ID 与 revision，切换语言、来源和时间范围均维持身份。 |
| 用户界面 | `desktop/src/sources_ui.ts`、`desktop/src/catalog_ui.ts` | 从「数源 → 设备」的对应品牌行开始，按来源显示尝试和最后成功保存。查询和分析保留原来源引用。 |
| 平台 | Mac 的钥匙串、浏览器回调、后台工作与用户激活的系统权限由宿主提供。 | Windows、Linux、H5、iOS、Android 分别记录设计、构建、模拟、真机四格；移动端退出和后台调度按系统能力验证。 |

## 暂停后恢复时的迟到交付

在自造空间先保存 A。让下一笔 CHECK 或 SAVE 开始取数，在返回前对同一连接依次暂停、恢复，再放行旧响应。用同一个时钟值运行，按 Store 的持久操作顺序区分先后。已恢复的连接只接受新的检查和单独确认。旧 CHECK 不应产生保存许可，已预留的旧 SAVE 按原号得出取消终态；A 的记录、版本和趋势点应保持。再让新 CHECK 先完成，旧响应也应保留这笔新检查。对没有前台 CHECK 的来源，按同样顺序覆盖其在途投递和对应许可。

当前具名用例在 `crates/ptds-cli/tests/whoop_broker_flow.rs`。先按仓库测试计划列举 `pause_resume_rejects_in_flight_check`、`pause_resume_rejects_in_flight_save`、`late_save_preserves_newly_confirmed_check`，然后用各自独占的空合成目录、同一 SQLCipher 保存链执行。按原号在重开后区分首笔、新笔及被取消的笔。另查另一来源和另一用户的记录。

## 指标字典

| 源字段 | PTDS 表达及单位 | 时间、身份、可比性 |
|---|---|---|
| Oura `daily_activity.steps` | 自然日步数，步 | 厂商日及本来源 ID。与 WHOOP 周期步数分别呈现。 |
| Oura `sleep.total_sleep_duration` | 每段睡眠时长，秒 | 保留同日各段与跨午夜片段。 |
| WHOOP v2 `id / cycle_id / nap / start / end / timezone_offset / updated_at` | 厂商睡眠 UUID、周期、主睡眠/小睡、完整区间与偏移 | 依来源偏移的结束日归属。应用身份与已核对的账户分开。 |
| WHOOP `score_state / stage_summary` | 仅已评分时用 light、slow-wave、REM 三段毫秒之和计算睡眠时长；入库转换为秒，保留毫秒精度。卧床时长单独取 `total_in_bed_time_milli`。 | 未评分、不可评分、未返回记录及真实零各有含义。阶段小计和厂商效率百分比须有各自投影/单位后才能展示。 |
| WHOOP Cycle `start / end / step_count` | 生理周期的步数，可为零或缺测；当前周期可缺结束时间 | `read:cycles` 与睡眠许可分开。新周期/缺测保留状态。只有具备相应许可和保存验证后才显示为本地资产。 |

恢复用例可核对观测睡眠；恢复评分、个人基线需要自己的来源。运动用例可分别看自然日步数和生理周期步数；训练强度另需训练记录。睡眠用例按段区分主睡眠和小睡；算效率需要同段、同单位的分子分母或有定义的厂商效率指标。效率用例仍缺任务、投入、产出和时间定义。

独立填入响应游标字段与下一请求参数。例如 Oura 两处均为 `next_token`，WHOOP 响应给 `next_token`，下一请求传 `nextToken`。[新来源接入卡](../assets/new-source-card.md)

## 冷会话演练

在新会话从项目根调用 `$ptds-connect-source`。输入由 Writer 指定的一份虚构来源样例和独占目录；会话在该目录写适配器、配方、结果及需要原作者解释的问题。用样例里的真实字段名解析，不能用旧样例的 ID 和数值替代。先构造和核对新授权输入，再运行；准确命令由唯一 Writer 依据当前租约登记。重投与首次取得同一个原号和一条观测；换进程重开同库核对该号、来源和版本；断开后新投递的请求没有写入。记录每次结果、输入和实际二进制 SHA-256。

## 交审表

| 等级 | 程序/配置/空间摘要 | 入口及结果 | 原号与重开 | 未测与下一责任人 |
|---|---|---|---|---|
| 离线解析与隔离传输 | | 空/未评分、分页、时区、429/断网、轮换、重复/更正、取消迟到、双用户 | | |
| Mac 工程或签后生产窗口 | | 添加设备、授权、用户授权的保存、最近尝试和最近成功、分析点回、停止/断开 | | |
| 本人实际设备 | | 官方 App 配对、账号同意、佩戴并有值、首存 | | |
| 第二位普通用户及发行 | | 干净环境安装、同一路径、升级、用户数据隔离、应用等级与撤回 | | |

[WHOOP Sleep](https://developer.whoop.com/docs/developing/user-data/sleep/) · [WHOOP Cycle](https://developer.whoop.com/docs/developing/user-data/cycle/) · [授权](https://developer.whoop.com/docs/developing/oauth/)

回查时分列样例宣称的品牌、库内来源与目录实际标题。用 `catalog_point(observation_id, revision)` 点到该笔版本，再用 `catalog_detail(original)` 核对同号。虚构 Harbour Counter 的目录标题实际为 `Device`。生产窗是否显示品牌及设备名，需要该窗口自身的证据。
