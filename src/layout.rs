use std::collections::HashMap;

use crate::model::{
    CanvasItem, CanvasPage, DocumentState, Orientation, PaperConfig, PaperPreset, RectMm,
    SourceAsset, TicketSizePreset,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutPreset {
    /// 单张满页等比居中
    SingleFitCenter,
    /// A4 发票上下 2 合 1（自动跨页 + 中分裁切线）
    InvoiceTwoUpVertical,
    /// 左侧留 25mm 财务装订边 + 发票上下 2 合 1
    InvoiceBindingLeftTwoUp,
    /// 三联竖排 3×1（高铁电子客票/行程单超清晰）
    ThreeRowsVertical,
    /// 车票 2×2 四宫格（自动跨页 + 十字裁切线）
    TicketsFourUpGrid,
    /// 四联竖排 4×1（自动跨页 + 水平裁切线）
    FourRowsVertical,
    /// 车票 3×2 六宫格（一页 6 张）
    SixUpGrid3x2,
    /// 车票 4×2 八宫格（一页 8 张，接近火车票原寸）
    EightUpGrid4x2,
    /// 左右双栏 1×2（自动跨页 + 垂直裁切线）
    TwoColsSideBySide,
    /// 横向三栏 1×3（自动切横版 + 垂直裁切线）
    ThreeColsSideBySide,
    /// 横版六宫格 2×3（自动切横版）
    LandscapeSixGrid2x3,
    /// 九宫格 3×3（自动跨页）
    GridThreeByThree,
    /// 十二宫格 4×3（小票/二维码紧凑拼版）
    GridFourByThree,
    /// 高铁/火车票严格原寸自动排布 (86×54mm，一页最多 10 张)
    TrainTicketsRealSize,
    /// 身份证正反面同页居中（严格 85.6×54mm 实尺寸）
    IdCardFrontBack,
    /// 自定义行列网格与间距
    CustomGrid {
        rows: u8,
        cols: u8,
        gap_mm: u8,
    },
}

impl LayoutPreset {
    pub fn label(self) -> &'static str {
        match self {
            LayoutPreset::SingleFitCenter => "单张满页居中",
            LayoutPreset::InvoiceTwoUpVertical => "发票 2 合 1（上下两张）",
            LayoutPreset::InvoiceBindingLeftTwoUp => "装订留白 2 合 1（左留 25mm）",
            LayoutPreset::ThreeRowsVertical => "三联竖排（3×1）",
            LayoutPreset::TicketsFourUpGrid => "车票 4 合 1（2×2 四宫格）",
            LayoutPreset::FourRowsVertical => "四联竖排（4×1）",
            LayoutPreset::SixUpGrid3x2 => "车票 6 合 1（3×2 六宫格）",
            LayoutPreset::EightUpGrid4x2 => "车票 8 合 1（4×2 八宫格）",
            LayoutPreset::TwoColsSideBySide => "左右双栏（1×2）",
            LayoutPreset::ThreeColsSideBySide => "横版三栏（1×3）",
            LayoutPreset::LandscapeSixGrid2x3 => "横版六宫格（2×3）",
            LayoutPreset::GridThreeByThree => "九宫格拼版（3×3）",
            LayoutPreset::GridFourByThree => "十二宫格（4×3）",
            LayoutPreset::TrainTicketsRealSize => "火车票原寸拼版（86×54mm）",
            LayoutPreset::IdCardFrontBack => "身份证正反面（1:1 实寸）",
            LayoutPreset::CustomGrid { .. } => "自定义行列网格",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            LayoutPreset::SingleFitCenter => "将每张票据单独占满一页并居中",
            LayoutPreset::InvoiceTwoUpVertical => "A4 竖版上下排 2 张增值税/数电发票，带中分裁切虚线",
            LayoutPreset::InvoiceBindingLeftTwoUp => {
                "左侧专门留出 25mm 装订/粘贴边，右侧上下排 2 张发票，财务打孔不伤票面"
            }
            LayoutPreset::ThreeRowsVertical => "一页上下排 3 张高铁电子客票/航空行程单，票面大且清晰",
            LayoutPreset::TicketsFourUpGrid => "A4 纸一页排 4 张高铁客票/行程单，省纸工整",
            LayoutPreset::FourRowsVertical => "一页上下排 4 条宽幅单据或银行回单",
            LayoutPreset::SixUpGrid3x2 => "3 行 × 2 列一页排 6 张车票或小额电子发票",
            LayoutPreset::EightUpGrid4x2 => "4 行 × 2 列一页排 8 张车票，单张接近实体蓝票尺寸，出差超省纸",
            LayoutPreset::TwoColsSideBySide => "一页左右并排 2 张单据（自动适配横向 A4 更佳）",
            LayoutPreset::ThreeColsSideBySide => "自动切横版，一页左右排 3 列竖长小票或三折页",
            LayoutPreset::LandscapeSixGrid2x3 => "自动切横版，2 行 × 3 列一页排 6 张横向票据",
            LayoutPreset::GridThreeByThree => "一页 9 张紧凑排列（适合二维码、小票、证件照）",
            LayoutPreset::GridFourByThree => "4 行 × 3 列一页 12 张，适合二维码贴纸与超紧凑小票",
            LayoutPreset::TrainTicketsRealSize => {
                "严格按 86×54mm 铁路客票真实物理尺寸自动行列排满（A4 竖版一页最多 10 张）"
            }
            LayoutPreset::IdCardFrontBack => "按真实 85.6×54mm 尺寸将前两张图上下居中排在一页",
            LayoutPreset::CustomGrid { .. } => "按自定义行数、列数与间距自动分页排布所有票据",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignAction {
    CenterBoth,
    CenterH,
    CenterV,
    FitPrintable,
    FitWidth,
    FitHeight,
    AlignLeft,
    AlignRight,
    AlignTop,
    AlignBottom,
}

#[derive(Debug, Clone, Copy)]
pub struct SnapGuide {
    pub is_vertical: bool,
    pub pos_mm: f32,
}

/// 将文档中所有现有票据（按当前顺序）按照指定拼版模板自动重排并自动分页
pub fn apply_layout_preset(
    doc: &mut DocumentState,
    assets: &HashMap<u64, SourceAsset>,
    preset: LayoutPreset,
) {
    // 收集所有页中的现有票据，保留用户原有的裁剪/旋转/色调设置
    let mut all_items: Vec<CanvasItem> = Vec::new();
    for page in &doc.pages {
        all_items.extend(page.items.iter().cloned());
    }

    match preset {
        LayoutPreset::InvoiceTwoUpVertical
        | LayoutPreset::InvoiceBindingLeftTwoUp
        | LayoutPreset::ThreeRowsVertical
        | LayoutPreset::FourRowsVertical
        | LayoutPreset::SixUpGrid3x2
        | LayoutPreset::EightUpGrid4x2
        | LayoutPreset::TrainTicketsRealSize => {
            if doc.paper.preset == PaperPreset::A4 {
                doc.paper.orientation = Orientation::Portrait;
            }
        }
        LayoutPreset::ThreeColsSideBySide | LayoutPreset::LandscapeSixGrid2x3 => {
            if doc.paper.preset == PaperPreset::A4 {
                doc.paper.orientation = Orientation::Landscape;
            }
        }
        _ => {}
    }

    if all_items.is_empty() {
        let (rows, cols) = preset_split_counts(preset);
        let page = doc.current_page_mut();
        page.split_rows = rows;
        page.split_cols = cols;
        page.split_gap_mm = match preset {
            LayoutPreset::CustomGrid { gap_mm, .. } => gap_mm as f32,
            LayoutPreset::InvoiceTwoUpVertical
            | LayoutPreset::InvoiceBindingLeftTwoUp
            | LayoutPreset::TwoColsSideBySide => 8.0,
            LayoutPreset::TicketsFourUpGrid => 6.0,
            LayoutPreset::ThreeRowsVertical
            | LayoutPreset::SixUpGrid3x2
            | LayoutPreset::ThreeColsSideBySide
            | LayoutPreset::LandscapeSixGrid2x3 => 5.0,
            LayoutPreset::FourRowsVertical
            | LayoutPreset::EightUpGrid4x2
            | LayoutPreset::GridThreeByThree => 4.0,
            LayoutPreset::GridFourByThree => 3.5,
            _ => 6.0,
        };
        page.split_left_margin_mm = if preset == LayoutPreset::InvoiceBindingLeftTwoUp {
            Some(25.0)
        } else {
            None
        };
        return;
    }

    match preset {
        LayoutPreset::SingleFitCenter => {
            arrange_grid_across_pages(doc, assets, all_items, 1, 1, 0.0, false);
        }
        LayoutPreset::InvoiceTwoUpVertical => {
            arrange_grid_across_pages(doc, assets, all_items, 2, 1, 8.0, true);
        }
        LayoutPreset::InvoiceBindingLeftTwoUp => {
            arrange_binding_left_two_up(doc, assets, all_items, 25.0);
        }
        LayoutPreset::ThreeRowsVertical => {
            arrange_grid_across_pages(doc, assets, all_items, 3, 1, 5.0, true);
        }
        LayoutPreset::TicketsFourUpGrid => {
            arrange_grid_across_pages(doc, assets, all_items, 2, 2, 6.0, true);
        }
        LayoutPreset::FourRowsVertical => {
            arrange_grid_across_pages(doc, assets, all_items, 4, 1, 4.0, true);
        }
        LayoutPreset::SixUpGrid3x2 => {
            arrange_grid_across_pages(doc, assets, all_items, 3, 2, 5.0, true);
        }
        LayoutPreset::EightUpGrid4x2 => {
            arrange_grid_across_pages(doc, assets, all_items, 4, 2, 4.0, true);
        }
        LayoutPreset::TwoColsSideBySide => {
            arrange_grid_across_pages(doc, assets, all_items, 1, 2, 8.0, true);
        }
        LayoutPreset::ThreeColsSideBySide => {
            arrange_grid_across_pages(doc, assets, all_items, 1, 3, 5.0, true);
        }
        LayoutPreset::LandscapeSixGrid2x3 => {
            arrange_grid_across_pages(doc, assets, all_items, 2, 3, 5.0, true);
        }
        LayoutPreset::GridThreeByThree => {
            arrange_grid_across_pages(doc, assets, all_items, 3, 3, 4.0, true);
        }
        LayoutPreset::GridFourByThree => {
            arrange_grid_across_pages(doc, assets, all_items, 4, 3, 3.5, true);
        }
        LayoutPreset::TrainTicketsRealSize => {
            arrange_fixed_physical_size_pages(doc, assets, all_items, 86.0, 54.0, 5.0);
        }
        LayoutPreset::IdCardFrontBack => {
            arrange_id_card_pages(doc, assets, all_items);
        }
        LayoutPreset::CustomGrid { rows, cols, gap_mm } => {
            let r = rows.clamp(1, 8);
            let c = cols.clamp(1, 6);
            arrange_grid_across_pages(doc, assets, all_items, r, c, gap_mm as f32, true);
        }
    }
}

fn preset_split_counts(preset: LayoutPreset) -> (u8, u8) {
    match preset {
        LayoutPreset::SingleFitCenter => (1, 1),
        LayoutPreset::InvoiceTwoUpVertical | LayoutPreset::InvoiceBindingLeftTwoUp => (2, 1),
        LayoutPreset::ThreeRowsVertical => (3, 1),
        LayoutPreset::TicketsFourUpGrid => (2, 2),
        LayoutPreset::FourRowsVertical => (4, 1),
        LayoutPreset::SixUpGrid3x2 => (3, 2),
        LayoutPreset::EightUpGrid4x2 => (4, 2),
        LayoutPreset::TwoColsSideBySide => (1, 2),
        LayoutPreset::ThreeColsSideBySide => (1, 3),
        LayoutPreset::LandscapeSixGrid2x3 => (2, 3),
        LayoutPreset::GridThreeByThree => (3, 3),
        LayoutPreset::GridFourByThree => (4, 3),
        LayoutPreset::TrainTicketsRealSize => (1, 1),
        LayoutPreset::IdCardFrontBack => (1, 1),
        LayoutPreset::CustomGrid { rows, cols, .. } => (rows.clamp(1, 8), cols.clamp(1, 6)),
    }
}

fn arrange_grid_across_pages(
    doc: &mut DocumentState,
    assets: &HashMap<u64, SourceAsset>,
    items: Vec<CanvasItem>,
    rows: u8,
    cols: u8,
    inner_pad_mm: f32,
    auto_rotate_to_match_cell: bool,
) {
    let (pw, ph) = doc.paper.size_mm();
    let margin = doc.paper.margin_mm.clamp(0.0, pw.min(ph) * 0.35);
    let per_page = (rows as usize) * (cols as usize);

    let cell_w = pw / (cols as f32);
    let cell_h = ph / (rows as f32);

    let mut new_pages: Vec<CanvasPage> = Vec::new();
    for (page_idx, chunk) in items.chunks(per_page).enumerate() {
        let page_id = doc.alloc_page_id();
        let mut page = CanvasPage::new(page_id, page_idx + 1);
        page.split_rows = rows;
        page.split_cols = cols;
        page.split_gap_mm = inner_pad_mm;
        page.split_left_margin_mm = None;

        for (slot, item_orig) in chunk.iter().enumerate() {
            let mut item = item_orig.clone();
            let r = slot / (cols as usize);
            let c = slot % (cols as usize);

            // 每个格子的安全边距：贴纸张外边使用 margin，内侧相邻边界使用 inner_pad_mm / 2
            let left_pad = if c == 0 { margin } else { inner_pad_mm * 0.5 };
            let right_pad = if c + 1 == cols as usize {
                margin
            } else {
                inner_pad_mm * 0.5
            };
            let top_pad = if r == 0 { margin } else { inner_pad_mm * 0.5 };
            let bottom_pad = if r + 1 == rows as usize {
                margin
            } else {
                inner_pad_mm * 0.5
            };

            let avail_x = c as f32 * cell_w + left_pad;
            let avail_y = r as f32 * cell_h + top_pad;
            let avail_w = (cell_w - left_pad - right_pad).max(12.0);
            let avail_h = (cell_h - top_pad - bottom_pad).max(12.0);

            if auto_rotate_to_match_cell {
                if let Some(asset) = assets.get(&item.asset_id) {
                    let cur_aspect = asset.effective_aspect(&item.adjust, item.rotation_quarter);
                    let cell_aspect = avail_w / avail_h;
                    // 若格子明显横长而票据明显竖长（或反之），自动旋 90° 以获得更大清晰度
                    let cur_fit = fit_area_ratio(cur_aspect, avail_w, avail_h);
                    let rot_fit = fit_area_ratio(1.0 / cur_aspect.max(0.05), avail_w, avail_h);
                    if rot_fit > cur_fit * 1.25 && ((cell_aspect > 1.15) != (cur_aspect > 1.15)) {
                        item.rotation_quarter = (item.rotation_quarter + 1) % 4;
                    }
                }
            }

            let aspect = assets
                .get(&item.asset_id)
                .map(|a| a.effective_aspect(&item.adjust, item.rotation_quarter))
                .unwrap_or_else(|| (item.w_mm / item.h_mm.max(1.0)).max(0.1));

            let (fit_w, fit_h) = fit_rect_keep_aspect(aspect, avail_w, avail_h);
            item.fine_angle_deg = 0.0;
            item.w_mm = fit_w;
            item.h_mm = fit_h;
            item.x_mm = avail_x + (avail_w - fit_w) * 0.5;
            item.y_mm = avail_y + (avail_h - fit_h) * 0.5;

            page.items.push(item);
        }

        new_pages.push(page);
    }

    if new_pages.is_empty() {
        let id = doc.alloc_page_id();
        new_pages.push(CanvasPage::new(id, 1));
    }

    doc.pages = new_pages;
    doc.active_page = 0;
    doc.selected_ids.clear();
}

/// 左侧留出财务装订边（如 25mm），右侧上下排布 2 张发票并带中分裁切线
fn arrange_binding_left_two_up(
    doc: &mut DocumentState,
    assets: &HashMap<u64, SourceAsset>,
    items: Vec<CanvasItem>,
    binding_left_mm: f32,
) {
    let (pw, ph) = doc.paper.size_mm();
    let margin = doc.paper.margin_mm.clamp(0.0, pw.min(ph) * 0.3);
    let left_x = binding_left_mm.max(margin);
    let avail_w = (pw - left_x - margin).max(20.0);
    let cell_h = ph * 0.5;
    let inner_pad = 8.0_f32;

    let mut new_pages = Vec::new();
    for (page_idx, chunk) in items.chunks(2).enumerate() {
        let page_id = doc.alloc_page_id();
        let mut page = CanvasPage::new(page_id, page_idx + 1);
        page.split_rows = 2;
        page.split_cols = 1;
        page.split_gap_mm = inner_pad;
        page.split_left_margin_mm = Some(binding_left_mm);

        for (slot, item_orig) in chunk.iter().enumerate() {
            let mut item = item_orig.clone();
            let top_pad = if slot == 0 { margin } else { inner_pad * 0.5 };
            let bot_pad = if slot == 1 { margin } else { inner_pad * 0.5 };
            let avail_y = (slot as f32) * cell_h + top_pad;
            let avail_h = (cell_h - top_pad - bot_pad).max(15.0);

            if let Some(asset) = assets.get(&item.asset_id) {
                let cur_aspect = asset.effective_aspect(&item.adjust, item.rotation_quarter);
                let cell_aspect = avail_w / avail_h;
                let cur_fit = fit_area_ratio(cur_aspect, avail_w, avail_h);
                let rot_fit = fit_area_ratio(1.0 / cur_aspect.max(0.05), avail_w, avail_h);
                if rot_fit > cur_fit * 1.25 && ((cell_aspect > 1.15) != (cur_aspect > 1.15)) {
                    item.rotation_quarter = (item.rotation_quarter + 1) % 4;
                }
            }

            let aspect = assets
                .get(&item.asset_id)
                .map(|a| a.effective_aspect(&item.adjust, item.rotation_quarter))
                .unwrap_or_else(|| (item.w_mm / item.h_mm.max(1.0)).max(0.1));
            let (fit_w, fit_h) = fit_rect_keep_aspect(aspect, avail_w, avail_h);
            item.fine_angle_deg = 0.0;
            item.w_mm = fit_w;
            item.h_mm = fit_h;
            item.x_mm = left_x + (avail_w - fit_w) * 0.5;
            item.y_mm = avail_y + (avail_h - fit_h) * 0.5;
            page.items.push(item);
        }

        new_pages.push(page);
    }

    if new_pages.is_empty() {
        let id = doc.alloc_page_id();
        new_pages.push(CanvasPage::new(id, 1));
    }

    doc.pages = new_pages;
    doc.active_page = 0;
    doc.selected_ids.clear();
}

/// 按固定物理毫米尺寸（例如火车票 86×54mm）自动计算单页最大行列数并居中紧凑分页排布
fn arrange_fixed_physical_size_pages(
    doc: &mut DocumentState,
    assets: &HashMap<u64, SourceAsset>,
    items: Vec<CanvasItem>,
    target_w_mm: f32,
    target_h_mm: f32,
    gap_mm: f32,
) {
    let pr = doc.paper.printable_rect_mm();
    let cols = (((pr.w + gap_mm) / (target_w_mm + gap_mm)).floor() as usize).max(1);
    let rows = (((pr.h + gap_mm) / (target_h_mm + gap_mm)).floor() as usize).max(1);
    let per_page = rows * cols;

    let total_w = cols as f32 * target_w_mm + (cols.saturating_sub(1)) as f32 * gap_mm;
    let total_h = rows as f32 * target_h_mm + (rows.saturating_sub(1)) as f32 * gap_mm;
    let start_x = pr.x + ((pr.w - total_w) * 0.5).max(0.0);
    let start_y = pr.y + ((pr.h - total_h) * 0.5).max(0.0);

    let mut new_pages = Vec::new();
    for (page_idx, chunk) in items.chunks(per_page).enumerate() {
        let page_id = doc.alloc_page_id();
        let mut page = CanvasPage::new(page_id, page_idx + 1);
        page.split_rows = 1;
        page.split_cols = 1;

        for (slot, item_orig) in chunk.iter().enumerate() {
            let mut item = item_orig.clone();
            if let Some(asset) = assets.get(&item.asset_id) {
                let aspect = asset.effective_aspect(&item.adjust, item.rotation_quarter);
                if aspect < 0.9 {
                    item.rotation_quarter = (item.rotation_quarter + 1) % 4;
                }
            }
            let aspect = assets
                .get(&item.asset_id)
                .map(|a| a.effective_aspect(&item.adjust, item.rotation_quarter))
                .unwrap_or(target_w_mm / target_h_mm);
            let (fit_w, fit_h) = fit_rect_keep_aspect(aspect, target_w_mm, target_h_mm);
            let r = slot / cols;
            let c = slot % cols;
            let cell_x = start_x + c as f32 * (target_w_mm + gap_mm);
            let cell_y = start_y + r as f32 * (target_h_mm + gap_mm);
            item.fine_angle_deg = 0.0;
            item.w_mm = fit_w;
            item.h_mm = fit_h;
            item.x_mm = cell_x + (target_w_mm - fit_w) * 0.5;
            item.y_mm = cell_y + (target_h_mm - fit_h) * 0.5;
            page.items.push(item);
        }

        new_pages.push(page);
    }

    if new_pages.is_empty() {
        let id = doc.alloc_page_id();
        new_pages.push(CanvasPage::new(id, 1));
    }

    doc.pages = new_pages;
    doc.active_page = 0;
    doc.selected_ids.clear();
}

fn arrange_id_card_pages(
    doc: &mut DocumentState,
    assets: &HashMap<u64, SourceAsset>,
    items: Vec<CanvasItem>,
) {
    let (pw, ph) = doc.paper.size_mm();
    let card_w = 85.6f32;
    let card_h = 54.0f32;
    let gap_mm = 18.0f32;
    let total_h = card_h * 2.0 + gap_mm;
    let start_y = ((ph - total_h) * 0.5).max(doc.paper.margin_mm);
    let start_x = ((pw - card_w) * 0.5).max(doc.paper.margin_mm);

    let mut new_pages = Vec::new();
    for (page_idx, chunk) in items.chunks(2).enumerate() {
        let page_id = doc.alloc_page_id();
        let mut page = CanvasPage::new(page_id, page_idx + 1);
        page.split_rows = 1;
        page.split_cols = 1;

        for (slot, item_orig) in chunk.iter().enumerate() {
            let mut item = item_orig.clone();
            // 身份证标准横向（85.6×54mm），若原图是竖的则自动旋 90°
            if let Some(asset) = assets.get(&item.asset_id) {
                let aspect = asset.effective_aspect(&item.adjust, item.rotation_quarter);
                if aspect < 0.9 {
                    item.rotation_quarter = (item.rotation_quarter + 1) % 4;
                }
            }
            item.w_mm = card_w;
            item.h_mm = card_h;
            item.x_mm = start_x;
            item.y_mm = start_y + (slot as f32) * (card_h + gap_mm);
            page.items.push(item);
        }

        new_pages.push(page);
    }

    doc.pages = new_pages;
    doc.active_page = 0;
    doc.selected_ids.clear();
}

/// 将当前选中的一张票据平铺复制成 rows×cols 份放满当前页
pub fn tile_selected_item(
    doc: &mut DocumentState,
    assets: &HashMap<u64, SourceAsset>,
    rows: u8,
    cols: u8,
) -> bool {
    let Some(template_item) = doc.find_selected_item().cloned() else {
        return false;
    };

    let (pw, ph) = doc.paper.size_mm();
    let margin = doc.paper.margin_mm.clamp(0.0, pw.min(ph) * 0.35);
    let cell_w = pw / (cols as f32);
    let cell_h = ph / (rows as f32);
    let inner_pad = 6.0f32;

    let mut copies = Vec::new();
    let total = (rows as usize) * (cols as usize);
    let aspect = assets
        .get(&template_item.asset_id)
        .map(|a| a.effective_aspect(&template_item.adjust, template_item.rotation_quarter))
        .unwrap_or_else(|| (template_item.w_mm / template_item.h_mm.max(1.0)).max(0.1));

    for slot in 0..total {
        let mut item = template_item.clone();
        item.id = doc.alloc_item_id();
        let r = slot / (cols as usize);
        let c = slot % (cols as usize);

        let left_pad = if c == 0 { margin } else { inner_pad * 0.5 };
        let right_pad = if c + 1 == cols as usize {
            margin
        } else {
            inner_pad * 0.5
        };
        let top_pad = if r == 0 { margin } else { inner_pad * 0.5 };
        let bottom_pad = if r + 1 == rows as usize {
            margin
        } else {
            inner_pad * 0.5
        };

        let avail_x = c as f32 * cell_w + left_pad;
        let avail_y = r as f32 * cell_h + top_pad;
        let avail_w = (cell_w - left_pad - right_pad).max(12.0);
        let avail_h = (cell_h - top_pad - bottom_pad).max(12.0);

        let (fit_w, fit_h) = fit_rect_keep_aspect(aspect, avail_w, avail_h);
        item.w_mm = fit_w;
        item.h_mm = fit_h;
        item.x_mm = avail_x + (avail_w - fit_w) * 0.5;
        item.y_mm = avail_y + (avail_h - fit_h) * 0.5;
        copies.push(item);
    }

    let first_id = copies.first().map(|c| c.id);
    let page = doc.current_page_mut();
    page.items = copies;
    page.split_rows = rows;
    page.split_cols = cols;
    doc.selected_ids.clear();
    if let Some(id) = first_id {
        doc.selected_ids.push(id);
    }
    true
}

/// 对当前选中的票据套用快捷对齐/适配操作
pub fn apply_align_action(
    doc: &mut DocumentState,
    assets: &HashMap<u64, SourceAsset>,
    action: AlignAction,
) {
    let printable = doc.paper.printable_rect_mm();
    let (pw, ph) = doc.paper.size_mm();
    let selected = doc.selected_ids.clone();
    if selected.is_empty() {
        return;
    }

    let page = doc.current_page_mut();
    for item in &mut page.items {
        if !selected.contains(&item.id) {
            continue;
        }
        let aspect = assets
            .get(&item.asset_id)
            .map(|a| a.effective_aspect(&item.adjust, item.rotation_quarter))
            .unwrap_or_else(|| (item.w_mm / item.h_mm.max(1.0)).max(0.1));

        match action {
            AlignAction::CenterBoth => {
                item.x_mm = (pw - item.w_mm) * 0.5;
                item.y_mm = (ph - item.h_mm) * 0.5;
            }
            AlignAction::CenterH => {
                item.x_mm = (pw - item.w_mm) * 0.5;
            }
            AlignAction::CenterV => {
                item.y_mm = (ph - item.h_mm) * 0.5;
            }
            AlignAction::FitPrintable => {
                let (w, h) = fit_rect_keep_aspect(aspect, printable.w, printable.h);
                item.w_mm = w;
                item.h_mm = h;
                item.x_mm = printable.x + (printable.w - w) * 0.5;
                item.y_mm = printable.y + (printable.h - h) * 0.5;
            }
            AlignAction::FitWidth => {
                item.w_mm = printable.w;
                if item.lock_aspect {
                    item.h_mm = (printable.w / aspect).max(5.0);
                }
                item.x_mm = printable.x;
            }
            AlignAction::FitHeight => {
                item.h_mm = printable.h;
                if item.lock_aspect {
                    item.w_mm = (printable.h * aspect).max(5.0);
                }
                item.y_mm = printable.y;
            }
            AlignAction::AlignLeft => {
                item.x_mm = printable.x;
            }
            AlignAction::AlignRight => {
                item.x_mm = printable.right() - item.w_mm;
            }
            AlignAction::AlignTop => {
                item.y_mm = printable.y;
            }
            AlignAction::AlignBottom => {
                item.y_mm = printable.bottom() - item.h_mm;
            }
        }
    }
}

/// 将选中票据套用常见国标票据真实物理毫米尺寸
pub fn apply_ticket_size_preset(
    doc: &mut DocumentState,
    assets: &HashMap<u64, SourceAsset>,
    preset: TicketSizePreset,
) {
    let (target_w, target_h) = preset.size_mm();
    let Some(item) = doc.find_selected_item_mut() else {
        return;
    };
    let cx = item.x_mm + item.w_mm * 0.5;
    let cy = item.y_mm + item.h_mm * 0.5;

    if item.lock_aspect {
        let aspect = assets
            .get(&item.asset_id)
            .map(|a| a.effective_aspect(&item.adjust, item.rotation_quarter))
            .unwrap_or_else(|| (item.w_mm / item.h_mm.max(1.0)).max(0.1));
        let (w, h) = fit_rect_keep_aspect(aspect, target_w, target_h);
        item.w_mm = w;
        item.h_mm = h;
    } else {
        item.w_mm = target_w;
        item.h_mm = target_h;
    }

    item.x_mm = cx - item.w_mm * 0.5;
    item.y_mm = cy - item.h_mm * 0.5;
}

/// 计算当前页指定拼版网格区域 (row, col) 扣除页边距与区域内间距后的精确可用毫米矩形
pub fn grid_cell_avail_rect(
    paper: &PaperConfig,
    page: &CanvasPage,
    row: usize,
    col: usize,
) -> RectMm {
    let (pw, ph) = paper.size_mm();
    let rows = (page.split_rows.max(1)) as usize;
    let cols = (page.split_cols.max(1)) as usize;
    let r = row.min(rows - 1);
    let c = col.min(cols - 1);

    let margin = paper.margin_mm.clamp(0.0, pw.min(ph) * 0.35);
    let inner_pad = page.split_gap_mm.clamp(0.0, 30.0);

    let (avail_x, avail_w) = if let Some(left_bind) = page.split_left_margin_mm {
        let base_left = left_bind.max(margin);
        let usable_w = (pw - base_left - margin).max(12.0);
        let cell_w = usable_w / (cols as f32);
        let lp = if c == 0 { 0.0 } else { inner_pad * 0.5 };
        let rp = if c + 1 == cols { 0.0 } else { inner_pad * 0.5 };
        (base_left + c as f32 * cell_w + lp, (cell_w - lp - rp).max(12.0))
    } else {
        let cell_w = pw / (cols as f32);
        let lp = if c == 0 { margin } else { inner_pad * 0.5 };
        let rp = if c + 1 == cols {
            margin
        } else {
            inner_pad * 0.5
        };
        (c as f32 * cell_w + lp, (cell_w - lp - rp).max(12.0))
    };

    let cell_h = ph / (rows as f32);
    let tp = if r == 0 { margin } else { inner_pad * 0.5 };
    let bp = if r + 1 == rows {
        margin
    } else {
        inner_pad * 0.5
    };
    let avail_y = r as f32 * cell_h + tp;
    let avail_h = (cell_h - tp - bp).max(12.0);

    RectMm {
        x: avail_x,
        y: avail_y,
        w: avail_w,
        h: avail_h,
    }
}

/// 根据纸张坐标确定所属的拼版网格区域 (row, col)
pub fn cell_index_for_point(
    paper: &PaperConfig,
    page: &CanvasPage,
    x_mm: f32,
    y_mm: f32,
) -> (usize, usize) {
    let (pw, ph) = paper.size_mm();
    let rows = (page.split_rows.max(1)) as usize;
    let cols = (page.split_cols.max(1)) as usize;
    let cell_w = (pw / cols as f32).max(1.0);
    let cell_h = (ph / rows as f32).max(1.0);
    let c = ((x_mm / cell_w).floor() as isize).clamp(0, cols as isize - 1) as usize;
    let r = ((y_mm / cell_h).floor() as isize).clamp(0, rows as isize - 1) as usize;
    (r, c)
}

/// 统计当前页各个网格区域是否已被其他票据占用
pub fn occupied_grid_cells(
    paper: &PaperConfig,
    page: &CanvasPage,
    exclude_item_id: Option<u64>,
) -> Vec<Vec<bool>> {
    let rows = (page.split_rows.max(1)) as usize;
    let cols = (page.split_cols.max(1)) as usize;
    let mut grid = vec![vec![false; cols]; rows];
    for it in &page.items {
        if Some(it.id) == exclude_item_id {
            continue;
        }
        let cx = it.x_mm + it.w_mm * 0.5;
        let cy = it.y_mm + it.h_mm * 0.5;
        let (r, c) = cell_index_for_point(paper, page, cx, cy);
        grid[r][c] = true;
    }
    grid
}

/// 查找当前页第一个空着的拼版区域；如果当前选中票据本就在某个格子里，优先找它之后的下一个空位，再绕回前面找
pub fn find_next_empty_cell(
    paper: &PaperConfig,
    page: &CanvasPage,
    item_id: u64,
) -> Option<(usize, usize)> {
    let rows = (page.split_rows.max(1)) as usize;
    let cols = (page.split_cols.max(1)) as usize;
    let total = rows * cols;
    if total <= 1 {
        return None;
    }

    let occupied = occupied_grid_cells(paper, page, Some(item_id));
    let cur_slot = page
        .items
        .iter()
        .find(|it| it.id == item_id)
        .map(|it| {
            let (r, c) =
                cell_index_for_point(paper, page, it.x_mm + it.w_mm * 0.5, it.y_mm + it.h_mm * 0.5);
            r * cols + c
        });

    // 若当前票据所在格本身未与别人冲突且尺寸已接近区域大小，则优先跳到“下一个”空位；否则从头找第一个空位
    let start_slot = match cur_slot {
        Some(cs) => {
            let cur_r = cs / cols;
            let cur_c = cs % cols;
            let cur_avail = grid_cell_avail_rect(paper, page, cur_r, cur_c);
            let already_fitted = page
                .items
                .iter()
                .find(|it| it.id == item_id)
                .map(|it| {
                    !occupied[cur_r][cur_c]
                        && it.w_mm <= cur_avail.w + 1.5
                        && it.h_mm <= cur_avail.h + 1.5
                        && (it.x_mm + it.w_mm * 0.5 - cur_avail.center_x()).abs() < 4.0
                        && (it.y_mm + it.h_mm * 0.5 - cur_avail.center_y()).abs() < 4.0
                })
                .unwrap_or(false);
            if already_fitted {
                (cs + 1) % total
            } else {
                0
            }
        }
        None => 0,
    };

    for step in 0..total {
        let slot = (start_slot + step) % total;
        let r = slot / cols;
        let c = slot % cols;
        if !occupied[r][c] {
            return Some((r, c));
        }
    }

    None
}

/// 将指定票据一键适配并居中放入目标网格区域 (row, col)，自动匹配该区域边距；若同页已有其他票据且比例接近，保持一致观感
pub fn snap_item_to_grid_cell(
    doc: &mut DocumentState,
    assets: &HashMap<u64, SourceAsset>,
    item_id: u64,
    row: usize,
    col: usize,
    prefer_reference_size: bool,
) -> bool {
    let avail = grid_cell_avail_rect(&doc.paper, doc.current_page(), row, col);
    // 参考当前页中第一张其他票据的尺寸（如先排好的票据 1）
    let ref_size = if prefer_reference_size {
        doc.current_page()
            .items
            .iter()
            .find(|it| it.id != item_id)
            .map(|it| (it.w_mm, it.h_mm))
    } else {
        None
    };

    let Some(item) = doc
        .current_page_mut()
        .items
        .iter_mut()
        .find(|it| it.id == item_id)
    else {
        return false;
    };

    // 自动判断是否需要旋 90° 以更好贴合格子方向
    if let Some(asset) = assets.get(&item.asset_id) {
        let cur_aspect = asset.effective_aspect(&item.adjust, item.rotation_quarter);
        let cell_aspect = avail.w / avail.h.max(1.0);
        let cur_fit = fit_area_ratio(cur_aspect, avail.w, avail.h);
        let rot_fit = fit_area_ratio(1.0 / cur_aspect.max(0.05), avail.w, avail.h);
        if rot_fit > cur_fit * 1.25 && ((cell_aspect > 1.15) != (cur_aspect > 1.15)) {
            item.rotation_quarter = (item.rotation_quarter + 1) % 4;
        }
    }

    let aspect = assets
        .get(&item.asset_id)
        .map(|a| a.effective_aspect(&item.adjust, item.rotation_quarter))
        .unwrap_or_else(|| (item.w_mm / item.h_mm.max(1.0)).max(0.1));

    let (fit_w, fit_h) = if let Some((rw, rh)) = ref_size {
        // 如果参考票据本身正好能放进本区域内，优先跟随参考票据外框大小（保持本票据纵横比不拉伸变形）
        if rw <= avail.w + 0.5 && rh <= avail.h + 0.5 {
            fit_rect_keep_aspect(aspect, rw, rh)
        } else {
            fit_rect_keep_aspect(aspect, avail.w, avail.h)
        }
    } else {
        fit_rect_keep_aspect(aspect, avail.w, avail.h)
    };

    item.fine_angle_deg = 0.0;
    item.w_mm = fit_w;
    item.h_mm = fit_h;
    item.x_mm = avail.x + (avail.w - fit_w) * 0.5;
    item.y_mm = avail.y + (avail.h - fit_h) * 0.5;
    true
}

/// 一键同步画布中已有其他票据的物理尺寸（保持当前中心位置不变，允许用户再自由拖放）
pub fn match_item_to_existing_size(
    doc: &mut DocumentState,
    assets: &HashMap<u64, SourceAsset>,
    item_id: u64,
) -> Option<(f32, f32)> {
    let ref_item = doc
        .current_page()
        .items
        .iter()
        .find(|it| it.id != item_id)
        .cloned()?;

    let item = doc
        .current_page_mut()
        .items
        .iter_mut()
        .find(|it| it.id == item_id)?;

    let cx = item.x_mm + item.w_mm * 0.5;
    let cy = item.y_mm + item.h_mm * 0.5;

    let (new_w, new_h) = if item.lock_aspect {
        let aspect = assets
            .get(&item.asset_id)
            .map(|a| a.effective_aspect(&item.adjust, item.rotation_quarter))
            .unwrap_or_else(|| (item.w_mm / item.h_mm.max(1.0)).max(0.1));
        fit_rect_keep_aspect(aspect, ref_item.w_mm, ref_item.h_mm)
    } else {
        (ref_item.w_mm, ref_item.h_mm)
    };

    item.w_mm = new_w;
    item.h_mm = new_h;
    item.x_mm = cx - new_w * 0.5;
    item.y_mm = cy - new_h * 0.5;
    Some((new_w, new_h))
}

/// 复制当前选中票据并直接放入当前页的下一个空拼版区域（若无空位则轻微偏移复制）
pub fn duplicate_item_to_next_empty_cell(
    doc: &mut DocumentState,
    assets: &HashMap<u64, SourceAsset>,
    item_id: u64,
) -> Option<(u64, Option<(usize, usize)>)> {
    let orig = doc
        .current_page()
        .items
        .iter()
        .find(|it| it.id == item_id)?
        .clone();

    let next_cell = if doc.current_page().has_grid_regions() {
        find_next_empty_cell(&doc.paper, doc.current_page(), item_id)
    } else {
        None
    };

    let new_id = doc.alloc_item_id();
    let mut cloned = orig;
    cloned.id = new_id;
    cloned.x_mm += 10.0;
    cloned.y_mm += 10.0;
    doc.current_page_mut().items.push(cloned);

    if let Some((r, c)) = next_cell {
        snap_item_to_grid_cell(doc, assets, new_id, r, c, true);
    }
    doc.select_single(new_id);
    Some((new_id, next_cell))
}

/// 拖拽移动时的智能吸附计算（纸张中心、页边距、拼版中分线、其他票据边缘）
pub fn compute_drag_snap(
    paper: &PaperConfig,
    page: &CanvasPage,
    moving_id: u64,
    proposed: RectMm,
    threshold_mm: f32,
) -> (f32, f32, Vec<SnapGuide>) {
    if !paper.snap_enabled {
        return (proposed.x, proposed.y, Vec::new());
    }

    let (pw, ph) = paper.size_mm();
    let pr = paper.printable_rect_mm();

    let mut x_targets = vec![0.0, pr.x, pw * 0.5, pr.right(), pw];
    let mut y_targets = vec![0.0, pr.y, ph * 0.5, pr.bottom(), ph];

    if page.split_cols > 1 {
        for c in 1..page.split_cols {
            x_targets.push(pw * (c as f32 / page.split_cols as f32));
        }
        for c in 0..page.split_cols {
            x_targets.push(pw * ((c as f32 + 0.5) / page.split_cols as f32));
        }
    }
    if page.split_rows > 1 {
        for r in 1..page.split_rows {
            y_targets.push(ph * (r as f32 / page.split_rows as f32));
        }
        for r in 0..page.split_rows {
            y_targets.push(ph * ((r as f32 + 0.5) / page.split_rows as f32));
        }
    }

    for other in &page.items {
        if other.id == moving_id {
            continue;
        }
        let r = other.rect_mm();
        x_targets.push(r.x);
        x_targets.push(r.center_x());
        x_targets.push(r.right());
        y_targets.push(r.y);
        y_targets.push(r.center_y());
        y_targets.push(r.bottom());
    }

    let mut best_dx: Option<(f32, f32)> = None; // (delta, guide_x)
    let x_anchors = [proposed.x, proposed.center_x(), proposed.right()];
    for &anchor in &x_anchors {
        for &target in &x_targets {
            let delta = target - anchor;
            if delta.abs() <= threshold_mm
                && best_dx.map_or(true, |(bd, _)| delta.abs() < bd.abs())
            {
                best_dx = Some((delta, target));
            }
        }
    }

    let mut best_dy: Option<(f32, f32)> = None; // (delta, guide_y)
    let y_anchors = [proposed.y, proposed.center_y(), proposed.bottom()];
    for &anchor in &y_anchors {
        for &target in &y_targets {
            let delta = target - anchor;
            if delta.abs() <= threshold_mm
                && best_dy.map_or(true, |(bd, _)| delta.abs() < bd.abs())
            {
                best_dy = Some((delta, target));
            }
        }
    }

    let mut guides = Vec::new();
    let final_x = if let Some((dx, gx)) = best_dx {
        guides.push(SnapGuide {
            is_vertical: true,
            pos_mm: gx,
        });
        proposed.x + dx
    } else {
        proposed.x
    };

    let final_y = if let Some((dy, gy)) = best_dy {
        guides.push(SnapGuide {
            is_vertical: false,
            pos_mm: gy,
        });
        proposed.y + dy
    } else {
        proposed.y
    };

    (final_x, final_y, guides)
}

pub fn fit_rect_keep_aspect(aspect: f32, max_w: f32, max_h: f32) -> (f32, f32) {
    let a = aspect.max(0.05);
    let mut w = max_w;
    let mut h = w / a;
    if h > max_h {
        h = max_h;
        w = h * a;
    }
    (w.max(5.0), h.max(5.0))
}

fn fit_area_ratio(aspect: f32, max_w: f32, max_h: f32) -> f32 {
    let (w, h) = fit_rect_keep_aspect(aspect, max_w, max_h);
    (w * h) / (max_w * max_h).max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fit_rect_keep_aspect() {
        let (w, h) = fit_rect_keep_aspect(2.0, 200.0, 150.0);
        assert!((w - 200.0).abs() < 0.01);
        assert!((h - 100.0).abs() < 0.01);

        let (w2, h2) = fit_rect_keep_aspect(0.5, 200.0, 150.0);
        assert!((w2 - 75.0).abs() < 0.01);
        assert!((h2 - 150.0).abs() < 0.01);
    }

    #[test]
    fn test_snap_to_paper_center() {
        let paper = PaperConfig::default(); // A4 210x297
        let page = CanvasPage::new(1, 1);
        let proposed = RectMm {
            x: 56.0, // center = 106.0, within 2.2mm of 105.0
            y: 100.0,
            w: 100.0,
            h: 60.0,
        };
        let (sx, _sy, guides) = compute_drag_snap(&paper, &page, 99, proposed, 2.5);
        assert!((sx - 55.0).abs() < 0.01);
        assert!(guides.iter().any(|g| g.is_vertical && (g.pos_mm - 105.0).abs() < 0.01));
    }

    #[test]
    fn test_binding_left_and_real_size_train_tickets_layout() {
        let mut doc = DocumentState::default();
        let assets = HashMap::new();
        for i in 1..=11u64 {
            doc.current_page_mut().items.push(CanvasItem {
                id: i,
                asset_id: i,
                label: format!("车票{i}"),
                x_mm: 10.0,
                y_mm: 10.0,
                w_mm: 86.0,
                h_mm: 54.0,
                rotation_quarter: 0,
                fine_angle_deg: 0.0,
                lock_aspect: true,
                adjust: Default::default(),
            });
        }
        // A4 可打印区 198×285mm，每张 86×54mm + 5mm 间距 => 2列×4行=8张/页（11张分2页）
        apply_layout_preset(&mut doc, &assets, LayoutPreset::TrainTicketsRealSize);
        assert_eq!(doc.pages.len(), 2);
        assert_eq!(doc.pages[0].items.len(), 8);
        assert_eq!(doc.pages[1].items.len(), 3);
        assert!((doc.pages[0].items[0].w_mm - 86.0).abs() < 0.1);
        assert!((doc.pages[0].items[0].h_mm - 54.0).abs() < 0.1);

        // 左侧装订留白 25mm + 2合1
        apply_layout_preset(&mut doc, &assets, LayoutPreset::InvoiceBindingLeftTwoUp);
        assert_eq!(doc.pages.len(), 6);
        assert!(doc.pages[0].items[0].x_mm >= 25.0);
    }

    #[test]
    fn test_snap_second_item_into_empty_grid_cell_matching_first() {
        let mut doc = DocumentState::default();
        let assets = HashMap::new();
        // 先放入票据 1 并套用 3×2 六宫格
        doc.current_page_mut().items.push(CanvasItem {
            id: 1,
            asset_id: 1,
            label: "车票1".to_string(),
            x_mm: 10.0,
            y_mm: 10.0,
            w_mm: 180.0,
            h_mm: 120.0,
            rotation_quarter: 0,
            fine_angle_deg: 0.0,
            lock_aspect: true,
            adjust: Default::default(),
        });
        apply_layout_preset(&mut doc, &assets, LayoutPreset::SixUpGrid3x2);
        let item1 = doc.current_page().items[0].clone();

        // 随后拖入大尺寸票据 2 落到页面中间
        doc.current_page_mut().items.push(CanvasItem {
            id: 2,
            asset_id: 2,
            label: "车票2".to_string(),
            x_mm: 12.5,
            y_mm: 99.0,
            w_mm: 180.1,
            h_mm: 120.0,
            rotation_quarter: 0,
            fine_angle_deg: 0.0,
            lock_aspect: true,
            adjust: Default::default(),
        });

        // 应找到第 1 行第 2 列 (0, 1) 空位
        let empty = find_next_empty_cell(&doc.paper, doc.current_page(), 2);
        assert_eq!(empty, Some((0, 1)));

        // 一键落入空位后，尺寸应与票据 1 完全一致，并落入右半页
        assert!(snap_item_to_grid_cell(&mut doc, &assets, 2, 0, 1, true));
        let item2 = doc.current_page().items[1].clone();
        assert!((item2.w_mm - item1.w_mm).abs() < 0.15);
        assert!((item2.h_mm - item1.h_mm).abs() < 0.15);
        assert!(item2.x_mm > 105.0);
        assert!((item2.y_mm - item1.y_mm).abs() < 0.15);
    }
}
