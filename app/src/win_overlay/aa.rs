use crate::pixel_effects;

// ── Surface trait ────────────────────────────────
// Abstracts pixel blending so each drawing algorithm
// is written once, monomorphized for BGRA/RGBA.

pub(crate) trait Surface {
    fn width(&self) -> i32;
    fn height(&self) -> i32;
    fn blend(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u32);
    /// 對已裁切至表面內的 `[x0, x1) × [y0, y1)` 套用馬賽克或模糊。
    fn mosaic(&mut self, area: (usize, usize, usize, usize), blur: bool);
    /// 允許混色的範圍 `[x0, x1) × [y0, y1)`（表面座標）。預設為整個表面；
    /// 預覽局部重繪時縮小到需要更新的區塊，座標換算不變，因此像素結果與整面繪製相同。
    #[inline(always)]
    fn clip(&self) -> (i32, i32, i32, i32) {
        (0, 0, self.width(), self.height())
    }
}

pub(crate) struct BgraSurface {
    pub ptr: *mut u8,
    pub stride: i32,
    pub w: i32,
    pub h: i32,
    /// 允許混色的範圍（表面座標），必定在表面內。
    clip: (i32, i32, i32, i32),
}

impl BgraSurface {
    /// 以選取區（裁切至畫面內）為範圍的表面，回傳表面與其左上角的螢幕座標。
    /// 座標換算與輸出圖片相同，因此預覽與輸出逐像素一致。
    pub(crate) unsafe fn selection(
        pixels: *mut u8,
        width: i32,
        height: i32,
        selection: &windows_sys::Win32::Foundation::RECT,
    ) -> Option<(Self, (i32, i32))> {
        let left = selection.left.clamp(0, width);
        let top = selection.top.clamp(0, height);
        let right = selection.right.clamp(0, width);
        let bottom = selection.bottom.clamp(0, height);
        if left >= right || top >= bottom {
            return None;
        }
        let surface = Self {
            ptr: pixels.add((top as usize * width as usize + left as usize) * 4),
            stride: width * 4,
            w: right - left,
            h: bottom - top,
            clip: (0, 0, right - left, bottom - top),
        };
        Some((surface, (left, top)))
    }

    /// 把混色範圍限制在螢幕座標的 `area` 內（`origin` 為表面左上角的螢幕座標）。
    pub(crate) fn clip_to(
        &mut self,
        area: &windows_sys::Win32::Foundation::RECT,
        origin: (i32, i32),
    ) {
        let x0 = (area.left - origin.0).clamp(0, self.w);
        let y0 = (area.top - origin.1).clamp(0, self.h);
        let x1 = (area.right - origin.0).clamp(x0, self.w);
        let y1 = (area.bottom - origin.1).clamp(y0, self.h);
        self.clip = (x0, y0, x1, y1);
    }
}

impl Surface for BgraSurface {
    #[inline(always)]
    fn width(&self) -> i32 {
        self.w
    }
    #[inline(always)]
    fn height(&self) -> i32 {
        self.h
    }
    #[inline(always)]
    fn clip(&self) -> (i32, i32, i32, i32) {
        self.clip
    }
    #[inline(always)]
    fn blend(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u32) {
        let inv = 255 - a;
        let off = (y * self.stride + x * 4) as usize;
        unsafe {
            let p = self.ptr.add(off);
            *p = ((*p as u32 * inv + b as u32 * a) / 255) as u8;
            let p1 = p.add(1);
            *p1 = ((*p1 as u32 * inv + g as u32 * a) / 255) as u8;
            let p2 = p.add(2);
            *p2 = ((*p2 as u32 * inv + r as u32 * a) / 255) as u8;
        }
    }

    fn mosaic(&mut self, (x0, y0, x1, y1): (usize, usize, usize, usize), blur: bool) {
        let stride = self.stride as usize;
        let len = stride * (self.h as usize - 1) + self.w as usize * 4;
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.ptr, len) };
        if !blur {
            // 預覽畫面的透明度不參與顯示，沿用 GDI 的 0。
            pixel_effects::pixelate(pixels, stride, (x0, y0, x1, y1), 0);
            return;
        }
        // 先複製處理區域，避免寫回時影響相鄰像素的取樣；預覽只模糊色彩通道。
        let (w, h) = (x1 - x0, y1 - y0);
        let mut buffer = Vec::with_capacity(w * h * 4);
        for y in y0..y1 {
            buffer.extend_from_slice(&pixels[y * stride + x0 * 4..y * stride + x1 * 4]);
        }
        pixel_effects::blur::<3>(&mut buffer, w, h);
        for (row, y) in buffer.chunks_exact(w * 4).zip(y0..y1) {
            pixels[y * stride + x0 * 4..y * stride + x1 * 4].copy_from_slice(row);
        }
    }
}

pub struct RgbaSurface<'a> {
    pub img: &'a mut image::RgbaImage,
}

impl Surface for RgbaSurface<'_> {
    #[inline(always)]
    fn width(&self) -> i32 {
        self.img.width() as i32
    }
    #[inline(always)]
    fn height(&self) -> i32 {
        self.img.height() as i32
    }
    #[inline(always)]
    fn blend(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u32) {
        let p = self.img.get_pixel(x as u32, y as u32);
        let inv = 255 - a;
        let nr = ((p[0] as u32 * inv + r as u32 * a) / 255) as u8;
        let ng = ((p[1] as u32 * inv + g as u32 * a) / 255) as u8;
        let nb = ((p[2] as u32 * inv + b as u32 * a) / 255) as u8;
        self.img
            .put_pixel(x as u32, y as u32, image::Rgba([nr, ng, nb, 255]));
    }

    fn mosaic(&mut self, (x0, y0, x1, y1): (usize, usize, usize, usize), blur: bool) {
        if !blur {
            let stride = self.img.width() as usize * 4;
            pixel_effects::pixelate(self.img, stride, (x0, y0, x1, y1), 255);
            return;
        }
        // 輸出連透明度一起模糊。
        let (w, h) = (x1 - x0, y1 - y0);
        let mut pixels =
            image::imageops::crop_imm(&*self.img, x0 as u32, y0 as u32, w as u32, h as u32)
                .to_image();
        pixel_effects::blur::<4>(&mut pixels, w, h);
        image::imageops::replace(self.img, &pixels, x0 as i64, y0 as i64);
    }
}

// ── distance helpers ─────────────────────────────

#[inline(always)]
fn dist_sq_to_seg(px: f32, py: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len_sq = dx * dx + dy * dy;
    let t = if len_sq < 1e-6 {
        0.0
    } else {
        ((px - x1) * dx + (py - y1) * dy) / len_sq
    };
    let t = t.clamp(0.0, 1.0);
    let proj_x = x1 + t * dx;
    let proj_y = y1 + t * dy;
    let ex = px - proj_x;
    let ey = py - proj_y;
    ex * ex + ey * ey
}

// ── AA thick line ───────────────────────────────

#[expect(
    clippy::too_many_arguments,
    reason = "Keep scalar raster coordinates explicit in the drawing path"
)]
pub(crate) fn aa_line<S: Surface>(
    s: &mut S,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    r: u8,
    g: u8,
    b: u8,
    thickness: f32,
) {
    let half = thickness * 0.5;
    let outer = half + 0.5;
    let outer_sq = outer * outer;
    let inner_sq = (half - 0.5).max(0.0);
    let inner_sq = inner_sq * inner_sq;
    let (clip_x0, clip_y0, clip_x1, clip_y1) = s.clip();
    let min_x = (x1.min(x2) - outer).floor().max(clip_x0 as f32) as i32;
    let max_x = (x1.max(x2) + outer).ceil().min((clip_x1 - 1) as f32) as i32;
    let min_y = (y1.min(y2) - outer).floor().max(clip_y0 as f32) as i32;
    let max_y = (y1.max(y2) + outer).ceil().min((clip_y1 - 1) as f32) as i32;
    for py in min_y..=max_y {
        for px in min_x..=max_x {
            let d2 = dist_sq_to_seg(px as f32 + 0.5, py as f32 + 0.5, x1, y1, x2, y2);
            if d2 >= outer_sq {
                continue;
            }
            let a = if d2 <= inner_sq {
                255u32
            } else {
                let d = d2.sqrt();
                ((half + 0.5 - d) * 255.0) as u32
            };
            s.blend(px, py, r, g, b, a);
        }
    }
}

// ── arrow helpers ────────────────────────────────

fn arrow_wings(x1: f32, y1: f32, x2: f32, y2: f32, thickness: f32) -> ((f32, f32), (f32, f32)) {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let ux = dx / len;
    let uy = dy / len;
    let wing_len = (thickness * 4.0).max(12.0);
    let angle: f32 = 0.5;
    let (sa, ca) = (angle.sin(), angle.cos());
    let wx1 = -ux * ca - uy * sa;
    let wy1 = ux * sa - uy * ca;
    let wx2 = -ux * ca + uy * sa;
    let wy2 = -ux * sa - uy * ca;
    (
        (x2 + wx1 * wing_len, y2 + wy1 * wing_len),
        (x2 + wx2 * wing_len, y2 + wy2 * wing_len),
    )
}

// ── AA arrow ────────────────────────────────────

#[expect(
    clippy::too_many_arguments,
    reason = "Keep scalar raster coordinates explicit in the drawing path"
)]
pub(crate) fn aa_arrow<S: Surface>(
    s: &mut S,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    r: u8,
    g: u8,
    b: u8,
    thickness: f32,
    is_arrow: bool,
) {
    aa_line(s, x1, y1, x2, y2, r, g, b, thickness);
    if !is_arrow {
        return;
    }
    let ((wx1, wy1), (wx2, wy2)) = arrow_wings(x1, y1, x2, y2, thickness);
    aa_line(s, x2, y2, wx1, wy1, r, g, b, thickness);
    aa_line(s, x2, y2, wx2, wy2, r, g, b, thickness);
}

// ── AA ellipse ──────────────────────────────────

fn ellipse_pixel_alpha(
    px: f32,
    py: f32,
    cx: f32,
    cy: f32,
    a_rad: f32,
    b_rad: f32,
    thickness: f32,
) -> u32 {
    let dx = px - cx;
    let dy = py - cy;
    let nx = dx / a_rad;
    let ny = dy / b_rad;
    let oval = nx * nx + ny * ny;
    if oval > 2.25 {
        return 0;
    }
    let gx = 2.0 * dx / (a_rad * a_rad);
    let gy = 2.0 * dy / (b_rad * b_rad);
    let grad = (gx * gx + gy * gy).sqrt();
    if grad < 1e-6 {
        return 0;
    }
    let signed_dist = (1.0 - oval) / grad;
    let half = thickness * 0.5;
    let outer = (signed_dist + half + 0.5).clamp(0.0, 1.0);
    let inner = (-signed_dist + half + 0.5).clamp(0.0, 1.0);
    let alpha = outer * inner;
    (alpha * 255.0) as u32
}

#[expect(
    clippy::too_many_arguments,
    reason = "Keep scalar raster coordinates explicit in the drawing path"
)]
pub(crate) fn aa_ellipse<S: Surface>(
    s: &mut S,
    ex: i32,
    ey: i32,
    ew: i32,
    eh: i32,
    r: u8,
    g: u8,
    b: u8,
    thickness: f32,
) {
    let cx = ex as f32 + ew as f32 * 0.5;
    let cy = ey as f32 + eh as f32 * 0.5;
    let a_rad = ew as f32 * 0.5;
    let b_rad = eh as f32 * 0.5;
    if a_rad < 0.5 || b_rad < 0.5 {
        return;
    }
    let (clip_x0, clip_y0, clip_x1, clip_y1) = s.clip();
    let expand = thickness * 0.5 + 1.0;
    let min_x = (cx - a_rad - expand).floor().max(clip_x0 as f32) as i32;
    let max_x = (cx + a_rad + expand).ceil().min((clip_x1 - 1) as f32) as i32;
    let min_y = (cy - b_rad - expand).floor().max(clip_y0 as f32) as i32;
    let max_y = (cy + b_rad + expand).ceil().min((clip_y1 - 1) as f32) as i32;
    for py in min_y..=max_y {
        for px in min_x..=max_x {
            let a = ellipse_pixel_alpha(
                px as f32 + 0.5,
                py as f32 + 0.5,
                cx,
                cy,
                a_rad,
                b_rad,
                thickness,
            );
            if a == 0 {
                continue;
            }
            s.blend(px, py, r, g, b, a);
        }
    }
}

// ── highlight rect (semi-transparent fill) ─────

#[expect(
    clippy::too_many_arguments,
    reason = "Keep scalar raster coordinates explicit in the drawing path"
)]
pub(crate) fn highlight_rect<S: Surface>(
    s: &mut S,
    x: i32,
    y: i32,
    rw: i32,
    rh: i32,
    r: u8,
    g: u8,
    b: u8,
    alpha: u8,
) {
    let (clip_x0, clip_y0, clip_x1, clip_y1) = s.clip();
    let min_x = x.max(clip_x0);
    let min_y = y.max(clip_y0);
    let max_x = x.saturating_add(rw).min(clip_x1) - 1;
    let max_y = y.saturating_add(rh).min(clip_y1) - 1;
    for py in min_y..=max_y {
        for px in min_x..=max_x {
            s.blend(px, py, r, g, b, alpha as u32);
        }
    }
}

// ── stroke rect (edges drawn inside the rect) ──

#[expect(
    clippy::too_many_arguments,
    reason = "Keep scalar raster coordinates explicit in the drawing path"
)]
pub(crate) fn stroke_rect<S: Surface>(
    s: &mut S,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    r: u8,
    g: u8,
    b: u8,
    thickness: i32,
) {
    if w <= 0 || h <= 0 {
        return;
    }
    let tw = thickness.min(w);
    let th = thickness.min(h);
    highlight_rect(s, x, y, w, th, r, g, b, 255);
    highlight_rect(s, x, y + h - th, w, th, r, g, b, 255);
    let middle = h - 2 * thickness;
    if middle > 0 {
        highlight_rect(s, x, y + thickness, tw, middle, r, g, b, 255);
        highlight_rect(s, x + w - tw, y + thickness, tw, middle, r, g, b, 255);
    }
}
