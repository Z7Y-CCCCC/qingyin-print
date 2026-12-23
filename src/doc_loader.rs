use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::RgbaImage;

use crate::image_proc::make_preview_image;
use crate::model::{PdfEngine, SourceAsset};

pub const PREVIEW_MAX_SIDE_PX: u32 = 1400;

/// 刚解析完成的原始素材数据（尚未分配最终 Asset ID）
pub struct LoadedAssetData {
    pub name: String,
    pub source_path: Option<PathBuf>,
    pub source_page_index: usize,
    pub intrinsic_mm: Option<(f32, f32)>,
    pub rgba_original: RgbaImage,
}

impl LoadedAssetData {
    pub fn into_source_asset(self, id: u64) -> SourceAsset {
        let (w, h) = self.rgba_original.dimensions();
        let preview = make_preview_image(&self.rgba_original, PREVIEW_MAX_SIDE_PX);
        SourceAsset {
            id,
            name: self.name,
            source_path: self.source_path,
            source_page_index: self.source_page_index,
            natural_width_px: w,
            natural_height_px: h,
            intrinsic_mm: self.intrinsic_mm,
            rgba_original: Arc::new(self.rgba_original),
            rgba_preview: Arc::new(preview),
        }
    }
}

/// 根据文件扩展名自动分发加载图片、PDF 或国标 OFD 电子发票
pub fn load_file_assets(
    path: &Path,
    pdf_engine: PdfEngine,
    render_dpi: u32,
) -> Result<Vec<LoadedAssetData>, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("未命名文档")
        .to_string();

    match ext.as_str() {
        "pdf" => load_pdf_file(path, &file_name, pdf_engine, render_dpi),
        "ofd" => load_ofd_file(path, &file_name, render_dpi),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" => {
            load_image_file(path, &file_name)
        }
        _ => {
            // 尝试按图片解码兜底
            load_image_file(path, &file_name).map_err(|_| {
                format!(
                    "不支持的文件格式「.{ext}」。支持 PDF、OFD 电子发票及 PNG/JPG/WebP/BMP/TIFF 图片。"
                )
            })
        }
    }
}

fn load_image_file(path: &Path, file_name: &str) -> Result<Vec<LoadedAssetData>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("读取文件失败（{file_name}）：{e}"))?;
    let dyn_img = image::load_from_memory(&bytes)
        .map_err(|e| format!("解析图片失败（{file_name}）：{e}"))?;
    let rgba = dyn_img.to_rgba8();
    Ok(vec![LoadedAssetData {
        name: file_name.to_string(),
        source_path: Some(path.to_path_buf()),
        source_page_index: 0,
        intrinsic_mm: None,
        rgba_original: rgba,
    }])
}

/// 从系统剪贴板读取截图并转为素材
pub fn load_clipboard_image(seq_num: usize) -> Result<LoadedAssetData, String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("无法访问系统剪贴板：{e}"))?;
    let img = clipboard
        .get_image()
        .map_err(|_| "剪贴板中当前没有图片。请先截图（如 Win+Shift+S）后再按 Ctrl+V。".to_string())?;
    let rgba = RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned())
        .ok_or_else(|| "剪贴板图像缓冲区尺寸异常".to_string())?;
    Ok(LoadedAssetData {
        name: format!("剪贴板截图 #{seq_num}"),
        source_path: None,
        source_page_index: 0,
        intrinsic_mm: None,
        rgba_original: rgba,
    })
}

/// 使用纯 Rust 国标引擎 sofd 加载渲染 OFD 电子发票/客票
fn load_ofd_file(
    path: &Path,
    file_name: &str,
    render_dpi: u32,
) -> Result<Vec<LoadedAssetData>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("读取 OFD 文件失败（{file_name}）：{e}"))?;
    let doc = sofd::Document::open_bytes(&bytes)
        .map_err(|e| format!("解析 OFD 文档失败（{file_name}）：{e}"))?;
    let page_count = doc.page_count();
    if page_count == 0 {
        return Err(format!("OFD 文件不包含任何页面：{file_name}"));
    }

    let dpi = render_dpi.clamp(150, 600) as f64;
    let mut opts = sofd::RenderOptions::default();
    opts.dpi = dpi;

    let mut out = Vec::with_capacity(page_count);
    for idx in 0..page_count {
        let raster = doc
            .render_page(idx, &opts)
            .map_err(|e| format!("渲染 OFD 第 {} 页失败：{e}", idx + 1))?;
        let rgba_bytes = raster.rgba_bytes();
        let rgba = RgbaImage::from_raw(raster.width, raster.height, rgba_bytes)
            .ok_or_else(|| format!("OFD 第 {} 页图像缓冲区尺寸异常", idx + 1))?;

        let w_mm = (raster.width as f32) / (dpi as f32) * 25.4;
        let h_mm = (raster.height as f32) / (dpi as f32) * 25.4;
        let name = if page_count > 1 {
            format!("{file_name} [第{}页]", idx + 1)
        } else {
            file_name.to_string()
        };

        out.push(LoadedAssetData {
            name,
            source_path: Some(path.to_path_buf()),
            source_page_index: idx,
            intrinsic_mm: Some((w_mm, h_mm)),
            rgba_original: rgba,
        });
    }

    Ok(out)
}

/// 加载 PDF：支持 Windows 系统原生引擎与纯 Rust Hayro 引擎，并在失败时自动回退
fn load_pdf_file(
    path: &Path,
    file_name: &str,
    engine: PdfEngine,
    render_dpi: u32,
) -> Result<Vec<LoadedAssetData>, String> {
    let dpi = render_dpi.clamp(150, 600);
    match engine {
        PdfEngine::WindowsNative => {
            #[cfg(windows)]
            {
                match load_pdf_windows_native(path, file_name, dpi) {
                    Ok(v) => Ok(v),
                    Err(win_err) => {
                        // 自动回退到内置纯 Rust Hayro 引擎，确保尽可能不报错
                        load_pdf_hayro(path, file_name, dpi).map_err(|hayro_err| {
                            format!(
                                "PDF 解析失败（{file_name}）：系统引擎({win_err})；内置引擎({hayro_err})"
                            )
                        })
                    }
                }
            }
            #[cfg(not(windows))]
            {
                load_pdf_hayro(path, file_name, dpi)
            }
        }
        PdfEngine::HayroPureRust => match load_pdf_hayro(path, file_name, dpi) {
            Ok(v) => Ok(v),
            Err(hayro_err) => {
                #[cfg(windows)]
                {
                    load_pdf_windows_native(path, file_name, dpi).map_err(|win_err| {
                        format!(
                            "PDF 解析失败（{file_name}）：内置引擎({hayro_err})；系统引擎({win_err})"
                        )
                    })
                }
                #[cfg(not(windows))]
                {
                    Err(hayro_err)
                }
            }
        },
    }
}

/// 内置纯 Rust PDF 渲染引擎（hayro）
fn load_pdf_hayro(
    path: &Path,
    file_name: &str,
    render_dpi: u32,
) -> Result<Vec<LoadedAssetData>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("读取 PDF 失败：{e}"))?;
    let pdf = hayro::hayro_syntax::Pdf::new(Arc::new(bytes))
        .map_err(|e| format!("Hayro 解析 PDF 结构失败：{e:?}"))?;

    let pages = pdf.pages();
    if pages.is_empty() {
        return Err("PDF 文档没有页面".to_string());
    }

    let cache = hayro::RenderCache::new();
    let interp_settings = hayro::hayro_interpret::InterpreterSettings::default();
    let render_settings = hayro::RenderSettings::default();

    let mut out = Vec::with_capacity(pages.len());
    for (idx, page) in pages.iter().enumerate() {
        let (pt_w, pt_h) = page.render_dimensions();
        let w_mm = pt_w / 72.0 * 25.4;
        let h_mm = pt_h / 72.0 * 25.4;

        let desired_scale = render_dpi as f32 / 72.0;
        // 限制最大像素边长 5600px，兼顾超清与低内存占用
        let max_side_pt = pt_w.max(pt_h).max(1.0);
        let scale = desired_scale.min(5600.0 / max_side_pt).max(0.5);

        let pixmap = hayro::render(
            page,
            &cache,
            &interp_settings,
            &render_settings,
            &hayro::PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: hayro::vello_cpu::color::palette::css::WHITE,
            },
        );

        let w = pixmap.width() as u32;
        let h = pixmap.height() as u32;
        let rgba = RgbaImage::from_raw(w, h, pixmap.data_as_u8_slice().to_vec())
            .ok_or_else(|| format!("Hayro 渲染第 {} 页像素缓冲区异常", idx + 1))?;

        let name = if pages.len() > 1 {
            format!("{file_name} [第{}页]", idx + 1)
        } else {
            file_name.to_string()
        };

        out.push(LoadedAssetData {
            name,
            source_path: Some(path.to_path_buf()),
            source_page_index: idx,
            intrinsic_mm: Some((w_mm, h_mm)),
            rgba_original: rgba,
        });
    }

    Ok(out)
}

/// Windows 10/11 系统原生 PDF 渲染引擎（Windows.Data.Pdf，完整支持国标宋体/楷体/仿宋等系统字体）
#[cfg(windows)]
fn load_pdf_windows_native(
    path: &Path,
    file_name: &str,
    render_dpi: u32,
) -> Result<Vec<LoadedAssetData>, String> {
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    let pdf_bytes = std::fs::read(path).map_err(|e| format!("读取 PDF 文件失败：{e}"))?;
    let file_name_owned = file_name.to_string();
    let path_owned = path.to_path_buf();

    // 在独立的 MTA 线程执行 WinRT 同步等待，彻底避免与 UI 线程 STA 死锁
    let handle = std::thread::spawn(move || -> Result<Vec<LoadedAssetData>, String> {
        let com_inited = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
        struct ComGuard(bool);
        impl Drop for ComGuard {
            fn drop(&mut self) {
                if self.0 {
                    unsafe { CoUninitialize() };
                }
            }
        }
        let _guard = ComGuard(com_inited);

        let mem_stream =
            InMemoryRandomAccessStream::new().map_err(|e| format!("创建内存流失败：{e}"))?;
        let writer = DataWriter::CreateDataWriter(&mem_stream)
            .map_err(|e| format!("创建数据写入器失败：{e}"))?;
        writer
            .WriteBytes(&pdf_bytes)
            .map_err(|e| format!("写入 PDF 字节失败：{e}"))?;
        writer
            .StoreAsync()
            .map_err(|e| format!("提交流异步失败：{e}"))?
            .get()
            .map_err(|e| format!("提交 PDF 流失败：{e}"))?;
        let _ = writer.DetachStream();
        mem_stream
            .Seek(0)
            .map_err(|e| format!("重置流位置失败：{e}"))?;

        let pdf_doc = PdfDocument::LoadFromStreamAsync(&mem_stream)
            .map_err(|e| format!("启动系统 PDF 加载失败：{e}"))?
            .get()
            .map_err(|e| format!("系统 PDF 引擎无法打开此文件：{e}"))?;

        let page_count = pdf_doc
            .PageCount()
            .map_err(|e| format!("获取 PDF 页数失败：{e}"))?;
        if page_count == 0 {
            return Err("PDF 文档没有页面".to_string());
        }

        let mut results = Vec::with_capacity(page_count as usize);

        for idx in 0..page_count {
            let page = pdf_doc
                .GetPage(idx)
                .map_err(|e| format!("读取 PDF 第 {} 页失败：{e}", idx + 1))?;
            let size = page
                .Size()
                .map_err(|e| format!("获取 PDF 第 {} 页尺寸失败：{e}", idx + 1))?;

            // Windows.Data.Pdf Page.Size 单位为 DIP (96 DPI)
            let w_mm = size.Width / 96.0 * 25.4;
            let h_mm = size.Height / 96.0 * 25.4;

            let scale = (render_dpi as f32 / 96.0)
                .min(5600.0 / size.Width.max(size.Height).max(1.0))
                .max(0.5);
            let dst_w = ((size.Width * scale).round() as u32).max(16);
            let dst_h = ((size.Height * scale).round() as u32).max(16);

            let opts = PdfPageRenderOptions::new()
                .map_err(|e| format!("初始化渲染选项失败：{e}"))?;
            opts.SetDestinationWidth(dst_w)
                .map_err(|e| format!("设置输出宽度失败：{e}"))?;
            opts.SetDestinationHeight(dst_h)
                .map_err(|e| format!("设置输出高度失败：{e}"))?;

            let out_stream = InMemoryRandomAccessStream::new()
                .map_err(|e| format!("创建渲染输出流失败：{e}"))?;
            page.RenderWithOptionsToStreamAsync(&out_stream, &opts)
                .map_err(|e| format!("启动第 {} 页渲染失败：{e}", idx + 1))?
                .get()
                .map_err(|e| format!("渲染第 {} 页失败：{e}", idx + 1))?;

            let stream_size = out_stream
                .Size()
                .map_err(|e| format!("获取渲染结果大小失败：{e}"))? as usize;
            let input_stream = out_stream
                .GetInputStreamAt(0)
                .map_err(|e| format!("定位渲染输出流失败：{e}"))?;
            let reader = DataReader::CreateDataReader(&input_stream)
                .map_err(|e| format!("创建流读取器失败：{e}"))?;
            reader
                .LoadAsync(stream_size as u32)
                .map_err(|e| format!("启动读取渲染像素失败：{e}"))?
                .get()
                .map_err(|e| format!("读取渲染像素失败：{e}"))?;

            let mut png_bytes = vec![0u8; stream_size];
            reader
                .ReadBytes(&mut png_bytes)
                .map_err(|e| format!("拷贝渲染图像字节失败：{e}"))?;

            let rgba = image::load_from_memory(&png_bytes)
                .map_err(|e| format!("解码 PDF 第 {} 页渲染图失败：{e}", idx + 1))?
                .to_rgba8();

            let name = if page_count > 1 {
                format!("{file_name_owned} [第{}页]", idx + 1)
            } else {
                file_name_owned.clone()
            };

            results.push(LoadedAssetData {
                name,
                source_path: Some(path_owned.clone()),
                source_page_index: idx as usize,
                intrinsic_mm: Some((w_mm, h_mm)),
                rgba_original: rgba,
            });
        }

        Ok(results)
    });

    handle
        .join()
        .map_err(|_| "Windows PDF 渲染后台线程异常退出".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export_pdf::export_pages_to_pdf;
    use crate::image_proc::generate_calibration_ruler_image;
    use crate::model::{CanvasItem, CanvasPage, ImageAdjust, PaperConfig};
    use crate::win_print::list_printers;
    use std::collections::HashMap;

    #[test]
    fn test_dual_pdf_engines_and_printer_enum_roundtrip() {
        // 1. 生成一份真实 A4 PDF
        let (img, (w_mm, h_mm)) = generate_calibration_ruler_image(150);
        let asset = SourceAsset {
            id: 1,
            name: "测试票据".to_string(),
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

        let tmp_pdf = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("qingyin_roundtrip_test.pdf");
        export_pages_to_pdf(&tmp_pdf, &PaperConfig::default(), &[page], &assets, 150, None, false)
            .expect("导出测试 PDF 失败");

        // 2. 使用内置纯 Rust Hayro 引擎解析渲染该 PDF
        let hayro_pages =
            load_file_assets(&tmp_pdf, PdfEngine::HayroPureRust, 150).expect("Hayro 解析失败");
        assert_eq!(hayro_pages.len(), 1);
        let (hw, hh) = hayro_pages[0].rgba_original.dimensions();
        assert!(hw > 1000 && hh > 1500, "Hayro 渲染尺寸异常: {hw}x{hh}");
        let (hm_w, hm_h) = hayro_pages[0].intrinsic_mm.expect("应识别出物理毫米尺寸");
        assert!((hm_w - 210.0).abs() < 1.5 && (hm_h - 297.0).abs() < 1.5);

        // 3. 在 Windows 上验证系统原生 Windows.Data.Pdf 引擎解析渲染该 PDF
        #[cfg(windows)]
        {
            let win_pages = load_pdf_windows_native(&tmp_pdf, "roundtrip.pdf", 150)
                .expect("Windows 原生 PDF 引擎渲染失败");
            assert_eq!(win_pages.len(), 1);
            let (ww, wh) = win_pages[0].rgba_original.dimensions();
            assert!(ww > 1000 && wh > 1500, "Windows PDF 渲染尺寸异常: {ww}x{wh}");
            let (wm_w, wm_h) = win_pages[0].intrinsic_mm.expect("应识别出物理毫米尺寸");
            assert!((wm_w - 210.0).abs() < 1.5 && (wm_h - 297.0).abs() < 1.5);
        }

        // 4. 验证 Windows 原生打印机枚举
        let printers = list_printers();
        assert!(!printers.is_empty(), "应检测到本机打印机");

        let _ = std::fs::remove_file(&tmp_pdf);
    }
}

