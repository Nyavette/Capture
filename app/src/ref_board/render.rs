use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;

use super::canvas::Canvas;
use super::item::BoardItem;
use super::{handle_positions, HANDLE_SIZE};

// ── checkerboard background ─────────────────────

const CHECK_SIZE: i32 = 16;
const CHECK_LIGHT: u32 = 0x00404040; // BGR gray
const CHECK_DARK: u32 = 0x00303030;

/// Fill the compose HDC with a checkerboard pattern
/// that scrolls with the viewport.
pub(super) unsafe fn draw_background(hdc: HDC, win_w: i32, win_h: i32, canvas: &Canvas) {
    let br_light = CreateSolidBrush(CHECK_LIGHT);
    let br_dark = CreateSolidBrush(CHECK_DARK);

    // Offset the grid by viewport so it scrolls
    let ox = (canvas.offset_x % (CHECK_SIZE * 2) as f64) as i32;
    let oy = (canvas.offset_y % (CHECK_SIZE * 2) as f64) as i32;

    let start_col = -(ox / CHECK_SIZE) - 2;
    let start_row = -(oy / CHECK_SIZE) - 2;
    let end_col = start_col + (win_w / CHECK_SIZE) + 4;
    let end_row = start_row + (win_h / CHECK_SIZE) + 4;

    for row in start_row..end_row {
        for col in start_col..end_col {
            let x = col * CHECK_SIZE + ox;
            let y = row * CHECK_SIZE + oy;
            let r = RECT {
                left: x.max(0),
                top: y.max(0),
                right: (x + CHECK_SIZE).min(win_w),
                bottom: (y + CHECK_SIZE).min(win_h),
            };
            if r.right <= r.left || r.bottom <= r.top {
                continue;
            }
            let br = if (col + row) % 2 == 0 {
                br_light
            } else {
                br_dark
            };
            FillRect(hdc, &r, br);
        }
    }

    DeleteObject(br_light as _);
    DeleteObject(br_dark as _);
}

/// Render all board items onto the compose HDC.
pub(super) unsafe fn draw_items(
    hdc: HDC,
    win_w: i32,
    win_h: i32,
    canvas: &Canvas,
    items: &[BoardItem],
    selected_id: Option<u64>,
) {
    SetStretchBltMode(hdc, HALFTONE);
    SetBrushOrgEx(hdc, 0, 0, std::ptr::null_mut());

    for item in items {
        let (sx, sy) = canvas.canvas_to_screen(item.x, item.y);
        let sw = (item.width * canvas.zoom) as i32;
        let sh = (item.height * canvas.zoom) as i32;
        let sx = sx as i32;
        let sy = sy as i32;

        // Visibility cull
        if sx + sw <= 0 || sy + sh <= 0 || sx >= win_w || sy >= win_h || sw <= 0 || sh <= 0 {
            continue;
        }

        StretchBlt(
            hdc,
            sx,
            sy,
            sw,
            sh,
            item.hdc,
            0,
            0,
            item.orig_w,
            item.orig_h,
            SRCCOPY,
        );

        // Selection border
        if selected_id == Some(item.id) {
            draw_selection_border(hdc, sx, sy, sw, sh);
        }
    }
}

// ── selection indicator ─────────────────────────

const SEL_BORDER_COLOR: u32 = 0x00FF8C37; // orange
const SEL_BORDER_W: i32 = 2;
const HANDLE_COLOR: u32 = 0x00FFFFFF;

unsafe fn draw_selection_border(hdc: HDC, x: i32, y: i32, w: i32, h: i32) {
    // Dashed border
    let pen = CreatePen(PS_SOLID, SEL_BORDER_W, SEL_BORDER_COLOR);
    let null_br = GetStockObject(NULL_BRUSH);
    let op = SelectObject(hdc, pen as _);
    let ob = SelectObject(hdc, null_br);
    Rectangle(hdc, x, y, x + w, y + h);
    SelectObject(hdc, op);
    SelectObject(hdc, ob);
    DeleteObject(pen as _);

    // 8 resize handles (corners + edge midpoints)
    let handle_br = CreateSolidBrush(HANDLE_COLOR);
    let hs = HANDLE_SIZE;

    for (hx, hy, _) in handle_positions(x, y, w, h) {
        let r = RECT {
            left: hx,
            top: hy,
            right: hx + hs,
            bottom: hy + hs,
        };
        FillRect(hdc, &r, handle_br);
    }
    DeleteObject(handle_br as _);
}
