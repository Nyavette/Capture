use crate::platform::windows::wide;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "CaptureHotkeyWnd";
pub const TITLE: &str = "Nyavette.Capture.v1";
pub const TAKE_OVER: u32 = WM_APP + 41;
const TIMEOUT: u32 = 10_000;
static REQUEST: AtomicU32 = AtomicU32::new(0);

// 只在主迴圈處理退出，避免在截圖或視窗回呼中重入參考板儲存流程。
pub fn request_exit(tick: u32) {
    REQUEST.store(tick, Ordering::Relaxed);
}

pub fn take_exit_request() -> bool {
    let tick = REQUEST.swap(0, Ordering::Relaxed);
    tick != 0 && unsafe { GetTickCount() }.wrapping_sub(tick) < TIMEOUT
}

pub struct Startup(OwnedHandle);

impl Drop for Startup {
    fn drop(&mut self) {
        unsafe { ReleaseMutex(self.0.as_raw_handle()) };
    }
}

fn handle(raw: HANDLE) -> io::Result<OwnedHandle> {
    if raw.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
    }
}

// 從尋找舊視窗到新快捷鍵註冊完成都持有鎖，避免同時啟動時兩邊都看不到對方。
pub fn begin(automatic: bool) -> io::Result<Option<Startup>> {
    unsafe {
        let name = wide(r"Local\Nyavette.Capture.Startup");
        let mutex = handle(CreateMutexW(null_mut(), 0, name.as_ptr()))?;
        match WaitForSingleObject(mutex.as_raw_handle(), TIMEOUT) {
            WAIT_OBJECT_0 | WAIT_ABANDONED => (),
            WAIT_TIMEOUT => return Err(io::ErrorKind::TimedOut.into()),
            _ => return Err(io::Error::last_os_error()),
        }
        let guard = Startup(mutex);
        let class = wide(CLASS);
        let find =
            |title: &[u16]| FindWindowExW(HWND_MESSAGE, null_mut(), class.as_ptr(), title.as_ptr());
        let current = find(&wide(TITLE));
        let old = if current.is_null() {
            find(&class)
        } else {
            current
        };
        if old.is_null() {
            return Ok(Some(guard));
        }
        if automatic {
            return Ok(None);
        }

        let mut pid = 0;
        let thread = GetWindowThreadProcessId(old, &mut pid);
        let process = handle(OpenProcess(PROCESS_SYNCHRONIZE, 0, pid))?;
        let sent = if current.is_null() {
            // 0.1.4/0.1.5 尚無接管訊息。只向同一程序、同一 UI 執行緒的
            // tray-icon 視窗發送舊版唯一的選單項目「結束」(muda 0.17)。
            let tray_class = wide("tray_icon_app");
            let mut tray = null_mut();
            loop {
                tray = FindWindowExW(null_mut(), tray, tray_class.as_ptr(), std::ptr::null());
                if tray.is_null() {
                    return Err(io::ErrorKind::NotFound.into());
                }
                let mut owner = 0;
                if GetWindowThreadProcessId(tray, &mut owner) == thread && owner == pid {
                    break PostMessageW(tray, WM_COMMAND, 1001, 0);
                }
            }
        } else {
            PostMessageW(old, TAKE_OVER, GetTickCount().max(1) as usize, 0)
        };
        if sent == 0 {
            return Err(io::Error::last_os_error());
        }
        match WaitForSingleObject(process.as_raw_handle(), TIMEOUT) {
            WAIT_OBJECT_0 => Ok(Some(guard)),
            WAIT_TIMEOUT => Err(io::ErrorKind::TimedOut.into()),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    include!("../tests/0_tests/instance.tests.rs");
}
