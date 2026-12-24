use std::time::Duration;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::platform::windows::wide;

const SS_CENTER_STYLE: u32 = 0x0001;
const SS_CENTER_IMAGE_STYLE: u32 = 0x0200;

pub fn show_text_copied(character_count: usize) {
    let message = crate::localized_format!(
        "已複製 {character_count} 個字",
        "Characters copied: {character_count}"
    );
    show_message(message);
}

pub fn show_screenshot_saved() {
    show_message(
        crate::language::tr("截圖已儲存至下載資料夾", "Screenshot saved to Downloads").to_owned(),
    );
}

pub fn show_ocr_download_result(result: Result<(), String>) {
    show_message(
        if result.is_ok() {
            crate::language::tr("高精度識別已可使用", "Enhanced text recognition is ready")
        } else {
            crate::language::tr("高精度識別下載失敗", "Text recognition download failed")
        }
        .to_owned(),
    );
}

pub fn show_clipboard_hotkey_failed(label: &str) {
    show_message(crate::localized_format!(
        "剪貼簿快捷鍵 {label} 被占用",
        "Clipboard shortcut {label} is in use"
    ));
}

fn show_message(message: String) {
    if let Err(e) = std::thread::Builder::new()
        .name("capture-toast".into())
        .spawn(move || unsafe { show(&message) })
    {
        log::error!("Background thread: {e}");
    }
}

unsafe fn show(message: &str) {
    let width = 220;
    let height = 52;
    let screen_width = GetSystemMetrics(SM_CXSCREEN);
    let screen_height = GetSystemMetrics(SM_CYSCREEN);
    let x = (screen_width - width - 24).max(0);
    let y = (screen_height - height - 56).max(0);
    let class_name = wide("STATIC");
    let text = wide(message);
    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class_name.as_ptr(),
        text.as_ptr(),
        WS_POPUP | WS_VISIBLE | SS_CENTER_STYLE | SS_CENTER_IMAGE_STYLE,
        x,
        y,
        width,
        height,
        0 as HWND,
        0 as HMENU,
        0 as HINSTANCE,
        std::ptr::null(),
    );
    if hwnd.is_null() {
        return;
    }
    let font = CreateFontW(
        18,
        0,
        0,
        0,
        500,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        wide("Microsoft JhengHei UI").as_ptr(),
    );
    SendMessageW(hwnd, WM_SETFONT, font as usize, 1);
    SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        x,
        y,
        width,
        height,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    UpdateWindow(hwnd);
    std::thread::sleep(Duration::from_millis(1500));
    DestroyWindow(hwnd);
    if !font.is_null() {
        DeleteObject(font as _);
    }
}
