use std::collections::HashMap;

use egui::epaint::{Mesh, Vertex};
use egui::{
    Align2, Color32, ColorImage, Context, CursorIcon, FontId, Key, Painter, PointerButton, Pos2,
    Rect, Sense, Shape, Stroke, TextureHandle, TextureOptions, Ui, Vec2,
};

use crate::image_proc::{apply_tone_adjust, crop_and_rotate_rgba};
use crate::layout::{
    cell_index_for_point, compute_drag_snap, find_next_empty_cell, grid_cell_avail_rect,
    occupied_grid_cells, SnapGuide,
};
use crate::model::{CanvasItem, ColorMode, CutGuideStyle, DocumentState, RectMm, SourceAsset};

const ROTATE_HANDLE_OFFSET_PX: f32 = 28.0;
const ROTATE_HANDLE_RADIUS_PX: f32 = 11.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct PreviewTexKey {
    asset_id: u64,
    rotation_quarter: u8,
    fine_angle_tenths: i32,
    crop_l: i32,
    crop_t: i32,
    crop_r: i32,
    crop_b: i32,
    color_mode: ColorMode,
    brightness_pct: i32,
    contrast_pct: i32,
}

impl PreviewTexKey {
    fn from_item(item: &CanvasItem, global_color_override: Option<ColorMode>) -> Self {
        let (cl, ct, cr, cb) = item.adjust.clamped_crop();
        let (mode, b, c) = item.adjust.quantize_cache_key();
        // 自由旋转角度由 GPU 旋转四边形直接渲染，无需重建 CPU 位图纹理，保证拖拽旋转丝滑 60+ FPS
        Self {
            asset_id: item.asset_id,
            rotation_quarter: item.rotation_quarter % 4,
            fine_angle_tenths: 0,
            crop_l: (cl * 1000.0).round() as i32,
            crop_t: (ct * 1000.0).round() as i32,
            crop_r: (cr * 1000.0).round() as i32,
            crop_b: (cb * 1000.0).round() as i32,
            color_mode: global_color_override.unwrap_or(mode),
            brightness_pct: b,
            contrast_pct: c,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResizeHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl ResizeHandle {
    const ALL: &'static [ResizeHandle] = &[
        ResizeHandle::TopLeft,
        ResizeHandle::Top,
        ResizeHandle::TopRight,
        ResizeHandle::Right,
        ResizeHandle::BottomRight,
        ResizeHandle::Bottom,
        ResizeHandle::BottomLeft,
        ResizeHandle::Left,
    ];

    fn cursor(self, angle_deg: f32) -> CursorIcon {
        let base_deg = match self {
            ResizeHandle::Right | ResizeHandle::Left => 0.0,
            ResizeHandle::BottomRight | ResizeHandle::TopLeft => 45.0,
            ResizeHandle::Bottom | ResizeHandle::Top => 90.0,
            ResizeHandle::BottomLeft | ResizeHandle::TopRight => 135.0,
        };
        let eff = (base_deg + angle_deg).rem_euclid(180.0);
        if !(22.5..157.5).contains(&eff) {
            CursorIcon::ResizeHorizontal
        } else if eff < 67.5 {
            CursorIcon::ResizeNwSe
        } else if eff < 112.5 {
            CursorIcon::ResizeVertical
        } else {
            CursorIcon::ResizeNeSw
        }
    }

    fn is_corner(self) -> bool {
        matches!(
            self,
            ResizeHandle::TopLeft
                | ResizeHandle::TopRight
                | ResizeHandle::BottomRight
                | ResizeHandle::BottomLeft
        )
    }

    /// 返回在以图元中心为原点、宽 w 高 h 的局部坐标系中的坐标
    fn local_offset(self, w: f32, h: f32) -> (f32, f32) {
        let hw = w * 0.5;
        let hh = h * 0.5;
        match self {
            ResizeHandle::TopLeft => (-hw, -hh),
            ResizeHandle::Top => (0.0, -hh),
            ResizeHandle::TopRight => (hw, -hh),
            ResizeHandle::Right => (hw, 0.0),
            ResizeHandle::BottomRight => (hw, hh),
            ResizeHandle::Bottom => (0.0, hh),
            ResizeHandle::BottomLeft => (-hw, hh),
            ResizeHandle::Left => (-hw, 0.0),
        }
    }
}

#[derive(Debug, Clone)]
enum DragMode {
    Panning {
        start_pointer: Pos2,
        start_pan: Vec2,
    },
    MovingItems {
        primary_id: u64,
        start_mouse_mm: (f32, f32),
        initial_positions: Vec<(u64, f32, f32)>,
        primary_size: (f32, f32),
        primary_angle_deg: f32,
    },
    Resizing {
        item_id: u64,
        handle: ResizeHandle,
        start_mouse_mm: (f32, f32),
        initial_rect: RectMm,
        angle_deg: f32,
        effective_aspect: f32,
    },
    Rotating {
        item_id: u64,
        center_screen: Pos2,
        start_pointer_angle_deg: f32,
        initial_fine_angle_deg: f32,
        snapped_cardinal: bool,
    },
}

/// 画布右键菜单与蓝色边框悬浮快捷栏动作，由主应用统一执行并记录撤销历史
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasContextAction {
    AutoTrim(u64),
    RotateCw(u64),
    RotateCcw(u64),
    CenterBoth(u64),
    FitPrintable(u64),
    Duplicate(u64),
    DuplicateToNextEmptyCell(u64),
    SnapToNextEmptyCell(u64),
    SnapToCurrentCell(u64),
    SnapToGridCell(u64, usize, usize),
    MatchExistingSize(u64),
    Tile2Up(u64),
    Tile4Up(u64),
    BringToFront(u64),
    SendToBack(u64),
    Delete(u64),
}

pub struct CanvasOutput {
    /// 当用户开始拖拽/缩放/旋转修改文档时置 true，提示主程序先保存一次撤销快照
    pub push_undo_before_drag: bool,
    pub context_action: Option<CanvasContextAction>,
    pub request_open_files: bool,
    pub request_paste_clipboard: bool,
}

pub struct CanvasController {
    /// 缩放倍率：1.0 表示自动适配基准下的 100%，实际存储 px_per_mm
    pub px_per_mm: f32,
    /// 纸张中心相对于画布视口中心的偏移（屏幕像素）
    pub pan_px: Vec2,
    pub needs_fit: bool,
    drag_mode: Option<DragMode>,
    active_guides: Vec<SnapGuide>,
    tex_cache: HashMap<PreviewTexKey, TextureHandle>,
    context_menu_item: Option<u64>,
    /// 是否展开蓝色边框悬浮快捷条中的“选区域”网格选择器（绑定当前选中 item_id）
    region_picker_item: Option<u64>,
    /// 鼠标悬停在悬浮快捷条按钮或选区域格子上时，在画布纸面上高亮预览目标区域
    preview_highlight_cell: Option<(usize, usize)>,
}

impl Default for CanvasController {
    fn default() -> Self {
        Self {
            px_per_mm: 2.4,
            pan_px: Vec2::ZERO,
            needs_fit: true,
            drag_mode: None,
            active_guides: Vec::new(),
            tex_cache: HashMap::new(),
            context_menu_item: None,
            region_picker_item: None,
            preview_highlight_cell: None,
        }
    }
}

impl CanvasController {
    pub fn request_fit_view(&mut self) {
        self.needs_fit = true;
    }

    pub fn set_actual_100_percent(&mut self, pixels_per_point: f32) {
        // 标准屏幕约 96 DPI => 1 inch = 96 / ppp 逻辑像素 => 1 mm ≈ 3.7795 / ppp
        self.px_per_mm = (3.7795 / pixels_per_point.max(0.5)).clamp(0.5, 16.0);
        self.pan_px = Vec2::ZERO;
        self.needs_fit = false;
    }

    pub fn zoom_by(&mut self, factor: f32) {
        self.px_per_mm = (self.px_per_mm * factor).clamp(0.45, 18.0);
        self.needs_fit = false;
    }

    pub fn zoom_percent(&self) -> i32 {
        ((self.px_per_mm / 3.7795) * 100.0).round() as i32
    }

    pub fn prune_unused_textures(&mut self, active_asset_ids: &[u64]) {
        self.tex_cache
            .retain(|k, _| active_asset_ids.contains(&k.asset_id));
        if self.tex_cache.len() > 64 {
            self.tex_cache.clear();
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        doc: &mut DocumentState,
        assets: &HashMap<u64, SourceAsset>,
        global_color_override: Option<ColorMode>,
        undo_snapshot_slot: &mut Option<DocumentState>,
    ) -> CanvasOutput {
        let mut output = CanvasOutput {
            push_undo_before_drag: false,
            context_action: None,
            request_open_files: false,
            request_paste_clipboard: false,
        };

        let full_rect = ui.available_rect_before_wrap();
        let ruler_thickness = if doc.paper.show_rulers { 22.0 } else { 0.0 };
        let viewport_rect = Rect::from_min_max(
            Pos2::new(
                full_rect.left() + ruler_thickness,
                full_rect.top() + ruler_thickness,
            ),
            full_rect.max,
        );

        let (paper_w_mm, paper_h_mm) = doc.paper.size_mm();

        if self.needs_fit && viewport_rect.width() > 40.0 && viewport_rect.height() > 40.0 {
            let pad = 42.0;
            let sx = ((viewport_rect.width() - pad * 2.0) / paper_w_mm).max(0.45);
            let sy = ((viewport_rect.height() - pad * 2.0) / paper_h_mm).max(0.45);
            self.px_per_mm = sx.min(sy).clamp(0.45, 12.0);
            self.pan_px = Vec2::ZERO;
            self.needs_fit = false;
        }

        let response = ui.allocate_rect(full_rect, Sense::click_and_drag());
        let painter = ui.painter_at(full_rect);

        // 1. 绘图工作台背景色
        painter.rect_filled(full_rect, 0.0, Color32::from_rgb(228, 232, 239));

        // 2. 坐标映射函数：纸张毫米 <-> 屏幕像素
        let paper_rect_screen = self.paper_screen_rect(viewport_rect, paper_w_mm, paper_h_mm);
        let mm_to_screen = |x_mm: f32, y_mm: f32, pr: Rect, scale: f32| -> Pos2 {
            Pos2::new(pr.left() + x_mm * scale, pr.top() + y_mm * scale)
        };
        let screen_to_mm = |pos: Pos2, pr: Rect, scale: f32| -> (f32, f32) {
            ((pos.x - pr.left()) / scale, (pos.y - pr.top()) / scale)
        };

        // 3. 滚轮缩放（以指针位置为中心）
        if response.hovered() {
            let scroll_y = ui.input(|i| i.raw_scroll_delta.y);
            if scroll_y.abs() > 0.01 {
                if let Some(pointer_pos) = ui.input(|i| i.pointer.hover_pos()) {
                    let old_scale = self.px_per_mm;
                    let factor = if scroll_y > 0.0 { 1.12 } else { 1.0 / 1.12 };
                    let new_scale = (old_scale * factor).clamp(0.45, 18.0);
                    let (mm_x, mm_y) = screen_to_mm(pointer_pos, paper_rect_screen, old_scale);
                    self.px_per_mm = new_scale;
                    let new_paper_w = paper_w_mm * new_scale;
                    let new_paper_h = paper_h_mm * new_scale;
                    let center_before = viewport_rect.center() + self.pan_px;
                    let new_left = center_before.x - new_paper_w * 0.5;
                    let new_top = center_before.y - new_paper_h * 0.5;
                    let expected_x = new_left + mm_x * new_scale;
                    let expected_y = new_top + mm_y * new_scale;
                    self.pan_px.x += pointer_pos.x - expected_x;
                    self.pan_px.y += pointer_pos.y - expected_y;
                }
            }
        }

        // 重新计算缩放后的纸张屏幕区域
        let paper_rect = self.paper_screen_rect(viewport_rect, paper_w_mm, paper_h_mm);
        let scale = self.px_per_mm;
        let vp_painter = ui.painter_at(viewport_rect);

        // 4. 绘制真实纸张投影与纸面
        let shadow_rect = paper_rect.translate(Vec2::new(5.0, 7.0));
        vp_painter.rect_filled(shadow_rect, 2.0, Color32::from_rgba_unmultiplied(15, 23, 42, 32));
        vp_painter.rect_filled(paper_rect, 1.0, Color32::WHITE);
        vp_painter.rect_stroke(
            paper_rect,
            1.0,
            Stroke::new(1.0_f32, Color32::from_rgb(176, 186, 200)),
            egui::StrokeKind::Outside,
        );

        // 5. 可选 10mm 网格
        if doc.paper.show_grid {
            let grid_stroke =
                Stroke::new(0.6_f32, Color32::from_rgba_unmultiplied(148, 163, 184, 70));
            let mut x_mm = 10.0;
            while x_mm < paper_w_mm {
                let x = paper_rect.left() + x_mm * scale;
                vp_painter.line_segment(
                    [Pos2::new(x, paper_rect.top()), Pos2::new(x, paper_rect.bottom())],
                    grid_stroke,
                );
                x_mm += 10.0;
            }
            let mut y_mm = 10.0;
            while y_mm < paper_h_mm {
                let y = paper_rect.top() + y_mm * scale;
                vp_painter.line_segment(
                    [Pos2::new(paper_rect.left(), y), Pos2::new(paper_rect.right(), y)],
                    grid_stroke,
                );
                y_mm += 10.0;
            }
        }

        // 6. 可打印安全页边距虚线框
        if doc.paper.show_margins && doc.paper.margin_mm > 0.1 {
            let pr_mm = doc.paper.printable_rect_mm();
            let p0 = mm_to_screen(pr_mm.x, pr_mm.y, paper_rect, scale);
            let p1 = mm_to_screen(pr_mm.right(), pr_mm.bottom(), paper_rect, scale);
            draw_dashed_rect_ui(
                &vp_painter,
                Rect::from_min_max(p0, p1),
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(59, 130, 246, 110)),
                5.0,
                4.0,
            );
        }

        // 7. 渲染当前页上的所有票据/图片（通过旋转 Mesh 支持任意角度实时流畅预览）
        let page_items_snapshot = doc.current_page().items.clone();
        let split_rows = doc.current_page().split_rows;
        let split_cols = doc.current_page().split_cols;

        for item in &page_items_snapshot {
            let Some(asset) = assets.get(&item.asset_id) else {
                continue;
            };
            let tex = self.get_or_build_texture(ui.ctx(), item, asset, global_color_override);
            let corners = item_screen_corners(item, paper_rect, scale);
            draw_rotated_textured_quad(&vp_painter, tex.id(), corners, Color32::WHITE);

            // 若开启了票据边框裁切线，沿旋转后的四边实时预览
            if matches!(
                doc.paper.cut_guide_style,
                CutGuideStyle::ItemBorders | CutGuideStyle::Both
            ) {
                draw_dashed_quad_ui(
                    &vp_painter,
                    corners,
                    Stroke::new(1.0_f32, Color32::from_rgb(156, 163, 175)),
                    5.0,
                    4.0,
                );
            }
        }

        // 8. 拼版中分裁切虚线预览
        if matches!(
            doc.paper.cut_guide_style,
            CutGuideStyle::SplitLines | CutGuideStyle::Both
        ) {
            let cut_stroke =
                Stroke::new(1.1_f32, Color32::from_rgba_unmultiplied(120, 130, 145, 200));
            if split_rows > 1 {
                for r in 1..split_rows {
                    let y = paper_rect.top()
                        + paper_rect.height() * (r as f32 / split_rows as f32);
                    draw_dashed_line_ui(
                        &vp_painter,
                        Pos2::new(paper_rect.left(), y),
                        Pos2::new(paper_rect.right(), y),
                        cut_stroke,
                        6.0,
                        4.0,
                    );
                    vp_painter.text(
                        Pos2::new(paper_rect.left() + 6.0, y - 3.0),
                        Align2::LEFT_BOTTOM,
                        "-- 裁切线 --",
                        FontId::proportional(10.5),
                        Color32::from_rgb(120, 130, 145),
                    );
                }
            }
            if split_cols > 1 {
                for c in 1..split_cols {
                    let x = paper_rect.left()
                        + paper_rect.width() * (c as f32 / split_cols as f32);
                    draw_dashed_line_ui(
                        &vp_painter,
                        Pos2::new(x, paper_rect.top()),
                        Pos2::new(x, paper_rect.bottom()),
                        cut_stroke,
                        6.0,
                        4.0,
                    );
                }
            }
        }

        // 9. 空画布温馨引导卡片（可点击直接导入或粘贴）
        if page_items_snapshot.is_empty() {
            let center = paper_rect.center();
            let guide_box = Rect::from_center_size(
                center,
                Vec2::new(
                    (paper_rect.width() * 0.72).clamp(210.0, 360.0),
                    148.0,
                ),
            );
            draw_dashed_rect_ui(
                &vp_painter,
                guide_box,
                Stroke::new(1.4_f32, Color32::from_rgba_unmultiplied(59, 130, 246, 130)),
                7.0,
                5.0,
            );
            vp_painter.text(
                Pos2::new(center.x, center.y - 34.0),
                Align2::CENTER_CENTER,
                "拖入电子车票 / 发票 PDF / OFD / 图片",
                FontId::proportional(15.0),
                Color32::from_rgb(30, 41, 59),
            );
            vp_painter.text(
                Pos2::new(center.x, center.y - 8.0),
                Align2::CENTER_CENTER,
                "支持多文件批量拖入 · 截图后直接 Ctrl+V 粘贴",
                FontId::proportional(12.0),
                Color32::from_rgb(100, 116, 139),
            );
            vp_painter.text(
                Pos2::new(center.x, center.y + 18.0),
                Align2::CENTER_CENTER,
                "100% 本地离线 · 零会员 · 零水印 · 原生精准打印",
                FontId::proportional(11.5),
                Color32::from_rgb(14, 116, 144),
            );

            // 空画布快捷按钮叠层
            let btn_area = Rect::from_center_size(
                Pos2::new(center.x, center.y + 48.0),
                Vec2::new(220.0, 28.0),
            );
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(btn_area), |ui| {
                ui.horizontal_centered(|ui| {
                    if ui.button("📂 选择票据文件").clicked() {
                        output.request_open_files = true;
                    }
                    if ui.button("📋 粘贴截图").clicked() {
                        output.request_paste_clipboard = true;
                    }
                });
            });
        }

        // 10. 选中蓝色边框、8 个缩放手柄、蓝色自由旋转示意按钮与实时尺寸/角度标签
        let primary_sel = doc.primary_selected_id();
        let hover_pos = ui.input(|i| i.pointer.hover_pos());
        let active_rotating_info = match &self.drag_mode {
            Some(DragMode::Rotating {
                item_id,
                snapped_cardinal,
                ..
            }) => Some((*item_id, *snapped_cardinal)),
            _ => None,
        };

        for item in &page_items_snapshot {
            if !doc.is_selected(item.id) {
                continue;
            }
            let corners = item_screen_corners(item, paper_rect, scale);
            let is_primary = Some(item.id) == primary_sel;
            let border_color = if is_primary {
                Color32::from_rgb(37, 99, 235)
            } else {
                Color32::from_rgb(96, 165, 250)
            };

            // 绘制旋转后的蓝色选中边框
            let stroke_w = if is_primary { 1.8_f32 } else { 1.2_f32 };
            for i in 0..4 {
                vp_painter.line_segment(
                    [corners[i], corners[(i + 1) % 4]],
                    Stroke::new(stroke_w, border_color),
                );
            }

            if is_primary {
                // 8 个缩放控点（随票据一同旋转）
                for handle in ResizeHandle::ALL {
                    let hp = item_handle_screen_pos(item, *handle, paper_rect, scale);
                    let hrect = Rect::from_center_size(hp, Vec2::splat(8.5));
                    vp_painter.rect_filled(hrect, 1.5, Color32::WHITE);
                    vp_painter.rect_stroke(
                        hrect,
                        1.5,
                        Stroke::new(1.5_f32, border_color),
                        egui::StrokeKind::Inside,
                    );
                }

                // 蓝色鼠标自由旋转示意按钮（位于边框外侧延长杆末端；若顶部靠近标尺则自动贴心翻转到底部）
                let (stem_anchor, rot_center, flipped_bottom) =
                    item_rotate_handle_geometry(item, paper_rect, scale, viewport_rect);
                let is_rotating_this = active_rotating_info
                    .map(|(id, _)| id == item.id)
                    .unwrap_or(false);
                let is_hover_rot = hover_pos
                    .map(|p| p.distance(rot_center) <= ROTATE_HANDLE_RADIUS_PX + 4.0)
                    .unwrap_or(false);

                // 蓝色连接短杆
                vp_painter.line_segment(
                    [stem_anchor, rot_center],
                    Stroke::new(1.6_f32, border_color),
                );

                // 正在旋转时，额外绘制从中心到旋转手柄的浅蓝辅助参考线
                if is_rotating_this {
                    let center_screen = mm_to_screen(
                        item.x_mm + item.w_mm * 0.5,
                        item.y_mm + item.h_mm * 0.5,
                        paper_rect,
                        scale,
                    );
                    draw_dashed_line_ui(
                        &vp_painter,
                        center_screen,
                        rot_center,
                        Stroke::new(1.1_f32, Color32::from_rgba_unmultiplied(37, 99, 235, 160)),
                        4.0,
                        3.0,
                    );
                }

                // 蓝色圆形旋转按钮 + 悬停光晕 + 白色高清矢量旋转箭头图标
                if is_hover_rot || is_rotating_this {
                    vp_painter.circle_filled(
                        rot_center,
                        ROTATE_HANDLE_RADIUS_PX + 3.5,
                        Color32::from_rgba_unmultiplied(37, 99, 235, 45),
                    );
                }
                let btn_fill = if is_rotating_this {
                    Color32::from_rgb(29, 78, 216)
                } else if is_hover_rot {
                    Color32::from_rgb(59, 130, 246)
                } else {
                    Color32::from_rgb(37, 99, 235)
                };
                vp_painter.circle_filled(rot_center, ROTATE_HANDLE_RADIUS_PX, btn_fill);
                vp_painter.circle_stroke(
                    rot_center,
                    ROTATE_HANDLE_RADIUS_PX,
                    Stroke::new(1.5_f32, Color32::WHITE),
                );
                draw_rotate_arrow_icon(&vp_painter, rot_center, ROTATE_HANDLE_RADIUS_PX * 0.56);

                // 悬停或拖动旋转按钮时显示操作提示 / 实时角度徽章
                if is_rotating_this {
                    let snapped = active_rotating_info.map(|(_, s)| s).unwrap_or(false);
                    let angle_txt = if snapped {
                        format!("{:.0}°（已吸附）", item.fine_angle_deg)
                    } else {
                        format!("{:.1}°", item.fine_angle_deg)
                    };
                    let pill_pos = Pos2::new(rot_center.x + 48.0, rot_center.y);
                    draw_floating_pill(
                        &vp_painter,
                        pill_pos,
                        &angle_txt,
                        Color32::from_rgb(37, 99, 235),
                    );
                } else if is_hover_rot {
                    let tip_y = if flipped_bottom {
                        rot_center.y + 22.0
                    } else {
                        rot_center.y - 22.0
                    };
                    draw_floating_pill(
                        &vp_painter,
                        Pos2::new(rot_center.x, tip_y),
                        "拖动自由旋转 · Shift 15°步进 · 双击归零",
                        Color32::from_rgba_unmultiplied(15, 23, 42, 225),
                    );
                }

                // 实时物理尺寸与角度悬浮徽章（自动避开旋转按钮所在侧）
                let min_y = corners.iter().map(|c| c.y).fold(f32::INFINITY, f32::min);
                let max_y = corners.iter().map(|c| c.y).fold(f32::NEG_INFINITY, f32::max);
                let center_x = (corners[0].x + corners[2].x) * 0.5;
                let dim_text = if item.fine_angle_deg.abs() > 0.05 {
                    format!(
                        "{:.1} × {:.1} mm · {:.1}°",
                        item.w_mm, item.h_mm, item.fine_angle_deg
                    )
                } else {
                    format!(
                        "{:.1} × {:.1} mm  ({:.1}, {:.1})",
                        item.w_mm, item.h_mm, item.x_mm, item.y_mm
                    )
                };
                let badge_y = if flipped_bottom {
                    min_y - 16.0
                } else {
                    max_y + 16.0
                };
                draw_floating_pill(
                    &vp_painter,
                    Pos2::new(center_x, badge_y),
                    &dim_text,
                    Color32::from_rgba_unmultiplied(15, 23, 42, 215),
                );
            }
        }

        // 11. 拖拽吸附参考线与悬停目标拼版区域高亮预览
        if let Some((hr, hc)) = self.preview_highlight_cell {
            if doc.current_page().has_grid_regions() {
                let avail = grid_cell_avail_rect(&doc.paper, doc.current_page(), hr, hc);
                let target_rect = Rect::from_min_max(
                    mm_to_screen(avail.x, avail.y, paper_rect, scale),
                    mm_to_screen(avail.right(), avail.bottom(), paper_rect, scale),
                );
                vp_painter.rect_filled(
                    target_rect,
                    3.0,
                    Color32::from_rgba_unmultiplied(37, 99, 235, 36),
                );
                draw_dashed_rect_ui(
                    &vp_painter,
                    target_rect,
                    Stroke::new(1.8_f32, Color32::from_rgb(37, 99, 235)),
                    6.0,
                    4.0,
                );
                draw_floating_pill(
                    &vp_painter,
                    target_rect.center(),
                    &format!("目标区域：第{}行 第{}列", hr + 1, hc + 1),
                    Color32::from_rgba_unmultiplied(37, 99, 235, 225),
                );
            }
        }

        for g in &self.active_guides {
            let snap_stroke = Stroke::new(1.2_f32, Color32::from_rgb(14, 165, 233));
            if g.is_vertical {
                let x = paper_rect.left() + g.pos_mm * scale;
                vp_painter.line_segment(
                    [Pos2::new(x, paper_rect.top()), Pos2::new(x, paper_rect.bottom())],
                    snap_stroke,
                );
            } else {
                let y = paper_rect.top() + g.pos_mm * scale;
                vp_painter.line_segment(
                    [Pos2::new(paper_rect.left(), y), Pos2::new(paper_rect.right(), y)],
                    snap_stroke,
                );
            }
        }

        // 11.5 选中票据的蓝色边框悬浮快捷工具条（一键入空区域 / 同步已有大小 / 适配本区边距 / 选区域定位）
        self.preview_highlight_cell = None;
        let mut overlay_rects: Vec<Rect> = Vec::new();
        if self.drag_mode.is_none() {
            if let Some(sel_item) = doc.find_selected_item().cloned() {
                if self.region_picker_item != Some(sel_item.id) {
                    self.region_picker_item = None;
                }
                let has_grid = doc.current_page().has_grid_regions();
                let has_other_items = doc.current_page().items.len() > 1;
                if has_grid || has_other_items {
                    let corners = item_screen_corners(&sel_item, paper_rect, scale);
                    let (_, _, flipped_bottom) =
                        item_rotate_handle_geometry(&sel_item, paper_rect, scale, viewport_rect);
                    let min_y = corners.iter().map(|c| c.y).fold(f32::INFINITY, f32::min);
                    let max_y = corners.iter().map(|c| c.y).fold(f32::NEG_INFINITY, f32::max);
                    let center_x = (corners[0].x + corners[2].x) * 0.5;

                    let bar_y = if flipped_bottom {
                        (min_y - 54.0).max(viewport_rect.top() + 8.0)
                    } else {
                        let prefer_bottom = max_y + 34.0;
                        if prefer_bottom + 36.0 <= viewport_rect.bottom() {
                            prefer_bottom
                        } else {
                            (min_y - 54.0).max(viewport_rect.top() + 8.0)
                        }
                    };
                    let bar_x = center_x.clamp(
                        viewport_rect.left() + 185.0,
                        (viewport_rect.right() - 185.0).max(viewport_rect.left() + 185.0),
                    );

                    let next_empty = if has_grid {
                        find_next_empty_cell(&doc.paper, doc.current_page(), sel_item.id)
                    } else {
                        None
                    };
                    let cur_cell = if has_grid {
                        Some(cell_index_for_point(
                            &doc.paper,
                            doc.current_page(),
                            sel_item.x_mm + sel_item.w_mm * 0.5,
                            sel_item.y_mm + sel_item.h_mm * 0.5,
                        ))
                    } else {
                        None
                    };

                    let area_resp = egui::Area::new(egui::Id::new("selection_quick_bar"))
                        .order(egui::Order::Foreground)
                        .pivot(Align2::CENTER_TOP)
                        .fixed_pos(Pos2::new(bar_x, bar_y))
                        .show(ui.ctx(), |ui| {
                            egui::Frame::default()
                                .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 246))
                                .corner_radius(egui::CornerRadius::same(7))
                                .stroke(Stroke::new(1.2_f32, Color32::from_rgb(59, 130, 246)))
                                .shadow(egui::Shadow {
                                    offset: [0, 3],
                                    blur: 10,
                                    spread: 0,
                                    color: Color32::from_rgba_unmultiplied(15, 23, 42, 34),
                                })
                                .inner_margin(egui::Margin::symmetric(6, 4))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);

                                        if has_grid {
                                            let empty_label = match next_empty {
                                                Some((r, c)) => {
                                                    format!("入空区({}-{})", r + 1, c + 1)
                                                }
                                                None => "入空区(已满)".to_string(),
                                            };
                                            let r_empty = ui
                                                .add_enabled(
                                                    next_empty.is_some(),
                                                    egui::Button::new(
                                                        egui::RichText::new(empty_label)
                                                            .size(11.0)
                                                            .color(if next_empty.is_some() {
                                                                Color32::WHITE
                                                            } else {
                                                                Color32::from_rgb(148, 163, 184)
                                                            }),
                                                    )
                                                    .fill(if next_empty.is_some() {
                                                        Color32::from_rgb(37, 99, 235)
                                                    } else {
                                                        Color32::from_rgb(241, 245, 249)
                                                    }),
                                                )
                                                .on_hover_text(
                                                    "一键缩放并放入画布中下一个空闲拼版区域，自动匹配已有大小与区域边距",
                                                );
                                            if r_empty.hovered() {
                                                self.preview_highlight_cell = next_empty;
                                            }
                                            if r_empty.clicked() {
                                                output.context_action = Some(
                                                    CanvasContextAction::SnapToNextEmptyCell(
                                                        sel_item.id,
                                                    ),
                                                );
                                                self.region_picker_item = None;
                                            }

                                            let r_cur = ui
                                                .add(egui::Button::new(
                                                    egui::RichText::new("适配本区").size(11.0),
                                                ))
                                                .on_hover_text(
                                                    "保留在当前所在区域内，一键对齐该区域的页边距与安全大小",
                                                );
                                            if r_cur.hovered() {
                                                self.preview_highlight_cell = cur_cell;
                                            }
                                            if r_cur.clicked() {
                                                output.context_action = Some(
                                                    CanvasContextAction::SnapToCurrentCell(
                                                        sel_item.id,
                                                    ),
                                                );
                                                self.region_picker_item = None;
                                            }

                                            let picker_open =
                                                self.region_picker_item == Some(sel_item.id);
                                            let r_pick = ui
                                                .add(egui::Button::new(
                                                    egui::RichText::new(if picker_open {
                                                        "选区域 ▲"
                                                    } else {
                                                        "选区域 ▼"
                                                    })
                                                    .size(11.0),
                                                ))
                                                .on_hover_text(
                                                    "展开迷你网格，点击任意区域让该票据一键进入指定位置",
                                                );
                                            if r_pick.clicked() {
                                                self.region_picker_item = if picker_open {
                                                    None
                                                } else {
                                                    Some(sel_item.id)
                                                };
                                            }
                                        }

                                        if has_other_items {
                                            let r_size = ui
                                                .add(egui::Button::new(
                                                    egui::RichText::new("同已有大小").size(11.0),
                                                ))
                                                .on_hover_text(
                                                    "一键同步画布中已有票据的物理尺寸，保留当前位置可继续自由拖拽",
                                                );
                                            if r_size.clicked() {
                                                output.context_action = Some(
                                                    CanvasContextAction::MatchExistingSize(
                                                        sel_item.id,
                                                    ),
                                                );
                                            }
                                        }

                                        if has_grid {
                                            let r_dup = ui
                                                .add(egui::Button::new(
                                                    egui::RichText::new("复制→下格").size(11.0),
                                                ))
                                                .on_hover_text("复制一份并直接放入下一个空区域");
                                            if r_dup.hovered() {
                                                self.preview_highlight_cell = next_empty;
                                            }
                                            if r_dup.clicked() {
                                                output.context_action = Some(
                                                    CanvasContextAction::DuplicateToNextEmptyCell(
                                                        sel_item.id,
                                                    ),
                                                );
                                                self.region_picker_item = None;
                                            }
                                        }
                                    });
                                });
                        });
                    overlay_rects.push(area_resp.response.rect);

                    // 展开迷你网格区域选择器（点击任意格一键飞入）
                    if has_grid && self.region_picker_item == Some(sel_item.id) {
                        let rows = doc.current_page().split_rows.max(1) as usize;
                        let cols = doc.current_page().split_cols.max(1) as usize;
                        let occupied =
                            occupied_grid_cells(&doc.paper, doc.current_page(), Some(sel_item.id));
                        let popup_pos = Pos2::new(
                            area_resp.response.rect.center().x,
                            area_resp.response.rect.bottom() + 4.0,
                        );
                        let pop_resp = egui::Area::new(egui::Id::new("selection_region_picker"))
                            .order(egui::Order::Foreground)
                            .pivot(Align2::CENTER_TOP)
                            .fixed_pos(popup_pos)
                            .show(ui.ctx(), |ui| {
                                egui::Frame::default()
                                    .fill(Color32::WHITE)
                                    .corner_radius(egui::CornerRadius::same(7))
                                    .stroke(Stroke::new(1.2_f32, Color32::from_rgb(59, 130, 246)))
                                    .shadow(egui::Shadow {
                                        offset: [0, 4],
                                        blur: 12,
                                        spread: 0,
                                        color: Color32::from_rgba_unmultiplied(15, 23, 42, 42),
                                    })
                                    .inner_margin(egui::Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "点击目标区域（{}行 × {}列）",
                                                rows, cols
                                            ))
                                            .size(11.0)
                                            .color(Color32::from_rgb(51, 65, 85)),
                                        );
                                        ui.add_space(4.0);
                                        for r in 0..rows {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                                for c in 0..cols {
                                                    let is_occ = occupied[r][c];
                                                    let is_cur = cur_cell == Some((r, c));
                                                    let tag = if is_occ {
                                                        format!("{}-{} 已有", r + 1, c + 1)
                                                    } else if is_cur {
                                                        format!("{}-{} 当前", r + 1, c + 1)
                                                    } else {
                                                        format!("{}-{} 空", r + 1, c + 1)
                                                    };
                                                    let bg = if is_cur {
                                                        Color32::from_rgb(219, 234, 254)
                                                    } else if is_occ {
                                                        Color32::from_rgb(226, 232, 240)
                                                    } else {
                                                        Color32::from_rgb(248, 250, 252)
                                                    };
                                                    let stroke_c = if is_cur {
                                                        Color32::from_rgb(37, 99, 235)
                                                    } else {
                                                        Color32::from_rgb(148, 163, 184)
                                                    };
                                                    let cell_btn = egui::Button::new(
                                                        egui::RichText::new(tag)
                                                            .size(10.5)
                                                            .color(Color32::from_rgb(15, 23, 42)),
                                                    )
                                                    .fill(bg)
                                                    .stroke(Stroke::new(1.0_f32, stroke_c))
                                                    .min_size(Vec2::new(56.0, 24.0));
                                                    let resp = ui.add(cell_btn);
                                                    if resp.hovered() {
                                                        self.preview_highlight_cell = Some((r, c));
                                                    }
                                                    if resp.clicked() {
                                                        output.context_action = Some(
                                                            CanvasContextAction::SnapToGridCell(
                                                                sel_item.id,
                                                                r,
                                                                c,
                                                            ),
                                                        );
                                                        self.region_picker_item = None;
                                                    }
                                                }
                                            });
                                        }
                                    });
                            });
                        overlay_rects.push(pop_resp.response.rect);
                    }
                }
            } else {
                self.region_picker_item = None;
            }
        }

        // 12. 鼠标交互处理（选择、拖拽、8 控点缩放、蓝色旋转按钮自由旋转、平移、右键菜单）
        self.handle_pointer_interaction(
            ui,
            &response,
            viewport_rect,
            paper_rect,
            scale,
            doc,
            assets,
            undo_snapshot_slot,
            &overlay_rects,
            &mut output,
        );

        // 13. 绘制右键菜单
        if let Some(target_id) = self.context_menu_item {
            let mut close_menu = false;
            response.context_menu(|ui| {
                ui.set_min_width(170.0);
                if ui.button("一键智能去白边").clicked() {
                    output.context_action = Some(CanvasContextAction::AutoTrim(target_id));
                    close_menu = true;
                    ui.close_menu();
                }
                if doc.current_page().has_grid_regions() {
                    if ui.button("一键进入下一个空拼版区域").clicked() {
                        output.context_action =
                            Some(CanvasContextAction::SnapToNextEmptyCell(target_id));
                        close_menu = true;
                        ui.close_menu();
                    }
                    if ui.button("适配并居中到当前所在区域").clicked() {
                        output.context_action =
                            Some(CanvasContextAction::SnapToCurrentCell(target_id));
                        close_menu = true;
                        ui.close_menu();
                    }
                }
                if doc.current_page().items.len() > 1
                    && ui.button("同步画布中已有票据大小").clicked()
                {
                    output.context_action = Some(CanvasContextAction::MatchExistingSize(target_id));
                    close_menu = true;
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("顺时针旋转 90°  (R)").clicked() {
                    output.context_action = Some(CanvasContextAction::RotateCw(target_id));
                    close_menu = true;
                    ui.close_menu();
                }
                if ui.button("逆时针旋转 90°").clicked() {
                    output.context_action = Some(CanvasContextAction::RotateCcw(target_id));
                    close_menu = true;
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("居中对齐到纸张").clicked() {
                    output.context_action = Some(CanvasContextAction::CenterBoth(target_id));
                    close_menu = true;
                    ui.close_menu();
                }
                if ui.button("等比铺满可打印区").clicked() {
                    output.context_action = Some(CanvasContextAction::FitPrintable(target_id));
                    close_menu = true;
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("复制一份  (Ctrl+D)").clicked() {
                    output.context_action = Some(CanvasContextAction::Duplicate(target_id));
                    close_menu = true;
                    ui.close_menu();
                }
                if ui.button("复制平铺 2 份（上下）").clicked() {
                    output.context_action = Some(CanvasContextAction::Tile2Up(target_id));
                    close_menu = true;
                    ui.close_menu();
                }
                if ui.button("复制平铺 4 份（2×2）").clicked() {
                    output.context_action = Some(CanvasContextAction::Tile4Up(target_id));
                    close_menu = true;
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("移至顶层").clicked() {
                    output.context_action = Some(CanvasContextAction::BringToFront(target_id));
                    close_menu = true;
                    ui.close_menu();
                }
                if ui.button("移至底层").clicked() {
                    output.context_action = Some(CanvasContextAction::SendToBack(target_id));
                    close_menu = true;
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("删除此票据  (Del)").clicked() {
                    output.context_action = Some(CanvasContextAction::Delete(target_id));
                    close_menu = true;
                    ui.close_menu();
                }
            });
            if close_menu {
                self.context_menu_item = None;
            }
        }

        // 14. 绘制顶部和左侧毫米标尺
        if doc.paper.show_rulers {
            draw_rulers(
                &painter,
                full_rect,
                viewport_rect,
                paper_rect,
                scale,
                paper_w_mm,
                paper_h_mm,
                hover_pos,
            );
        }

        // 15. 纸张左下角规格标签
        let info_str = format!(
            "{} {} · {:.0}×{:.0} mm · 缩放 {}%",
            doc.paper.preset.short_name(),
            doc.paper.orientation.label(),
            paper_w_mm,
            paper_h_mm,
            self.zoom_percent()
        );
        vp_painter.text(
            Pos2::new(viewport_rect.left() + 10.0, viewport_rect.bottom() - 8.0),
            Align2::LEFT_BOTTOM,
            info_str,
            FontId::proportional(11.5),
            Color32::from_rgb(71, 85, 105),
        );

        output
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_pointer_interaction(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        viewport_rect: Rect,
        paper_rect: Rect,
        scale: f32,
        doc: &mut DocumentState,
        assets: &HashMap<u64, SourceAsset>,
        undo_snapshot_slot: &mut Option<DocumentState>,
        overlay_rects: &[Rect],
        output: &mut CanvasOutput,
    ) {
        let pointer_in_overlay = |pos: Pos2| -> bool {
            overlay_rects.iter().any(|r| r.contains(pos))
        };

        let space_down = ui.input(|i| i.key_down(Key::Space));
        let ctrl_or_shift = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
        let shift_down = ui.input(|i| i.modifiers.shift);
        let alt_down = ui.input(|i| i.modifiers.alt);

        let screen_to_mm = |pos: Pos2| -> (f32, f32) {
            ((pos.x - paper_rect.left()) / scale, (pos.y - paper_rect.top()) / scale)
        };

        // 悬停光标提示（若指针在悬浮快捷栏上则交给按钮自行处理）
        if self.drag_mode.is_none() {
            if let Some(pos) = response.hover_pos() {
                if !pointer_in_overlay(pos) {
                    if space_down {
                        ui.ctx().set_cursor_icon(CursorIcon::Grab);
                    } else if hit_test_rotate_handle(doc, pos, paper_rect, scale, viewport_rect)
                        .is_some()
                    {
                        ui.ctx().set_cursor_icon(CursorIcon::Grab);
                    } else if let Some((_, handle, angle_deg)) =
                        hit_test_handles(doc, pos, paper_rect, scale)
                    {
                        ui.ctx().set_cursor_icon(handle.cursor(angle_deg));
                    } else if hit_test_item(doc, screen_to_mm(pos)).is_some() {
                        ui.ctx().set_cursor_icon(CursorIcon::Move);
                    }
                }
            }
        }

        // 右键选中并记录右键菜单目标
        if response.secondary_clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                let mm = screen_to_mm(pos);
                if let Some(id) = hit_test_item(doc, mm) {
                    if !doc.is_selected(id) {
                        doc.select_single(id);
                    }
                    self.context_menu_item = Some(id);
                } else {
                    self.context_menu_item = None;
                }
            }
        }

        // 双击蓝色旋转按钮直接归零角度；双击空白处自动适配窗口
        if response.double_clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                if pointer_in_overlay(pos) {
                    return;
                }
                if let Some(item_id) =
                    hit_test_rotate_handle(doc, pos, paper_rect, scale, viewport_rect)
                {
                    *undo_snapshot_slot = Some(doc.clone());
                    output.push_undo_before_drag = true;
                    if let Some(it) = doc
                        .current_page_mut()
                        .items
                        .iter_mut()
                        .find(|x| x.id == item_id)
                    {
                        it.fine_angle_deg = 0.0;
                    }
                    self.drag_mode = None;
                    return;
                } else if hit_test_item(doc, screen_to_mm(pos)).is_none() {
                    self.needs_fit = true;
                }
            }
        }

        // 鼠标按下开始交互
        let middle_down = ui.input(|i| i.pointer.button_pressed(PointerButton::Middle));
        let primary_pressed = ui.input(|i| i.pointer.button_pressed(PointerButton::Primary));

        if response.hovered() && middle_down {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                self.drag_mode = Some(DragMode::Panning {
                    start_pointer: pos,
                    start_pan: self.pan_px,
                });
            }
        } else if response.hovered() && primary_pressed {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                if pointer_in_overlay(pos) {
                    return;
                }
                self.region_picker_item = None;
                if space_down {
                    self.drag_mode = Some(DragMode::Panning {
                        start_pointer: pos,
                        start_pan: self.pan_px,
                    });
                } else if let Some(item_id) =
                    hit_test_rotate_handle(doc, pos, paper_rect, scale, viewport_rect)
                {
                    if let Some(item) = doc.current_page().items.iter().find(|it| it.id == item_id)
                    {
                        let center_screen = Pos2::new(
                            paper_rect.left() + (item.x_mm + item.w_mm * 0.5) * scale,
                            paper_rect.top() + (item.y_mm + item.h_mm * 0.5) * scale,
                        );
                        let start_angle_deg =
                            (pos.y - center_screen.y).atan2(pos.x - center_screen.x).to_degrees();
                        *undo_snapshot_slot = Some(doc.clone());
                        output.push_undo_before_drag = true;
                        self.drag_mode = Some(DragMode::Rotating {
                            item_id,
                            center_screen,
                            start_pointer_angle_deg: start_angle_deg,
                            initial_fine_angle_deg: item.fine_angle_deg,
                            snapped_cardinal: false,
                        });
                    }
                } else if let Some((item_id, handle, angle_deg)) =
                    hit_test_handles(doc, pos, paper_rect, scale)
                {
                    if let Some(item) = doc.current_page().items.iter().find(|it| it.id == item_id)
                    {
                        let aspect = assets
                            .get(&item.asset_id)
                            .map(|a| a.effective_aspect(&item.adjust, item.rotation_quarter))
                            .unwrap_or_else(|| (item.w_mm / item.h_mm.max(1.0)).max(0.05));
                        *undo_snapshot_slot = Some(doc.clone());
                        output.push_undo_before_drag = true;
                        self.drag_mode = Some(DragMode::Resizing {
                            item_id,
                            handle,
                            start_mouse_mm: screen_to_mm(pos),
                            initial_rect: item.rect_mm(),
                            angle_deg,
                            effective_aspect: aspect,
                        });
                    }
                } else {
                    let mm = screen_to_mm(pos);
                    if let Some(hit_id) = hit_test_item(doc, mm) {
                        if ctrl_or_shift {
                            doc.toggle_select(hit_id);
                        } else if !doc.is_selected(hit_id) {
                            doc.select_single(hit_id);
                        }

                        if doc.is_selected(hit_id) {
                            let initial_positions: Vec<(u64, f32, f32)> = doc
                                .current_page()
                                .items
                                .iter()
                                .filter(|it| doc.is_selected(it.id))
                                .map(|it| (it.id, it.x_mm, it.y_mm))
                                .collect();
                            let (primary_size, primary_angle_deg) = doc
                                .current_page()
                                .items
                                .iter()
                                .find(|it| it.id == hit_id)
                                .map(|it| ((it.w_mm, it.h_mm), it.fine_angle_deg))
                                .unwrap_or(((50.0, 50.0), 0.0));
                            *undo_snapshot_slot = Some(doc.clone());
                            output.push_undo_before_drag = true;
                            self.drag_mode = Some(DragMode::MovingItems {
                                primary_id: hit_id,
                                start_mouse_mm: mm,
                                initial_positions,
                                primary_size,
                                primary_angle_deg,
                            });
                        }
                    } else if !ctrl_or_shift {
                        doc.selected_ids.clear();
                    }
                }
            }
        }

        // 拖拽进行中
        let any_pointer_down = ui.input(|i| {
            i.pointer.button_down(PointerButton::Primary)
                || i.pointer.button_down(PointerButton::Middle)
        });

        if !any_pointer_down {
            self.drag_mode = None;
            self.active_guides.clear();
            return;
        }

        if let Some(mode) = self.drag_mode.clone() {
            if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                match mode {
                    DragMode::Panning {
                        start_pointer,
                        start_pan,
                    } => {
                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                        self.pan_px = start_pan + (pos - start_pointer);
                    }
                    DragMode::MovingItems {
                        primary_id,
                        start_mouse_mm,
                        initial_positions,
                        primary_size,
                        primary_angle_deg,
                    } => {
                        ui.ctx().set_cursor_icon(CursorIcon::Move);
                        let cur_mm = screen_to_mm(pos);
                        let raw_dx = cur_mm.0 - start_mouse_mm.0;
                        let raw_dy = cur_mm.1 - start_mouse_mm.1;

                        let primary_init = initial_positions
                            .iter()
                            .find(|(id, _, _)| *id == primary_id)
                            .map(|(_, x, y)| (*x, *y))
                            .unwrap_or((0.0, 0.0));

                        let proposed_aabb = rotated_aabb_mm(
                            primary_init.0 + raw_dx,
                            primary_init.1 + raw_dy,
                            primary_size.0,
                            primary_size.1,
                            primary_angle_deg,
                        );
                        let init_aabb = rotated_aabb_mm(
                            primary_init.0,
                            primary_init.1,
                            primary_size.0,
                            primary_size.1,
                            primary_angle_deg,
                        );

                        let threshold_mm = (7.0 / scale).clamp(1.2, 4.0);
                        let (snapped_aabb_x, snapped_aabb_y, guides) = compute_drag_snap(
                            &doc.paper,
                            doc.current_page(),
                            primary_id,
                            proposed_aabb,
                            threshold_mm,
                        );
                        let final_dx = snapped_aabb_x - init_aabb.x;
                        let final_dy = snapped_aabb_y - init_aabb.y;
                        self.active_guides = guides;

                        let page = doc.current_page_mut();
                        for (id, ix, iy) in &initial_positions {
                            if let Some(item) = page.items.iter_mut().find(|it| it.id == *id) {
                                item.x_mm = ix + final_dx;
                                item.y_mm = iy + final_dy;
                            }
                        }
                    }
                    DragMode::Resizing {
                        item_id,
                        handle,
                        start_mouse_mm,
                        initial_rect,
                        angle_deg,
                        effective_aspect,
                    } => {
                        ui.ctx().set_cursor_icon(handle.cursor(angle_deg));
                        let cur_mm = screen_to_mm(pos);
                        let world_dx = cur_mm.0 - start_mouse_mm.0;
                        let world_dy = cur_mm.1 - start_mouse_mm.1;

                        let page = doc.current_page_mut();
                        if let Some(item) = page.items.iter_mut().find(|it| it.id == item_id) {
                            // 按住 Shift 临时反转锁定比例状态
                            let keep_aspect = if handle.is_corner() {
                                item.lock_aspect ^ shift_down
                            } else {
                                shift_down
                            };
                            let new_rect = compute_rotated_resized_rect(
                                initial_rect,
                                angle_deg,
                                handle,
                                world_dx,
                                world_dy,
                                keep_aspect,
                                effective_aspect,
                            );
                            item.set_rect_mm(new_rect);
                        }
                    }
                    DragMode::Rotating {
                        item_id,
                        center_screen,
                        start_pointer_angle_deg,
                        initial_fine_angle_deg,
                        ..
                    } => {
                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                        let cur_angle_deg = (pos.y - center_screen.y)
                            .atan2(pos.x - center_screen.x)
                            .to_degrees();
                        let delta = cur_angle_deg - start_pointer_angle_deg;
                        let mut next_angle = normalize_angle_deg(initial_fine_angle_deg + delta);
                        let mut snapped = false;

                        if shift_down {
                            // 按住 Shift：15° 整步进
                            next_angle = normalize_angle_deg((next_angle / 15.0).round() * 15.0);
                            snapped = true;
                        } else if !alt_down {
                            // 默认在 0° / ±90° / ±180° 附近 ±2.5° 轻度磁吸，按住 Alt 可关闭磁吸任意微调
                            for &cardinal in &[0.0_f32, 90.0, -90.0, 180.0, -180.0] {
                                if (next_angle - cardinal).abs() <= 2.5 {
                                    next_angle = if cardinal == -180.0 { 180.0 } else { cardinal };
                                    snapped = true;
                                    break;
                                }
                            }
                        }

                        if let Some(DragMode::Rotating {
                            snapped_cardinal, ..
                        }) = self.drag_mode.as_mut()
                        {
                            *snapped_cardinal = snapped;
                        }

                        if let Some(item) = doc
                            .current_page_mut()
                            .items
                            .iter_mut()
                            .find(|it| it.id == item_id)
                        {
                            item.fine_angle_deg = next_angle;
                        }
                    }
                }
            }
        }
    }

    fn paper_screen_rect(&self, viewport: Rect, paper_w_mm: f32, paper_h_mm: f32) -> Rect {
        let size = Vec2::new(paper_w_mm * self.px_per_mm, paper_h_mm * self.px_per_mm);
        Rect::from_center_size(viewport.center() + self.pan_px, size)
    }

    fn get_or_build_texture(
        &mut self,
        ctx: &Context,
        item: &CanvasItem,
        asset: &SourceAsset,
        global_color_override: Option<ColorMode>,
    ) -> TextureHandle {
        let key = PreviewTexKey::from_item(item, global_color_override);
        if let Some(tex) = self.tex_cache.get(&key) {
            return tex.clone();
        }

        // 自由旋转角度由 GPU 旋转四边形处理，预览纹理本身只做裁剪、90°无损旋转与色调调节
        let cropped_rot =
            crop_and_rotate_rgba(&asset.rgba_preview, &item.adjust, item.rotation_quarter, 0.0);
        let toned = apply_tone_adjust(&cropped_rot, &item.adjust, global_color_override);
        let size = [toned.width() as usize, toned.height() as usize];
        let color_image = ColorImage::from_rgba_unmultiplied(size, toned.as_raw());
        let tex_name = format!(
            "asset_{}_rot{}_m{:?}",
            key.asset_id, key.rotation_quarter, key.color_mode
        );
        let handle = ctx.load_texture(tex_name, color_image, TextureOptions::LINEAR);
        self.tex_cache.insert(key, handle.clone());
        handle
    }
}

fn normalize_angle_deg(mut deg: f32) -> f32 {
    deg = (deg + 180.0).rem_euclid(360.0) - 180.0;
    if (deg + 180.0).abs() < 0.001 {
        180.0
    } else if deg.abs() < 0.01 {
        0.0
    } else {
        deg
    }
}

fn rotate_vec_deg(dx: f32, dy: f32, angle_deg: f32) -> (f32, f32) {
    let (s, c) = angle_deg.to_radians().sin_cos();
    (dx * c - dy * s, dx * s + dy * c)
}

fn item_screen_corners(item: &CanvasItem, paper_rect: Rect, scale: f32) -> [Pos2; 4] {
    let cx = paper_rect.left() + (item.x_mm + item.w_mm * 0.5) * scale;
    let cy = paper_rect.top() + (item.y_mm + item.h_mm * 0.5) * scale;
    let hw = item.w_mm * 0.5 * scale;
    let hh = item.h_mm * 0.5 * scale;
    let local = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)];
    let mut out = [Pos2::ZERO; 4];
    for (i, (lx, ly)) in local.into_iter().enumerate() {
        let (rx, ry) = rotate_vec_deg(lx, ly, item.fine_angle_deg);
        out[i] = Pos2::new(cx + rx, cy + ry);
    }
    out
}

fn item_handle_screen_pos(
    item: &CanvasItem,
    handle: ResizeHandle,
    paper_rect: Rect,
    scale: f32,
) -> Pos2 {
    let cx = paper_rect.left() + (item.x_mm + item.w_mm * 0.5) * scale;
    let cy = paper_rect.top() + (item.y_mm + item.h_mm * 0.5) * scale;
    let (lx, ly) = handle.local_offset(item.w_mm * scale, item.h_mm * scale);
    let (rx, ry) = rotate_vec_deg(lx, ly, item.fine_angle_deg);
    Pos2::new(cx + rx, cy + ry)
}

/// 计算蓝色旋转按钮的起杆点与圆心；当顶部空间紧邻标尺时自动贴心翻转到下边中点，确保永不被裁切
fn item_rotate_handle_geometry(
    item: &CanvasItem,
    paper_rect: Rect,
    scale: f32,
    viewport_rect: Rect,
) -> (Pos2, Pos2, bool) {
    let top_mid = item_handle_screen_pos(item, ResizeHandle::Top, paper_rect, scale);
    let (up_x, up_y) = rotate_vec_deg(0.0, -ROTATE_HANDLE_OFFSET_PX, item.fine_angle_deg);
    let top_rot = Pos2::new(top_mid.x + up_x, top_mid.y + up_y);

    // 若上方的旋转按钮超出视口顶部/左右边界，则翻转到对称另一侧（底边中点外侧）
    let margin = ROTATE_HANDLE_RADIUS_PX + 4.0;
    let top_in_view = top_rot.y >= viewport_rect.top() + margin
        && top_rot.y <= viewport_rect.bottom() - margin
        && top_rot.x >= viewport_rect.left() + margin
        && top_rot.x <= viewport_rect.right() - margin;

    if top_in_view {
        (top_mid, top_rot, false)
    } else {
        let bot_mid = item_handle_screen_pos(item, ResizeHandle::Bottom, paper_rect, scale);
        let (dn_x, dn_y) = rotate_vec_deg(0.0, ROTATE_HANDLE_OFFSET_PX, item.fine_angle_deg);
        let bot_rot = Pos2::new(bot_mid.x + dn_x, bot_mid.y + dn_y);
        (bot_mid, bot_rot, true)
    }
}

fn rotated_aabb_mm(x_mm: f32, y_mm: f32, w_mm: f32, h_mm: f32, angle_deg: f32) -> RectMm {
    let cx = x_mm + w_mm * 0.5;
    let cy = y_mm + h_mm * 0.5;
    let (s, c) = angle_deg.to_radians().sin_cos();
    let bw = w_mm * c.abs() + h_mm * s.abs();
    let bh = w_mm * s.abs() + h_mm * c.abs();
    RectMm {
        x: cx - bw * 0.5,
        y: cy - bh * 0.5,
        w: bw,
        h: bh,
    }
}

fn draw_rotated_textured_quad(
    painter: &Painter,
    texture_id: egui::TextureId,
    corners: [Pos2; 4],
    tint: Color32,
) {
    let mut mesh = Mesh::with_texture(texture_id);
    let uvs = [
        Pos2::new(0.0, 0.0),
        Pos2::new(1.0, 0.0),
        Pos2::new(1.0, 1.0),
        Pos2::new(0.0, 1.0),
    ];
    for i in 0..4 {
        mesh.vertices.push(Vertex {
            pos: corners[i],
            uv: uvs[i],
            color: tint,
        });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

/// 在蓝色旋转圆形按钮内部绘制高清白色矢量顺时针环形箭头图标（零字体依赖，永不出现方块）
fn draw_rotate_arrow_icon(painter: &Painter, center: Pos2, radius: f32) {
    let white = Color32::WHITE;
    let stroke = Stroke::new(1.7_f32, white);
    let start_deg = -135.0_f32;
    let sweep_deg = 255.0_f32;
    let segments = 18usize;
    let mut pts = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let t = i as f32 / segments as f32;
        let rad = (start_deg + sweep_deg * t).to_radians();
        pts.push(Pos2::new(
            center.x + rad.cos() * radius,
            center.y + rad.sin() * radius,
        ));
    }
    painter.add(Shape::line(pts.clone(), stroke));

    // 在弧线末端绘制精致小箭头
    if pts.len() >= 2 {
        let tip = *pts.last().unwrap();
        let prev = pts[pts.len() - 2];
        let tangent = (tip - prev).normalized();
        let normal = Vec2::new(-tangent.y, tangent.x);
        let head_len = radius * 0.55;
        let wing = radius * 0.42;
        let p1 = tip - tangent * head_len + normal * wing;
        let p2 = tip - tangent * head_len - normal * wing;
        painter.add(Shape::convex_polygon(vec![tip + tangent * 1.2, p1, p2], white, Stroke::NONE));
    }
}

fn draw_floating_pill(painter: &Painter, center: Pos2, text: &str, bg: Color32) {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(11.0), Color32::WHITE);
    let badge_rect = Rect::from_center_size(center, galley.size() + Vec2::new(12.0, 5.0));
    painter.rect_filled(badge_rect, 4.0, bg);
    painter.galley(badge_rect.min + Vec2::new(6.0, 2.5), galley, Color32::WHITE);
}

fn hit_test_item(doc: &DocumentState, mm: (f32, f32)) -> Option<u64> {
    // 反向遍历优先选中最上层图元；将点击坐标逆旋转至图元局部坐标系以精准命中任意角度的票据
    for item in doc.current_page().items.iter().rev() {
        let cx = item.x_mm + item.w_mm * 0.5;
        let cy = item.y_mm + item.h_mm * 0.5;
        let (lx, ly) = rotate_vec_deg(mm.0 - cx, mm.1 - cy, -item.fine_angle_deg);
        if lx.abs() <= item.w_mm * 0.5 && ly.abs() <= item.h_mm * 0.5 {
            return Some(item.id);
        }
    }
    None
}

fn hit_test_rotate_handle(
    doc: &DocumentState,
    pointer_pos: Pos2,
    paper_rect: Rect,
    scale: f32,
    viewport_rect: Rect,
) -> Option<u64> {
    let item = doc.find_selected_item()?;
    let (_, rot_center, _) = item_rotate_handle_geometry(item, paper_rect, scale, viewport_rect);
    if rot_center.distance(pointer_pos) <= ROTATE_HANDLE_RADIUS_PX + 4.5 {
        Some(item.id)
    } else {
        None
    }
}

fn hit_test_handles(
    doc: &DocumentState,
    pointer_pos: Pos2,
    paper_rect: Rect,
    scale: f32,
) -> Option<(u64, ResizeHandle, f32)> {
    let item = doc.find_selected_item()?;
    for &handle in ResizeHandle::ALL {
        let hp = item_handle_screen_pos(item, handle, paper_rect, scale);
        if hp.distance(pointer_pos) <= 9.0 {
            return Some((item.id, handle, item.fine_angle_deg));
        }
    }
    None
}

/// 支持任意旋转角度的 8 控点缩放：在局部旋转坐标系中缩放并保持对侧锚点世界坐标不动
fn compute_rotated_resized_rect(
    init: RectMm,
    angle_deg: f32,
    handle: ResizeHandle,
    world_dx: f32,
    world_dy: f32,
    keep_aspect: bool,
    aspect: f32,
) -> RectMm {
    // 将鼠标世界偏移量逆旋转到图元局部坐标系
    let (dx, dy) = rotate_vec_deg(world_dx, world_dy, -angle_deg);

    let min_size = 8.0f32;
    let init_hw = init.w * 0.5;
    let init_hh = init.h * 0.5;

    let mut left = -init_hw;
    let mut top = -init_hh;
    let mut right = init_hw;
    let mut bottom = init_hh;

    match handle {
        ResizeHandle::TopLeft => {
            left = (-init_hw + dx).min(right - min_size);
            top = (-init_hh + dy).min(bottom - min_size);
        }
        ResizeHandle::Top => {
            top = (-init_hh + dy).min(bottom - min_size);
        }
        ResizeHandle::TopRight => {
            right = (init_hw + dx).max(left + min_size);
            top = (-init_hh + dy).min(bottom - min_size);
        }
        ResizeHandle::Right => {
            right = (init_hw + dx).max(left + min_size);
        }
        ResizeHandle::BottomRight => {
            right = (init_hw + dx).max(left + min_size);
            bottom = (init_hh + dy).max(top + min_size);
        }
        ResizeHandle::Bottom => {
            bottom = (init_hh + dy).max(top + min_size);
        }
        ResizeHandle::BottomLeft => {
            left = (-init_hw + dx).min(right - min_size);
            bottom = (init_hh + dy).max(top + min_size);
        }
        ResizeHandle::Left => {
            left = (-init_hw + dx).min(right - min_size);
        }
    }

    if keep_aspect {
        let a = aspect.max(0.05);
        let cur_w = (right - left).max(min_size);
        let cur_h = (bottom - top).max(min_size);

        match handle {
            ResizeHandle::TopLeft => {
                let (nw, nh) = if (cur_w / init.w - 1.0).abs() >= (cur_h / init.h - 1.0).abs() {
                    (cur_w, (cur_w / a).max(min_size))
                } else {
                    ((cur_h * a).max(min_size), cur_h)
                };
                left = right - nw;
                top = bottom - nh;
            }
            ResizeHandle::TopRight => {
                let (nw, nh) = if (cur_w / init.w - 1.0).abs() >= (cur_h / init.h - 1.0).abs() {
                    (cur_w, (cur_w / a).max(min_size))
                } else {
                    ((cur_h * a).max(min_size), cur_h)
                };
                right = left + nw;
                top = bottom - nh;
            }
            ResizeHandle::BottomLeft => {
                let (nw, nh) = if (cur_w / init.w - 1.0).abs() >= (cur_h / init.h - 1.0).abs() {
                    (cur_w, (cur_w / a).max(min_size))
                } else {
                    ((cur_h * a).max(min_size), cur_h)
                };
                left = right - nw;
                bottom = top + nh;
            }
            ResizeHandle::BottomRight => {
                let (nw, nh) = if (cur_w / init.w - 1.0).abs() >= (cur_h / init.h - 1.0).abs() {
                    (cur_w, (cur_w / a).max(min_size))
                } else {
                    ((cur_h * a).max(min_size), cur_h)
                };
                right = left + nw;
                bottom = top + nh;
            }
            ResizeHandle::Left | ResizeHandle::Right => {
                let nh = (cur_w / a).max(min_size);
                top = -nh * 0.5;
                bottom = nh * 0.5;
            }
            ResizeHandle::Top | ResizeHandle::Bottom => {
                let nw = (cur_h * a).max(min_size);
                left = -nw * 0.5;
                right = nw * 0.5;
            }
        }
    }

    let new_w = (right - left).max(min_size);
    let new_h = (bottom - top).max(min_size);
    let local_center_shift_x = (left + right) * 0.5;
    let local_center_shift_y = (top + bottom) * 0.5;
    // 将局部中心位移旋转回纸张世界坐标系，确保对侧角/边牢牢固定在原位
    let (world_shift_x, world_shift_y) =
        rotate_vec_deg(local_center_shift_x, local_center_shift_y, angle_deg);
    let new_cx = init.center_x() + world_shift_x;
    let new_cy = init.center_y() + world_shift_y;

    RectMm {
        x: new_cx - new_w * 0.5,
        y: new_cy - new_h * 0.5,
        w: new_w,
        h: new_h,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rulers(
    painter: &Painter,
    full_rect: Rect,
    viewport_rect: Rect,
    paper_rect: Rect,
    scale: f32,
    paper_w_mm: f32,
    paper_h_mm: f32,
    hover_pos: Option<Pos2>,
) {
    let ruler_bg = Color32::from_rgb(245, 247, 250);
    let border_col = Color32::from_rgb(203, 213, 225);
    let tick_col = Color32::from_rgb(100, 116, 139);
    let minor_col = Color32::from_rgb(160, 174, 192);

    let top_bar = Rect::from_min_max(
        Pos2::new(viewport_rect.left(), full_rect.top()),
        Pos2::new(full_rect.right(), viewport_rect.top()),
    );
    let left_bar = Rect::from_min_max(
        Pos2::new(full_rect.left(), viewport_rect.top()),
        Pos2::new(viewport_rect.left(), full_rect.bottom()),
    );
    let corner = Rect::from_min_max(full_rect.min, viewport_rect.min);

    painter.rect_filled(top_bar, 0.0, ruler_bg);
    painter.rect_filled(left_bar, 0.0, ruler_bg);
    painter.rect_filled(corner, 0.0, ruler_bg);

    painter.text(
        corner.center(),
        Align2::CENTER_CENTER,
        "mm",
        FontId::proportional(9.5),
        tick_col,
    );

    // 根据缩放动态选择主刻度步长（毫米）
    let major_step = if scale >= 5.0 {
        10
    } else if scale >= 2.2 {
        20
    } else if scale >= 1.1 {
        50
    } else {
        100
    };
    let minor_step = (major_step / 5).max(1);

    // 顶部横向标尺
    let top_painter = painter.with_clip_rect(top_bar);
    let start_x_mm = (((top_bar.left() - paper_rect.left()) / scale).floor() as i32)
        .div_euclid(minor_step)
        * minor_step;
    let end_x_mm = (((top_bar.right() - paper_rect.left()) / scale).ceil() as i32) + minor_step;
    let mut mm = start_x_mm;
    while mm <= end_x_mm {
        let sx = paper_rect.left() + (mm as f32) * scale;
        let is_major = mm % major_step == 0;
        let tick_len = if is_major { 9.0 } else { 4.5 };
        let in_paper = mm >= 0 && (mm as f32) <= paper_w_mm + 0.5;
        let col = if in_paper { tick_col } else { minor_col };
        top_painter.line_segment(
            [Pos2::new(sx, top_bar.bottom() - tick_len), Pos2::new(sx, top_bar.bottom())],
            Stroke::new(1.0_f32, col),
        );
        if is_major {
            top_painter.text(
                Pos2::new(sx + 2.0, top_bar.top() + 2.0),
                Align2::LEFT_TOP,
                format!("{mm}"),
                FontId::proportional(9.5),
                col,
            );
        }
        mm += minor_step;
    }

    // 左侧纵向标尺
    let left_painter = painter.with_clip_rect(left_bar);
    let start_y_mm = (((left_bar.top() - paper_rect.top()) / scale).floor() as i32)
        .div_euclid(minor_step)
        * minor_step;
    let end_y_mm = (((left_bar.bottom() - paper_rect.top()) / scale).ceil() as i32) + minor_step;
    let mut ymm = start_y_mm;
    while ymm <= end_y_mm {
        let sy = paper_rect.top() + (ymm as f32) * scale;
        let is_major = ymm % major_step == 0;
        let tick_len = if is_major { 9.0 } else { 4.5 };
        let in_paper = ymm >= 0 && (ymm as f32) <= paper_h_mm + 0.5;
        let col = if in_paper { tick_col } else { minor_col };
        left_painter.line_segment(
            [Pos2::new(left_bar.right() - tick_len, sy), Pos2::new(left_bar.right(), sy)],
            Stroke::new(1.0_f32, col),
        );
        if is_major {
            left_painter.text(
                Pos2::new(left_bar.left() + 2.0, sy + 1.5),
                Align2::LEFT_TOP,
                format!("{ymm}"),
                FontId::proportional(9.0),
                col,
            );
        }
        ymm += minor_step;
    }

    // 鼠标位置游标指示线
    if let Some(hp) = hover_pos {
        if viewport_rect.contains(hp) {
            let marker = Stroke::new(1.2_f32, Color32::from_rgb(37, 99, 235));
            top_painter.line_segment(
                [Pos2::new(hp.x, top_bar.top()), Pos2::new(hp.x, top_bar.bottom())],
                marker,
            );
            left_painter.line_segment(
                [Pos2::new(left_bar.left(), hp.y), Pos2::new(left_bar.right(), hp.y)],
                marker,
            );
        }
    }

    // 标尺底边线
    painter.line_segment(
        [
            Pos2::new(full_rect.left(), viewport_rect.top()),
            Pos2::new(full_rect.right(), viewport_rect.top()),
        ],
        Stroke::new(1.0_f32, border_col),
    );
    painter.line_segment(
        [
            Pos2::new(viewport_rect.left(), full_rect.top()),
            Pos2::new(viewport_rect.left(), full_rect.bottom()),
        ],
        Stroke::new(1.0_f32, border_col),
    );
}

fn draw_dashed_line_ui(painter: &Painter, a: Pos2, b: Pos2, stroke: Stroke, dash: f32, gap: f32) {
    let delta = b - a;
    let total = delta.length();
    if total < 0.5 {
        return;
    }
    let dir = delta / total;
    let step = (dash + gap).max(1.0);
    let mut dist = 0.0;
    while dist < total {
        let seg_end = (dist + dash).min(total);
        painter.line_segment([a + dir * dist, a + dir * seg_end], stroke);
        dist += step;
    }
}

fn draw_dashed_rect_ui(painter: &Painter, r: Rect, stroke: Stroke, dash: f32, gap: f32) {
    draw_dashed_line_ui(painter, r.left_top(), r.right_top(), stroke, dash, gap);
    draw_dashed_line_ui(painter, r.right_top(), r.right_bottom(), stroke, dash, gap);
    draw_dashed_line_ui(painter, r.right_bottom(), r.left_bottom(), stroke, dash, gap);
    draw_dashed_line_ui(painter, r.left_bottom(), r.left_top(), stroke, dash, gap);
}

fn draw_dashed_quad_ui(painter: &Painter, corners: [Pos2; 4], stroke: Stroke, dash: f32, gap: f32) {
    for i in 0..4 {
        draw_dashed_line_ui(painter, corners[i], corners[(i + 1) % 4], stroke, dash, gap);
    }
}
