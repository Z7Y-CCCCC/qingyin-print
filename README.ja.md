<div align="center">

[English](./README.md) · [简体中文](./README.zh-CN.md) · [Русский](./README.ru.md) · **日本語**

<img src="./docs/logo.png" alt="QingYin Print" width="220" height="220" />

# QingYin Print（軽印キャンバス）

**電子切符・電子請求書・OFD / PDF・画像のための軽量・透かしゼロ Rust 印刷レイアウトツール**

[![Rust](https://img.shields.io/badge/Rust-2021-ea580c?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Windows](https://img.shields.io/badge/Windows-10%20%2F%2011-0ea5e9?logo=windows&logoColor=white)](https://github.com/Z7Y-CCCCC/qingyin-print/releases)
[![対応形式](https://img.shields.io/badge/対応形式-PDF%20%7C%20OFD%20%7C%20PNG%20%7C%20JPG%20%7C%20WebP-6366f1)](#概要)
[![透かしゼロ](https://img.shields.io/badge/透かしゼロ-完全オフライン-10b981)](#概要)
[![Release](https://img.shields.io/github/v/release/Z7Y-CCCCC/qingyin-print?color=2563eb&label=Release)](https://github.com/Z7Y-CCCCC/qingyin-print/releases)
[![License](https://img.shields.io/badge/license-MIT-22c55e)](./LICENSE)

[ダウンロード](https://github.com/Z7Y-CCCCC/qingyin-print/releases) · [画面プレビュー](#画面プレビュー) · [クイックスタート](#クイックスタート) · [レイアウト一覧](#ワンクリック配置プリセット) · [ショートカット](#ショートカットキー) · [ビルド](#ソースからビルド)

</div>

---

## 概要

一般的なオフィススイートで電子切符や電子請求書（PDF / OFD）を A4 用紙に割り付け印刷しようとすると、有料会員への誘導や強制的な透かし（ウォーターマーク）、大きなメモリ消費が問題になりがちです。**QingYin Print（軽印キャンバス）** は、約 10 MB の単一実行ファイルで動作する Rust 製 Windows ネイティブ印刷レイアウトツールです。**完全オフライン・課金制限なし・透かし完全ゼロ**で、ミリメートル単位の正確な印刷を行えます。

- **マルチフォーマット対応** — **PDF**（Windows 標準 `Windows.Data.Pdf` による CJK フォント完全再現 ＋ 純 Rust `hayro` エンジンへのワンクリック切替・自動フォールバック）、**OFD 電子請求書**（中国国家標準 GB/T 33190-2016 対応の純 Rust `sofd`）、**PNG / JPG / WebP / BMP / TIFF** をそのまま読み込み可能。ドラッグ＆ドロップや `Ctrl+V` でのスクリーンショット貼り付けにも対応します。
- **ミリ単位キャンバスと自由回転ハンドル** — 拡大率に応じて変化するミリ定規、安全余白ガイド、10 mm グリッド、スナップ補助線、回転追従 8 点リサイズを搭載。選択枠の上部には**青い自由回転ボタン**（0°/90°/180° 吸着、`Shift` で 15° 刻み、ダブルクリックで 0° 復帰）と、後から追加したチケットを空き枠へ即配置・サイズ統一できる**フローティング操作バー**を備えています。
- **15 種類以上のワンクリック割り付け ＋ 自由グリッド** — 2 面付け、左 25 mm 綴じ代付き 2 面付け、3×1 / 2×2 / 3×2 / 4×2 / 3×3 / 4×3、横向き 1×2 / 1×3 / 2×3、実寸 86×54 mm 鉄道切符自動整列、実寸 85.6×54 mm 身分証両面配置、さらに `1〜8 行 × 1〜6 列` のカスタムグリッドを自動改ページ付きで適用できます。
- **自動余白トリミング＆トナー節約補正** — ワンクリック余白除去、可逆 4 辺トリミング、原色（赤印影保持）、グレースケール省インク、スマホ撮影レシート向けの影除去ハイコントラスト白黒に対応。
- **Windows ネイティブ 1:1 高精度印刷＆透かしなし PDF 出力** — プリンター一覧をバックグラウンドで取得し、ドライバー詳細設定（両面・給紙トレイ等）や物理オフセット補正（`PHYSICALOFFSET`）による実寸印刷に対応。150 / 300 / 600 DPI（または可逆 Flate）でのクリーンな PDF / PNG 書き出しも可能です。

> [!IMPORTANT]
> **100% ローカル処理でプライバシーを保護します。** 請求書や切符、身分証には個人情報が含まれます。QingYin Print はすべての読み込み・合成・印刷・PDF 生成をローカル PC 内のみで完結し、外部通信を一切行いません。

## 画面プレビュー

<p align="center">
  <img src="./docs/preview-canvas.png" alt="QingYin Print メイン画面" width="920" />
</p>

*メイン画面：左側に 15 種以上の割り付けプリセットとカスタムグリッド、中央にミリ定規＆青い自由回転ボタン付き A4 キャンバス、右側に精密サイズ・色調・ネイティブ印刷パネルを配置。*

<p align="center">
  <img src="./docs/preview-quickbar.png" alt="選択枠下部のフローティング操作バー" width="920" />
</p>

*フローティング操作バー：後から追加したアイテムも自由編集を維持しつつ、空き枠への自動収容、既存アイテムとのサイズ同期、ミニグリッドでの領域指定が 1 クリックで行えます。*

## クイックスタート

### 1. 実行ファイルのダウンロード（推奨）

1. [GitHub Releases](https://github.com/Z7Y-CCCCC/qingyin-print/releases) から `qingyin-print-windows-x64.exe` をダウンロードします。
2. インストール不要でダブルクリックすれば即起動します。`.pdf` / `.ofd` / 画像ファイルを `.exe` アイコンへ直接ドロップして開くことも可能です。

### 2. 基本的な 4 ステップ

1. **読み込み**：PDF / OFD / 画像をキャンバスへドロップ、またはスクリーンショット後に `Ctrl+V` で貼り付け。
2. **割り付け**：左パネルから `2合1` や `4合1`、`6合1` などを選択。追加投入した票は選択枠下のフローティングバーから `入空区` または `选区域 ▼` をクリック。
3. **調整**：`去白边` で余白カット、青い回転ボタンで自由角度調整、モノクロ印刷機なら `灰度省墨` を選択。
4. **印刷 / 書き出し**：右下の **`立即打印 (Ctrl+P)`** でそのまま印刷、または **`导出无水印 PDF (Ctrl+E)`** で透かしゼロの PDF を保存。

### 3. ソースからビルド

Windows 環境で **Rust 1.92+** と **Visual Studio C++ Build Tools (MSVC x64)** が必要です。

```powershell
git clone https://github.com/Z7Y-CCCCC/qingyin-print.git
cd qingyin-print

cargo test
cargo build --release
```

生成物：`target/release/qingyin-print.exe`（[`build-release.cmd`](./build-release.cmd) でもビルド可能）。

## ワンクリック配置プリセット

| カテゴリ | プリセット |
| --- | --- |
| **請求書・切符** | `2×1` 上下 2 面 · `3×1` 縦 3 連 · `2×2` 4 面 · `4×1` 縦 4 連 · `3×2` 6 面 · `4×2` 8 面 · `3×3` 9 面 · `4×3` 12 面 |
| **横向き・全面** | `1×2` 左右 2 列 · `1×3` 横 3 列 · `2×3` 横 6 面 · 1 枚全面中央 |
| **綴じ代・1:1 実寸** | 左綴じ代 `25 mm` 2 面付け · 鉄道切符実寸 `86×54 mm` 自動敷き詰め · 身分証両面実寸 `85.6×54 mm` |
| **カスタムグリッド** | 任意の `1〜8 行 × 1〜6 列` ＋ 余白間隔 `0〜25 mm`（自動改ページ） |

## ショートカットキー

| キー | 機能 |
| --- | --- |
| `Ctrl + O` / `Ctrl + V` | ファイルを開く / クリップボード画像を貼り付け |
| `Ctrl + P` / `Ctrl + E` | Windows ネイティブ印刷 / 透かしなし PDF 書き出し |
| `Ctrl + Z` / `Ctrl + Y` | 元に戻す / やり直し |
| `Ctrl + D` / `Ctrl + A` | 複製 / ページ内すべて選択 |
| `R` / `Delete` | 時計回りに 90° 回転 / 削除 |
| `矢印キー` / `Shift + 矢印` | `1.0 mm` / `0.2 mm` 単位で位置微調整 |
| `ホイール` / `Space + ドラッグ` / `Ctrl + 0` | 拡大縮小 / キャンバス移動 / 画面に合わせる |

## ライセンス

[MIT](./LICENSE)
