use windows_sys::Win32::Foundation::RECT;

use super::ToolMode;

pub(super) const BTN_W: i32 = 40;
pub(super) const BTN_H: i32 = 36;
const BTN_GAP: i32 = 2;
const TOOLBAR_MARGIN: i32 = 8;
const GRIP_W: i32 = 16;
pub(super) const TB_TOTAL_W: i32 = GRIP_W + BTN_GAP + BTN_W * 14 + BTN_GAP * 13;
pub(super) const SHAPE_COLORS: [u32; 20] = [
    0xC4EF55, 0xECEC81, 0xFFB974, 0xFE9BA2, 0xE9E6DF, 0x94B800, 0xC9CE00, 0xE38409, 0xE75C6C,
    0xC3BEB2, 0xA7EAFF, 0xA0B1FA, 0x7576FF, 0xA879FD, 0x726E63, 0x6ECBFD, 0x5570E1, 0x3130D6,
    0x9343E8, 0x36342D,
];
pub(super) const SHAPE_THICKNESSES: [i32; 3] = [2, 3, 5];
pub(super) const ALPHA_MIN: u8 = 26;
pub(super) const ALPHA_MAX: u8 = 230;
const COLOR_SIZE: i32 = 24;
const COLOR_GAP: i32 = 4;
const THICKNESS_WIDTH: i32 = 40;
const THICKNESS_HEIGHT: i32 = 24;
const THICKNESS_GAP: i32 = 4;
const ALPHA_LABEL_WIDTH: i32 = 34;
/// 物件選單底部刪除鍵的高度。
const DELETE_HEIGHT: i32 = 28;
/// 物件選單與物件外框（含控制點）的間距。
const ANCHOR_GAP: i32 = 10;
const NO_RECT: RECT = RECT {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};

/// 樣式選單的左上角。一般貼著工具列按鈕（上方放不下就改到 `below`）；
/// 有選取物件時改貼著物件：優先放物件上方，放不下就放下方，並留在畫面內。
fn menu_origin(
    input: LayoutInput,
    button: &RECT,
    below: i32,
    panel_width: i32,
    panel_height: i32,
) -> (i32, i32) {
    let (center_x, above, below) = match input.anchor {
        Some(a) => (
            (a.left + a.right) / 2,
            a.top - ANCHOR_GAP,
            a.bottom + ANCHOR_GAP,
        ),
        None => ((button.left + button.right) / 2, button.top - 4, below),
    };
    let left = (center_x - panel_width / 2).clamp(0, (input.screen_width - panel_width).max(0));
    let mut top = above - panel_height;
    if top < 0 {
        top = below;
    }
    (
        left,
        top.clamp(0, (input.screen_height - panel_height).max(0)),
    )
}

/// 物件選單底部的刪除鍵；不是物件選單時為空。
fn delete_rect(input: LayoutInput, panel: &RECT, margin: i32) -> RECT {
    if input.anchor.is_none() {
        return NO_RECT;
    }
    RECT {
        left: panel.left + margin,
        top: panel.bottom - margin - DELETE_HEIGHT,
        right: panel.right - margin,
        bottom: panel.bottom - margin,
    }
}

/// 物件選單因刪除鍵多出的高度。
fn delete_extra(input: LayoutInput, gap: i32) -> i32 {
    if input.anchor.is_some() {
        gap + DELETE_HEIGHT
    } else {
        0
    }
}

#[derive(Clone, Copy)]
pub(super) struct LayoutInput {
    pub screen_width: i32,
    pub screen_height: i32,
    pub toolbar_position: Option<(i32, i32)>,
    /// 編輯釘選圖：`pin_r` 改當「完成 ✓」並移到取消鍵左邊。
    pub pin_edit: bool,
    /// 選擇模式下選取物件的外框：樣式選單改貼著物件顯示，並多一顆刪除鍵。
    pub anchor: Option<RECT>,
}

pub(super) struct BtnRect {
    pub grip_r: RECT,
    /// 選擇物件。
    pub pick_r: RECT,
    pub arrow_r: RECT,
    pub rect_r: RECT,
    pub ellipse_r: RECT,
    pub mosaic_r: RECT,
    pub highlight_r: RECT,
    pub brush_r: RECT,
    pub pin_r: RECT,
    pub board_r: RECT,
    pub save_r: RECT,
    pub claude_r: RECT,
    pub ocr_r: RECT,
    pub copy_r: RECT,
    pub cancel_r: RECT,
}

pub(super) struct StyleMenuRect {
    pub panel_r: RECT,
    pub pixelate_r: RECT,
    pub blur_r: RECT,
    pub delete_r: RECT,
}

pub(super) struct ArrowStyleMenuRect {
    pub panel_r: RECT,
    pub color_rs: [RECT; SHAPE_COLORS.len()],
    pub arrow_r: RECT,
    pub line_r: RECT,
    pub delete_r: RECT,
}

pub(super) struct ShapeStyleMenuRect {
    pub show_alpha: bool,
    pub panel_r: RECT,
    pub color_rs: [RECT; SHAPE_COLORS.len()],
    pub thick_rs: [RECT; SHAPE_THICKNESSES.len()],
    pub alpha_track_r: RECT,
    pub alpha_hit_r: RECT,
    pub delete_r: RECT,
}

pub(super) fn toolbar_rects(input: LayoutInput, selection: &RECT) -> BtnRect {
    let (left, top) = input
        .toolbar_position
        .unwrap_or_else(|| auto_toolbar_position(input, selection));
    let grip_r = RECT {
        left,
        top,
        right: left + GRIP_W,
        bottom: top + BTN_H,
    };
    let first_button = left + GRIP_W + BTN_GAP;
    let button = |index: i32| RECT {
        left: first_button + index * (BTN_W + BTN_GAP),
        top,
        right: first_button + index * (BTN_W + BTN_GAP) + BTN_W,
        bottom: top + BTN_H,
    };
    let e = input.pin_edit;
    BtnRect {
        grip_r,
        pick_r: button(0),
        arrow_r: button(1),
        rect_r: button(2),
        ellipse_r: button(3),
        mosaic_r: button(4),
        highlight_r: button(5),
        brush_r: button(6),
        pin_r: button(if e { 12 } else { 7 }),
        board_r: button(8 - e as i32),
        save_r: button(9 - e as i32),
        claude_r: button(10 - e as i32),
        ocr_r: button(11 - e as i32),
        copy_r: button(12 - e as i32),
        cancel_r: button(13),
    }
}

pub(super) fn style_menu_rects(input: LayoutInput, selection: &RECT) -> StyleMenuRect {
    let buttons = toolbar_rects(input, selection);
    let mosaic = buttons.mosaic_r;
    let panel_width = BTN_W + 8;
    let panel_height = BTN_H * 2 + BTN_GAP + 8 + delete_extra(input, BTN_GAP);
    let (left, top) = menu_origin(
        input,
        &mosaic,
        buttons.cancel_r.bottom + 4,
        panel_width,
        panel_height,
    );
    let panel_r = RECT {
        left,
        top,
        right: left + panel_width,
        bottom: top + panel_height,
    };
    StyleMenuRect {
        panel_r,
        delete_r: delete_rect(input, &panel_r, 4),
        pixelate_r: RECT {
            left: left + 4,
            top: top + 4,
            right: left + 4 + BTN_W,
            bottom: top + 4 + BTN_H,
        },
        blur_r: RECT {
            left: left + 4,
            top: top + 4 + BTN_H + BTN_GAP,
            right: left + 4 + BTN_W,
            bottom: top + 4 + BTN_H + BTN_GAP + BTN_H,
        },
    }
}

pub(super) fn arrow_style_menu_rects(input: LayoutInput, selection: &RECT) -> ArrowStyleMenuRect {
    let buttons = toolbar_rects(input, selection);
    let arrow = buttons.arrow_r;
    let columns = 5;
    let total = SHAPE_COLORS.len();
    let rows = (total as i32 + columns - 1) / columns;
    let colors_width = columns * COLOR_SIZE + (columns - 1) * COLOR_GAP;
    let colors_height = rows * COLOR_SIZE + (rows - 1) * COLOR_GAP;
    let choices_width = BTN_W * 2 + BTN_GAP;
    let panel_width = colors_width.max(choices_width) + 12;
    let panel_height = colors_height + COLOR_GAP + BTN_H + 12 + delete_extra(input, COLOR_GAP);
    let (left, top) = menu_origin(
        input,
        &arrow,
        buttons.cancel_r.bottom + 4,
        panel_width,
        panel_height,
    );

    let color_left = left + 6;
    let color_top = top + 6;
    let mut color_rs = [RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    }; SHAPE_COLORS.len()];
    for (index, rect) in color_rs.iter_mut().enumerate() {
        let column = index as i32 % columns;
        let row = index as i32 / columns;
        let x = color_left + column * (COLOR_SIZE + COLOR_GAP);
        let y = color_top + row * (COLOR_SIZE + COLOR_GAP);
        *rect = RECT {
            left: x,
            top: y,
            right: x + COLOR_SIZE,
            bottom: y + COLOR_SIZE,
        };
    }

    let choice_top = color_top + colors_height + COLOR_GAP;
    let choice_left = left + (panel_width - choices_width) / 2;
    let panel_r = RECT {
        left,
        top,
        right: left + panel_width,
        bottom: top + panel_height,
    };
    ArrowStyleMenuRect {
        panel_r,
        delete_r: delete_rect(input, &panel_r, 6),
        color_rs,
        arrow_r: RECT {
            left: choice_left,
            top: choice_top,
            right: choice_left + BTN_W,
            bottom: choice_top + BTN_H,
        },
        line_r: RECT {
            left: choice_left + BTN_W + BTN_GAP,
            top: choice_top,
            right: choice_left + choices_width,
            bottom: choice_top + BTN_H,
        },
    }
}

pub(super) fn shape_style_menu_rects(
    input: LayoutInput,
    selection: &RECT,
    tool: ToolMode,
) -> ShapeStyleMenuRect {
    let buttons = toolbar_rects(input, selection);
    let button = match tool {
        ToolMode::Rect => &buttons.rect_r,
        ToolMode::Ellipse => &buttons.ellipse_r,
        ToolMode::Highlighter => &buttons.highlight_r,
        ToolMode::Brush => &buttons.brush_r,
        _ => &buttons.rect_r,
    };
    let show_alpha = tool == ToolMode::Highlighter;
    let columns = 5;
    let total = SHAPE_COLORS.len();
    let rows = (total as i32 + columns - 1) / columns;
    let colors_width = columns * COLOR_SIZE + (columns - 1) * COLOR_GAP;
    let thickness_width = SHAPE_THICKNESSES.len() as i32 * THICKNESS_WIDTH
        + (SHAPE_THICKNESSES.len() as i32 - 1) * THICKNESS_GAP;
    let panel_width = colors_width.max(thickness_width) + 12;
    let colors_height = rows * COLOR_SIZE + (rows - 1) * COLOR_GAP;
    let panel_height = if show_alpha {
        colors_height + COLOR_GAP + COLOR_SIZE + 12
    } else {
        colors_height + THICKNESS_GAP + THICKNESS_HEIGHT + 12
    } + delete_extra(input, COLOR_GAP);
    let (left, top) = menu_origin(input, button, button.bottom + 4, panel_width, panel_height);

    let content_left = left + 6;
    let content_top = top + 6;
    let mut color_rs = [RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    }; SHAPE_COLORS.len()];
    for (index, rect) in color_rs.iter_mut().enumerate() {
        let column = index as i32 % columns;
        let row = index as i32 / columns;
        let x = content_left + column * (COLOR_SIZE + COLOR_GAP);
        let y = content_top + row * (COLOR_SIZE + COLOR_GAP);
        *rect = RECT {
            left: x,
            top: y,
            right: x + COLOR_SIZE,
            bottom: y + COLOR_SIZE,
        };
    }

    let mut thick_rs = [RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    }; SHAPE_THICKNESSES.len()];
    if !show_alpha {
        let y = content_top + colors_height + THICKNESS_GAP;
        for (index, rect) in thick_rs.iter_mut().enumerate() {
            let x = content_left + index as i32 * (THICKNESS_WIDTH + THICKNESS_GAP);
            *rect = RECT {
                left: x,
                top: y,
                right: x + THICKNESS_WIDTH,
                bottom: y + THICKNESS_HEIGHT,
            };
        }
    }

    let mut alpha_track_r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut alpha_hit_r = alpha_track_r;
    if show_alpha {
        let y = content_top + colors_height + COLOR_GAP;
        alpha_track_r = RECT {
            left: content_left,
            top: y,
            right: content_left + colors_width - ALPHA_LABEL_WIDTH,
            bottom: y + COLOR_SIZE,
        };
        alpha_hit_r = RECT {
            right: content_left + colors_width,
            ..alpha_track_r
        };
    }

    let panel_r = RECT {
        left,
        top,
        right: left + panel_width,
        bottom: top + panel_height,
    };
    ShapeStyleMenuRect {
        show_alpha,
        panel_r,
        delete_r: delete_rect(input, &panel_r, 6),
        color_rs,
        thick_rs,
        alpha_track_r,
        alpha_hit_r,
    }
}

pub(super) fn alpha_from_slider_x(track: &RECT, x: i32) -> u8 {
    let width = (track.right - track.left - 1).max(1);
    let offset = (x - track.left).clamp(0, width);
    let span = (ALPHA_MAX - ALPHA_MIN) as i32;
    (ALPHA_MIN as i32 + (offset * span + width / 2) / width) as u8
}

pub(super) fn pt_in_rect(rect: &RECT, x: i32, y: i32) -> bool {
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}

fn auto_toolbar_position(input: LayoutInput, selection: &RECT) -> (i32, i32) {
    let center_x = (selection.left + selection.right) / 2;
    let mut left = center_x - TB_TOTAL_W / 2;
    let mut top = selection.bottom + TOOLBAR_MARGIN;
    if top + BTN_H > input.screen_height {
        top = selection.top - TOOLBAR_MARGIN - BTN_H;
    }
    if top < 0 {
        top = selection.bottom - TOOLBAR_MARGIN - BTN_H;
        left = selection.right - TOOLBAR_MARGIN - TB_TOTAL_W;
    }
    (
        left.clamp(0, (input.screen_width - TB_TOTAL_W).max(0)),
        top.clamp(0, (input.screen_height - BTN_H).max(0)),
    )
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::Foundation::RECT;

    use super::{
        alpha_from_slider_x, arrow_style_menu_rects, shape_style_menu_rects, style_menu_rects,
        toolbar_rects, LayoutInput, ToolMode, ALPHA_MAX, ALPHA_MIN, BTN_H, TB_TOTAL_W,
    };

    include!("../../tests/1_tests/win_overlay.toolbar_layout.tests.rs");
}
