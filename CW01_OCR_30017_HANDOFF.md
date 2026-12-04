# CW01 实验 OCR 工程交接

`PTDS-030-CONVERGENCE-R02-20261204 / 00-CAPACITY-FIRST`。权威候选为 `0.3.0-preview.1` build 30017，commit `aab4e4d75cc4ed5fdf6c3332772120f204aab2e2`，tree `00c4deefc52598a75d2bc536f1815132d83fbcd2`。08H 草案与此提交的 OCR 路径没有差量。云端测试只使用该 commit 的七个 `report-worker/` 文件和合成夹具。以下为 Writer 核查。

## 当前可调用的链路

| 环节 | 30017 的实现和边界 |
| --- | --- |
| 选择与阅读 | 报告页已实现单文件选择、读取进度、取消、原页与行字段核对。新报告的前端入口、原生选择器与 worker 均有暂停守卫。既存报告另有从目录打开和原生翻页的路径。[报告页](https://github.com/osszhaoke/PTDS-Rust/blob/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2/desktop/src/report_view.ts#L110-L155) · [选择器](https://github.com/osszhaoke/PTDS-Rust/blob/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2/crates/ptds-desktop/src/commands.rs#L1541-L1555) |
| Rust 草稿 | 原生选中对象绑定文件身份。读取线程校验媒体类型，运行 worker，解析并校验 `PTDS-REPORT/1`，比对原件摘要。草稿绑定当前上下文和选中标识。现有实现还会查询 Store 中的同件记录。[读取、进度与取消](https://github.com/osszhaoke/PTDS-Rust/blob/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2/crates/ptds-desktop/src/commands/reports.rs#L307-L353) · [草稿契约](https://github.com/osszhaoke/PTDS-Rust/blob/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2/crates/ptds-app/src/report.rs#L98) |
| worker | Mac 主机使用应用内的 Python、worker 和模型，通过沙箱和字节管道运行。30017 打包配方记录 `runtime_members=0`。仓内保留七份报告 worker 源码；`report_worker.py` 和 `report_fields.py` 与旧 `adapters/ocr/` 副本有差异，后继应绑定准确来源。[运行器](https://github.com/osszhaoke/PTDS-Rust/blob/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2/crates/ptds-desktop/src/commands/reports.rs#L93-L150) · [打包配方](https://github.com/osszhaoke/PTDS-Rust/blob/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2/tools/build-preview-macos.py#L234-L239) |
| 保存与更正 | 显式操作另经 `prepare_action` 和 `commit_reviewed`，校验本机通道、确认、会话、原件摘要、上一修订及取消状态。已有报告更正和医学采纳也在此处分派。实验阅读要在后端限制持久化操作，避免只隐藏前端保存按钮。[动作分派](https://github.com/osszhaoke/PTDS-Rust/blob/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2/crates/ptds-desktop/src/commands/reports.rs#L378-L418) · [事务](https://github.com/osszhaoke/PTDS-Rust/blob/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2/crates/ptds-sqlite/src/catalog/reports.rs#L95-L169) |
| 历史实验 | Swift 合成宿主和带 `storage` 的 Rust `ocr-host` 要求 `B1_TEMPORARY_ENGINE`；本树描述文件为 `ARCHIVED_B1`。截图识别另依赖工程构建绑定的 worker 与资源。两条历史路线均不能为当前 App 提供可调用性证明。[B1 校验](https://github.com/osszhaoke/PTDS-Rust/blob/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2/crates/ptds-cli/src/ocr.rs#L272-L285) · [截图识别](https://github.com/osszhaoke/PTDS-Rust/blob/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2/crates/ptds-desktop/src/imports.rs#L52-L85) |

## 本次实测

| 同一 worker 的实际调用 | 结果 |
| --- | --- |
| 合成 PDF 原页渲染 | 退出 0。得到 1,131 × 1,600 JPEG，68,642 B。 |
| PDF 可选文本与行解析 | 50 个词，4 行，全部 20 个字段按顺序与仓内参考件一致。四行来源均为 `TEXT`。 |
| 数字 PDF 完整草稿 | 退出 2，对外错误 `REPORT_UNREADABLE`。直接调用同一函数定位到缺 `cv2`。 |
| 上述 JPEG 的完整扫描草稿 | 退出 2，对外错误 `REPORT_MODEL_UNAVAILABLE`。运行目录无 det/rec 模型。 |

合成 PDF SHA-256 为 `e8280f93ee2694ed559ed79667e45bf2684cb681a69990175dbfd41cc456da8e`。Linux 调用在临时目录进行，只向 worker 传源字节和空模型目录，未打开任何 Store。逐件源码、输入/输出摘要、退出码、实际运行库及模型清单见同目录回执，SHA-256 为 `521465057fffbc5c984bb15f78b1bca3f3359bd8c2c5417f2d5081b36ba1dc30`。[worker 回执](./CW01_OCR_30017_WORKER_PROBE.json)

## 最小依赖与接续切点

- 数字 PDF 的完整草稿路径用 PDFium、Pillow、NumPy 和 OpenCV。此云端解释器有 pypdfium2 5.13.0、Pillow 13.0.0 和 NumPy 2.3.5，缺 OpenCV。历史试验记录为 pypdfium2 5.15.2、opencv-contrib-python 4.10.0.84。当前异常分类把依赖缺失报作输入不可读。[worker 主流程](https://github.com/osszhaoke/PTDS-Rust/blob/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2/report-worker/report_worker.py#L221-L289)
- 扫描和混合页还需 PaddleOCR/PaddleX 3.7.0、PaddlePaddle 3.3.0 及 PP-OCRv6 small det/rec。历史清单含两个模型目录共八个文件，其中六个推理相关文件和两份来源说明逐项带摘要。历史 arm64 试验锁不能直接作为 Linux 原包锁。HEIC 另有主机专属 libheif/HEVC 依赖。[模型清单](https://github.com/osszhaoke/PTDS-Rust/blob/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2/adapters/ocr/models-manifest.json) · [原包清单](https://github.com/osszhaoke/PTDS-Rust/blob/aab4e4d75cc4ed5fdf6c3332772120f204aab2e2/adapters/ocr/dependencies.json)
- 建议先在独立实验入口运行受限 worker，仅向当前窗口返回待核草稿、原文位置及取消结果，缺模型、超时、解析失败分别可见。服务端应限定允许的实验操作，并覆盖取消、切换空间后不释放旧结果等边界。保存验证另用新建的合成加密空间，按原件摘要验保存、重开、导出、旧修订和跨空间拒绝。报告 AST 在原裁决范围内继续暂停。
- 最小输入为适用目标的 runtime/模型清单、准确摘要及相应试用许可，或完整分工指定的另一获准识别实现。收到具名分支和写集后再进行产品改动。本次未改变候选的软件开关。

## 复用的旧证据

原 Mac 定向诊断的单独 worker 对 9,988 B 合成输入返回 10 页，退出 0。单层沙箱对照退出 0，嵌套对照退出 71。旧 GUI 停在进入核对前，原子进程状态未知，未走到该次保存或重开。30017 另有 W1 12/12 和三种密钥结果，旧位点保留。此次 Linux 缺件不能归作当时 Mac 失败的原因。Mac 本轮操作为零，产品 GUI、扫描推理、保存重开及独审均为 `NOT_RUN`。[原合入核验](https://github.com/osszhaoke/PTDS-Rust/pull/3#issuecomment-7391489664)
