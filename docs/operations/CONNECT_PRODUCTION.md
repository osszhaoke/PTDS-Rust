# CONNECT 生产配置与运营边界

发行人员按[宪法 P11.4、P11.6](../../CONSTITUTION.md#p11)检验可分发的已签应用配置、回传、服务区及适用范围。所有安装均从包内资源或本机既有受信配置启动。保密客户端的共享秘密不可放进桌面包。未具备发行条件的来源单列。

本片只完成合成工程。正式发行公钥、运营主体、实际应用注册/回调、N-015和部署仍须负责人决定；未提供公钥的生产形态包必须拒绝启用。不得把合成测试公钥编入正式发行包。Windows实际运行未验证，仍是交付目标。

## 四类密钥分开
Mac codesign证明应用身份；release/2 Ed25519私钥用于管理员签发非秘密配置；认证服务持有厂商secret和独立journal钥；个人资产密钥由平台Vault保管，备份恢复口令由本人独立保管。互不复用。私钥和secret不进入argv、JS、安装包、报告或日志。

`connect-release sign PRIVATE_PATH RELEASE_PATH OUTPUT_PATH` 仅在管理员另获签发授权后使用；输入为不含外层signature的release对象，输出为现有release/2封装。`verify PUBLIC_PATH ENVELOPE_PATH`离线验证。工具不请求网络，不访问Store，不赋予CHECK/SAVE权限；签名不是厂商许可。

新密钥测试用 `generate-test-key PRIVATE_PATH PUBLIC_PATH`，仅生成任务自有测试密钥，不能用于正式发行。Unix私钥当前有效用户持有、无链接、仅owner访问；Windows安全输入尚待对应平台验证。不接受命令行秘密值。

## WHOOP 离线节点配置

`connect-release prepare-whoop-local` 和 `sign-whoop-local` 沿用原参数。将受信签发者签名的 `PTDS-WHOOP-APPLICATION/1` 文件命名为 `whoop-application.json`，放在命令指定的基础配置文件旁。工具核对签名、基础配置原件摘要、环境、范围及有效期，从中取出应用标识和回调。生成的节点补充件绑定指定安装与空间，起止时间须落在软件配置有效期内。

生产基础配置缺少该文件时，两条命令返回 `WHOOP_APP_NOT_CONFIGURED`，不生成输出。合成环境在缺件时沿用工程夹具。已有签名的节点补充件可以用 `verify-whoop-local` 单独复验。桌面端按空间已安装补充件、本机已预备配置、产品随附的签名软件配置依次查找。应用实际注册及回调的可分发范围由登记方确认。

## 安装与更新
用户在接入页选择已签配置，核对应用、服务、范围和管理员提供的运营/厂商说明后明确确认。Rust使用编入公钥复用RuntimeAdmission验证。错误签名、工程钥、过期、越界路径拒绝；预览/取消不建库。成功后正常退出重开；不迁移账号或重放CHECK。已有app/policy/service关系变化拒绝为迁移，不暗中重绑历史。新访问关闭仅禁止新访问，既有历史由原policy保留。

配置发布使用同目录独占临时文件、fsync、rename、目录fsync和文件锁；发布后fsync失败记结果未知，不回滚可能已发布的配置。旧文件身份与预览绑定，变化时拒绝。限定同用户可信文件系统，无恶意并发换链；不是OS沙箱或任意攻击防护。替换不更改数据空间；不凭关闭账号删除历史。

## 单实例有限认证服务
管理员本地准备绝对路径0600配置与32字节既有journal钥，当前有效uid、普通文件、无软/硬链接。启动三个参数均为路径，无秘密值。服务只监听127.0.0.1，高端口；前台stdin由明确Owner持有，关闭stdin请求正常退出。不要把它装进关闭stdin的后台服务后宣称生产运营就绪。

TLS终止代理须与后端同机。实际域名、主机区域、供应商、预算、TLS实现版本与运维Owner待另批。反向代理未部署或验证；production-route-policy.json只描述必要检查。后端按实际peer聚合限流，不信任X-Forwarded-For。边缘按真实连接源做限流；callback query、body、Authorization/Cookie不得进入日志或错误追踪。只允许现有认证路由，不能代理健康API或任意URL。

服务接触token，技术上具有调用权限，不宣称看不到任何数据。健康响应由厂商直接到本地Rust。服务停用、配置到期或断开连接不阻止本地获准查询/导出/恢复；恢复不继承token、CHECK或同步许可。

## 验收分层
组件测试、工程原生窗口、生产形态离线拒绝、独审、真实连接、本人操作和Windows分别记证据。首次7日是回填窗口，不是保留TTL。部署和本人真实CHECK/SAVE需独立授权；未发生保持NOT_RUN。
