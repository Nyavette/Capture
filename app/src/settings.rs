mod layout;
mod model;
mod resources;

use crate::language::{self, tr};
use std::ptr;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::hotkeys::{vk_to_code, Modifiers};

use crate::hotkeys::HotkeyManager;
use crate::ocr::model_files::Status as OcrStatus;
use crate::platform::windows::{app_icon, wide};
use crate::tray::{AppTray, TrayEvent};
use layout::*;
use model::{OcrCommand, SettingsModel};
use resources::SettingsResources;

// ── 顏色（GDI COLORREF）
const BG: u32 = rgb(253, 227, 234);
const WHITE: u32 = rgb(255, 255, 255);
const PINK: u32 = rgb(224, 104, 143);
const TOGGLE_OFF: u32 = rgb(240, 200, 212);
const TRACK_BG: u32 = rgb(246, 211, 221);
const CARD_EDGE: u32 = rgb(246, 205, 218);
const DIVIDER: u32 = rgb(251, 225, 233);
const TEXT_MAIN: u32 = rgb(74, 46, 60);
const TEXT_SUB: u32 = rgb(160, 122, 138);
const TEXT_LINK: u32 = rgb(192, 64, 106);
const BTN_BORDER: u32 = rgb(240, 184, 200);
const KEY_FACE: u32 = rgb(255, 245, 248);
const KEY_PLUS: u32 = rgb(200, 144, 165);
const DANGER: u32 = rgb(210, 60, 60);
const DANGER_BORDER: u32 = rgb(243, 192, 192);
const RECORDING_BG: u32 = rgb(255, 241, 234);
const RECORDING_BORDER: u32 = rgb(240, 130, 80);

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}

const TITLE_BG: u32 = rgb(255, 255, 255);
const TITLE_TEXT: u32 = rgb(100, 70, 90);
const CLOSE_HOVER_BG: u32 = rgb(232, 17, 35);

const BORDER_CLR: u32 = 0x00C8B8D0;

struct SettingsState {
    hk: *mut HotkeyManager,
    open_board: bool,
    page: Page,
    resources: SettingsResources,
    model: SettingsModel,
}
/// 開啟設定視窗並在其中處理托盤、熱鍵與截圖；托盤 Quit 會直接結束程式。
pub fn show_settings(
    hk: &mut HotkeyManager,
    on_capture: &mut dyn FnMut(crate::CaptureRequest),
    tray: &AppTray,
) {
    unsafe { show_settings_inner(hk, on_capture, tray) }
}

unsafe fn show_settings_inner(
    hk: &mut HotkeyManager,
    on_capture: &mut dyn FnMut(crate::CaptureRequest),
    tray: &AppTray,
) {
    let mut state = SettingsState {
        open_board: false,
        page: Page::General,
        hk: hk as *mut HotkeyManager,
        resources: SettingsResources::new(),
        model: SettingsModel::new(
            crate::autostart::is_enabled(),
            crate::ocr::model_files::status(),
        ),
    };

    let class_name = wide("CaptureSettings");
    let hinstance = GetModuleHandleW(ptr::null());
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: std::mem::size_of::<*mut SettingsState>() as i32,
        hInstance: hinstance,
        hIcon: app_icon(),
        hCursor: LoadCursorW(0 as HINSTANCE, IDC_ARROW),
        hbrBackground: 0 as HBRUSH,
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: 0 as HICON,
    };
    RegisterClassExW(&wc);

    let title = wide(" ");
    let style = WS_POPUP | WS_VISIBLE;

    let scr_w = GetSystemMetrics(SM_CXSCREEN);
    let scr_h = GetSystemMetrics(SM_CYSCREEN);
    let x = (scr_w - WIN_W) / 2;
    let y = (scr_h - WIN_H) / 2;

    let hwnd = CreateWindowExW(
        0,
        class_name.as_ptr(),
        title.as_ptr(),
        style,
        x,
        y,
        WIN_W,
        WIN_H,
        0 as HWND,
        0 as HMENU,
        hinstance,
        ptr::null(),
    );

    SetWindowLongPtrW(hwnd, 0, &mut state as *mut SettingsState as isize);

    set_ear_region(hwnd);

    SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    SetForegroundWindow(hwnd);
    SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    InvalidateRect(hwnd, ptr::null(), 1);

    let mut english = language::english();
    loop {
        // 只在下載高精度識別模型時每 0.25 秒更新進度；其餘時間有訊息才醒來。
        let downloading = matches!(
            state.model.ocr_status,
            crate::ocr::model_files::Status::Downloading { .. },
        );
        let timeout = if downloading {
            250
        } else {
            windows_sys::Win32::System::Threading::INFINITE
        };
        if crate::pump_messages(timeout) {
            break;
        }
        if english != language::english() {
            english = language::english();
            tray.refresh_language();
        }
        if std::mem::take(&mut state.open_board) {
            crate::ref_board::open_board(None);
        }
        if downloading {
            refresh_ocr_status(hwnd, &mut state.model);
        }

        loop {
            match tray.poll_event() {
                TrayEvent::Settings => {
                    SetForegroundWindow(hwnd);
                }
                TrayEvent::None => break,
            }
        }

        if !state.model.recording
            && (*state.hk).is_active()
            && matches!(
                (*state.hk).poll_event(),
                crate::hotkeys::HotkeyEvent::Capture,
            )
        {
            on_capture(crate::CaptureRequest::Screen);
            // 截圖畫面中可按 D 開始下載模型。
            refresh_ocr_status(hwnd, &mut state.model);
        }

        if let Some(req) = crate::pending_capture_request() {
            on_capture(req);
        }
    }

    DestroyWindow(hwnd);
    UnregisterClassW(class_name.as_ptr(), hinstance);
}

unsafe fn refresh_ocr_status(hwnd: HWND, model: &mut SettingsModel) {
    if model.update_ocr_status(crate::ocr::model_files::status()) {
        InvalidateRect(hwnd, ptr::null(), 0);
    }
}

unsafe fn set_ear_region(hwnd: HWND) {
    use crate::cat_mascot::{CAT, L_W};
    let rgn = CreateRectRgn(0, EAR_H, WIN_W, WIN_H);
    for (y, row) in CAT.iter().take(EAR_H as usize).enumerate() {
        let mut x = 0usize;
        while x < L_W {
            if row[x] != b'.' {
                let start = x;
                while x < L_W && row[x] != b'.' {
                    x += 1;
                }
                let span = CreateRectRgn(start as i32, y as i32, x as i32, y as i32 + 1);
                CombineRgn(rgn, rgn, span, RGN_OR);
                DeleteObject(span as _);
            } else {
                x += 1;
            }
        }
    }
    crate::platform::windows::apply_region(hwnd, rgn, 1);
}

unsafe fn paint_cat(hdc: HDC, x: i32, y: i32) {
    use crate::cat_mascot::{bgra, CAT, L_H, L_W};
    for (py, row) in CAT.iter().take(L_H).enumerate() {
        for (px, &pixel) in row.iter().take(L_W).enumerate() {
            let c = bgra(pixel);
            if c == 0 {
                continue;
            }
            let r = (c >> 16) & 0xFF;
            let g = (c >> 8) & 0xFF;
            let b = c & 0xFF;
            let color = r | (g << 8) | (b << 16);
            SetPixel(hdc, x + px as i32, y + py as i32, color);
        }
    }
}

unsafe fn paint(hwnd: HWND, st: &SettingsState) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);

    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    let cw = cr.right;
    let ch = cr.bottom;
    let mem_dc = CreateCompatibleDC(hdc);
    let mem_bmp = CreateCompatibleBitmap(hdc, cw, ch);
    if mem_dc.is_null() || mem_bmp.is_null() {
        if !mem_dc.is_null() {
            DeleteDC(mem_dc);
        }
        if !mem_bmp.is_null() {
            DeleteObject(mem_bmp);
        }
        EndPaint(hwnd, &ps);
        return;
    }
    let old_bmp = SelectObject(mem_dc, mem_bmp as _);
    if old_bmp.is_null() {
        DeleteDC(mem_dc);
        DeleteObject(mem_bmp);
        EndPaint(hwnd, &ps);
        return;
    }
    SetBkMode(mem_dc, TRANSPARENT as i32);
    let res = &st.resources;
    let model = &st.model;

    fill_rect(mem_dc, &cr, BG);

    // ── 標題列
    fill_rect(
        mem_dc,
        &RECT {
            left: 0,
            top: 0,
            right: cw,
            bottom: TITLE_TOP + TITLE_H,
        },
        TITLE_BG,
    );
    hline(mem_dc, 0, cw, TITLE_TOP + TITLE_H - 1, BORDER_CLR);
    draw_text(
        mem_dc,
        res.hfont_title,
        TITLE_TEXT,
        crate::language::tr("設定", "Settings"),
        RECT {
            left: 80,
            top: TITLE_TOP,
            right: cw - CLOSE_SIZE,
            bottom: TITLE_TOP + TITLE_H,
        },
        DT_LEFT | DT_VCENTER,
    );
    let close_rc = RECT {
        left: cw - CLOSE_SIZE,
        top: TITLE_TOP,
        right: cw,
        bottom: TITLE_TOP + TITLE_H,
    };
    let close_color = if model.close_hover {
        fill_rect(mem_dc, &close_rc, CLOSE_HOVER_BG);
        WHITE
    } else {
        TITLE_TEXT
    };
    draw_text(
        mem_dc,
        res.hfont_title,
        close_color,
        "\u{2715}",
        close_rc,
        DT_CENTER | DT_VCENTER,
    );

    hline(mem_dc, CARD_LEFT, CARD_RIGHT, NAV_BOTTOM, BTN_BORDER);
    for (page, label) in [
        (Page::General, tr("一般", "General")),
        (Page::Storage, tr("儲存空間", "Storage")),
    ] {
        let tab = tab_rect(page);
        let selected = st.page == page;
        draw_text(
            mem_dc,
            res.hfont_row,
            if selected { TEXT_LINK } else { TITLE_TEXT },
            label,
            tab,
            DT_CENTER | DT_VCENTER,
        );
        if selected {
            fill_rect(
                mem_dc,
                &RECT {
                    left: tab.left + 6,
                    right: tab.right - 6,
                    top: NAV_BOTTOM - 2,
                    bottom: NAV_BOTTOM + 1,
                },
                PINK,
            );
        }
    }
    draw_button(
        mem_dc,
        res,
        &board_rect(),
        tr("開啟參考面板 ↗", "Reference Board ↗"),
        ButtonStyle::Normal,
    );
    let headings = match st.page {
        Page::General => [tr("截圖", "Capture"), tr("程式偏好", "Preferences")],
        Page::Storage => [
            tr("暫存檔案", "Temporary files"),
            tr("文字識別檔案", "Recognition files"),
        ],
    };
    for (top, label) in [FIRST_TOP, SECOND_TOP].into_iter().zip(headings) {
        draw_text(
            mem_dc,
            res.hfont_btn,
            TITLE_TEXT,
            label,
            RECT {
                left: CARD_LEFT + 4,
                top: top - 26,
                right: CARD_RIGHT,
                bottom: top - 2,
            },
            DT_LEFT | DT_VCENTER,
        );
    }
    draw_card(mem_dc, FIRST_TOP, FIRST_TOP + ROW_H);
    draw_card(mem_dc, SECOND_TOP, second_card_bottom(st.page));
    match st.page {
        Page::General => {
            hline(mem_dc, TEXT_LEFT, CTRL_RIGHT, AUTOSTART_ROW_TOP, DIVIDER);
            draw_row_text(
                mem_dc,
                res,
                LANGUAGE_ROW_TOP,
                language_rect(false).left,
                tr("介面語言", "Language"),
                "",
            );
            for (english, label) in [(false, "中文（繁體）"), (true, "English")] {
                let style = if english == language::english() {
                    ButtonStyle::Selected
                } else {
                    ButtonStyle::Normal
                };
                draw_button(mem_dc, res, &language_rect(english), label, style);
            }
            let hk = &*st.hk;
            let hotkey_left = if model.recording {
                let label = crate::language::tr("請按下新的組合鍵…", "Press a shortcut…");
                let w = text_width(mem_dc, res.hfont_btn, label) + 20;
                let r = RECT {
                    left: CTRL_RIGHT - w,
                    top: HOTKEY_ROW_TOP + (ROW_H - BTN_H) / 2,
                    right: CTRL_RIGHT,
                    bottom: HOTKEY_ROW_TOP + (ROW_H + BTN_H) / 2,
                };
                round_rect(mem_dc, &r, 8, RECORDING_BG, RECORDING_BORDER);
                draw_text(
                    mem_dc,
                    res.hfont_btn,
                    RECORDING_BORDER,
                    label,
                    r,
                    DT_CENTER | DT_VCENTER,
                );
                r.left
            } else if !hk.is_active() {
                let label = crate::language::tr("未設定", "Not set");
                let w = text_width(mem_dc, res.hfont_btn, label);
                let r = RECT {
                    left: CTRL_RIGHT - w,
                    top: HOTKEY_ROW_TOP,
                    right: CTRL_RIGHT,
                    bottom: HOTKEY_ROW_TOP + ROW_H,
                };
                draw_text(
                    mem_dc,
                    res.hfont_btn,
                    TEXT_SUB,
                    label,
                    r,
                    DT_RIGHT | DT_VCENTER,
                );
                r.left
            } else {
                let display = crate::hotkeys::hotkey_display(hk.hotkey());
                draw_keycaps(mem_dc, res, &display, HOTKEY_ROW_TOP)
            };
            draw_row_text(
                mem_dc,
                res,
                HOTKEY_ROW_TOP,
                hotkey_left,
                crate::language::tr("截圖快捷鍵", "Capture shortcut"),
                if model.recording {
                    crate::language::tr("按 Esc 取消", "Esc to cancel")
                } else {
                    ""
                },
            );

            let toggle = toggle_rect();
            draw_toggle(mem_dc, &toggle, model.autostart);
            draw_row_text(
                mem_dc,
                res,
                AUTOSTART_ROW_TOP,
                toggle.left,
                crate::language::tr("開機時自動啟動", "Start at sign-in"),
                "",
            );
        }
        Page::Storage => {
            let clear = clear_btn_rect();
            draw_button(
                mem_dc,
                res,
                &clear,
                crate::language::tr("清空", "Clear"),
                ButtonStyle::Normal,
            );
            draw_row_text(
                mem_dc,
                res,
                CACHE_ROW_TOP,
                clear.left,
                crate::language::tr("截圖快取", "Screenshot cache"),
                crate::language::tr("暫存的截圖檔案", "Temporary screenshots"),
            );

            let size_mb = crate::ocr::model_files::download_size_mb();
            let ocr = ocr_btn_rect();
            let style = match model.ocr_status {
                OcrStatus::Downloading { .. } => ButtonStyle::Disabled,
                OcrStatus::Installed if model.ocr_confirm_delete => ButtonStyle::Confirm,
                OcrStatus::Installed => ButtonStyle::Danger,
                OcrStatus::NotInstalled => ButtonStyle::Normal,
            };
            draw_button(mem_dc, res, &ocr, &model.ocr_button_label(size_mb), style);
            draw_row_text(
                mem_dc,
                res,
                OCR_ROW_TOP,
                ocr.left,
                crate::language::tr("高精度文字識別", "Enhanced text recognition"),
                model.ocr_description(),
            );
            if let OcrStatus::Downloading { percent } = model.ocr_status {
                let track = RECT {
                    left: TEXT_LEFT,
                    top: OCR_ROW_TOP + 44,
                    right: ocr.left - 12,
                    bottom: OCR_ROW_TOP + 48,
                };
                round_rect(mem_dc, &track, 4, TRACK_BG, TRACK_BG);
                let filled =
                    track.left + (track.right - track.left) * percent.min(100) as i32 / 100;
                if filled > track.left + 2 {
                    let bar = RECT {
                        right: filled,
                        ..track
                    };
                    round_rect(mem_dc, &bar, 4, PINK, PINK);
                }
            }
        }
    }
    // ── 底部提示訊息
    if let Some(message) = &model.cache_msg {
        draw_text(
            mem_dc,
            res.hfont_sub,
            TEXT_LINK,
            message,
            RECT {
                left: CARD_LEFT,
                top: MSG_Y,
                right: CARD_RIGHT,
                bottom: MSG_Y + MSG_H,
            },
            DT_CENTER | DT_VCENTER | DT_END_ELLIPSIS,
        );
    }

    // ── 外框與貓咪
    let bdr_pen = CreatePen(PS_SOLID, 1, BORDER_CLR);
    let old_bdr = SelectObject(mem_dc, bdr_pen as _);
    let old_nb = SelectObject(mem_dc, GetStockObject(NULL_BRUSH));
    Rectangle(mem_dc, 0, EAR_H, cw, ch);
    SelectObject(mem_dc, old_nb);
    SelectObject(mem_dc, old_bdr);
    DeleteObject(bdr_pen as _);

    paint_cat(mem_dc, 0, 0);

    BitBlt(hdc, 0, 0, cw, ch, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    DeleteObject(mem_bmp as _);
    DeleteDC(mem_dc);

    EndPaint(hwnd, &ps);
}

#[derive(Clone, Copy)]
enum ButtonStyle {
    Normal,
    Selected,
    Danger,
    Confirm,
    Disabled,
}

unsafe fn draw_button(
    hdc: HDC,
    res: &SettingsResources,
    r: &RECT,
    label: &str,
    style: ButtonStyle,
) {
    let (fill, border, text) = match style {
        ButtonStyle::Selected => (BG, PINK, TEXT_MAIN),
        ButtonStyle::Normal => (WHITE, BTN_BORDER, TEXT_LINK),
        ButtonStyle::Danger => (WHITE, DANGER_BORDER, DANGER),
        ButtonStyle::Confirm => (DANGER, DANGER, WHITE),
        ButtonStyle::Disabled => (WHITE, DIVIDER, TEXT_SUB),
    };
    round_rect(hdc, r, 8, fill, border);
    draw_text(
        hdc,
        res.hfont_btn,
        text,
        label,
        *r,
        DT_CENTER | DT_VCENTER | DT_END_ELLIPSIS,
    );
}

/// 「Shift + F2」畫成靠右對齊的鍵帽，回傳最左邊的 x。
unsafe fn draw_keycaps(hdc: HDC, res: &SettingsResources, display: &str, row_top: i32) -> i32 {
    const KEY_H: i32 = 24;
    const PLUS_W: i32 = 14;
    let parts: Vec<&str> = display.split(" + ").collect();
    let widths: Vec<i32> = parts
        .iter()
        .map(|part| text_width(hdc, res.hfont_key, part) + 16)
        .collect();
    let total: i32 = widths.iter().sum::<i32>() + PLUS_W * (parts.len() as i32 - 1);
    let top = row_top + (ROW_H - KEY_H) / 2;
    let left = CTRL_RIGHT - total;
    let mut x = left;
    for (index, (part, w)) in parts.iter().zip(&widths).enumerate() {
        if index > 0 {
            draw_text(
                hdc,
                res.hfont_key,
                KEY_PLUS,
                "+",
                RECT {
                    left: x,
                    top,
                    right: x + PLUS_W,
                    bottom: top + KEY_H - 2,
                },
                DT_CENTER | DT_VCENTER,
            );
            x += PLUS_W;
        }
        let shadow = RECT {
            left: x,
            top,
            right: x + w,
            bottom: top + KEY_H,
        };
        round_rect(hdc, &shadow, 7, BTN_BORDER, BTN_BORDER);
        let face = RECT {
            bottom: top + KEY_H - 3,
            ..shadow
        };
        round_rect(hdc, &face, 7, KEY_FACE, BTN_BORDER);
        draw_text(
            hdc,
            res.hfont_key,
            TEXT_LINK,
            part,
            face,
            DT_CENTER | DT_VCENTER,
        );
        x += w;
    }
    left
}

unsafe fn draw_toggle(hdc: HDC, r: &RECT, on: bool) {
    let track = if on { PINK } else { TOGGLE_OFF };
    round_rect(hdc, r, TOGGLE_H, track, track);
    let knob_left = if on {
        r.right - TOGGLE_H + 2
    } else {
        r.left + 2
    };
    let brush = CreateSolidBrush(WHITE);
    let pen = CreatePen(PS_SOLID, 1, WHITE);
    let old_brush = SelectObject(hdc, brush as _);
    let old_pen = SelectObject(hdc, pen as _);
    Ellipse(
        hdc,
        knob_left,
        r.top + 2,
        knob_left + TOGGLE_H - 4,
        r.bottom - 2,
    );
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
    DeleteObject(brush as _);
    DeleteObject(pen as _);
}

unsafe fn draw_card(hdc: HDC, top: i32, bottom: i32) {
    let r = RECT {
        left: CARD_LEFT,
        top,
        right: CARD_RIGHT,
        bottom,
    };
    round_rect(hdc, &r, CARD_RADIUS, WHITE, CARD_EDGE);
}

/// 列標題與說明；寬度只到右側控制項之前，過長以「…」截斷。
unsafe fn draw_row_text(
    hdc: HDC,
    res: &SettingsResources,
    row_top: i32,
    ctrl_left: i32,
    title: &str,
    sub: &str,
) {
    let right = ctrl_left - 8;
    draw_text(
        hdc,
        res.hfont_row,
        TEXT_MAIN,
        title,
        RECT {
            left: TEXT_LEFT,
            top: if sub.is_empty() { row_top } else { row_top + 8 },
            right,
            bottom: row_top + if sub.is_empty() { ROW_H } else { 27 },
        },
        DT_LEFT | DT_VCENTER | DT_END_ELLIPSIS,
    );
    if sub.is_empty() {
        return;
    }
    draw_text(
        hdc,
        res.hfont_sub,
        TEXT_SUB,
        sub,
        RECT {
            left: TEXT_LEFT,
            top: row_top + 27,
            right,
            bottom: row_top + 43,
        },
        DT_LEFT | DT_VCENTER | DT_END_ELLIPSIS,
    );
}

unsafe fn draw_text(hdc: HDC, font: HFONT, color: u32, text: &str, mut r: RECT, flags: u32) {
    SelectObject(hdc, font as _);
    SetTextColor(hdc, color);
    let w = wide(text);
    DrawTextW(
        hdc,
        w.as_ptr(),
        w.len() as i32 - 1,
        &mut r,
        flags | DT_SINGLELINE | DT_NOPREFIX,
    );
}

unsafe fn text_width(hdc: HDC, font: HFONT, text: &str) -> i32 {
    SelectObject(hdc, font as _);
    let w = wide(text);
    let mut size: SIZE = std::mem::zeroed();
    GetTextExtentPoint32W(hdc, w.as_ptr(), w.len() as i32 - 1, &mut size);
    size.cx
}

unsafe fn fill_rect(hdc: HDC, r: &RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(hdc, r, brush);
    DeleteObject(brush as _);
}

unsafe fn round_rect(hdc: HDC, r: &RECT, radius: i32, fill: u32, border: u32) {
    let brush = CreateSolidBrush(fill);
    let pen = CreatePen(PS_SOLID, 1, border);
    let old_brush = SelectObject(hdc, brush as _);
    let old_pen = SelectObject(hdc, pen as _);
    RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
    DeleteObject(brush as _);
    DeleteObject(pen as _);
}

unsafe fn hline(hdc: HDC, x0: i32, x1: i32, y: i32, color: u32) {
    let pen = CreatePen(PS_SOLID, 1, color);
    let old = SelectObject(hdc, pen as _);
    MoveToEx(hdc, x0, y, ptr::null_mut());
    LineTo(hdc, x1, y);
    SelectObject(hdc, old);
    DeleteObject(pen as _);
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let st_ptr = GetWindowLongPtrW(hwnd, 0) as *mut SettingsState;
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
        WM_LBUTTONDOWN => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            match action_at(st.page, x, y, st.model.recording) {
                Some(SettingsAction::Switch(page)) => {
                    st.page = page;
                    st.model.cache_msg = None;
                    st.model.ocr_confirm_delete = false;
                }
                Some(SettingsAction::OpenBoard) => st.open_board = true,
                Some(SettingsAction::Language(english)) => {
                    st.model.cache_msg = None;
                    if let Err(error) = language::set(english) {
                        log::warn!("Save language: {error}");
                        st.model.cache_msg = Some(
                            tr("無法儲存語言設定", "Could not save language preference").into(),
                        );
                    }
                }
                Some(SettingsAction::RecordHotkey) => {
                    st.model.begin_recording();
                    (&mut *st.hk).pause();
                }
                Some(SettingsAction::ToggleAutostart) => {
                    let requested = st.model.requested_autostart();
                    let result = if requested {
                        crate::autostart::enable()
                    } else {
                        crate::autostart::disable()
                    };
                    if let Some(error) = st.model.finish_autostart_change(requested, result) {
                        log::error!("Autostart: {error}");
                    }
                }
                Some(SettingsAction::ClearCache) => {
                    let count = crate::save_screenshot::clear_temporary();
                    st.model.report_cache_cleared(count);
                }
                Some(SettingsAction::OcrModel) => {
                    match st.model.press_ocr_button() {
                        OcrCommand::Download => {
                            crate::ocr::model_files::start_download(
                                crate::toast::show_ocr_download_result,
                            );
                        }
                        OcrCommand::Remove => {
                            if let Err(error) = crate::ocr::model_files::remove() {
                                log::error!("Remove OCR model: {error}");
                                st.model.ocr_msg = Some(error);
                            }
                        }
                        OcrCommand::None => {}
                    }
                    st.model
                        .update_ocr_status(crate::ocr::model_files::status());
                }
                None => return 0,
            }
            InvalidateRect(hwnd, ptr::null(), 0);
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if st.model.recording {
                let vk = wparam as u32;
                if matches!(
                    vk as u16,
                    VK_SHIFT
                        | VK_CONTROL
                        | VK_MENU
                        | VK_LSHIFT
                        | VK_RSHIFT
                        | VK_LCONTROL
                        | VK_RCONTROL
                        | VK_LMENU
                        | VK_RMENU
                        | VK_RETURN
                        | VK_TAB
                        | VK_BACK
                        | VK_CAPITAL
                        | VK_NUMLOCK
                        | VK_SCROLL
                ) {
                    return 0;
                }

                if vk == VK_ESCAPE as u32 {
                    // Cancel recording: keep the
                    // previous hotkey.
                    st.model.stop_recording();
                    let hk = &mut *st.hk;
                    hk.resume();
                    InvalidateRect(hwnd, ptr::null(), 0);
                    return 0;
                }

                if let Some(code) = vk_to_code(vk) {
                    let mut mods = Modifiers::empty();
                    if GetAsyncKeyState(VK_CONTROL as i32) < 0 {
                        mods |= Modifiers::CONTROL;
                    }
                    if GetAsyncKeyState(VK_SHIFT as i32) < 0 {
                        mods |= Modifiers::SHIFT;
                    }
                    if GetAsyncKeyState(VK_MENU as i32) < 0 {
                        mods |= Modifiers::ALT;
                    }
                    let hk = &mut *st.hk;
                    match hk.rebind(mods, code) {
                        Ok(()) => {
                            log::info!("Hotkey rebound OK");
                        }
                        Err(e) => {
                            log::error!("Rebind: {e}");
                            st.model.cache_msg = Some(
                                tr(
                                    "快捷鍵被佔用，已保留原設定",
                                    "Shortcut in use. Previous shortcut kept.",
                                )
                                .into(),
                            );
                        }
                    }
                    st.model.stop_recording();
                    InvalidateRect(hwnd, ptr::null(), 0);
                }
            } else if wparam as u16 == VK_ESCAPE {
                PostQuitMessage(0);
            }
            0
        }
        WM_NCHITTEST => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let mut wr: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut wr);
            let lx = x - wr.left;
            let ly = y - wr.top;
            if ly < TITLE_TOP + TITLE_H {
                if ly >= TITLE_TOP && lx >= (wr.right - wr.left) - CLOSE_SIZE {
                    return HTCLOSE as LRESULT;
                }
                return HTCAPTION as LRESULT;
            }
            HTCLIENT as LRESULT
        }
        WM_NCMOUSEMOVE => {
            let hit = wparam as u32;
            let was = st.model.close_hover;
            st.model.close_hover = hit == HTCLOSE;
            if was != st.model.close_hover {
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: 0x00000012,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut tme);
            0
        }
        WM_NCMOUSELEAVE => {
            if st.model.close_hover {
                st.model.close_hover = false;
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            0
        }
        WM_NCLBUTTONDOWN => {
            let hit = wparam as u32;
            if hit == HTCLOSE {
                if st.model.recording {
                    let hk = &mut *st.hk;
                    hk.resume();
                    st.model.stop_recording();
                }
                PostQuitMessage(0);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            if st.model.recording {
                let hk = &mut *st.hk;
                hk.resume();
                st.model.stop_recording();
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
