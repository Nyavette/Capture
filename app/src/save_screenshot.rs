use std::{
    collections::hash_map::DefaultHasher,
    fs::OpenOptions,
    hash::{Hash, Hasher},
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use image::RgbaImage;

/// 以「快速壓縮 + Paeth 濾波」寫出 PNG。實測螢幕截圖的檔案大小與逐列挑選濾波幾乎相同，
/// 編碼時間約為一半；儲存、暫存與剪貼簿紀錄共用這一份設定。
pub(crate) fn write_png(image: &RgbaImage, writer: impl std::io::Write) -> Result<(), String> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    use std::io::Write;
    let mut writer = std::io::BufWriter::with_capacity(256 * 1024, writer);
    PngEncoder::new_with_quality(&mut writer, CompressionType::Fast, FilterType::Paeth)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|error| error.to_string())?;
    // 明確送出最後一批資料：磁碟已滿等錯誤要回報，不能在結束時被默默忽略。
    writer.flush().map_err(|error| error.to_string())
}

/// 將圖片存成 PNG 檔（覆寫既有檔案）。
pub(crate) fn write_png_file(image: &RgbaImage, path: &Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|error| error.to_string())?;
    write_png(image, file)
}

pub fn save(image: &RgbaImage) -> Result<PathBuf, String> {
    let downloads = dirs::download_dir().ok_or("找不到下載資料夾")?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    save_to(image, &downloads, timestamp)
}

/// 暫存截圖（Claude 存檔）的命名規則：`nyavette_capture_<毫秒>.png`，清除快取依同一規則比對。
const TEMPORARY_PREFIX: &str = "nyavette_capture_";
const TEMPORARY_SUFFIX: &str = ".png";

pub fn temporary_path() -> PathBuf {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    std::env::temp_dir().join(format!("{TEMPORARY_PREFIX}{millis}{TEMPORARY_SUFFIX}"))
}

#[cfg(windows)]
pub fn clear_temporary() -> usize {
    let mut count = 0;
    if let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(TEMPORARY_PREFIX)
                && name.ends_with(TEMPORARY_SUFFIX)
                && std::fs::remove_file(entry.path()).is_ok()
            {
                count += 1;
            }
        }
    }
    count
}

fn save_to(image: &RgbaImage, directory: &Path, mut timestamp: u128) -> Result<PathBuf, String> {
    loop {
        let mut hasher = DefaultHasher::new();
        timestamp.hash(&mut hasher);
        let path = directory.join(format!("{:016x}.png", hasher.finish()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => {
                // write_png 結束時檔案已關閉，失敗才能順利刪除半成品。
                if let Err(error) = write_png(image, file) {
                    let _ = std::fs::remove_file(&path);
                    return Err(error);
                }
                return Ok(path);
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                timestamp = timestamp.wrapping_add(1);
            }
            Err(error) => return Err(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("../tests/0_tests/save_screenshot.tests.rs");
}
