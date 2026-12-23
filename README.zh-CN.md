<div align="center">

[English](./README.md) · **简体中文** · [Русский](./README.ru.md) · [日本語](./README.ja.md)

<img src="./docs/logo.png" alt="轻印画布 QingYin Print" width="220" height="220" />

# 轻印画布（QingYin Print）

**轻量、低占用、零会员、零水印的 Rust 电子车票 / 发票 / OFD / PDF 打印排版画布**

[![Rust](https://img.shields.io/badge/Rust-2021-ea580c?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Windows](https://img.shields.io/badge/Windows-10%20%2F%2011-0ea5e9?logo=windows&logoColor=white)](https://github.com/Z7Y-CCCCC/qingyin-print/releases)
[![支持格式](https://img.shields.io/badge/支持格式-PDF%20%7C%20OFD%20%7C%20PNG%20%7C%20JPG%20%7C%20WebP-6366f1)](#简介)
[![零水印](https://img.shields.io/badge/零水印-100%25%20本地离线-10b981)](#简介)
[![Release](https://img.shields.io/github/v/release/Z7Y-CCCCC/qingyin-print?color=2563eb&label=版本下载)](https://github.com/Z7Y-CCCCC/qingyin-print/releases)
[![License](https://img.shields.io/badge/license-MIT-22c55e)](./LICENSE)

[下载绿色版](https://github.com/Z7Y-CCCCC/qingyin-print/releases) · [界面预览](#界面预览) · [快速开始](#快速开始) · [一键拼版](#一键拼版预设) · [快捷键](#常用快捷键) · [本地编译](#本地源码编译)

</div>

---

## 简介

用 WPS 等重型办公软件打开电子车票、增值税电子普通发票或 OFD 数电票做拼版打印时，动辄弹窗逼你开会员、导出强制打水印，还会常驻几百 MB 后台进程。**轻印画布（QingYin Print）** 是一个用纯 Rust 编写的单文件绿色桌面工具（仅约 10 MB），专为 A4 / A5 / B5 等常见纸张的毫米级票据排版与精准打印而生——**100% 本地离线、零会员、零水印、零后台驻留**。

- **多格式免装原生打开** — 原生支持 **PDF**（双引擎：默认 Windows 系统原生 `Windows.Data.Pdf` 完整兼容国标宋体/楷体/仿宋字体，同时内置纯 Rust `hayro` 引擎可一键切换或自动回退解决特殊电子签章）、**OFD 电子发票**（内置纯 Rust 国标 GB/T 33190-2016 引擎 `sofd`，无需数科或 WPS）以及 **PNG / JPG / WebP / BMP / TIFF**；支持多文件拖入画布、拖到 `.exe` 图标打开，以及截图后 **`Ctrl+V` 直接粘贴**。
- **毫米级交互画布与自由旋转** — 实时动态毫米标尺、安全页边距虚线、10 mm 网格、智能磁吸对齐线、8 控点旋转跟随缩放；选中蓝色边框配备**蓝色鼠标自由旋转圆钮**（0°/90°/180° 自动轻磁吸、`Shift` 按 15° 步进、双击归零）以及**悬浮快捷排版条**（后拖入的票据一键落入空区域、匹配已有大小、可视化选格定位或复制入下格，同时保留完全自由拖拽）。
- **15+ 种报销拼版预设 + 自定义行列网格** — 内置发票 2 合 1、左侧留 25 mm 财务装订边 2 合 1、车票 3 合 1 / 4 合 1 / 6 合 1 / 8 合 1 / 9 合 1 / 12 合 1、横版双栏/三栏/六宫格、火车票 86×54 mm 严格原寸排满、身份证正反面 85.6×54 mm 1:1 实寸同页，以及任意 `1~8 行 × 1~6 列` + 间距自由定制（均支持自动分页与可选淡灰虚线裁切线）。
- **智能去白边与省墨增强** — 一键自动裁白边、可逆四边裁剪微调；支持原色打印（完整保留发票红章）、黑白激光机灰度省墨、以及针对手机拍单据的去灰底锐化黑白。
- **Windows 原生 1:1 高精度打印与零水印导出** — 后台异步枚举本机全部打印机，支持呼出 Windows 驱动高级属性（双面/纸盒等），自动读取硬件不可打印偏移（`PHYSICALOFFSET`）实现真正 1:1 毫米级定位；另支持导出 150 / 300 / 600 DPI（或无损 Flate）零水印高清多页 PDF 与 PNG，内置 `180×100 mm` 物理校准标尺供直尺核验比例。

> [!IMPORTANT]
> **100% 本地离线，严守隐私。** 电子客票、增值税发票与身份证件包含敏感个人信息与税务数据。轻印画布的所有文件解析、排版合成、打印发送与 PDF 生成全部在本机内存中完成，不联网、不上传云端、不写注册表。

## 界面预览

<p align="center">
  <img src="./docs/preview-canvas.png" alt="轻印画布主界面：15+ 拼版预设、蓝色自由旋转按钮与原生打印控制" width="920" />
</p>

*主界面：左侧提供 15 种报销/原寸预设与自定义行列网格，中央为带动态毫米标尺与蓝色自由旋转圆钮的 A4 画布，右侧集中控制精确毫米尺寸、色彩省墨与原生打印机设置。*

<p align="center">
  <img src="./docs/preview-quickbar.png" alt="选中票据蓝色边框下方的悬浮快捷排版条" width="920" />
</p>

*蓝色边框悬浮快捷排版条：后拖入的票据默认保留自由拖拽与缩放能力，也可一键同步已有票据尺寸、自动进入下一个空闲拼版区域或展开可视化迷你网格精准定位。*

## 快速开始

### 1. 直接下载绿色单文件（推荐）

1. 前往 [GitHub Releases](https://github.com/Z7Y-CCCCC/qingyin-print/releases) 下载 `qingyin-print-windows-x64.exe`（可随意重命名为 `轻印画布.exe`）。
2. 双击直接运行，无需安装、无需额外运行库、无开机自启。
3. 也可直接把 `.pdf` / `.ofd` / 图片文件拖到 exe 图标上打开，或设为 Windows 右键“打开方式”。

### 2. 日常 10 秒报销打印流程

1. **导入票据**：把 1 张或多张电子车票/发票 PDF、OFD 或图片拖进中间纸面；或者截完图（`Win+Shift+S`）直接按 `Ctrl+V`。
2. **一键拼版**：点击左侧常用模板（如 `2合1 上下两张` 排两张发票，或 `4合1` / `6合1` / `8合1` 排多张高铁票）。后续再拖进新票据时，直接点它蓝色边框下方的 **`入空区`** 或 **`选区域 ▼`** 即可对齐。
3. **细节微调**：点 `去白边` 去掉多余留白；按住蓝色边框上的**蓝色旋转圆钮**自由调整角度；黑白激光机可选 `灰度省墨` 或 `去灰底锐化黑白`。
4. **打印或导出**：右下角确认打印机，点 **`立即打印 (Ctrl+P)`**，或点 **`导出无水印 PDF (Ctrl+E)`** 保存纯净排版件。

### 3. 本地源码编译

需提前安装 **Rust 1.92+** 及 **Visual Studio C++ 生成工具（MSVC x64）**。

```powershell
# 克隆仓库
git clone https://github.com/Z7Y-CCCCC/qingyin-print.git
cd qingyin-print

# 运行全部 8 项单元与端到端测试（双 PDF 引擎、旋转防裁切、自动去白边、拼版逻辑、PDF 导出、打印机枚举）
cargo test

# 编译精简优化的 Release 单文件（约 10 MB）
cargo build --release
```

Windows 下也可以直接双击 [`build-release.cmd`](./build-release.cmd) 一键编译，产物位于 `target/release/qingyin-print.exe`。

## 一键拼版预设

| 分类 | 内置方案 |
| --- | --- |
| **报销发票 / 车票拼版** | `2合1` 上下两张 · `3合1` 三联竖排 · `4合1` 2×2 四宫格 · `4×1` 四联竖排 · `6合1` 3×2 六宫格 · `8合1` 4×2 八宫格 · `9合1` 九宫格 · `12合1` 4×3 拼版 |
| **横版与整页** | `1×2` 左右双栏 · `1×3` 横版三栏 · `2×3` 横版六宫格 · 单张满页居中 |
| **财务装订与 1:1 原寸** | 左侧留白 `25 mm` 装订 2 合 1 · 火车票 `86×54 mm` 实寸排满 · 身份证正反面 `85.6×54 mm` 1:1 同页 |
| **自定义行列网格** | 任意 `1~8 行 × 1~6 列` + `0~25 mm` 区域间距，自动分页排布 |

## 常用快捷键

| 快捷键 | 功能 |
| --- | --- |
| `Ctrl + O` | 导入 PDF / OFD / 图片文件 |
| `Ctrl + V` | 粘贴剪贴板截图到画布 |
| `Ctrl + P` | 调用 Windows 原生打印（零水印） |
| `Ctrl + E` | 导出纯净零水印多页 PDF |
| `Ctrl + Z` / `Ctrl + Y` | 撤销 / 重做 |
| `Ctrl + D` / `Ctrl + A` | 复制选中票据 / 全选本页 |
| `R` / `Delete` | 顺时针旋转 90° / 删除选中项 |
| `方向键` / `Shift + 方向键` | 毫米微调 `1.0 mm` / `0.2 mm` |
| `滚轮` / `空格+左键拖拽` / `Ctrl + 0` | 以鼠标为中心缩放 / 平移画布 / 纸张适配窗口 |

## 项目结构

| 文件 | 职责说明 |
| --- | --- |
| [`src/main.rs`](./src/main.rs) | 程序入口、Windows GUI 子系统、命令行拖放启动、系统中文黑体/雅黑动态加载 |
| [`src/app.rs`](./src/app.rs) | 主界面、15+ 拼版工具栏、后台异步渲染与打印队列、用户偏好持久化 |
| [`src/canvas.rs`](./src/canvas.rs) | 毫米标尺、GPU 任意角度旋转渲染、蓝色自由旋转圆钮、选中悬浮快捷排版条 |
| [`src/layout.rs`](./src/layout.rs) | 自动分页拼版引擎、智能磁吸辅助线、空区域查找与尺寸同步逻辑 |
| [`src/image_proc.rs`](./src/image_proc.rs) | 自动去白边、省墨与去灰底增强、任意角度双线性抗锯齿整页合成 |
| [`src/doc_loader.rs`](./src/doc_loader.rs) | 双 PDF 渲染引擎（`Windows.Data.Pdf` + `hayro`）、纯 Rust OFD（`sofd`）、图片与剪贴板导入 |
| [`src/win_print.rs`](./src/win_print.rs) | Windows 打印机异步枚举、`DocumentPropertiesW` 驱动属性弹窗、1:1 物理偏移 GDI 打印 |
| [`src/export_pdf.rs`](./src/export_pdf.rs) | 纯 Rust 零水印多页高清 PDF（`pdf-writer`）与 PNG 导出器 |

## 许可证

[MIT](./LICENSE)
