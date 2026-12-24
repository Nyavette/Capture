use windows_sys::Win32::Graphics::Gdi::*;

use crate::platform::windows::wide;

pub(super) struct SettingsResources {
    pub(super) hfont_title: HFONT,
    pub(super) hfont_row: HFONT,
    pub(super) hfont_sub: HFONT,
    pub(super) hfont_btn: HFONT,
    pub(super) hfont_key: HFONT,
}

const UI_FONT: &str = "Microsoft JhengHei UI";
const KEY_FONT: &str = "Segoe UI";

impl SettingsResources {
    pub(super) unsafe fn new() -> Self {
        Self {
            hfont_title: make_font(-14, FW_BOLD, UI_FONT),
            hfont_row: make_font(-13, FW_BOLD, UI_FONT),
            hfont_sub: make_font(-11, FW_NORMAL, UI_FONT),
            hfont_btn: make_font(-12, FW_BOLD, UI_FONT),
            hfont_key: make_font(-12, FW_SEMIBOLD, KEY_FONT),
        }
    }
}

impl Drop for SettingsResources {
    fn drop(&mut self) {
        unsafe {
            for font in [
                self.hfont_title,
                self.hfont_row,
                self.hfont_sub,
                self.hfont_btn,
                self.hfont_key,
            ] {
                DeleteObject(font as _);
            }
        }
    }
}

unsafe fn make_font(size: i32, weight: u32, face: &str) -> HFONT {
    CreateFontW(
        size,
        0,
        0,
        0,
        weight as i32,
        0,
        0,
        0,
        0,
        0,
        0,
        CLEARTYPE_QUALITY as u32,
        0,
        wide(face).as_ptr(),
    )
}
