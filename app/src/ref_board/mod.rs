mod canvas;
mod input;
mod item;
mod render;
mod storage;

use std::ptr;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Once;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use canvas::Canvas;
use input::Interaction;
use item::BoardItem;

use crate::platform::windows::{create_dib_uninit, wide};

// ── constants ───────────────────────────────────

const BOARD_CLASS: &str = "CaptureRefBoard";
const BOARD_TITLE: &str = "Capture Board";
const DEFAULT_W: i32 = 960;
const DEFAULT_H: i32 = 640;

pub(super) const TITLE_BAR_H: i32 = 36;
const TITLE_BG: u32 = 0x00282828;
const TITLE_ICON_COLOR: u32 = 0x00CCCCCC;
const BUTTON_W: i32 = 48;
const CLOSE_HOVER_BG: u32 = 0x002020E0;

const HANDLE_SIZE: i32 = 8;

#[derive(Clone, Copy, PartialEq)]
enum HandlePos {
    TL,
    T,
    TR,
    R,
    BR,
    B,
    BL,
    L,
}

fn handle_positions(x: i32, y: i32, w: i32, h: i32) -> [(i32, i32, HandlePos); 8] {
    let half = HANDLE_SIZE / 2;
    [
        (x - half, y - half, HandlePos::TL),
        (x + w / 2 - half, y - half, HandlePos::T),
        (x + w - half, y - half, HandlePos::TR),
        (x + w - half, y + h / 2 - half, HandlePos::R),
        (x + w - half, y + h - half, HandlePos::BR),
        (x + w / 2 - half, y + h - half, HandlePos::B),
        (x - half, y + h - half, HandlePos::BL),
        (x - half, y + h / 2 - half, HandlePos::L),
    ]
}

// ── global singleton ────────────────────────────

static BOARD_HWND: AtomicIsize = AtomicIsize::new(0);
static REG_BOARD: Once = Once::new();

/// Open or focus the board window. If `img` is
/// provided, add it to the board.
pub fn open_board(img: Option<&image::RgbaImage>) {
    unsafe {
        let existing = BOARD_HWND.load(Ordering::Relaxed) as HWND;
        if existing != 0 as HWND && IsWindow(existing) != 0 {
            // Board already open — add image and
            // focus it
            if let Some(img) = img {
                add_image_to_board(existing, img);
            }
            if IsIconic(existing) != 0 {
                ShowWindow(existing, SW_RESTORE);
            }
            SetForegroundWindow(existing);
            return;
        }

        create_board_window(img);
    }
}

// ── board state ─────────────────────────────────

struct BoardState {
    store: storage::Store,
    canvas: Canvas,
    // 儲存順序即圖層順序，後加入的圖片在最上層。
    items: Vec<BoardItem>,
    selected: Option<u64>,
    interaction: Interaction,
    dirty: bool,
    // Compose buffer
    hdc_compose: HDC,
    hbmp_compose: HBITMAP,
    compose_w: i32,
    compose_h: i32,
    // Title bar
    hover: i32,
}

impl BoardState {
    unsafe fn new(
        w: i32,
        h: i32,
        store: storage::Store,
        canvas: Canvas,
        items: Vec<BoardItem>,
    ) -> Self {
        let (hdc, hbmp, _) = create_dib_uninit(w, h);
        Self {
            store,
            canvas,
            items,
            selected: None,
            interaction: Interaction::None,
            dirty: true,
            hdc_compose: hdc,
            hbmp_compose: hbmp,
            compose_w: w,
            compose_h: h,
            hover: 0,
        }
    }

    /// Rebuild compose buffer on window resize.
    unsafe fn resize_compose(&mut self, w: i32, h: i32) {
        if w == self.compose_w && h == self.compose_h {
            return;
        }
        if w <= 0 || h <= 0 {
            return;
        }
        let (hdc, hbmp, bits) = create_dib_uninit(w, h);
        if bits.is_null() {
            log::warn!("Board resize allocation failed");
            return;
        }
        DeleteDC(self.hdc_compose);
        DeleteObject(self.hbmp_compose as _);
        self.hdc_compose = hdc;
        self.hbmp_compose = hbmp;
        self.compose_w = w;
        self.compose_h = h;
        self.dirty = true;
    }
}

impl Drop for BoardState {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.hdc_compose);
            DeleteObject(self.hbmp_compose as _);
        }
    }
}

// ── window creation ─────────────────────────────

unsafe fn create_board_window(img: Option<&image::RgbaImage>) {
    let Some(dir) = dirs::config_dir() else {
        report_error(
            ptr::null_mut(),
            crate::language::tr("無法找到使用者資料夾", "User folder not found"),
        );
        return;
    };
    create_board_in(dir.join("Nyavette").join("Capture").join("board"), img);
}

unsafe fn create_board_in(dir: std::path::PathBuf, img: Option<&image::RgbaImage>) {
    let class_name = wide(BOARD_CLASS);
    let hi = 0 as HINSTANCE;

    REG_BOARD.call_once(|| {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(board_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: std::mem::size_of::<*mut BoardState>() as i32,
            hInstance: hi,
            hIcon: 0 as HICON,
            hCursor: LoadCursorW(0 as HINSTANCE, IDC_ARROW),
            hbrBackground: 0 as HBRUSH,
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: 0 as HICON,
        };
        RegisterClassExW(&wc);
    });

    let (store, canvas, items) = match storage::Store::open(dir) {
        Ok(data) => data,
        Err(e) => {
            report_error(
                ptr::null_mut(),
                &crate::localized_format!(
                    "無法還原畫布，原有存檔已保留。\n{e}",
                    "Could not restore the board. Your saved copy is safe.\n{e}"
                ),
            );
            return;
        }
    };
    let window = store.window;
    let state = Box::new(BoardState::new(DEFAULT_W, DEFAULT_H, store, canvas, items));
    let state_ptr = Box::into_raw(state);

    let style =
        WS_POPUP | WS_CLIPCHILDREN | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
    let ex_style = WS_EX_APPWINDOW
        | if window.is_none_or(|w| w.topmost) {
            WS_EX_TOPMOST
        } else {
            0
        };
    let hwnd = CreateWindowExW(
        ex_style,
        class_name.as_ptr(),
        wide(BOARD_TITLE).as_ptr(),
        style,
        // Center on screen
        (GetSystemMetrics(SM_CXSCREEN) - DEFAULT_W) / 2,
        (GetSystemMetrics(SM_CYSCREEN) - DEFAULT_H) / 2,
        DEFAULT_W,
        DEFAULT_H,
        0 as HWND,
        0 as HMENU,
        hi,
        ptr::null(),
    );

    if hwnd.is_null() {
        drop(Box::from_raw(state_ptr));
        return;
    }
    SetWindowLongPtrW(hwnd, 0, state_ptr as isize);
    // WINDOWPLACEMENT uses workspace coordinates and adjusts offscreen windows
    // when a monitor has been removed. Never open minimized.
    let restored = window.is_some_and(|saved| {
        let [left, top, right, bottom] = saved.normal;
        if right <= left || bottom <= top {
            return false;
        }
        let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
        placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        placement.showCmd = if saved.maximized {
            SW_SHOWMAXIMIZED
        } else {
            SW_SHOWNORMAL
        } as u32;
        placement.rcNormalPosition = RECT {
            left,
            top,
            right,
            bottom,
        };
        SetWindowPlacement(hwnd, &placement) != 0
    });
    if !restored {
        ShowWindow(hwnd, SW_SHOWNORMAL);
    }
    if let Some(img) = img {
        add_image_to_board(hwnd, img);
    }
    BOARD_HWND.store(hwnd as isize, Ordering::Relaxed);

    windows_sys::Win32::UI::Shell::DragAcceptFiles(hwnd, 1);

    InvalidateRect(hwnd, ptr::null(), 0);
    UpdateWindow(hwnd);
}

/// Canvas center of the current viewport.
unsafe fn viewport_center(hwnd: HWND, canvas: &Canvas) -> (f64, f64) {
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let sx = (rc.right / 2) as f64;
    let sy = (rc.bottom / 2) as f64;
    canvas.screen_to_canvas(sx, sy)
}

/// Add an image to an existing board window.
unsafe fn add_image_to_board(hwnd: HWND, img: &image::RgbaImage) {
    let sp = GetWindowLongPtrW(hwnd, 0) as *mut BoardState;
    if sp.is_null() {
        return;
    }
    let st = &mut *sp;

    let (cx, cy) = viewport_center(hwnd, &st.canvas);
    let img_w = img.width() as f64;
    let img_h = img.height() as f64;

    let item = BoardItem::from_rgba(img, cx - img_w / 2.0, cy - img_h / 2.0);
    if item.bits.is_null() {
        log::warn!("Board allocation failed");
        return;
    }
    let id = item.id;
    st.items.push(item);
    schedule_save(hwnd);
    st.selected = Some(id);
    st.dirty = true;
    InvalidateRect(hwnd, ptr::null(), 0);
}

// ── drag-and-drop ───────────────────────────────

const SUPPORTED_EXTS: &[&str] = &["png", "jpg", "jpeg", "bmp", "webp"];

unsafe fn handle_drop_files(
    hwnd: HWND,
    st: &mut BoardState,
    hdrop: windows_sys::Win32::UI::Shell::HDROP,
) {
    use windows_sys::Win32::UI::Shell::*;

    let count = DragQueryFileW(hdrop, 0xFFFFFFFF, ptr::null_mut(), 0);

    let (base_cx, base_cy) = viewport_center(hwnd, &st.canvas);

    let mut offset = 0.0_f64;

    for i in 0..count {
        let len = DragQueryFileW(hdrop, i, ptr::null_mut(), 0);
        if len == 0 {
            continue;
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        DragQueryFileW(hdrop, i, buf.as_mut_ptr(), buf.len() as u32);
        let path = String::from_utf16_lossy(&buf[..len as usize]);

        let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if !SUPPORTED_EXTS.contains(&ext.as_str()) {
            continue;
        }

        let img = match image::open(&path) {
            Ok(img) => img.to_rgba8(),
            Err(_) => continue,
        };

        let img_w = img.width() as f64;
        let img_h = img.height() as f64;
        let cx = base_cx - img_w / 2.0 + offset;
        let cy = base_cy - img_h / 2.0 + offset;

        let item = BoardItem::from_rgba(&img, cx, cy);
        if item.bits.is_null() {
            log::warn!("Board allocation failed");
            continue;
        }
        st.items.push(item);

        offset += 30.0;
    }
    st.dirty = true;
}

// ── auto-arrange ────────────────────────────────

const ARRANGE_GAP: f64 = 20.0;

unsafe fn arrange_items(hwnd: HWND, st: &mut BoardState) {
    if st.items.is_empty() {
        return;
    }

    let max_w = st.items.iter().map(|i| i.width).fold(0.0_f64, f64::max);
    let row_width = max_w * 3.0 + ARRANGE_GAP * 2.0;

    let mut cx = 0.0_f64;
    let mut cy = 0.0_f64;
    let mut row_h = 0.0_f64;

    for item in &mut st.items {
        if cx > 0.0 && cx + item.width > row_width {
            cx = 0.0;
            cy += row_h + ARRANGE_GAP;
            row_h = 0.0;
        }
        item.x = cx;
        item.y = cy;
        cx += item.width + ARRANGE_GAP;
        if item.height > row_h {
            row_h = item.height;
        }
    }

    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let total_w = st
        .items
        .iter()
        .map(|i| i.x + i.width)
        .fold(0.0_f64, f64::max);
    let total_h = st
        .items
        .iter()
        .map(|i| i.y + i.height)
        .fold(0.0_f64, f64::max);
    let title_h = TITLE_BAR_H as f64;
    st.canvas.fit_bounds(
        0.0,
        0.0,
        total_w,
        total_h,
        rc.right as f64,
        rc.bottom as f64 - title_h,
        20.0,
    );
    st.canvas.offset_y += title_h;
    st.dirty = true;
}

// ── title bar drawing ───────────────────────────

const CLOSE: i32 = 1;
const MAXIMIZE: i32 = 2;
const MINIMIZE: i32 = 3;
const PIN: i32 = 4;
const ARRANGE: i32 = 5;
fn button(x: i32, y: i32, w: i32) -> i32 {
    if !(0..TITLE_BAR_H).contains(&y) || !(0..w).contains(&x) {
        return 0;
    }
    if x < BUTTON_W {
        ARRANGE
    } else if x >= w - 4 * BUTTON_W {
        1 + (w - 1 - x) / BUTTON_W
    } else {
        0
    }
}
fn hit(x: i32, y: i32, w: i32, h: i32, max: bool) -> u32 {
    if !max {
        match (x < 6, x >= w - 6, y < 6, y >= h - 6) {
            (true, _, true, _) => return HTTOPLEFT,
            (_, true, true, _) => return HTTOPRIGHT,
            (true, _, _, true) => return HTBOTTOMLEFT,
            (_, true, _, true) => return HTBOTTOMRIGHT,
            (true, ..) => return HTLEFT,
            (_, true, ..) => return HTRIGHT,
            (_, _, true, _) => return HTTOP,
            (_, _, _, true) => return HTBOTTOM,
            _ => {}
        }
    }
    if y < TITLE_BAR_H && button(x, y, w) == 0 {
        HTCAPTION
    } else {
        HTCLIENT
    }
}
unsafe fn pinned(hwnd: HWND) -> bool {
    GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
}
unsafe fn draw_title_bar(hwnd: HWND, hdc: HDC, w: i32, st: &BoardState) {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: TITLE_BAR_H,
    };
    let bg = CreateSolidBrush(TITLE_BG);
    FillRect(hdc, &r, bg);
    DeleteObject(bg as _);
    let is_pinned = pinned(hwnd);
    let maximized = IsZoomed(hwnd) != 0;
    for id in 1..=ARRANGE {
        r.left = match id {
            ARRANGE => 0,
            _ => w - id * BUTTON_W,
        };
        r.right = r.left + BUTTON_W;
        if st.hover == id {
            let br = CreateSolidBrush(if id == CLOSE {
                CLOSE_HOVER_BG
            } else {
                0x454545
            });
            FillRect(hdc, &r, br);
            DeleteObject(br as _);
        }
        let color = match id {
            PIN if is_pinned => 0x00ffca77,
            _ => TITLE_ICON_COLOR,
        };
        draw_icon(
            hdc,
            id,
            r.left + BUTTON_W / 2,
            TITLE_BAR_H / 2,
            color,
            maximized,
        );
    }
}
unsafe fn draw_icon(hdc: HDC, id: i32, x: i32, y: i32, color: u32, maximized: bool) {
    let pen = CreatePen(PS_SOLID, 1, color);
    let old = SelectObject(hdc, pen as _);
    let brush = SelectObject(hdc, GetStockObject(NULL_BRUSH) as _);
    let line = |a, b, c, d| {
        MoveToEx(hdc, x + a, y + b, ptr::null_mut());
        LineTo(hdc, x + c, y + d);
    };
    let rect = |a, b, c, d| {
        Rectangle(hdc, x + a, y + b, x + c, y + d);
    };
    match id {
        ARRANGE => {
            for left in [-8, 1] {
                for top in [-8, 1] {
                    rect(left, top, left + 7, top + 7);
                }
            }
        }
        PIN => {
            line(-5, -7, 6, -7);
            for d in [-1, 1] {
                line(d * 4, -7, d * 3, 0);
                line(d * 3, 0, d * 6, 3);
            }
            line(-6, 3, 7, 3);
            line(0, 3, 0, 9);
        }
        MINIMIZE => line(-6, 0, 7, 0),
        MAXIMIZE if maximized => {
            rect(-6, -3, 4, 7);
            line(-3, -4, -3, -6);
            line(-3, -6, 6, -6);
            line(6, -6, 6, 4);
            line(6, 3, 3, 3);
        }
        MAXIMIZE => rect(-6, -6, 7, 7),
        CLOSE => {
            line(-5, -5, 6, 6);
            line(-5, 5, 6, -6);
        }
        _ => {}
    }
    SelectObject(hdc, brush);
    SelectObject(hdc, old);
    DeleteObject(pen as _);
}
const SAVE_TIMER: usize = 1;
unsafe fn schedule_save(hwnd: HWND) {
    InvalidateRect(hwnd, ptr::null(), 0);
    SetTimer(hwnd, SAVE_TIMER, 350, None);
}
unsafe fn report_error(hwnd: HWND, message: &str) {
    MessageBoxW(
        hwnd,
        wide(message).as_ptr(),
        wide("Capture Board").as_ptr(),
        MB_OK | MB_ICONERROR,
    );
}
unsafe fn save(hwnd: HWND, st: &mut BoardState) -> bool {
    KillTimer(hwnd, SAVE_TIMER);
    let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
    placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
    if GetWindowPlacement(hwnd, &mut placement) != 0 {
        let r = placement.rcNormalPosition;
        st.store.window = Some(storage::WindowState {
            normal: [r.left, r.top, r.right, r.bottom],
            maximized: IsZoomed(hwnd) != 0
                || (IsIconic(hwnd) != 0 && placement.flags & WPF_RESTORETOMAXIMIZED != 0),
            topmost: pinned(hwnd),
        });
    }
    if let Err(e) = st.store.save(&st.canvas, &mut st.items) {
        report_error(
            hwnd,
            &crate::localized_format!("畫布未能自動儲存，請排除問題後再次關閉視窗以重試。\n{e}", "Could not save the board. Fix the problem and close the window again to retry.\n{e}"),
        );
        return false;
    }
    true
}
pub fn save_before_exit() -> bool {
    unsafe {
        let hwnd = BOARD_HWND.load(Ordering::Relaxed) as HWND;
        if hwnd.is_null() {
            return true;
        }
        let sp = GetWindowLongPtrW(hwnd, 0) as *mut BoardState;
        sp.is_null() || save(hwnd, &mut *sp)
    }
}

// ── wndproc ─────────────────────────────────────

unsafe extern "system" fn board_wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Keep Windows from drawing the native frame over the custom title bar.
    match msg {
        WM_NCLBUTTONDBLCLK if wp == HTCAPTION as usize => {
            ShowWindow(
                hwnd,
                if IsZoomed(hwnd) != 0 {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                },
            );
            return 0;
        }
        WM_NCPAINT => return 0,
        WM_NCACTIVATE => return DefWindowProcW(hwnd, msg, wp, -1),
        _ => {}
    }
    if msg == WM_NCCALCSIZE {
        // The first RECT is the proposed client area for both forms of WM_NCCALCSIZE.
        if IsZoomed(hwnd) != 0 {
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
                *(lp as *mut RECT) = mi.rcWork;
            }
        }
        return 0;
    }
    if msg == WM_NCHITTEST {
        let mut pt = POINT {
            x: lp as i16 as i32,
            y: (lp >> 16) as i16 as i32,
        };
        ScreenToClient(hwnd, &mut pt);
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut r);
        return hit(pt.x, pt.y, r.right, r.bottom, IsZoomed(hwnd) != 0) as LRESULT;
    }
    if msg == WM_GETMINMAXINFO {
        let limits = &mut *(lp as *mut MINMAXINFO);
        limits.ptMinTrackSize = POINT { x: 320, y: 160 };
        return 0;
    }
    let sp = GetWindowLongPtrW(hwnd, 0) as *mut BoardState;
    if sp.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let st = &mut *sp;

    match msg {
        WM_SETCURSOR => {
            let ht = (lp & 0xFFFF) as u16;
            if ht == HTCLIENT as u16 {
                let mut pt: POINT = std::mem::zeroed();
                GetCursorPos(&mut pt);
                ScreenToClient(hwnd, &mut pt);
                if let Some(cur) = input::cursor_for_handle(st, pt.x, pt.y) {
                    SetCursor(LoadCursorW(0 as HINSTANCE, cur));
                    return 1;
                }
            }
        }

        WM_DROPFILES => {
            let hdrop = wp as windows_sys::Win32::UI::Shell::HDROP;
            handle_drop_files(hwnd, st, hdrop);
            schedule_save(hwnd);
            windows_sys::Win32::UI::Shell::DragFinish(hdrop);
            if st.dirty {
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            return 0;
        }

        WM_TIMER if wp == SAVE_TIMER => {
            save(hwnd, st);
            return 0;
        }
        WM_QUERYENDSESSION => return save(hwnd, st) as LRESULT,
        WM_CLOSE => {
            if save(hwnd, st) {
                DestroyWindow(hwnd);
            }
            return 0;
        }
        WM_PAINT => {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let w = rc.right;
            let h = rc.bottom;

            st.resize_compose(w, h);

            // Draw canvas area (below title bar)
            render::draw_background(st.hdc_compose, w, h, &st.canvas);
            render::draw_items(st.hdc_compose, w, h, &st.canvas, &st.items, st.selected);
            draw_title_bar(hwnd, st.hdc_compose, w, st);

            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            BitBlt(hdc, 0, 0, w, h, st.hdc_compose, 0, 0, SRCCOPY);
            EndPaint(hwnd, &ps);

            st.dirty = false;
            return 0;
        }

        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let x = (lp & 0xFFFF) as i16 as i32;
            let y = ((lp >> 16) & 0xFFFF) as i16 as i32;

            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            match button(x, y, rc.right) {
                ARRANGE => {
                    arrange_items(hwnd, st);
                    schedule_save(hwnd);
                    return 0;
                }
                PIN => {
                    SetWindowPos(
                        hwnd,
                        if pinned(hwnd) {
                            HWND_NOTOPMOST
                        } else {
                            HWND_TOPMOST
                        },
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    schedule_save(hwnd);
                    return 0;
                }
                MINIMIZE => {
                    ShowWindow(hwnd, SW_MINIMIZE);
                    return 0;
                }
                MAXIMIZE => {
                    ShowWindow(
                        hwnd,
                        if IsZoomed(hwnd) != 0 {
                            SW_RESTORE
                        } else {
                            SW_MAXIMIZE
                        },
                    );
                    return 0;
                }
                CLOSE => {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    return 0;
                }
                _ => {}
            }
            SetCapture(hwnd);
            input::handle_lbutton_down(st, x, y);
            if st.dirty {
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            return 0;
        }

        WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => {
            let x = (lp & 0xFFFF) as i16 as i32;
            let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
            SetCapture(hwnd);
            input::handle_mbutton_down(st, x, y);
            return 0;
        }

        0x02A3 => {
            // WM_MOUSELEAVE
            st.hover = 0;
            InvalidateRect(hwnd, ptr::null(), 0);
            return 0;
        }
        WM_MOUSEMOVE => {
            let x = (lp & 0xFFFF) as i16 as i32;
            let y = ((lp >> 16) & 0xFFFF) as i16 as i32;

            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let hover = button(x, y, rc.right);
            if hover != st.hover {
                if hover != 0 {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut track);
                }
                st.hover = hover;
                st.dirty = true;
            }

            input::handle_mouse_move(st, x, y, hwnd);
            if st.dirty {
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            return 0;
        }

        WM_LBUTTONUP | WM_MBUTTONUP => {
            ReleaseCapture();
            input::handle_button_up(st);
            schedule_save(hwnd);
            return 0;
        }

        WM_MOUSEWHEEL => {
            let delta = ((wp >> 16) & 0xFFFF) as i16;
            // Wheel coords are screen-relative
            let sx = (lp & 0xFFFF) as i16 as i32;
            let sy = ((lp >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT { x: sx, y: sy };
            ScreenToClient(hwnd, &mut pt);
            input::handle_mousewheel(st, pt.x, pt.y, delta);
            schedule_save(hwnd);
            if st.dirty {
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            return 0;
        }

        WM_KEYDOWN => {
            let vk = wp as u32;
            match vk {
                k if k == VK_ESCAPE as u32 => {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
                k if k == VK_DELETE as u32 => {
                    if let Some(sel) = st.selected {
                        if let Some(idx) = st.items.iter().position(|i| i.id == sel) {
                            st.items.remove(idx);
                            schedule_save(hwnd);
                            st.selected = None;
                            st.dirty = true;
                            InvalidateRect(hwnd, ptr::null(), 0);
                        }
                    }
                }
                _ => {}
            }
            return 0;
        }

        WM_EXITSIZEMOVE => {
            schedule_save(hwnd);
            return 0;
        }
        WM_SIZE => {
            if wp == SIZE_MINIMIZED as usize {
                return 0;
            }
            let w = (lp & 0xFFFF) as i32;
            let h = ((lp >> 16) & 0xFFFF) as i32;
            if w > 0 && h > 0 {
                schedule_save(hwnd);
                st.resize_compose(w, h);
                st.dirty = true;
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            return 0;
        }

        WM_DESTROY => {
            let _ = Box::from_raw(sp);
            SetWindowLongPtrW(hwnd, 0, 0);
            BOARD_HWND.store(0, Ordering::Relaxed);
            return 0;
        }

        _ => {}
    }

    DefWindowProcW(hwnd, msg, wp, lp)
}

// Open a standalone board without registering the main app's global hotkeys again.
pub fn open_files(paths: impl Iterator<Item = std::ffi::OsString>) {
    unsafe {
        open_board(None);
        let hwnd = BOARD_HWND.load(Ordering::Relaxed) as HWND;
        let Some(st) = (GetWindowLongPtrW(hwnd, 0) as *mut BoardState).as_mut() else {
            return;
        };
        let original_len = st.items.len();
        let mut y = st
            .items
            .iter()
            .map(|item| item.y + item.height + ARRANGE_GAP)
            .fold(0.0, f64::max);
        let mut width = 0.0_f64;
        for path in paths {
            if let Ok(img) = image::open(path) {
                let item = BoardItem::from_rgba(&img.to_rgba8(), 0.0, y);
                width = width.max(item.width);
                y += item.height + ARRANGE_GAP;
                st.items.push(item);
            }
        }
        if st.items.len() > original_len {
            if original_len == 0 {
                st.canvas.fit_bounds(
                    0.0,
                    0.0,
                    width,
                    y - ARRANGE_GAP,
                    DEFAULT_W as f64,
                    (DEFAULT_H - TITLE_BAR_H) as f64,
                    20.0,
                );
                st.canvas.offset_y += TITLE_BAR_H as f64;
            }
            save(hwnd, st);
            InvalidateRect(hwnd, ptr::null(), 0);
        }
        while IsWindow(hwnd) != 0 && !crate::pump_messages(u32::MAX) {}
    }
}
#[cfg(test)]
mod frame_tests {
    use super::*;
    include!("../../tests/1_tests/ref_board.frame_tests.rs");
}

#[cfg(test)]
mod board_session_tests {
    use super::*;
    fn xy(x: i32, y: i32) -> isize {
        ((y as u16 as isize) << 16) | x as u16 as isize
    }
    unsafe fn ctrl(hwnd: HWND, key: char) {
        let mut keys = [0u8; 256];
        assert_ne!(GetKeyboardState(keys.as_mut_ptr()), 0);
        let mut down = keys;
        down[VK_CONTROL as usize] = 128;
        SetKeyboardState(down.as_ptr());
        SendMessageW(hwnd, WM_KEYDOWN, key as usize, 0);
        SetKeyboardState(keys.as_ptr());
    }
    include!("../../tests/7_tests/ref_board.board_session_tests.rs");
}
