use std::collections::HashMap;

use crate::image_proc::render_page_to_rgba;
use crate::model::{CanvasPage, ColorMode, Orientation, PaperConfig, PaperPreset, SourceAsset};

#[derive(Debug, Clone)]
pub struct PrinterInfo {
    pub name: String,
    pub is_default: bool,
}

/// 枚举本机所有已安装的 Windows 打印机，并标记默认打印机
#[cfg(windows)]
pub fn list_printers() -> Vec<PrinterInfo> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Graphics::Printing::{
        EnumPrintersW, GetDefaultPrinterW, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL,
        PRINTER_INFO_4W,
    };

    let default_name = unsafe {
        let mut len: u32 = 0;
        let _ = GetDefaultPrinterW(None, &mut len);
        if len > 0 {
            let mut buf = vec![0u16; len as usize];
            if GetDefaultPrinterW(Some(PWSTR(buf.as_mut_ptr())), &mut len).as_bool() {
                wide_null_to_string(&buf)
            } else {
                String::new()
            }
        } else {
            String::new()
        }
    };

    let mut result = Vec::new();
    unsafe {
        let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
        let mut needed: u32 = 0;
        let mut returned: u32 = 0;
        let _ = EnumPrintersW(flags, PCWSTR::null(), 4, None, &mut needed, &mut returned);
        if needed == 0 {
            return result;
        }
        let mut buffer = vec![0u8; needed as usize];
        if EnumPrintersW(
            flags,
            PCWSTR::null(),
            4,
            Some(buffer.as_mut_slice()),
            &mut needed,
            &mut returned,
        )
        .is_ok()
        {
            let entries = std::slice::from_raw_parts(
                buffer.as_ptr() as *const PRINTER_INFO_4W,
                returned as usize,
            );
            for entry in entries {
                if !entry.pPrinterName.is_null() {
                    let name = pwstr_to_string(entry.pPrinterName);
                    if !name.is_empty() {
                        let is_default = !default_name.is_empty()
                            && name.eq_ignore_ascii_case(&default_name);
                        result.push(PrinterInfo { name, is_default });
                    }
                }
            }
        }
    }

    // 默认打印机置顶，其次按名称排序（过滤或放后虚拟打印仍保留给用户自由选择）
    result.sort_by(|a, b| b.is_default.cmp(&a.is_default).then(a.name.cmp(&b.name)));
    result
}

#[cfg(not(windows))]
pub fn list_printers() -> Vec<PrinterInfo> {
    Vec::new()
}

/// 弹出 Windows 打印机原生驱动高级属性窗口（可设双面打印、进纸盒、省墨等），返回驱动 DEVMODE 字节缓存
#[cfg(windows)]
pub fn open_printer_properties_dialog(
    printer_name: &str,
    paper: &PaperConfig,
    copies: u32,
    existing_devmode: Option<&[u8]>,
) -> Result<Option<Vec<u8>>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{DEVMODEW, DM_IN_BUFFER, DM_IN_PROMPT, DM_OUT_BUFFER};
    use windows::Win32::Graphics::Printing::{
        ClosePrinter, DocumentPropertiesW, OpenPrinterW, PRINTER_HANDLE,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    let wide_name = to_wide_null(printer_name);
    let mut hprinter = PRINTER_HANDLE::default();
    unsafe {
        OpenPrinterW(PCWSTR(wide_name.as_ptr()), &mut hprinter, None)
            .map_err(|e| format!("无法打开打印机「{printer_name}」：{e}"))?;
    }

    struct PrinterGuard(PRINTER_HANDLE);
    impl Drop for PrinterGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = ClosePrinter(self.0);
            }
        }
    }
    let _guard = PrinterGuard(hprinter);

    let mut dm_buf = build_configured_devmode(hprinter, &wide_name, paper, copies, existing_devmode)?;
    let hwnd = unsafe { GetForegroundWindow() };

    let ret = unsafe {
        DocumentPropertiesW(
            Some(hwnd),
            hprinter,
            PCWSTR(wide_name.as_ptr()),
            Some(dm_buf.as_mut_ptr() as *mut DEVMODEW),
            Some(dm_buf.as_ptr() as *const DEVMODEW),
            (DM_IN_BUFFER | DM_OUT_BUFFER | DM_IN_PROMPT).0,
        )
    };

    // IDOK == 1
    if ret == 1 {
        Ok(Some(dm_buf))
    } else {
        Ok(None)
    }
}

#[cfg(not(windows))]
pub fn open_printer_properties_dialog(
    _printer_name: &str,
    _paper: &PaperConfig,
    _copies: u32,
    _existing_devmode: Option<&[u8]>,
) -> Result<Option<Vec<u8>>, String> {
    Err("仅支持 Windows 系统原生打印机属性".to_string())
}

/// 通过 Windows 原生 GDI 高精度打印指定页面（精确对齐物理纸张毫米坐标，零水印）
#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
pub fn print_pages_native(
    printer_name: &str,
    job_title: &str,
    paper: &PaperConfig,
    pages: &[CanvasPage],
    assets: &HashMap<u64, SourceAsset>,
    dpi: u32,
    copies: u32,
    color_override: Option<ColorMode>,
    custom_devmode: Option<&[u8]>,
) -> Result<(), String> {
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{
        CreateDCW, DeleteDC, GetDeviceCaps, SetStretchBltMode, StretchDIBits, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DEVMODEW, DIB_RGB_COLORS, HALFTONE, HDC, HORZRES,
        PHYSICALHEIGHT, PHYSICALOFFSETX, PHYSICALOFFSETY, PHYSICALWIDTH, SRCCOPY, VERTRES,
    };
    use windows::Win32::Graphics::Printing::{ClosePrinter, OpenPrinterW, PRINTER_HANDLE};
    use windows::Win32::Storage::Xps::{AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};

    if pages.is_empty() {
        return Err("当前没有可打印的页面".to_string());
    }
    if printer_name.trim().is_empty() {
        return Err("请先选择一台打印机".to_string());
    }

    let wide_printer = to_wide_null(printer_name);
    let wide_driver = to_wide_null("WINSPOOL");

    let mut hprinter = PRINTER_HANDLE::default();
    unsafe {
        OpenPrinterW(PCWSTR(wide_printer.as_ptr()), &mut hprinter, None)
            .map_err(|e| format!("无法连接打印机「{printer_name}」：{e}"))?;
    }

    let dm_buf = {
        struct PrinterGuard(PRINTER_HANDLE);
        impl Drop for PrinterGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = ClosePrinter(self.0);
                }
            }
        }
        let _guard = PrinterGuard(hprinter);
        build_configured_devmode(hprinter, &wide_printer, paper, copies.clamp(1, 99), custom_devmode)?
    };

    let hdc = unsafe {
        CreateDCW(
            PCWSTR(wide_driver.as_ptr()),
            PCWSTR(wide_printer.as_ptr()),
            PCWSTR::null(),
            Some(dm_buf.as_ptr() as *const DEVMODEW),
        )
    };
    if hdc.is_invalid() {
        return Err(format!("创建打印机设备上下文失败（{printer_name}），请检查打印机连接状态。"));
    }

    struct DcGuard(HDC);
    impl Drop for DcGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
    let _dc_guard = DcGuard(hdc);

    let wide_title = to_wide_null(job_title);
    let mut doc_info: DOCINFOW = unsafe { std::mem::zeroed() };
    doc_info.cbSize = std::mem::size_of::<DOCINFOW>() as i32;
    doc_info.lpszDocName = PCWSTR(wide_title.as_ptr());

    let job_id = unsafe { StartDocW(hdc, &doc_info) };
    if job_id <= 0 {
        return Err("启动 Windows 打印任务失败（用户可能取消了保存对话框或打印机离线）".to_string());
    }

    // 读取真实物理纸张像素与硬件不可打印偏置，实现 1:1 精确毫米输出
    let (phys_w, phys_h, offset_x, offset_y) = unsafe {
        let mut pw = GetDeviceCaps(Some(hdc), PHYSICALWIDTH);
        let mut ph = GetDeviceCaps(Some(hdc), PHYSICALHEIGHT);
        let ox = GetDeviceCaps(Some(hdc), PHYSICALOFFSETX);
        let oy = GetDeviceCaps(Some(hdc), PHYSICALOFFSETY);
        if pw <= 0 {
            pw = GetDeviceCaps(Some(hdc), HORZRES);
        }
        if ph <= 0 {
            ph = GetDeviceCaps(Some(hdc), VERTRES);
        }
        (pw.max(1), ph.max(1), ox.max(0), oy.max(0))
    };

    let render_dpi = dpi.clamp(150, 600);

    for (idx, page) in pages.iter().enumerate() {
        if unsafe { StartPage(hdc) } <= 0 {
            unsafe {
                AbortDoc(hdc);
            }
            return Err(format!("开始打印第 {} 页失败", idx + 1));
        }

        let rgba = render_page_to_rgba(paper, page, assets, render_dpi, color_override);
        let (bmp_w, bmp_h) = rgba.dimensions();

        // Windows GDI 32bpp BI_RGB 像素排列顺序为 BGRA（小端 0x00RRGGBB），必须交换 R/B 以保留正确发票红章！
        let mut bgra = Vec::with_capacity((bmp_w as usize) * (bmp_h as usize) * 4);
        for px in rgba.pixels() {
            bgra.push(px[2]); // B
            bgra.push(px[1]); // G
            bgra.push(px[0]); // R
            bgra.push(255);   // X
        }

        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = bmp_w as i32;
        bmi.bmiHeader.biHeight = -(bmp_h as i32); // 负高度表示自上而下扫描行
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        unsafe {
            let _ = SetStretchBltMode(hdc, HALFTONE);
            let drawn = StretchDIBits(
                hdc,
                -offset_x,
                -offset_y,
                phys_w,
                phys_h,
                0,
                0,
                bmp_w as i32,
                bmp_h as i32,
                Some(bgra.as_ptr() as *const c_void),
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            if drawn == 0 {
                AbortDoc(hdc);
                return Err(format!("向打印机发送第 {} 页图像数据失败", idx + 1));
            }
            if EndPage(hdc) <= 0 {
                AbortDoc(hdc);
                return Err(format!("结束第 {} 页打印失败", idx + 1));
            }
        }
    }

    if unsafe { EndDoc(hdc) } <= 0 {
        return Err("结束打印任务失败".to_string());
    }

    Ok(())
}

#[cfg(not(windows))]
#[allow(clippy::too_many_arguments)]
pub fn print_pages_native(
    _printer_name: &str,
    _job_title: &str,
    _paper: &PaperConfig,
    _pages: &[CanvasPage],
    _assets: &HashMap<u64, SourceAsset>,
    _dpi: u32,
    _copies: u32,
    _color_override: Option<ColorMode>,
    _custom_devmode: Option<&[u8]>,
) -> Result<(), String> {
    Err("原生直接打印仅在 Windows 下可用，请使用导出 PDF 功能".to_string())
}

#[cfg(windows)]
fn build_configured_devmode(
    hprinter: windows::Win32::Graphics::Printing::PRINTER_HANDLE,
    wide_printer: &[u16],
    paper: &PaperConfig,
    copies: u32,
    existing_devmode: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{
        DEVMODEW, DMORIENT_LANDSCAPE, DMORIENT_PORTRAIT, DM_COPIES, DM_IN_BUFFER, DM_ORIENTATION,
        DM_OUT_BUFFER, DM_PAPERLENGTH, DM_PAPERSIZE, DM_PAPERWIDTH,
    };
    use windows::Win32::Graphics::Printing::DocumentPropertiesW;

    let needed = unsafe {
        DocumentPropertiesW(
            None,
            hprinter,
            PCWSTR(wide_printer.as_ptr()),
            None,
            None,
            0,
        )
    };
    if needed <= 0 {
        return Err("无法读取打印机 DEVMODE 配置尺寸".to_string());
    }
    let dm_len = (needed as usize).max(std::mem::size_of::<DEVMODEW>());

    let mut dm_buf = if let Some(saved) = existing_devmode {
        if saved.len() == dm_len {
            saved.to_vec()
        } else {
            vec![0u8; dm_len]
        }
    } else {
        vec![0u8; dm_len]
    };

    if existing_devmode.map_or(true, |s| s.len() != dm_len) {
        let rc = unsafe {
            DocumentPropertiesW(
                None,
                hprinter,
                PCWSTR(wide_printer.as_ptr()),
                Some(dm_buf.as_mut_ptr() as *mut DEVMODEW),
                None,
                DM_OUT_BUFFER.0,
            )
        };
        if rc < 0 {
            return Err("获取打印机默认配置失败".to_string());
        }
    }

    unsafe {
        let dm = &mut *(dm_buf.as_mut_ptr() as *mut DEVMODEW);
        let dm_paper_id = paper.preset.windows_dm_paper_id();
        let (pw_mm, ph_mm) = paper.size_mm();

        dm.Anonymous1.Anonymous1.dmOrientation = match paper.orientation {
            Orientation::Portrait => DMORIENT_PORTRAIT as i16,
            Orientation::Landscape => DMORIENT_LANDSCAPE as i16,
        };
        dm.dmFields |= DM_ORIENTATION;

        if matches!(
            paper.preset,
            PaperPreset::A4
                | PaperPreset::A5
                | PaperPreset::B5Iso
                | PaperPreset::A3
                | PaperPreset::Letter
        ) {
            dm.Anonymous1.Anonymous1.dmPaperSize = dm_paper_id;
            dm.dmFields |= DM_PAPERSIZE;
            dm.dmFields &= !(DM_PAPERWIDTH | DM_PAPERLENGTH);
        } else {
            // 自定义或票据专用纸张：单位为 0.1 mm，纵向基准写入并由 dmOrientation 控制方向
            let short_mm = pw_mm.min(ph_mm);
            let long_mm = pw_mm.max(ph_mm);
            dm.Anonymous1.Anonymous1.dmPaperSize = 256; // DMPAPER_USER
            dm.Anonymous1.Anonymous1.dmPaperWidth = (short_mm * 10.0).round() as i16;
            dm.Anonymous1.Anonymous1.dmPaperLength = (long_mm * 10.0).round() as i16;
            dm.dmFields |= DM_PAPERSIZE | DM_PAPERWIDTH | DM_PAPERLENGTH;
        }

        dm.Anonymous1.Anonymous1.dmCopies = copies.clamp(1, 99) as i16;
        dm.dmFields |= DM_COPIES;

        // 让打印机驱动校验并合并修改后的参数
        let _ = DocumentPropertiesW(
            None,
            hprinter,
            PCWSTR(wide_printer.as_ptr()),
            Some(dm as *mut DEVMODEW),
            Some(dm as *const DEVMODEW),
            (DM_IN_BUFFER | DM_OUT_BUFFER).0,
        );
    }

    Ok(dm_buf)
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn wide_null_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

#[cfg(windows)]
unsafe fn pwstr_to_string(ptr: windows::core::PWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *ptr.0.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(ptr.0, len);
    String::from_utf16_lossy(slice)
}
