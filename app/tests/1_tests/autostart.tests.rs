// 保留系統的錯誤原因
#[test]
fn task_errors_keep_the_windows_reason() {
    let denied = HRESULT::from_win32(ERROR_ACCESS_DENIED).0 as u32;
    let error = TaskOperation::Delete.result(denied).unwrap_err();
    assert!(error.contains("0x80070005"));
    assert!(error.contains(HRESULT(denied as i32).message().trim()));
    let missing = HRESULT::from_win32(ERROR_FILE_NOT_FOUND).0 as u32;
    assert!(TaskOperation::Create(Path::new("missing.xml"))
        .result(missing)
        .is_err());
}

// 登入排程保留權限與中文路徑
#[test]
fn task_preserves_unlimited_elevated_logon_and_unicode_path() {
    let xml = task_xml(r"C:\截圖 & tools\Capture.exe");
    assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
    assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
    assert!(xml.contains("<LogonType>InteractiveToken</LogonType>"));
    assert!(xml.contains("<LogonTrigger>"));
    assert!(xml.contains("<Arguments>--autostart</Arguments>"));
    assert!(xml.contains(r"<Command>C:\截圖 &amp; tools\Capture.exe</Command>"));
}
