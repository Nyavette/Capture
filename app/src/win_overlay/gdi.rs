use std::ptr;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;

use super::aa::BgraSurface;
use super::session::StyleMenu;
use super::shapes::{paint_action, DrawAction};
use super::toolbar::{
    arrow_style_menu_rects, draw_arrow_style_menu, draw_shape_style_menu, draw_style_menu,
    draw_toolbar, shape_style_menu_rects, style_menu_rects, toolbar_rects,
};
use super::{sel_rect, State, COLOR_WHITE, MAG_COORD_COLOR};

// ── pixel helpers ───────────────────────────────

/// 變暗一個 BGRA 像素（色彩通道 ×100/256，透明度不變）。
/// 以 32 位元整數同時處理多個通道，編譯器可再向量化。
#[inline(always)]
pub(super) fn darken_pixel(p: u32) -> u32 {
    let rb = (((p & 0x00FF_00FF) * 100) >> 8) & 0x00FF_00FF;
    let g = (((p & 0x0000_FF00) * 100) >> 8) & 0x0000_FF00;
    (p & 0xFF00_0000) | rb | g
}

// ── paint ───────────────────────────────────────

#[derive(Default)]
pub(super) struct Layer {
    selection: [i32; 4],
    actions: Vec<DrawAction>,
    pixels: Vec<u8>,
}

// 截圖在同一次編輯期間固定。只儲存已完成的標註，排除游標、工具列及預覽。
unsafe fn paint_layer(st: &State, r: &RECT, visible: bool) {
    let selection = [r.left, r.top, r.right, r.bottom];
    let mut layer = st.layer.borrow_mut();
    let compose_is_dark = st.compose_is_dark.replace(false);
    let annotate = visible && !st.text_mode_active();
    // 正在拖曳或調整的物件（含）以上每幀另外畫，快取只存它以下的標註。
    let actions = &st.draw_actions[..st.base_len()];
    let completed = if annotate
        && !layer.actions.is_empty()
        && selection == layer.selection
        && actions.starts_with(&layer.actions)
    {
        GdiFlush();
        ptr::copy_nonoverlapping(layer.pixels.as_ptr(), st.compose_bits, layer.pixels.len());
        if actions.len() == layer.actions.len() {
            return;
        }
        layer.actions.len()
    } else {
        if !compose_is_dark {
            BitBlt(
                st.hdc_compose,
                0,
                0,
                st.width,
                st.height,
                st.hdc_dark,
                0,
                0,
                SRCCOPY,
            );
        }
        if !visible {
            return;
        }
        BitBlt(
            st.hdc_compose,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            st.hdc_orig,
            r.left,
            r.top,
            SRCCOPY,
        );
        GdiFlush();
        if !annotate {
            return;
        }
        0
    };
    if let Some((mut surface, origin)) =
        BgraSurface::selection(st.compose_bits, st.width, st.height, r)
    {
        for action in &actions[completed..] {
            paint_action(&mut surface, action, origin);
        }
    }
    if !actions.is_empty() {
        GdiFlush();
        layer.selection = selection;
        layer.actions.truncate(completed);
        layer.actions.extend_from_slice(&actions[completed..]);
        layer.pixels.clear();
        let len = st.width as usize * st.height as usize * 4;
        layer
            .pixels
            .extend_from_slice(std::slice::from_raw_parts(st.compose_bits, len));
    }
}

/// 我們自己要求重繪時標記的記號範圍。系統要求重繪（視窗形狀改變、顯示設定變更等）
/// 時待重繪範圍會更大，藉此分辨兩者：只有自己要求的重繪才可以只更新有變動的區塊。
const REPAINT_TOKEN: RECT = RECT {
    left: 0,
    top: 0,
    right: 1,
    bottom: 1,
};

/// 畫面內容有變時呼叫：排入一次重繪（多次呼叫會合併成一次）。
pub(super) unsafe fn request_repaint(hwnd: HWND, st: &State) {
    // 編輯釘選圖時視窗只剩一小塊形狀，記號範圍可能落在形狀外，一律整面重繪。
    if !st.lock_selection {
        InvalidateRect(hwnd, &REPAINT_TOKEN, 0);
        if GetUpdateRect(hwnd, ptr::null_mut(), 0) != 0 {
            return;
        }
    }
    InvalidateRect(hwnd, ptr::null(), 0);
}

#[cfg(test)]
thread_local! {
    /// 測試用：局部重繪實際發生的次數。
    static PARTIAL_PAINTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

const EMPTY_RECT: RECT = RECT {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};
/// 選取框（線寬 2）與放大鏡外框超出本身範圍的餘裕。
const EDGE_PAD: i32 = 4;

/// 上一幀畫了什麼。合成畫面 = 底圖（暗色背景 + 選取區原圖 + 已完成的標註）加上
/// 這裡記錄的各個動態元素；下一幀只要底圖的來源相同，就只需重畫新舊元素所在的區塊。
#[derive(Clone, Copy)]
pub(super) struct Frame {
    /// 顯示原圖的選取區；None 表示整個畫面都是暗色。
    selection: Option<[i32; 4]>,
    /// 底圖是否不含任何已完成的標註。
    actions_empty: bool,
    /// 拖曳中的筆畫或標註預覽。
    preview: RECT,
    toolbar: RECT,
    menu: RECT,
    magnifier: RECT,
    /// 選擇模式：選取物件的外框與控制點。
    pick: RECT,
    /// 選擇模式：游標滑過的物件外框。
    hover: RECT,
    /// 「上次的框」提示框；位置固定，只有出現或消失時才需要重畫。
    ghost: Option<[i32; 4]>,
}

fn is_empty(r: &RECT) -> bool {
    r.right <= r.left || r.bottom <= r.top
}

fn rect_of(b: [i32; 4]) -> RECT {
    RECT {
        left: b[0],
        top: b[1],
        right: b[2],
        bottom: b[3],
    }
}

fn inflate(r: &RECT, pad: i32) -> RECT {
    RECT {
        left: r.left - pad,
        top: r.top - pad,
        right: r.right + pad,
        bottom: r.bottom + pad,
    }
}

fn intersect(a: &RECT, b: &RECT) -> RECT {
    RECT {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    }
}

fn union_rect(a: &RECT, b: &RECT) -> RECT {
    if is_empty(a) {
        return *b;
    }
    if is_empty(b) {
        return *a;
    }
    RECT {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

/// 某個元素新舊兩幀的範圍：有重疊就合併成一塊，否則各自一塊。
fn push_pair(out: &mut Vec<RECT>, before: &RECT, now: &RECT) {
    if !is_empty(before) && !is_empty(now) && !is_empty(&intersect(before, now)) {
        out.push(union_rect(before, now));
        return;
    }
    for r in [before, now] {
        if !is_empty(r) {
            out.push(*r);
        }
    }
}

/// 選取區改變時底圖有變動的區塊：新舊選取區重疊的內部兩幀都是原圖，只需重畫外圍一圈。
fn push_selection_change(out: &mut Vec<RECT>, before: Option<[i32; 4]>, now: Option<[i32; 4]>) {
    let (a, b) = match (before, now) {
        (None, None) => return,
        (Some(a), Some(b)) if a == b => return,
        (Some(a), None) | (None, Some(a)) => {
            out.push(inflate(&rect_of(a), EDGE_PAD));
            return;
        }
        (Some(a), Some(b)) => (rect_of(a), rect_of(b)),
    };
    let outer = inflate(&union_rect(&a, &b), EDGE_PAD);
    let inner = inflate(&intersect(&a, &b), -EDGE_PAD);
    if is_empty(&inner) {
        out.push(outer);
        return;
    }
    out.push(RECT {
        bottom: inner.top,
        ..outer
    });
    out.push(RECT {
        top: inner.bottom,
        ..outer
    });
    out.push(RECT {
        left: outer.left,
        top: inner.top,
        right: inner.left,
        bottom: inner.bottom,
    });
    out.push(RECT {
        left: inner.right,
        top: inner.top,
        right: outer.right,
        bottom: inner.bottom,
    });
}

const GHOST_THICKNESS: i32 = 2;

/// 「上次的框」佔用的區塊：四條框邊（框內不必重畫）。
fn push_ghost(out: &mut Vec<RECT>, g: [i32; 4]) {
    let outer = inflate(&rect_of(g), 1);
    let inner = inflate(&rect_of(g), -GHOST_THICKNESS);
    out.push(RECT {
        bottom: inner.top,
        ..outer
    });
    out.push(RECT {
        top: inner.bottom,
        ..outer
    });
    out.push(RECT {
        right: inner.left,
        ..outer
    });
    out.push(RECT {
        left: inner.right,
        ..outer
    });
}

/// 淡色提示框：提示上次截圖的位置與大小，在框裡點一下即可套用。
unsafe fn draw_ghost(st: &State, g: [i32; 4]) {
    let hdc = st.hdc_compose;
    let brush = GetStockObject(DC_BRUSH);
    let old_color = SetDCBrushColor(hdc, 0x00D0D0D0);
    FrameRect(hdc, &rect_of(g), brush);

    // 裁切後的寬高至少為 4。小框縮短角標，留出細線。
    let [left, top, right, bottom] = g;
    let len = ((right - left).min(bottom - top) / 3).min(16);
    let thickness = len.min(GHOST_THICKNESS);
    SetDCBrushColor(hdc, 0x00FFF2A5);
    for (x, dx) in [(left, 1), (right, -1)] {
        for (y, dy) in [(top, 1), (bottom, -1)] {
            for (w, h) in [(len, thickness), (thickness, len)] {
                let x2 = x + dx * w;
                let y2 = y + dy * h;
                let rect = RECT {
                    left: x.min(x2),
                    top: y.min(y2),
                    right: x.max(x2),
                    bottom: y.max(y2),
                };
                FillRect(hdc, &rect, brush);
            }
        }
    }
    SetDCBrushColor(hdc, old_color);
}

/// 目前狀態下各個動態元素的範圍；文字識別畫面不做局部重繪，回傳 None。
fn describe_frame(st: &State, r: &RECT, visible: bool, ghost: Option<[i32; 4]>) -> Option<Frame> {
    if st.text_mode_active() {
        return None;
    }
    let mut frame = Frame {
        selection: visible.then_some([r.left, r.top, r.right, r.bottom]),
        actions_empty: !visible || st.base_len() == 0,
        preview: EMPTY_RECT,
        toolbar: EMPTY_RECT,
        menu: EMPTY_RECT,
        magnifier: EMPTY_RECT,
        pick: EMPTY_RECT,
        hover: EMPTY_RECT,
        ghost,
    };
    if visible {
        if let Some(stroke) = &st.brush_stroke {
            frame.preview = rect_of(super::shapes::brush_bounds(stroke));
        }
        if let Some(action) = st.pending_action() {
            frame.preview = union_rect(&frame.preview, &rect_of(action.bounds()));
        }
        // 正在拖曳或調整的物件：每幀只有它的新舊範圍有變。
        if let Some(action) = st.lift.and_then(|index| st.draw_actions.get(index)) {
            frame.preview = union_rect(&frame.preview, &rect_of(action.bounds()));
        }
        if let Some(index) = st.picked() {
            frame.pick = rect_of(st.draw_actions[index].decoration_bounds());
        }
        if let Some(index) = st.hovered() {
            frame.hover = rect_of(st.draw_actions[index].decoration_bounds());
        }
        if st.has_selection && !st.selecting {
            let btns = toolbar_rects(st, r);
            frame.toolbar = inflate(
                &RECT {
                    left: btns.grip_r.left,
                    top: btns.grip_r.top,
                    right: btns.cancel_r.right,
                    bottom: btns.cancel_r.bottom,
                },
                4 + EDGE_PAD,
            );
            let panel = match st.style_menu {
                Some(StyleMenu::Mosaic) => Some(style_menu_rects(st, r).panel_r),
                Some(StyleMenu::Arrow) => Some(arrow_style_menu_rects(st, r).panel_r),
                Some(StyleMenu::Shape) => {
                    Some(shape_style_menu_rects(st, r, st.menu_tool()).panel_r)
                }
                None => None,
            };
            if let Some(panel) = panel {
                frame.menu = inflate(&panel, EDGE_PAD);
            }
        }
    }
    if !st.has_selection || st.selecting {
        let (mx, my) = mag_position(st, st.cursor_x, st.cursor_y);
        frame.magnifier = inflate(
            &RECT {
                left: mx,
                top: my,
                right: mx + MAG_SIZE,
                bottom: my + MAG_SIZE + MAG_INFO_H,
            },
            EDGE_PAD,
        );
    }
    Some(frame)
}

/// 與上一幀相比需要重畫的區塊；底圖來源不同（標註增減、選取區移動時已有標註）時回傳 None，改為整面重繪。
fn changed_areas(st: &State, before: &Frame, now: &Frame) -> Option<Vec<RECT>> {
    if st.lock_selection {
        return None;
    }
    if now.actions_empty {
        if !before.actions_empty {
            return None;
        }
    } else {
        if before.actions_empty || before.selection != now.selection {
            return None;
        }
        let layer = st.layer.borrow();
        if Some(layer.selection) != now.selection
            || layer.actions != st.draw_actions[..st.base_len()]
        {
            return None;
        }
    }
    let mut areas = Vec::with_capacity(12);
    push_selection_change(&mut areas, before.selection, now.selection);
    push_pair(&mut areas, &before.preview, &now.preview);
    push_pair(&mut areas, &before.toolbar, &now.toolbar);
    push_pair(&mut areas, &before.menu, &now.menu);
    push_pair(&mut areas, &before.magnifier, &now.magnifier);
    push_pair(&mut areas, &before.pick, &now.pick);
    push_pair(&mut areas, &before.hover, &now.hover);
    if before.ghost != now.ghost {
        for ghost in [before.ghost, now.ghost].into_iter().flatten() {
            push_ghost(&mut areas, ghost);
        }
    }
    let screen = RECT {
        left: 0,
        top: 0,
        right: st.width,
        bottom: st.height,
    };
    for area in &mut areas {
        *area = intersect(area, &screen);
    }
    areas.retain(|area| !is_empty(area));
    if st.lift.is_some() {
        settle_live_areas(st, &mut areas);
    }
    Some(areas)
}

fn contains(outer: &RECT, inner: &RECT) -> bool {
    outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

/// 有物件正在拖曳或調整時，每個區塊都要重畫它與它上面的標註，因此區塊必須：
/// 1. 互不重疊——半透明的標註重畫兩次會變深；
/// 2. 碰到馬賽克就整塊包進來——馬賽克是整塊一起算的，不能只算一部分。
fn settle_live_areas(st: &State, areas: &mut Vec<RECT>) {
    let screen = RECT {
        left: 0,
        top: 0,
        right: st.width,
        bottom: st.height,
    };
    let mosaics: Vec<RECT> = st.draw_actions[st.base_len()..]
        .iter()
        .filter(|action| matches!(action, DrawAction::Mosaic(..)))
        .map(|action| intersect(&rect_of(action.bounds()), &screen))
        .filter(|bounds| !is_empty(bounds))
        .collect();
    loop {
        let mut changed = false;
        for area in areas.iter_mut() {
            for mosaic in &mosaics {
                if !is_empty(&intersect(area, mosaic)) && !contains(area, mosaic) {
                    *area = union_rect(area, mosaic);
                    changed = true;
                }
            }
        }
        let mut index = 0;
        while index < areas.len() {
            let overlapping = (index + 1..areas.len())
                .find(|&other| !is_empty(&intersect(&areas[index], &areas[other])));
            match overlapping {
                Some(other) => {
                    areas[index] = union_rect(&areas[index], &areas[other]);
                    areas.swap_remove(other);
                    changed = true;
                }
                None => index += 1,
            }
        }
        if !changed {
            return;
        }
    }
}

pub(super) unsafe fn paint(hwnd: HWND, st: &State) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    BeginPaint(hwnd, &mut ps);
    EndPaint(hwnd, &ps);
    // 自己要求的重繪只標記記號範圍；範圍更大代表系統要求重畫，必須整面送出。
    let system_requested =
        ps.rcPaint.right > REPAINT_TOKEN.right || ps.rcPaint.bottom > REPAINT_TOKEN.bottom;
    // BeginPaint 提供的畫布只能畫在待重繪範圍內；改用不受限的畫布，才能只送出有變動的區塊。
    let hdc = GetDC(hwnd);
    paint_frame(hwnd, hdc, st, !system_requested);
    ReleaseDC(hwnd, hdc);
}

unsafe fn paint_frame(hwnd: HWND, hdc: HDC, st: &State, allow_partial: bool) {
    let r = st
        .selection_preview
        .map(rect_of)
        .unwrap_or_else(|| sel_rect(st));
    let visible =
        (st.has_selection || st.selecting || st.selection_preview.is_some()) && !is_empty(&r);
    let ghost = st.ghost();
    let frame = describe_frame(st, &r, visible, ghost);
    let previous = st.frame.replace(frame);
    if let (true, Some(now), Some(before)) = (allow_partial, &frame, &previous) {
        if let Some(areas) = changed_areas(st, before, now) {
            paint_changed_areas(hdc, st, &r, now, &areas);
            #[cfg(test)]
            PARTIAL_PAINTS.set(PARTIAL_PAINTS.get() + 1);
            return;
        }
    }
    paint_layer(st, &r, visible);
    if visible && !st.text_mode_active() {
        draw_live_actions(st, &r, None);
        draw_previews(st, &r, None);
    }
    draw_overlays(st, &r, visible, ghost);

    if st.lock_selection {
        update_window_shape(hwnd, st, &r);
    }

    // 6) Compose → screen
    BitBlt(
        hdc,
        0,
        0,
        st.width,
        st.height,
        st.hdc_compose,
        0,
        0,
        SRCCOPY,
    );
}

/// 正在拖曳或調整的物件，以及疊在它上面的標註：不在快取裡，依原本的順序畫上去。
/// `clip` 有值時只畫該螢幕範圍內的像素（該範圍已還原成底圖，且完整包住碰到的馬賽克）。
unsafe fn draw_live_actions(st: &State, r: &RECT, clip: Option<&RECT>) {
    let live = &st.draw_actions[st.base_len()..];
    if live.is_empty() {
        return;
    }
    GdiFlush();
    let Some((mut surface, origin)) =
        BgraSurface::selection(st.compose_bits, st.width, st.height, r)
    else {
        return;
    };
    if let Some(clip) = clip {
        surface.clip_to(clip, origin);
    }
    for action in live {
        // 馬賽克不受裁切限制，只在它所屬的區塊畫一次。
        if let (Some(clip), DrawAction::Mosaic(..)) = (clip, action) {
            if is_empty(&intersect(clip, &rect_of(action.bounds()))) {
                continue;
            }
        }
        paint_action(&mut surface, action, origin);
    }
}

/// 拖曳中的筆畫與標註預覽；`clip` 有值時只畫該螢幕範圍內的像素。
unsafe fn draw_previews(st: &State, r: &RECT, clip: Option<&RECT>) {
    if st.brush_stroke.is_none() && !st.shape_drawing && !st.mosaic_drawing {
        return;
    }
    GdiFlush();
    let Some((mut surface, origin)) =
        BgraSurface::selection(st.compose_bits, st.width, st.height, r)
    else {
        return;
    };
    if let Some(clip) = clip {
        surface.clip_to(clip, origin);
    }
    if let Some(stroke) = &st.brush_stroke {
        super::brush::draw(&mut surface, stroke, origin);
    }
    if let Some(action) = st.pending_action() {
        paint_action(&mut surface, &action, origin);
    }
}

/// 疊在底圖與預覽之上、由 GDI 繪製的元素：選取框、工具列與選單（或文字識別畫面）、放大鏡。
/// 整面重繪與局部重繪共用，確保兩條路徑畫的內容一致。
unsafe fn draw_overlays(st: &State, r: &RECT, visible: bool, ghost: Option<[i32; 4]>) {
    if visible {
        // 白色選取框；編輯釘選圖時不畫，釘選圖本身已有外框。
        if !st.lock_selection {
            draw_selection_border(st, r);
        }
        if !st.text_mode_active() {
            draw_pick_marks(st);
        }
        if st.has_selection && !st.selecting {
            if st.text_mode_active() {
                super::text::draw_text_mode(st, r);
            } else {
                draw_toolbar(st, r);
                match st.style_menu {
                    Some(StyleMenu::Mosaic) => draw_style_menu(st, r),
                    Some(StyleMenu::Arrow) => draw_arrow_style_menu(st, r),
                    Some(StyleMenu::Shape) => draw_shape_style_menu(st, r),
                    None => {}
                }
            }
        }
    }
    if let Some(ghost) = ghost {
        draw_ghost(st, ghost);
    }
    // 尚未選取或框選中才顯示放大鏡。
    if !st.has_selection || st.selecting {
        draw_magnifier(st);
    }
}

/// 把 `area`（已裁切至畫面內）還原成底圖：暗色背景、選取區原圖與已完成的標註。
unsafe fn restore_base(st: &State, frame: &Frame, area: &RECT) {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    if frame.actions_empty {
        BitBlt(
            st.hdc_compose,
            area.left,
            area.top,
            w,
            h,
            st.hdc_dark,
            area.left,
            area.top,
            SRCCOPY,
        );
        if let Some(selection) = frame.selection {
            let s = intersect(&rect_of(selection), area);
            if !is_empty(&s) {
                BitBlt(
                    st.hdc_compose,
                    s.left,
                    s.top,
                    s.right - s.left,
                    s.bottom - s.top,
                    st.hdc_orig,
                    s.left,
                    s.top,
                    SRCCOPY,
                );
            }
        }
        return;
    }
    // 已完成的標註存在 layer 的整面快取中（changed_areas 已確認它與目前的標註一致）。
    let layer = st.layer.borrow();
    let stride = st.width as usize * 4;
    let row_bytes = w as usize * 4;
    for y in area.top as usize..area.bottom as usize {
        let offset = y * stride + area.left as usize * 4;
        ptr::copy_nonoverlapping(
            layer.pixels.as_ptr().add(offset),
            st.compose_bits.add(offset),
            row_bytes,
        );
    }
}

/// 只重組並送出有變動的區塊；其餘像素與上一幀相同。
unsafe fn paint_changed_areas(hdc: HDC, st: &State, r: &RECT, frame: &Frame, areas: &[RECT]) {
    if areas.is_empty() {
        return;
    }
    GdiFlush();
    for area in areas {
        restore_base(st, frame, area);
    }
    if st.lift.is_some() {
        for area in areas {
            draw_live_actions(st, r, Some(area));
        }
    }
    // 預覽的每個像素都在自己的範圍內重畫（該範圍已整塊還原），不會疊在上一幀的結果上。
    draw_previews(st, r, Some(&frame.preview));
    // 外框、工具列與放大鏡由 GDI 繪製：限制在已還原的區塊內，區塊外的像素保持上一幀的內容。
    let region = CreateRectRgn(0, 0, 0, 0);
    for area in areas {
        let part = CreateRectRgnIndirect(area);
        CombineRgn(region, region, part, RGN_OR);
        DeleteObject(part as _);
    }
    SelectClipRgn(st.hdc_compose, region);
    draw_overlays(st, r, frame.selection.is_some(), frame.ghost);
    SelectClipRgn(st.hdc_compose, ptr::null_mut());
    DeleteObject(region as _);
    for area in areas {
        BitBlt(
            hdc,
            area.left,
            area.top,
            area.right - area.left,
            area.bottom - area.top,
            st.hdc_compose,
            area.left,
            area.top,
            SRCCOPY,
        );
    }
}

const PICK_COLOR: u32 = 0x00FF9640;
/// 控制點方塊的半徑（方塊邊長 = 半徑 × 2 + 1）。
const HANDLE_HALF: i32 = 3;

/// 選擇模式的提示：滑過的物件畫虛線外框；選取的物件畫實線外框與控制點。
unsafe fn draw_pick_marks(st: &State) {
    let hdc = st.hdc_compose;
    let null_brush = GetStockObject(NULL_BRUSH);
    if let Some(index) = st.hovered() {
        let [l, t, r, b] = st.draw_actions[index].outline();
        let pen = CreatePen(PS_DOT, 1, PICK_COLOR);
        let old_pen = SelectObject(hdc, pen as _);
        let old_brush = SelectObject(hdc, null_brush);
        // 虛線的間隔填白色，深色或淺色的畫面上都看得見。
        let old_mode = SetBkMode(hdc, OPAQUE as i32);
        let old_color = SetBkColor(hdc, COLOR_WHITE);
        Rectangle(hdc, l, t, r + 1, b + 1);
        SetBkColor(hdc, old_color);
        SetBkMode(hdc, old_mode);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        DeleteObject(pen as _);
    }
    let Some(index) = st.picked() else {
        return;
    };
    let action = &st.draw_actions[index];
    let pen = CreatePen(PS_SOLID, 1, PICK_COLOR);
    let old_pen = SelectObject(hdc, pen as _);
    let old_brush = SelectObject(hdc, null_brush);
    // 外框就是可以點選、拖曳的範圍（箭頭與直線的控制點在兩端）。
    let [l, t, r, b] = action.outline();
    Rectangle(hdc, l, t, r + 1, b + 1);
    SelectObject(hdc, GetStockObject(WHITE_BRUSH));
    for (_, (x, y)) in action.handle_points() {
        Rectangle(
            hdc,
            x - HANDLE_HALF,
            y - HANDLE_HALF,
            x + HANDLE_HALF + 1,
            y + HANDLE_HALF + 1,
        );
    }
    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_brush);
    DeleteObject(pen as _);
}

/// 白色 2px 選取框；整面重繪與局部重繪共用，確保兩條路徑畫面一致。
unsafe fn draw_selection_border(st: &State, r: &RECT) {
    let null_br = GetStockObject(NULL_BRUSH);
    let old_pen = SelectObject(st.hdc_compose, st.pen_sel_border as _);
    let old_brush = SelectObject(st.hdc_compose, null_br);
    Rectangle(st.hdc_compose, r.left, r.top, r.right, r.bottom);
    SelectObject(st.hdc_compose, old_pen);
    SelectObject(st.hdc_compose, old_brush);
}

/// 編輯釘選圖時，視窗只保留釘選圖、工具列與開啟中的選單；其他地方點擊會穿透到下方視窗，畫面照常顯示。
unsafe fn update_window_shape(hwnd: HWND, st: &State, sel: &RECT) {
    let pad = 2;
    let mut rects = vec![(
        sel.left - pad,
        sel.top - pad,
        sel.right + pad,
        sel.bottom + pad,
    )];
    let btns = toolbar_rects(st, sel);
    rects.push((
        btns.grip_r.left,
        btns.grip_r.top,
        btns.cancel_r.right,
        btns.cancel_r.bottom,
    ));
    let panel = match st.style_menu {
        Some(StyleMenu::Mosaic) => Some(style_menu_rects(st, sel).panel_r),
        Some(StyleMenu::Arrow) => Some(arrow_style_menu_rects(st, sel).panel_r),
        Some(StyleMenu::Shape) => Some(shape_style_menu_rects(st, sel, st.menu_tool()).panel_r),
        None => None,
    };
    if let Some(p) = panel {
        rects.push((p.left, p.top, p.right, p.bottom));
    }
    if *st.window_shape.borrow() == rects {
        return;
    }
    let rgn = CreateRectRgn(0, 0, 0, 0);
    for &(l, t, r, b) in &rects {
        let part = CreateRectRgn(l, t, r, b);
        if part.is_null() || CombineRgn(rgn, rgn, part, RGN_OR) == 0 {
            if !part.is_null() {
                DeleteObject(part);
            }
            DeleteObject(rgn);
            return;
        }
        DeleteObject(part as _);
    }
    // 系統接管 rgn，不可再刪除。
    if !crate::platform::windows::apply_region(hwnd, rgn, 1) {
        return;
    }
    *st.window_shape.borrow_mut() = rects;
}

mod magnifier;
use magnifier::*;

#[cfg(test)]
mod tests {
    use super::*;

    use crate::edit::{BrushStroke, ShapeKind};
    use crate::platform::windows::{create_dib, create_dib_uninit, wide};
    use crate::win_overlay::resources::OverlayResources;
    use crate::win_overlay::session::OverlaySession;
    use crate::win_overlay::shapes::{ArrowItem, ArrowStyle, HighlightItem, ShapeItem};
    use crate::win_overlay::MosaicStyle;
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};

    include!("../../tests/7_tests/win_overlay.gdi.tests.rs");

    include!("../../tests/1_tests/win_overlay.gdi.tests.rs");

    include!("../../tests/0_tests/win_overlay.gdi.tests.rs");
}
