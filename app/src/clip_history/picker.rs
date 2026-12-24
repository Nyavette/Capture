//! 剪貼簿紀錄清單：不搶焦點的彈出視窗。
//!
//! 視窗帶 WS_EX_NOACTIVATE，原本打字的視窗保持前景與游標；
//! 開啟期間以低階鍵盤／滑鼠掛鉤攔截按鍵，自行處理搜尋文字與上下選擇。
//!
//! 版面：圓角搜尋框 → 分類標籤 → 卡片清單 → 底部提示列。

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::app_info::local_time;
use super::store::{parse_color, preview_text, time_label, Content, Filter, Kind};
use super::{lock, now_secs, request_remove, thumb_path};
use crate::platform::windows::wide;

const BG: u32 = rgb(32, 33, 36);
const FIELD_BG: u32 = rgb(43, 44, 48);
const FIELD_BORDER: u32 = rgb(58, 60, 66);
const CARD_BG: u32 = rgb(42, 43, 47);
const CARD_BORDER: u32 = rgb(52, 54, 60);
const CARD_SELECTED: u32 = rgb(51, 53, 59);
const IMAGE_BG: u32 = rgb(30, 31, 34);
const BADGE_BG: u32 = rgb(62, 64, 70);
const TEXT: u32 = rgb(232, 232, 232);
const TEXT_DIM: u32 = rgb(140, 142, 148);
const TAB_TEXT: u32 = rgb(165, 167, 172);
const ACCENT: u32 = rgb(240, 96, 96);
const WINDOW_BORDER: u32 = rgb(70, 72, 78);

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

// 以 96 DPI 為基準的尺寸。
const WIDTH: i32 = 380;
const PAD: i32 = 10;
const SEARCH_TOP: i32 = 10;
const SEARCH_H: i32 = 32;
const TABS_TOP: i32 = 50;
const TABS_H: i32 = 22;
const HEADER_H: i32 = 80;
const FOOTER_H: i32 = 28;
const LIST_MAX_H: i32 = 460;
const CARD_GAP: i32 = 6;
const CARD_PAD: i32 = 8;
const META_H: i32 = 18;
const META_GAP: i32 = 3;
const IMAGE_H: i32 = 96;
const RADIUS: i32 = 8;
const TIMER_ID: usize = 1;
const WM_PASTE_ENTRY: u32 = WM_APP + 0x41;
const MAX_CACHED_THUMBS: usize = 60;
const MAX_TEXT_LINES: i32 = 2;

pub struct Thumb {
    w: i32,
    h: i32,
    bgr: Vec<u8>,
}

#[derive(Default)]
pub struct ThumbCache(pub(super) HashMap<u64, Thumb>);

impl ThumbCache {
    fn get(&mut self, id: u64) -> Option<&Thumb> {
        if !self.0.contains_key(&id) {
            // 工作執行緒可能還在寫縮圖；失敗不快取，下次重畫再試。
            let img = image::open(thumb_path(id)?).ok()?.to_rgba8();
            let (r0, g0, b0) = (IMAGE_BG & 0xff, IMAGE_BG >> 8 & 0xff, IMAGE_BG >> 16 & 0xff);
            let mut bgr = Vec::with_capacity(img.as_raw().len());
            for p in img.pixels() {
                let a = p[3] as u32;
                let mix = |c: u8, bg: u32| ((c as u32 * a + bg * (255 - a)) / 255) as u8;
                bgr.extend_from_slice(&[mix(p[2], b0), mix(p[1], g0), mix(p[0], r0), 0]);
            }
            if self.0.len() >= MAX_CACHED_THUMBS {
                self.0.clear();
            }
            self.0.insert(
                id,
                Thumb {
                    w: img.width() as i32,
                    h: img.height() as i32,
                    bgr,
                },
            );
        }
        self.0.get(&id)
    }
}

struct Row {
    id: u64,
    kind: Kind,
    /// 圖片尺寸文字或文字預覽。
    preview: String,
    color: Option<u32>,
    source: String,
    time: String,
    /// 內文高度（像素），第一次用到時才量。
    body_h: Cell<Option<i32>>,
}

struct Picker {
    hwnd: HWND,
    target: HWND,
    scale: f32,
    query: String,
    filter: Filter,
    results: Vec<Row>,
    selected: usize,
    scroll: usize,
    pressed: Option<usize>,
    last_mouse: (i32, i32),
    swallowed: [bool; 256],
    done: bool,
    font: HFONT,
    font_small: HFONT,
    font_bold: HFONT,
    measure_dc: HDC,
    line_h: i32,
    tab_rects: [RECT; 4],
    today: (u16, u16, u16),
    yesterday: (u16, u16, u16),
}

thread_local! {
    static PICKER: RefCell<Option<Picker>> = const { RefCell::new(None) };
    static THUMBS: RefCell<Option<*mut ThumbCache>> = const { RefCell::new(None) };
}

fn with_picker<R>(f: impl FnOnce(&mut Picker) -> R) -> Option<R> {
    PICKER.with(|p| p.try_borrow_mut().ok()?.as_mut().map(f))
}

impl Picker {
    fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    fn client(&self) -> RECT {
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        rc
    }

    fn list_top(&self) -> i32 {
        self.px(HEADER_H)
    }

    fn list_bottom(&self) -> i32 {
        self.client().bottom - self.px(FOOTER_H)
    }

    fn list_h(&self) -> i32 {
        self.list_bottom() - self.list_top()
    }

    fn card_inner_w(&self) -> i32 {
        self.px(WIDTH) - 2 * self.px(PAD) - 2 * self.px(CARD_PAD)
    }

    fn text_left_offset(&self, row: &Row) -> i32 {
        match (row.kind, row.color) {
            (_, Some(_)) => self.px(18),
            (Kind::Link, _) => self.px(16),
            _ => 0,
        }
    }

    fn body_h(&self, row: &Row) -> i32 {
        if row.kind == Kind::Image {
            return self.px(IMAGE_H);
        }
        if let Some(h) = row.body_h.get() {
            return h;
        }
        if row.preview.is_empty() {
            row.body_h.set(Some(self.line_h));
            return self.line_h;
        }
        let w: Vec<u16> = row.preview.encode_utf16().collect();
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: self.card_inner_w() - self.text_left_offset(row),
            bottom: 0,
        };
        unsafe {
            DrawTextW(
                self.measure_dc,
                w.as_ptr(),
                w.len() as i32,
                &mut rc,
                DT_CALCRECT | DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX,
            );
        }
        let h = rc.bottom.clamp(self.line_h, self.line_h * MAX_TEXT_LINES);
        row.body_h.set(Some(h));
        h
    }

    fn card_h(&self, row: &Row) -> i32 {
        2 * self.px(CARD_PAD) + self.px(META_H) + self.px(META_GAP) + self.body_h(row)
    }

    /// 卡片高度加下方間距。
    fn slot_h(&self, row: &Row) -> i32 {
        self.card_h(row) + self.px(CARD_GAP)
    }

    fn refresh_results(&mut self) {
        let store = lock();
        let (today, yesterday) = (self.today, self.yesterday);
        self.results = store
            .search(&self.query, self.filter)
            .into_iter()
            .filter_map(|id| store.get(id))
            .map(|e| {
                let time = local_time(e.time)
                    .filter(|_| e.time != 0)
                    .map(|at| time_label(at, today, yesterday))
                    .unwrap_or_default();
                let (preview, color) = match &e.content {
                    Content::Text { text } => (
                        preview_text(text, 160),
                        parse_color(text).map(|(r, g, b)| rgb(r, g, b)),
                    ),
                    Content::Image { width, height } => (format!("{width} × {height}"), None),
                };
                Row {
                    id: e.id,
                    kind: e.kind(),
                    preview,
                    color,
                    source: e.source.clone(),
                    time,
                    body_h: Cell::new(None),
                }
            })
            .collect();
        self.selected = 0;
        self.scroll = 0;
    }

    fn ensure_visible(&mut self) {
        if self.selected < self.scroll {
            self.scroll = self.selected;
        }
        let list_h = self.list_h();
        while self.scroll < self.selected {
            let used: i32 = self.results[self.scroll..=self.selected]
                .iter()
                .map(|r| self.slot_h(r))
                .sum();
            if used <= list_h {
                break;
            }
            self.scroll += 1;
        }
    }

    fn move_selection(&mut self, delta: i32) {
        if self.results.is_empty() {
            return;
        }
        let last = self.results.len() as i32 - 1;
        self.selected = (self.selected as i32 + delta).clamp(0, last) as usize;
        self.ensure_visible();
    }

    fn scroll_by(&mut self, delta: i32) {
        let max = self.results.len().saturating_sub(1) as i32;
        self.scroll = (self.scroll as i32 + delta).clamp(0, max) as usize;
    }

    fn set_filter(&mut self, filter: Filter) {
        if self.filter != filter {
            self.filter = filter;
            self.refresh_results();
        }
    }

    fn cycle_filter(&mut self, back: bool) {
        let i = Filter::ALL
            .iter()
            .position(|f| *f == self.filter)
            .unwrap_or(0);
        let n = Filter::ALL.len();
        let next = if back { (i + n - 1) % n } else { (i + 1) % n };
        self.set_filter(Filter::ALL[next]);
    }

    fn row_at(&self, y: i32) -> Option<usize> {
        let mut top = self.list_top();
        if y < top || y >= self.list_bottom() {
            return None;
        }
        for (i, row) in self.results.iter().enumerate().skip(self.scroll) {
            let h = self.card_h(row);
            if y < top + h {
                return Some(i);
            }
            top += h + self.px(CARD_GAP);
            if y < top {
                return None;
            }
        }
        None
    }

    fn tab_at(&self, x: i32, y: i32) -> Option<Filter> {
        let pt = POINT { x, y };
        self.tab_rects
            .iter()
            .position(|rc| unsafe { PtInRect(rc, pt) } != 0)
            .map(|i| Filter::ALL[i])
    }

    fn finish(&mut self) {
        self.done = true;
        unsafe { PostMessageW(self.hwnd, WM_NULL, 0, 0) };
    }

    fn choose(&mut self, index: usize) {
        if let Some(row) = self.results.get(index) {
            // 掛鉤裡不做慢工作：貼上交給視窗訊息處理，清單保持開著。
            unsafe { PostMessageW(self.hwnd, WM_PASTE_ENTRY, row.id as WPARAM, 0) };
        }
    }

    fn delete_selected(&mut self) {
        if self.selected < self.results.len() {
            let row = self.results.remove(self.selected);
            request_remove(row.id);
            if self.selected >= self.results.len() {
                self.selected = self.results.len().saturating_sub(1);
            }
            self.scroll = self.scroll.min(self.selected);
        }
    }

    fn redraw(&self) {
        unsafe { InvalidateRect(self.hwnd, ptr::null(), 0) };
    }
}

// ── 鍵盤：回傳 true 表示吃掉這個按鍵 ──

fn key_down(p: &mut Picker, vk: u32, scan: u32) -> bool {
    let down = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k as i32) } as u16 & 0x8000 != 0;
    let is_modifier = matches!(
        vk as u16,
        VK_SHIFT
            | VK_LSHIFT
            | VK_RSHIFT
            | VK_CONTROL
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_MENU
            | VK_LMENU
            | VK_RMENU
            | VK_LWIN
            | VK_RWIN
            | VK_CAPITAL
    );
    if is_modifier {
        return false;
    }
    // 保留清單直到截圖完成，讓系統照常派送截圖快捷鍵。
    if crate::hotkeys::is_capture_key(vk, down) {
        return false;
    }
    // Win+V 交給常駐的攔截處理（再按一次＝關閉）。
    if vk == u32::from(b'V') && (down(VK_LWIN) || down(VK_RWIN)) {
        return false;
    }
    // 其他組合鍵（例如自己按 Ctrl+V）交還給原視窗並關閉清單。
    if down(VK_CONTROL) || down(VK_MENU) || down(VK_LWIN) || down(VK_RWIN) {
        p.finish();
        return false;
    }
    // 還沒打字時，1～9 直接貼上對應編號的那一筆。
    let digit = match vk as u16 {
        0x31..=0x39 if !down(VK_SHIFT) => Some(vk as usize - 0x31),
        VK_NUMPAD1..=VK_NUMPAD9 => Some(vk as usize - VK_NUMPAD1 as usize),
        _ => None,
    };
    if let (Some(index), true) = (digit, p.query.is_empty()) {
        if index < p.results.len() {
            p.choose(index);
        }
        return true;
    }
    let page = (p.list_h() / p.px(70)).max(1);
    match vk as u16 {
        VK_ESCAPE => p.finish(),
        VK_RETURN => p.choose(p.selected),
        VK_TAB => p.cycle_filter(down(VK_SHIFT)),
        VK_UP => p.move_selection(-1),
        VK_DOWN => p.move_selection(1),
        VK_PRIOR => p.move_selection(-page),
        VK_NEXT => p.move_selection(page),
        VK_HOME => p.move_selection(-(p.results.len() as i32)),
        VK_END => p.move_selection(p.results.len() as i32),
        VK_DELETE => p.delete_selected(),
        VK_BACK => {
            if p.query.pop().is_some() {
                p.refresh_results();
            }
        }
        _ => {
            if let Some(ch) = translate(vk, scan, p.target, down(VK_SHIFT)) {
                p.query.push(ch);
                p.refresh_results();
            }
        }
    }
    p.redraw();
    true
}

fn translate(vk: u32, scan: u32, target: HWND, shift: bool) -> Option<char> {
    let mut state = [0u8; 256];
    if shift {
        state[VK_SHIFT as usize] = 0x80;
    }
    let mut buf = [0u16; 8];
    let layout = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(target, ptr::null_mut())) };
    // flag 4：不改動系統的 dead key 狀態。
    let n = unsafe {
        ToUnicodeEx(
            vk,
            scan,
            state.as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as i32,
            4,
            layout,
        )
    };
    if n != 1 {
        return None;
    }
    char::from_u32(buf[0] as u32).filter(|c| !c.is_control())
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(lparam as *const KBDLLHOOKSTRUCT);
        let injected = k.flags & LLKHF_INJECTED != 0;
        let vk = (k.vkCode & 0xff) as usize;
        let eat = with_picker(|p| {
            if p.done || injected {
                return false;
            }
            match wparam as u32 {
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let eat = key_down(p, k.vkCode, k.scanCode);
                    p.swallowed[vk] = eat;
                    eat
                }
                WM_KEYUP | WM_SYSKEYUP => std::mem::take(&mut p.swallowed[vk]),
                _ => false,
            }
        })
        .unwrap_or(false);
        if eat {
            return 1;
        }
    }
    CallNextHookEx(ptr::null_mut(), code, wparam, lparam)
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let m = &*(lparam as *const MSLLHOOKSTRUCT);
        let eat = with_picker(|p| {
            if p.done {
                return false;
            }
            let mut rc: RECT = std::mem::zeroed();
            GetWindowRect(p.hwnd, &mut rc);
            let inside = PtInRect(&rc, m.pt) != 0;
            match wparam as u32 {
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
                | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN
                    if !inside =>
                {
                    p.finish();
                    false
                }
                WM_MOUSEWHEEL if inside => {
                    let delta = (m.mouseData >> 16) as i16 as i32;
                    p.scroll_by(if delta > 0 { -1 } else { 1 });
                    p.redraw();
                    true
                }
                _ => false,
            }
        })
        .unwrap_or(false);
        if eat {
            return 1;
        }
    }
    CallNextHookEx(ptr::null_mut(), code, wparam, lparam)
}

// ── 視窗 ──

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let x = lparam as i16 as i32;
    let y = (lparam >> 16) as i16 as i32;
    match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(ptr::null_mut(), IDC_ARROW));
            return 1;
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            with_picker(|p| paint(p, hdc));
            EndPaint(hwnd, &ps);
            return 0;
        }
        WM_MOUSEMOVE => {
            with_picker(|p| {
                if p.last_mouse != (x, y) {
                    p.last_mouse = (x, y);
                    if let Some(i) = p.row_at(y) {
                        if i != p.selected {
                            p.selected = i;
                            p.redraw();
                        }
                    }
                }
            });
            return 0;
        }
        WM_LBUTTONDOWN => {
            with_picker(|p| {
                if let Some(filter) = p.tab_at(x, y) {
                    p.set_filter(filter);
                    p.redraw();
                    p.pressed = None;
                } else {
                    p.pressed = p.row_at(y);
                }
            });
            return 0;
        }
        WM_LBUTTONUP => {
            with_picker(|p| {
                let row = p.row_at(y);
                if let (Some(i), true) = (row, row == p.pressed.take()) {
                    p.selected = i;
                    p.choose(i);
                }
            });
            return 0;
        }
        WM_PASTE_ENTRY => {
            let target = with_picker(|p| p.target).unwrap_or(ptr::null_mut());
            super::paste_entry(wparam as u64, target);
            return 0;
        }
        WM_TIMER if wparam == TIMER_ID => {
            // 使用者切換到其他視窗時自動關閉。
            with_picker(|p| {
                if GetForegroundWindow() != p.target {
                    p.finish();
                }
            });
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

// ── 繪圖 ──

unsafe fn fill(hdc: HDC, rc: &RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(hdc, rc, brush);
    DeleteObject(brush as _);
}

unsafe fn round_rect(
    hdc: HDC,
    rc: &RECT,
    radius: i32,
    fill_color: u32,
    border: Option<(u32, i32)>,
) {
    let brush = CreateSolidBrush(fill_color);
    let pen = match border {
        Some((color, width)) => CreatePen(PS_SOLID, width, color),
        None => CreatePen(PS_SOLID, 1, fill_color),
    };
    let old_brush = SelectObject(hdc, brush as _);
    let old_pen = SelectObject(hdc, pen as _);
    RoundRect(
        hdc,
        rc.left,
        rc.top,
        rc.right,
        rc.bottom,
        radius * 2,
        radius * 2,
    );
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
    DeleteObject(brush as _);
    DeleteObject(pen as _);
}

unsafe fn text(hdc: HDC, s: &str, rc: &mut RECT, color: u32, flags: DRAW_TEXT_FORMAT) {
    // 空字串的指標是假位址；DrawTextW 搭配省略號等旗標時仍可能讀它而當機。
    if s.is_empty() {
        return;
    }
    let w: Vec<u16> = s.encode_utf16().collect();
    SetTextColor(hdc, color);
    DrawTextW(hdc, w.as_ptr(), w.len() as i32, rc, flags | DT_NOPREFIX);
}

unsafe fn line(hdc: HDC, s: &str, rc: &RECT, color: u32, flags: DRAW_TEXT_FORMAT) {
    let mut rc = *rc;
    text(hdc, s, &mut rc, color, flags | DT_SINGLELINE | DT_VCENTER);
}

unsafe fn text_width(hdc: HDC, s: &str) -> i32 {
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut size = SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(hdc, w.as_ptr(), w.len() as i32, &mut size);
    size.cx
}

unsafe fn magnifier(hdc: HDC, x: i32, cy: i32, size: i32, color: u32, width: i32) {
    let pen = CreatePen(PS_SOLID, width, color);
    let old_pen = SelectObject(hdc, pen as _);
    let old_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
    let r = size * 5 / 14;
    let (cx, ccy) = (x + r, cy - size / 7);
    Ellipse(hdc, cx - r, ccy - r, cx + r, ccy + r);
    let d = r * 7 / 10;
    MoveToEx(hdc, cx + d, ccy + d, ptr::null_mut());
    LineTo(hdc, cx + d + size * 3 / 14, ccy + d + size * 3 / 14);
    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_brush);
    DeleteObject(pen as _);
}

unsafe fn paint_header(p: &mut Picker, hdc: HDC, w: i32) {
    // 圓角搜尋框
    let search = RECT {
        left: p.px(PAD),
        top: p.px(SEARCH_TOP),
        right: w - p.px(PAD),
        bottom: p.px(SEARCH_TOP + SEARCH_H),
    };
    round_rect(
        hdc,
        &search,
        p.px(RADIUS),
        FIELD_BG,
        Some((FIELD_BORDER, 1)),
    );
    let mid = (search.top + search.bottom) / 2;
    magnifier(
        hdc,
        search.left + p.px(10),
        mid,
        p.px(14),
        TEXT_DIM,
        p.px(1).max(1) + 1,
    );
    let mut rc = RECT {
        left: search.left + p.px(32),
        right: search.right - p.px(10),
        ..search
    };
    if p.query.is_empty() {
        SelectObject(hdc, p.font as _);
        line(
            hdc,
            crate::language::tr("搜尋", "Search"),
            &rc,
            TEXT_DIM,
            DT_LEFT | DT_END_ELLIPSIS,
        );
    } else {
        SelectObject(hdc, p.font as _);
        rc.right -= p.px(2);
        line(
            hdc,
            &format!("{}▏", p.query),
            &rc,
            TEXT,
            DT_LEFT | DT_PATH_ELLIPSIS,
        );
    }

    // 分類標籤
    SelectObject(hdc, p.font_small as _);
    let mut x = p.px(PAD);
    let top = p.px(TABS_TOP);
    for (i, filter) in Filter::ALL.iter().enumerate() {
        let label = filter.label();
        let tw = text_width(hdc, label) + p.px(20);
        let rc = RECT {
            left: x,
            top,
            right: x + tw,
            bottom: top + p.px(TABS_H),
        };
        let on = *filter == p.filter;
        if on {
            round_rect(hdc, &rc, p.px(TABS_H) / 2, ACCENT, None);
        }
        line(
            hdc,
            label,
            &rc,
            if on { rgb(255, 255, 255) } else { TAB_TEXT },
            DT_CENTER,
        );
        p.tab_rects[i] = rc;
        x += tw + p.px(6);
    }
}

unsafe fn paint_card(
    p: &Picker,
    hdc: HDC,
    index: usize,
    row: &Row,
    top: i32,
    w: i32,
    thumbs: Option<*mut ThumbCache>,
) {
    let card = RECT {
        left: p.px(PAD),
        top,
        right: w - p.px(PAD),
        bottom: top + p.card_h(row),
    };
    let selected = index == p.selected;
    if selected {
        round_rect(
            hdc,
            &card,
            p.px(RADIUS),
            CARD_SELECTED,
            Some((ACCENT, p.px(1).max(1) + (p.scale > 1.4) as i32)),
        );
    } else {
        round_rect(hdc, &card, p.px(RADIUS), CARD_BG, Some((CARD_BORDER, 1)));
    }
    let left = card.left + p.px(CARD_PAD);
    let right = card.right - p.px(CARD_PAD);

    // 資訊列：編號、來源、時間
    let meta = RECT {
        left,
        top: card.top + p.px(CARD_PAD),
        right,
        bottom: card.top + p.px(CARD_PAD + META_H),
    };
    let mut x = left;
    SelectObject(hdc, p.font_small as _);
    if index < 9 {
        let badge = RECT {
            left: x,
            top: meta.top + p.px(1),
            right: x + p.px(16),
            bottom: meta.bottom - p.px(1),
        };
        round_rect(hdc, &badge, p.px(4), BADGE_BG, None);
        line(hdc, &(index + 1).to_string(), &badge, TEXT, DT_CENTER);
        x = badge.right + p.px(6);
    }
    let time_w = if row.time.is_empty() {
        0
    } else {
        text_width(hdc, &row.time) + p.px(8)
    };
    let source = if row.source.is_empty() && row.kind == Kind::Image {
        crate::language::tr("圖片", "Images")
    } else {
        row.source.as_str()
    };
    line(
        hdc,
        source,
        &RECT {
            left: x,
            right: right - time_w,
            ..meta
        },
        TEXT_DIM,
        DT_LEFT | DT_END_ELLIPSIS,
    );
    if !row.time.is_empty() {
        line(hdc, &row.time, &meta, TEXT_DIM, DT_RIGHT);
    }

    // 內文
    let body_top = meta.bottom + p.px(META_GAP);
    let body = RECT {
        left,
        top: body_top,
        right,
        bottom: body_top + p.body_h(row),
    };
    if row.kind == Kind::Image {
        round_rect(hdc, &body, p.px(5), IMAGE_BG, None);
        if let Some(t) = thumbs.and_then(|c| (*c).get(row.id)) {
            let (bw, bh) = (body.right - body.left, body.bottom - body.top);
            let s = (bw as f32 / t.w as f32)
                .min(bh as f32 / t.h as f32)
                .min(p.scale);
            let (dw, dh) = (
                ((t.w as f32 * s) as i32).max(1),
                ((t.h as f32 * s) as i32).max(1),
            );
            let info = crate::platform::windows::bitmapinfo_header(t.w, t.h);
            SetStretchBltMode(hdc, HALFTONE);
            SetBrushOrgEx(hdc, 0, 0, ptr::null_mut());
            StretchDIBits(
                hdc,
                body.left + (bw - dw) / 2,
                body.top + (bh - dh) / 2,
                dw,
                dh,
                0,
                0,
                t.w,
                t.h,
                t.bgr.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
        // 尺寸標在圖片右下角
        let tag_w = text_width(hdc, &row.preview) + p.px(10);
        let tag = RECT {
            left: body.right - tag_w - p.px(4),
            top: body.bottom - p.px(20),
            right: body.right - p.px(4),
            bottom: body.bottom - p.px(4),
        };
        round_rect(hdc, &tag, p.px(4), BADGE_BG, None);
        line(hdc, &row.preview, &tag, TEXT, DT_CENTER);
        return;
    }
    let mut text_rc = body;
    if let Some(color) = row.color {
        let sw = p.px(12);
        let sy = body.top + (p.line_h - sw) / 2;
        round_rect(
            hdc,
            &RECT {
                left,
                top: sy,
                right: left + sw,
                bottom: sy + sw,
            },
            p.px(3),
            color,
            Some((BADGE_BG, 1)),
        );
    } else if row.kind == Kind::Link {
        SelectObject(hdc, p.font_bold as _);
        line(
            hdc,
            "↗",
            &RECT {
                bottom: body.top + p.line_h,
                ..body
            },
            ACCENT,
            DT_LEFT,
        );
    }
    text_rc.left += p.text_left_offset(row);
    SelectObject(hdc, p.font as _);
    text(
        hdc,
        &row.preview,
        &mut text_rc,
        TEXT,
        DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS,
    );
}

unsafe fn paint(p: &mut Picker, target: HDC) {
    let client = p.client();
    let (w, h) = (client.right, client.bottom);
    let hdc = CreateCompatibleDC(target);
    let bmp = CreateCompatibleBitmap(target, w, h);
    if hdc.is_null() || bmp.is_null() {
        if !hdc.is_null() {
            DeleteDC(hdc);
        }
        if !bmp.is_null() {
            DeleteObject(bmp);
        }
        return;
    }
    let old_bmp = SelectObject(hdc, bmp as _);
    if old_bmp.is_null() {
        DeleteDC(hdc);
        DeleteObject(bmp);
        return;
    }
    let old_font = SelectObject(hdc, p.font as _);
    SetBkMode(hdc, TRANSPARENT as i32);
    fill(hdc, &client, BG);

    paint_header(p, hdc, w);

    // 卡片清單（裁在清單區內）
    let (list_top, list_bottom) = (p.list_top(), p.list_bottom());
    let clip = CreateRectRgn(0, list_top, w, list_bottom);
    SelectClipRgn(hdc, clip);
    if p.results.is_empty() {
        let rc = RECT {
            left: 0,
            top: list_top,
            right: w,
            bottom: list_bottom,
        };
        SelectObject(hdc, p.font as _);
        let msg = if !p.query.is_empty() || p.filter != Filter::All {
            crate::language::tr("沒有符合的紀錄", "No matches")
        } else {
            crate::language::tr("還沒有複製紀錄", "Clipboard history is empty")
        };
        line(hdc, msg, &rc, TEXT_DIM, DT_CENTER);
    }
    let thumbs = THUMBS.with(|t| *t.borrow());
    let mut top = list_top;
    for i in p.scroll..p.results.len() {
        if top >= list_bottom {
            break;
        }
        let row = &p.results[i];
        paint_card(p, hdc, i, row, top, w, thumbs);
        top += p.slot_h(row);
    }
    SelectClipRgn(hdc, ptr::null_mut());
    DeleteObject(clip as _);

    // 底部提示列
    let foot = RECT {
        left: 0,
        top: list_bottom,
        right: w,
        bottom: h,
    };
    fill(
        hdc,
        &RECT {
            bottom: list_bottom + 1,
            ..foot
        },
        CARD_BORDER,
    );
    SelectObject(hdc, p.font_small as _);
    let inner = RECT {
        left: p.px(PAD + 2),
        right: w - p.px(PAD + 2),
        top: list_bottom + 1,
        bottom: h,
    };
    line(
        hdc,
        &crate::localized_format!("共 {} 筆", "Items: {}", p.results.len()),
        &inner,
        TEXT_DIM,
        DT_LEFT,
    );

    BitBlt(target, 0, 0, w, h, hdc, 0, 0, SRCCOPY);
    SelectObject(hdc, old_font);
    SelectObject(hdc, old_bmp);
    DeleteObject(bmp as _);
    DeleteDC(hdc);
}

/// 清單要出現的位置：優先放在文字游標下方，抓不到游標時放在滑鼠旁。
unsafe fn anchor(target: HWND) -> (POINT, i32) {
    let mut info = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..std::mem::zeroed()
    };
    let thread = GetWindowThreadProcessId(target, ptr::null_mut());
    if GetGUIThreadInfo(thread, &mut info) != 0 && !info.hwndCaret.is_null() {
        let mut top = POINT {
            x: info.rcCaret.left,
            y: info.rcCaret.top,
        };
        let mut bottom = POINT {
            x: info.rcCaret.left,
            y: info.rcCaret.bottom,
        };
        ClientToScreen(info.hwndCaret, &mut top);
        ClientToScreen(info.hwndCaret, &mut bottom);
        return (bottom, (bottom.y - top.y).max(1));
    }
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    pt.x += 8;
    pt.y += 8;
    (pt, 16)
}

fn day(t: Option<(u16, u16, u16, u16, u16)>) -> (u16, u16, u16) {
    t.map_or((0, 0, 0), |t| (t.0, t.1, t.2))
}

/// 顯示清單直到按 Esc 或失去焦點；選擇的紀錄當場貼上，清單不關閉。
pub unsafe fn run(thumbs: &mut ThumbCache) {
    let target = GetForegroundWindow();
    {
        let store = lock();
        thumbs.0.retain(|id, _| store.get(*id).is_some());
    }
    let (pt, line_h) = anchor(target);
    let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..std::mem::zeroed()
    };
    if GetMonitorInfoW(monitor, &mut mi) == 0 {
        log::error!("GetMonitorInfo: {}", GetLastError());
        return;
    }
    let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
    if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) < 0 || dpi_x == 0 {
        dpi_x = 96;
    }
    let scale = dpi_x as f32 / 96.0;

    let hinstance = GetModuleHandleW(ptr::null());
    let class_name = wide("CaptureClipboardPicker");
    let wc = WNDCLASSW {
        style: CS_DROPSHADOW,
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinstance,
        lpszClassName: class_name.as_ptr(),
        ..std::mem::zeroed()
    };
    RegisterClassW(&wc);

    let font_name = wide("Microsoft JhengHei UI");
    let make_font = |size: i32, weight: i32| {
        CreateFontW(
            -((size as f32 * scale).round() as i32),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            1,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            font_name.as_ptr(),
        )
    };
    let font = make_font(14, 400);
    let measure_dc = CreateCompatibleDC(ptr::null_mut());
    if font.is_null() || measure_dc.is_null() || SelectObject(measure_dc, font).is_null() {
        if !measure_dc.is_null() {
            DeleteDC(measure_dc);
        }
        if !font.is_null() {
            DeleteObject(font);
        }
        log::error!("Cannot allocate picker font or DC");
        return;
    }
    let mut tm: TEXTMETRICW = std::mem::zeroed();
    GetTextMetricsW(measure_dc, &mut tm);
    let now = now_secs();
    let mut picker = Picker {
        hwnd: ptr::null_mut(),
        target,
        scale,
        query: String::new(),
        filter: Filter::All,
        results: Vec::new(),
        selected: 0,
        scroll: 0,
        pressed: None,
        last_mouse: (-1, -1),
        swallowed: [false; 256],
        done: false,
        font,
        font_small: make_font(12, 400),
        font_bold: make_font(14, 700),
        measure_dc,
        line_h: tm.tmHeight.max(1),
        tab_rects: [RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        }; 4],
        today: day(local_time(now)),
        yesterday: day(local_time(now.saturating_sub(86_400))),
    };
    picker.refresh_results();

    // 高度依開啟時的紀錄決定，打字搜尋或切換分類時不跳動。
    let max_list = picker.px(LIST_MAX_H);
    let mut list_h = picker.px(CARD_GAP);
    for row in &picker.results {
        if list_h >= max_list {
            break;
        }
        list_h += picker.slot_h(row);
    }
    let list_h = list_h.clamp(picker.px(150), max_list);
    let (w, h) = (
        picker.px(WIDTH),
        picker.px(HEADER_H) + list_h + picker.px(FOOTER_H),
    );
    let (x, y) = popup_position(mi.rcWork, pt, w, h, line_h, picker.px(4));
    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class_name.as_ptr(),
        ptr::null(),
        WS_POPUP,
        x,
        y,
        w,
        h,
        ptr::null_mut(),
        ptr::null_mut(),
        hinstance,
        ptr::null(),
    );
    let fonts = [picker.font, picker.font_small, picker.font_bold];
    let cleanup = |dc: HDC| {
        DeleteDC(dc);
        for f in fonts {
            DeleteObject(f as _);
        }
    };
    if hwnd.is_null() {
        cleanup(measure_dc);
        return;
    }
    picker.hwnd = hwnd;
    // Windows 11 圓角與細邊框；舊系統忽略。
    let corner: u32 = 2;
    DwmSetWindowAttribute(hwnd, 33, (&corner as *const u32).cast(), 4);
    let border: u32 = WINDOW_BORDER;
    DwmSetWindowAttribute(hwnd, 34, (&border as *const u32).cast(), 4);

    PICKER.with(|p| *p.borrow_mut() = Some(picker));
    THUMBS.with(|t| *t.borrow_mut() = Some(thumbs as *mut ThumbCache));

    let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), hinstance, 0);
    let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), hinstance, 0);
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    UpdateWindow(hwnd);
    SetTimer(hwnd, TIMER_ID, 150, None);

    let mut msg: MSG = std::mem::zeroed();
    loop {
        if with_picker(|p| p.done).unwrap_or(true) {
            break;
        }
        if GetMessageW(&mut msg, ptr::null_mut(), 0, 0) <= 0 {
            break;
        }
        if msg.message == super::WM_TOGGLE_PICKER || msg.message == super::WM_DISMISS_PICKER {
            with_picker(|p| p.finish());
            continue;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    if !kb.is_null() {
        UnhookWindowsHookEx(kb);
    }
    if !mouse.is_null() {
        UnhookWindowsHookEx(mouse);
    }
    KillTimer(hwnd, TIMER_ID);
    DestroyWindow(hwnd);
    THUMBS.with(|t| *t.borrow_mut() = None);
    PICKER.with(|p| p.borrow_mut().take());
    cleanup(measure_dc);
}

fn popup_position(work: RECT, pt: POINT, w: i32, h: i32, line_h: i32, gap: i32) -> (i32, i32) {
    let x = pt.x.clamp(work.left, (work.right - w).max(work.left));
    let y = if pt.y + gap + h > work.bottom {
        pt.y - line_h - h - gap
    } else {
        pt.y + gap
    };
    (x, y.clamp(work.top, (work.bottom - h).max(work.top)))
}

#[cfg(test)]
mod placement_tests {
    use super::*;
    include!("../../tests/1_tests/clip_history.picker.placement_tests.rs");
}
