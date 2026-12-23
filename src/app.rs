use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

use egui::{
    Align, Color32, Context, CornerRadius, FontId, Frame, Key, Layout, Margin, Modifiers, RichText,
    ScrollArea, Stroke, Ui, Vec2,
};

use crate::canvas::{CanvasContextAction, CanvasController};
use crate::doc_loader::{load_clipboard_image, load_file_assets, LoadedAssetData};
use crate::export_pdf::{export_pages_to_pdf, export_single_page_to_png};
use crate::image_proc::{detect_white_margins, generate_calibration_ruler_image, make_preview_image};
use crate::layout::{
    apply_align_action, apply_layout_preset, apply_ticket_size_preset, cell_index_for_point,
    duplicate_item_to_next_empty_cell, find_next_empty_cell, match_item_to_existing_size,
    snap_item_to_grid_cell, tile_selected_item, AlignAction, LayoutPreset,
};
use crate::model::{
    CanvasItem, ColorMode, CutGuideStyle, DocumentState, ImageAdjust, Orientation, PaperPreset,
    PdfEngine, PrintJobOptions, PrintRange, SourceAsset, TicketSizePreset, UserPreferences,
};
use crate::win_print::{
    list_printers, open_printer_properties_dialog, print_pages_native, PrinterInfo,
};

const MAX_UNDO_HISTORY: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone)]
struct StatusMessage {
    text: String,
    kind: ToastKind,
}

enum BgResult {
    PrintersLoaded(Vec<PrinterInfo>),
    AssetsLoaded {
        items: Vec<LoadedAssetData>,
        errors: Vec<String>,
        auto_trim: bool,
    },
    PrintFinished(Result<String, String>),
    ExportFinished(Result<String, String>),
}

pub struct QingYinApp {
    doc: DocumentState,
    assets: HashMap<u64, SourceAsset>,
    next_asset_id: u64,
    clipboard_seq: usize,

    undo_stack: Vec<DocumentState>,
    redo_stack: Vec<DocumentState>,

    canvas: CanvasController,
    printers: Vec<PrinterInfo>,
    print_opts: PrintJobOptions,
    /// 按打印机名称缓存通过“驱动高级属性”保存的 DEVMODE 字节
    printer_devmodes: HashMap<String, Vec<u8>>,

    pdf_engine: PdfEngine,
    pdf_import_dpi: u32,
    auto_trim_on_import: bool,
    pdf_lossless: bool,

    bg_tx: Sender<BgResult>,
    bg_rx: Receiver<BgResult>,
    busy_label: Option<String>,
    status: StatusMessage,

    show_left_panel: bool,
    show_crop_controls: bool,
    show_import_settings: bool,
    custom_grid_rows: u8,
    custom_grid_cols: u8,
    custom_grid_gap_mm: u8,
    pending_startup_files: Vec<PathBuf>,
}

impl QingYinApp {
    pub fn new(cc: &eframe::CreationContext<'_>, startup_files: Vec<PathBuf>) -> Self {
        apply_clean_light_theme(&cc.egui_ctx);

        let prefs = load_preferences();
        let selected_printer = prefs.last_printer.clone();

        let mut doc = DocumentState::default();
        doc.paper = prefs.paper;

        let (bg_tx, bg_rx) = mpsc::channel();

        // 后台异步枚举本机打印机，避免网络/睡眠 IPP 打印机拖慢软件启动速度
        {
            let tx_printers = bg_tx.clone();
            let ctx_printers = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                let list = list_printers();
                let _ = tx_printers.send(BgResult::PrintersLoaded(list));
                ctx_printers.request_repaint();
            });
        }

        let status_text = "就绪 · 拖入电子车票/发票 PDF、OFD 或图片，或按 Ctrl+V 粘贴截图即可排版打印".to_string();

        Self {
            doc,
            assets: HashMap::new(),
            next_asset_id: 1,
            clipboard_seq: 1,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            canvas: CanvasController::default(),
            printers: Vec::new(),
            print_opts: PrintJobOptions {
                printer_name: selected_printer,
                copies: 1,
                dpi: prefs.print_dpi.clamp(150, 600),
                range: PrintRange::AllPages,
                global_color_override: None,
            },
            printer_devmodes: HashMap::new(),
            pdf_engine: prefs.pdf_engine,
            pdf_import_dpi: prefs.pdf_import_dpi.clamp(150, 600),
            auto_trim_on_import: prefs.auto_trim_on_import,
            pdf_lossless: false,
            bg_tx,
            bg_rx,
            busy_label: None,
            status: StatusMessage {
                text: status_text,
                kind: ToastKind::Info,
            },
            show_left_panel: true,
            show_crop_controls: false,
            show_import_settings: false,
            custom_grid_rows: 2,
            custom_grid_cols: 2,
            custom_grid_gap_mm: 6,
            pending_startup_files: startup_files,
        }
    }

    fn save_preferences(&self) {
        let prefs = UserPreferences {
            paper: self.doc.paper.clone(),
            pdf_engine: self.pdf_engine,
            pdf_import_dpi: self.pdf_import_dpi,
            print_dpi: self.print_opts.dpi,
            last_printer: self.print_opts.printer_name.clone(),
            auto_trim_on_import: self.auto_trim_on_import,
        };
        if let Some(path) = prefs_file_path() {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(json) = serde_json::to_string_pretty(&prefs) {
                let _ = std::fs::write(path, json);
            }
        }
    }

    fn set_status(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.status = StatusMessage {
            text: text.into(),
            kind,
        };
    }

    fn push_undo_snapshot(&mut self, snapshot: DocumentState) {
        self.undo_stack.push(snapshot);
        if self.undo_stack.len() > MAX_UNDO_HISTORY {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn record_undo(&mut self) {
        let snap = self.doc.clone();
        self.push_undo_snapshot(snap);
    }

    fn undo(&mut self) {
        if let Some(prev) = self.undo_stack.pop() {
            let cur = std::mem::replace(&mut self.doc, prev);
            self.redo_stack.push(cur);
            self.set_status("已撤销上一步操作", ToastKind::Info);
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            let cur = std::mem::replace(&mut self.doc, next);
            self.undo_stack.push(cur);
            self.set_status("已重做操作", ToastKind::Info);
        }
    }

    fn open_files_dialog(&mut self, ctx: &Context) {
        let picked = rfd::FileDialog::new()
            .set_title("选择电子车票 / 发票 / 文档或图片")
            .add_filter(
                "所有支持格式 (PDF/OFD/图片)",
                &["pdf", "ofd", "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"],
            )
            .add_filter("电子发票与文档 (PDF / OFD)", &["pdf", "ofd"])
            .add_filter("图片文件", &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"])
            .pick_files();

        if let Some(paths) = picked {
            self.enqueue_import_files(ctx, paths);
        }
    }

    fn enqueue_import_files(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let count = paths.len();
        self.busy_label = Some(format!("正在解析 {count} 个文件…"));
        self.set_status(format!("正在本地解析 {count} 个票据/文档…"), ToastKind::Info);

        let tx = self.bg_tx.clone();
        let ctx_clone = ctx.clone();
        let engine = self.pdf_engine;
        let dpi = self.pdf_import_dpi;
        let auto_trim = self.auto_trim_on_import;

        std::thread::spawn(move || {
            let mut items = Vec::new();
            let mut errors = Vec::new();
            for p in paths {
                match load_file_assets(&p, engine, dpi) {
                    Ok(mut loaded) => items.append(&mut loaded),
                    Err(e) => errors.push(e),
                }
            }
            let _ = tx.send(BgResult::AssetsLoaded {
                items,
                errors,
                auto_trim,
            });
            ctx_clone.request_repaint();
        });
    }

    fn paste_from_clipboard(&mut self) {
        match load_clipboard_image(self.clipboard_seq) {
            Ok(loaded) => {
                self.clipboard_seq += 1;
                let auto_trim = self.auto_trim_on_import;
                self.ingest_loaded_assets(vec![loaded], auto_trim);
                self.set_status("已从剪贴板粘贴截图到画布！", ToastKind::Success);
            }
            Err(e) => {
                self.set_status(e, ToastKind::Error);
            }
        }
    }

    fn insert_calibration_ruler(&mut self) {
        let (img, (w_mm, h_mm)) = generate_calibration_ruler_image(300);
        let loaded = LoadedAssetData {
            name: "1:1 物理尺寸校准标尺 (180×100mm)".to_string(),
            source_path: None,
            source_page_index: 0,
            intrinsic_mm: Some((w_mm, h_mm)),
            rgba_original: img,
        };
        self.ingest_loaded_assets(vec![loaded], false);
        self.set_status(
            "已插入 180×100mm 校准标尺（中央红框精确 10.0×5.0cm，打印后可用直尺核对 1:1 比例）",
            ToastKind::Success,
        );
    }

    fn ingest_loaded_assets(&mut self, loaded_list: Vec<LoadedAssetData>, auto_trim: bool) {
        if loaded_list.is_empty() {
            return;
        }
        self.record_undo();

        let printable = self.doc.paper.printable_rect_mm();
        let mut last_new_item_id = None;
        let existing_count = self.doc.current_page().items.len();

        for (idx, data) in loaded_list.into_iter().enumerate() {
            let asset_id = self.next_asset_id;
            self.next_asset_id += 1;
            let asset = data.into_source_asset(asset_id);

            let mut adjust = ImageAdjust::default();
            if auto_trim {
                let (cl, ct, cr, cb) = detect_white_margins(&asset.rgba_original);
                adjust.crop_left = cl;
                adjust.crop_top = ct;
                adjust.crop_right = cr;
                adjust.crop_bottom = cb;
            }

            let (mut w_mm, mut h_mm) = asset.suggested_mm(printable);
            if auto_trim && adjust.has_crop() {
                let (cl, ct, cr, cb) = adjust.clamped_crop();
                w_mm = (w_mm * (1.0 - cl - cr)).max(15.0);
                h_mm = (h_mm * (1.0 - ct - cb)).max(15.0);
            }

            // 错位放置避免多张重叠完全遮挡
            let offset_step = ((existing_count + idx) % 6) as f32 * 8.0;
            let x_mm = (printable.x + (printable.w - w_mm) * 0.5 + offset_step)
                .clamp(printable.x, (printable.right() - w_mm).max(printable.x));
            let y_mm = (printable.y + (printable.h - h_mm) * 0.5 + offset_step)
                .clamp(printable.y, (printable.bottom() - h_mm).max(printable.y));

            let item_id = self.doc.alloc_item_id();
            let item = CanvasItem {
                id: item_id,
                asset_id,
                label: asset.name.clone(),
                x_mm,
                y_mm,
                w_mm,
                h_mm,
                rotation_quarter: 0,
                fine_angle_deg: 0.0,
                lock_aspect: true,
                adjust,
            };

            self.assets.insert(asset_id, asset);
            self.doc.current_page_mut().items.push(item);
            last_new_item_id = Some(item_id);
        }

        if let Some(id) = last_new_item_id {
            self.doc.select_single(id);
        }
    }

    fn place_existing_asset_on_current_page(&mut self, asset_id: u64) {
        let Some(asset) = self.assets.get(&asset_id).cloned() else {
            return;
        };
        self.record_undo();
        let printable = self.doc.paper.printable_rect_mm();
        let (w_mm, h_mm) = asset.suggested_mm(printable);
        let item_id = self.doc.alloc_item_id();
        let item = CanvasItem {
            id: item_id,
            asset_id,
            label: asset.name,
            x_mm: printable.x + (printable.w - w_mm) * 0.5,
            y_mm: printable.y + (printable.h - h_mm) * 0.5,
            w_mm,
            h_mm,
            rotation_quarter: 0,
            fine_angle_deg: 0.0,
            lock_aspect: true,
            adjust: ImageAdjust::default(),
        };
        self.doc.current_page_mut().items.push(item);
        self.doc.select_single(item_id);
    }

    fn delete_selected_items(&mut self) {
        if self.doc.selected_ids.is_empty() {
            return;
        }
        self.record_undo();
        let to_remove = self.doc.selected_ids.clone();
        self.doc
            .current_page_mut()
            .items
            .retain(|it| !to_remove.contains(&it.id));
        self.doc.selected_ids.clear();
        self.set_status("已删除选中的票据", ToastKind::Info);
    }

    fn duplicate_selected_items(&mut self) {
        if self.doc.selected_ids.is_empty() {
            return;
        }
        self.record_undo();
        let selected = self.doc.selected_ids.clone();
        let to_clone: Vec<CanvasItem> = self
            .doc
            .current_page()
            .items
            .iter()
            .filter(|it| selected.contains(&it.id))
            .cloned()
            .collect();
        let mut new_items = Vec::with_capacity(to_clone.len());
        let mut new_ids = Vec::with_capacity(to_clone.len());
        for mut cloned in to_clone {
            cloned.id = self.doc.alloc_item_id();
            cloned.x_mm += 10.0;
            cloned.y_mm += 10.0;
            new_ids.push(cloned.id);
            new_items.push(cloned);
        }
        self.doc.current_page_mut().items.extend(new_items);
        self.doc.selected_ids = new_ids;
        self.set_status("已复制选中票据", ToastKind::Info);
    }

    fn auto_trim_item(&mut self, item_id: u64) {
        let Some(item_snapshot) = self
            .doc
            .current_page()
            .items
            .iter()
            .find(|it| it.id == item_id)
            .cloned()
        else {
            return;
        };
        let Some(asset) = self.assets.get(&item_snapshot.asset_id).cloned() else {
            return;
        };

        let (cl, ct, cr, cb) = detect_white_margins(&asset.rgba_original);
        if cl < 0.005 && ct < 0.005 && cr < 0.005 && cb < 0.005 {
            self.set_status("该票据四周已基本无白边，无需裁剪", ToastKind::Info);
            return;
        }

        self.record_undo();
        if let Some(item) = self
            .doc
            .current_page_mut()
            .items
            .iter_mut()
            .find(|it| it.id == item_id)
        {
            let cx = item.x_mm + item.w_mm * 0.5;
            let cy = item.y_mm + item.h_mm * 0.5;
            item.adjust.crop_left = cl;
            item.adjust.crop_top = ct;
            item.adjust.crop_right = cr;
            item.adjust.crop_bottom = cb;

            let new_aspect = asset.effective_aspect(&item.adjust, item.rotation_quarter);
            // 保持原宽度接近视觉观感，按新比例调整高度，并居中到原位置
            let new_h = (item.w_mm / new_aspect).max(10.0);
            item.h_mm = new_h;
            item.x_mm = cx - item.w_mm * 0.5;
            item.y_mm = cy - item.h_mm * 0.5;
        }
        self.set_status("已完成智能去白边（随时可在右侧“裁剪微调”一键还原）", ToastKind::Success);
    }

    fn start_native_print(&mut self, ctx: &Context) {
        let pages = self.collect_target_pages();
        if pages.is_empty() || pages.iter().all(|p| p.items.is_empty()) {
            self.set_status("画布为空，请先导入电子车票、发票或图片再打印。", ToastKind::Error);
            return;
        }
        if self.print_opts.printer_name.trim().is_empty() {
            self.set_status("未检测到可用打印机，您可以先“导出无水印 PDF”。", ToastKind::Error);
            return;
        }

        self.save_preferences();

        let printer_name = self.print_opts.printer_name.clone();
        let page_count = pages.len();
        let dpi = self.print_opts.dpi;
        let copies = self.print_opts.copies.clamp(1, 99);
        let color_override = self.print_opts.global_color_override;
        let paper = self.doc.paper.clone();
        let assets = self.assets.clone();
        let devmode = self.printer_devmodes.get(&printer_name).cloned();

        self.busy_label = Some(format!("正在向 {printer_name} 发送打印任务…"));
        self.set_status(
            format!("正在以 {dpi} DPI 渲染并打印 {page_count} 页（{copies} 份）到 {printer_name}…"),
            ToastKind::Info,
        );

        let tx = self.bg_tx.clone();
        let ctx_clone = ctx.clone();

        std::thread::spawn(move || {
            let title = format!("轻印画布 - {}页", page_count);
            let res = print_pages_native(
                &printer_name,
                &title,
                &paper,
                &pages,
                &assets,
                dpi,
                copies,
                color_override,
                devmode.as_deref(),
            )
            .map(|_| {
                format!(
                    "打印任务已发送至「{printer_name}」（{page_count} 页 · {copies} 份 · {dpi} DPI · 零水印）"
                )
            });
            let _ = tx.send(BgResult::PrintFinished(res));
            ctx_clone.request_repaint();
        });
    }

    fn start_export_pdf(&mut self, ctx: &Context) {
        let pages = self.collect_target_pages();
        if pages.is_empty() || pages.iter().all(|p| p.items.is_empty()) {
            self.set_status("画布为空，请先导入票据后再导出 PDF。", ToastKind::Error);
            return;
        }

        let default_name = format!(
            "轻印排版_{}_{}页.pdf",
            self.doc.paper.preset.short_name(),
            pages.len()
        );
        let Some(save_path) = rfd::FileDialog::new()
            .set_title("导出纯净零水印 PDF")
            .set_file_name(&default_name)
            .add_filter("PDF 文档", &["pdf"])
            .save_file()
        else {
            return;
        };

        self.save_preferences();

        let paper = self.doc.paper.clone();
        let assets = self.assets.clone();
        let dpi = self.print_opts.dpi;
        let color_override = self.print_opts.global_color_override;
        let lossless = self.pdf_lossless;

        self.busy_label = Some("正在生成无水印高清 PDF…".to_string());
        self.set_status("正在生成纯净零水印高清 PDF…", ToastKind::Info);

        let tx = self.bg_tx.clone();
        let ctx_clone = ctx.clone();

        std::thread::spawn(move || {
            let res = export_pages_to_pdf(
                &save_path,
                &paper,
                &pages,
                &assets,
                dpi,
                color_override,
                lossless,
            )
            .map(|_| format!("已导出无水印 PDF：{}", save_path.display()));
            let _ = tx.send(BgResult::ExportFinished(res));
            ctx_clone.request_repaint();
        });
    }

    fn start_export_png(&mut self, ctx: &Context) {
        let page = self.doc.current_page().clone();
        if page.items.is_empty() {
            self.set_status("当前页为空，请先导入票据。", ToastKind::Error);
            return;
        }
        let default_name = format!(
            "轻印排版_{}_第{}页.png",
            self.doc.paper.preset.short_name(),
            self.doc.active_page + 1
        );
        let Some(save_path) = rfd::FileDialog::new()
            .set_title("导出当前页为高清 PNG 图片")
            .set_file_name(&default_name)
            .add_filter("PNG 图片", &["png"])
            .save_file()
        else {
            return;
        };

        let paper = self.doc.paper.clone();
        let assets = self.assets.clone();
        let dpi = self.print_opts.dpi;
        let color_override = self.print_opts.global_color_override;

        self.busy_label = Some("正在导出高清 PNG…".to_string());
        let tx = self.bg_tx.clone();
        let ctx_clone = ctx.clone();

        std::thread::spawn(move || {
            let res = export_single_page_to_png(
                &save_path,
                &paper,
                &page,
                &assets,
                dpi,
                color_override,
            )
            .map(|_| format!("已导出高清 PNG：{}", save_path.display()));
            let _ = tx.send(BgResult::ExportFinished(res));
            ctx_clone.request_repaint();
        });
    }

    fn collect_target_pages(&self) -> Vec<crate::model::CanvasPage> {
        match self.print_opts.range {
            PrintRange::AllPages => self.doc.pages.clone(),
            PrintRange::CurrentPage => vec![self.doc.current_page().clone()],
        }
    }

    fn poll_background_results(&mut self) {
        while let Ok(msg) = self.bg_rx.try_recv() {
            match msg {
                BgResult::PrintersLoaded(list) => {
                    self.printers = list;
                    if self.print_opts.printer_name.is_empty()
                        || !self
                            .printers
                            .iter()
                            .any(|p| p.name == self.print_opts.printer_name)
                    {
                        self.print_opts.printer_name = self
                            .printers
                            .iter()
                            .find(|p| p.is_default)
                            .or_else(|| self.printers.first())
                            .map(|p| p.name.clone())
                            .unwrap_or_default();
                    }
                    if !self.print_opts.printer_name.is_empty()
                        && self.assets.is_empty()
                        && self.busy_label.is_none()
                    {
                        self.set_status(
                            format!(
                                "就绪（当前打印机：{}）· 拖入 PDF/OFD/图片 或 Ctrl+V 粘贴即可排版打印",
                                self.print_opts.printer_name
                            ),
                            ToastKind::Info,
                        );
                    }
                }
                BgResult::AssetsLoaded {
                    items,
                    errors,
                    auto_trim,
                } => {
                    self.busy_label = None;
                    let count = items.len();
                    if count > 0 {
                        self.ingest_loaded_assets(items, auto_trim);
                        if errors.is_empty() {
                            self.set_status(
                                format!(
                                    "已成功导入 {count} 项素材！可在左侧点击“发票 2 合 1 / 车票 4 合 1”一键拼版。"
                                ),
                                ToastKind::Success,
                            );
                        } else {
                            self.set_status(
                                format!("已导入 {count} 项，但有部分失败：{}", errors.join("；")),
                                ToastKind::Error,
                            );
                        }
                    } else if !errors.is_empty() {
                        self.set_status(errors.join("；"), ToastKind::Error);
                    }
                }
                BgResult::PrintFinished(res) => {
                    self.busy_label = None;
                    match res {
                        Ok(ok_msg) => self.set_status(ok_msg, ToastKind::Success),
                        Err(err_msg) => self.set_status(err_msg, ToastKind::Error),
                    }
                }
                BgResult::ExportFinished(res) => {
                    self.busy_label = None;
                    match res {
                        Ok(ok_msg) => self.set_status(ok_msg, ToastKind::Success),
                        Err(err_msg) => self.set_status(err_msg, ToastKind::Error),
                    }
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &Context) {
        // 如果当前焦点在文本/数字输入框中，不抢占方向键和 Delete 等输入
        if ctx.wants_keyboard_input() {
            return;
        }

        let ctrl = Modifiers::CTRL;
        let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;

        if ctx.input_mut(|i| i.consume_key(ctrl, Key::O)) {
            self.open_files_dialog(ctx);
        } else if ctx.input_mut(|i| i.consume_key(ctrl, Key::V)) {
            self.paste_from_clipboard();
        } else if ctx.input_mut(|i| i.consume_key(ctrl, Key::P)) {
            self.start_native_print(ctx);
        } else if ctx.input_mut(|i| i.consume_key(ctrl, Key::E)) {
            self.start_export_pdf(ctx);
        } else if ctx.input_mut(|i| i.consume_key(ctrl_shift, Key::Z))
            || ctx.input_mut(|i| i.consume_key(ctrl, Key::Y))
        {
            self.redo();
        } else if ctx.input_mut(|i| i.consume_key(ctrl, Key::Z)) {
            self.undo();
        } else if ctx.input_mut(|i| i.consume_key(ctrl, Key::D)) {
            self.duplicate_selected_items();
        } else if ctx.input_mut(|i| i.consume_key(ctrl, Key::A)) {
            let ids: Vec<u64> = self.doc.current_page().items.iter().map(|i| i.id).collect();
            self.doc.selected_ids = ids;
        } else if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete))
            || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace))
        {
            self.delete_selected_items();
        } else if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::R)) {
            if !self.doc.selected_ids.is_empty() {
                self.record_undo();
                let sel = self.doc.selected_ids.clone();
                for it in &mut self.doc.current_page_mut().items {
                    if sel.contains(&it.id) {
                        it.rotate_cw_90();
                    }
                }
            }
        } else if ctx.input_mut(|i| i.consume_key(ctrl, Key::Num0)) {
            self.canvas.request_fit_view();
        }

        // 方向键毫米微调（默认 1.0mm，按住 Shift 精确 0.2mm）
        let shift = ctx.input(|i| i.modifiers.shift);
        let step = if shift { 0.2 } else { 1.0 };
        let mut nudge = Vec2::ZERO;
        if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
            nudge.x -= step;
        }
        if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
            nudge.x += step;
        }
        if ctx.input(|i| i.key_pressed(Key::ArrowUp)) {
            nudge.y -= step;
        }
        if ctx.input(|i| i.key_pressed(Key::ArrowDown)) {
            nudge.y += step;
        }
        if nudge != Vec2::ZERO && !self.doc.selected_ids.is_empty() {
            self.record_undo();
            let sel = self.doc.selected_ids.clone();
            for it in &mut self.doc.current_page_mut().items {
                if sel.contains(&it.id) {
                    it.x_mm += nudge.x;
                    it.y_mm += nudge.y;
                }
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.enqueue_import_files(ctx, dropped);
        }

        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if hovering {
            let screen_rect = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drop_overlay"),
            ));
            painter.rect_filled(
                screen_rect,
                0.0,
                Color32::from_rgba_unmultiplied(37, 99, 235, 38),
            );
            let card = egui::Rect::from_center_size(screen_rect.center(), Vec2::new(420.0, 120.0));
            painter.rect_filled(card, 12.0, Color32::WHITE);
            painter.rect_stroke(
                card,
                12.0,
                Stroke::new(2.0_f32, Color32::from_rgb(37, 99, 235)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                card.center() - Vec2::new(0.0, 12.0),
                egui::Align2::CENTER_CENTER,
                "松开鼠标立即导入到轻印画布",
                FontId::proportional(18.0),
                Color32::from_rgb(30, 64, 175),
            );
            painter.text(
                card.center() + Vec2::new(0.0, 18.0),
                egui::Align2::CENTER_CENTER,
                "支持 PDF / OFD 电子发票 / PNG / JPG / WebP 批量拖入",
                FontId::proportional(12.5),
                Color32::from_rgb(71, 85, 105),
            );
        }
    }

    fn handle_canvas_context_action(&mut self, action: CanvasContextAction) {
        match action {
            CanvasContextAction::AutoTrim(id) => self.auto_trim_item(id),
            CanvasContextAction::RotateCw(id) => {
                self.record_undo();
                if let Some(it) = self
                    .doc
                    .current_page_mut()
                    .items
                    .iter_mut()
                    .find(|x| x.id == id)
                {
                    it.rotate_cw_90();
                }
            }
            CanvasContextAction::RotateCcw(id) => {
                self.record_undo();
                if let Some(it) = self
                    .doc
                    .current_page_mut()
                    .items
                    .iter_mut()
                    .find(|x| x.id == id)
                {
                    it.rotate_ccw_90();
                }
            }
            CanvasContextAction::CenterBoth(id) => {
                self.record_undo();
                self.doc.select_single(id);
                apply_align_action(&mut self.doc, &self.assets, AlignAction::CenterBoth);
            }
            CanvasContextAction::FitPrintable(id) => {
                self.record_undo();
                self.doc.select_single(id);
                apply_align_action(&mut self.doc, &self.assets, AlignAction::FitPrintable);
            }
            CanvasContextAction::Duplicate(id) => {
                self.doc.select_single(id);
                self.duplicate_selected_items();
            }
            CanvasContextAction::DuplicateToNextEmptyCell(id) => {
                self.record_undo();
                if let Some((_, cell)) =
                    duplicate_item_to_next_empty_cell(&mut self.doc, &self.assets, id)
                {
                    if let Some((r, c)) = cell {
                        self.set_status(
                            format!("已复制票据并自动放入 第{}行 第{}列 区域", r + 1, c + 1),
                            ToastKind::Success,
                        );
                    } else {
                        self.set_status("当前页空区域已满，已在附近复制了一份票据", ToastKind::Info);
                    }
                }
            }
            CanvasContextAction::SnapToNextEmptyCell(id) => {
                if let Some((r, c)) =
                    find_next_empty_cell(&self.doc.paper, self.doc.current_page(), id)
                {
                    self.record_undo();
                    snap_item_to_grid_cell(&mut self.doc, &self.assets, id, r, c, true);
                    self.set_status(
                        format!(
                            "已将票据一键放入 第{}行 第{}列 区域（自动跟随已有尺寸与区域边距）",
                            r + 1,
                            c + 1
                        ),
                        ToastKind::Success,
                    );
                } else {
                    self.set_status("当前页拼版区域均已被占用，可通过「选区域」指定替换或新建一页", ToastKind::Info);
                }
            }
            CanvasContextAction::SnapToCurrentCell(id) => {
                if let Some(it) = self
                    .doc
                    .current_page()
                    .items
                    .iter()
                    .find(|x| x.id == id)
                    .cloned()
                {
                    let (r, c) = cell_index_for_point(
                        &self.doc.paper,
                        self.doc.current_page(),
                        it.x_mm + it.w_mm * 0.5,
                        it.y_mm + it.h_mm * 0.5,
                    );
                    self.record_undo();
                    snap_item_to_grid_cell(&mut self.doc, &self.assets, id, r, c, true);
                    self.set_status(
                        format!("已将票据贴合对齐到 第{}行 第{}列 区域安全边距", r + 1, c + 1),
                        ToastKind::Success,
                    );
                }
            }
            CanvasContextAction::SnapToGridCell(id, r, c) => {
                self.record_undo();
                snap_item_to_grid_cell(&mut self.doc, &self.assets, id, r, c, true);
                self.set_status(
                    format!(
                        "已将票据快速定位到 第{}行 第{}列 区域（已匹配尺寸与边距）",
                        r + 1,
                        c + 1
                    ),
                    ToastKind::Success,
                );
            }
            CanvasContextAction::MatchExistingSize(id) => {
                self.record_undo();
                if let Some((w, h)) =
                    match_item_to_existing_size(&mut self.doc, &self.assets, id)
                {
                    self.set_status(
                        format!("已同步为画布中已有票据尺寸：{:.1} × {:.1} mm", w, h),
                        ToastKind::Success,
                    );
                }
            }
            CanvasContextAction::Tile2Up(id) => {
                self.record_undo();
                self.doc.select_single(id);
                tile_selected_item(&mut self.doc, &self.assets, 2, 1);
                self.set_status("已将选中票据上下平铺为 2 份", ToastKind::Success);
            }
            CanvasContextAction::Tile4Up(id) => {
                self.record_undo();
                self.doc.select_single(id);
                tile_selected_item(&mut self.doc, &self.assets, 2, 2);
                self.set_status("已将选中票据平铺为 2×2 共 4 份", ToastKind::Success);
            }
            CanvasContextAction::BringToFront(id) => {
                self.record_undo();
                let items = &mut self.doc.current_page_mut().items;
                if let Some(pos) = items.iter().position(|x| x.id == id) {
                    let it = items.remove(pos);
                    items.push(it);
                }
            }
            CanvasContextAction::SendToBack(id) => {
                self.record_undo();
                let items = &mut self.doc.current_page_mut().items;
                if let Some(pos) = items.iter().position(|x| x.id == id) {
                    let it = items.remove(pos);
                    items.insert(0, it);
                }
            }
            CanvasContextAction::Delete(id) => {
                self.doc.select_single(id);
                self.delete_selected_items();
            }
        }
    }

    fn reload_asset_with_engine(&mut self, ctx: &Context, asset_id: u64, new_engine: PdfEngine) {
        let Some(asset) = self.assets.get(&asset_id) else {
            return;
        };
        let Some(path) = asset.source_path.clone() else {
            return;
        };
        let page_index = asset.source_page_index;
        self.pdf_engine = new_engine;
        let dpi = self.pdf_import_dpi;
        match load_file_assets(&path, new_engine, dpi) {
            Ok(mut pages) => {
                if page_index < pages.len() {
                    let data = pages.swap_remove(page_index);
                    let preview = make_preview_image(&data.rgba_original, 1400);
                    let (w, h) = data.rgba_original.dimensions();
                    if let Some(target) = self.assets.get_mut(&asset_id) {
                        target.natural_width_px = w;
                        target.natural_height_px = h;
                        target.rgba_original = Arc::new(data.rgba_original);
                        target.rgba_preview = Arc::new(preview);
                    }
                    // 清空纹理缓存以立即显示新引擎渲染效果
                    self.canvas.prune_unused_textures(&[]);
                    ctx.request_repaint();
                    self.set_status(
                        format!("已使用「{}」重新渲染该票据", new_engine.label()),
                        ToastKind::Success,
                    );
                }
            }
            Err(e) => self.set_status(e, ToastKind::Error),
        }
    }

    fn draw_top_toolbar(&mut self, ctx: &Context) {
        egui::TopBottomPanel::top("top_toolbar")
            .frame(
                Frame::default()
                    .fill(Color32::WHITE)
                    .inner_margin(Margin::symmetric(12, 7))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(226, 232, 240))),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(7.0, 4.0);

                    // 品牌与折叠按钮
                    if ui
                        .button(if self.show_left_panel { "≡" } else { "☰" })
                        .on_hover_text("展开/收起左侧模板与页面栏")
                        .clicked()
                    {
                        self.show_left_panel = !self.show_left_panel;
                    }

                    ui.label(
                        RichText::new("轻印画布")
                            .strong()
                            .size(16.0)
                            .color(Color32::from_rgb(15, 23, 42)),
                    );
                    ui.label(
                        RichText::new("零水印")
                            .size(11.0)
                            .color(Color32::from_rgb(5, 150, 105)),
                    );

                    ui.separator();

                    if ui
                        .button("📂 导入票据")
                        .on_hover_text("导入 PDF / OFD 电子发票 / 图片 (Ctrl+O)")
                        .clicked()
                    {
                        self.open_files_dialog(ctx);
                    }
                    if ui
                        .button("📋 粘贴截图")
                        .on_hover_text("将剪贴板里的截图直接贴到画布 (Ctrl+V)")
                        .clicked()
                    {
                        self.paste_from_clipboard();
                    }

                    ui.separator();

                    let can_undo = !self.undo_stack.is_empty();
                    let can_redo = !self.redo_stack.is_empty();
                    if ui
                        .add_enabled(can_undo, egui::Button::new("↩"))
                        .on_hover_text("撤销 (Ctrl+Z)")
                        .clicked()
                    {
                        self.undo();
                    }
                    if ui
                        .add_enabled(can_redo, egui::Button::new("↪"))
                        .on_hover_text("重做 (Ctrl+Y)")
                        .clicked()
                    {
                        self.redo();
                    }

                    ui.separator();

                    // 纸张规格快捷选择
                    let old_preset = self.doc.paper.preset;
                    egui::ComboBox::from_id_salt("toolbar_paper_preset")
                        .width(155.0)
                        .selected_text(self.doc.paper.preset.label())
                        .show_ui(ui, |ui| {
                            for &preset in PaperPreset::ALL {
                                ui.selectable_value(
                                    &mut self.doc.paper.preset,
                                    preset,
                                    preset.label(),
                                );
                            }
                        });
                    if self.doc.paper.preset != old_preset {
                        if self.doc.paper.preset == PaperPreset::Invoice210x140 {
                            self.doc.paper.orientation = Orientation::Landscape;
                        }
                        self.canvas.request_fit_view();
                        self.save_preferences();
                    }

                    let orient_label = match self.doc.paper.orientation {
                        Orientation::Portrait => "竖版 (纵向)",
                        Orientation::Landscape => "横版 (横向)",
                    };
                    if ui
                        .button(orient_label)
                        .on_hover_text("一键切换纸张纵向 / 横向")
                        .clicked()
                    {
                        self.record_undo();
                        self.doc.paper.orientation = match self.doc.paper.orientation {
                            Orientation::Portrait => Orientation::Landscape,
                            Orientation::Landscape => Orientation::Portrait,
                        };
                        self.canvas.request_fit_view();
                        self.save_preferences();
                    }

                    ui.separator();

                    // 画布缩放工具
                    if ui.button("−").on_hover_text("缩小画布").clicked() {
                        self.canvas.zoom_by(1.0 / 1.18);
                    }
                    if ui
                        .button(format!("{}%", self.canvas.zoom_percent()))
                        .on_hover_text("点击重置为 100% 实际屏幕比例")
                        .clicked()
                    {
                        self.canvas.set_actual_100_percent(ctx.pixels_per_point());
                    }
                    if ui.button("＋").on_hover_text("放大画布").clicked() {
                        self.canvas.zoom_by(1.18);
                    }
                    if ui
                        .button("适配")
                        .on_hover_text("纸张自适应窗口大小 (Ctrl+0)")
                        .clicked()
                    {
                        self.canvas.request_fit_view();
                    }

                    // 右侧对齐：导出 PDF 与 立即打印
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let busy = self.busy_label.is_some();
                        let print_btn = egui::Button::new(
                            RichText::new("立即打印 (Ctrl+P)")
                                .color(Color32::WHITE)
                                .strong(),
                        )
                        .fill(Color32::from_rgb(37, 99, 235))
                        .min_size(Vec2::new(118.0, 28.0));

                        if ui
                            .add_enabled(!busy, print_btn)
                            .on_hover_text("直接调用 Windows 原生打印，零水印、零弹窗 (Ctrl+P)")
                            .clicked()
                        {
                            self.start_native_print(ctx);
                        }

                        let pdf_btn = egui::Button::new("📄 导出无水印 PDF")
                            .min_size(Vec2::new(118.0, 28.0));
                        if ui
                            .add_enabled(!busy, pdf_btn)
                            .on_hover_text("保存高清纯净 PDF 文件，绝无任何水印 (Ctrl+E)")
                            .clicked()
                        {
                            self.start_export_pdf(ctx);
                        }
                    });
                });
            });
    }

    fn draw_left_panel(&mut self, ctx: &Context) {
        if !self.show_left_panel {
            return;
        }
        egui::SidePanel::left("left_panel")
            .resizable(true)
            .default_width(254.0)
            .min_width(228.0)
            .max_width(330.0)
            .frame(
                Frame::default()
                    .fill(Color32::from_rgb(248, 250, 252))
                    .inner_margin(Margin::same(10))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(226, 232, 240))),
            )
            .show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    // 一键拼版模板
                    section_heading(ui, "一键票据拼版（自动分页）");
                    ui.add_space(4.0);

                    let mut clicked_preset: Option<LayoutPreset> = None;

                    ui.label(
                        RichText::new("常用报销 / 车票拼版")
                            .size(11.0)
                            .color(Color32::from_rgb(100, 116, 139)),
                    );
                    let half_w = ((ui.available_width() - 6.0) * 0.5).max(80.0);
                    let grid_pairs: &[(LayoutPreset, &str)] = &[
                        (LayoutPreset::InvoiceTwoUpVertical, "2合1 上下两张"),
                        (LayoutPreset::ThreeRowsVertical, "3合1 三联竖排"),
                        (LayoutPreset::TicketsFourUpGrid, "4合1 2×2四宫格"),
                        (LayoutPreset::FourRowsVertical, "4×1 四联竖排"),
                        (LayoutPreset::SixUpGrid3x2, "6合1 3×2六宫格"),
                        (LayoutPreset::EightUpGrid4x2, "8合1 4×2八宫格"),
                        (LayoutPreset::GridThreeByThree, "9合1 九宫格"),
                        (LayoutPreset::GridFourByThree, "12合1 4×3拼版"),
                        (LayoutPreset::TwoColsSideBySide, "1×2 左右双栏"),
                        (LayoutPreset::ThreeColsSideBySide, "1×3 横版三栏"),
                        (LayoutPreset::LandscapeSixGrid2x3, "2×3 横版六宫格"),
                        (LayoutPreset::SingleFitCenter, "单张满页居中"),
                    ];

                    for row_pair in grid_pairs.chunks(2) {
                        ui.horizontal(|ui| {
                            for &(preset, title) in row_pair {
                                let btn = egui::Button::new(RichText::new(title).size(11.5))
                                    .min_size(Vec2::new(half_w, 26.0));
                                if ui.add(btn).on_hover_text(preset.description()).clicked() {
                                    clicked_preset = Some(preset);
                                }
                            }
                        });
                    }

                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("财务装订 / 国标原寸")
                            .size(11.0)
                            .color(Color32::from_rgb(100, 116, 139)),
                    );
                    let special_presets = [
                        (
                            LayoutPreset::InvoiceBindingLeftTwoUp,
                            "[装订] 左留白25mm + 发票2合1",
                        ),
                        (
                            LayoutPreset::TrainTicketsRealSize,
                            "[原寸] 火车票实寸排满 (86×54mm)",
                        ),
                        (
                            LayoutPreset::IdCardFrontBack,
                            "[原寸] 身份证正反面 (85.6×54mm)",
                        ),
                    ];
                    for (preset, title) in special_presets {
                        let btn = egui::Button::new(RichText::new(title).size(11.5))
                            .min_size(Vec2::new(ui.available_width(), 26.0));
                        if ui.add(btn).on_hover_text(preset.description()).clicked() {
                            clicked_preset = Some(preset);
                        }
                    }

                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("自定义行列网格")
                            .size(11.0)
                            .color(Color32::from_rgb(100, 116, 139)),
                    );
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut self.custom_grid_rows)
                                .range(1..=8)
                                .speed(0.1)
                                .suffix("行"),
                        );
                        ui.label("×");
                        ui.add(
                            egui::DragValue::new(&mut self.custom_grid_cols)
                                .range(1..=6)
                                .speed(0.1)
                                .suffix("列"),
                        );
                        ui.add(
                            egui::DragValue::new(&mut self.custom_grid_gap_mm)
                                .range(0..=25)
                                .speed(0.2)
                                .suffix("mm"),
                        )
                        .on_hover_text("相邻票据间距（毫米）");
                    });
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!(
                                    "应用 {}×{} 自定义拼版（每页 {} 张）",
                                    self.custom_grid_rows,
                                    self.custom_grid_cols,
                                    (self.custom_grid_rows as u16) * (self.custom_grid_cols as u16)
                                ))
                                .size(11.5),
                            )
                            .min_size(Vec2::new(ui.available_width(), 26.0)),
                        )
                        .clicked()
                    {
                        clicked_preset = Some(LayoutPreset::CustomGrid {
                            rows: self.custom_grid_rows,
                            cols: self.custom_grid_cols,
                            gap_mm: self.custom_grid_gap_mm,
                        });
                    }

                    if let Some(preset) = clicked_preset {
                        self.record_undo();
                        apply_layout_preset(&mut self.doc, &self.assets, preset);
                        self.canvas.request_fit_view();
                        self.set_status(
                            format!(
                                "已套用「{}」（共 {} 页）",
                                preset.label(),
                                self.doc.pages.len()
                            ),
                            ToastKind::Success,
                        );
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);

                    // 页面管理
                    ui.horizontal(|ui| {
                        section_heading(ui, &format!("画布页面 ({})", self.doc.pages.len()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("＋ 新页").clicked() {
                                self.record_undo();
                                self.doc.add_blank_page();
                                self.set_status(
                                    format!("已新建第 {} 页", self.doc.pages.len()),
                                    ToastKind::Info,
                                );
                            }
                        });
                    });
                    ui.add_space(4.0);

                    let mut switch_to = None;
                    for (idx, page) in self.doc.pages.iter().enumerate() {
                        let selected = idx == self.doc.active_page;
                        let label = format!("第 {} 页   ({} 张票据)", idx + 1, page.items.len());
                        if ui.selectable_label(selected, label).clicked() {
                            switch_to = Some(idx);
                        }
                    }
                    if let Some(idx) = switch_to {
                        self.doc.active_page = idx;
                        self.doc.selected_ids.clear();
                    }

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.small_button("删除当前页").clicked() {
                            self.record_undo();
                            self.doc.remove_active_page();
                            self.set_status("已删除/清空当前页", ToastKind::Info);
                        }
                        if ui.small_button("清空全部").clicked() {
                            self.record_undo();
                            let paper = self.doc.paper.clone();
                            self.doc = DocumentState::default();
                            self.doc.paper = paper;
                            self.set_status("已清空画布", ToastKind::Info);
                        }
                    });

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);

                    // 已导入素材库
                    section_heading(ui, &format!("已导入素材 ({})", self.assets.len()));
                    ui.add_space(4.0);

                    if self.assets.is_empty() {
                        ui.label(
                            RichText::new("尚未导入素材。\n支持直接拖入 PDF / OFD / 图片。")
                                .size(11.5)
                                .color(Color32::from_rgb(100, 116, 139)),
                        );
                    } else {
                        let mut asset_ids: Vec<u64> = self.assets.keys().copied().collect();
                        asset_ids.sort_unstable();
                        let mut add_id = None;
                        let mut remove_id = None;
                        for aid in asset_ids {
                            if let Some(a) = self.assets.get(&aid) {
                                ui.horizontal(|ui| {
                                    let short = truncate_display(&a.name, 16);
                                    ui.label(RichText::new(short).size(12.0))
                                        .on_hover_text(format!(
                                            "{}\n分辨率：{}×{} px",
                                            a.name, a.natural_width_px, a.natural_height_px
                                        ));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .small_button("×")
                                            .on_hover_text("从素材库移除并释放内存")
                                            .clicked()
                                        {
                                            remove_id = Some(aid);
                                        }
                                        if ui
                                            .small_button("＋")
                                            .on_hover_text("在当前画布页再放置一份")
                                            .clicked()
                                        {
                                            add_id = Some(aid);
                                        }
                                    });
                                });
                            }
                        }
                        if let Some(aid) = add_id {
                            self.place_existing_asset_on_current_page(aid);
                        }
                        if let Some(aid) = remove_id {
                            self.record_undo();
                            self.assets.remove(&aid);
                            for p in &mut self.doc.pages {
                                p.items.retain(|it| it.asset_id != aid);
                            }
                            self.doc.selected_ids.clear();
                            let active_ids: Vec<u64> = self.assets.keys().copied().collect();
                            self.canvas.prune_unused_textures(&active_ids);
                        }
                    }

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(6.0);
                    if ui
                        .small_button("📏 插入 1:1 物理尺寸校准标尺")
                        .on_hover_text("插入一张 180×100mm 精确刻度图，打印后可用直尺检查真实 1:1 比例")
                        .clicked()
                    {
                        self.insert_calibration_ruler();
                    }
                });
            });
    }

    fn draw_right_panel(&mut self, ctx: &Context) {
        egui::SidePanel::right("right_panel")
            .resizable(true)
            .default_width(278.0)
            .min_width(250.0)
            .max_width(360.0)
            .frame(
                Frame::default()
                    .fill(Color32::from_rgb(248, 250, 252))
                    .inner_margin(Margin::same(10))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(226, 232, 240))),
            )
            .show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    self.draw_selected_item_card(ctx, ui);
                    ui.add_space(8.0);
                    self.draw_paper_settings_card(ui);
                    ui.add_space(8.0);
                    self.draw_print_export_card(ctx, ui);
                });
            });
    }

    fn draw_selected_item_card(&mut self, ctx: &Context, ui: &mut Ui) {
        card_frame(ui, |ui| {
            section_heading(ui, "选中票据调整");
            ui.add_space(4.0);

            let Some(sel_id) = self.doc.primary_selected_id() else {
                ui.label(
                    RichText::new("点击画布中的票据，即可精确微调毫米尺寸、去白边、旋转、裁剪或黑白省墨。")
                        .size(11.5)
                        .color(Color32::from_rgb(100, 116, 139)),
                );
                return;
            };

            let Some(item_copy) = self.doc.find_selected_item().cloned() else {
                return;
            };
            let asset_opt = self.assets.get(&item_copy.asset_id).cloned();
            let eff_aspect = asset_opt
                .as_ref()
                .map(|a| a.effective_aspect(&item_copy.adjust, item_copy.rotation_quarter))
                .unwrap_or_else(|| (item_copy.w_mm / item_copy.h_mm.max(1.0)).max(0.05));

            ui.label(
                RichText::new(truncate_display(&item_copy.label, 28))
                    .size(12.0)
                    .color(Color32::from_rgb(30, 64, 175)),
            );
            ui.add_space(4.0);

            // 快捷操作行 1：去白边 & 旋转
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("去白边")
                    .on_hover_text("自动识别并裁掉票据四周多余空白")
                    .clicked()
                {
                    self.auto_trim_item(sel_id);
                }
                if ui.button("左转90°").clicked() {
                    self.record_undo();
                    if let Some(it) = self.doc.find_selected_item_mut() {
                        it.rotate_ccw_90();
                    }
                }
                if ui.button("右转90°").on_hover_text("快捷键 R").clicked() {
                    self.record_undo();
                    if let Some(it) = self.doc.find_selected_item_mut() {
                        it.rotate_cw_90();
                    }
                }
                if ui.button("复制").on_hover_text("快捷键 Ctrl+D").clicked() {
                    self.duplicate_selected_items();
                }
            });

            // 快捷操作行 2：居中 & 铺满 & 边缘贴齐
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("居中").clicked() {
                    self.record_undo();
                    apply_align_action(&mut self.doc, &self.assets, AlignAction::CenterBoth);
                }
                if ui.small_button("水平中").clicked() {
                    self.record_undo();
                    apply_align_action(&mut self.doc, &self.assets, AlignAction::CenterH);
                }
                if ui.small_button("垂直中").clicked() {
                    self.record_undo();
                    apply_align_action(&mut self.doc, &self.assets, AlignAction::CenterV);
                }
                if ui.small_button("适配满页").clicked() {
                    self.record_undo();
                    apply_align_action(&mut self.doc, &self.assets, AlignAction::FitPrintable);
                }
                if ui.small_button("满页宽").clicked() {
                    self.record_undo();
                    apply_align_action(&mut self.doc, &self.assets, AlignAction::FitWidth);
                }
                if ui.small_button("满页高").clicked() {
                    self.record_undo();
                    apply_align_action(&mut self.doc, &self.assets, AlignAction::FitHeight);
                }
                if ui.small_button("贴左").on_hover_text("贴齐左安全边距").clicked() {
                    self.record_undo();
                    apply_align_action(&mut self.doc, &self.assets, AlignAction::AlignLeft);
                }
                if ui.small_button("贴右").on_hover_text("贴齐右安全边距").clicked() {
                    self.record_undo();
                    apply_align_action(&mut self.doc, &self.assets, AlignAction::AlignRight);
                }
                if ui.small_button("贴顶").on_hover_text("贴齐上安全边距").clicked() {
                    self.record_undo();
                    apply_align_action(&mut self.doc, &self.assets, AlignAction::AlignTop);
                }
                if ui.small_button("贴底").on_hover_text("贴齐下安全边距").clicked() {
                    self.record_undo();
                    apply_align_action(&mut self.doc, &self.assets, AlignAction::AlignBottom);
                }
            });

            ui.add_space(4.0);

            // 精确毫米坐标与尺寸
            let mut x_mm = item_copy.x_mm;
            let mut y_mm = item_copy.y_mm;
            let mut w_mm = item_copy.w_mm;
            let mut h_mm = item_copy.h_mm;
            let mut lock_aspect = item_copy.lock_aspect;
            let mut changed_pos = false;
            let mut changed_w = false;
            let mut changed_h = false;

            egui::Grid::new("item_geom_grid")
                .num_columns(4)
                .spacing([6.0, 4.0])
                .show(ui, |ui| {
                    ui.label("X (mm)");
                    if ui
                        .add(egui::DragValue::new(&mut x_mm).speed(0.5).fixed_decimals(1))
                        .changed()
                    {
                        changed_pos = true;
                    }
                    ui.label("Y (mm)");
                    if ui
                        .add(egui::DragValue::new(&mut y_mm).speed(0.5).fixed_decimals(1))
                        .changed()
                    {
                        changed_pos = true;
                    }
                    ui.end_row();

                    ui.label("宽 (mm)");
                    if ui
                        .add(
                            egui::DragValue::new(&mut w_mm)
                                .range(8.0..=1000.0)
                                .speed(0.5)
                                .fixed_decimals(1),
                        )
                        .changed()
                    {
                        changed_w = true;
                    }
                    ui.label("高 (mm)");
                    if ui
                        .add(
                            egui::DragValue::new(&mut h_mm)
                                .range(8.0..=1000.0)
                                .speed(0.5)
                                .fixed_decimals(1),
                        )
                        .changed()
                    {
                        changed_h = true;
                    }
                    ui.end_row();
                });

            ui.horizontal(|ui| {
                if ui.checkbox(&mut lock_aspect, "锁定等比").changed() {
                    if let Some(it) = self.doc.find_selected_item_mut() {
                        it.lock_aspect = lock_aspect;
                    }
                }
                if ui.small_button("平铺 2 份").clicked() {
                    self.record_undo();
                    tile_selected_item(&mut self.doc, &self.assets, 2, 1);
                }
                if ui.small_button("平铺 4 份").clicked() {
                    self.record_undo();
                    tile_selected_item(&mut self.doc, &self.assets, 2, 2);
                }
            });

            if changed_pos || changed_w || changed_h {
                if let Some(it) = self.doc.find_selected_item_mut() {
                    it.x_mm = x_mm;
                    it.y_mm = y_mm;
                    if changed_w {
                        it.w_mm = w_mm.max(8.0);
                        if it.lock_aspect {
                            it.h_mm = (it.w_mm / eff_aspect).max(8.0);
                        }
                    } else if changed_h {
                        it.h_mm = h_mm.max(8.0);
                        if it.lock_aspect {
                            it.w_mm = (it.h_mm * eff_aspect).max(8.0);
                        }
                    }
                }
            }

            // 常见国标票据真实尺寸一键套用
            ui.horizontal(|ui| {
                ui.label("标准尺寸:");
                egui::ComboBox::from_id_salt("ticket_size_preset")
                    .width(155.0)
                    .selected_text("选择国标票据尺寸…")
                    .show_ui(ui, |ui| {
                        for &preset in TicketSizePreset::ALL {
                            if ui.selectable_label(false, preset.label()).clicked() {
                                self.record_undo();
                                apply_ticket_size_preset(&mut self.doc, &self.assets, preset);
                                self.set_status(
                                    format!("已套用「{}」", preset.label()),
                                    ToastKind::Success,
                                );
                            }
                        }
                    });
            });

            ui.add_space(4.0);
            ui.separator();

            // 色彩与省墨增强 + 自由旋转角度同步显示
            let mut adjust = item_copy.adjust;
            let mut fine_angle = item_copy.fine_angle_deg;
            let mut tone_changed = false;
            let mut angle_changed = false;

            ui.horizontal(|ui| {
                ui.label("旋转角度:");
                if ui
                    .add(
                        egui::DragValue::new(&mut fine_angle)
                            .range(-180.0..=180.0)
                            .speed(0.5)
                            .suffix("°")
                            .fixed_decimals(1),
                    )
                    .on_hover_text("也可以直接拖动蓝色边框上的蓝色旋转圆钮自由旋转")
                    .changed()
                {
                    angle_changed = true;
                }
                if fine_angle.abs() > 0.05 && ui.small_button("归零").clicked() {
                    fine_angle = 0.0;
                    angle_changed = true;
                }
            });

            ui.horizontal(|ui| {
                ui.label("色彩模式:");
                egui::ComboBox::from_id_salt("item_color_mode")
                    .width(150.0)
                    .selected_text(adjust.color_mode.label())
                    .show_ui(ui, |ui| {
                        for mode in [
                            ColorMode::Original,
                            ColorMode::Grayscale,
                            ColorMode::HighContrastBw,
                        ] {
                            if ui
                                .selectable_value(&mut adjust.color_mode, mode, mode.label())
                                .changed()
                            {
                                tone_changed = true;
                            }
                        }
                    });
            });

            ui.horizontal(|ui| {
                ui.label("对比度:");
                if ui
                    .add(egui::Slider::new(&mut adjust.contrast, 0.5..=2.2).fixed_decimals(2))
                    .changed()
                {
                    tone_changed = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label("亮度:");
                if ui
                    .add(egui::Slider::new(&mut adjust.brightness, -0.4..=0.4).fixed_decimals(2))
                    .changed()
                {
                    tone_changed = true;
                }
            });

            ui.horizontal(|ui| {
                if ui.small_button("应用色调到全部票据").clicked() {
                    self.record_undo();
                    let mode = adjust.color_mode;
                    let b = adjust.brightness;
                    let c = adjust.contrast;
                    for p in &mut self.doc.pages {
                        for it in &mut p.items {
                            it.adjust.color_mode = mode;
                            it.adjust.brightness = b;
                            it.adjust.contrast = c;
                        }
                    }
                    self.set_status("已将当前色彩/省墨设置应用到所有票据", ToastKind::Success);
                }
                if !adjust.is_identity_tone() && ui.small_button("重置色调").clicked() {
                    adjust.color_mode = ColorMode::Original;
                    adjust.brightness = 0.0;
                    adjust.contrast = 1.0;
                    tone_changed = true;
                }
            });

            // 折叠区：裁剪四边与斜拍纠偏
            ui.add_space(2.0);
            if ui
                .small_button(if self.show_crop_controls {
                    "▼ 收起裁剪与斜拍纠偏"
                } else {
                    "▶ 展开裁剪四边与斜拍纠偏"
                })
                .clicked()
            {
                self.show_crop_controls = !self.show_crop_controls;
            }

            let mut crop_changed = false;
            if self.show_crop_controls {
                let mut cl_pct = adjust.crop_left * 100.0;
                let mut cr_pct = adjust.crop_right * 100.0;
                let mut ct_pct = adjust.crop_top * 100.0;
                let mut cb_pct = adjust.crop_bottom * 100.0;

                ui.horizontal(|ui| {
                    ui.label("左裁%");
                    if ui
                        .add(egui::Slider::new(&mut cl_pct, 0.0..=45.0).fixed_decimals(1))
                        .changed()
                    {
                        adjust.crop_left = cl_pct / 100.0;
                        crop_changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("右裁%");
                    if ui
                        .add(egui::Slider::new(&mut cr_pct, 0.0..=45.0).fixed_decimals(1))
                        .changed()
                    {
                        adjust.crop_right = cr_pct / 100.0;
                        crop_changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("上裁%");
                    if ui
                        .add(egui::Slider::new(&mut ct_pct, 0.0..=45.0).fixed_decimals(1))
                        .changed()
                    {
                        adjust.crop_top = ct_pct / 100.0;
                        crop_changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("下裁%");
                    if ui
                        .add(egui::Slider::new(&mut cb_pct, 0.0..=45.0).fixed_decimals(1))
                        .changed()
                    {
                        adjust.crop_bottom = cb_pct / 100.0;
                        crop_changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("角度°");
                    if ui
                        .add(egui::Slider::new(&mut fine_angle, -180.0..=180.0).fixed_decimals(1))
                        .changed()
                    {
                        angle_changed = true;
                    }
                });
                if (adjust.has_crop() || fine_angle.abs() > 0.05) && ui.small_button("还原全部裁剪与纠偏").clicked() {
                    adjust.crop_left = 0.0;
                    adjust.crop_top = 0.0;
                    adjust.crop_right = 0.0;
                    adjust.crop_bottom = 0.0;
                    fine_angle = 0.0;
                    crop_changed = true;
                    angle_changed = true;
                }
            }

            if tone_changed || crop_changed || angle_changed {
                if let Some(it) = self.doc.find_selected_item_mut() {
                    it.adjust = adjust;
                    it.fine_angle_deg = fine_angle;
                    if crop_changed && it.lock_aspect {
                        if let Some(a) = asset_opt.as_ref() {
                            let new_aspect = a.effective_aspect(&it.adjust, it.rotation_quarter);
                            it.h_mm = (it.w_mm / new_aspect).max(8.0);
                        }
                    }
                }
            }

            // 如果来源是 PDF，提供一键切换 PDF 引擎重载（应对某些红章/字体差异）
            if let Some(a) = asset_opt.as_ref() {
                let is_pdf = a
                    .source_path
                    .as_ref()
                    .and_then(|p| p.extension())
                    .and_then(|s| s.to_str())
                    .map(|s| s.eq_ignore_ascii_case("pdf"))
                    .unwrap_or(false);
                if is_pdf {
                    ui.add_space(4.0);
                    let alt_engine = match self.pdf_engine {
                        PdfEngine::WindowsNative => PdfEngine::HayroPureRust,
                        PdfEngine::HayroPureRust => PdfEngine::WindowsNative,
                    };
                    if ui
                        .small_button("🔄 印章或字体异常？换另一个 PDF 引擎重载此页")
                        .on_hover_text(format!("切换至：{}", alt_engine.label()))
                        .clicked()
                    {
                        self.reload_asset_with_engine(ctx, a.id, alt_engine);
                    }
                }
            }
        });
    }

    fn draw_paper_settings_card(&mut self, ui: &mut Ui) {
        card_frame(ui, |ui| {
            section_heading(ui, "纸张与画布参数");
            ui.add_space(4.0);

            if self.doc.paper.preset == PaperPreset::Custom {
                ui.horizontal(|ui| {
                    ui.label("宽(mm)");
                    if ui
                        .add(
                            egui::DragValue::new(&mut self.doc.paper.custom_width_mm)
                                .range(20.0..=1200.0)
                                .speed(1.0)
                                .fixed_decimals(1),
                        )
                        .changed()
                    {
                        self.canvas.request_fit_view();
                    }
                    ui.label("高(mm)");
                    if ui
                        .add(
                            egui::DragValue::new(&mut self.doc.paper.custom_height_mm)
                                .range(20.0..=1200.0)
                                .speed(1.0)
                                .fixed_decimals(1),
                        )
                        .changed()
                    {
                        self.canvas.request_fit_view();
                    }
                });
            }

            ui.horizontal(|ui| {
                ui.label("安全页边距:");
                ui.add(
                    egui::DragValue::new(&mut self.doc.paper.margin_mm)
                        .range(0.0..=40.0)
                        .speed(0.5)
                        .suffix(" mm")
                        .fixed_decimals(1),
                );
                if ui.small_button("0").on_hover_text("无边距").clicked() {
                    self.doc.paper.margin_mm = 0.0;
                }
                if ui.small_button("6").on_hover_text("推荐 6mm 激光机边距").clicked() {
                    self.doc.paper.margin_mm = 6.0;
                }
                if ui.small_button("10").clicked() {
                    self.doc.paper.margin_mm = 10.0;
                }
            });

            ui.horizontal(|ui| {
                ui.label("裁切虚线:");
                egui::ComboBox::from_id_salt("cut_guide_combo")
                    .width(150.0)
                    .selected_text(self.doc.paper.cut_guide_style.label())
                    .show_ui(ui, |ui| {
                        for style in [
                            CutGuideStyle::SplitLines,
                            CutGuideStyle::ItemBorders,
                            CutGuideStyle::Both,
                            CutGuideStyle::None,
                        ] {
                            ui.selectable_value(
                                &mut self.doc.paper.cut_guide_style,
                                style,
                                style.label(),
                            );
                        }
                    });
            });

            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.doc.paper.show_margins, "安全线");
                ui.checkbox(&mut self.doc.paper.show_rulers, "标尺");
                ui.checkbox(&mut self.doc.paper.show_grid, "网格");
                ui.checkbox(&mut self.doc.paper.snap_enabled, "智能吸附");
            });

            if ui
                .small_button(if self.show_import_settings {
                    "▼ 收起导入与 PDF 引擎选项"
                } else {
                    "▶ 导入清晰度与 PDF 引擎设置"
                })
                .clicked()
            {
                self.show_import_settings = !self.show_import_settings;
            }

            if self.show_import_settings {
                ui.add_space(2.0);
                ui.checkbox(&mut self.auto_trim_on_import, "导入时自动裁去四周白边");
                ui.horizontal(|ui| {
                    ui.label("PDF 引擎:");
                    egui::ComboBox::from_id_salt("pdf_engine_combo")
                        .width(155.0)
                        .selected_text(match self.pdf_engine {
                            PdfEngine::WindowsNative => "系统原生 (推荐)",
                            PdfEngine::HayroPureRust => "内置纯 Rust (Hayro)",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.pdf_engine,
                                PdfEngine::WindowsNative,
                                PdfEngine::WindowsNative.label(),
                            );
                            ui.selectable_value(
                                &mut self.pdf_engine,
                                PdfEngine::HayroPureRust,
                                PdfEngine::HayroPureRust.label(),
                            );
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("导入 DPI:");
                    for dpi in [200u32, 300, 450] {
                        ui.selectable_value(&mut self.pdf_import_dpi, dpi, format!("{dpi}"));
                    }
                });
            }
        });
    }

    fn draw_print_export_card(&mut self, ctx: &Context, ui: &mut Ui) {
        card_frame(ui, |ui| {
            ui.horizontal(|ui| {
                section_heading(ui, "原生打印与无水印导出");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .small_button("🔄")
                        .on_hover_text("刷新本机打印机列表")
                        .clicked()
                    {
                        self.printers = list_printers();
                        if !self
                            .printers
                            .iter()
                            .any(|p| p.name == self.print_opts.printer_name)
                        {
                            self.print_opts.printer_name = self
                                .printers
                                .first()
                                .map(|p| p.name.clone())
                                .unwrap_or_default();
                        }
                        self.set_status(
                            format!("已刷新，发现 {} 台打印机", self.printers.len()),
                            ToastKind::Info,
                        );
                    }
                });
            });
            ui.add_space(4.0);

            let selected_display = if self.print_opts.printer_name.is_empty() {
                "未检测到打印机".to_string()
            } else {
                truncate_display(&self.print_opts.printer_name, 26)
            };
            egui::ComboBox::from_id_salt("printer_selector")
                .width(ui.available_width())
                .selected_text(selected_display)
                .show_ui(ui, |ui| {
                    for p in &self.printers {
                        let label = if p.is_default {
                            format!("[默认] {}", p.name)
                        } else {
                            p.name.clone()
                        };
                        ui.selectable_value(&mut self.print_opts.printer_name, p.name.clone(), label);
                    }
                });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui
                    .small_button("⚙ 驱动高级属性（双面/纸盒）")
                    .on_hover_text("调用 Windows 原生打印机驱动设置")
                    .clicked()
                {
                    let name = self.print_opts.printer_name.clone();
                    let existing = self.printer_devmodes.get(&name).map(|v| v.as_slice());
                    match open_printer_properties_dialog(
                        &name,
                        &self.doc.paper,
                        self.print_opts.copies,
                        existing,
                    ) {
                        Ok(Some(dm)) => {
                            self.printer_devmodes.insert(name.clone(), dm);
                            self.set_status(
                                format!("已保存「{name}」驱动高级设置"),
                                ToastKind::Success,
                            );
                        }
                        Ok(None) => {}
                        Err(e) => self.set_status(e, ToastKind::Error),
                    }
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("份数:");
                ui.add(
                    egui::DragValue::new(&mut self.print_opts.copies)
                        .range(1..=99)
                        .speed(0.2),
                );
                ui.label("范围:");
                egui::ComboBox::from_id_salt("print_range_combo")
                    .width(92.0)
                    .selected_text(self.print_opts.range.label())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.print_opts.range,
                            PrintRange::AllPages,
                            PrintRange::AllPages.label(),
                        );
                        ui.selectable_value(
                            &mut self.print_opts.range,
                            PrintRange::CurrentPage,
                            PrintRange::CurrentPage.label(),
                        );
                    });
            });

            ui.horizontal(|ui| {
                ui.label("清晰度:");
                for (dpi, text) in [(150u32, "150快打"), (300, "300标准"), (600, "600超清")] {
                    ui.selectable_value(&mut self.print_opts.dpi, dpi, text);
                }
            });

            ui.horizontal(|ui| {
                ui.label("省墨:");
                let cur_text = match self.print_opts.global_color_override {
                    None => "按各票据自身设置",
                    Some(m) => m.label(),
                };
                egui::ComboBox::from_id_salt("global_color_override")
                    .width(160.0)
                    .selected_text(cur_text)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.print_opts.global_color_override,
                            None,
                            "按各票据自身设置",
                        );
                        ui.selectable_value(
                            &mut self.print_opts.global_color_override,
                            Some(ColorMode::Grayscale),
                            "整份强制灰度省墨",
                        );
                        ui.selectable_value(
                            &mut self.print_opts.global_color_override,
                            Some(ColorMode::HighContrastBw),
                            "整份强制去灰底黑白",
                        );
                    });
            });

            ui.add_space(6.0);
            let busy = self.busy_label.is_some();

            let print_btn = egui::Button::new(
                RichText::new("立即发送到打印机（零水印）")
                    .color(Color32::WHITE)
                    .strong(),
            )
            .fill(Color32::from_rgb(37, 99, 235))
            .min_size(Vec2::new(ui.available_width(), 34.0));

            if ui.add_enabled(!busy, print_btn).clicked() {
                self.start_native_print(ctx);
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let half = (ui.available_width() - 6.0) * 0.5;
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new("📄 导出 PDF").min_size(Vec2::new(half, 28.0)),
                    )
                    .clicked()
                {
                    self.start_export_pdf(ctx);
                }
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new("🖼 导出 PNG").min_size(Vec2::new(half, 28.0)),
                    )
                    .clicked()
                {
                    self.start_export_png(ctx);
                }
            });

            ui.checkbox(&mut self.pdf_lossless, "PDF 使用无损压缩（体积略大但零失真）");
        });
    }

    fn draw_status_bar(&self, ctx: &Context) {
        egui::TopBottomPanel::bottom("status_bar")
            .frame(
                Frame::default()
                    .fill(Color32::WHITE)
                    .inner_margin(Margin::symmetric(12, 5))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(226, 232, 240))),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(ref busy) = self.busy_label {
                        ui.spinner();
                        ui.label(
                            RichText::new(busy)
                                .size(12.0)
                                .color(Color32::from_rgb(37, 99, 235)),
                        );
                    } else {
                        let col = match self.status.kind {
                            ToastKind::Info => Color32::from_rgb(51, 65, 85),
                            ToastKind::Success => Color32::from_rgb(5, 150, 105),
                            ToastKind::Error => Color32::from_rgb(220, 38, 38),
                        };
                        ui.label(RichText::new(&self.status.text).size(12.0).color(col));
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "第 {}/{} 页 · 本页 {} 张 · 滚轮缩放 · 空格拖拽 · 方向键微调1mm",
                                self.doc.active_page + 1,
                                self.doc.pages.len(),
                                self.doc.current_page().items.len()
                            ))
                            .size(11.5)
                            .color(Color32::from_rgb(100, 116, 139)),
                        );
                    });
                });
            });
    }
}

impl eframe::App for QingYinApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        // 处理双击关联或拖到 exe 图标上的启动文件
        if !self.pending_startup_files.is_empty() {
            let files = std::mem::take(&mut self.pending_startup_files);
            self.enqueue_import_files(ctx, files);
        }

        self.poll_background_results();
        self.handle_shortcuts(ctx);
        self.draw_top_toolbar(ctx);
        self.draw_status_bar(ctx);
        self.draw_left_panel(ctx);
        self.draw_right_panel(ctx);

        let mut pending_drag_undo: Option<DocumentState> = None;
        let canvas_out = egui::CentralPanel::default()
            .frame(Frame::default().inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                self.canvas.show(
                    ui,
                    &mut self.doc,
                    &self.assets,
                    self.print_opts.global_color_override,
                    &mut pending_drag_undo,
                )
            })
            .inner;

        if canvas_out.push_undo_before_drag {
            if let Some(snap) = pending_drag_undo {
                self.push_undo_snapshot(snap);
            }
        }
        if let Some(act) = canvas_out.context_action {
            self.handle_canvas_context_action(act);
        }
        if canvas_out.request_open_files {
            self.open_files_dialog(ctx);
        }
        if canvas_out.request_paste_clipboard {
            self.paste_from_clipboard();
        }

        self.handle_dropped_files(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_preferences();
    }
}

fn section_heading(ui: &mut Ui, title: &str) {
    ui.label(
        RichText::new(title)
            .strong()
            .size(13.0)
            .color(Color32::from_rgb(15, 23, 42)),
    );
}

fn card_frame(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    Frame::default()
        .fill(Color32::WHITE)
        .corner_radius(CornerRadius::same(8))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(226, 232, 240)))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

fn truncate_display(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = chars[..max_chars.saturating_sub(1)].iter().collect();
        out.push('…');
        out
    }
}

fn apply_clean_light_theme(ctx: &Context) {
    let mut visuals = egui::Visuals::light();
    visuals.window_fill = Color32::from_rgb(248, 250, 252);
    visuals.panel_fill = Color32::from_rgb(248, 250, 252);
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(241, 245, 249);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(241, 245, 249);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(241, 245, 249);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(203, 213, 225));
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(226, 232, 240);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(148, 163, 184));
    visuals.widgets.active.bg_fill = Color32::from_rgb(219, 234, 254);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(37, 99, 235));
    visuals.selection.bg_fill = Color32::from_rgb(37, 99, 235);
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(5);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(5);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(5);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.button_padding = Vec2::new(8.0, 4.0);
    style.spacing.item_spacing = Vec2::new(6.0, 6.0);
    ctx.set_style(style);
}

fn prefs_file_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("QingYinPrint").join("prefs.json"))
}

fn load_preferences() -> UserPreferences {
    let Some(path) = prefs_file_path() else {
        return UserPreferences::default();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return UserPreferences::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}
