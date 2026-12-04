# 独立复核入口

在获准的私有检出中，按本次交接的固定 evidence commit 取回同树的源码清单和恢复工具。用 Python 3 恢复 tar，核对整包、457 个成员及 Git 对象。把新恢复的源码作为只读的 /input。旧源码包、工具链和资源的准确定位见工程索引。

1. 按已有 14H 私有索引恢复 Rust/Cargo 1.99.1、锁定 Cargo 包、GTK 及 WebKitGTK 开发环境。按 13H 配方准备与本候选内容相同的前端产物。读取旧私有证据中的 CW01_R02_OCR_REPLAY.zip，只挂载 fixtures 目录，核对三张 PNG 的摘要。
2. commands.json 记录了实际 argv 和宿主挂载点。在隔离网络的测试环境将宿主路径替换为自己的私有路径，保留容器内的 /input、/assets、/cargo、/out 与 /toolchain。先执行默认离线构建。另以已声明的 engineering feature 和仅供测试的 PTDS_REGULAR_SYNTHETIC_ROOT=/trial 编译工程版。两份程序分别保管，防止 Cargo 的同名输出被下一次构建覆盖。
3. 使用匹配工程版 Cargo 构建的 rlib 和 synthetic_empty_space_helper 所列命令编译 empty-space.rs。将它只读挂载到 /fixture-prep，使用 uid 私有的 /trial 内存文件系统。helper 借助 ConnectService 实际创建空的工程测试空间。脚本仅在匿名管道里传递一次性合成槽值。核验日志只含记录数和关闭结果。
4. 使用空的测试 HOME、Xvfb、会话 D-Bus、WebKitGTK、xdotool 和 AT-SPI，按 commands.json 对应项挂载 default-window.py 或 engineering-window.py 为 /ui.py，并分配全新的 /proof。宿主模拟 passwd、group、D-Bus machine-id 仅用于一次性客体。工程脚本另使用 xfwm4 与 strace，产品子树跟踪仅保留 Tesseract 的 execve 行。已记录的源码、库和两个窗口均使用实际 Tauri 桌面路径。
5. 核对普通窗口数源入口显示的配置要求。工程窗口依次选择三个 PNG，逐项核对识别文本、空白提示、三次成功进程调用、原页定位和清除预览。退出后重新打开合成 SQLCipher 空间，读取观测数。两项桌面单测缺口和 Mac 测试范围见索引。独立结论请绑定本轮新 commit、tree 和 tar SHA-256。
