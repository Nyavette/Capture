use image::RgbaImage;
use xcap::Monitor;

pub fn capture_primary_monitor() -> Result<RgbaImage, String> {
    let monitors = Monitor::all().map_err(|e| format!("Failed to enumerate monitors: {e}"))?;
    let primary = monitors
        .into_iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .ok_or_else(|| "No primary monitor found".to_string())?;
    primary
        .capture_image()
        .map_err(|e| format!("Failed to capture: {e}"))
}

/// 原地交換每個像素的紅藍通道（RGBA↔BGRA，兩個方向相同）。
/// 以 32 位元整數為單位處理，編譯器可一次處理多個像素。
pub fn swap_rb_inplace(buf: &mut [u8]) {
    for pixel in buf.chunks_exact_mut(4) {
        let p = u32::from_le_bytes([pixel[0], pixel[1], pixel[2], pixel[3]]);
        pixel.copy_from_slice(&swap_rb(p).to_le_bytes());
    }
}

/// 複製並交換紅藍通道（RGBA↔BGRA）；`src` 與 `dst` 等長。
pub fn swap_rb_copy(src: &[u8], dst: &mut [u8]) {
    for (target, source) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let p = u32::from_le_bytes([source[0], source[1], source[2], source[3]]);
        target.copy_from_slice(&swap_rb(p).to_le_bytes());
    }
}

#[inline(always)]
fn swap_rb(p: u32) -> u32 {
    (p & 0xFF00_FF00) | ((p >> 16) & 0xFF) | ((p & 0xFF) << 16)
}

/// 從每列 `stride` 位元組的來源，複製自 `first_row` 列起的若干列（每列只取 `row_bytes`）到 `rows`。
pub fn copy_rows(
    pixels: &[u8],
    stride: usize,
    row_bytes: usize,
    first_row: usize,
    rows: &mut [u8],
) {
    if stride == row_bytes {
        let start = first_row * stride;
        rows.copy_from_slice(&pixels[start..start + rows.len()]);
        return;
    }
    for (index, target) in rows.chunks_exact_mut(row_bytes).enumerate() {
        let start = (first_row + index) * stride;
        target.copy_from_slice(&pixels[start..start + row_bytes]);
    }
}

/// 直接從帶有列間距的 BGRA 像素裁切選區，並轉換成 RGBA。
pub fn crop_bgra_to_rgba(
    bgra: &[u8],
    full_w: u32,
    stride: usize,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
) -> Result<RgbaImage, String> {
    let full_h = if stride == 0 {
        0
    } else {
        (bgra.len() / stride) as u32
    };
    let x = x.min(full_w);
    let y = y.min(full_h);
    let w = w.min(full_w - x);
    let h = h.min(full_h - y);
    if w == 0 || h == 0 {
        return Err("截圖範圍沒有可用像素".into());
    }
    let row_bytes = (w * 4) as usize;
    let mut out = vec![0u8; row_bytes * h as usize];
    // 大範圍時分給多個核心，各自轉換不重疊的列。
    let bands = crate::pixel_effects::band_count(w as usize * h as usize);
    let band_bytes = (h as usize).div_ceil(bands) * row_bytes;
    crate::pixel_effects::run_bands(&mut out, band_bytes, |offset, rows| {
        let first_row = offset / row_bytes;
        for (index, dst) in rows.chunks_exact_mut(row_bytes).enumerate() {
            let src_off = (y as usize + first_row + index) * stride + (x as usize) * 4;
            swap_rb_copy(&bgra[src_off..src_off + row_bytes], dst);
        }
    });
    Ok(RgbaImage::from_raw(w, h, out).expect("crop_bgra_to_rgba: invalid dims"))
}

#[cfg(windows)]
mod dxgi;

#[cfg(windows)]
pub use dxgi::{DxgiCapture, DxgiFrame};

#[cfg(test)]
mod tests {
    use super::{crop_bgra_to_rgba, swap_rb_copy, swap_rb_inplace};

    include!("../../tests/1_tests/capture.tests.rs");

    include!("../../tests/0_tests/capture.tests.rs");
}
