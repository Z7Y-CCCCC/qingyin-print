use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use image::codecs::jpeg::JpegEncoder;
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};

use crate::image_proc::render_page_to_rgba;
use crate::model::{CanvasPage, ColorMode, PaperConfig, SourceAsset};

const PT_PER_MM: f32 = 72.0 / 25.4;

/// 导出纯净、零水印、精确毫米尺寸的多页高清 PDF 文档
pub fn export_pages_to_pdf(
    output_path: &Path,
    paper: &PaperConfig,
    pages: &[CanvasPage],
    assets: &HashMap<u64, SourceAsset>,
    dpi: u32,
    color_override: Option<ColorMode>,
    lossless_flate: bool,
) -> Result<(), String> {
    if pages.is_empty() {
        return Err("没有可导出的页面".to_string());
    }

    let (paper_w_mm, paper_h_mm) = paper.size_mm();
    let page_w_pt = paper_w_mm * PT_PER_MM;
    let page_h_pt = paper_h_mm * PT_PER_MM;

    let mut pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let mut next_id = 3i32;

    let mut page_ids = Vec::with_capacity(pages.len());

    // 先为每一页分配对象编号：page_id, image_id, content_id
    let mut page_triples = Vec::with_capacity(pages.len());
    for _ in pages {
        let p_id = Ref::new(next_id);
        let img_id = Ref::new(next_id + 1);
        let content_id = Ref::new(next_id + 2);
        next_id += 3;
        page_ids.push(p_id);
        page_triples.push((p_id, img_id, content_id));
    }

    pdf.catalog(catalog_id).pages(page_tree_id);
    pdf.pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(pages.len() as i32);

    for (page, (page_id, image_id, content_id)) in pages.iter().zip(page_triples.into_iter()) {
        let rgba = render_page_to_rgba(paper, page, assets, dpi.clamp(150, 600), color_override);
        let (img_w, img_h) = rgba.dimensions();

        // 转为紧凑 RGB 像素缓冲（PDF 纯白纸面无需 alpha 通道）
        let mut rgb_buf = Vec::with_capacity((img_w as usize) * (img_h as usize) * 3);
        for px in rgba.pixels() {
            rgb_buf.push(px[0]);
            rgb_buf.push(px[1]);
            rgb_buf.push(px[2]);
        }

        if lossless_flate {
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
            encoder
                .write_all(&rgb_buf)
                .map_err(|e| format!("压缩 PDF 图像数据失败：{e}"))?;
            let compressed = encoder
                .finish()
                .map_err(|e| format!("完成 PDF 图像压缩失败：{e}"))?;

            let mut xobj = pdf.image_xobject(image_id, &compressed);
            xobj.width(img_w as i32);
            xobj.height(img_h as i32);
            xobj.color_space().device_rgb();
            xobj.bits_per_component(8);
            xobj.filter(Filter::FlateDecode);
            xobj.finish();
        } else {
            // 高质量 95% JPEG：文件体积极小，文字与发票红章依然锐利无肉眼失真
            let mut jpeg_bytes = Vec::new();
            let mut enc = JpegEncoder::new_with_quality(&mut jpeg_bytes, 95);
            enc.encode(&rgb_buf, img_w, img_h, image::ExtendedColorType::Rgb8)
                .map_err(|e| format!("编码 PDF 图像流失败：{e}"))?;

            let mut xobj = pdf.image_xobject(image_id, &jpeg_bytes);
            xobj.width(img_w as i32);
            xobj.height(img_h as i32);
            xobj.color_space().device_rgb();
            xobj.bits_per_component(8);
            xobj.filter(Filter::DctDecode);
            xobj.finish();
        }

        let mut content = Content::new();
        content.save_state();
        content.transform([page_w_pt, 0.0, 0.0, page_h_pt, 0.0, 0.0]);
        content.x_object(Name(b"Im0"));
        content.restore_state();
        let stream_data = content.finish();
        pdf.stream(content_id, &stream_data);

        let mut pdf_page = pdf.page(page_id);
        pdf_page.parent(page_tree_id);
        pdf_page.media_box(Rect::new(0.0, 0.0, page_w_pt, page_h_pt));
        pdf_page.contents(content_id);
        pdf_page.resources().x_objects().pair(Name(b"Im0"), image_id);
        pdf_page.finish();
    }

    let final_bytes = pdf.finish();
    std::fs::write(output_path, final_bytes)
        .map_err(|e| format!("保存 PDF 文件失败（{}）：{e}", output_path.display()))?;
    Ok(())
}

/// 导出当前画布页为高清无水印 PNG 图片
pub fn export_single_page_to_png(
    output_path: &Path,
    paper: &PaperConfig,
    page: &CanvasPage,
    assets: &HashMap<u64, SourceAsset>,
    dpi: u32,
    color_override: Option<ColorMode>,
) -> Result<(), String> {
    let rgba = render_page_to_rgba(paper, page, assets, dpi.clamp(150, 600), color_override);
    rgba.save(output_path)
        .map_err(|e| format!("保存 PNG 图片失败（{}）：{e}", output_path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_proc::generate_calibration_ruler_image;
    use crate::model::{CanvasItem, ImageAdjust};
    use std::sync::Arc;

    #[test]
    fn test_export_zero_watermark_pdf_valid_header_and_size() {
        let (img, (w_mm, h_mm)) = generate_calibration_ruler_image(150);
        let asset = SourceAsset {
            id: 1,
            name: "测试标尺".to_string(),
            source_path: None,
            source_page_index: 0,
            natural_width_px: img.width(),
            natural_height_px: img.height(),
            intrinsic_mm: Some((w_mm, h_mm)),
            rgba_preview: Arc::new(img.clone()),
            rgba_original: Arc::new(img),
        };
        let mut assets = HashMap::new();
        assets.insert(1, asset);

        let mut page = CanvasPage::new(1, 1);
        page.items.push(CanvasItem {
            id: 1,
            asset_id: 1,
            label: "标尺".to_string(),
            x_mm: 15.0,
            y_mm: 20.0,
            w_mm,
            h_mm,
            rotation_quarter: 0,
            fine_angle_deg: 0.0,
            lock_aspect: true,
            adjust: ImageAdjust::default(),
        });

        let paper = PaperConfig::default();
        let tmp = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("qingyin_test_export.pdf");
        export_pages_to_pdf(&tmp, &paper, &[page], &assets, 150, None, false).unwrap();

        let bytes = std::fs::read(&tmp).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        assert!(bytes.len() > 2000);
        let _ = std::fs::remove_file(&tmp);
    }
}
