// 刪除不存在的排程也能成功
#[test]
fn deleting_an_absent_task_succeeds() {
    let task_name = format!(
        "Capture-autostart-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let operation = TaskOperation::Delete;
    let output = std::process::Command::new(
        Path::new(&std::env::var_os("SystemRoot").unwrap()).join("System32/schtasks.exe"),
    )
    .raw_arg(operation.arguments(&task_name))
    .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
    .output()
    .unwrap();
    let code = output.status.code().unwrap() as u32;
    assert_eq!(code, HRESULT::from_win32(ERROR_FILE_NOT_FOUND).0 as u32);
    assert_eq!(operation.result(code), Ok(()));
}
