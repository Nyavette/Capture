use windows_sys::Win32::Graphics::Gdi::*;

/// A single image on the reference board canvas.
pub(super) struct BoardItem {
    pub id: u64,
    /// Canvas position (top-left corner)
    pub x: f64,
    pub y: f64,
    /// Display size in canvas coordinates
    pub width: f64,
    pub height: f64,
    /// Original pixel dimensions
    pub orig_w: i32,
    pub orig_h: i32,
    /// GDI resources
    pub hdc: HDC,
    pub hbmp: HBITMAP,
    pub bits: *const u8,
    pub file: Option<u64>,
}

static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl BoardItem {
    /// Create a BoardItem from an RGBA image.
    ///
    /// # Safety
    /// Allocates GDI resources owned by the returned item.
    pub unsafe fn from_rgba(img: &image::RgbaImage, canvas_x: f64, canvas_y: f64) -> Self {
        let w = img.width() as i32;
        let h = img.height() as i32;
        let mut bgra = img.as_raw().to_vec();
        crate::capture::swap_rb_inplace(&mut bgra);
        let (hdc, hbmp, bits) = crate::platform::windows::create_dib(w, h, &bgra);
        let id = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self {
            id,
            x: canvas_x,
            y: canvas_y,
            width: w as f64,
            height: h as f64,
            orig_w: w,
            orig_h: h,
            hdc,
            hbmp,
            bits,
            file: None,
        }
    }
}

impl Drop for BoardItem {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.hdc);
            DeleteObject(self.hbmp as _);
        }
    }
}
