//! 由 GDI 把剪貼簿點陣圖轉到自有緩衝區，避免對外部 DIB 呼叫 GlobalSize。
use crate::platform::windows::bitmapinfo_header;
use std::mem::size_of;
use windows_sys::Win32::{
    Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, GetDIBits, GetObjectW, BITMAP, BITMAPINFOHEADER,
        DIB_RGB_COLORS, HBITMAP,
    },
    System::{
        DataExchange::{GetClipboardData, GetClipboardSequenceNumber},
        Ole::CF_BITMAP,
    },
};

const MAX_DIB_BYTES: usize = 256 * 1024 * 1024;
const HEADER: usize = size_of::<BITMAPINFOHEADER>();

pub(super) fn read_dib(_clipboard: &clipboard_win::Clipboard) -> Option<Vec<u8>> {
    // Windows 也能從 CF_DIB 和 CF_DIBV5 合成 CF_BITMAP。
    if !clipboard_win::raw::is_format_avail(CF_BITMAP as u32) {
        return None;
    }
    unsafe {
        let bitmap = GetClipboardData(CF_BITMAP as u32);
        let seq = GetClipboardSequenceNumber();
        let bytes = copy_bitmap(bitmap)?;
        (seq == GetClipboardSequenceNumber()).then_some(bytes)
    }
}

fn snapshot_size(width: i32, height: i32) -> Option<usize> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let pixels = (width as usize).checked_mul(height as usize)?;
    let size = pixels.checked_mul(4)?.checked_add(HEADER)?;
    (size <= MAX_DIB_BYTES).then_some(size)
}

// 呼叫端保留點陣圖的所有權，讀取期間不可將它選入 DC。
unsafe fn copy_bitmap(bitmap: HBITMAP) -> Option<Vec<u8>> {
    let mut desc = BITMAP::default();
    let len = size_of::<BITMAP>() as i32;
    if bitmap.is_null() || GetObjectW(bitmap, len, (&mut desc as *mut BITMAP).cast()) != len {
        return None;
    }
    let (w, h) = (desc.bmWidth, desc.bmHeight);
    let size = snapshot_size(w, h)?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size).ok()?;
    bytes.resize(size, 0u8);
    let mut info = bitmapinfo_header(w, h);
    let dc = CreateCompatibleDC(std::ptr::null_mut());
    if dc.is_null() {
        return None;
    }
    let rows = GetDIBits(
        dc,
        bitmap,
        0,
        h as u32,
        bytes[HEADER..].as_mut_ptr().cast(),
        &mut info,
        DIB_RGB_COLORS,
    );
    DeleteDC(dc);
    if rows != h {
        return None;
    }
    bytes
        .as_mut_ptr()
        .cast::<BITMAPINFOHEADER>()
        .write_unaligned(bitmapinfo_header(w, h).bmiHeader);
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::{CreateDIBSection, DeleteObject};

    include!("../../tests/0_tests/clip_history.snapshot.tests.rs");
}
