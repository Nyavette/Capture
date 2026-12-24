use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[cfg(windows)]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

// ── Key types ──

macro_rules! define_keys {
    ($( $code:ident => ($vk:literal, $name:literal) ),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Code {
            $( $code ),+
        }

        impl Code {
            pub fn to_vk(self) -> u32 {
                match self {
                    $( Code::$code => $vk ),+
                }
            }
        }

        pub fn vk_to_code(vk: u32) -> Option<Code> {
            match vk {
                $( $vk => Some(Code::$code), )+
                _ => None,
            }
        }

        pub fn code_name(code: Code) -> &'static str {
            match code {
                $( Code::$code => $name ),+
            }
        }
    };
}

define_keys! {
    F1 => (0x70, "F1"),
    F2 => (0x71, "F2"),
    F3 => (0x72, "F3"),
    F4 => (0x73, "F4"),
    F5 => (0x74, "F5"),
    F6 => (0x75, "F6"),
    F7 => (0x76, "F7"),
    F8 => (0x77, "F8"),
    F9 => (0x78, "F9"),
    F10 => (0x79, "F10"),
    F11 => (0x7A, "F11"),
    F12 => (0x7B, "F12"),
    KeyA => (0x41, "A"),
    KeyB => (0x42, "B"),
    KeyC => (0x43, "C"),
    KeyD => (0x44, "D"),
    KeyE => (0x45, "E"),
    KeyF => (0x46, "F"),
    KeyG => (0x47, "G"),
    KeyH => (0x48, "H"),
    KeyI => (0x49, "I"),
    KeyJ => (0x4A, "J"),
    KeyK => (0x4B, "K"),
    KeyL => (0x4C, "L"),
    KeyM => (0x4D, "M"),
    KeyN => (0x4E, "N"),
    KeyO => (0x4F, "O"),
    KeyP => (0x50, "P"),
    KeyQ => (0x51, "Q"),
    KeyR => (0x52, "R"),
    KeyS => (0x53, "S"),
    KeyT => (0x54, "T"),
    KeyU => (0x55, "U"),
    KeyV => (0x56, "V"),
    KeyW => (0x57, "W"),
    KeyX => (0x58, "X"),
    KeyY => (0x59, "Y"),
    KeyZ => (0x5A, "Z"),
    Digit0 => (0x30, "0"),
    Digit1 => (0x31, "1"),
    Digit2 => (0x32, "2"),
    Digit3 => (0x33, "3"),
    Digit4 => (0x34, "4"),
    Digit5 => (0x35, "5"),
    Digit6 => (0x36, "6"),
    Digit7 => (0x37, "7"),
    Digit8 => (0x38, "8"),
    Digit9 => (0x39, "9"),
    Space => (0x20, "Space"),
    PrintScreen => (0x2C, "PrtSc"),
    Insert => (0x2D, "Insert"),
    Delete => (0x2E, "Delete"),
    Home => (0x24, "Home"),
    End => (0x23, "End"),
    PageUp => (0x21, "PgUp"),
    PageDown => (0x22, "PgDn"),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modifiers(pub u32);

impl Modifiers {
    pub const CONTROL: Modifiers = Modifiers(1);
    pub const SHIFT: Modifiers = Modifiers(2);
    pub const ALT: Modifiers = Modifiers(4);
    pub const META: Modifiers = Modifiers(8);

    pub const fn empty() -> Self {
        Modifiers(0)
    }
    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl std::ops::BitOrAssign for Modifiers {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

pub struct HotKey {
    pub mods: Modifiers,
    pub key: Code,
}

// ── Global triggered flag ──

static TRIGGERED: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(true);
// 讓剪貼簿執行緒一次讀到完整的已註冊組合，0 表示暫停或未註冊。
static REGISTERED: AtomicU32 = AtomicU32::new(0);

fn shortcut_id(vk: u32, mods: Modifiers) -> u32 {
    (vk << 4) | mods.0
}

pub(crate) fn is_capture_key(vk: u32, down: impl Fn(VIRTUAL_KEY) -> bool) -> bool {
    let registered = REGISTERED.load(Ordering::Relaxed);
    matches_shortcut(registered, vk, down)
}

fn matches_shortcut(registered: u32, vk: u32, down: impl Fn(VIRTUAL_KEY) -> bool) -> bool {
    if registered == 0 || registered >> 4 != vk {
        return false;
    }
    let mut mods = Modifiers::empty();
    if down(VK_CONTROL) {
        mods |= Modifiers::CONTROL;
    }
    if down(VK_SHIFT) {
        mods |= Modifiers::SHIFT;
    }
    if down(VK_MENU) {
        mods |= Modifiers::ALT;
    }
    if down(VK_LWIN) || down(VK_RWIN) {
        mods |= Modifiers::META;
    }
    registered == shortcut_id(vk, mods)
}

/// Called from pump_messages when WM_HOTKEY
/// with our ID is received.
pub fn signal_hotkey() {
    if ACTIVE.load(Ordering::Relaxed) {
        TRIGGERED.store(true, Ordering::Release);
    }
}

const HOTKEY_ID: i32 = 1;

// ── RegisterHotKey helpers ──

#[cfg(windows)]
fn mods_to_win32(mods: Modifiers) -> u32 {
    let mut f: u32 = MOD_NOREPEAT;
    if mods.contains(Modifiers::CONTROL) {
        f |= MOD_CONTROL;
    }
    if mods.contains(Modifiers::SHIFT) {
        f |= MOD_SHIFT;
    }
    if mods.contains(Modifiers::ALT) {
        f |= MOD_ALT;
    }
    if mods.contains(Modifiers::META) {
        f |= MOD_WIN;
    }
    f
}

/// 接收快捷鍵的隱形視窗（只收訊息，不顯示）。
///
/// 快捷鍵若註冊給「執行緒」而非視窗，托盤右鍵選單等系統內建的訊息迴圈
/// 開著時會把它直接丟掉，快捷鍵就沒反應。註冊給視窗後，那些迴圈也會把它
/// 交給這個視窗處理。
#[cfg(windows)]
static HOTKEY_HWND: std::sync::atomic::AtomicPtr<core::ffi::c_void> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

#[cfg(windows)]
unsafe extern "system" fn hotkey_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, EndMenu, WM_HOTKEY};
    if msg == crate::instance::TAKE_OVER {
        crate::instance::request_exit(wparam as u32);
        EndMenu();
        return 0;
    }
    if msg == WM_HOTKEY {
        signal_hotkey();
        // 托盤右鍵選單開著時先把它關掉，主迴圈才能立刻進入截圖。
        EndMenu();
        return 0;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// 取得（必要時建立）接收快捷鍵的視窗；須在主執行緒呼叫。
#[cfg(windows)]
fn hotkey_hwnd() -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, RegisterClassW, HWND_MESSAGE, WNDCLASSW,
    };
    let existing = HOTKEY_HWND.load(Ordering::Relaxed);
    if !existing.is_null() {
        return existing;
    }
    unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let class = crate::platform::windows::wide(crate::instance::CLASS);
        let title = crate::platform::windows::wide(crate::instance::TITLE);
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(hotkey_wndproc);
        wc.hInstance = hinstance;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            log::error!("Hotkey window creation failed; falling back to thread hotkey");
        }
        HOTKEY_HWND.store(hwnd, Ordering::Relaxed);
        hwnd
    }
}

#[cfg(windows)]
fn register(hotkey: &HotKey) -> Result<(), String> {
    let ok = unsafe {
        RegisterHotKey(
            hotkey_hwnd(),
            HOTKEY_ID,
            mods_to_win32(hotkey.mods),
            hotkey.key.to_vk(),
        )
    };
    if ok == 0 {
        Err("RegisterHotKey failed".to_string())
    } else {
        REGISTERED.store(
            shortcut_id(hotkey.key.to_vk(), hotkey.mods),
            Ordering::Relaxed,
        );
        Ok(())
    }
}

#[cfg(windows)]
fn unregister() {
    REGISTERED.store(0, Ordering::Relaxed);
    unsafe {
        UnregisterHotKey(HOTKEY_HWND.load(Ordering::Relaxed), HOTKEY_ID);
    }
}

// ── Config persistence ──

#[derive(serde::Serialize, serde::Deserialize)]
struct HotkeyConfig {
    modifiers: u32,
    vk: u32,
}

fn config_path() -> Option<std::path::PathBuf> {
    let appdata = std::env::var("APPDATA").ok()?;
    Some(
        std::path::PathBuf::from(appdata)
            .join("Nyavette")
            .join("Capture")
            .join("config.json"),
    )
}

/// Missing / corrupt / unreadable config all
/// silently fall back to the default hotkey.
fn load_config() -> Option<HotKey> {
    let path = config_path()?;
    let text = std::fs::read_to_string(path).ok()?;
    let cfg: HotkeyConfig = serde_json::from_str(&text).ok()?;
    let code = vk_to_code(cfg.vk)?;
    Some(HotKey {
        mods: Modifiers(cfg.modifiers & 0xF),
        key: code,
    })
}

fn save_config(hotkey: &HotKey) {
    let Some(path) = config_path() else {
        log::warn!("Config save: APPDATA not set");
        return;
    };
    if let Some(dir) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            log::warn!("Config save: {e}");
            return;
        }
    }
    let cfg = HotkeyConfig {
        modifiers: hotkey.mods.0,
        vk: hotkey.key.to_vk(),
    };
    match serde_json::to_string(&cfg) {
        Ok(json) => {
            let temp = path.with_extension(format!("{}.tmp", std::process::id()));
            if let Err(e) = std::fs::write(&temp, json).and_then(|_| std::fs::rename(&temp, &path))
            {
                log::warn!("Config save: {e}");
            }
        }
        Err(e) => {
            log::warn!("Config save: {e}");
        }
    }
}

// ── HotkeyManager ──

pub enum HotkeyEvent {
    Capture,
    None,
}

pub struct HotkeyManager {
    hotkey: HotKey,
}

impl HotkeyManager {
    pub fn new() -> Result<Self, String> {
        let hotkey = load_config().unwrap_or(HotKey {
            mods: Modifiers::SHIFT,
            key: Code::F2,
        });

        #[cfg(windows)]
        register(&hotkey)?;

        log::info!(
            "Hotkey {} registered OK \
             (RegisterHotKey, UIPI-exempt)",
            hotkey_display(&hotkey)
        );

        Ok(Self { hotkey })
    }

    pub fn rebind(&mut self, modifiers: Modifiers, code: Code) -> Result<(), String> {
        #[cfg(windows)]
        let old = HotKey {
            mods: self.hotkey.mods,
            key: self.hotkey.key,
        };

        #[cfg(windows)]
        unregister();

        self.hotkey = HotKey {
            mods: modifiers,
            key: code,
        };

        #[cfg(windows)]
        if let Err(e) = register(&self.hotkey) {
            // Roll back to the previous hotkey
            // so it keeps working.
            self.hotkey = old;
            match register(&self.hotkey) {
                Ok(()) => {
                    ACTIVE.store(true, Ordering::Relaxed);
                }
                Err(e2) => {
                    log::error!("Hotkey rollback failed: {e2}");
                    ACTIVE.store(false, Ordering::Relaxed);
                }
            }
            return Err(e);
        }

        ACTIVE.store(true, Ordering::Relaxed);
        save_config(&self.hotkey);
        Ok(())
    }

    pub fn is_active(&self) -> bool {
        ACTIVE.load(Ordering::Relaxed)
    }

    /// 錄製新快捷鍵時暫停：真的向系統取消註冊，
    /// 否則按下目前這組鍵會被系統攔走，設定視窗收不到，無法重設成同一組。
    pub fn pause(&mut self) {
        ACTIVE.store(false, Ordering::Relaxed);
        #[cfg(windows)]
        unregister();
    }

    /// 取消錄製時把原本的快捷鍵註冊回去；若已被別的程式搶走，維持未啟用。
    pub fn resume(&mut self) {
        #[cfg(windows)]
        {
            let ok = register(&self.hotkey).is_ok();
            if !ok {
                log::error!("Hotkey re-register after pause failed");
            }
            ACTIVE.store(ok, Ordering::Relaxed);
        }
    }

    pub fn hotkey(&self) -> &HotKey {
        &self.hotkey
    }

    pub fn poll_event(&self) -> HotkeyEvent {
        if TRIGGERED.swap(false, Ordering::AcqRel) {
            return HotkeyEvent::Capture;
        }
        HotkeyEvent::None
    }
}

// ── Display helpers ──

pub fn hotkey_display(hk: &HotKey) -> String {
    let mods = hk.mods;
    let mut parts = Vec::new();
    if mods.contains(Modifiers::CONTROL) {
        parts.push("Ctrl");
    }
    if mods.contains(Modifiers::ALT) {
        parts.push("Alt");
    }
    if mods.contains(Modifiers::SHIFT) {
        parts.push("Shift");
    }
    if mods.contains(Modifiers::META) {
        parts.push("Win");
    }
    parts.push(code_name(hk.key));
    parts.join(" + ")
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("../tests/0_tests/hotkeys.tests.rs");

    include!("../tests/1_tests/hotkeys.tests.rs");
}
