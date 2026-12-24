use super::{handle_positions, BoardState, HandlePos, HANDLE_SIZE};

/// Mouse interaction mode.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Interaction {
    None,
    /// Panning the canvas (middle-click or
    /// Space+left-click drag).
    Pan {
        last_x: i32,
        last_y: i32,
    },
    /// Dragging an image to move it.
    MoveItem {
        item_id: u64,
        /// Canvas-space offset from item origin
        /// to grab point.
        grab_cx: f64,
        grab_cy: f64,
    },
    /// Resizing an image via a handle.
    ResizeItem {
        item_id: u64,
        handle: HandlePos,
        /// Anchor corner in canvas coords.
        origin_cx: f64,
        origin_cy: f64,
        /// Size at drag start (canvas coords).
        orig_w: f64,
        orig_h: f64,
    },
    /// Dragging window title bar area.
    DragWindow {
        offset_x: i32,
        offset_y: i32,
    },
}

use super::TITLE_BAR_H;

/// Returns true if (x,y) is in the title-bar drag
/// area (top strip of the window).
pub(super) fn in_title_bar(y: i32) -> bool {
    y < TITLE_BAR_H
}

/// Hit-test items in reverse z-order (top first).
/// Returns the item id if hit.
pub(super) fn hit_test_item(st: &BoardState, sx: i32, sy: i32) -> Option<u64> {
    let (cx, cy) = st.canvas.screen_to_canvas(sx as f64, sy as f64);
    // Iterate in reverse z-order (last drawn = top)
    for item in st.items.iter().rev() {
        if cx >= item.x && cy >= item.y && cx <= item.x + item.width && cy <= item.y + item.height {
            return Some(item.id);
        }
    }
    None
}

/// Extra margin around handles for easier grab.
const HIT_MARGIN: i32 = 6;

/// Hit-test the 8 resize handles of the selected
/// item. Returns (handle, item_id) if hit.
pub(super) fn hit_test_handle(st: &BoardState, sx: i32, sy: i32) -> Option<(HandlePos, u64)> {
    let id = st.selected?;
    let item = st.items.iter().find(|i| i.id == id)?;
    let (ix, iy) = st.canvas.canvas_to_screen(item.x, item.y);
    let sw = (item.width * st.canvas.zoom) as i32;
    let sh = (item.height * st.canvas.zoom) as i32;
    let ix = ix as i32;
    let iy = iy as i32;
    let hs = HANDLE_SIZE;

    let m = HIT_MARGIN;
    for (hx, hy, hp) in handle_positions(ix, iy, sw, sh) {
        if sx >= hx - m && sx <= hx + hs + m && sy >= hy - m && sy <= hy + hs + m {
            return Some((hp, id));
        }
    }
    None
}

/// Return the anchor point (canvas coords) for the
/// opposite corner/edge of the given handle.
fn opposite_anchor(item: &super::item::BoardItem, handle: HandlePos) -> (f64, f64) {
    let (x, y, w, h) = (item.x, item.y, item.width, item.height);
    match handle {
        HandlePos::TL => (x + w, y + h),
        HandlePos::T => (x, y + h),
        HandlePos::TR => (x, y + h),
        HandlePos::R => (x, y),
        HandlePos::BR => (x, y),
        HandlePos::B => (x, y),
        HandlePos::BL => (x + w, y),
        HandlePos::L => (x + w, y),
    }
}

#[derive(Debug, PartialEq)]
struct ItemGeometry {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

fn resized_geometry(
    handle: HandlePos,
    pointer: (f64, f64),
    anchor: (f64, f64),
    original_size: (f64, f64),
) -> ItemGeometry {
    const MIN_SIZE: f64 = 20.0;
    let (cx, cy) = pointer;
    let (origin_cx, origin_cy) = anchor;
    let (orig_w, orig_h) = original_size;

    match handle {
        HandlePos::TL | HandlePos::TR | HandlePos::BR | HandlePos::BL => {
            let dw = (cx - origin_cx).abs();
            let dh = (cy - origin_cy).abs();
            let ratio = orig_w / orig_h;
            let (width, height) = if dw / ratio > dh {
                (dw.max(MIN_SIZE), (dw / ratio).max(MIN_SIZE))
            } else {
                ((dh * ratio).max(MIN_SIZE), dh.max(MIN_SIZE))
            };
            ItemGeometry {
                x: if cx < origin_cx {
                    origin_cx - width
                } else {
                    origin_cx
                },
                y: if cy < origin_cy {
                    origin_cy - height
                } else {
                    origin_cy
                },
                width,
                height,
            }
        }
        HandlePos::T | HandlePos::B => {
            let height = (cy - origin_cy).abs().max(MIN_SIZE);
            ItemGeometry {
                x: origin_cx,
                y: if cy < origin_cy {
                    origin_cy - height
                } else {
                    origin_cy
                },
                width: orig_w,
                height,
            }
        }
        HandlePos::L | HandlePos::R => {
            let width = (cx - origin_cx).abs().max(MIN_SIZE);
            ItemGeometry {
                x: if cx < origin_cx {
                    origin_cx - width
                } else {
                    origin_cx
                },
                y: origin_cy,
                width,
                height: orig_h,
            }
        }
    }
}

pub(super) fn handle_lbutton_down(st: &mut BoardState, x: i32, y: i32) {
    // Title bar drag
    if in_title_bar(y) && st.selected.is_none() {
        st.interaction = Interaction::DragWindow {
            offset_x: x,
            offset_y: y,
        };
        return;
    }

    // Hit test handles (before item body)
    if let Some((hp, id)) = hit_test_handle(st, x, y) {
        if let Some(item) = st.items.iter().find(|i| i.id == id) {
            let (ox, oy) = opposite_anchor(item, hp);
            st.interaction = Interaction::ResizeItem {
                item_id: id,
                handle: hp,
                origin_cx: ox,
                origin_cy: oy,
                orig_w: item.width,
                orig_h: item.height,
            };
        }
        return;
    }

    // Hit test items
    if let Some(id) = hit_test_item(st, x, y) {
        st.selected = Some(id);
        st.dirty = true;
        let (cx, cy) = st.canvas.screen_to_canvas(x as f64, y as f64);
        // Find item to get grab offset
        if let Some(item) = st.items.iter().find(|i| i.id == id) {
            st.interaction = Interaction::MoveItem {
                item_id: id,
                grab_cx: cx - item.x,
                grab_cy: cy - item.y,
            };
        }
    } else {
        if st.selected.is_some() {
            st.dirty = true;
        }
        st.selected = None;
        // If in title bar, drag window
        if in_title_bar(y) {
            st.interaction = Interaction::DragWindow {
                offset_x: x,
                offset_y: y,
            };
        }
    }
}

pub(super) fn handle_mbutton_down(st: &mut BoardState, x: i32, y: i32) {
    st.interaction = Interaction::Pan {
        last_x: x,
        last_y: y,
    };
}

pub(super) fn handle_mouse_move(
    st: &mut BoardState,
    x: i32,
    y: i32,
    hwnd: windows_sys::Win32::Foundation::HWND,
) {
    match st.interaction {
        Interaction::Pan { last_x, last_y } => {
            let dx = (x - last_x) as f64;
            let dy = (y - last_y) as f64;
            st.canvas.pan(dx, dy);
            st.interaction = Interaction::Pan {
                last_x: x,
                last_y: y,
            };
            st.dirty = true;
        }
        Interaction::MoveItem {
            item_id,
            grab_cx,
            grab_cy,
        } => {
            let (cx, cy) = st.canvas.screen_to_canvas(x as f64, y as f64);
            if let Some(item) = st.items.iter_mut().find(|i| i.id == item_id) {
                item.x = cx - grab_cx;
                item.y = cy - grab_cy;
                st.dirty = true;
            }
        }
        Interaction::ResizeItem {
            item_id,
            handle,
            origin_cx,
            origin_cy,
            orig_w,
            orig_h,
        } => {
            let (cx, cy) = st.canvas.screen_to_canvas(x as f64, y as f64);
            if let Some(item) = st.items.iter_mut().find(|i| i.id == item_id) {
                let geometry =
                    resized_geometry(handle, (cx, cy), (origin_cx, origin_cy), (orig_w, orig_h));
                item.x = geometry.x;
                item.y = geometry.y;
                item.width = geometry.width;
                item.height = geometry.height;
                st.dirty = true;
            }
        }
        Interaction::DragWindow { offset_x, offset_y } => unsafe {
            let mut rc: windows_sys::Win32::Foundation::RECT = std::mem::zeroed();
            windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rc);
            let new_x = rc.left + (x - offset_x);
            let new_y = rc.top + (y - offset_y);
            windows_sys::Win32::UI::WindowsAndMessaging::SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                new_x,
                new_y,
                0,
                0,
                windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOSIZE
                    | windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
            );
        },
        Interaction::None => {}
    }
}

pub(super) fn handle_button_up(st: &mut BoardState) {
    st.interaction = Interaction::None;
}

pub(super) fn handle_mousewheel(st: &mut BoardState, x: i32, y: i32, delta: i16) {
    let zoom_in = delta > 0;
    st.canvas.zoom_at(x as f64, y as f64, zoom_in);
    st.dirty = true;
}

/// Return the system cursor ID for the handle at
/// (sx,sy), or None if not over a handle.
pub(super) fn cursor_for_handle(st: &BoardState, sx: i32, sy: i32) -> Option<*const u16> {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let (hp, _) = hit_test_handle(st, sx, sy)?;
    let cur = match hp {
        HandlePos::TL | HandlePos::BR => IDC_SIZENWSE,
        HandlePos::TR | HandlePos::BL => IDC_SIZENESW,
        HandlePos::T | HandlePos::B => IDC_SIZENS,
        HandlePos::L | HandlePos::R => IDC_SIZEWE,
    };
    Some(cur)
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("../../tests/1_tests/ref_board.input.tests.rs");
}
