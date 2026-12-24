use std::ptr;

use windows_sys::Win32::Foundation::{HANDLE, HWND};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    LoadImageW, HICON, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED,
};

pub(crate) const TOOLBAR_BG: u32 = 0x00302828;
pub(crate) const BUTTON_BG_ACTIVE: u32 = 0x00605040;
pub(crate) const ICON_COPY: u32 = 0x00F7C34F;
pub(crate) const ICON_CANCEL: u32 = 0x009A9AEF;

pub(crate) fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 載入 capture.rc 的共享圖示，生命週期由 Windows 管理。
/// 視窗類別可保留空的 hIconSm，讓 Windows 從同一資源選取小圖示。
pub(crate) fn app_icon() -> HICON {
    unsafe {
        LoadImageW(
            GetModuleHandleW(ptr::null()),
            std::ptr::without_provenance::<u16>(1), // MAKEINTRESOURCEW(1) in capture.rc
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE | LR_SHARED,
        ) as HICON
    }
}

pub(crate) fn bitmapinfo_header(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 0,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [RGBQUAD {
            rgbBlue: 0,
            rgbGreen: 0,
            rgbRed: 0,
            rgbReserved: 0,
        }],
    }
}

/// Create a top-down 32-bit DIB initialized from BGRA pixels.
/// The caller owns the returned GDI handles.
pub(crate) unsafe fn create_dib(
    width: i32,
    height: i32,
    pixels: &[u8],
) -> (HDC, HBITMAP, *const u8) {
    if width <= 0
        || height <= 0
        || (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            != Some(pixels.len())
    {
        return (ptr::null_mut(), ptr::null_mut(), ptr::null());
    }
    let (memory_dc, bitmap, bits) = create_dib_uninit(width, height);
    if !bits.is_null() {
        ptr::copy_nonoverlapping(pixels.as_ptr(), bits, pixels.len());
    }
    (memory_dc, bitmap, bits as *const u8)
}

/// Create a zero-initialized top-down 32-bit DIB for direct writes.
/// The caller owns the returned GDI handles.
pub(crate) unsafe fn create_dib_uninit(width: i32, height: i32) -> (HDC, HBITMAP, *mut u8) {
    let failed = (ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
    if width <= 0 || height <= 0 {
        return failed;
    }
    let memory_dc = CreateCompatibleDC(ptr::null_mut());
    if memory_dc.is_null() {
        return failed;
    }
    let bitmap_info = bitmapinfo_header(width, height);
    let mut bits: *mut std::ffi::c_void = ptr::null_mut();
    let bitmap = CreateDIBSection(memory_dc, &bitmap_info, 0, &mut bits, 0 as HANDLE, 0);
    if bitmap.is_null() || bits.is_null() || SelectObject(memory_dc, bitmap as _).is_null() {
        DeleteDC(memory_dc);
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        return failed;
    }
    (memory_dc, bitmap, bits as *mut u8)
}

pub(crate) unsafe fn with_pen(hdc: HDC, width: i32, color: u32, draw: impl FnOnce(HDC)) {
    let pen = CreatePen(PS_SOLID, width, color);
    let old_pen = SelectObject(hdc, pen as _);
    draw(hdc);
    SelectObject(hdc, old_pen);
    DeleteObject(pen as _);
}

pub(crate) unsafe fn with_hollow_pen(hdc: HDC, width: i32, color: u32, draw: impl FnOnce(HDC)) {
    let pen = CreatePen(PS_SOLID, width, color);
    let null_brush = GetStockObject(NULL_BRUSH);
    let old_pen = SelectObject(hdc, pen as _);
    let old_brush = SelectObject(hdc, null_brush);
    draw(hdc);
    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_brush);
    DeleteObject(pen as _);
}

pub(crate) unsafe fn draw_copy_icon(hdc: HDC, x: i32, y: i32, color: u32) {
    with_hollow_pen(hdc, 1, color, |target| {
        Rectangle(target, x + 5, y, x + 17, y + 13);
        Rectangle(target, x, y + 4, x + 12, y + 17);
        MoveToEx(target, x + 3, y + 8, ptr::null_mut());
        LineTo(target, x + 9, y + 8);
        MoveToEx(target, x + 3, y + 11, ptr::null_mut());
        LineTo(target, x + 9, y + 11);
        MoveToEx(target, x + 3, y + 14, ptr::null_mut());
        LineTo(target, x + 7, y + 14);
    });
}

pub(crate) unsafe fn draw_cancel_icon(hdc: HDC, x: i32, y: i32, color: u32) {
    with_pen(hdc, 2, color, |target| {
        MoveToEx(target, x + 3, y + 3, ptr::null_mut());
        LineTo(target, x + 16, y + 16);
        MoveToEx(target, x + 15, y + 3, ptr::null_mut());
        LineTo(target, x + 2, y + 16);
    });
}

/// SetWindowRgn transfers ownership only on success.
pub(crate) unsafe fn apply_region(hwnd: HWND, region: HRGN, redraw: i32) -> bool {
    if region.is_null() {
        return false;
    }
    if SetWindowRgn(hwnd, region, redraw) == 0 {
        let err = std::io::Error::last_os_error();
        DeleteObject(region);
        log::warn!("Window region: {err}");
        return false;
    }
    true
}

#[cfg(test)]
#[path = "../../tests/7_tests/platform.windows.taskbar_icons.rs"]
mod taskbar_icons;

#[cfg(test)]
mod allocation_tests {
    use super::*;
    include!("../../tests/3_tests/platform.windows.allocation_tests.rs");
    include!("../../tests/1_tests/platform.windows.allocation_tests.rs");
}
