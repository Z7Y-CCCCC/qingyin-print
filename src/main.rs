#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod canvas;
mod doc_loader;
mod export_pdf;
mod image_proc;
mod layout;
mod model;
mod win_print;

use std::path::PathBuf;
use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily, ViewportBuilder};

fn main() -> eframe::Result<()> {
    // 支持将 PDF/OFD/图片直接拖到 exe 图标上打开，或设为 Windows 右键“打开方式”
    let startup_files: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .collect();

    let icon = build_app_icon();
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("轻印画布 (QingYin Print) — 零水印票据与文档打印排版")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([960.0, 620.0])
            .with_drag_and_drop(true)
            .with_icon(icon),
        ..Default::default()
    };

    eframe::run_native(
        "QingYinPrint",
        options,
        Box::new(move |cc| {
            configure_chinese_fonts(&cc.egui_ctx);
            Ok(Box::new(app::QingYinApp::new(cc, startup_files)))
        }),
    )
}

/// 动态加载 Windows 系统自带中文字体，避免打包几十 MB 字体文件，同时保证中文 UI 锐利无缺字
fn configure_chinese_fonts(ctx: &egui::Context) {
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
        r"C:\Windows\Fonts\Deng.ttf",
    ];

    let mut fonts = FontDefinitions::default();
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "system_cjk".to_owned(),
                Arc::new(FontData::from_owned(bytes)),
            );
            if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
                prop.insert(0, "system_cjk".to_owned());
            }
            if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
                mono.push("system_cjk".to_owned());
            }
            break;
        }
    }

    ctx.set_fonts(fonts);
}

/// 生成简洁清爽的程序矢量风格像素图标（蓝色纸张 + 票据排版格，零外部资源依赖）
fn build_app_icon() -> Arc<egui::IconData> {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let idx = (y * size + x) * 4;
            let in_bg = x >= 2 && x < 30 && y >= 2 && y < 30;
            if !in_bg {
                continue;
            }
            // 圆角蓝底
            let is_corner = (x < 5 || x >= 27) && (y < 5 || y >= 27);
            if is_corner {
                continue;
            }
            // 默认皇家蓝
            let mut col = [37u8, 99, 235, 255];
            // 中央白色 A4 纸张
            if x >= 7 && x <= 24 && y >= 5 && y <= 26 {
                col = [255, 255, 255, 255];
                // 上下两张票据蓝色块（代表发票 2 合 1）
                if x >= 10 && x <= 21 && ((y >= 8 && y <= 14) || (y >= 18 && y <= 23)) {
                    col = [191, 219, 254, 255];
                }
                // 中间虚线裁切线
                if y == 16 && (x % 2 == 0) && x >= 8 && x <= 23 {
                    col = [37, 99, 235, 255];
                }
            }
            rgba[idx..idx + 4].copy_from_slice(&col);
        }
    }
    Arc::new(egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    })
}
