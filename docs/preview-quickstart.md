# PTDS 0.3.0-preview.1 · macOS Apple Silicon

## 用内置样例走完一次保存

1. 解压候选包，打开 **PTDS Preview.app**，选择 **打开离线样例**。样例使用独立加密空间。首次打开时创建空间，并在窗口里确认。
2. 进入 **数源**，选 **加载内置步数样例**，再选 **选择文件**。打开 **preview-steps.csv** 的预览，核对两行虚构记录，选择保存并确认。
3. 退出样例，再打开同一样例空间。在 **数据** 中找到 **preview-steps.csv**。打开详情，用 **定位数据** 回看记录在原文件中的位置。
4. 返回这份文件的详情，选 **导出已保存的 CSV** 并确认。完成后，窗口显示当前样例空间 `exports` 文件夹中的路径。导出内容来自已保存的原件，文件为 104 字节。

在 Finder 中也可以右键 **PTDS Preview.app**，选择「显示包内容」，打开 `Contents/Helpers/PTDS Sample.app`。样例使用虚构数据，可全程离线操作。报告 OCR 保存、原页恢复和 Report AST 的状态见该候选的交付记录。

## Try the offline sample

1. Unzip the candidate and open **PTDS Preview.app**. Choose **Open offline sample**. The sample has its own encrypted space. On first launch, create the space and confirm.
2. Open **Sources** and select **Load sample steps**, then **Choose files**. Open **preview-steps.csv** and review its two fictional rows. Select **Review and save file**, then **Confirm**.
3. Quit the sample. Reopen the same sample space, go to **Data**, and open **preview-steps.csv**. **Show in source** takes you to the saved original.
4. Return to the file details. Choose **Export saved CSV** and confirm. The app displays the output path in the sample space’s `exports` folder. The 104-byte file comes from the saved original.

You can also choose **Show Package Contents** in Finder and open `Contents/Helpers/PTDS Sample.app`. The sample works offline with fictional data. The release record identifies the tested source, package, platform, and outstanding report OCR checks.

## 核对导出文件 · Verify the exported file

SHA-256

`c78ea8356e922be0285fe17367a7ca20d486addc21bac36d20f095c8f6b07d8e`

可用 macOS 自带的 `shasum -a 256` 核对该文件。The same checksum applies to `examples/preview-steps.csv` in the source tree.

## 实验报告识别 · Experimental report OCR

在「数源 → 文件」选择「识别报告（实验）」。有表格导入菜单的版本先选择「导入」。选择本机 PNG 或 JPEG。Mac 还可选择 PDF 或 HEIC，每次只识别当前页。结果下方显示识别引擎。点击一行文字定位原图，逐行勾选已核对的内容。「清除预览」或离开此页会丢弃本次结果。

From **Sources → Files**, choose **Report OCR (experimental)**, under **Import** if that menu is shown. Select a local PNG or JPEG. On Mac you can also select a PDF or HEIC. Open a page to recognize its pixels. Select a recognized line to locate it on the source and mark it as checked. **Clear preview** or leave this screen to discard the result.

识别结果可能有误，尤其是数值、单位和跨列文字。此入口仅在窗口中预览，保存、重开和医学采纳未开放。单个文件上限 10 MiB，最多 32 页 PDF，静态图片上限 4,800 万像素。已有报告仍从数据目录打开。保存与重开可用前述 CSV 样例验证。

Recognition can misread numbers, units and columns. Results stay in the current window. Saving, reopening and medical adoption are unavailable for new OCR results. The limit is 10 MiB per file, 32 pages per PDF and 48 megapixels per still image. Existing reports open from **Data**. The CSV sample above exercises saving and reopening.
