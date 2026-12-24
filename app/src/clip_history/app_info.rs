//! 來源程式名稱與當地時間（Win32）。

use std::path::{Path, PathBuf};
use std::ptr;

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, SYSTEMTIME};
use windows_sys::Win32::Storage::FileSystem::{
    FileTimeToLocalFileTime, GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows_sys::Win32::System::DataExchange::GetClipboardOwner;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::System::Time::FileTimeToSystemTime;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::platform::windows::wide;

/// 剪貼簿擁有者（抓不到就用前景視窗）所屬程式的完整路徑。
pub fn clipboard_source() -> Option<PathBuf> {
    unsafe {
        let mut hwnd = GetClipboardOwner();
        if hwnd.is_null() {
            hwnd = GetForegroundWindow();
        }
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

/// 程式的顯示名稱：優先用檔案內的「描述」（例如 Google Chrome），沒有就用檔名。
pub fn display_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    match file_description(path) {
        Some(desc) if !desc.trim().is_empty() && desc.chars().count() <= 40 => {
            desc.trim().to_owned()
        }
        _ => stem,
    }
}

fn file_description(path: &Path) -> Option<String> {
    unsafe {
        let wpath = wide(&path.to_string_lossy());
        let size = GetFileVersionInfoSizeW(wpath.as_ptr(), ptr::null_mut());
        if size == 0 || size > 16 * 1024 * 1024 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(wpath.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let mut ptr_out: *mut core::ffi::c_void = ptr::null_mut();
        let mut len = 0u32;
        let words = |p: *mut core::ffi::c_void, n: usize| -> Option<&[u16]> {
            let start = (p as usize).checked_sub(data.as_ptr() as usize)?;
            let bytes = data.get(start..start.checked_add(n.checked_mul(2)?)?)?;
            // SAFETY: bounds are checked against the owned version buffer.
            if !bytes.as_ptr().cast::<u16>().is_aligned() {
                return None;
            }
            Some(std::slice::from_raw_parts(bytes.as_ptr().cast::<u16>(), n))
        };
        let translation = wide("\\VarFileInfo\\Translation");
        let mut lang_cp = vec![(0x0409u16, 0x04B0u16)];
        if VerQueryValueW(
            data.as_ptr().cast(),
            translation.as_ptr(),
            &mut ptr_out,
            &mut len,
        ) != 0
            && len >= 4
        {
            let pairs = words(ptr_out, (len / 2) as usize)?;
            lang_cp = pairs.chunks_exact(2).map(|p| (p[0], p[1])).collect();
        }
        for (lang, cp) in lang_cp {
            let key = wide(&format!(
                "\\StringFileInfo\\{lang:04x}{cp:04x}\\FileDescription"
            ));
            if VerQueryValueW(data.as_ptr().cast(), key.as_ptr(), &mut ptr_out, &mut len) != 0
                && len > 0
            {
                let chars = words(ptr_out, len as usize)?;
                let end = chars.iter().position(|&c| c == 0).unwrap_or(chars.len());
                return Some(String::from_utf16_lossy(&chars[..end]));
            }
        }
        None
    }
}

/// Unix 秒 → 當地時間 (年, 月, 日, 時, 分)。
pub fn local_time(unix: u64) -> Option<(u16, u16, u16, u16, u16)> {
    // FILETIME：從 1601 年起算、每 100 奈秒一格。
    let ticks = unix.checked_add(11_644_473_600)?.checked_mul(10_000_000)?;
    let utc = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    unsafe {
        let mut local: FILETIME = std::mem::zeroed();
        let mut st: SYSTEMTIME = std::mem::zeroed();
        if FileTimeToLocalFileTime(&utc, &mut local) == 0
            || FileTimeToSystemTime(&local, &mut st) == 0
        {
            return None;
        }
        Some((st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute))
    }
}
