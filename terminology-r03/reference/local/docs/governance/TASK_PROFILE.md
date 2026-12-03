# 任务/执行授权规格 v2｜D-007

这是现有治理的薄适配，不是调度平台或OS安全沙箱。权限必须来源于用户明确授权；JSON和Hash只能检测误改/漂移，不能证明人类授权真实性。规则文件、脚本和同用户权限均不能抵抗恶意本机进程。

## 单一授权链
DECISIONS追加用户决定→本轮delivery/authorization.json→ACTIVE_TASK引用路径+SHA-256→tests/test-plan.json登记准确命令。DECISIONS对应决定节必须写Authorization-Manifest及Authorization-SHA256。每个任务使用其自己的决定编号，检查器不得写死D-005/R01。旧授权和原冻结证据不改。

ACTIVE_TASK schema_version=2，task_id/role/actor/authorization_decision与授权一致；capabilities为product_write、product_execution、governance_write、test_execution、evidence_write、network六项布尔。当前能力只能是授权能力子集；writeset只能收窄。状态IN_PROGRESS才可执行；交回后所有能力false。不得因UNKNOWN session ID自行造ID。

role=writer：获准产品写权时product_writer须等于actor；role=auditor：product_write/governance_write必须false，可单独获test_execution/product_execution/evidence_write。role=governance_writer：不获产品写权和产品运行权，维护者须登记。权限与角色不能互相推导。

plan.commands逐条含id、argv数组、requires能力集合、scope（governance/dependency/product）、timeout_seconds；必须与授权清单精确相同。product范围要求product_execution，任何执行要求test_execution+evidence_write。联网命令额外要求network；普通检查离线。历史product_commands仅资料，不授权执行。运行目标、缓存和报告写入都需声明；命令包装器不会自动限制被调子进程的所有文件访问，先审阅脚本实际路径，必要时用OS沙箱/独立账户另批。

## 写集与冻结
常规任务的 evidence_root 使用本仓库 delivery 下本任务未封存的子目录。路径遍历和软链绕过均禁止。授权根已含 evidence-manifest.json 或 SEAL.json 时禁止新写。独立审阅使用自己的任务授权和报告目录，不修改受审代码。运行根来自授权，不从脚本存在推导许可。

D-070/2896 增补独立 Writer 的专项证据位置。项目内的专项可在绑定授权清单中以 `workspace_verification_layout` 指定同级的 `workspace/` 和 `verification/`。当活动子项、角色会话、专项清单摘要及测试分工都吻合时，后者可作该角色的证据根。路径、封存和写集校验继续生效。从 `tests/test-plan.json` 的 `writer_assignments` 取得当前命令，使用 `python3 -B tools/governance.py task-check --writer-session <会话号>` 复核。专项汇报使用 `tools/governance.py report <报告> --writer-session <会话号> --body <正文>` 在该角色的证据根校验。主任务继续使用原证据根和命令表。

## 风险与测试
LIGHT：无权限/执行语义变化的文字导航。NORMAL：局部纯函数/解析/消费者。CRITICAL：持久化/权限/回查/恢复/导出/FFI以及控制这些操作的治理代码。每轮任务记录risk、affected_contracts、selected_tests、omitted_tests_reason、stop_conditions、debt_ids；不适用项明确理由。公共契约/生命周期有变化时必须审查全链路。

迭代先定向负例，收口跑已约定基础回归及相关旅程；未影响性能路径不全套重测。二次同根因不是继续加补丁的许可，先有限根因分析。P0不放行；P1在受影响扩展前关闭；P2/P3记录不延长本轮。

## 验收与审计接收
机器验收映射tests/acceptance-cases.json是当前可读矩阵唯一真源。`tools/governance.py matrix --check`只读比对；`--write`只在获准治理写集内可运行。历史矩阵在封存包保留。追加独审回执必须绑定report SHA、候选manifest SHA及接受的finding范围；不把三项修复接受扩大成所有A项PASS。本人仍由实际反馈签收。

## 证据与汇报
运行器保存每次原始stdout/stderr、返回码、超时、运行前后源码及配置身份；失败不覆盖。超过时限终止自己创建的进程组，不扫描全机、不杀其他任务。report.json与技术债条目按REPORTING；相关债务登记在既有OPEN_QUESTIONS中，不另建债务平台。

## D-011有限修订｜execution v1（schema v2 / plan v4保持）

命令实际执行还必须携带 `execution`；仅通过旧的任务结构校验不表示可执行。两运行入口共用 `tools/execution_support.py`。本次修复期间Owner单独授权的直接串行Python验证仅属D-011，关闭任务即失效，不是新增长期旁路。

每个entry的`execution`含：

- `version: 1`、`resolved_argv`：完整逻辑argv仍在entry.argv；只将首项python3映射到当前解释器的规范路径，其他可执行文件须明确路径。执行前与登记的resolved_argv精确比较。
- `bindings`：逐项`path/kind/sha256`。脚本、必要直接依赖、测试输入、相关配置和消费产物使用kind=input或artifact；可执行文件使用kind=executable，并额外声明`resolved_path`。解释器/已固定工具链允许规范路径解析，证据和数据路径不允许软链。工具/解释器Hash不证明整个OS或系统动态库的供应链安全。未来依赖准入仍单独进行。
- 必须绑定实际运行器、governance.py、execution_support.py与入口脚本；不能只绑定目录后缀。delivery脚本、无常见扩展名输入及target里的实际产物也需逐一声明。运行前核期望Hash，运行后不可变对象须相同。执行授权清单、ACTIVE_TASK、DECISIONS和测试计划自动加入本次冻结身份，避免自引用Hash循环；授权清单仍由DECISIONS的Hash链核验。
- `outputs`：`[{"path":"delivery/<本轮>/attempts/**","capability":"evidence_write"}, ...]`；仅准确文件或以`/**`结尾的准确目录，不接受任意glob。必须同时满足运行前冻结的任务能力、任务写集及本命令输出集。运行根tmp、quality输出及确实需要写的缓存必须另列。Writer可以编辑源码，不表示其子测试获准修改源码。
- `protected_paths`：补充有界受测输入树；默认核对crates/resources/tools/tests/.ai-context/docs/governance、根配置及全部声明输入和授权对象，包含新增/修改/删除，不用后缀筛选。不递归全机，不宣称阻止任意文件访问。
- `artifacts`（可选）：本次构建预期产生的准确文件路径，须在outputs内。成功后输出`produced_artifacts`的Hash；消费测试用另一个准确entry将该Hash作为artifact输入核验，不能只凭target目录名推导版本。不存在的预期产物不能PASS。合成启动失败反例可声明不存在的可执行对象（sha256=null），实际启动记录126；不存在的输入不得执行。

固定操作核验调用语义：quality check/refresh/negative-control各自匹配准确`['python3','-B','tools/quality.py',mode]`；refresh在工具验证、建目录及任何外部调用前检查network，不依赖requires是否漏填。boundaries两个别名只映射获准的`['python3','-B','tools/r01-check.py','--boundaries']`；impl不再是凭ID可绕过的内置分支，实际Cargo边界检查仍需product_execution。其他ID执行其准确登记argv，不写死决定编号。

输出完整路径及现存祖先/子树在任何目标mkdir/open/spawn前检查。attempt与quality采用标准库原子唯一目录，日志和结果使用create-new，不覆盖已有证据。同时间戳两次**串行**检查能各自完成不等于并发测试获准；并发测量与资源隔离仍未验证。前提为同用户可信工作区、无恶意并发换链；不是OS沙箱。

进程Owner为本次运行器。只对start_new_session创建的已知组操作：父返回与组不存在分开核验，超时或残留后代按TERM→有界等待→KILL→有界组终态核实；非ESRCH的探测错误保留并有界重试，不当作已消失。记录raw_returncode、runner_verdict、timeout、动作、探测错误、组终态；强制清理不能计正常退出。组未核实则失败且evidence_settled=false，不签最终稳定快照。脱组/恶意daemon化不在本期支持域。

执行后按**运行前**依据裁决变化；不读取子进程修改后的授权追认。越界变化退出非零，保留差量，不回滚。不应变化的输入/授权变动同样失败。检测为声明边界内的事后验证，不替代访问控制。作者反例通过后仍须原D-010 Auditor独立复审才能关闭五项P1。

## O3有限人工操作登记（D-032，待独审）

本机制只登记本人获批范围，不提供Agent真实执行入口。当前工程任务仍real_data_authorized=false。未来另有负责人准确授权时，active与grant同值绑定owner_operation（PTDS-OWNER-OPERATION/1），DECISIONS对应节另绑定规范JSON的Owner-Operation-SHA256。candidate、independent_review及G01–G05分别引用delivery内非秘密证据的准确路径与Hash；Hash不是法律依据或人类授权的替代。

mode=CONFORMITY_CHECK：G06可NOT_RUN、formal_save=false，不先要求尚未进行的符合性检查通过。mode=SAVE：formal_save=true且G06=PASS并有对应证据。准确两集合/字段、厂商日期窗口、前台限定、禁止响应正文日志写入scope；不授权自动后台或额外字段。两类都关闭Agent产品写/运行/网络能力、无任何Agent执行命令；不把私有运行根加入Agent写集。本人在私有终端操作，Agent不读取真实响应、token或私有数据库。

人工登记不修改运行器保护，不隐式满足厂商N-015、安全或独审门禁。当前六项能力仍按既有角色检查。此登记差量必须列入O3独立审阅，未审不能作为真实启用通过。
