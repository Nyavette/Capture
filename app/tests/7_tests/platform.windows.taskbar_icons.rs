use std::{io, ptr};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_NO_MORE_FILES, HWND, INVALID_HANDLE_VALUE, LPARAM},
    System::Diagnostics::ToolHelp::*,
    UI::{Shell::ExtractIconExW, WindowsAndMessaging::*},
};

// 即使正式版以管理員身分啟動，仍能用行程快照辨認它的視窗。
fn capture_pids() -> Vec<u32> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        assert_ne!(
            snapshot,
            INVALID_HANDLE_VALUE,
            "{}",
            io::Error::last_os_error()
        );
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ids = Vec::new();
        let mut found = Process32FirstW(snapshot, &mut entry);
        while found != 0 {
            let name = entry
                .szExeFile
                .split(|&c| c == 0)
                .next()
                .unwrap_or_default();
            if String::from_utf16_lossy(name).eq_ignore_ascii_case("Capture.exe") {
                ids.push(entry.th32ProcessID);
            }
            found = Process32NextW(snapshot, &mut entry);
        }
        let error = io::Error::last_os_error();
        CloseHandle(snapshot);
        assert_eq!(
            error.raw_os_error(),
            Some(ERROR_NO_MORE_FILES as i32),
            "讀取行程清單失敗：{error}"
        );
        ids
    }
}

struct Windows {
    pids: Vec<u32>,
    visible: Vec<(HWND, String)>,
}

unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> i32 {
    let windows = &mut *(data as *mut Windows);
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if !windows.pids.contains(&pid) || IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if style & WS_EX_TOOLWINDOW != 0
        || (!GetWindow(hwnd, GW_OWNER).is_null() && style & WS_EX_APPWINDOW == 0)
    {
        return 1;
    }
    let mut name = [0; 256];
    let len = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32);
    let class = String::from_utf16_lossy(&name[..len as usize]);
    if class.starts_with("Capture") {
        windows.visible.push((hwnd, class));
    }
    1
}

fn check_exe() {
    let path = super::wide(concat!(env!("CARGO_MANIFEST_DIR"), "/../Capture.exe"));
    unsafe {
        let (mut big, mut small) = (ptr::null_mut(), ptr::null_mut());
        let count = ExtractIconExW(path.as_ptr(), 0, &mut big, &mut small, 1);
        for icon in [big, small] {
            if !icon.is_null() {
                DestroyIcon(icon);
            }
        }
        assert!(
            count != 0 && count != u32::MAX && !big.is_null() && !small.is_null(),
            "無法從 Capture.exe 讀取大圖示和小圖示，請先執行 app/build/build.bat"
        );
    }
    println!("沒有可見視窗，僅確認 Capture.exe 內的大、小圖示可讀取，未驗證工作列顯示。");
}

// 有視窗時必須檢查視窗本身，不可用檔案裡的圖示掩蓋錯誤。
#[test]
#[ignore = "由七天排程檢查正式版視窗或 Capture.exe"]
fn taskbar_icons_are_set() {
    let mut windows = Windows {
        pids: capture_pids(),
        visible: Vec::new(),
    };
    unsafe {
        assert_ne!(EnumWindows(Some(collect), (&raw mut windows) as LPARAM), 0);
        if let Ok(class) = std::env::var("CAPTURE_TEST_WINDOW_CLASS") {
            windows.visible.retain(|(_, name)| name == &class);
            assert!(!windows.visible.is_empty(), "找不到指定的視窗 {class}");
        }
        if windows.visible.is_empty() {
            return check_exe();
        }
        let default = LoadIconW(ptr::null_mut(), IDI_APPLICATION) as usize;
        let mut failures = Vec::new();
        for (hwnd, class) in windows.visible {
            for (label, kind, index) in [
                ("大圖示", ICON_BIG, GCLP_HICON),
                ("小圖示", ICON_SMALL2, GCLP_HICONSM),
            ] {
                let mut icon = 0;
                let sent = SendMessageTimeoutW(
                    hwnd,
                    WM_GETICON,
                    kind as usize,
                    0,
                    SMTO_ABORTIFHUNG,
                    1000,
                    &mut icon,
                );
                assert_ne!(
                    sent,
                    0,
                    "無法讀取 {class} 的{label}：{}",
                    io::Error::last_os_error()
                );
                if icon == 0 {
                    icon = GetClassLongPtrW(hwnd, index);
                }
                if icon == 0 || icon == default {
                    failures.push(format!("{class} 的{label}未指定或使用 Windows 預設圖示"));
                } else {
                    println!("通過：{class} 的{label}已設定。");
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("、"));
    }
}
