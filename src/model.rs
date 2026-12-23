use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaperPreset {
    A4,
    A5,
    B5Iso,
    K16,
    A3,
    Letter,
    Invoice210x140,
    Thermal100x150,
    Photo4R,
    Custom,
}

impl PaperPreset {
    pub const ALL: &'static [PaperPreset] = &[
        PaperPreset::A4,
        PaperPreset::A5,
        PaperPreset::B5Iso,
        PaperPreset::K16,
        PaperPreset::A3,
        PaperPreset::Letter,
        PaperPreset::Invoice210x140,
        PaperPreset::Thermal100x150,
        PaperPreset::Photo4R,
        PaperPreset::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PaperPreset::A4 => "A4 (210×297mm)",
            PaperPreset::A5 => "A5 (148×210mm)",
            PaperPreset::B5Iso => "B5 国标 (176×250mm)",
            PaperPreset::K16 => "16K (185×260mm)",
            PaperPreset::A3 => "A3 (297×420mm)",
            PaperPreset::Letter => "Letter (216×279mm)",
            PaperPreset::Invoice210x140 => "发票专用 (210×140mm)",
            PaperPreset::Thermal100x150 => "热敏面单 (100×150mm)",
            PaperPreset::Photo4R => "6寸照片 (102×152mm)",
            PaperPreset::Custom => "自定义尺寸",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            PaperPreset::A4 => "A4",
            PaperPreset::A5 => "A5",
            PaperPreset::B5Iso => "B5",
            PaperPreset::K16 => "16K",
            PaperPreset::A3 => "A3",
            PaperPreset::Letter => "Letter",
            PaperPreset::Invoice210x140 => "发票纸",
            PaperPreset::Thermal100x150 => "面单",
            PaperPreset::Photo4R => "6寸",
            PaperPreset::Custom => "自定义",
        }
    }

    /// 纵向基准尺寸 (宽mm, 高mm)
    pub fn portrait_mm(self) -> (f32, f32) {
        match self {
            PaperPreset::A4 => (210.0, 297.0),
            PaperPreset::A5 => (148.0, 210.0),
            PaperPreset::B5Iso => (176.0, 250.0),
            PaperPreset::K16 => (185.0, 260.0),
            PaperPreset::A3 => (297.0, 420.0),
            PaperPreset::Letter => (215.9, 279.4),
            PaperPreset::Invoice210x140 => (140.0, 210.0),
            PaperPreset::Thermal100x150 => (100.0, 150.0),
            PaperPreset::Photo4R => (101.6, 152.4),
            PaperPreset::Custom => (210.0, 297.0),
        }
    }

    /// 对应的 Windows DMPAPER 常量编号 (0 表示使用自定义尺寸)
    pub fn windows_dm_paper_id(self) -> i16 {
        match self {
            PaperPreset::A4 => 9,      // DMPAPER_A4
            PaperPreset::A5 => 11,     // DMPAPER_A5
            PaperPreset::B5Iso => 13,  // DMPAPER_B5
            PaperPreset::A3 => 8,      // DMPAPER_A3
            PaperPreset::Letter => 1,  // DMPAPER_LETTER
            _ => 256,                  // DMPAPER_USER
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Orientation {
    Portrait,
    Landscape,
}

impl Orientation {
    pub fn label(self) -> &'static str {
        match self {
            Orientation::Portrait => "纵向",
            Orientation::Landscape => "横向",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CutGuideStyle {
    None,
    SplitLines,
    ItemBorders,
    Both,
}

impl CutGuideStyle {
    pub fn label(self) -> &'static str {
        match self {
            CutGuideStyle::None => "不打印裁切线",
            CutGuideStyle::SplitLines => "仅拼版中分虚线",
            CutGuideStyle::ItemBorders => "仅票据边框虚线",
            CutGuideStyle::Both => "中分线 + 票据边框",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaperConfig {
    pub preset: PaperPreset,
    pub orientation: Orientation,
    pub custom_width_mm: f32,
    pub custom_height_mm: f32,
    pub margin_mm: f32,
    pub show_margins: bool,
    pub show_grid: bool,
    pub show_rulers: bool,
    pub snap_enabled: bool,
    pub cut_guide_style: CutGuideStyle,
}

impl Default for PaperConfig {
    fn default() -> Self {
        Self {
            preset: PaperPreset::A4,
            orientation: Orientation::Portrait,
            custom_width_mm: 210.0,
            custom_height_mm: 297.0,
            margin_mm: 6.0,
            show_margins: true,
            show_grid: false,
            show_rulers: true,
            snap_enabled: true,
            cut_guide_style: CutGuideStyle::SplitLines,
        }
    }
}

impl PaperConfig {
    pub fn size_mm(&self) -> (f32, f32) {
        let (base_w, base_h) = match self.preset {
            PaperPreset::Custom => (
                self.custom_width_mm.clamp(20.0, 1200.0),
                self.custom_height_mm.clamp(20.0, 1200.0),
            ),
            PaperPreset::Invoice210x140 => (140.0, 210.0),
            other => other.portrait_mm(),
        };
        match self.orientation {
            Orientation::Portrait => (base_w.min(base_h), base_w.max(base_h)),
            Orientation::Landscape => (base_w.max(base_h), base_w.min(base_h)),
        }
    }

    pub fn printable_rect_mm(&self) -> RectMm {
        let (pw, ph) = self.size_mm();
        let m = self.margin_mm.clamp(0.0, (pw.min(ph) * 0.4).max(0.0));
        RectMm {
            x: m,
            y: m,
            w: (pw - 2.0 * m).max(10.0),
            h: (ph - 2.0 * m).max(10.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RectMm {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectMm {
    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn center_x(self) -> f32 {
        self.x + self.w * 0.5
    }

    pub fn center_y(self) -> f32 {
        self.y + self.h * 0.5
    }

    #[allow(dead_code)]
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ColorMode {
    Original,
    Grayscale,
    HighContrastBw,
}

impl ColorMode {
    pub fn label(self) -> &'static str {
        match self {
            ColorMode::Original => "原色（保留红章）",
            ColorMode::Grayscale => "灰度省墨",
            ColorMode::HighContrastBw => "去灰底锐化黑白",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ImageAdjust {
    pub color_mode: ColorMode,
    pub brightness: f32,
    pub contrast: f32,
    pub crop_left: f32,
    pub crop_top: f32,
    pub crop_right: f32,
    pub crop_bottom: f32,
}

impl Default for ImageAdjust {
    fn default() -> Self {
        Self {
            color_mode: ColorMode::Original,
            brightness: 0.0,
            contrast: 1.0,
            crop_left: 0.0,
            crop_top: 0.0,
            crop_right: 0.0,
            crop_bottom: 0.0,
        }
    }
}

impl ImageAdjust {
    pub fn has_crop(&self) -> bool {
        self.crop_left > 0.0005
            || self.crop_top > 0.0005
            || self.crop_right > 0.0005
            || self.crop_bottom > 0.0005
    }

    pub fn is_identity_tone(&self) -> bool {
        self.color_mode == ColorMode::Original
            && self.brightness.abs() < 0.001
            && (self.contrast - 1.0).abs() < 0.001
    }

    /// 归一化后的裁剪比例，确保左右/上下之和不超过 0.92
    pub fn clamped_crop(&self) -> (f32, f32, f32, f32) {
        let mut l = self.crop_left.clamp(0.0, 0.46);
        let mut r = self.crop_right.clamp(0.0, 0.46);
        let mut t = self.crop_top.clamp(0.0, 0.46);
        let mut b = self.crop_bottom.clamp(0.0, 0.46);
        if l + r > 0.92 {
            let s = 0.92 / (l + r);
            l *= s;
            r *= s;
        }
        if t + b > 0.92 {
            let s = 0.92 / (t + b);
            t *= s;
            b *= s;
        }
        (l, t, r, b)
    }

    pub fn quantize_cache_key(&self) -> (ColorMode, i32, i32) {
        (
            self.color_mode,
            (self.brightness * 100.0).round() as i32,
            (self.contrast * 100.0).round() as i32,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PdfEngine {
    WindowsNative,
    HayroPureRust,
}

impl PdfEngine {
    pub fn label(self) -> &'static str {
        match self {
            PdfEngine::WindowsNative => "系统原生引擎 (Windows PDF，推荐)",
            PdfEngine::HayroPureRust => "内置纯 Rust 引擎 (Hayro，备选)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SourceAsset {
    pub id: u64,
    pub name: String,
    pub source_path: Option<PathBuf>,
    pub source_page_index: usize,
    pub natural_width_px: u32,
    pub natural_height_px: u32,
    /// 若来自 PDF/OFD，记录原始文档物理尺寸 (宽mm, 高mm)
    pub intrinsic_mm: Option<(f32, f32)>,
    pub rgba_original: Arc<image::RgbaImage>,
    pub rgba_preview: Arc<image::RgbaImage>,
}

impl SourceAsset {
    pub fn natural_aspect(&self) -> f32 {
        if self.natural_height_px == 0 {
            1.0
        } else {
            self.natural_width_px as f32 / self.natural_height_px as f32
        }
    }

    /// 计算经过裁剪与 90 度倍数旋转后的有效宽高比
    pub fn effective_aspect(&self, adjust: &ImageAdjust, rotation_quarter: u8) -> f32 {
        let (l, t, r, b) = adjust.clamped_crop();
        let cw = (self.natural_width_px as f32 * (1.0 - l - r)).max(1.0);
        let ch = (self.natural_height_px as f32 * (1.0 - t - b)).max(1.0);
        if rotation_quarter % 2 == 1 {
            ch / cw
        } else {
            cw / ch
        }
    }

    /// 建议导入画布时的物理尺寸（毫米）
    pub fn suggested_mm(&self, printable: RectMm) -> (f32, f32) {
        if let Some((iw, ih)) = self.intrinsic_mm {
            let max_w = printable.w;
            let max_h = printable.h;
            if iw <= max_w && ih <= max_h {
                return (iw, ih);
            }
            let scale = (max_w / iw).min(max_h / ih);
            return (iw * scale, ih * scale);
        }
        // 纯图片按默认 150 DPI 推算，如果超过可打印区域则等比缩放适应
        let approx_w_mm = self.natural_width_px as f32 / 150.0 * 25.4;
        let target_w = approx_w_mm.clamp(45.0, printable.w);
        let aspect = self.natural_aspect().max(0.05);
        let mut w = target_w;
        let mut h = w / aspect;
        if h > printable.h {
            h = printable.h;
            w = h * aspect;
        }
        if w > printable.w {
            w = printable.w;
            h = w / aspect;
        }
        (w, h)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasItem {
    pub id: u64,
    pub asset_id: u64,
    pub label: String,
    pub x_mm: f32,
    pub y_mm: f32,
    pub w_mm: f32,
    pub h_mm: f32,
    /// 顺时针 90 度倍数：0=0°, 1=90°, 2=180°, 3=270°
    pub rotation_quarter: u8,
    /// 细微纠偏角度 (-15.0..=15.0 度)，适用于手机斜拍单据
    pub fine_angle_deg: f32,
    pub lock_aspect: bool,
    pub adjust: ImageAdjust,
}

impl CanvasItem {
    pub fn rect_mm(&self) -> RectMm {
        RectMm {
            x: self.x_mm,
            y: self.y_mm,
            w: self.w_mm,
            h: self.h_mm,
        }
    }

    pub fn set_rect_mm(&mut self, r: RectMm) {
        self.x_mm = r.x;
        self.y_mm = r.y;
        self.w_mm = r.w.max(5.0);
        self.h_mm = r.h.max(5.0);
    }

    pub fn rotate_cw_90(&mut self) {
        let cx = self.x_mm + self.w_mm * 0.5;
        let cy = self.y_mm + self.h_mm * 0.5;
        self.rotation_quarter = (self.rotation_quarter + 1) % 4;
        std::mem::swap(&mut self.w_mm, &mut self.h_mm);
        self.x_mm = cx - self.w_mm * 0.5;
        self.y_mm = cy - self.h_mm * 0.5;
    }

    pub fn rotate_ccw_90(&mut self) {
        let cx = self.x_mm + self.w_mm * 0.5;
        let cy = self.y_mm + self.h_mm * 0.5;
        self.rotation_quarter = (self.rotation_quarter + 3) % 4;
        std::mem::swap(&mut self.w_mm, &mut self.h_mm);
        self.x_mm = cx - self.w_mm * 0.5;
        self.y_mm = cy - self.h_mm * 0.5;
    }
}

fn default_split_gap_mm() -> f32 {
    6.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasPage {
    pub id: u64,
    pub name: String,
    pub items: Vec<CanvasItem>,
    /// 可选拼版等分裁切线：行/列数（<=1 表示不画对应方向中分线）
    pub split_rows: u8,
    pub split_cols: u8,
    /// 当前拼版使用的区域内间距（毫米），供后续单张入格保持完全一致
    #[serde(default = "default_split_gap_mm")]
    pub split_gap_mm: f32,
    /// 若使用左侧装订留白模板，记录左起始边距（毫米）
    #[serde(default)]
    pub split_left_margin_mm: Option<f32>,
}

impl CanvasPage {
    pub fn new(id: u64, index_display: usize) -> Self {
        Self {
            id,
            name: format!("第 {} 页", index_display),
            items: Vec::new(),
            split_rows: 1,
            split_cols: 1,
            split_gap_mm: default_split_gap_mm(),
            split_left_margin_mm: None,
        }
    }

    pub fn has_grid_regions(&self) -> bool {
        self.split_rows > 1 || self.split_cols > 1
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentState {
    pub paper: PaperConfig,
    pub pages: Vec<CanvasPage>,
    pub active_page: usize,
    pub selected_ids: Vec<u64>,
    pub next_item_id: u64,
    pub next_page_id: u64,
}

impl Default for DocumentState {
    fn default() -> Self {
        Self {
            paper: PaperConfig::default(),
            pages: vec![CanvasPage::new(1, 1)],
            active_page: 0,
            selected_ids: Vec::new(),
            next_item_id: 1,
            next_page_id: 2,
        }
    }
}

impl DocumentState {
    pub fn current_page(&self) -> &CanvasPage {
        let idx = self.active_page.min(self.pages.len().saturating_sub(1));
        &self.pages[idx]
    }

    pub fn current_page_mut(&mut self) -> &mut CanvasPage {
        let idx = self.active_page.min(self.pages.len().saturating_sub(1));
        self.active_page = idx;
        &mut self.pages[idx]
    }

    pub fn alloc_item_id(&mut self) -> u64 {
        let id = self.next_item_id;
        self.next_item_id += 1;
        id
    }

    pub fn alloc_page_id(&mut self) -> u64 {
        let id = self.next_page_id;
        self.next_page_id += 1;
        id
    }

    pub fn add_blank_page(&mut self) -> usize {
        let id = self.alloc_page_id();
        let display_idx = self.pages.len() + 1;
        self.pages.push(CanvasPage::new(id, display_idx));
        self.active_page = self.pages.len() - 1;
        self.selected_ids.clear();
        self.active_page
    }

    pub fn remove_active_page(&mut self) {
        if self.pages.len() <= 1 {
            self.pages[0].items.clear();
            self.pages[0].split_rows = 1;
            self.pages[0].split_cols = 1;
            self.pages[0].split_gap_mm = default_split_gap_mm();
            self.pages[0].split_left_margin_mm = None;
            self.selected_ids.clear();
            return;
        }
        self.pages.remove(self.active_page);
        if self.active_page >= self.pages.len() {
            self.active_page = self.pages.len() - 1;
        }
        self.selected_ids.clear();
        for (idx, p) in self.pages.iter_mut().enumerate() {
            p.name = format!("第 {} 页", idx + 1);
        }
    }

    pub fn primary_selected_id(&self) -> Option<u64> {
        self.selected_ids.last().copied()
    }

    pub fn is_selected(&self, id: u64) -> bool {
        self.selected_ids.contains(&id)
    }

    pub fn select_single(&mut self, id: u64) {
        self.selected_ids.clear();
        self.selected_ids.push(id);
    }

    pub fn toggle_select(&mut self, id: u64) {
        if let Some(pos) = self.selected_ids.iter().position(|&x| x == id) {
            self.selected_ids.remove(pos);
        } else {
            self.selected_ids.push(id);
        }
    }

    pub fn find_selected_item(&self) -> Option<&CanvasItem> {
        let id = self.primary_selected_id()?;
        self.current_page().items.iter().find(|it| it.id == id)
    }

    pub fn find_selected_item_mut(&mut self) -> Option<&mut CanvasItem> {
        let id = self.primary_selected_id()?;
        self.current_page_mut()
            .items
            .iter_mut()
            .find(|it| it.id == id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrintRange {
    AllPages,
    CurrentPage,
}

impl PrintRange {
    pub fn label(self) -> &'static str {
        match self {
            PrintRange::AllPages => "全部页面",
            PrintRange::CurrentPage => "仅当前页",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrintJobOptions {
    pub printer_name: String,
    pub copies: u32,
    pub dpi: u32,
    pub range: PrintRange,
    pub global_color_override: Option<ColorMode>,
}

impl Default for PrintJobOptions {
    fn default() -> Self {
        Self {
            printer_name: String::new(),
            copies: 1,
            dpi: 300,
            range: PrintRange::AllPages,
            global_color_override: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TicketSizePreset {
    VatInvoiceStandard,
    TrainTicketReal,
    TrainTicketLarge,
    FlightItinerary,
    IdCardReal,
}

impl TicketSizePreset {
    pub const ALL: &'static [TicketSizePreset] = &[
        TicketSizePreset::VatInvoiceStandard,
        TicketSizePreset::TrainTicketReal,
        TicketSizePreset::TrainTicketLarge,
        TicketSizePreset::FlightItinerary,
        TicketSizePreset::IdCardReal,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TicketSizePreset::VatInvoiceStandard => "增值税/数电发票 (198×132mm)",
            TicketSizePreset::TrainTicketReal => "高铁车票原寸 (86×54mm)",
            TicketSizePreset::TrainTicketLarge => "高铁车票放大 (129×81mm)",
            TicketSizePreset::FlightItinerary => "航空行程单 (198×100mm)",
            TicketSizePreset::IdCardReal => "身份证原寸 (85.6×54mm)",
        }
    }

    pub fn size_mm(self) -> (f32, f32) {
        match self {
            TicketSizePreset::VatInvoiceStandard => (198.0, 132.0),
            TicketSizePreset::TrainTicketReal => (86.0, 54.0),
            TicketSizePreset::TrainTicketLarge => (129.0, 81.0),
            TicketSizePreset::FlightItinerary => (198.0, 100.0),
            TicketSizePreset::IdCardReal => (85.6, 54.0),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPreferences {
    pub paper: PaperConfig,
    pub pdf_engine: PdfEngine,
    pub pdf_import_dpi: u32,
    pub print_dpi: u32,
    pub last_printer: String,
    pub auto_trim_on_import: bool,
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            paper: PaperConfig::default(),
            pdf_engine: PdfEngine::WindowsNative,
            pdf_import_dpi: 300,
            print_dpi: 300,
            last_printer: String::new(),
            auto_trim_on_import: false,
        }
    }
}
