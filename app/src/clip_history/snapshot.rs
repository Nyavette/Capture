//! 剪貼簿的圖片由 Windows 管理，只將完整讀回的副本交給背景解碼。
use std::ffi::c_void;
use windows_sys::Win32::System::{
    DataExchange::{GetClipboardData, GetClipboardSequenceNumber},
    Diagnostics::Debug::ReadProcessMemory,
    Memory::{GlobalLock, GlobalSize, GlobalUnlock},
    Ole::CF_DIB,
    Threading::GetCurrentProcess,
};

const MAX_DIB_BYTES: usize = 256 * 1024 * 1024;

pub(super) fn read_dib(_clipboard: &clipboard_win::Clipboard) -> Option<Vec<u8>> {
    if !clipboard_win::raw::is_format_avail(CF_DIB as u32) {
        return None;
    }
    unsafe {
        // 僅要求一次資料，避免延遲提供圖片的程式在查大小及讀取時回傳不同資料。
        let handle = GetClipboardData(CF_DIB as u32);
        if handle.is_null() {
            return None;
        }
        let seq = GetClipboardSequenceNumber();
        let src = GlobalLock(handle);
        if src.is_null() {
            return None;
        }
        let bytes = copy_snapshot(src, GlobalSize(handle));
        GlobalUnlock(handle);
        if seq != GetClipboardSequenceNumber() {
            return None;
        }
        bytes
    }
}

fn copy_snapshot(src: *const c_void, size: usize) -> Option<Vec<u8>> {
    if src.is_null() || !(40..=MAX_DIB_BYTES).contains(&size) {
        return None;
    }
    let mut bytes = Vec::<u8>::new();
    bytes.try_reserve_exact(size).ok()?;
    let mut copied = 0;
    // GlobalLock 不能保證整段來源一直可讀。讓系統檢查並複製，失效或只讀到一部分
    // 時丟棄副本，絕不直接解參考外部資料，也不讓解碼器看到未初始化的內容。
    unsafe {
        if ReadProcessMemory(
            GetCurrentProcess(),
            src,
            bytes.as_mut_ptr().cast(),
            size,
            &mut copied,
        ) == 0
            || copied != size
        {
            return None;
        }
        bytes.set_len(copied);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Memory::{
        VirtualAlloc, VirtualFree, VirtualProtect, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE,
        PAGE_NOACCESS, PAGE_READWRITE,
    };

    include!("../../tests/0_tests/clip_history.snapshot.tests.rs");
}
