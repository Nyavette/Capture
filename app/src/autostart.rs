use std::io::Write;
use std::path::Path;
use std::ptr;

use windows::core::HRESULT;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};

use crate::platform::windows::wide;

const TASK_NAME: &str = "Capture";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

enum TaskOperation<'a> {
    Create(&'a Path),
    Delete,
}

impl TaskOperation<'_> {
    fn arguments(&self, task_name: &str) -> String {
        match self {
            Self::Create(path) => format!(
                "/Create /TN {task_name} /XML \"{}\" /F /HRESULT",
                path.display()
            ),
            Self::Delete => format!("/Delete /TN {task_name} /F /HRESULT"),
        }
    }

    fn result(&self, code: u32) -> Result<(), String> {
        let missing_task = matches!(self, Self::Delete)
            && code == HRESULT::from_win32(ERROR_FILE_NOT_FOUND).0 as u32;
        if code == 0 || missing_task {
            return Ok(());
        }
        let message = HRESULT(code as i32).message();
        Err(format!("排程失敗 (0x{code:08X}): {}", message.trim()))
    }
}

fn run_schtasks_elevated(operation: TaskOperation<'_>) -> Result<(), String> {
    let verb = wide("runas");
    let system_root =
        std::env::var("SystemRoot").map_err(|e| format!("無法取得 Windows 路徑: {e}"))?;
    let file = wide(&format!("{system_root}\\System32\\schtasks.exe"));
    let args = operation.arguments(TASK_NAME);
    let params = wide(&args);
    log::info!("schtasks {args}");
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: params.as_ptr(),
        nShow: 0, // SW_HIDE
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut info) == 0 {
            return Err(format!("無法取得管理員權限: {}", GetLastError()));
        }
        if info.hProcess.is_null() {
            return Err("無法取得排程指令的執行狀態".into());
        }
        let wait = WaitForSingleObject(info.hProcess, 10_000);
        let mut code = 0;
        let result = if wait == WAIT_OBJECT_0 {
            if GetExitCodeProcess(info.hProcess, &mut code) == 0 {
                Err(format!("無法讀取排程指令結果: {}", GetLastError()))
            } else {
                operation.result(code)
            }
        } else {
            Err(format!("等待排程指令失敗: {wait}"))
        };
        CloseHandle(info.hProcess);
        if let Err(ref error) = result {
            log::error!("autostart: {error}");
        }
        result
    }
}

/// 排程任務才是實際的開機啟動機制：Capture 的 manifest 要求管理員權限，
/// Windows 登入時會略過需要提權的 Run 機碼項目，因此不以 Run 機碼判斷。
/// Capture 以管理員身分執行，可直接檢查工作排程器的任務定義檔。
pub fn is_enabled() -> bool {
    std::env::var_os("SystemRoot").is_some_and(|root| {
        Path::new(&root)
            .join("System32")
            .join("Tasks")
            .join(TASK_NAME)
            .is_file()
    })
}

pub fn enable() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let exe_str = exe.to_string_lossy().to_string();

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let task_path = std::env::temp_dir().join(format!(
        "capture-autostart-{}-{nonce}.xml",
        std::process::id()
    ));
    let mut task_file =
        std::fs::File::create_new(&task_path).map_err(|e| format!("無法建立排程定義: {e}"))?;
    let result = task_file.write_all(task_xml(&exe_str).as_bytes());
    drop(task_file);
    let result = result
        .map_err(|e| format!("無法寫入排程定義: {e}"))
        .and_then(|()| run_schtasks_elevated(TaskOperation::Create(&task_path)));
    if let Err(e) = std::fs::remove_file(&task_path) {
        log::warn!("Schedule XML cleanup: {e}");
    }
    result?;
    // 舊版另寫的 Run 機碼無法啟動需要提權的程式，順手清除。
    remove_legacy_run_entry()?;
    log::info!("autostart enabled: {exe_str}");
    Ok(())
}

fn task_xml(exe: &str) -> String {
    let exe = exe
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers><LogonTrigger><Enabled>true</Enabled></LogonTrigger></Triggers>
  <Principals><Principal id="Author">
    <LogonType>InteractiveToken</LogonType>
    <RunLevel>HighestAvailable</RunLevel>
  </Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
  </Settings>
  <Actions Context="Author"><Exec><Command>{exe}</Command><Arguments>--autostart</Arguments></Exec></Actions>
</Task>"#
    )
}

pub fn disable() -> Result<(), String> {
    run_schtasks_elevated(TaskOperation::Delete)?;
    remove_legacy_run_entry()?;
    log::info!("autostart disabled");
    Ok(())
}

fn remove_legacy_run_entry() -> Result<(), String> {
    let sub = wide(RUN_KEY);
    let mut hkey: HKEY = ptr::null_mut();
    let ret =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_SET_VALUE, &mut hkey) };
    if ret == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if ret != ERROR_SUCCESS {
        return Err(format!(
            "無法開啟自動啟動設定: {}",
            std::io::Error::from_raw_os_error(ret as i32)
        ));
    }
    let name = wide(TASK_NAME);
    let ret = unsafe { RegDeleteValueW(hkey, name.as_ptr()) };
    unsafe { RegCloseKey(hkey) };
    if ret != ERROR_SUCCESS && ret != ERROR_FILE_NOT_FOUND {
        return Err(format!(
            "無法移除自動啟動設定: {}",
            std::io::Error::from_raw_os_error(ret as i32)
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    include!("../tests/3_tests/autostart.tests.rs");

    include!("../tests/1_tests/autostart.tests.rs");
}
