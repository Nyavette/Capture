use std::{
    backtrace::Backtrace,
    fs::{File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};

static CRASH_FILE: OnceLock<File> = OnceLock::new();

pub(crate) fn init() -> io::Result<()> {
    #[cfg(windows)]
    let directory = std::env::var_os("LOCALAPPDATA")
        .map(|root| PathBuf::from(root).join("Nyavette/Capture/logs"));
    let directory = directory.ok_or_else(|| io::Error::other("無法取得使用者紀錄目錄"))?;
    std::fs::create_dir_all(&directory)?;
    init_file(&directory.join("crash.log"))
}

fn init_file(path: &Path) -> io::Result<()> {
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    let logger_file = file.try_clone()?;
    CRASH_FILE
        .set(file)
        .map_err(|_| io::Error::other("當機紀錄已初始化"))?;
    std::panic::set_hook(Box::new(|info| {
        write_entry("PANIC", format_args!("{info}"));
        if let Some(mut file) = CRASH_FILE.get() {
            let _ = file.sync_data();
            let _ = writeln!(file, "{}", Backtrace::force_capture());
            let _ = file.sync_data();
        }
    }));
    #[cfg(windows)]
    unsafe {
        // shortcut: fail-fast、強制結束及斷電不會呼叫此處；需要完整傾印時使用 WER LocalDumps。
        windows_sys::Win32::System::Diagnostics::Debug::SetUnhandledExceptionFilter(Some(
            unhandled_exception,
        ));
    }
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn"))
        .target(env_logger::Target::Pipe(Box::new(logger_file)))
        .write_style(env_logger::WriteStyle::Never)
        .format(|buffer, record| {
            writeln!(
                buffer,
                "[{} pid={}] {}: {}",
                buffer.timestamp_millis(),
                std::process::id(),
                record.level(),
                record.args()
            )
        })
        .try_init()
        .map_err(io::Error::other)?;
    write_entry(
        "START",
        format_args!(
            "version={} exe={:?}",
            env!("CARGO_PKG_VERSION"),
            std::env::current_exe()?
        ),
    );
    Ok(())
}

fn write_entry(kind: &str, details: std::fmt::Arguments<'_>) {
    let Some(mut file) = CRASH_FILE.get() else {
        return;
    };
    #[cfg(windows)]
    {
        let mut time = windows_sys::Win32::Foundation::SYSTEMTIME::default();
        unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTime(&mut time) };
        let _ = writeln!(
            file,
            "[{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z pid={}] {kind}: {details}",
            time.wYear,
            time.wMonth,
            time.wDay,
            time.wHour,
            time.wMinute,
            time.wSecond,
            time.wMilliseconds,
            std::process::id()
        );
    }
}

#[cfg(windows)]
unsafe extern "system" fn unhandled_exception(
    pointers: *const windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS,
) -> i32 {
    if let Some(record) = pointers.as_ref().and_then(|p| p.ExceptionRecord.as_ref()) {
        // 不經過 logger 的鎖，也不在例外處理期間配置記憶體。
        write_entry(
            "WINDOWS_EXCEPTION",
            format_args!(
                "code=0x{:08X} address={:p} parameters={:X?}",
                record.ExceptionCode as u32,
                record.ExceptionAddress,
                &record.ExceptionInformation
                    [..(record.NumberParameters as usize).min(record.ExceptionInformation.len())]
            ),
        );
        if let Some(file) = CRASH_FILE.get() {
            let _ = file.sync_data();
        }
    }
    windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_CONTINUE_SEARCH
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_crash(mode: &str, expected: &str) {
        let path = std::env::temp_dir().join(format!(
            "capture-crash-test-{}-{mode}.log",
            std::process::id()
        ));
        std::fs::write(&path, "既有紀錄\n").unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "diagnostics::tests::crash_probe", "--nocapture"])
            .env("CAPTURE_CRASH_PROBE", mode)
            .env("CAPTURE_CRASH_LOG", &path)
            .output()
            .unwrap();
        let log = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(!output.status.success(), "測試程序應以錯誤狀態結束");
        assert!(log.starts_with("既有紀錄\n"));
        assert!(log.contains("錯誤紀錄測試"), "{log}");
        assert!(log.contains(expected), "{log}");
    }

    include!("../tests/7_tests/diagnostics.tests.rs");
}
