<div align="center">

**English** · [简体中文](./README.zh-CN.md) · [Русский](./README.ru.md) · [日本語](./README.ja.md)

<img src="./docs/logo.png" alt="QingYin Print" width="220" height="220" />

# QingYin Print

**Lightweight, zero-watermark Rust layout & print canvas for electronic tickets, VAT invoices, OFD/PDF documents, and images**

[![Rust](https://img.shields.io/badge/Rust-2021-ea580c?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Windows](https://img.shields.io/badge/Windows-10%20%2F%2011-0ea5e9?logo=windows&logoColor=white)](https://github.com/Z7Y-CCCCC/qingyin-print/releases)
[![Formats](https://img.shields.io/badge/Formats-PDF%20%7C%20OFD%20%7C%20PNG%20%7C%20JPG%20%7C%20WebP-6366f1)](#introduction)
[![Zero Watermark](https://img.shields.io/badge/Watermark-None%20%C2%B7%20100%25%20Offline-10b981)](#introduction)
[![Release](https://img.shields.io/github/v/release/Z7Y-CCCCC/qingyin-print?color=2563eb&label=Release)](https://github.com/Z7Y-CCCCC/qingyin-print/releases)
[![License](https://img.shields.io/badge/license-MIT-22c55e)](./LICENSE)

[Download EXE](https://github.com/Z7Y-CCCCC/qingyin-print/releases) · [Interface](#interface-preview) · [Quick start](#quick-start) · [Layouts](#one-click-layouts) · [Shortcuts](#keyboard-shortcuts) · [Build](#build-from-source)

</div>

---

## Introduction

Heavy office suites often lock multi-up invoice printing behind paid memberships, inject forced watermarks onto exported PDFs, or consume hundreds of megabytes of RAM just to place two e-tickets on an A4 sheet. **QingYin Print (轻印画布)** is a standalone ~10 MB native Rust desktop canvas built specifically for crisp, millimeter-accurate ticket and document printing on Windows—100% offline, with zero popups, zero paywalls, and zero watermarks.

- **Native multi-format import** — Open **PDF** (dual engine: Windows native `Windows.Data.Pdf` for complete CJK tax-invoice font fidelity + built-in pure-Rust `hayro` fallback/toggle for tricky seal layers), **OFD** (China GB/T 33190-2016 e-invoices via pure-Rust `sofd`), and **PNG / JPG / WebP / BMP / TIFF**. Drag files directly onto the canvas, onto the `.exe` icon, or press `Ctrl+V` to paste screenshots.
- **Millimeter-accurate interactive canvas** — Dynamic millimeter rulers, printable safe margins, 10 mm grid, smart snap guides, 8-point rotated resizing, a **blue free-rotation mouse handle** (magnetic snap at 0°/90°/180°, `Shift` for 15° steps, double-click to reset), and a **floating selection quick-bar** that drops newly added tickets into empty layout slots or matches existing ticket dimensions in one click.
- **15+ one-click reimbursement layouts & custom grids** — Auto-paginating presets for 2-up vertical VAT invoices, 25 mm left-binding margin invoices, 3×1 / 2×2 / 3×2 / 4×2 / 3×3 / 4×3 multi-up sheets, landscape 1×2 / 1×3 / 2×3 grids, real-size 86×54 mm train tickets, 1:1 85.6×54 mm front/back ID cards, plus any custom `rows × cols` grid with adjustable spacing.
- **Auto-trim & ink-saving print enhancement** — One-click whitespace removal, reversible 4-edge crop, original color (preserving red tax stamps), crisp grayscale, and adaptive de-shadowed high-contrast B&W for phone-captured receipts.
- **True 1:1 Windows GDI printing & clean PDF/PNG export** — Enumerates all local/network printers asynchronously, supports native Windows driver properties (duplex/tray), compensates hardware `PHYSICALOFFSET` margins for exact physical millimeter scaling, and exports multi-page watermark-free PDFs at 150 / 300 / 600 DPI (or lossless Flate).

> [!IMPORTANT]
> **100% local & privacy-first.** Electronic train tickets, invoices, and ID scans contain sensitive personal and tax information. QingYin Print performs all parsing, layout, printing, and PDF generation strictly on your local machine—it makes zero network calls and writes nothing to the cloud.

## Interface preview

<p align="center">
  <img src="./docs/preview-canvas.png" alt="QingYin Print main canvas with 15+ layouts and blue free-rotation handle" width="920" />
</p>

*Main workspace: 15+ one-click ticket/invoice layouts + custom grid builder on the left, millimeter-ruler A4 canvas with the blue free-rotation handle in the center, and exact geometry, tone/ink-save, and native Windows printing controls on the right.*

<p align="center">
  <img src="./docs/preview-quickbar.png" alt="Floating quick-action bar attached to the selected ticket frame" width="920" />
</p>

*Floating selection quick-bar: newly dropped tickets remain freely movable and resizable, while offering one-click snapping into empty grid cells, matching existing ticket dimensions, visual region picking, and copy-to-next-slot.*

## Quick start

### 1. Download & run (recommended for Windows)

1. Download the standalone executable **`qingyin-print-windows-x64.exe`** (or `轻印画布.exe`) from [GitHub Releases](https://github.com/Z7Y-CCCCC/qingyin-print/releases).
2. Double-click to launch directly—no installer, no Visual C++ runtime setup, no background services.
3. Optional: drag any `.pdf`, `.ofd`, or image file straight onto the `.exe` icon, or bind it in Windows *"Open with"*.

### 2. Typical 10-second invoice / ticket workflow

1. **Import**: Drag one or more electronic tickets/invoices (`.pdf`, `.ofd`, `.png`, `.jpg`) onto the white paper canvas, or take a screenshot (`Win+Shift+S`) and press `Ctrl+V`.
2. **Arrange**: Click a preset on the left (e.g., `2合1 上下两张` for two VAT invoices on A4, or `4合1 2×2四宫格` / `6合1 3×2六宫格` for train tickets). If you drag another ticket in later, use the **floating quick-bar** below its blue frame to click `入空区` or `选区域 ▼`.
3. **Fine-tune**: Click `去白边` to auto-trim margins, drag the **blue circular rotation button** at the top of the frame for free mouse rotation, or pick `灰度省墨` / `去灰底锐化黑白` for monochrome laser printers.
4. **Print or Export**: Pick your printer on the bottom-right and click **`立即打印 (Ctrl+P)`**, or click **`导出无水印 PDF (Ctrl+E)`**.

### 3. Build from source

Requires **Rust 1.92+** and **Visual Studio C++ Build Tools (MSVC x64)** on Windows.

```powershell
# Clone repository
git clone https://github.com/Z7Y-CCCCC/qingyin-print.git
cd qingyin-print

# Run all unit & end-to-end tests (dual PDF engines, auto-trim, layouts, PDF export, printer enum)
cargo test

# Build optimized standalone Release executable (~10 MB)
cargo build --release
```

Or double-click [`build-release.cmd`](./build-release.cmd) on Windows. The binary is generated at `target/release/qingyin-print.exe`.

## One-click layouts

| Category | Presets |
| --- | --- |
| **Invoices & Tickets** | `2×1` Vertical 2-up · `3×1` Triple rows · `2×2` 4-up grid · `4×1` Quad rows · `3×2` 6-up grid · `4×2` 8-up grid · `3×3` 9-up · `4×3` 12-up |
| **Landscape & Spreads** | `1×2` Side-by-side · `1×3` Triple columns · `2×3` Landscape 6-up · `1×1` Single fit center |
| **Binding & True 1:1 Scale** | Left `25 mm` binding-margin 2-up · Real-size `86×54 mm` train tickets · Real-size `85.6×54 mm` ID card front & back |
| **Custom Grid** | Any `1–8 rows × 1–6 cols` with `0–25 mm` inter-cell gap and automatic multi-page pagination |

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl + O` | Import PDF / OFD / image files |
| `Ctrl + V` | Paste screenshot from clipboard |
| `Ctrl + P` | Print directly via Windows GDI (zero watermark) |
| `Ctrl + E` | Export clean multi-page PDF |
| `Ctrl + Z` / `Ctrl + Y` | Undo / Redo |
| `Ctrl + D` / `Ctrl + A` | Duplicate selected / Select all on page |
| `R` / `Delete` | Rotate 90° clockwise / Delete selected |
| `Arrow keys` / `Shift + Arrow` | Nudge by `1.0 mm` / `0.2 mm` |
| `Scroll` / `Space + Drag` / `Ctrl + 0` | Zoom at cursor / Pan canvas / Fit paper to view |

## Project structure

| File | Responsibility |
| --- | --- |
| [`src/main.rs`](./src/main.rs) | App entry, Windows GUI subsystem, startup file args, dynamic system CJK font loading |
| [`src/app.rs`](./src/app.rs) | Main UI, toolbar, 15+ layout presets, async background workers, preference persistence |
| [`src/canvas.rs`](./src/canvas.rs) | Millimeter rulers, GPU rotated quad rendering, blue free-rotation handle, floating quick-bar |
| [`src/layout.rs`](./src/layout.rs) | Auto-paginating grid engine, smart snap guides, empty-slot detection & size matching |
| [`src/image_proc.rs`](./src/image_proc.rs) | Auto-trim, ink-save / de-shadow tone filters, arbitrary-angle bilinear page compositor |
| [`src/doc_loader.rs`](./src/doc_loader.rs) | Dual PDF engines (`Windows.Data.Pdf` + `hayro`), pure-Rust OFD (`sofd`), images & clipboard |
| [`src/win_print.rs`](./src/win_print.rs) | Windows Print Spooler enumeration, `DocumentPropertiesW` driver dialog, 1:1 GDI printing |
| [`src/export_pdf.rs`](./src/export_pdf.rs) | Pure-Rust zero-watermark multi-page PDF (`pdf-writer`) and PNG exporter |

## License

[MIT](./LICENSE)
