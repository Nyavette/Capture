#![windows_subsystem = "windows"]

#[cfg(windows)]
mod autostart;
mod capture;
#[cfg(windows)]
mod cat_mascot;
#[cfg(windows)]
mod clip_history;
mod clipboard;
mod diagnostics;
mod edit;
mod hotkeys;
mod image_edit;
#[cfg(windows)]
mod instance;
mod language;
use language::localized_format;
#[cfg(windows)]
mod ocr;
#[cfg(windows)]
mod pin_window;
mod pixel_effects;
mod platform;
#[cfg(windows)]
mod ref_board;
mod save_screenshot;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod toast;
mod tray;
#[cfg(windows)]
mod win_overlay;

use std::time::Instant;

use hotkeys::{HotkeyEvent, HotkeyManager};
use image::RgbaImage;
use tray::{AppTray, TrayEvent};

/// 等到有訊息（或逾時）才醒來，再處理所有排隊中的訊息。
/// 熱鍵（WM_HOTKEY）與托盤事件都經由本執行緒的訊息佇列送達，因此閒置時不必輪詢。
/// 回傳是否收到 WM_QUIT。
#[cfg(windows)]
pub(crate) fn pump_messages(timeout_ms: u32) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MsgWaitForMultipleObjectsEx, PeekMessageW, TranslateMessage, MSG,
        MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, WM_HOTKEY, WM_QUIT,
    };
    let mut quit = false;
    unsafe {
        MsgWaitForMultipleObjectsEx(
            0,
            std::ptr::null(),
            timeout_ms,
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        );
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            match msg.message {
                WM_QUIT => quit = true,
                WM_HOTKEY => hotkeys::signal_hotkey(),
                _ => {}
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    quit
}

fn main() {
    language::load();
    // 主執行緒的視窗（選取畫面、設定、釘選圖、參考板）都不接受文字輸入。
    // 停用後 Windows 不再替每個新視窗建立輸入法元件，開啟與關閉選取畫面各省下數毫秒。
    // 必須在本執行緒建立第一個視窗之前呼叫。
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::UI::Input::Ime::ImmDisableIME(0);
    }
    #[cfg(windows)]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--board")) {
        return ref_board::open_files(std::env::args_os().skip(2));
    }
    #[cfg(windows)]
    let startup = match instance::begin(
        std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--autostart")),
    ) {
        Ok(Some(guard)) => guard,
        Ok(None) => return,
        Err(error) => {
            show_error(&crate::localized_format!(
                "無法接管 Capture，請先從系統匣結束原本的程式。\n\n{error}",
                "Could not take over Capture. Quit the previous copy from the tray first.\n\n{error}"
            ));
            return;
        }
    };
    #[cfg(windows)]
    ocr::model_files::purge_if_marked();
    if let Err(error) = diagnostics::init() {
        #[cfg(windows)]
        show_error(&crate::localized_format!(
            "無法建立當機紀錄，Capture 將繼續執行。\n\n{error}",
            "Could not create crash log. Capture will keep running.\n\n{error}"
        ));
    }
    let _tray = match AppTray::new() {
        Ok(t) => t,
        Err(e) => {
            log::error!("Tray init: {e}");
            return;
        }
    };

    let mut hotkey_manager = match HotkeyManager::new() {
        Ok(h) => h,
        Err(e) => {
            log::error!("Hotkey init: {e}");
            #[cfg(windows)]
            unsafe {
                use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
                let text = platform::windows::wide(
                    "Failed to register the \
                         capture hotkey — it may be \
                         in use by another program.",
                );
                let title = platform::windows::wide("Capture");
                MessageBoxW(
                    std::ptr::null_mut(),
                    text.as_ptr(),
                    title.as_ptr(),
                    MB_ICONERROR,
                );
            }
            return;
        }
    };

    #[cfg(windows)]
    drop(startup);

    // 截圖元件在背景建立（約 0.2–0.3 秒），托盤圖示與設定視窗不必等它。
    #[cfg(windows)]
    let mut dxgi = LazyCapture::start();

    #[cfg(windows)]
    clip_history::start();

    log::info!("Capture started (tray mode)");

    #[cfg(windows)]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--open-board")) {
        ref_board::open_board(None);
    } else {
        settings::show_settings(
            &mut hotkey_manager,
            &mut |req| run_capture_request(&mut dxgi, req),
            &_tray,
        );
    }

    loop {
        // 熱鍵與托盤事件要在 DispatchMessageW 之後才會出現在各自的通道。
        #[cfg(windows)]
        pump_messages(windows_sys::Win32::System::Threading::INFINITE);

        loop {
            match _tray.poll_event() {
                TrayEvent::Settings => {
                    #[cfg(windows)]
                    settings::show_settings(
                        &mut hotkey_manager,
                        &mut |req| run_capture_request(&mut dxgi, req),
                        &_tray,
                    );
                }
                TrayEvent::None => break,
            }
        }

        if let HotkeyEvent::Capture = hotkey_manager.poll_event() {
            log::info!("Hotkey capture!");
            do_capture(&mut dxgi);
        }

        #[cfg(windows)]
        if let Some(req) = pending_capture_request() {
            run_capture_request(&mut dxgi, req);
        }
    }
}

/// 在背景執行緒建立的截圖元件。建立偶爾要花好幾秒，主執行緒從不等它；
/// 尚未完成時由呼叫端改用備用方式截圖。
#[cfg(windows)]
struct LazyCapture {
    pending: Option<std::sync::mpsc::Receiver<Option<SendCapture>>>,
    capture: Option<capture::DxgiCapture>,
}

/// 讓截圖元件可以從建立它的背景執行緒移交給主執行緒。
#[cfg(windows)]
struct SendCapture(capture::DxgiCapture);

// SAFETY：D3D11 裝置與 DXGI 桌面複製都不綁定建立它們的執行緒；背景執行緒建立後
// 整個移交給主執行緒，自己不保留任何參考，之後只有主執行緒使用。
#[cfg(windows)]
unsafe impl Send for SendCapture {}

#[cfg(windows)]
impl LazyCapture {
    fn start() -> Self {
        let mut lazy = Self {
            pending: None,
            capture: None,
        };
        lazy.rebuild();
        lazy
    }

    /// 在背景釋放舊元件並重新建立；已在建立中則不重複啟動。
    fn rebuild(&mut self) {
        if self.pending.is_some() {
            return;
        }
        let old = self.capture.take().map(SendCapture);
        let (sender, receiver) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("capture-capture-init".into())
            .spawn(move || {
                // 同一程式能同時持有的桌面複製數量有限，先釋放舊的。
                drop(old);
                let capture = capture::DxgiCapture::new()
                    .map_err(|e| log::error!("DXGI init: {e}"))
                    .ok();
                if let Some(capture) = &capture {
                    // 剛建立時系統給的第一張畫面是全黑的，要等下一次畫面更新才有內容；
                    // 先在背景取好一張，下一次按快捷鍵就能直接使用。
                    drop(capture.acquire_frame());
                }
                let _ = sender.send(capture.map(SendCapture));
            });
        match spawned {
            Ok(_) => self.pending = Some(receiver),
            Err(e) => log::warn!("DXGI background init: {e}"),
        }
    }

    /// 取得已備妥的元件，不等待；沒有元件也沒在建立時，順便在背景重試。
    fn ready(&mut self) -> Option<&capture::DxgiCapture> {
        use std::sync::mpsc::TryRecvError;
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Ok(capture) => {
                    self.capture = capture.map(|capture| capture.0);
                    self.pending = None;
                }
                Err(TryRecvError::Disconnected) => self.pending = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if self.capture.is_none() {
            self.rebuild();
        }
        self.capture.as_ref()
    }
}

fn do_capture(dxgi: &mut LazyCapture) {
    capture_with(dxgi, None);
}

/// 截圖相關請求；主迴圈與設定視窗的迴圈共用。
pub(crate) enum CaptureRequest {
    /// 一般截圖（快捷鍵）。
    Screen,
    /// 在釘選圖上按右鍵：以完整工具列編輯，完成後寫回同一張。
    EditPin(pin_window::PinHandle),
}

/// 訊息處理後呼叫：取出由視窗事件產生、尚待處理的請求。
pub(crate) fn pending_capture_request() -> Option<CaptureRequest> {
    pin_window::take_edit_request().map(CaptureRequest::EditPin)
}

fn run_capture_request(dxgi: &mut LazyCapture, req: CaptureRequest) {
    match req {
        CaptureRequest::Screen => do_capture(dxgi),
        CaptureRequest::EditPin(pin) => edit_pin(dxgi, pin),
    }
}

/// 正在編輯的釘選圖與其開啟時的螢幕位置（x, y, 寬, 高）。
#[derive(Clone, Copy)]
struct PinEdit {
    pin: pin_window::PinHandle,
    rect: (i32, i32, i32, i32),
}

#[cfg(windows)]
fn edit_pin(dxgi: &mut LazyCapture, pin: pin_window::PinHandle) {
    let Some(rect) = pin_window::prepare_edit(pin) else {
        return;
    };
    // 等釘選圖以 100% 重繪完成後再擷取。
    unsafe {
        windows_sys::Win32::Graphics::Dwm::DwmFlush();
        windows_sys::Win32::Graphics::Dwm::DwmFlush();
    }
    capture_with(dxgi, Some(PinEdit { pin, rect }));
    // 編輯期間釘選圖被隱藏；不論結果都重新顯示（已關閉則略過）。
    pin_window::show_after_edit(pin);
}

/// 截圖並開啟 overlay；`edit` 有值時為編輯該釘選圖。
fn capture_with(dxgi: &mut LazyCapture, edit: Option<PinEdit>) {
    let start = Instant::now();

    // DXGI fast path：失效時（解析度變更、全螢幕切換、UAC 安全桌面）在背景重建，
    // 這一次直接改用下方的備用方式，不讓使用者等重建。
    #[cfg(windows)]
    if let Some(capture) = dxgi.ready() {
        let error = match capture.acquire_ready_frame() {
            Ok(frame) => {
                let (w, h) = capture.screen_size();
                log::info!(
                    "DXGI acquired {}x{} {:.1}ms",
                    w,
                    h,
                    start.elapsed().as_secs_f64() * 1000.0
                );
                return run_overlay_dxgi(capture, frame, edit);
            }
            Err(error) => error,
        };
        log::error!("DXGI acquire: {error}");
        dxgi.rebuild();
    }

    // xcap fallback
    match capture::capture_primary_monitor() {
        Ok(img) => {
            log::info!(
                "xcap captured {}x{} {:.1}ms",
                img.width(),
                img.height(),
                start.elapsed().as_secs_f64() * 1000.0
            );
            run_overlay_xcap(&img, edit)
        }
        Err(e) => {
            log::error!("Capture failed: {e}");
        }
    }
}

fn run_overlay_xcap(img: &RgbaImage, edit: Option<PinEdit>) {
    #[cfg(windows)]
    {
        let w = img.width();
        let h = img.height();

        log::info!("enter Win32 overlay (xcap) {}x{}", w, h);
        let result = win_overlay::run_overlay_with(w, h, overlay_target(edit), |sink| {
            let rgba = img.as_raw();
            let row_bytes = w as usize * 4;
            sink.fill_rows(|first_row, rows| {
                let start = first_row * row_bytes;
                capture::swap_rb_copy(&rgba[start..start + rows.len()], rows);
            });
            Ok(())
        });

        handle_result(
            result,
            |x, y, rw, rh| Ok(image::imageops::crop_imm(img, x, y, rw, rh).to_image()),
            edited_pin(edit),
        );
    }
}

#[cfg(windows)]
fn run_overlay_dxgi(
    dxgi: &capture::DxgiCapture,
    frame: capture::DxgiFrame<'_>,
    edit: Option<PinEdit>,
) {
    let (w, h) = dxgi.screen_size();
    log::info!("enter Win32 overlay (DXGI) {}x{}", w, h);
    let result = win_overlay::run_overlay_with(w, h, overlay_target(edit), |sink| {
        fill_from_frame(frame, sink)
    });

    handle_result(
        result,
        |x, y, rw, rh| dxgi.read_region(x, y, rw, rh),
        edited_pin(edit),
    );

    log::info!("exit Win32 overlay");
}

/// 把 DXGI 畫面的像素交給選取畫面；填完即釋放這張畫面。
#[cfg(windows)]
pub(crate) fn fill_from_frame(
    frame: capture::DxgiFrame<'_>,
    sink: &mut win_overlay::PixelSink,
) -> Result<(), String> {
    let (width, _) = sink.size();
    let row_bytes = width as usize * 4;
    frame.with_pixels(|pixels, stride| {
        sink.fill_rows(|first_row, rows| {
            capture::copy_rows(pixels, stride, row_bytes, first_row, rows);
        });
        Ok(())
    })
}

#[cfg(windows)]
fn overlay_target(edit: Option<PinEdit>) -> Option<win_overlay::PinEditTarget> {
    edit.map(|e| win_overlay::PinEditTarget {
        rect: e.rect,
        on_shown: Box::new(move || pin_window::hide(e.pin)),
    })
}

fn edited_pin(edit: Option<PinEdit>) -> Option<pin_window::PinHandle> {
    edit.map(|e| e.pin)
}

fn handle_result<F>(
    result: Result<win_overlay::OverlayResult, String>,
    get_region: F,
    edit_pin: Option<pin_window::PinHandle>,
) where
    F: FnOnce(u32, u32, u32, u32) -> Result<RgbaImage, String>,
{
    use win_overlay::OverlayAction;

    let result = match result {
        Ok(result) => result,
        Err(error) => {
            log::error!("Overlay: {error}");
            show_error(&crate::localized_format!(
                "無法開啟截圖選取畫面。\n\n{error}",
                "Could not open screenshot selection.\n\n{error}"
            ));
            return;
        }
    };
    // 取消、關閉釘選圖和複製文字都沒有選取區，render 不會讀取像素。
    let region = match image_edit::render(&result.edit, get_region) {
        Ok(region) => region,
        Err(error) => {
            log::error!("Render screenshot: {error}");
            show_error(&crate::localized_format!(
                "無法讀取截圖，未輸出圖片。\n\n{error}",
                "Could not read the screenshot. No image was created.\n\n{error}"
            ));
            return;
        }
    };

    // 編輯釘選圖：任何輸出動作都先把結果寫回該釘選圖。
    #[cfg(windows)]
    if let (Some(pin), Some(image)) = (edit_pin, region.as_ref()) {
        pin_window::apply_edit(pin, image, result.pin_offset);
    }
    match (result.action, region.as_ref()) {
        (OverlayAction::TextCopied(count), _) => toast::show_text_copied(count),
        (OverlayAction::ClosePin, _) => {
            if let Some(pin) = edit_pin {
                pin_window::close_pin(pin);
            }
        }
        (OverlayAction::Cancel, _) | (_, None) => {}
        (OverlayAction::Copy, Some(image)) => {
            if let Err(e) = clipboard::copy_rgba_image(image) {
                log::error!("Copy failed: {e}");
            }
        }
        (OverlayAction::Save, Some(image)) => match save_screenshot::save(image) {
            Ok(_) => toast::show_screenshot_saved(),
            Err(e) => {
                log::error!("Save: {e}");
                show_error(&crate::localized_format!(
                    "無法將截圖儲存至下載資料夾。\n\n{e}",
                    "Could not save screenshot to Downloads.\n\n{e}"
                ));
            }
        },
        (OverlayAction::ClaudeSave, Some(image)) => {
            let tmp = save_screenshot::temporary_path();
            match save_screenshot::write_png_file(image, &tmp) {
                Ok(()) => {
                    let path_str = tmp.to_string_lossy();
                    if let Err(e) = clipboard::copy_text(&path_str) {
                        log::error!("Copy path: {e}");
                    } else {
                        log::info!("Claude save: {}", path_str);
                    }
                }
                Err(e) => {
                    log::error!("Claude save: {e}");
                }
            }
        }
        (OverlayAction::Pin, Some(image)) => {
            #[cfg(windows)]
            if let (None, Some((sx, sy, _, _))) = (edit_pin, result.edit.selection) {
                pin_window::spawn_pin_window(image, sx as i32, sy as i32);
            }
        }
        (OverlayAction::Board, Some(image)) => {
            #[cfg(windows)]
            ref_board::open_board(Some(image));
        }
    }
}

#[cfg(windows)]
fn show_error(error: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};

    let text = platform::windows::wide(error);
    let title = platform::windows::wide("Capture");
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_ICONERROR,
        );
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    include!("../tests/0_tests/tests.rs");
}
