// 模擬當機的輔助程序
#[test]
fn crash_probe() {
    let Some(mode) = std::env::var_os("CAPTURE_CRASH_PROBE") else {
        return;
    };
    init_file(Path::new(&std::env::var_os("CAPTURE_CRASH_LOG").unwrap())).unwrap();
    log::error!("錯誤紀錄測試");
    if mode == "panic" {
        panic!("當機紀錄測試");
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Diagnostics::Debug::*;
        SetErrorMode(SEM_NOGPFAULTERRORBOX);
        RaiseException(0xC0000005, 1, 2, [1usize, 0x1234].as_ptr());
    }
}

// 系統異常退出前留下紀錄
#[cfg(windows)]
#[test]
fn native_exception_is_saved_before_process_exits() {
    check_crash("native", "WINDOWS_EXCEPTION: code=0xC0000005");
}

// 程式出錯退出前留下紀錄
#[test]
fn panic_is_saved_before_process_exits() {
    check_crash("panic", "當機紀錄測試");
}
