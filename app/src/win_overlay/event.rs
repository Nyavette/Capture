use std::ptr;

// 測試直接傳送視窗訊息，不接管桌面的滑鼠。
#[cfg(test)]
#[allow(non_snake_case)]
fn SetCapture(_: HWND) {}
#[cfg(test)]
#[allow(non_snake_case)]
fn ReleaseCapture() {}

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::gdi::{paint, request_repaint};
use super::session::{PickTarget, StyleMenu};
use super::shapes::{ArrowStyle, Handle};
use super::text_recognition::RecognitionRequest;
use super::toolbar::{
    alpha_from_slider_x, arrow_style_menu_rects, pt_in_rect, shape_style_menu_rects,
    style_menu_rects, toolbar_rects, BTN_H, SHAPE_COLORS, SHAPE_THICKNESSES, TB_TOTAL_W,
};
use super::{
    color_text_at_bgra, save_arrow_style, save_highlight_alpha, save_mosaic_style, sel_rect,
    MosaicStyle, OverlayAction, ResizeEdge, State, ToolMode,
};
use crate::platform::windows::wide;

// ── edge/corner hit-test ────────────────────────

const RESIZE_MARGIN: i32 = 6;
pub(super) const MIN_SEL_SIZE: i32 = 10;

fn hit_test_edge(r: &RECT, x: i32, y: i32) -> Option<ResizeEdge> {
    let on_left = (x - r.left).abs() <= RESIZE_MARGIN
        && y >= r.top - RESIZE_MARGIN
        && y <= r.bottom + RESIZE_MARGIN;
    let on_right = (x - r.right).abs() <= RESIZE_MARGIN
        && y >= r.top - RESIZE_MARGIN
        && y <= r.bottom + RESIZE_MARGIN;
    let on_top = (y - r.top).abs() <= RESIZE_MARGIN
        && x >= r.left - RESIZE_MARGIN
        && x <= r.right + RESIZE_MARGIN;
    let on_bottom = (y - r.bottom).abs() <= RESIZE_MARGIN
        && x >= r.left - RESIZE_MARGIN
        && x <= r.right + RESIZE_MARGIN;

    if on_top && on_left {
        Some(ResizeEdge::TopLeft)
    } else if on_top && on_right {
        Some(ResizeEdge::TopRight)
    } else if on_bottom && on_left {
        Some(ResizeEdge::BottomLeft)
    } else if on_bottom && on_right {
        Some(ResizeEdge::BottomRight)
    } else if on_top {
        Some(ResizeEdge::Top)
    } else if on_bottom {
        Some(ResizeEdge::Bottom)
    } else if on_left {
        Some(ResizeEdge::Left)
    } else if on_right {
        Some(ResizeEdge::Right)
    } else {
        None
    }
}

fn resize_cursor(edge: ResizeEdge) -> *const u16 {
    match edge {
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => IDC_SIZENWSE,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => IDC_SIZENESW,
        ResizeEdge::Top | ResizeEdge::Bottom => IDC_SIZENS,
        ResizeEdge::Left | ResizeEdge::Right => IDC_SIZEWE,
    }
}

/// 物件選單的刪除鍵：刪掉選取的物件並關閉選單。
unsafe fn delete_from_object_menu(hwnd: HWND, st: &mut State) -> LRESULT {
    st.delete_picked();
    st.style_menu = None;
    request_repaint(hwnd, st);
    0
}

/// 選擇模式下的游標：控制點顯示調整大小的方向，物件上顯示可移動。
fn pick_cursor(st: &State, target: PickTarget) -> *const u16 {
    match target {
        PickTarget::Handle(Handle::Edge(edge)) => resize_cursor(edge),
        // 箭頭與直線兩端的控制點：雙向箭頭順著線條的走向。
        PickTarget::Handle(_) => line_resize_cursor(st.picked_line_direction().unwrap_or((1, 1))),
        PickTarget::Object => IDC_SIZEALL,
        PickTarget::Nothing => IDC_ARROW,
    }
}

/// 順著線條走向 (dx, dy) 的調整大小游標：接近水平、接近垂直，或兩種斜向之一。
fn line_resize_cursor((dx, dy): (i32, i32)) -> *const u16 {
    let (ax, ay) = (dx.abs() as i64, dy.abs() as i64);
    // 與水平夾角小於約 22.5° 視為水平，大於約 67.5° 視為垂直。
    if ay * 12 <= ax * 5 {
        IDC_SIZEWE
    } else if ax * 12 <= ay * 5 {
        IDC_SIZENS
    } else if (dx > 0) == (dy > 0) {
        IDC_SIZENWSE
    } else {
        IDC_SIZENESW
    }
}

mod recognition;
use recognition::*;

// ── window procedure ────────────────────────────

pub(super) unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let st_ptr = GetWindowLongPtrW(hwnd, 0) as *mut State;
    if st_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *st_ptr;

    match msg {
        WM_PAINT => {
            paint(hwnd, st);
            0
        }
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN => handle_lbutton_down(hwnd, st, lparam),
        WM_MOUSEMOVE => handle_mouse_move(hwnd, st, lparam),
        WM_LBUTTONUP => handle_lbutton_up(hwnd, st, lparam),
        WM_KEYDOWN => {
            if is_modifier_key(wparam) && st.shape_drawing {
                refresh_shape_preview(hwnd, st);
                return 0;
            }
            handle_keydown(hwnd, st, wparam)
        }
        WM_KEYUP if is_modifier_key(wparam) && st.shape_drawing => {
            refresh_shape_preview(hwnd, st);
            0
        }
        // Swallow bare Alt so it never opens the system menu
        // (would steal mouse input mid-drag); Alt+F4 etc. still pass.
        WM_SYSKEYDOWN | WM_SYSKEYUP if wparam as u32 == VK_MENU as u32 => {
            refresh_shape_preview(hwnd, st);
            0
        }
        WM_RBUTTONDOWN => handle_rbutton_down(hwnd, st, lparam),
        WM_SETCURSOR => handle_set_cursor(hwnd, st),
        WM_CAPTURECHANGED => {
            let brush_cancelled = st.brush_stroke.take().is_some();
            if st.cancel_object_drag() || brush_cancelled {
                request_repaint(hwnd, st);
            }
            0
        }
        crate::ocr::WM_OCR_COMPLETE => handle_ocr_complete(hwnd, st),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ── WM_LBUTTONDOWN ─────────────────────────────

unsafe fn handle_lbutton_down(hwnd: HWND, st: &mut State, lparam: LPARAM) -> LRESULT {
    let x = (lparam & 0xFFFF) as i16 as i32;
    let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;

    if st.text_mode_active() {
        return handle_text_lbutton_down(hwnd, st, x, y);
    }

    // Check arrow style menu clicks
    if st.style_menu == Some(StyleMenu::Arrow) && st.has_selection && !st.selecting {
        let r = sel_rect(st);
        let asm = arrow_style_menu_rects(st, &r);
        if pt_in_rect(&asm.delete_r, x, y) {
            return delete_from_object_menu(hwnd, st);
        }
        for (i, &c) in SHAPE_COLORS.iter().enumerate() {
            if pt_in_rect(&asm.color_rs[i], x, y) {
                st.shape_color = c;
                st.apply_style_to_picked(true);
                request_repaint(hwnd, st);
                return 0;
            }
        }
        if pt_in_rect(&asm.arrow_r, x, y) {
            st.arrow_style = ArrowStyle::Arrow;
            save_arrow_style(st.arrow_style);
            if st.tool_mode != ToolMode::Pick {
                st.tool_mode = ToolMode::Arrow;
            }
            st.apply_style_to_picked(true);
            request_repaint(hwnd, st);
            return 0;
        }
        if pt_in_rect(&asm.line_r, x, y) {
            st.arrow_style = ArrowStyle::Line;
            save_arrow_style(st.arrow_style);
            if st.tool_mode != ToolMode::Pick {
                st.tool_mode = ToolMode::Arrow;
            }
            st.apply_style_to_picked(true);
            request_repaint(hwnd, st);
            return 0;
        }
        // Blank spots inside the panel keep
        // the menu open; only clicks outside
        // dismiss it.
        if pt_in_rect(&asm.panel_r, x, y) {
            return 0;
        }
        st.style_menu = None;
        request_repaint(hwnd, st);
    }

    // Check shape style menu clicks
    if st.style_menu == Some(StyleMenu::Shape) && st.has_selection && !st.selecting {
        let r = sel_rect(st);
        let ssm = shape_style_menu_rects(st, &r, st.menu_tool());
        if pt_in_rect(&ssm.delete_r, x, y) {
            return delete_from_object_menu(hwnd, st);
        }
        let mut handled = false;
        for (i, &c) in SHAPE_COLORS.iter().enumerate() {
            if pt_in_rect(&ssm.color_rs[i], x, y) {
                st.shape_color = c;
                handled = true;
                break;
            }
        }
        if !handled && !ssm.show_alpha {
            for (i, &t) in SHAPE_THICKNESSES.iter().enumerate() {
                if pt_in_rect(&ssm.thick_rs[i], x, y) {
                    st.shape_thickness = t;
                    handled = true;
                    break;
                }
            }
        }
        if !handled && ssm.show_alpha && pt_in_rect(&ssm.alpha_hit_r, x, y) {
            // Jump to the pressed position and
            // start dragging the slider knob
            st.highlight_alpha = alpha_from_slider_x(&ssm.alpha_track_r, x);
            st.begin_style_drag();
            SetCapture(hwnd);
            handled = true;
        } else if handled {
            st.apply_style_to_picked(true);
        }
        if handled {
            request_repaint(hwnd, st);
            return 0;
        }
        if pt_in_rect(&ssm.panel_r, x, y) {
            return 0;
        }
        st.style_menu = None;
        request_repaint(hwnd, st);
    }

    // Check mosaic style menu clicks
    if st.style_menu == Some(StyleMenu::Mosaic) && st.has_selection && !st.selecting {
        let r = sel_rect(st);
        let sm = style_menu_rects(st, &r);
        if pt_in_rect(&sm.delete_r, x, y) {
            return delete_from_object_menu(hwnd, st);
        }
        if pt_in_rect(&sm.pixelate_r, x, y) {
            st.mosaic_style = MosaicStyle::Pixelate;
            save_mosaic_style(st.mosaic_style);
            if st.tool_mode != ToolMode::Pick {
                st.tool_mode = ToolMode::Mosaic;
            }
            st.apply_style_to_picked(true);
            st.style_menu = None;
            request_repaint(hwnd, st);
            return 0;
        }
        if pt_in_rect(&sm.blur_r, x, y) {
            st.mosaic_style = MosaicStyle::GaussianBlur;
            save_mosaic_style(st.mosaic_style);
            if st.tool_mode != ToolMode::Pick {
                st.tool_mode = ToolMode::Mosaic;
            }
            st.apply_style_to_picked(true);
            st.style_menu = None;
            request_repaint(hwnd, st);
            return 0;
        }
        if pt_in_rect(&sm.panel_r, x, y) {
            return 0;
        }
        st.style_menu = None;
        request_repaint(hwnd, st);
    }

    // Check toolbar clicks
    if st.has_selection && !st.selecting {
        let r = sel_rect(st);
        let btns = toolbar_rects(st, &r);

        // Grip: start dragging the toolbar
        if pt_in_rect(&btns.grip_r, x, y) {
            st.toolbar_dragging = true;
            st.toolbar_drag_offset = (x - btns.grip_r.left, y - btns.grip_r.top);
            SetCapture(hwnd);
            return 0;
        }

        let tool_btns: [(&RECT, ToolMode); 7] = [
            (&btns.pick_r, ToolMode::Pick),
            (&btns.arrow_r, ToolMode::Arrow),
            (&btns.rect_r, ToolMode::Rect),
            (&btns.ellipse_r, ToolMode::Ellipse),
            (&btns.mosaic_r, ToolMode::Mosaic),
            (&btns.brush_r, ToolMode::Brush),
            (&btns.highlight_r, ToolMode::Highlighter),
        ];
        for &(rect, mode) in &tool_btns {
            if pt_in_rect(rect, x, y) {
                st.tool_mode = if st.tool_mode == mode {
                    ToolMode::Select
                } else {
                    mode
                };
                st.pick(None);
                st.style_menu = None;
                request_repaint(hwnd, st);
                return 0;
            }
        }

        let action_btns: [(&RECT, OverlayAction); 6] = [
            (&btns.pin_r, OverlayAction::Pin),
            (&btns.board_r, OverlayAction::Board),
            (&btns.save_r, OverlayAction::Save),
            (&btns.claude_r, OverlayAction::ClaudeSave),
            (&btns.copy_r, OverlayAction::Copy),
            (
                &btns.cancel_r,
                if st.lock_selection {
                    OverlayAction::ClosePin
                } else {
                    OverlayAction::Cancel
                },
            ),
        ];
        if pt_in_rect(&btns.ocr_r, x, y) {
            begin_text_recognition(hwnd, st);
            return 0;
        }
        for (rect, action) in action_btns {
            if pt_in_rect(rect, x, y) {
                st.action = Some(action);
                PostQuitMessage(0);
                return 0;
            }
        }
    }

    // Drawing mode starts
    if st.has_selection && !st.selecting {
        let r = sel_rect(st);
        let cx = x.clamp(r.left, r.right);
        let cy = y.clamp(r.top, r.bottom);
        match st.tool_mode {
            ToolMode::Brush => {
                if st.begin_brush(x, y) {
                    SetCapture(hwnd);
                    request_repaint(hwnd, st);
                }
                return 0;
            }
            ToolMode::Arrow | ToolMode::Rect | ToolMode::Ellipse | ToolMode::Highlighter => {
                st.shape_drawing = true;
                st.shape_draw_tool = st.tool_mode;
                st.shape_start = (cx, cy);
                st.shape_end = (cx, cy);
                SetCapture(hwnd);
                return 0;
            }
            ToolMode::Mosaic => {
                st.mosaic_drawing = true;
                st.mosaic_start = (cx, cy);
                st.mosaic_end = (cx, cy);
                SetCapture(hwnd);
                return 0;
            }
            ToolMode::Pick => {
                if st.pick_press(x, y) {
                    SetCapture(hwnd);
                }
                request_repaint(hwnd, st);
                return 0;
            }
            ToolMode::Select => {}
        }
    }

    if st.lock_selection {
        // 編輯釘選圖：沒有選工具時，在釘選圖上拖曳可移動位置。
        let r = sel_rect(st);
        if st.tool_mode == ToolMode::Select && pt_in_rect(&r, x, y) {
            st.begin_drag(x, y);
            SetCapture(hwnd);
        }
        return 0;
    }

    // Edge/corner resize
    if st.has_selection && !st.selecting && st.tool_mode == ToolMode::Select {
        let r = sel_rect(st);
        if let Some(edge) = hit_test_edge(&r, x, y) {
            st.begin_resize(edge);
            SetCapture(hwnd);
            return 0;
        }
    }

    // Drag-move if clicking inside selection
    if st.has_selection && !st.selecting {
        let r = sel_rect(st);
        if x >= r.left && x <= r.right && y >= r.top && y <= r.bottom {
            st.begin_drag(x, y);
            SetCapture(hwnd);
            return 0;
        }
    }

    // Start new selection
    st.tool_mode = ToolMode::Select;
    st.clear_actions();
    st.begin_selection(x, y);
    SetCapture(hwnd);
    request_repaint(hwnd, st);
    0
}

// ── WM_MOUSEMOVE ────────────────────────────────

unsafe fn handle_mouse_move(hwnd: HWND, st: &mut State, lparam: LPARAM) -> LRESULT {
    let x = (lparam & 0xFFFF) as i16 as i32;
    let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
    if st.text_mode_active() {
        return handle_text_mouse_move(hwnd, st, x, y);
    }
    st.track_pointer(x, y);
    // 游標位置影響放大鏡與視窗預選；有選取框且沒有拖曳時，畫面內容不變。
    let changed = !st.has_selection || st.selecting;
    if st.alpha_dragging {
        // Slider drag: only the highlighter
        // menu shows the alpha slider
        let r = sel_rect(st);
        let ssm = shape_style_menu_rects(st, &r, ToolMode::Highlighter);
        st.highlight_alpha = alpha_from_slider_x(&ssm.alpha_track_r, x);
        st.apply_style_to_picked(false);
    } else if st.toolbar_dragging {
        let nx = (x - st.toolbar_drag_offset.0).clamp(0, (st.width - TB_TOTAL_W).max(0));
        let ny = (y - st.toolbar_drag_offset.1).clamp(0, (st.height - BTN_H).max(0));
        st.toolbar_pos = Some((nx, ny));
    } else if st.resize_edge.is_some() {
        st.resize_to(x, y, MIN_SEL_SIZE);
    } else if st.brush_stroke.is_some() {
        st.extend_brush(x, y);
    } else if st.shape_drawing {
        let r = sel_rect(st);
        st.shape_end = (x.clamp(r.left, r.right), y.clamp(r.top, r.bottom));
    } else if st.mosaic_drawing {
        let r = sel_rect(st);
        st.mosaic_end = (x.clamp(r.left, r.right), y.clamp(r.top, r.bottom));
    } else if st.dragging && st.lock_selection {
        let (w, h) = (st.width, st.height);
        if let Some(((ox, oy), dx, dy)) = st.move_pin_to(x, y, w, h) {
            // 底圖中的釘選圖像素跟著搬（原位置在視窗形狀外，看不到）。
            let r = sel_rect(st);
            let (rw, rh) = (r.right - r.left, r.bottom - r.top);
            for hdc in [st.hdc_orig, st.hdc_dark] {
                BitBlt(hdc, ox + dx, oy + dy, rw, rh, hdc, ox, oy, SRCCOPY);
            }
        }
    } else if st.dragging {
        st.drag_to(x, y);
    } else if st.object_drag.is_some() {
        if !st.pick_drag(x, y) {
            return 0;
        }
    } else if st.tool_mode == ToolMode::Pick && st.has_selection && !st.selecting {
        // 選擇模式：滑過物件時先亮起來，沒有變化就不重畫。
        if !st.update_hover(x, y) {
            return 0;
        }
    } else if !changed {
        return 0;
    }
    request_repaint(hwnd, st);
    0
}

// ── WM_LBUTTONUP ───────────────────────────────

unsafe fn handle_lbutton_up(hwnd: HWND, st: &mut State, lparam: LPARAM) -> LRESULT {
    if st.text_mode_active() {
        let x = (lparam & 0xFFFF) as i16 as i32;
        let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
        return handle_text_lbutton_up(hwnd, st, x, y);
    }
    if st.alpha_dragging {
        st.finish_style_drag();
        ReleaseCapture();
        save_highlight_alpha(st.highlight_alpha);
        request_repaint(hwnd, st);
    } else if st.object_drag.is_some() {
        let x = (lparam & 0xFFFF) as i16 as i32;
        let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
        st.pick_release(x, y);
        ReleaseCapture();
        st.update_hover(x, y);
        request_repaint(hwnd, st);
    } else if st.toolbar_dragging {
        st.toolbar_dragging = false;
        ReleaseCapture();
        request_repaint(hwnd, st);
    } else if st.resize_edge.is_some() {
        st.finish_resize();
        ReleaseCapture();
        request_repaint(hwnd, st);
    } else if st.brush_stroke.is_some() {
        let x = (lparam & 0xFFFF) as i16 as i32;
        let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
        st.finish_brush(x, y);
        ReleaseCapture();
        request_repaint(hwnd, st);
    } else if st.shape_drawing || st.mosaic_drawing {
        st.finish_pending_action();
        ReleaseCapture();
        request_repaint(hwnd, st);
    } else if st.dragging {
        st.finish_drag();
        ReleaseCapture();
        request_repaint(hwnd, st);
    } else if st.selecting {
        ReleaseCapture();
        let x = (lparam & 0xFFFF) as i16 as i32;
        let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
        st.finish_selection(x, y);
        request_repaint(hwnd, st);
    }
    0
}

fn is_modifier_key(wparam: WPARAM) -> bool {
    let vk = wparam as u32;
    vk == VK_SHIFT as u32 || vk == VK_MENU as u32
}

/// Shift/Alt change the shape geometry; repaint without waiting for mouse move.
unsafe fn refresh_shape_preview(hwnd: HWND, st: &State) {
    if st.shape_drawing {
        request_repaint(hwnd, st);
    }
}

// ── WM_KEYDOWN ──────────────────────────────────

unsafe fn handle_keydown(hwnd: HWND, st: &mut State, wparam: WPARAM) -> LRESULT {
    let vk = wparam as u32;
    let ctrl = super::modifier_down(VK_CONTROL);
    if st.text_mode_active() {
        return handle_text_keydown(hwnd, st, vk, ctrl);
    }
    match vk {
        k if k == VK_ESCAPE as u32 => {
            if st.style_menu.is_some() {
                if st.alpha_dragging {
                    st.finish_style_drag();
                    ReleaseCapture();
                }
                st.style_menu = None;
                request_repaint(hwnd, st);
            } else if st.cancel_object_drag() {
                // 拖曳物件中：放回原位。
                ReleaseCapture();
                request_repaint(hwnd, st);
            } else if st.picked().is_some() {
                // 先取消選取物件，再按一次才放下工具。
                st.pick(None);
                request_repaint(hwnd, st);
            } else if st.shape_drawing || st.mosaic_drawing || st.brush_stroke.is_some() {
                // Cancel in-progress drawing
                st.shape_drawing = false;
                st.mosaic_drawing = false;
                st.brush_stroke = None;
                ReleaseCapture();
                request_repaint(hwnd, st);
            } else if st.tool_mode != ToolMode::Select {
                st.tool_mode = ToolMode::Select;
                request_repaint(hwnd, st);
            } else {
                st.action = Some(OverlayAction::Cancel);
                PostQuitMessage(0);
            }
        }
        k if k == VK_RETURN as u32 => {
            if st.has_selection {
                // 編輯釘選圖時 Enter = 完成。
                st.action = Some(if st.lock_selection {
                    OverlayAction::Pin
                } else {
                    OverlayAction::Copy
                });
                PostQuitMessage(0);
            }
        }
        k if k == VK_C as u32 && ctrl => {
            if st.has_selection {
                st.action = Some(OverlayAction::Copy);
                PostQuitMessage(0);
            }
        }
        k if k == VK_C as u32 => {
            let pixels = std::slice::from_raw_parts(
                st.orig_bits,
                st.width as usize * st.height as usize * 4,
            );
            let color = color_text_at_bgra(
                pixels,
                st.width as usize,
                st.height as usize,
                st.cursor_x,
                st.cursor_y,
            );
            if let Err(e) = crate::clipboard::copy_text(&color) {
                log::error!("Copy color failed: {e}");
            }
        }
        k if k == VK_S as u32 && ctrl => {
            if st.has_selection {
                st.action = Some(OverlayAction::Save);
                PostQuitMessage(0);
            }
        }
        k if (k == VK_Z as u32 && ctrl && super::modifier_down(VK_SHIFT))
            || (k == VK_Y as u32 && ctrl) =>
        {
            // 重做：Ctrl+Y 或 Ctrl+Shift+Z。
            if st.can_redo() {
                st.redo();
                request_repaint(hwnd, st);
            }
        }
        k if k == VK_Z as u32 && ctrl => {
            if st.can_undo() {
                let was_dragging = st.brush_stroke.is_some() || st.object_drag.is_some();
                st.undo();
                if was_dragging {
                    ReleaseCapture();
                }
                request_repaint(hwnd, st);
            }
        }
        k if (k == VK_DELETE as u32 || k == VK_BACK as u32) && st.object_drag.is_none() => {
            if st.delete_picked() {
                st.style_menu = None;
                request_repaint(hwnd, st);
            }
        }
        // 調整前後順序：PageUp 或 ] 往上一層，PageDown 或 [ 往下一層。
        k if (k == VK_PRIOR as u32
            || k == VK_NEXT as u32
            || k == VK_OEM_6 as u32
            || k == VK_OEM_4 as u32)
            && st.object_drag.is_none() =>
        {
            let up = k == VK_PRIOR as u32 || k == VK_OEM_6 as u32;
            if st.reorder_picked(up) {
                request_repaint(hwnd, st);
            }
        }
        // 方向鍵微調選取物件的位置（按住 Shift 一次 10 像素）。
        k if (k == VK_LEFT as u32
            || k == VK_RIGHT as u32
            || k == VK_UP as u32
            || k == VK_DOWN as u32)
            && st.picked().is_some()
            && st.object_drag.is_none() =>
        {
            let step = if super::modifier_down(VK_SHIFT) {
                10
            } else {
                1
            };
            let (dx, dy) = if k == VK_LEFT as u32 {
                (-step, 0)
            } else if k == VK_RIGHT as u32 {
                (step, 0)
            } else if k == VK_UP as u32 {
                (0, -step)
            } else {
                (0, step)
            };
            if st.nudge_picked(dx, dy) {
                request_repaint(hwnd, st);
            }
        }
        k if (k == VK_LEFT as u32
            || k == VK_RIGHT as u32
            || k == VK_UP as u32
            || k == VK_DOWN as u32)
            && (!st.has_selection || st.selecting) =>
        {
            let mut pt: POINT = std::mem::zeroed();
            GetCursorPos(&mut pt);
            if k == VK_LEFT as u32 {
                pt.x -= 1;
            } else if k == VK_RIGHT as u32 {
                pt.x += 1;
            } else if k == VK_UP as u32 {
                pt.y -= 1;
            } else {
                pt.y += 1;
            }
            #[cfg(not(test))]
            SetCursorPos(pt.x, pt.y);
            st.track_pointer(pt.x, pt.y);
            request_repaint(hwnd, st);
        }
        _ => {}
    }
    0
}

// ── WM_RBUTTONDOWN ─────────────────────────────

unsafe fn handle_rbutton_down(hwnd: HWND, st: &mut State, lparam: LPARAM) -> LRESULT {
    if st.text_mode_active() {
        return 0;
    }
    let brush_cancelled = st.brush_stroke.take().is_some();
    if st.cancel_object_drag() || brush_cancelled {
        ReleaseCapture();
        request_repaint(hwnd, st);
        return 0;
    }
    let x = (lparam & 0xFFFF) as i16 as i32;
    let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
    if st.has_selection && !st.selecting {
        let r = sel_rect(st);
        let btns = toolbar_rects(st, &r);
        for (rect, tool) in [
            (&btns.arrow_r, ToolMode::Arrow),
            (&btns.rect_r, ToolMode::Rect),
            (&btns.ellipse_r, ToolMode::Ellipse),
            (&btns.brush_r, ToolMode::Brush),
            (&btns.highlight_r, ToolMode::Highlighter),
            (&btns.mosaic_r, ToolMode::Mosaic),
        ] {
            if pt_in_rect(rect, x, y) {
                st.toggle_style_menu(tool);
                request_repaint(hwnd, st);
                return 0;
            }
        }
        // 選擇模式：在物件上按右鍵，選取它並開關它的樣式選單
        // （選單開著時改按別的物件，直接換成那個物件的選單）。
        if st.tool_mode == ToolMode::Pick && !st.alpha_dragging {
            let on_button = pt_in_rect(&btns.pick_r, x, y);
            let target = if on_button {
                st.picked()
            } else {
                st.pick_target_index(x, y)
            };
            if let Some(index) = target {
                if st.picked() != Some(index) {
                    st.pick(Some(index));
                    st.style_menu = None;
                }
                st.toggle_picked_menu();
                request_repaint(hwnd, st);
                return 0;
            }
        }
        // Right-click elsewhere: dismiss menus
        // and deselect the current tool.
        if st.style_menu.is_some() || st.tool_mode != ToolMode::Select {
            if st.alpha_dragging {
                st.finish_style_drag();
                ReleaseCapture();
            }
            st.style_menu = None;
            st.tool_mode = ToolMode::Select;
            request_repaint(hwnd, st);
            return 0;
        }
    }
    0
}

// ── WM_SETCURSOR ────────────────────────────────

unsafe fn handle_set_cursor(hwnd: HWND, st: &State) -> LRESULT {
    if st.text_mode_active() {
        let mut pt: POINT = std::mem::zeroed();
        GetCursorPos(&mut pt);
        ScreenToClient(hwnd, &mut pt);
        let over_word = st
            .text_recognition
            .selection()
            .is_some_and(|text| text.contains_word(pt.x, pt.y));
        let cursor = LoadCursorW(
            0 as HINSTANCE,
            if over_word { IDC_IBEAM } else { IDC_ARROW },
        );
        SetCursor(cursor);
        return 1;
    }
    let icon = if st.alpha_dragging {
        IDC_ARROW
    } else if st.mosaic_drawing || st.shape_drawing || st.brush_stroke.is_some() {
        IDC_CROSS
    } else if let Some(edge) = st.resize_edge {
        resize_cursor(edge)
    } else if st.dragging || st.toolbar_dragging {
        IDC_SIZEALL
    } else if st.object_drag.is_some() {
        pick_cursor(st, st.pick_target(0, 0))
    } else if st.has_selection && !st.selecting {
        let mut pt: POINT = std::mem::zeroed();
        GetCursorPos(&mut pt);
        ScreenToClient(hwnd, &mut pt);
        let r = sel_rect(st);
        let btns = toolbar_rects(st, &r);
        if pt_in_rect(&btns.grip_r, pt.x, pt.y) {
            IDC_SIZEALL
        } else if st.tool_mode == ToolMode::Pick {
            pick_cursor(st, st.pick_target(pt.x, pt.y))
        } else if st.tool_mode != ToolMode::Select {
            IDC_CROSS
        } else if let Some(edge) = hit_test_edge(&r, pt.x, pt.y) {
            resize_cursor(edge)
        } else if pt.x >= r.left && pt.x <= r.right && pt.y >= r.top && pt.y <= r.bottom {
            IDC_SIZEALL
        } else {
            IDC_ARROW
        }
    } else {
        IDC_CROSS
    };
    let cursor = LoadCursorW(0 as HINSTANCE, icon);
    SetCursor(cursor);
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("../../tests/1_tests/win_overlay.event.tests.rs");
}
