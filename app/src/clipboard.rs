use clipboard_win::raw;
use image::RgbaImage;
use std::mem::size_of;
use std::ptr::copy_nonoverlapping;
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::{
    Foundation::{GlobalFree, HANDLE},
    Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB},
    System::{
        DataExchange::{GetClipboardSequenceNumber, SetClipboardData},
        Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
        Ole::CF_DIB,
    },
};

/// Capture 最近一次寫入剪貼簿後的序號，剪貼簿紀錄用來把來源標成 Capture。
static LAST_WRITE_SEQ: AtomicU32 = AtomicU32::new(0);

pub fn last_write_seq() -> u32 {
    LAST_WRITE_SEQ.load(Ordering::Relaxed)
}

fn record_write(result: Result<(), String>) -> Result<(), String> {
    if result.is_ok() {
        // 這時剪貼簿已關閉，序號就是之後通知時看到的那個。
        let seq = unsafe { GetClipboardSequenceNumber() };
        LAST_WRITE_SEQ.store(seq, Ordering::Relaxed);
    }
    result
}

pub fn copy_rgba_image(img: &RgbaImage) -> Result<(), String> {
    record_write(copy_rgba_image_inner(img))
}

pub fn copy_text(text: &str) -> Result<(), String> {
    record_write(copy_text_inner(text))
}

fn clipboard_png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let mut bytes = Vec::with_capacity(img.as_raw().len() + img.height() as usize + 4096);
    PngEncoder::new_with_quality(
        &mut bytes,
        CompressionType::Uncompressed,
        FilterType::NoFilter,
    )
    .write_image(
        img.as_raw(),
        img.width(),
        img.height(),
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// Windows can supply bitmap, file drop and PNG from the same lossless file.
fn set_windows_package(path: &std::path::Path, png: &[u8]) -> windows::core::Result<()> {
    use windows::{
        core::{Interface, HSTRING},
        ApplicationModel::DataTransfer::{Clipboard, DataPackage, DataPackageOperation},
        Storage::{IStorageItem, StorageFile, Streams::RandomAccessStreamReference},
    };
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.get()?;
    let stream = RandomAccessStreamReference::CreateFromFile(&file)?;
    let items = windows_collections::IIterable::<IStorageItem>::from(vec![Some(file.cast()?)]);
    let package = DataPackage::new()?;
    package.SetRequestedOperation(DataPackageOperation::Copy)?;
    package.SetBitmap(&stream)?;
    package.SetStorageItemsReadOnly(&items)?;

    Clipboard::SetContent(&package)?;
    Clipboard::Flush()?;
    // Flush materializes the bitmap and shell formats but can omit the PNG
    // stream. Append the exact encoded bytes without clearing Windows' data.
    let seq = unsafe { GetClipboardSequenceNumber() };
    let _cb = clipboard_win::Clipboard::new_attempts(10)
        .map_err(|_| windows::core::Error::from_win32())?;
    if unsafe { GetClipboardSequenceNumber() } == seq && !publish_png(png) {
        return Err(windows::core::Error::from_win32());
    }
    Ok(())
}

fn copy_package(png: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_SINGLETHREADED};
    static LAST: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    let path = crate::save_screenshot::temporary_path();
    let mut file = std::fs::File::create_new(&path).map_err(|e| e.to_string())?;
    let written = file.write_all(png);
    drop(file);
    let result = written.map_err(|e| e.to_string()).and_then(|_| {
        // Keep blocking WinRT waits off the UI apartment.
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .spawn_scoped(scope, || {
                    unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }.map_err(|e| e.to_string())?;
                    let result = set_windows_package(&path, png);
                    unsafe { RoUninitialize() };
                    result.map_err(|e| e.to_string())
                })
                .map_err(|e| e.to_string())?
                .join()
                .map_err(|_| "Clipboard worker failed".to_string())?
        })
    });
    let obsolete = if result.is_ok() {
        last.replace(path)
    } else {
        Some(path)
    };
    if let Some(path) = obsolete {
        let _ = std::fs::remove_file(path);
    }
    result
}

fn publish_png(bytes: &[u8]) -> bool {
    if raw::register_format("PNG").is_some_and(|id| raw::set_without_clear(id.get(), bytes).is_ok())
    {
        return true;
    }
    log::warn!("Clipboard format unavailable: PNG");
    false
}

fn copy_rgba_image_inner(img: &RgbaImage) -> Result<(), String> {
    let png = clipboard_png(img)?;
    match copy_package(&png) {
        Ok(()) => return Ok(()),
        Err(error) => {
            log::warn!("Windows clipboard package: {error}. Falling back to direct image copy.")
        }
    }
    let (w, h) = img.dimensions();

    // Qt skips PNG when CF_DIBV5 precedes CF_DIB. Let Windows synthesize
    // DIBV5 from this standard bitmap and keep the original alpha in PNG.
    let hdr_size = size_of::<BITMAPINFOHEADER>();
    let px_bytes = img.as_raw().len();
    let header = BITMAPINFOHEADER {
        biSize: hdr_size as u32,
        biWidth: w as i32,
        biHeight: h as i32,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: px_bytes as u32,
        ..Default::default()
    };
    let src = img.as_raw();
    let data_size = hdr_size + px_bytes;
    let row_bytes = w as usize * 4;

    unsafe {
        // 先把圖片資料備妥再開啟剪貼簿：剪貼簿被占用的時間越短，
        // 其他程式（包含 Capture 自己的剪貼簿紀錄）越不會遇到「剪貼簿使用中」。
        // 每個位元組都會寫入，不需要系統先清零。
        let hdata = GlobalAlloc(GMEM_MOVEABLE, data_size);
        if hdata.is_null() {
            return Err("GlobalAlloc failed".into());
        }
        let ptr = GlobalLock(hdata) as *mut u8;
        if ptr.is_null() {
            GlobalFree(hdata);
            return Err("GlobalLock failed".into());
        }
        copy_nonoverlapping((&header as *const BITMAPINFOHEADER).cast(), ptr, hdr_size);
        // 剪貼簿圖片由下往上排列、通道順序為 BGRA；大圖分給多個核心轉換。
        if px_bytes > 0 {
            let dst = std::slice::from_raw_parts_mut(ptr.add(hdr_size), px_bytes);
            let bands = crate::pixel_effects::band_count(px_bytes / 4);
            let band_bytes = (h as usize).div_ceil(bands) * row_bytes;
            crate::pixel_effects::run_bands(dst, band_bytes, |offset, rows| {
                let first_row = offset / row_bytes;
                for (index, target) in rows.chunks_exact_mut(row_bytes).enumerate() {
                    let source_row = h as usize - 1 - (first_row + index);
                    crate::capture::swap_rb_copy(
                        &src[source_row * row_bytes..(source_row + 1) * row_bytes],
                        target,
                    );
                }
            });
        }
        GlobalUnlock(hdata);

        let opened = clipboard_win::Clipboard::new_attempts(10)
            .map_err(|e| format!("Clipboard init: {e}"))
            .and_then(|clipboard| {
                raw::empty().map_err(|e| format!("Clipboard empty: {e}"))?;
                Ok(clipboard)
            });
        let _cb = match opened {
            Ok(clipboard) => clipboard,
            Err(error) => {
                GlobalFree(hdata);
                return Err(error);
            }
        };

        let has_png = publish_png(&png);
        let r = SetClipboardData(CF_DIB as u32, hdata as HANDLE);
        if r.is_null() {
            // 只有成功時剪貼簿才接手這塊記憶體。
            GlobalFree(hdata);
            if !has_png {
                return Err("SetClipboardData failed".into());
            }
            log::warn!("Clipboard bitmap unavailable");
        }
    }
    Ok(())
}

fn copy_text_inner(text: &str) -> Result<(), String> {
    let _cb =
        clipboard_win::Clipboard::new_attempts(10).map_err(|e| format!("Clipboard init: {e}"))?;
    raw::set_string(text).map_err(|e| format!("Clipboard set: {e}"))?;
    Ok(())
}

#[cfg(test)]
include!("../tests/0_tests/clipboard.rs");
