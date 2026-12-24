use windows_sys::Win32::Graphics::Gdi::*;

use crate::platform::windows::wide;

use super::session::OverlaySession;
use super::{State, COLOR_WHITE, MAG_BORDER_COLOR, MAG_INFO_BG_COLOR};

/// Owns every GDI resource used by one overlay invocation.
/// A `State` only borrows the numeric handles while the window is alive;
/// destruction is centralized here so error paths cannot leak resources.
pub(super) struct OverlayResources {
    width: i32,
    height: i32,
    hdc_orig: HDC,
    hdc_dark: HDC,
    hdc_compose: HDC,
    hbmp_orig: HBITMAP,
    hbmp_dark: HBITMAP,
    hbmp_compose: HBITMAP,
    orig_bits: *const u8,
    compose_bits: *mut u8,
    mag_font: HFONT,
    pen_border: HPEN,
    pen_cross: HPEN,
    pen_white: HPEN,
    pen_info_border: HPEN,
    pen_sel_border: HPEN,
    brush_info_bg: HBRUSH,
}

impl OverlayResources {
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn new(
        width: i32,
        height: i32,
        orig_bits: *const u8,
        compose_bits: *mut u8,
        hdc_orig: HDC,
        hdc_dark: HDC,
        hdc_compose: HDC,
        hbmp_orig: HBITMAP,
        hbmp_dark: HBITMAP,
        hbmp_compose: HBITMAP,
    ) -> Self {
        Self {
            width,
            height,
            hdc_orig,
            hdc_dark,
            hdc_compose,
            hbmp_orig,
            hbmp_dark,
            hbmp_compose,
            orig_bits,
            compose_bits,
            mag_font: CreateFontW(
                17,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                0,
                0,
                wide("Consolas").as_ptr(),
            ),
            pen_border: CreatePen(0, 2, MAG_BORDER_COLOR),
            pen_cross: CreatePen(0, 1, super::MAG_CROSS_COLOR),
            pen_white: CreatePen(0, 1, COLOR_WHITE),
            pen_info_border: CreatePen(0, 1, MAG_BORDER_COLOR),
            pen_sel_border: CreatePen(0, 2, COLOR_WHITE),
            brush_info_bg: CreateSolidBrush(MAG_INFO_BG_COLOR),
        }
    }

    pub(super) fn bind_state(&self, session: OverlaySession) -> State {
        State {
            layer: Default::default(),
            frame: Default::default(),
            compose_is_dark: Default::default(),
            width: self.width,
            height: self.height,
            hdc_orig: self.hdc_orig,
            hdc_dark: self.hdc_dark,
            hdc_compose: self.hdc_compose,
            orig_bits: self.orig_bits,
            compose_bits: self.compose_bits,
            mag_font: self.mag_font,
            pen_border: self.pen_border,
            pen_cross: self.pen_cross,
            pen_white: self.pen_white,
            pen_info_border: self.pen_info_border,
            pen_sel_border: self.pen_sel_border,
            brush_info_bg: self.brush_info_bg,
            session,
        }
    }
}

impl Drop for OverlayResources {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.hdc_orig);
            DeleteDC(self.hdc_dark);
            DeleteDC(self.hdc_compose);
            DeleteObject(self.mag_font as _);
            DeleteObject(self.pen_border as _);
            DeleteObject(self.pen_cross as _);
            DeleteObject(self.pen_white as _);
            DeleteObject(self.pen_info_border as _);
            DeleteObject(self.pen_sel_border as _);
            DeleteObject(self.brush_info_bg as _);
            DeleteObject(self.hbmp_orig as _);
            DeleteObject(self.hbmp_dark as _);
            DeleteObject(self.hbmp_compose as _);
        }
    }
}
