use std::ptr;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;

pub(super) use super::toolbar_layout::{
    alpha_from_slider_x, pt_in_rect, ArrowStyleMenuRect, BtnRect, ShapeStyleMenuRect,
    StyleMenuRect, ALPHA_MAX, ALPHA_MIN, BTN_H, BTN_W, SHAPE_COLORS, SHAPE_THICKNESSES, TB_TOTAL_W,
};
use super::toolbar_layout::{
    arrow_style_menu_rects as calculate_arrow_style_menu_rects,
    shape_style_menu_rects as calculate_shape_style_menu_rects,
    style_menu_rects as calculate_style_menu_rects, toolbar_rects as calculate_toolbar_rects,
    LayoutInput,
};
use super::{ArrowStyle, MosaicStyle, State, ToolMode, COLOR_WHITE};
use crate::platform::windows::{
    draw_cancel_icon as draw_icon_cancel, draw_copy_icon as draw_icon_copy,
    with_hollow_pen as with_pen_hollow, with_pen, BUTTON_BG_ACTIVE as BTN_BG_ACTIVE, ICON_CANCEL,
    ICON_COPY, TOOLBAR_BG as TB_BG,
};

// ── toolbar geometry ────────────────────────────

const ICON_SIZE: i32 = 18;

// ── toolbar colors (BGR format for GDI) ────────

const BTN_BG_INACTIVE: u32 = 0x00403030;
const ICON_TOOL: u32 = 0x00FFD880;
const ICON_SAVE: u32 = 0x0084C781;
const ICON_COPY_PATH: u32 = 0x0070A0E5;
const ICON_OCR: u32 = 0x00E6C15A;
const ICON_PIN: u32 = 0x003838E8; // RGB(232,56,56)
const ICON_DONE: u32 = 0x0084C781;

// ── shared palette / thickness arrays ──────────

pub(super) fn toolbar_rects(st: &State, sel: &RECT) -> BtnRect {
    calculate_toolbar_rects(layout_input(st), sel)
}

fn layout_input(st: &State) -> LayoutInput {
    LayoutInput {
        screen_width: st.width,
        screen_height: st.height,
        toolbar_position: st.toolbar_pos,
        pin_edit: st.lock_selection,
        anchor: st.menu_anchor().map(|[left, top, right, bottom]| RECT {
            left,
            top,
            right,
            bottom,
        }),
    }
}

// ── mosaic style menu ──────────────────────────

pub(super) fn style_menu_rects(st: &State, sel: &RECT) -> StyleMenuRect {
    calculate_style_menu_rects(layout_input(st), sel)
}

// ── arrow style menu ────────────────────────────

pub(super) fn arrow_style_menu_rects(st: &State, sel: &RECT) -> ArrowStyleMenuRect {
    calculate_arrow_style_menu_rects(layout_input(st), sel)
}

// ── shape style menu ───────────────────────────

const ALPHA_TRACK_H: i32 = 10;

pub(super) fn shape_style_menu_rects(st: &State, sel: &RECT, tool: ToolMode) -> ShapeStyleMenuRect {
    calculate_shape_style_menu_rects(layout_input(st), sel, tool)
}

/// Blend fg over bg (both BGR) at given alpha.
fn blend_bgr(fg: u32, bg: u32, a: u8) -> u32 {
    let a = a as u32;
    let inv = 255 - a;
    let mut out = 0u32;
    for shift in [0, 8, 16] {
        let f = (fg >> shift) & 0xFF;
        let b = (bg >> shift) & 0xFF;
        out |= ((f * a + b * inv) / 255) << shift;
    }
    out
}

// ── draw ────────────────────────────────────────

pub(super) unsafe fn draw_toolbar(st: &State, sel: &RECT) {
    let btns = toolbar_rects(st, sel);
    let hdc = st.hdc_compose;

    // Toolbar background
    let tb = RECT {
        left: btns.grip_r.left - 4,
        top: btns.grip_r.top - 4,
        right: btns.cancel_r.right + 4,
        bottom: btns.cancel_r.bottom + 4,
    };
    let bg_br = CreateSolidBrush(TB_BG);
    FillRect(hdc, &tb, bg_br);
    DeleteObject(bg_br as _);

    // Grip (drag handle): two columns of dots
    let gcx = (btns.grip_r.left + btns.grip_r.right) / 2;
    let gcy = (btns.grip_r.top + btns.grip_r.bottom) / 2;
    let dot_br = CreateSolidBrush(ICON_TOOL);
    for col in 0..2 {
        for row in 0..3 {
            let dx = gcx - 4 + col * 5;
            let dy = gcy - 7 + row * 6;
            let dot = RECT {
                left: dx,
                top: dy,
                right: dx + 2,
                bottom: dy + 2,
            };
            FillRect(hdc, &dot, dot_br);
        }
    }
    DeleteObject(dot_br as _);

    let tool_bg = |active| {
        if active {
            BTN_BG_ACTIVE
        } else {
            BTN_BG_INACTIVE
        }
    };

    // 選擇物件
    draw_icon_btn(
        hdc,
        &btns.pick_r,
        tool_bg(st.tool_mode == ToolMode::Pick),
        |h, x, y| draw_icon_pick(h, x, y, ICON_TOOL),
    );
    // Arrow/Line button
    draw_icon_btn(
        hdc,
        &btns.arrow_r,
        tool_bg(st.tool_mode == ToolMode::Arrow),
        |h, x, y| {
            if st.arrow_style == ArrowStyle::Line {
                draw_icon_line(h, x, y, ICON_TOOL);
            } else {
                draw_icon_arrow(h, x, y, ICON_TOOL);
            }
        },
    );
    // Rect button
    draw_icon_btn(
        hdc,
        &btns.rect_r,
        tool_bg(st.tool_mode == ToolMode::Rect),
        |h, x, y| {
            draw_icon_rect(h, x, y, ICON_TOOL);
        },
    );
    // Ellipse button
    draw_icon_btn(
        hdc,
        &btns.ellipse_r,
        tool_bg(st.tool_mode == ToolMode::Ellipse),
        |h, x, y| {
            draw_icon_ellipse(h, x, y, ICON_TOOL);
        },
    );
    // Mosaic button
    draw_icon_btn(
        hdc,
        &btns.mosaic_r,
        tool_bg(st.tool_mode == ToolMode::Mosaic),
        |h, x, y| {
            if st.mosaic_style == MosaicStyle::GaussianBlur {
                draw_icon_blur(h, x, y, ICON_TOOL);
            } else {
                draw_icon_mosaic(h, x, y, ICON_TOOL);
            }
        },
    );
    // Highlight button
    let hl_bg = tool_bg(st.tool_mode == ToolMode::Highlighter);
    draw_icon_btn(hdc, &btns.highlight_r, hl_bg, |h, x, y| {
        draw_icon_highlight(h, x, y, ICON_TOOL, hl_bg);
    });
    draw_icon_btn(
        hdc,
        &btns.brush_r,
        tool_bg(st.tool_mode == ToolMode::Brush),
        |h, x, y| draw_icon_brush(h, x, y, ICON_TOOL),
    );
    // Pin button（編輯釘選圖時改為「完成 ✓」）
    if st.lock_selection {
        draw_icon_btn(hdc, &btns.pin_r, BTN_BG_INACTIVE, |h, x, y| {
            draw_icon_done(h, x, y, ICON_DONE)
        });
    } else {
        draw_icon_btn(hdc, &btns.pin_r, BTN_BG_INACTIVE, |h, x, y| {
            draw_icon_pin(h, x, y, ICON_PIN);
        });
    }
    // Board button
    draw_icon_btn(hdc, &btns.board_r, BTN_BG_INACTIVE, |h, x, y| {
        draw_icon_board(h, x, y, ICON_TOOL);
    });
    // Save
    draw_icon_btn(hdc, &btns.save_r, BTN_BG_INACTIVE, |h, x, y| {
        draw_icon_save(h, x, y, ICON_SAVE);
    });
    // Save a temporary PNG and copy its path
    draw_icon_btn(hdc, &btns.claude_r, BTN_BG_INACTIVE, |h, x, y| {
        draw_icon_copy_path(h, x, y, ICON_COPY_PATH);
    });
    // OCR text selection
    draw_icon_btn(hdc, &btns.ocr_r, BTN_BG_INACTIVE, |h, x, y| {
        draw_icon_ocr(h, x, y, ICON_OCR);
    });
    // Copy
    draw_icon_btn(hdc, &btns.copy_r, BTN_BG_INACTIVE, |h, x, y| {
        draw_icon_copy(h, x, y, ICON_COPY);
    });
    // Cancel
    draw_icon_btn(hdc, &btns.cancel_r, BTN_BG_INACTIVE, |h, x, y| {
        draw_icon_cancel(h, x, y, ICON_CANCEL);
    });
}

/// 選擇物件：滑鼠游標箭頭。
unsafe fn draw_icon_pick(hdc: HDC, x: i32, y: i32, color: u32) {
    let outline = [
        POINT { x: x + 4, y: y + 1 },
        POINT {
            x: x + 4,
            y: y + 15,
        },
        POINT {
            x: x + 8,
            y: y + 11,
        },
        POINT {
            x: x + 11,
            y: y + 17,
        },
        POINT {
            x: x + 13,
            y: y + 16,
        },
        POINT {
            x: x + 10,
            y: y + 10,
        },
        POINT {
            x: x + 15,
            y: y + 10,
        },
        POINT { x: x + 4, y: y + 1 },
    ];
    with_pen(hdc, 2, color, |h| {
        Polyline(h, outline.as_ptr(), outline.len() as i32);
    });
}

/// Check mark ✓.
unsafe fn draw_icon_done(hdc: HDC, x: i32, y: i32, color: u32) {
    with_pen(hdc, 2, color, |h| {
        MoveToEx(h, x + 2, y + 9, ptr::null_mut());
        LineTo(h, x + 7, y + 14);
        LineTo(h, x + 16, y + 4);
    });
}

/// Pen icon: a thin wavy stroke (what the pen draws).
unsafe fn draw_icon_brush(hdc: HDC, x: i32, y: i32, color: u32) {
    let pts = [
        POINT {
            x: x + 1,
            y: y + 13,
        },
        POINT { x: x + 4, y: y + 3 },
        POINT { x: x + 7, y: y + 3 },
        POINT { x: x + 8, y: y + 9 },
        POINT {
            x: x + 9,
            y: y + 15,
        },
        POINT {
            x: x + 13,
            y: y + 15,
        },
        POINT {
            x: x + 17,
            y: y + 4,
        },
    ];
    with_pen(hdc, 2, color, |h| {
        PolyBezier(h, pts.as_ptr(), pts.len() as u32);
    });
}

/// Letter T framed by four scan corners.
unsafe fn draw_icon_ocr(hdc: HDC, x: i32, y: i32, col: u32) {
    with_pen(hdc, 2, col, |h| {
        MoveToEx(h, x, y + 5, ptr::null_mut());
        LineTo(h, x, y);
        LineTo(h, x + 5, y);
        MoveToEx(h, x + 13, y, ptr::null_mut());
        LineTo(h, x + 18, y);
        LineTo(h, x + 18, y + 5);
        MoveToEx(h, x, y + 13, ptr::null_mut());
        LineTo(h, x, y + 18);
        LineTo(h, x + 5, y + 18);
        MoveToEx(h, x + 13, y + 18, ptr::null_mut());
        LineTo(h, x + 18, y + 18);
        LineTo(h, x + 18, y + 13);
        MoveToEx(h, x + 5, y + 5, ptr::null_mut());
        LineTo(h, x + 13, y + 5);
        MoveToEx(h, x + 9, y + 5, ptr::null_mut());
        LineTo(h, x + 9, y + 14);
    });
}

unsafe fn draw_icon_btn(hdc: HDC, r: &RECT, bg: u32, draw_icon: impl FnOnce(HDC, i32, i32)) {
    let brush = CreateSolidBrush(bg);
    FillRect(hdc, r, brush);
    DeleteObject(brush as _);
    let ix = r.left + (BTN_W - ICON_SIZE) / 2;
    let iy = r.top + (BTN_H - ICON_SIZE) / 2;
    draw_icon(hdc, ix, iy);
}

// ── GDI resource helpers ────────────────────────

// ── icon drawing ────────────────────────────────

/// Hollow rectangle icon
unsafe fn draw_icon_rect(hdc: HDC, x: i32, y: i32, col: u32) {
    with_pen_hollow(hdc, 2, col, |h| {
        Rectangle(h, x + 1, y + 2, x + 17, y + 16);
    });
}

/// Hollow ellipse icon (circle)
unsafe fn draw_icon_ellipse(hdc: HDC, x: i32, y: i32, col: u32) {
    with_pen_hollow(hdc, 2, col, |h| {
        Ellipse(h, x + 2, y + 1, x + 16, y + 17);
    });
}

/// Two overlapping documents (copy)
/// Downward arrow into tray (save)
unsafe fn draw_icon_save(hdc: HDC, x: i32, y: i32, col: u32) {
    with_pen(hdc, 2, col, |h| {
        let cx = x + 9;
        MoveToEx(h, cx, y + 1, ptr::null_mut());
        LineTo(h, cx, y + 11);
        MoveToEx(h, cx - 5, y + 7, ptr::null_mut());
        LineTo(h, cx, y + 12);
        MoveToEx(h, cx + 5, y + 7, ptr::null_mut());
        LineTo(h, cx, y + 12);
        MoveToEx(h, x + 1, y + 10, ptr::null_mut());
        LineTo(h, x + 1, y + 16);
        LineTo(h, x + 17, y + 16);
        LineTo(h, x + 17, y + 10);
    });
}

/// Grid pattern (mosaic)
unsafe fn draw_icon_mosaic(hdc: HDC, x: i32, y: i32, col: u32) {
    let br = CreateSolidBrush(col);
    for row in 0..4 {
        for c in 0..4 {
            if (row + c) % 2 == 0 {
                let r = RECT {
                    left: x + c * 4,
                    top: y + row * 4,
                    right: x + c * 4 + 4,
                    bottom: y + row * 4 + 4,
                };
                FillRect(hdc, &r, br);
            }
        }
    }
    DeleteObject(br as _);
}

/// Concentric circles (blur icon)
unsafe fn draw_icon_blur(hdc: HDC, x: i32, y: i32, col: u32) {
    with_pen_hollow(hdc, 1, col, |h| {
        let cx = x + 8;
        let cy = y + 8;
        Ellipse(h, cx - 3, cy - 3, cx + 3, cy + 3);
        Ellipse(h, cx - 6, cy - 6, cx + 6, cy + 6);
        Ellipse(h, cx - 9, cy - 9, cx + 9, cy + 9);
    });
}

/// 複製檔案路徑：有摺角和文字的文件，後方另露出一張紙。
unsafe fn draw_icon_copy_path(hdc: HDC, x: i32, y: i32, col: u32) {
    with_pen(hdc, 1, col, |h| {
        MoveToEx(h, x + 3, y + 4, ptr::null_mut());
        LineTo(h, x + 1, y + 4);
        LineTo(h, x + 1, y + 17);
        LineTo(h, x + 12, y + 17);
        LineTo(h, x + 12, y + 15);

        MoveToEx(h, x + 5, y + 1, ptr::null_mut());
        LineTo(h, x + 12, y + 1);
        LineTo(h, x + 16, y + 5);
        LineTo(h, x + 16, y + 14);
        LineTo(h, x + 5, y + 14);
        LineTo(h, x + 5, y + 1);
        MoveToEx(h, x + 12, y + 1, ptr::null_mut());
        LineTo(h, x + 12, y + 5);
        LineTo(h, x + 16, y + 5);

        MoveToEx(h, x + 7, y + 8, ptr::null_mut());
        LineTo(h, x + 15, y + 8);
        MoveToEx(h, x + 7, y + 11, ptr::null_mut());
        LineTo(h, x + 13, y + 11);
    });
}

/// Arrow icon (diagonal line with arrowhead)
unsafe fn draw_icon_arrow(hdc: HDC, x: i32, y: i32, col: u32) {
    with_pen(hdc, 2, col, |h| {
        MoveToEx(h, x + 3, y + 15, ptr::null_mut());
        LineTo(h, x + 15, y + 3);
        // Arrowhead
        MoveToEx(h, x + 15, y + 3, ptr::null_mut());
        LineTo(h, x + 9, y + 3);
        MoveToEx(h, x + 15, y + 3, ptr::null_mut());
        LineTo(h, x + 15, y + 9);
    });
}

/// Line icon (diagonal line)
unsafe fn draw_icon_line(hdc: HDC, x: i32, y: i32, col: u32) {
    with_pen(hdc, 2, col, |h| {
        MoveToEx(h, x + 3, y + 15, ptr::null_mut());
        LineTo(h, x + 15, y + 3);
    });
}

/// Highlight icon: small chisel marker above a
/// translucent band (tool + the stroke it leaves).
unsafe fn draw_icon_highlight(hdc: HDC, x: i32, y: i32, col: u32, bg: u32) {
    let band = RECT {
        left: x,
        top: y + 13,
        right: x + 14,
        bottom: y + 18,
    };
    let br = CreateSolidBrush(blend_bgr(col, bg, 128));
    FillRect(hdc, &band, br);
    DeleteObject(br as _);
    with_pen(hdc, 1, col, |h| {
        // Marker body
        MoveToEx(h, x + 8, y + 9, ptr::null_mut());
        LineTo(h, x + 14, y + 3);
        LineTo(h, x + 17, y + 6);
        LineTo(h, x + 11, y + 12);
        LineTo(h, x + 8, y + 9);
        // Chisel tip
        LineTo(h, x + 7, y + 11);
        LineTo(h, x + 9, y + 12);
        LineTo(h, x + 11, y + 12);
    });
}

/// Pin icon (📌 pushpin)
unsafe fn draw_icon_pin(hdc: HDC, x: i32, y: i32, col: u32) {
    // Round head (filled)
    let br = CreateSolidBrush(col);
    let ob = SelectObject(hdc, br as _);
    with_pen(hdc, 1, col, |h| {
        Ellipse(h, x + 6, y + 1, x + 16, y + 9);
    });
    SelectObject(hdc, ob);
    DeleteObject(br as _);
    // Needle
    with_pen(hdc, 2, 0x00BBBBBB, |h| {
        MoveToEx(h, x + 8, y + 8, ptr::null_mut());
        LineTo(h, x + 2, y + 16);
    });
}

/// Board icon (2x2 grid = reference board)
unsafe fn draw_icon_board(hdc: HDC, x: i32, y: i32, col: u32) {
    with_pen_hollow(hdc, 1, col, |h| {
        // Top-left
        Rectangle(h, x + 1, y + 1, x + 8, y + 8);
        // Top-right
        Rectangle(h, x + 10, y + 1, x + 17, y + 8);
        // Bottom-left
        Rectangle(h, x + 1, y + 10, x + 8, y + 17);
        // Bottom-right
        Rectangle(h, x + 10, y + 10, x + 17, y + 17);
    });
}

// X mark (cancel) is shared from platform::windows.
// ── style menus drawing ─────────────────────────

/// 物件選單底部的刪除鍵（紅色 ✗）；一般的工具選單沒有這顆鍵。
unsafe fn draw_delete_button(hdc: HDC, r: &RECT) {
    if r.bottom <= r.top {
        return;
    }
    let brush = CreateSolidBrush(BTN_BG_INACTIVE);
    FillRect(hdc, r, brush);
    DeleteObject(brush as _);
    draw_icon_cancel(
        hdc,
        (r.left + r.right - ICON_SIZE) / 2,
        (r.top + r.bottom - ICON_SIZE) / 2,
        ICON_CANCEL,
    );
}

pub(super) unsafe fn draw_style_menu(st: &State, sel: &RECT) {
    let sm = style_menu_rects(st, sel);
    let hdc = st.hdc_compose;

    let bg_br = CreateSolidBrush(TB_BG);
    FillRect(hdc, &sm.panel_r, bg_br);
    DeleteObject(bg_br as _);
    draw_delete_button(hdc, &sm.delete_r);

    let px_active = st.mosaic_style == MosaicStyle::Pixelate;
    let px_bg = if px_active {
        BTN_BG_ACTIVE
    } else {
        BTN_BG_INACTIVE
    };
    draw_icon_btn(hdc, &sm.pixelate_r, px_bg, |h, x, y| {
        draw_icon_mosaic(h, x, y, ICON_TOOL);
    });

    let bl_active = st.mosaic_style == MosaicStyle::GaussianBlur;
    let bl_bg = if bl_active {
        BTN_BG_ACTIVE
    } else {
        BTN_BG_INACTIVE
    };
    draw_icon_btn(hdc, &sm.blur_r, bl_bg, |h, x, y| {
        draw_icon_blur(h, x, y, ICON_TOOL);
    });
}

pub(super) unsafe fn draw_arrow_style_menu(st: &State, sel: &RECT) {
    let asm = arrow_style_menu_rects(st, sel);
    let hdc = st.hdc_compose;

    let bg_br = CreateSolidBrush(TB_BG);
    FillRect(hdc, &asm.panel_r, bg_br);
    DeleteObject(bg_br as _);
    draw_delete_button(hdc, &asm.delete_r);

    // Color swatches (BGR)
    for (i, &c) in SHAPE_COLORS.iter().enumerate() {
        let r = &asm.color_rs[i];
        let br = CreateSolidBrush(c);
        FillRect(hdc, r, br);
        DeleteObject(br as _);
        if c == st.shape_color {
            with_pen_hollow(hdc, 2, COLOR_WHITE, |h| {
                Rectangle(h, r.left, r.top, r.right, r.bottom);
            });
        }
    }

    let ar_active = st.arrow_style == ArrowStyle::Arrow;
    let ar_bg = if ar_active {
        BTN_BG_ACTIVE
    } else {
        BTN_BG_INACTIVE
    };
    draw_icon_btn(hdc, &asm.arrow_r, ar_bg, |h, x, y| {
        draw_icon_arrow(h, x, y, ICON_TOOL);
    });

    let ln_active = st.arrow_style == ArrowStyle::Line;
    let ln_bg = if ln_active {
        BTN_BG_ACTIVE
    } else {
        BTN_BG_INACTIVE
    };
    draw_icon_btn(hdc, &asm.line_r, ln_bg, |h, x, y| {
        draw_icon_line(h, x, y, ICON_TOOL);
    });
}

pub(super) unsafe fn draw_shape_style_menu(st: &State, sel: &RECT) {
    let ssm = shape_style_menu_rects(st, sel, st.menu_tool());
    let hdc = st.hdc_compose;

    // Panel background
    let bg_br = CreateSolidBrush(TB_BG);
    FillRect(hdc, &ssm.panel_r, bg_br);
    DeleteObject(bg_br as _);
    draw_delete_button(hdc, &ssm.delete_r);

    // Color swatches (BGR)
    for (i, &c) in SHAPE_COLORS.iter().enumerate() {
        let r = &ssm.color_rs[i];
        let br = CreateSolidBrush(c);
        FillRect(hdc, r, br);
        DeleteObject(br as _);
        if c == st.shape_color {
            with_pen_hollow(hdc, 2, COLOR_WHITE, |h| {
                Rectangle(h, r.left, r.top, r.right, r.bottom);
            });
        }
    }

    // Alpha slider (highlighter only):
    // gradient track of the current color from
    // faint to strong, a white knob, and a
    // percentage label on the right
    if ssm.show_alpha {
        let tr = &ssm.alpha_track_r;
        let tw = tr.right - tr.left;
        let ty = (tr.top + tr.bottom) / 2 - ALPHA_TRACK_H / 2;
        let span = (ALPHA_MAX - ALPHA_MIN) as i32;
        let mut sx = 0;
        while sx < tw {
            let sw = 2.min(tw - sx);
            let a = ALPHA_MIN as i32 + sx * span / (tw - 1).max(1);
            let c = blend_bgr(st.shape_color, TB_BG, a as u8);
            let seg = RECT {
                left: tr.left + sx,
                top: ty,
                right: tr.left + sx + sw,
                bottom: ty + ALPHA_TRACK_H,
            };
            let br = CreateSolidBrush(c);
            FillRect(hdc, &seg, br);
            DeleteObject(br as _);
            sx += sw;
        }

        // Knob: vertical white bar
        let a = st.highlight_alpha.clamp(ALPHA_MIN, ALPHA_MAX);
        let kx = tr.left + (a - ALPHA_MIN) as i32 * (tw - 1) / span;
        let knob = RECT {
            left: (kx - 2).max(tr.left),
            top: tr.top + 1,
            right: (kx + 2).min(tr.right),
            bottom: tr.bottom - 1,
        };
        let kb = CreateSolidBrush(COLOR_WHITE);
        FillRect(hdc, &knob, kb);
        DeleteObject(kb as _);

        // Percentage label
        let pct = (st.highlight_alpha as u32 * 100 + 127) / 255;
        let txt = format!("{}%", pct);
        let w16: Vec<u16> = txt.encode_utf16().chain(std::iter::once(0)).collect();
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, COLOR_WHITE);
        let old_font = SelectObject(hdc, st.mag_font as _);
        TextOutW(
            hdc,
            tr.right + 6,
            tr.top + 3,
            w16.as_ptr(),
            (w16.len() - 1) as i32,
        );
        SelectObject(hdc, old_font);
    }

    // Thickness options
    if ssm.show_alpha {
        return;
    }
    for (i, &t) in SHAPE_THICKNESSES.iter().enumerate() {
        let r = &ssm.thick_rs[i];
        let bg = if t == st.shape_thickness {
            BTN_BG_ACTIVE
        } else {
            BTN_BG_INACTIVE
        };
        let br = CreateSolidBrush(bg);
        FillRect(hdc, r, br);
        DeleteObject(br as _);
        let cy = (r.top + r.bottom) / 2;
        with_pen(hdc, t, COLOR_WHITE, |h| {
            MoveToEx(h, r.left + 4, cy, ptr::null_mut());
            LineTo(h, r.right - 4, cy);
        });
    }
}
