use super::{BoardItem, Canvas};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io,
    path::PathBuf,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Serialize, Deserialize)]
struct Layout {
    #[serde(default)]
    window: Option<WindowState>,
    canvas: Canvas,
    images: Vec<Placement>,
}
#[derive(Serialize, Deserialize)]
struct Placement {
    file: u64,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
pub(super) struct WindowState {
    pub normal: [i32; 4],
    pub maximized: bool,
    pub topmost: bool,
}

pub(super) struct Store {
    pub window: Option<WindowState>,
    dir: PathBuf,
    _lock: File,
    saved: Vec<u64>,
}

impl Store {
    pub fn open(dir: PathBuf) -> Result<(Self, Canvas, Vec<BoardItem>)> {
        fs::create_dir_all(&dir)?;
        let lock = File::create(dir.join("session.lock"))?;
        lock.try_lock().map_err(|_| {
            crate::language::tr(
                "畫布已在另一個 Capture 視窗開啟，請先關閉該畫布。",
                "Close the board in the other Capture window first.",
            )
        })?;
        let layout = match fs::read(dir.join("layout.json")) {
            Ok(bytes) => serde_json::from_slice::<Layout>(&bytes)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Layout {
                window: None,
                canvas: Canvas::new(),
                images: vec![],
            },
            Err(e) => return Err(e.into()),
        };
        if !(0.05..=20.0).contains(&layout.canvas.zoom) {
            return Err(crate::language::tr("無效的縮放比例", "Invalid zoom level").into());
        }
        let mut items = Vec::new();
        let mut saved = Vec::new();
        for p in layout.images {
            if p.width <= 0.0 || p.height <= 0.0 {
                return Err(
                    crate::language::tr("無效的圖片尺寸", "Invalid image dimensions").into(),
                );
            }
            let img = image::open(dir.join(format!("{}.png", p.file)))?.into_rgba8();
            let mut item = unsafe { BoardItem::from_rgba(&img, p.x, p.y) };
            if item.bits.is_null() {
                return Err(
                    crate::language::tr("無法載入畫布圖片", "Could not load board image").into(),
                );
            }
            item.width = p.width;
            item.height = p.height;
            item.file = Some(p.file);
            saved.push(p.file);
            items.push(item);
        }
        Ok((
            Self {
                dir,
                window: layout.window,
                _lock: lock,
                saved,
            },
            layout.canvas,
            items,
        ))
    }

    pub fn save(&mut self, canvas: &Canvas, items: &mut [BoardItem]) -> Result<()> {
        let mut images = Vec::with_capacity(items.len());
        let mut next = 1u64;
        for item in items {
            let file = match item.file {
                Some(id) if self.dir.join(format!("{id}.png")).is_file() => id,
                _ => {
                    while self.dir.join(format!("{next}.png")).try_exists()? {
                        next += 1;
                    }
                    let temp = self.dir.join("image.tmp");
                    if item.bits.is_null() {
                        return Err(crate::language::tr(
                            "無法讀取圖片像素",
                            "Could not read image pixels",
                        )
                        .into());
                    }
                    // The top-down DIB owns immutable BGRA pixels for this item's lifetime.
                    let mut rgba = unsafe {
                        windows_sys::Win32::Graphics::Gdi::GdiFlush();
                        std::slice::from_raw_parts(
                            item.bits,
                            item.orig_w as usize * item.orig_h as usize * 4,
                        )
                        .to_vec()
                    };
                    crate::capture::swap_rb_inplace(&mut rgba);
                    image::save_buffer_with_format(
                        &temp,
                        &rgba,
                        item.orig_w as u32,
                        item.orig_h as u32,
                        image::ColorType::Rgba8,
                        image::ImageFormat::Png,
                    )?;
                    fs::rename(temp, self.dir.join(format!("{next}.png")))?;
                    item.file = Some(next);
                    next
                }
            };
            images.push(Placement {
                file,
                x: item.x,
                y: item.y,
                width: item.width,
                height: item.height,
            });
        }
        let layout = Layout {
            window: self.window,
            canvas: canvas.clone(),
            images,
        };
        let temp = self.dir.join("layout.tmp");
        fs::write(&temp, serde_json::to_vec(&layout)?)?;
        fs::rename(temp, self.dir.join("layout.json"))?;
        // Only retire images from the previous committed layout after the new one is visible.
        let current: Vec<_> = layout.images.iter().map(|p| p.file).collect();
        for id in &self.saved {
            if !current.contains(id) {
                let _ = fs::remove_file(self.dir.join(format!("{id}.png")));
            }
        }
        self.saved = current;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    include!("../../tests/0_tests/ref_board.storage.tests.rs");
}
