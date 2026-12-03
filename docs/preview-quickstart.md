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

## 新报告导入 / New report import

此预览版关闭了新报告的选择、识别与保存入口。已有报告仍可从数据目录查看。试用保存、退出重开和原件导出时，请使用上面的离线 CSV 样例。

New report import, recognition, and saving are paused in this preview. Previously saved reports remain accessible from the catalog. Use the offline CSV sample above to try saving, reopening, and exporting the original file.

新报告识别使用的 Python 运行时仍由工程保管。此 Mac 预览包只包含已开放流程所需的资源。已有报告的原页使用 macOS 原生渲染。

The Mac preview omits the Python recognition runtime while new report import is paused. Saved report pages use the native macOS renderer.
