use std::collections::HashMap;

use image::imageops::{self, FilterType};
use image::{Rgba, RgbaImage};

use crate::model::{
    CanvasPage, ColorMode, CutGuideStyle, ImageAdjust, PaperConfig, SourceAsset,
};

pub const MM_PER_INCH: f32 = 25.4;

/// 将毫米转换为指定 DPI 下的像素数量
pub fn mm_to_px(mm: f32, dpi: u32) -> f32 {
    mm / MM_PER_INCH * (dpi as f32)
}

/// 生成用于界面预览的轻量尺寸图像（降低 GPU 显存占用与滤镜刷新耗时）
pub fn make_preview_image(orig: &RgbaImage, max_side: u32) -> RgbaImage {
    let (w, h) = orig.dimensions();
    let longest = w.max(h);
    if longest <= max_side || max_side == 0 {
        return orig.clone();
    }
    let scale = max_side as f32 / longest as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    imageops::resize(orig, nw, nh, FilterType::Triangle)
}

/// 智能检测四周纯白/透明边距，返回归一化裁剪比例 (left, top, right, bottom)
pub fn detect_white_margins(img: &RgbaImage) -> (f32, f32, f32, f32) {
    let (w, h) = img.dimensions();
    if w < 16 || h < 16 {
        return (0.0, 0.0, 0.0, 0.0);
    }

    let step_x = (w / 600).max(1);
    let step_y = (h / 600).max(1);

    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut found = false;

    let is_content = |p: &Rgba<u8>| -> bool {
        let a = p[3];
        if a < 20 {
            return false;
        }
        // 将透明像素按白底合成后再判断是否接近纯白
        let alpha = a as f32 / 255.0;
        let r = p[0] as f32 * alpha + 255.0 * (1.0 - alpha);
        let g = p[1] as f32 * alpha + 255.0 * (1.0 - alpha);
        let b = p[2] as f32 * alpha + 255.0 * (1.0 - alpha);
        r < 243.0 || g < 243.0 || b < 243.0
    };

    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            if is_content(img.get_pixel(x, y)) {
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if y > max_y {
                    max_y = y;
                }
                found = true;
            }
            x += step_x;
        }
        y += step_y;
    }

    if !found || max_x <= min_x || max_y <= min_y {
        return (0.0, 0.0, 0.0, 0.0);
    }

    // 保留少量呼吸边（约 1% 且至少 4px），防止切掉发票外框细线
    let pad_x = ((w as f32 * 0.01).round() as u32).max(4);
    let pad_y = ((h as f32 * 0.01).round() as u32).max(4);

    let left_px = min_x.saturating_sub(pad_x);
    let top_px = min_y.saturating_sub(pad_y);
    let right_edge = (max_x + pad_x + step_x).min(w);
    let bottom_edge = (max_y + pad_y + step_y).min(h);

    let crop_l = (left_px as f32 / w as f32).clamp(0.0, 0.45);
    let crop_t = (top_px as f32 / h as f32).clamp(0.0, 0.45);
    let crop_r = ((w - right_edge) as f32 / w as f32).clamp(0.0, 0.45);
    let crop_b = ((h - bottom_edge) as f32 / h as f32).clamp(0.0, 0.45);

    (crop_l, crop_t, crop_r, crop_b)
}

/// 将图像按调整参数进行色调增强（原色 / 灰度省墨 / 去灰底锐化黑白）并合成到纯白纸底
pub fn apply_tone_adjust(
    src: &RgbaImage,
    adjust: &ImageAdjust,
    color_override: Option<ColorMode>,
) -> RgbaImage {
    let mode = color_override.unwrap_or(adjust.color_mode);
    let brightness = adjust.brightness.clamp(-0.5, 0.5);
    let contrast = adjust.contrast.clamp(0.5, 2.5);

    let (w, h) = src.dimensions();
    let mut out = RgbaImage::new(w, h);

    // 高对比去灰底模式下，先快速抽样估算纸面背景亮度（90 分位）
    let bg_level = if mode == ColorMode::HighContrastBw {
        estimate_paper_background(src)
    } else {
        255.0
    };

    for (x, y, px) in src.enumerate_pixels() {
        let a = px[3] as f32 / 255.0;
        let mut r = px[0] as f32 * a + 255.0 * (1.0 - a);
        let mut g = px[1] as f32 * a + 255.0 * (1.0 - a);
        let mut b = px[2] as f32 * a + 255.0 * (1.0 - a);

        // 基础亮度与对比度调节
        if brightness.abs() > 0.001 || (contrast - 1.0).abs() > 0.001 {
            let apply_bc = |v: f32| -> f32 {
                let n = v / 255.0;
                let adjusted = (n - 0.5) * contrast + 0.5 + brightness;
                (adjusted.clamp(0.0, 1.0)) * 255.0
            };
            r = apply_bc(r);
            g = apply_bc(g);
            b = apply_bc(b);
        }

        let (or, og, ob) = match mode {
            ColorMode::Original => (r, g, b),
            ColorMode::Grayscale => {
                let mut lum = 0.299 * r + 0.587 * g + 0.114 * b;
                // 轻度提白底、加深文字，黑白激光打印机省墨更清晰
                if lum > 236.0 {
                    lum = 255.0;
                } else {
                    lum = ((lum - 128.0) * 1.08 + 128.0).clamp(0.0, 255.0);
                }
                (lum, lum, lum)
            }
            ColorMode::HighContrastBw => {
                let lum = 0.299 * r + 0.587 * g + 0.114 * b;
                // 自适应去灰底：将接近纸张底色的阴影像素漂白，文字/线条/二维码保持平滑高黑度
                let white_point = (bg_level * 0.90).clamp(150.0, 240.0);
                let black_point = (white_point * 0.36).clamp(35.0, 120.0);
                let v = if lum >= white_point {
                    255.0
                } else if lum <= black_point {
                    0.0
                } else {
                    let t = (lum - black_point) / (white_point - black_point);
                    // 温和 S 曲线让小字与二维码既清晰又无锯齿断笔
                    let smooth = t * t * (3.0 - 2.0 * t);
                    (smooth * 255.0).clamp(0.0, 255.0)
                };
                (v, v, v)
            }
        };

        out.put_pixel(
            x,
            y,
            Rgba([
                or.round().clamp(0.0, 255.0) as u8,
                og.round().clamp(0.0, 255.0) as u8,
                ob.round().clamp(0.0, 255.0) as u8,
                255,
            ]),
        );
    }

    out
}

fn estimate_paper_background(src: &RgbaImage) -> f32 {
    let (w, h) = src.dimensions();
    let step_x = (w / 128).max(1);
    let step_y = (h / 128).max(1);
    let mut hist = [0u32; 256];
    let mut total = 0u32;

    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let px = src.get_pixel(x, y);
            let a = px[3] as f32 / 255.0;
            let r = px[0] as f32 * a + 255.0 * (1.0 - a);
            let g = px[1] as f32 * a + 255.0 * (1.0 - a);
            let b = px[2] as f32 * a + 255.0 * (1.0 - a);
            let lum = (0.299 * r + 0.587 * g + 0.114 * b).round().clamp(0.0, 255.0) as usize;
            hist[lum] += 1;
            total += 1;
            x += step_x;
        }
        y += step_y;
    }

    if total == 0 {
        return 255.0;
    }

    let target = (total as f32 * 0.88) as u32;
    let mut acc = 0u32;
    for (i, &cnt) in hist.iter().enumerate() {
        acc += cnt;
        if acc >= target {
            return i as f32;
        }
    }
    255.0
}

/// 对图像执行裁剪、90 度倍数无损旋转与微调纠偏旋转
pub fn crop_and_rotate_rgba(
    src: &RgbaImage,
    adjust: &ImageAdjust,
    rotation_quarter: u8,
    fine_angle_deg: f32,
) -> RgbaImage {
    let (w, h) = src.dimensions();
    let (cl, ct, cr, cb) = adjust.clamped_crop();

    let x0 = ((w as f32 * cl).round() as u32).min(w.saturating_sub(1));
    let y0 = ((h as f32 * ct).round() as u32).min(h.saturating_sub(1));
    let x1 = ((w as f32 * (1.0 - cr)).round() as u32).clamp(x0 + 1, w);
    let y1 = ((h as f32 * (1.0 - cb)).round() as u32).clamp(y0 + 1, h);

    let cropped = if x0 == 0 && y0 == 0 && x1 == w && y1 == h {
        src.clone()
    } else {
        imageops::crop_imm(src, x0, y0, x1 - x0, y1 - y0).to_image()
    };

    let quarter_rotated = match rotation_quarter % 4 {
        1 => imageops::rotate90(&cropped),
        2 => imageops::rotate180(&cropped),
        3 => imageops::rotate270(&cropped),
        _ => cropped,
    };

    if fine_angle_deg.abs() > 0.05 {
        rotate_bilinear_white_bg(&quarter_rotated, fine_angle_deg)
    } else {
        quarter_rotated
    }
}

/// 围绕中心进行小角度双线性插值旋转（白底填充，用于手机斜拍单据纠偏）
fn rotate_bilinear_white_bg(src: &RgbaImage, angle_deg: f32) -> RgbaImage {
    let (w, h) = src.dimensions();
    let mut out = RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]));
    let rad = -angle_deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;

    for y in 0..h {
        let dy = y as f32 - cy;
        for x in 0..w {
            let dx = x as f32 - cx;
            let sx = dx * cos_a - dy * sin_a + cx;
            let sy = dx * sin_a + dy * cos_a + cy;
            if sx < 0.0 || sy < 0.0 || sx >= (w - 1) as f32 || sy >= (h - 1) as f32 {
                continue;
            }
            let x0 = sx.floor() as u32;
            let y0 = sy.floor() as u32;
            let fx = sx - x0 as f32;
            let fy = sy - y0 as f32;

            let p00 = src.get_pixel(x0, y0);
            let p10 = src.get_pixel(x0 + 1, y0);
            let p01 = src.get_pixel(x0, y0 + 1);
            let p11 = src.get_pixel(x0 + 1, y0 + 1);

            let mut rgba = [255u8; 4];
            for c in 0..3 {
                let top = p00[c] as f32 * (1.0 - fx) + p10[c] as f32 * fx;
                let bot = p01[c] as f32 * (1.0 - fx) + p11[c] as f32 * fx;
                let val = top * (1.0 - fy) + bot * fy;
                rgba[c] = val.round().clamp(0.0, 255.0) as u8;
            }
            out.put_pixel(x, y, Rgba(rgba));
        }
    }

    out
}

/// 将整个画布页按目标 DPI 高保真合成为纯白底 RGBA 位图（供原生 GDI 打印与无水印 PDF/PNG 导出共用）
pub fn render_page_to_rgba(
    paper: &PaperConfig,
    page: &CanvasPage,
    assets: &HashMap<u64, SourceAsset>,
    dpi: u32,
    color_override: Option<ColorMode>,
) -> RgbaImage {
    let (pw_mm, ph_mm) = paper.size_mm();
    let canvas_w = mm_to_px(pw_mm, dpi).round().max(16.0) as u32;
    let canvas_h = mm_to_px(ph_mm, dpi).round().max(16.0) as u32;

    let mut page_img = RgbaImage::from_pixel(canvas_w, canvas_h, Rgba([255, 255, 255, 255]));

    for item in &page.items {
        let Some(asset) = assets.get(&item.asset_id) else {
            continue;
        };

        let dst_x = mm_to_px(item.x_mm, dpi).round() as i64;
        let dst_y = mm_to_px(item.y_mm, dpi).round() as i64;
        let dst_w = mm_to_px(item.w_mm, dpi).round().max(1.0) as u32;
        let dst_h = mm_to_px(item.h_mm, dpi).round().max(1.0) as u32;

        let prepared = crop_and_rotate_rgba(
            &asset.rgba_original,
            &item.adjust,
            item.rotation_quarter,
            0.0,
        );
        let toned = apply_tone_adjust(&prepared, &item.adjust, color_override);

        let resized = if toned.width() == dst_w && toned.height() == dst_h {
            toned
        } else {
            imageops::resize(&toned, dst_w, dst_h, FilterType::CatmullRom)
        };

        let angle_deg = item.fine_angle_deg;
        if angle_deg.abs() > 0.05 {
            let cx_px = mm_to_px(item.x_mm + item.w_mm * 0.5, dpi);
            let cy_px = mm_to_px(item.y_mm + item.h_mm * 0.5, dpi);
            blit_rotated_bilinear(&mut page_img, &resized, cx_px, cy_px, angle_deg);
        } else {
            blit_opaque_clipped(&mut page_img, &resized, dst_x, dst_y);
        }

        // 若启用了票据边框裁切线，绘制极细浅灰虚线框（支持任意旋转角度）
        if matches!(
            paper.cut_guide_style,
            CutGuideStyle::ItemBorders | CutGuideStyle::Both
        ) {
            let stroke_px = (mm_to_px(0.25, dpi).round() as i32).max(1);
            let dash_px = (mm_to_px(2.5, dpi).round() as i32).max(4);
            let gap_px = (mm_to_px(2.0, dpi).round() as i32).max(3);
            let color = Rgba([168, 168, 168, 255]);
            if angle_deg.abs() > 0.05 {
                let cx_px = mm_to_px(item.x_mm + item.w_mm * 0.5, dpi);
                let cy_px = mm_to_px(item.y_mm + item.h_mm * 0.5, dpi);
                let hw = dst_w as f32 * 0.5;
                let hh = dst_h as f32 * 0.5;
                let rad = angle_deg.to_radians();
                let (sin_a, cos_a) = rad.sin_cos();
                let rot_pt = |lx: f32, ly: f32| -> (f32, f32) {
                    (cx_px + lx * cos_a - ly * sin_a, cy_px + lx * sin_a + ly * cos_a)
                };
                let corners = [
                    rot_pt(-hw, -hh),
                    rot_pt(hw, -hh),
                    rot_pt(hw, hh),
                    rot_pt(-hw, hh),
                ];
                draw_dashed_quad(&mut page_img, corners, stroke_px, dash_px, gap_px, color);
            } else {
                draw_dashed_rect(
                    &mut page_img,
                    dst_x as i32,
                    dst_y as i32,
                    dst_w as i32,
                    dst_h as i32,
                    stroke_px,
                    dash_px,
                    gap_px,
                    color,
                );
            }
        }
    }

    // 绘制拼版等分中分裁切虚线（例如 A4 两张发票中线、2×2 车票十字中线）
    if matches!(
        paper.cut_guide_style,
        CutGuideStyle::SplitLines | CutGuideStyle::Both
    ) {
        let stroke_px = (mm_to_px(0.3, dpi).round() as i32).max(1);
        let dash_px = (mm_to_px(3.5, dpi).round() as i32).max(6);
        let gap_px = (mm_to_px(2.5, dpi).round() as i32).max(4);
        let color = Rgba([150, 150, 150, 255]);

        if page.split_rows > 1 {
            for r in 1..page.split_rows {
                let y = ((canvas_h as f32) * (r as f32 / page.split_rows as f32)).round() as i32;
                draw_dashed_hline(
                    &mut page_img,
                    0,
                    canvas_w as i32 - 1,
                    y,
                    stroke_px,
                    dash_px,
                    gap_px,
                    color,
                );
            }
        }
        if page.split_cols > 1 {
            for c in 1..page.split_cols {
                let x = ((canvas_w as f32) * (c as f32 / page.split_cols as f32)).round() as i32;
                draw_dashed_vline(
                    &mut page_img,
                    x,
                    0,
                    canvas_h as i32 - 1,
                    stroke_px,
                    dash_px,
                    gap_px,
                    color,
                );
            }
        }
    }

    page_img
}

fn blit_opaque_clipped(dst: &mut RgbaImage, src: &RgbaImage, dst_x: i64, dst_y: i64) {
    let dw = dst.width() as i64;
    let dh = dst.height() as i64;
    let sw = src.width() as i64;
    let sh = src.height() as i64;

    let x_start = dst_x.max(0);
    let y_start = dst_y.max(0);
    let x_end = (dst_x + sw).min(dw);
    let y_end = (dst_y + sh).min(dh);

    if x_start >= x_end || y_start >= y_end {
        return;
    }

    for y in y_start..y_end {
        let sy = (y - dst_y) as u32;
        let dy = y as u32;
        for x in x_start..x_end {
            let sx = (x - dst_x) as u32;
            let dx = x as u32;
            let px = *src.get_pixel(sx, sy);
            dst.put_pixel(dx, dy, px);
        }
    }
}

/// 将任意角度旋转后的票据图像通过逆映射双线性插值绘制到整页位图，保留四角不裁切且不遮挡相邻票据
fn blit_rotated_bilinear(
    dst: &mut RgbaImage,
    src: &RgbaImage,
    cx_px: f32,
    cy_px: f32,
    angle_deg: f32,
) {
    let sw = src.width() as f32;
    let sh = src.height() as f32;
    if sw < 1.0 || sh < 1.0 {
        return;
    }

    let rad = angle_deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let hw = sw * 0.5;
    let hh = sh * 0.5;

    // 旋转后外接轴对齐包围盒（像素）
    let bound_hw = hw * cos_a.abs() + hh * sin_a.abs();
    let bound_hh = hw * sin_a.abs() + hh * cos_a.abs();

    let dw = dst.width() as i32;
    let dh = dst.height() as i32;
    let x0 = ((cx_px - bound_hw).floor() as i32 - 1).max(0);
    let y0 = ((cy_px - bound_hh).floor() as i32 - 1).max(0);
    let x1 = ((cx_px + bound_hw).ceil() as i32 + 1).min(dw - 1);
    let y1 = ((cy_px + bound_hh).ceil() as i32 + 1).min(dh - 1);

    let max_sx = src.width().saturating_sub(1) as f32;
    let max_sy = src.height().saturating_sub(1) as f32;

    for y in y0..=y1 {
        let dy = (y as f32 + 0.5) - cy_px;
        for x in x0..=x1 {
            let dx = (x as f32 + 0.5) - cx_px;
            // 逆旋转 (-rad) 映射回源图局部坐标
            let lx = dx * cos_a + dy * sin_a + hw - 0.5;
            let ly = -dx * sin_a + dy * cos_a + hh - 0.5;

            if lx < -0.5 || ly < -0.5 || lx > sw - 0.5 || ly > sh - 0.5 {
                continue;
            }

            // 边缘抗锯齿覆盖率
            let cov_x = (lx + 0.5).min(sw - 0.5 - lx).clamp(0.0, 1.0);
            let cov_y = (ly + 0.5).min(sh - 0.5 - ly).clamp(0.0, 1.0);
            let cov = cov_x * cov_y;
            if cov <= 0.001 {
                continue;
            }

            let sx = lx.clamp(0.0, max_sx);
            let sy = ly.clamp(0.0, max_sy);
            let ix0 = sx.floor() as u32;
            let iy0 = sy.floor() as u32;
            let ix1 = (ix0 + 1).min(src.width() - 1);
            let iy1 = (iy0 + 1).min(src.height() - 1);
            let fx = sx - ix0 as f32;
            let fy = sy - iy0 as f32;

            let p00 = src.get_pixel(ix0, iy0);
            let p10 = src.get_pixel(ix1, iy0);
            let p01 = src.get_pixel(ix0, iy1);
            let p11 = src.get_pixel(ix1, iy1);

            let bg = *dst.get_pixel(x as u32, y as u32);
            let mut out = [255u8; 4];
            for c in 0..3 {
                let top = p00[c] as f32 * (1.0 - fx) + p10[c] as f32 * fx;
                let bot = p01[c] as f32 * (1.0 - fx) + p11[c] as f32 * fx;
                let sample = top * (1.0 - fy) + bot * fy;
                let blended = sample * cov + bg[c] as f32 * (1.0 - cov);
                out[c] = blended.round().clamp(0.0, 255.0) as u8;
            }
            dst.put_pixel(x as u32, y as u32, Rgba(out));
        }
    }
}

fn draw_dashed_segment(
    img: &mut RgbaImage,
    a: (f32, f32),
    b: (f32, f32),
    thickness: i32,
    dash: i32,
    gap: i32,
    color: Rgba<u8>,
) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let total = (dx * dx + dy * dy).sqrt();
    if total < 0.5 {
        return;
    }
    let steps = total.ceil() as i32;
    let period = (dash + gap).max(1) as f32;
    let dash_f = dash.max(1) as f32;
    let half = thickness / 2;
    for s in 0..=steps {
        let dist = s as f32;
        if dist % period < dash_f {
            let t = (dist / total).clamp(0.0, 1.0);
            let px = (a.0 + dx * t).round() as i32;
            let py = (a.1 + dy * t).round() as i32;
            for oy in -half..=(thickness - 1 - half) {
                for ox in -half..=(thickness - 1 - half) {
                    put_pixel_checked(img, px + ox, py + oy, color);
                }
            }
        }
    }
}

fn draw_dashed_quad(
    img: &mut RgbaImage,
    corners: [(f32, f32); 4],
    thickness: i32,
    dash: i32,
    gap: i32,
    color: Rgba<u8>,
) {
    for i in 0..4 {
        draw_dashed_segment(
            img,
            corners[i],
            corners[(i + 1) % 4],
            thickness,
            dash,
            gap,
            color,
        );
    }
}

fn put_pixel_checked(img: &mut RgbaImage, x: i32, y: i32, color: Rgba<u8>) {
    if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
        img.put_pixel(x as u32, y as u32, color);
    }
}

fn draw_dashed_hline(
    img: &mut RgbaImage,
    x0: i32,
    x1: i32,
    y: i32,
    thickness: i32,
    dash: i32,
    gap: i32,
    color: Rgba<u8>,
) {
    let period = (dash + gap).max(1);
    let half = thickness / 2;
    let start = x0.min(x1);
    let end = x0.max(x1);
    for x in start..=end {
        if (x - start).rem_euclid(period) < dash {
            for dy in -half..=(thickness - 1 - half) {
                put_pixel_checked(img, x, y + dy, color);
            }
        }
    }
}

fn draw_dashed_vline(
    img: &mut RgbaImage,
    x: i32,
    y0: i32,
    y1: i32,
    thickness: i32,
    dash: i32,
    gap: i32,
    color: Rgba<u8>,
) {
    let period = (dash + gap).max(1);
    let half = thickness / 2;
    let start = y0.min(y1);
    let end = y0.max(y1);
    for y in start..=end {
        if (y - start).rem_euclid(period) < dash {
            for dx in -half..=(thickness - 1 - half) {
                put_pixel_checked(img, x + dx, y, color);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_dashed_rect(
    img: &mut RgbaImage,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    thickness: i32,
    dash: i32,
    gap: i32,
    color: Rgba<u8>,
) {
    if w <= 1 || h <= 1 {
        return;
    }
    draw_dashed_hline(img, x, x + w - 1, y, thickness, dash, gap, color);
    draw_dashed_hline(img, x, x + w - 1, y + h - 1, thickness, dash, gap, color);
    draw_dashed_vline(img, x, y, y + h - 1, thickness, dash, gap, color);
    draw_dashed_vline(img, x + w - 1, y, y + h - 1, thickness, dash, gap, color);
}

/// 生成内置 1:1 物理尺寸校准测试标尺图（180×100mm 精确刻度），方便用户核对打印机真实比例
pub fn generate_calibration_ruler_image(dpi: u32) -> (RgbaImage, (f32, f32)) {
    let w_mm = 180.0f32;
    let h_mm = 100.0f32;
    let w_px = mm_to_px(w_mm, dpi).round() as u32;
    let h_px = mm_to_px(h_mm, dpi).round() as u32;

    let mut img = RgbaImage::from_pixel(w_px, h_px, Rgba([255, 255, 255, 255]));
    let dark = Rgba([25, 35, 50, 255]);
    let accent = Rgba([210, 45, 45, 255]);
    let grid = Rgba([225, 232, 240, 255]);

    // 10mm 浅灰底网格
    for mm in (10..180).step_by(10) {
        let x = mm_to_px(mm as f32, dpi).round() as i32;
        for y in 0..h_px as i32 {
            put_pixel_checked(&mut img, x, y, grid);
        }
    }
    for mm in (10..100).step_by(10) {
        let y = mm_to_px(mm as f32, dpi).round() as i32;
        for x in 0..w_px as i32 {
            put_pixel_checked(&mut img, x, y, grid);
        }
    }

    // 外框 2px 实线
    for t in 0..3i32 {
        for x in 0..w_px as i32 {
            put_pixel_checked(&mut img, x, t, dark);
            put_pixel_checked(&mut img, x, h_px as i32 - 1 - t, dark);
        }
        for y in 0..h_px as i32 {
            put_pixel_checked(&mut img, t, y, dark);
            put_pixel_checked(&mut img, w_px as i32 - 1 - t, y, dark);
        }
    }

    // 顶部与底部毫米刻度线（每 1mm / 5mm / 10mm 不同长度）
    for mm in 0..=180 {
        let x = mm_to_px(mm as f32, dpi).round() as i32;
        let len_mm = if mm % 10 == 0 {
            12.0
        } else if mm % 5 == 0 {
            7.5
        } else {
            4.0
        };
        let len_px = mm_to_px(len_mm, dpi).round() as i32;
        let col = if mm % 50 == 0 { accent } else { dark };
        let thick = if mm % 10 == 0 { 2 } else { 1 };
        for y in 0..len_px {
            for dx in 0..thick {
                put_pixel_checked(&mut img, x + dx, y, col);
                put_pixel_checked(&mut img, x + dx, h_px as i32 - 1 - y, col);
            }
        }
    }

    // 左侧与右侧毫米刻度线
    for mm in 0..=100 {
        let y = mm_to_px(mm as f32, dpi).round() as i32;
        let len_mm = if mm % 10 == 0 {
            10.0
        } else if mm % 5 == 0 {
            6.0
        } else {
            3.5
        };
        let len_px = mm_to_px(len_mm, dpi).round() as i32;
        let col = if mm % 50 == 0 { accent } else { dark };
        let thick = if mm % 10 == 0 { 2 } else { 1 };
        for x in 0..len_px {
            for dy in 0..thick {
                put_pixel_checked(&mut img, x, y + dy, col);
                put_pixel_checked(&mut img, w_px as i32 - 1 - x, y + dy, col);
            }
        }
    }

    // 中央 100×50mm 红色精测基准框（用户拿尺子量这个红框宽是否正好 10.0cm × 5.0cm！）
    let rx0 = mm_to_px(40.0, dpi).round() as i32;
    let ry0 = mm_to_px(25.0, dpi).round() as i32;
    let rx1 = mm_to_px(140.0, dpi).round() as i32;
    let ry1 = mm_to_px(75.0, dpi).round() as i32;
    for t in 0..3 {
        for x in rx0..=rx1 {
            put_pixel_checked(&mut img, x, ry0 + t, accent);
            put_pixel_checked(&mut img, x, ry1 - t, accent);
        }
        for y in ry0..=ry1 {
            put_pixel_checked(&mut img, rx0 + t, y, accent);
            put_pixel_checked(&mut img, rx1 - t, y, accent);
        }
    }

    (img, (w_mm, h_mm))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_white_margins_finds_inner_content() {
        let mut img = RgbaImage::from_pixel(400, 300, Rgba([255, 255, 255, 255]));
        for y in 60..240 {
            for x in 80..320 {
                img.put_pixel(x, y, Rgba([20, 20, 20, 255]));
            }
        }
        let (l, t, r, b) = detect_white_margins(&img);
        assert!(l > 0.15 && l < 0.22, "left crop={l}");
        assert!(t > 0.15 && t < 0.22, "top crop={t}");
        assert!(r > 0.15 && r < 0.22, "right crop={r}");
        assert!(b > 0.15 && b < 0.22, "bottom crop={b}");
    }

    #[test]
    fn test_blit_rotated_bilinear_preserves_rotated_corners() {
        let mut page = RgbaImage::from_pixel(300, 300, Rgba([255, 255, 255, 255]));
        let src = RgbaImage::from_pixel(120, 60, Rgba([200, 30, 30, 255]));
        blit_rotated_bilinear(&mut page, &src, 150.0, 150.0, 45.0);
        // 中心点应为红色
        let center_px = page.get_pixel(150, 150);
        assert!(center_px[0] > 180 && center_px[1] < 60);
        // 旋转 45° 后在右上对角约 +38,+38 处（原 60*cos45≈42）应仍保留角点像素
        let diag_px = page.get_pixel(185, 185);
        assert!(diag_px[0] > 180 && diag_px[1] < 60);
        // 远离票据的角落保持纯白纸底
        let bg_px = page.get_pixel(20, 20);
        assert_eq!(*bg_px, Rgba([255, 255, 255, 255]));
    }
}
