//! 高精度識別的檔案：存放位置、下載、檢查、刪除，以及載入執行元件。
//!
//! 檔案放在 GitHub Release，下載後逐一比對 SHA-256，避免收到損壞或被竄改的檔案。

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use sha2::{Digest, Sha256};

/// 換版時改這個標籤與下方清單，舊版資料夾不會被誤用。
const RELEASE_TAG: &str = "ocr-v1";
const RELEASE_BASE_URL: &str = "https://github.com/Nyavette/Capture/releases/download";

struct ModelFile {
    name: &'static str,
    size: u64,
    sha256: &'static str,
}

/// 先載入 C++ 執行階段，再載入識別元件本體。
const FILES: [ModelFile; 6] = [
    ModelFile {
        name: "vcruntime140_1.dll",
        size: 50_112,
        sha256: "a7146c08f89fe5b04541ab507cdb59ff7b44534d4ba3c668a426c6450a03434e",
    },
    ModelFile {
        name: "msvcp140.dll",
        size: 643_512,
        sha256: "7c26614e1d733892c2deac7e245ce115504b1d80592dd0a01b08e3e5a55f89ca",
    },
    ModelFile {
        name: "msvcp140_1.dll",
        size: 35_768,
        sha256: "206c931bf90fdad8816de3b5e2ef80b2bcaa9406c89ecc05fe6fddffe251e982",
    },
    ModelFile {
        name: "onnxruntime.dll",
        size: 22_668_640,
        sha256: "443c0065fcdba17618ddef05050308f4b471893c5c7da0337d6957c9073ad8a7",
    },
    ModelFile {
        name: "PP-OCRv6_det_small.onnx",
        size: 9_929_594,
        sha256: "090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f",
    },
    ModelFile {
        name: "PP-OCRv6_rec_small.onnx",
        size: 21_234_383,
        sha256: "6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884",
    },
];
const RUNTIME_DEPENDENCIES: [&str; 3] = ["vcruntime140_1.dll", "msvcp140.dll", "msvcp140_1.dll"];
const RUNTIME_LIBRARY: &str = "onnxruntime.dll";
const DET_MODEL: &str = "PP-OCRv6_det_small.onnx";
const REC_MODEL: &str = "PP-OCRv6_rec_small.onnx";
/// 刪除時檔案被占用（執行元件已載入）會留下這個標記，下次啟動再清掉。
const REMOVED_MARKER: &str = "removed";

fn download_size_bytes() -> u64 {
    FILES.iter().map(|file| file.size).sum()
}

pub fn download_size_mb() -> u64 {
    download_size_bytes().div_ceil(1024 * 1024)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    NotInstalled,
    Downloading { percent: u8 },
    Installed,
}

enum Download {
    Idle,
    Running { done: u64 },
}

static DOWNLOAD: Mutex<Download> = Mutex::new(Download::Idle);
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

/// 最近一次下載失敗的原因（成功或重新開始下載後清除）。
pub fn last_error() -> Option<String> {
    LAST_ERROR.lock().unwrap().clone()
}

fn install_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(root) = std::env::var_os("CAPTURE_TEST_ROOT") {
        return Some(PathBuf::from(root).join(RELEASE_TAG));
    }
    Some(
        dirs::data_local_dir()?
            .join("Nyavette")
            .join("Capture")
            .join(RELEASE_TAG),
    )
}

pub fn status() -> Status {
    if let Download::Running { done } = *DOWNLOAD.lock().unwrap() {
        return Status::Downloading {
            percent: (done * 100 / download_size_bytes()).min(99) as u8,
        };
    }
    if installed() {
        Status::Installed
    } else {
        Status::NotInstalled
    }
}

/// 尚未下載、也不在下載中：識別結果旁提示可以下載。
pub fn should_offer_download() -> bool {
    status() == Status::NotInstalled
}

/// 狀態查詢只讀大小，下載與引擎載入時分別驗證完整內容。
pub fn installed() -> bool {
    install_dir().is_some_and(|dir| installed_in(&dir))
}

fn installed_in(dir: &Path) -> bool {
    !dir.join(REMOVED_MARKER).exists()
        && FILES
            .iter()
            .all(|file| fs::metadata(dir.join(file.name)).is_ok_and(|meta| meta.len() == file.size))
}

pub(super) fn model_paths() -> Option<(PathBuf, PathBuf)> {
    let dir = install_dir()?;
    Some((dir.join(DET_MODEL), dir.join(REC_MODEL)))
}

/// 開始背景下載；已在下載或已安裝時不做事。完成或失敗時呼叫 `finished`。
pub fn start_download<F>(finished: F)
where
    F: FnOnce(Result<(), String>) + Send + 'static,
{
    {
        let mut state = DOWNLOAD.lock().unwrap();
        if matches!(*state, Download::Running { .. }) || installed() {
            return;
        }
        *state = Download::Running { done: 0 };
        *LAST_ERROR.lock().unwrap() = None;
    }
    let spawned = std::thread::Builder::new()
        .name("capture-ocr-download".into())
        .spawn(move || {
            let result = match install_dir() {
                Some(dir) => {
                    let base = format!("{RELEASE_BASE_URL}/{RELEASE_TAG}");
                    download_into(&dir, &base, |done| {
                        if let Download::Running { done: shown } = &mut *DOWNLOAD.lock().unwrap() {
                            *shown = done;
                        }
                    })
                }
                None => {
                    Err(crate::language::tr("找不到使用者資料夾", "User folder not found").into())
                }
            };
            if let Err(error) = &result {
                log::error!("OCR model download failed: {error}");
                *LAST_ERROR.lock().unwrap() = Some(error.clone());
            }
            *DOWNLOAD.lock().unwrap() = Download::Idle;
            finished(result);
        });
    if let Err(e) = spawned {
        log::error!("OCR worker: {e}");
        *LAST_ERROR.lock().unwrap() = Some(e.to_string());
        *DOWNLOAD.lock().unwrap() = Download::Idle;
    }
}

/// 逐一下載缺少或不符的檔案到 `dir`；`progress` 收到累計完成的位元組數。
fn download_into(dir: &Path, base_url: &str, mut progress: impl FnMut(u64)) -> Result<(), String> {
    purge_marked(dir);
    if dir.join(REMOVED_MARKER).exists() {
        return Err("舊檔案仍在使用中，請重新啟動 Capture 後再下載".into());
    }
    fs::create_dir_all(dir).map_err(|e| format!("無法建立資料夾：{e}"))?;
    let mut done = 0u64;
    for file in &FILES {
        let target = dir.join(file.name);
        if file_matches(&target, file) {
            done += file.size;
            continue;
        }
        let url = format!("{base_url}/{}", file.name);
        let partial = dir.join(format!("{}.part", file.name));
        let result = download_file(&url, &partial, file, |bytes| progress(done + bytes));
        if let Err(error) = result {
            let _ = fs::remove_file(&partial);
            return Err(error);
        }
        fs::rename(&partial, &target).map_err(|e| format!("無法儲存 {}：{e}", file.name))?;
        done += file.size;
    }
    Ok(())
}

fn file_matches(path: &Path, file: &ModelFile) -> bool {
    let Ok(mut handle) = File::open(path) else {
        return false;
    };
    verify_handle(&mut handle, file)
}

fn verify_handle(handle: &mut File, file: &ModelFile) -> bool {
    if handle.metadata().map(|m| m.len()).ok() != Some(file.size) {
        return false;
    }
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        match handle.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buffer[..n]),
            Err(_) => return false,
        }
    }
    hex(&hasher.finalize()) == file.sha256
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 下載到暫存檔，邊寫邊算 SHA-256；大小或內容不符就回報錯誤。
fn download_file(
    url: &str,
    target: &Path,
    file: &ModelFile,
    mut progress: impl FnMut(u64),
) -> Result<(), String> {
    let mut output = File::create(target).map_err(|e| format!("無法寫入 {}：{e}", file.name))?;
    let mut hasher = Sha256::new();
    let mut received = 0u64;
    http_get(url, |chunk| {
        received += chunk.len() as u64;
        if received > file.size {
            return Err(format!("{} 大小不符", file.name));
        }
        hasher.update(chunk);
        output
            .write_all(chunk)
            .map_err(|e| format!("無法寫入 {}：{e}", file.name))?;
        progress(received);
        Ok(())
    })?;
    if received != file.size || hex(&hasher.finalize()) != file.sha256 {
        return Err(format!("{} 檔案內容不符，已捨棄", file.name));
    }
    output
        .sync_all()
        .map_err(|e| format!("無法寫入 {}：{e}", file.name))
}

#[cfg(windows)]
fn http_get(
    url: &str,
    mut on_chunk: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    use windows_sys::Win32::Networking::WinInet::*;

    struct Handle(*mut core::ffi::c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { InternetCloseHandle(self.0) };
        }
    }

    let agent = crate::platform::windows::wide("Capture");
    let url_w = crate::platform::windows::wide(url);
    unsafe {
        let session = InternetOpenW(
            agent.as_ptr(),
            INTERNET_OPEN_TYPE_PRECONFIG,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        if session.is_null() {
            return Err("無法連上網路".into());
        }
        let session = Handle(session);
        let request = InternetOpenUrlW(
            session.0,
            url_w.as_ptr(),
            std::ptr::null(),
            0,
            INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE,
            0,
        );
        if request.is_null() {
            return Err("無法連上下載伺服器，請確認網路連線".into());
        }
        let request = Handle(request);
        let mut status = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        if HttpQueryInfoW(
            request.0,
            HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER,
            (&mut status as *mut u32).cast(),
            &mut size,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(format!(
                "無法讀取下載狀態：{}",
                std::io::Error::last_os_error()
            ));
        }
        if status != 200 {
            return Err(format!("下載伺服器回應錯誤（{status}）"));
        }
        let mut buffer = vec![0u8; 1 << 16];
        loop {
            let mut read = 0u32;
            if InternetReadFile(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            ) == 0
            {
                return Err("下載中斷，請稍後再試".into());
            }
            if read == 0 {
                return Ok(());
            }
            on_chunk(&buffer[..read as usize])?;
        }
    }
}

/// 刪除已下載的檔案。執行元件已載入時無法立刻刪，改留標記，下次啟動再清。
pub fn remove() -> Result<(), String> {
    let dir = install_dir().ok_or(crate::language::tr(
        "找不到使用者資料夾",
        "User folder not found",
    ))?;
    if !dir.exists() {
        return Ok(());
    }
    if fs::remove_dir_all(&dir).is_ok() {
        return Ok(());
    }
    fs::write(dir.join(REMOVED_MARKER), b"")
        .map_err(|e| crate::localized_format!("刪除失敗：{e}", "Deletion failed: {e}"))
}

/// 程式啟動時呼叫：清掉上次標記刪除但當時被占用的檔案。
pub fn purge_if_marked() {
    if let Some(dir) = install_dir() {
        purge_marked(&dir);
    }
}

fn purge_marked(dir: &Path) {
    if dir.join(REMOVED_MARKER).exists() {
        if let Err(e) = fs::remove_dir_all(dir) {
            log::warn!("OCR cleanup: {e}");
        }
    }
}

/// Hold read-only handles until both sessions are initialized. A same-sized
/// replacement cannot be written or renamed between verification and loading.
pub(super) fn verified_files(det: &Path, rec: &Path) -> Result<Vec<File>, String> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
    let dir = install_dir().ok_or(crate::language::tr(
        "找不到使用者資料夾",
        "User folder not found",
    ))?;
    if det != dir.join(DET_MODEL) || rec != dir.join(REC_MODEL) {
        return Err("模型路徑不符".into());
    }
    FILES
        .iter()
        .map(|spec| {
            let mut f = File::options()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(dir.join(spec.name))
                .map_err(|e| format!("讀取 {} 失敗：{e}", spec.name))?;
            if !verify_handle(&mut f, spec) {
                return Err(format!("{} 驗證失敗，請重新下載", spec.name));
            }
            Ok(f)
        })
        .collect()
}

/// 識別元件整個程式只能載入一次。
pub(super) fn environment() -> Result<&'static ort::environment::Environment, String> {
    static ENVIRONMENT: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();
    ENVIRONMENT
        .get_or_init(|| {
            let dir = install_dir().ok_or(crate::language::tr(
                "找不到使用者資料夾",
                "User folder not found",
            ))?;
            #[cfg(windows)]
            preload_runtime_dependencies(&dir)?;
            ort::init_from(dir.join(RUNTIME_LIBRARY))
                .map_err(|e| format!("載入高精度識別元件失敗：{e}"))?
                .with_name("capture")
                .build()
                .map_err(|e| format!("啟動高精度識別元件失敗：{e}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// 系統沒裝 C++ 執行階段時，改用一起下載的那份。
#[cfg(windows)]
fn preload_runtime_dependencies(dir: &Path) -> Result<(), String> {
    use windows_sys::Win32::System::LibraryLoader::{
        LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    // Keep successful loads alive for the process-wide ORT environment.
    for name in RUNTIME_DEPENDENCIES {
        let by_name = crate::platform::windows::wide(name);
        if !unsafe {
            LoadLibraryExW(
                by_name.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        }
        .is_null()
        {
            continue;
        }
        let full = crate::platform::windows::wide(&dir.join(name).to_string_lossy());
        if unsafe {
            LoadLibraryExW(
                full.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        }
        .is_null()
        {
            return Err(format!(
                "無法載入 {name}：{}",
                std::io::Error::last_os_error()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("../../tests/1_tests/ocr.model_files.tests.rs");

    include!("../../tests/7_tests/ocr.model_files.tests.rs");

    include!("../../tests/0_tests/ocr.model_files.tests.rs");
}
