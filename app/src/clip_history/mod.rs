//! 剪貼簿紀錄：背景監聽複製內容、存到硬碟、Win+V 叫出清單貼上。
//!
//! 全部在獨立的 `capture-clipboard` 執行緒上運作（自己的熱鍵與訊息迴圈），
//! 不受截圖 overlay 或設定視窗的訊息迴圈影響；存檔與圖片編碼在另一條工作執行緒。

mod app_info;
mod dib;
mod picker;
mod snapshot;
pub mod store;

use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Mutex, OnceLock};

use image::RgbaImage;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, GetClipboardSequenceNumber,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::platform::windows::wide;
use store::{Content, History};

pub(crate) static STORE: Mutex<History> = Mutex::new(History::new());
static JOBS: OnceLock<SyncSender<Job>> = OnceLock::new();
/// 由 Capture 自己從紀錄貼上時寫入剪貼簿的序號；監聽到這次變更時只把該筆移到最上面。
static OWN_SEQ: AtomicU32 = AtomicU32::new(0);
static OWN_ID: AtomicU64 = AtomicU64::new(0);

pub const HOTKEY_LABEL: &str = "Win + V";
/// 鍵盤掛鉤偵測到 Win+V 後送給本執行緒的訊息：沒開清單就開，開著就關。
pub(crate) const WM_TOGGLE_PICKER: u32 = WM_APP + 0x31;
const WM_DISMISS_PICKER: u32 = WM_APP + 0x32;
static LISTENER: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(ptr::null_mut());

#[cfg(not(test))]
pub(crate) fn dismiss_after_capture() {
    let listener = LISTENER.load(Ordering::Relaxed);
    if !listener.is_null() {
        unsafe { PostMessageW(listener, WM_DISMISS_PICKER, 0, 0) };
    }
}

/// V 的按下被吃掉後，放開時也要吃掉。
static V_SWALLOWED: AtomicBool = AtomicBool::new(false);
/// 送出這個沒有用途的按鍵，讓 Windows 不把「放開 Win」當成開始功能表。
const MASK_KEY: u16 = 0xE8;
const THUMB_W: u32 = 480;
const THUMB_H: u32 = 200;

/// 內容是從哪裡複製的。
enum Source {
    Capture,
    Exe(PathBuf),
    Unknown,
}

enum Job {
    Text(String, Source),
    Dib(Vec<u8>, Source),
    Promote(u64),
    Remove(u64),
}

fn send(job: Job) {
    if let Some(tx) = JOBS.get() {
        if tx.send(job).is_err() {
            log::error!("Clipboard storage thread disconnected");
        }
    }
}

// ── 路徑與存檔 ──

fn data_dir() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("APPDATA")?)
            .join("Nyavette")
            .join("Capture")
            .join("clipboard"),
    )
}

fn index_path() -> Option<PathBuf> {
    Some(data_dir()?.join("history.json"))
}

pub(crate) fn image_path(id: u64) -> Option<PathBuf> {
    Some(data_dir()?.join("images").join(format!("{id}.png")))
}

pub(crate) fn thumb_path(id: u64) -> Option<PathBuf> {
    Some(data_dir()?.join("images").join(format!("{id}_thumb.png")))
}

mod persistence;
use persistence::*;
fn lock() -> std::sync::MutexGuard<'static, History> {
    STORE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

thread_local! {
    static APP_NAMES: std::cell::RefCell<std::collections::HashMap<PathBuf, String>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn meta(source: Source, image: bool) -> store::Meta {
    let source = match source {
        Source::Capture if image => {
            crate::language::tr("Capture 截圖", "Capture screenshot").to_owned()
        }
        Source::Capture => "Capture".to_owned(),
        Source::Exe(path) => APP_NAMES.with(|names| {
            names
                .borrow_mut()
                .entry(path.clone())
                .or_insert_with(|| app_info::display_name(&path))
                .clone()
        }),
        Source::Unknown => String::new(),
    };
    store::Meta {
        source,
        time: now_secs(),
    }
}

fn process(job: Job, retired: &mut Vec<store::Entry>) -> bool {
    match job {
        Job::Text(text, source) => {
            let hash = store::hash_bytes(text.as_bytes());
            let metadata = meta(source, false);
            let removed = lock().add(hash, Content::Text { text }, metadata);
            retired.extend(removed.into_iter().filter(store::Entry::is_image));
            true
        }
        Job::Dib(bytes, source) => {
            let Some(img) = dib::decode(&bytes) else {
                log::warn!("Clipboard image: unsupported DIB");
                return false;
            };
            drop(bytes);
            let hash = store::hash_bytes(img.as_raw());
            let content = Content::Image {
                width: img.width(),
                height: img.height(),
            };
            let meta = meta(source, true);
            if lock().promote_existing(hash, &content, &meta) {
                return true;
            }
            // No lock is held while encoding. The sole writer reserves the
            // next id without evicting a visible item on failure.
            let id = lock().next_id.max(1);
            if let Err(e) = save_image_files(id, &img) {
                log::warn!("Clipboard image save: {e}");
                remove_image_files(id);
                return false;
            }
            let removed = lock().add(hash, content, meta);
            retired.extend(removed.into_iter().filter(store::Entry::is_image));
            true
        }
        Job::Promote(id) => {
            lock().promote_id(id, now_secs());
            true
        }
        Job::Remove(id) => {
            let removed = lock().remove(id);
            match removed {
                Some(entry) => {
                    if entry.is_image() {
                        retired.push(entry);
                    }
                    true
                }
                None => false,
            }
        }
    }
}

// ── 監聽剪貼簿 ──

unsafe extern "system" fn listener_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        on_clipboard_update();
        return 0;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn on_clipboard_update() {
    let seq = unsafe { GetClipboardSequenceNumber() };
    if seq != 0 && seq == OWN_SEQ.load(Ordering::Relaxed) {
        send(Job::Promote(OWN_ID.load(Ordering::Relaxed)));
        return;
    }
    let source = if seq != 0 && seq == crate::clipboard::last_write_seq() {
        Source::Capture
    } else {
        app_info::clipboard_source().map_or(Source::Unknown, Source::Exe)
    };
    let Ok(_clip) = clipboard_win::Clipboard::new_attempts(10) else {
        log::warn!("Clipboard history: cannot open clipboard");
        return;
    };
    use clipboard_win::raw;
    // 密碼管理器等程式會標記「不要被剪貼簿紀錄收錄」。
    for name in [
        "ExcludeClipboardContentFromMonitorProcessing",
        "Clipboard Viewer Ignore",
    ] {
        if let Some(format) = raw::register_format(name) {
            if raw::is_format_avail(format.get()) {
                return;
            }
        }
    }
    if raw::is_format_avail(CF_UNICODETEXT as u32) {
        if raw::size(CF_UNICODETEXT as u32).map_or(0, |s| s.get()) > store::MAX_TEXT_CHARS * 2 + 2 {
            return;
        }
        let mut bytes = Vec::new();
        if raw::get_string(&mut bytes).is_ok() {
            if let Ok(text) = String::from_utf8(bytes) {
                if !text.trim().is_empty() {
                    drop(_clip);
                    send(Job::Text(text, source));
                    return;
                }
            }
        }
    }
    if let Some(bytes) = snapshot::read_dib(&_clip) {
        drop(_clip);
        send(Job::Dib(bytes, source));
    }
}

// ── 貼上 ──

fn put_on_clipboard(id: u64) -> Result<(), String> {
    let entry = lock().get(id).cloned().ok_or(crate::language::tr(
        "紀錄已不存在",
        "This entry no longer exists",
    ))?;
    match entry.content {
        Content::Text { text } => crate::clipboard::copy_text(&text)?,
        Content::Image { .. } => {
            let path = image_path(id).ok_or("APPDATA not set")?;
            let img = image::open(&path).map_err(|e| e.to_string())?.to_rgba8();
            crate::clipboard::copy_rgba_image(&img)?;
        }
    }
    OWN_ID.store(id, Ordering::Relaxed);
    OWN_SEQ.store(unsafe { GetClipboardSequenceNumber() }, Ordering::Relaxed);
    Ok(())
}

fn key_input(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// 對目前的前景視窗送出 Ctrl+V；先放開仍按著的修飾鍵，避免變成別的組合鍵。
fn send_paste() {
    let mut inputs = Vec::new();
    for vk in [
        VK_LSHIFT,
        VK_RSHIFT,
        VK_LMENU,
        VK_RMENU,
        VK_LWIN,
        VK_RWIN,
        VK_LCONTROL,
        VK_RCONTROL,
    ] {
        if unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0 {
            inputs.push(key_input(vk, true));
        }
    }
    inputs.push(key_input(VK_CONTROL, false));
    inputs.push(key_input(u16::from(b'V'), false));
    inputs.push(key_input(u16::from(b'V'), true));
    inputs.push(key_input(VK_CONTROL, true));
    unsafe {
        if SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        ) != inputs.len() as u32
        {
            log::warn!("Paste input incomplete: {}", GetLastError());
        }
    }
}

// ── 執行緒入口 ──

pub fn start() {
    if let Err(e) = std::thread::Builder::new()
        .name("capture-clipboard".into())
        .spawn(|| unsafe { run() })
    {
        log::error!("Clipboard thread start: {e}");
    }
}

unsafe fn run() {
    if !load_history() {
        return;
    }
    // A bounded queue applies backpressure only after releasing the OS clipboard.
    let (tx, rx) = sync_channel(4);

    if let Err(e) = std::thread::Builder::new()
        .name("capture-clipboard-store".into())
        .spawn(move || worker(rx))
    {
        log::error!("Clipboard thread start: {e}");
        return;
    }

    let hinstance = GetModuleHandleW(ptr::null());
    let class_name = wide("CaptureClipboardListener");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(listener_proc),
        hInstance: hinstance,
        lpszClassName: class_name.as_ptr(),
        ..std::mem::zeroed()
    };
    if RegisterClassW(&wc) == 0 {
        log::error!("Clipboard registration: {}", GetLastError());
        return;
    }
    let listener = CreateWindowExW(
        0,
        class_name.as_ptr(),
        ptr::null(),
        0,
        0,
        0,
        0,
        0,
        HWND_MESSAGE,
        ptr::null_mut(),
        hinstance,
        ptr::null(),
    );
    if listener.is_null() || AddClipboardFormatListener(listener) == 0 {
        log::error!("Clipboard listener init failed: {}", GetLastError());
        if !listener.is_null() {
            DestroyWindow(listener);
        }
        return;
    }

    if JOBS.set(tx).is_err() {
        DestroyWindow(listener);
        return;
    }
    LISTENER.store(listener, Ordering::Relaxed);
    // Win+V 已被 Windows 自己的剪貼簿占用，無法用一般快捷鍵註冊；
    // 改由鍵盤掛鉤（在按鍵送到各程式前先看一眼的機制）搶先攔下。
    // 掛鉤放在專屬執行緒：本執行緒讀大圖、開清單時可能忙上數百毫秒，
    // 掛鉤若回應逾時，Windows 會把 Win+V 交給系統剪貼簿，甚至默默移除掛鉤。
    if let Err(e) = std::thread::Builder::new()
        .name("capture-clipboard-hook".into())
        .spawn(|| unsafe { run_hook() })
    {
        log::error!("Clipboard thread start: {e}");
    }

    let mut thumbs = picker::ThumbCache::default();
    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
        if msg.message == WM_TOGGLE_PICKER {
            open_picker(&mut thumbs);
            continue;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    LISTENER.store(ptr::null_mut(), Ordering::Relaxed);
    windows_sys::Win32::System::DataExchange::RemoveClipboardFormatListener(listener);
    DestroyWindow(listener);
}

unsafe fn open_picker(thumbs: &mut picker::ThumbCache) {
    picker::run(thumbs);
}

/// 清單開著時貼上一筆紀錄；清單不關閉，可以連續貼。
pub(crate) unsafe fn paste_entry(id: u64, target: HWND) {
    if let Err(e) = put_on_clipboard(id) {
        log::warn!("Clipboard paste: {e}");
        return;
    }
    // 焦點從未離開原視窗；若使用者已切到別的視窗就只放進剪貼簿。
    if !target.is_null() && GetForegroundWindow() == target {
        send_paste();
    }
}

/// 只做一件事：掛上 Win+V 鍵盤掛鉤並保持訊息迴圈暢通，確保掛鉤永遠即時回應。
unsafe fn run_hook() {
    let hinstance = GetModuleHandleW(ptr::null());
    let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(win_v_hook), hinstance, 0);
    if hook.is_null() {
        log::error!("Clipboard hotkey {HOTKEY_LABEL} hook failed");
        crate::toast::show_clipboard_hotkey_failed(HOTKEY_LABEL);
        return;
    }
    log::info!("Clipboard history ready ({HOTKEY_LABEL})");
    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    UnhookWindowsHookEx(hook);
}

unsafe extern "system" fn win_v_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(lparam as *const KBDLLHOOKSTRUCT);
        if k.vkCode == u32::from(b'V') && k.flags & LLKHF_INJECTED == 0 {
            match wparam as u32 {
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let win = |vk: VIRTUAL_KEY| GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0;
                    if win(VK_LWIN) || win(VK_RWIN) {
                        let listener = LISTENER.load(Ordering::Relaxed);
                        if listener.is_null() || PostMessageW(listener, WM_TOGGLE_PICKER, 0, 0) == 0
                        {
                            return CallNextHookEx(ptr::null_mut(), code, wparam, lparam);
                        }
                        V_SWALLOWED.store(true, Ordering::Relaxed);
                        let mask = [key_input(MASK_KEY, false), key_input(MASK_KEY, true)];
                        SendInput(2, mask.as_ptr(), std::mem::size_of::<INPUT>() as i32);

                        return 1;
                    }
                }
                WM_KEYUP | WM_SYSKEYUP => {
                    if V_SWALLOWED.swap(false, Ordering::Relaxed) {
                        return 1;
                    }
                }
                _ => {}
            }
        }
    }
    CallNextHookEx(ptr::null_mut(), code, wparam, lparam)
}

pub(crate) fn request_remove(id: u64) {
    send(Job::Remove(id));
}
