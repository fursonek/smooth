//! Native Windows thumbnail & file preview loader for Smooth File Explorer.
//! - Images: WIC fast downscaled decoding (`image::load`).
//! - Videos / PDFs / documents: `IShellItemImageFactory::GetImage` (native OS thumbnails).
//! - Text / code files: safe UTF-8 snippet reader (first 4 KB).
use crate::image::Pixels;
use std::fs::File;
use std::io::Read;
use windows::core::*;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug)]
pub enum FilePreview {
    Image { pixels: Pixels, src_w: u32, src_h: u32 },
    Text { snippet: String, truncated: bool },
    None,
}

pub fn is_image_ext(ext: &str) -> bool {
    matches!(ext, "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "ico" | "tif" | "tiff" | "avif" | "jfif")
}

pub fn is_shell_thumb_ext(ext: &str) -> bool {
    matches!(ext, "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" | "pdf" | "doc" | "docx" | "ppt" | "pptx" | "xls" | "xlsx" | "svg")
}

pub fn is_text_ext(ext: &str) -> bool {
    matches!(
        ext,
        "txt" | "md" | "log" | "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "go" | "c" | "cpp" | "h" | "hpp" | "cs" | "java" | "kt" | "toml" | "json" | "yaml" | "yml" | "xml" | "html" | "css" | "sql" | "sh" | "ps1" | "bat" | "ini" | "cfg" | "csv" | "slint"
    )
}

/// Load a thumbnail (`max` px on longest side) for images, videos, PDFs, or text files.
pub fn load_thumbnail(path: &str, ext: &str, max: u32) -> FilePreview {
    if is_image_ext(ext) {
        let dims = image_dimensions(path).unwrap_or((0, 0));
        if let Ok(pixels) = crate::image::load(path, max) {
            let (sw, sh) = if dims.0 > 0 { dims } else { (pixels.w, pixels.h) };
            return FilePreview::Image { pixels, src_w: sw, src_h: sh };
        }
        return FilePreview::None;
    }
    if is_shell_thumb_ext(ext) {
        if let Some(pixels) = shell_thumbnail(path, max as i32) {
            let (w, h) = (pixels.w, pixels.h);
            return FilePreview::Image { pixels, src_w: w, src_h: h };
        }
        return FilePreview::None;
    }
    if is_text_ext(ext) {
        if let Some((snippet, truncated)) = read_text_snippet(path, 3_072) {
            return FilePreview::Text { snippet, truncated };
        }
    }
    FilePreview::None
}

/// Fast image header dimension query via WIC without decoding full pixel buffers.
pub fn image_dimensions(path: &str) -> Option<(u32, u32)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let f = crate::image::wic().ok()?;
        let d = f.CreateDecoderFromFilename(&HSTRING::from(path), None, windows::Win32::Foundation::GENERIC_READ, windows::Win32::Graphics::Imaging::WICDecodeMetadataCacheOnDemand).ok()?;
        let fr = d.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        fr.GetSize(&mut w, &mut h).ok()?;
        Some((w, h))
    }
}

/// Extract a native Windows Shell thumbnail (video frame, PDF page 1, SVG, Office doc).
pub fn shell_thumbnail(path: &str, size: i32) -> Option<Pixels> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let hbmp = factory.GetImage(SIZE { cx: size, cy: size }, SIIGBF_THUMBNAILONLY | SIIGBF_RESIZETOFIT).ok()?;
        let res = hbitmap_to_pixels(hbmp);
        let _ = DeleteObject(hbmp.into());
        res
    }
}

unsafe fn hbitmap_to_pixels(hbmp: HBITMAP) -> Option<Pixels> {
    let mut bm = BITMAP::default();
    if GetObjectW(hbmp.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as _)) == 0 {
        return None;
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight.unsigned_abs() as i32);
    if w <= 0 || h <= 0 || w > 2048 || h > 2048 {
        return None;
    }
    let screen = GetDC(None);
    let dc = CreateCompatibleDC(Some(screen));
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
    let got = GetDIBits(dc, hbmp, 0, h as u32, Some(bgra.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
    let _ = DeleteDC(dc);
    let _ = ReleaseDC(None, screen);
    if got == 0 {
        return None;
    }
    // Some shell thumbnails return alpha=0 for opaque frames; normalize cleanly.
    let any_alpha = bgra.chunks_exact(4).any(|p| p[3] != 0);
    if !any_alpha {
        for p in bgra.chunks_exact_mut(4) {
            p[3] = 255;
        }
    } else {
        for p in bgra.chunks_exact_mut(4) {
            let af = p[3] as f32 / 255.0;
            p[0] = (p[0] as f32 * af).round() as u8;
            p[1] = (p[1] as f32 * af).round() as u8;
            p[2] = (p[2] as f32 * af).round() as u8;
        }
    }
    Some(Pixels { w: w as u32, h: h as u32, bgra })
}

pub fn read_text_snippet(path: &str, max_bytes: usize) -> Option<(String, bool)> {
    let mut f = File::open(path).ok()?;
    let meta = f.metadata().ok()?;
    let truncated = meta.len() > max_bytes as u64;
    let to_read = (meta.len() as usize).min(max_bytes);
    let mut buf = vec![0u8; to_read];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    // Reject obvious binary files containing NUL bytes.
    if buf.iter().take(512).any(|&b| b == 0) {
        return None;
    }
    let s = String::from_utf8_lossy(&buf).replace("\r\n", "\n").replace('\t', "  ");
    Some((s, truncated))
}
