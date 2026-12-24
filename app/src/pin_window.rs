mod model;

use std::ptr;
use std::sync::{Mutex, Once};

use image::RgbaImage;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::capture::swap_rb_inplace;
use crate::platform::windows::{create_dib_uninit, wide};
use model::PinModel;

// ── border ──────────────────────────────────────
const BORDER_W: i32 = 3;
const BORDER_COLOR: u32 = 0x00FF8C37; // BGR orange

// ── zoom ────────────────────────────────────────
const ZOOM_TIMER_ID: usize = 1;
const ZOOM_TIMER_MS: u32 = 3000;

/// 指向一張釘選圖；視窗已關閉時所有操作自動略過。
#[derive(Clone, Copy)]
pub struct PinHandle(isize);

/// 右鍵按下後待處理的編輯請求，由訊息迴圈取走。
static EDIT_REQUEST: Mutex<Option<PinHandle>> = Mutex::new(None);

pub fn take_edit_request() -> Option<PinHandle> {
    EDIT_REQUEST.lock().ok()?.take()
}

/// 編輯時按 ✗：關閉該釘選圖。
pub fn close_pin(pin: PinHandle) {
    unsafe {
        if let Some((hwnd, _)) = pin_state(pin) {
            DestroyWindow(hwnd);
        }
    }
}

/// 編輯畫面已蓋在釘選圖上（像素相同）時隱藏真正的釘選圖，拖曳移動時才不會留下原圖。
pub fn hide(pin: PinHandle) {
    unsafe {
        if let Some((hwnd, _)) = pin_state(pin) {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
}

/// 編輯結束後重新顯示釘選圖（不搶焦點）。
pub fn show_after_edit(pin: PinHandle) {
    unsafe {
        if let Some((hwnd, _)) = pin_state(pin) {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

/// 套用編輯結果：換上新圖片，並套用編輯時拖曳的位移。
pub fn apply_edit(pin: PinHandle, img: &RgbaImage, offset: (i32, i32)) {
    replace_image(pin, img);
    move_by(pin, offset);
}

fn move_by(pin: PinHandle, (dx, dy): (i32, i32)) {
    if dx == 0 && dy == 0 {
        return;
    }
    unsafe {
        let Some((hwnd, _)) = pin_state(pin) else {
            return;
        };
        let mut wr: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut wr);
        SetWindowPos(
            hwnd,
            0 as HWND,
            wr.left + dx,
            wr.top + dy,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER,
        );
    }
}

unsafe fn pin_state(pin: PinHandle) -> Option<(HWND, &'static mut PinState)> {
    let hwnd = pin.0 as HWND;
    if IsWindow(hwnd) == 0 {
        return None;
    }
    let sp = GetWindowLongPtrW(hwnd, 0) as *mut PinState;
    (!sp.is_null()).then(|| (hwnd, &mut *sp))
}

/// 編輯前準備：縮放還原為 100%、整張移進主螢幕內並立即重繪。
/// 回傳釘選圖內容在螢幕上的位置（不含外框）：x, y, 寬, 高。
pub fn prepare_edit(pin: PinHandle) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let (hwnd, st) = pin_state(pin)?;
        st.model.scale = 1.0;
        st.model.show_pct = false;
        KillTimer(hwnd, ZOOM_TIMER_ID);
        let (w, h) = (st.model.width, st.model.height);
        let mut wr: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut wr);
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let x = (wr.left + BORDER_W).min(sw - w).max(0);
        let y = (wr.top + BORDER_W).min(sh - h).max(0);
        SetWindowPos(
            hwnd,
            0 as HWND,
            x - BORDER_W,
            y - BORDER_W,
            w + BORDER_W * 2,
            h + BORDER_W * 2,
            SWP_NOZORDER,
        );
        InvalidateRect(hwnd, ptr::null(), 0);
        UpdateWindow(hwnd);
        Some((x, y, w, h))
    }
}

/// 把編輯結果寫回釘選圖（尺寸可能因裁切至螢幕內而改變）。
fn replace_image(pin: PinHandle, img: &RgbaImage) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    if w == 0 || h == 0 {
        return;
    }
    unsafe {
        let Some((hwnd, st)) = pin_state(pin) else {
            return;
        };
        let (hdc_mem, hbmp, bits) = create_dib_uninit(w, h);
        if bits.is_null() {
            DeleteDC(hdc_mem);
            DeleteObject(hbmp as _);
            return;
        }
        copy_image_into_dib(img, bits);
        DeleteDC(st.hdc_mem);
        DeleteObject(st.hbmp as _);
        st.hdc_mem = hdc_mem;
        st.hbmp = hbmp;
        st.model = PinModel::new(w, h);
        SetWindowPos(
            hwnd,
            0 as HWND,
            0,
            0,
            w + BORDER_W * 2,
            h + BORDER_W * 2,
            SWP_NOMOVE | SWP_NOZORDER,
        );
        InvalidateRect(hwnd, ptr::null(), 0);
    }
}

struct PinState {
    hdc_mem: HDC,
    hbmp: HBITMAP,
    border_brush: HBRUSH,
    model: PinModel,
}

impl Drop for PinState {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.hdc_mem);
            DeleteObject(self.hbmp as _);
            DeleteObject(self.border_brush as _);
        }
    }
}

static REG_PIN: Once = Once::new();

// ── spawn ───────────────────────────────────────

pub fn spawn_pin_window(img: &RgbaImage, screen_x: i32, screen_y: i32) {
    let w = img.width() as i32;
    let h = img.height() as i32;
    if w == 0 || h == 0 {
        return;
    }

    unsafe {
        let class_name = wide("CapturePin");
        let hi = 0 as HINSTANCE;

        REG_PIN.call_once(|| {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(pin_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: std::mem::size_of::<*mut PinState>() as i32,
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

        let (hdc_mem, hbmp, bits) = create_dib_uninit(w, h);

        if !bits.is_null() {
            copy_image_into_dib(img, bits);
        }

        let state = Box::new(PinState {
            hdc_mem,
            hbmp,
            border_brush: CreateSolidBrush(BORDER_COLOR),
            model: PinModel::new(w, h),
        });
        let state_ptr = Box::into_raw(state);

        let win_w = w + BORDER_W * 2;
        let win_h = h + BORDER_W * 2;
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            wide("Capture Pin").as_ptr(),
            WS_POPUP | WS_VISIBLE,
            screen_x - BORDER_W,
            screen_y - BORDER_W,
            win_w,
            win_h,
            0 as HWND,
            0 as HMENU,
            hi,
            ptr::null(),
        );

        SetWindowLongPtrW(hwnd, 0, state_ptr as isize);
        InvalidateRect(hwnd, ptr::null(), 0);
        UpdateWindow(hwnd);
    }
}

/// RGBA 圖片 → 同尺寸 DIB（BGRA）。
unsafe fn copy_image_into_dib(img: &RgbaImage, bits: *mut u8) {
    let total = img.width() as usize * img.height() as usize * 4;
    let dst = std::slice::from_raw_parts_mut(bits, total);
    dst.copy_from_slice(&img.as_raw()[..total]);
    swap_rb_inplace(dst);
}

// ── pin wndproc ─────────────────────────────────

unsafe extern "system" fn pin_wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let sp = GetWindowLongPtrW(hwnd, 0) as *mut PinState;
    if sp.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let st = &mut *sp;

    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);

            let dw = (st.model.width as f64 * st.model.scale) as i32;
            let dh = (st.model.height as f64 * st.model.scale) as i32;
            let win_w = dw + BORDER_W * 2;
            let win_h = dh + BORDER_W * 2;
            let rc = RECT {
                left: 0,
                top: 0,
                right: win_w,
                bottom: win_h,
            };
            FillRect(hdc, &rc, st.border_brush);

            let clip = CreateRectRgn(BORDER_W, BORDER_W, BORDER_W + dw, BORDER_W + dh);
            SelectClipRgn(hdc, clip);

            if st.model.scale == 1.0 {
                BitBlt(
                    hdc,
                    BORDER_W,
                    BORDER_W,
                    st.model.width,
                    st.model.height,
                    st.hdc_mem,
                    0,
                    0,
                    SRCCOPY,
                );
            } else {
                SetStretchBltMode(hdc, HALFTONE);
                SetBrushOrgEx(hdc, 0, 0, ptr::null_mut());
                StretchBlt(
                    hdc,
                    BORDER_W,
                    BORDER_W,
                    dw,
                    dh,
                    st.hdc_mem,
                    0,
                    0,
                    st.model.width,
                    st.model.height,
                    SRCCOPY,
                );
            }

            SelectClipRgn(hdc, 0 as HRGN);
            DeleteObject(clip as _);

            if st.model.show_pct {
                draw_zoom_pct(hdc, st.model.scale, dw, dh);
            }

            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp >> 16) & 0xFFFF) as i16;
            let sx = (lp & 0xFFFF) as i16 as i32;
            let sy = ((lp >> 16) & 0xFFFF) as i16 as i32;

            let mut wr: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut wr);
            let Some(update) = st.model.zoom(delta, (sx, sy), (wr.left, wr.top), BORDER_W) else {
                return 0;
            };
            SetTimer(hwnd, ZOOM_TIMER_ID, ZOOM_TIMER_MS, None);

            SetWindowPos(
                hwnd,
                0 as HWND,
                update.window_x,
                update.window_y,
                update.window_width,
                update.window_height,
                SWP_NOZORDER,
            );
            InvalidateRect(hwnd, ptr::null(), 0);
            0
        }
        WM_TIMER if wp == ZOOM_TIMER_ID => {
            KillTimer(hwnd, ZOOM_TIMER_ID);
            st.model.show_pct = false;
            InvalidateRect(hwnd, ptr::null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lp & 0xFFFF) as i16 as i32;
            let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
            st.model.begin_drag((x, y));
            SetCapture(hwnd);
            0
        }
        WM_MOUSEMOVE => {
            let mut pt: POINT = std::mem::zeroed();
            GetCursorPos(&mut pt);
            if let Some((nx, ny)) = st.model.drag_window_origin((pt.x, pt.y)) {
                SetWindowPos(hwnd, 0 as HWND, nx, ny, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
            }
            0
        }
        WM_LBUTTONUP => {
            if st.model.end_drag() {
                ReleaseCapture();
            }
            0
        }
        // 右鍵：直接進入編輯（完整工具列）。
        WM_RBUTTONUP => {
            if let Ok(mut req) = EDIT_REQUEST.lock() {
                *req = Some(PinHandle(hwnd as isize));
            }
            0
        }
        WM_DESTROY => {
            let _ = Box::from_raw(sp);
            SetWindowLongPtrW(hwnd, 0, 0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

// ── zoom percentage overlay ────────────────────

unsafe fn draw_zoom_pct(hdc: HDC, scale: f64, img_w: i32, img_h: i32) {
    let pct = (scale * 100.0).round() as i32;
    let wtext = wide(&format!("{pct}%"));

    let font = CreateFontW(
        20,
        0,
        0,
        0,
        700,
        0,
        0,
        0,
        0,
        0,
        0,
        4, // CLEARTYPE_QUALITY
        0,
        wide("Segoe UI").as_ptr(),
    );
    let old_font = SelectObject(hdc, font as _);

    let mut sz: SIZE = std::mem::zeroed();
    GetTextExtentPoint32W(hdc, wtext.as_ptr(), (wtext.len() - 1) as i32, &mut sz);

    let pad = 6;
    let bw = sz.cx + pad * 2;
    let bh = sz.cy + pad * 2;
    let bx = BORDER_W + (img_w - bw) / 2;
    let by = BORDER_W + img_h - bh - 8;

    let bg_brush = CreateSolidBrush(0x00503020); // dark bg
    let bg_rc = RECT {
        left: bx,
        top: by,
        right: bx + bw,
        bottom: by + bh,
    };
    FillRect(hdc, &bg_rc, bg_brush);
    DeleteObject(bg_brush as _);

    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, 0x00FFFFFF);
    let tx = bx + pad;
    let ty = by + pad;
    TextOutW(hdc, tx, ty, wtext.as_ptr(), (wtext.len() - 1) as i32);

    SelectObject(hdc, old_font);
    DeleteObject(font as _);
}
