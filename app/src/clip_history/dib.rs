//! 把剪貼簿的 CF_DIB 位元組轉成 RGBA 圖片。

use image::RgbaImage;

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

fn channel(pixel: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let bits = (mask >> shift).count_ones();
    let value = (pixel & mask) >> shift;
    let max = (1u64 << bits) - 1;
    ((value as u64 * 255 + max / 2) / max) as u8
}

pub fn decode(dib: &[u8]) -> Option<RgbaImage> {
    let header_size = u32_at(dib, 0)? as usize;
    let width = u32_at(dib, 4)? as i32;
    let height = u32_at(dib, 8)? as i32;
    let bit_count = u16_at(dib, 14)?;
    let compression = u32_at(dib, 16)?;
    let colors_used = u32_at(dib, 32)? as usize;
    if header_size < 40 || width <= 0 || height == 0 {
        return None;
    }
    let w = width as usize;
    let h = height.unsigned_abs() as usize;
    if w.checked_mul(h)? > 16384 * 16384 {
        return None;
    }

    const BI_RGB: u32 = 0;
    const BI_BITFIELDS: u32 = 3;
    let supported = matches!(
        (bit_count, compression),
        (24, BI_RGB) | (32, BI_RGB) | (32, BI_BITFIELDS)
    );
    if !supported {
        return decode_with_image_crate(dib, header_size, bit_count, compression, colors_used);
    }

    let (masks, mask_bytes) = if compression == BI_BITFIELDS {
        if header_size >= 52 {
            let alpha = if header_size >= 56 {
                u32_at(dib, 52)?
            } else {
                0
            };
            (
                (u32_at(dib, 40)?, u32_at(dib, 44)?, u32_at(dib, 48)?, alpha),
                0,
            )
        } else {
            (
                (u32_at(dib, 40)?, u32_at(dib, 44)?, u32_at(dib, 48)?, 0),
                12,
            )
        }
    } else {
        ((0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0), 0)
    };
    let offset = header_size + mask_bytes + colors_used * 4;
    let bytes_per_pixel = bit_count as usize / 8;
    let stride = (w * bytes_per_pixel + 3) & !3;
    let pixels = dib.get(offset..offset.checked_add(stride.checked_mul(h)?)?)?;

    let mut out = vec![0u8; w * h * 4];
    let source_row = |row: usize| {
        let src_row = if height > 0 { h - 1 - row } else { row };
        &pixels[src_row * stride..]
    };
    // 絕大多數程式放進剪貼簿的 32 位元圖都是標準的 BGRA／BGRX 排列：
    // 整列直接交換紅藍通道，不必逐像素、逐通道套用遮罩換算。
    let standard_32 = bytes_per_pixel == 4
        && (masks.0, masks.1, masks.2) == (0x00ff_0000, 0x0000_ff00, 0x0000_00ff)
        && (compression == BI_RGB || masks.3 == 0 || masks.3 == 0xff00_0000);
    let mut any_alpha = false;
    if standard_32 {
        let has_alpha_channel = compression == BI_RGB || masks.3 != 0;
        let row_bytes = w * 4;
        let bands = crate::pixel_effects::band_count(w * h);
        let band_bytes = h.div_ceil(bands) * row_bytes;
        crate::pixel_effects::run_bands(&mut out, band_bytes, |offset, rows| {
            let first_row = offset / row_bytes;
            for (index, dst) in rows.chunks_exact_mut(row_bytes).enumerate() {
                crate::capture::swap_rb_copy(&source_row(first_row + index)[..row_bytes], dst);
            }
        });
        any_alpha = has_alpha_channel && out.chunks_exact(4).any(|px| px[3] != 0);
    } else {
        for row in 0..h {
            let src = source_row(row);
            let dst = &mut out[row * w * 4..(row + 1) * w * 4];
            for x in 0..w {
                let s = &src[x * bytes_per_pixel..];
                let d = &mut dst[x * 4..x * 4 + 4];
                if bytes_per_pixel == 3 {
                    d.copy_from_slice(&[s[2], s[1], s[0], 255]);
                    continue;
                }
                let p = u32::from_le_bytes([s[0], s[1], s[2], s[3]]);
                let alpha = channel(p, masks.3);
                any_alpha |= alpha != 0;
                d.copy_from_slice(&[
                    channel(p, masks.0),
                    channel(p, masks.1),
                    channel(p, masks.2),
                    alpha,
                ]);
            }
        }
    }
    // 多數程式的 32 位元圖 alpha 全是 0，代表「沒有透明度」。
    if bytes_per_pixel == 4 && !any_alpha {
        for px in out.chunks_exact_mut(4) {
            px[3] = 255;
        }
    }
    RgbaImage::from_raw(w as u32, h as u32, out)
}

fn decode_with_image_crate(
    dib: &[u8],
    header_size: usize,
    bit_count: u16,
    compression: u32,
    colors_used: usize,
) -> Option<RgbaImage> {
    let palette = if bit_count <= 8 {
        if colors_used == 0 {
            1usize << bit_count
        } else {
            colors_used
        }
    } else {
        colors_used
    };
    let masks = if compression == 3 && header_size == 40 {
        12
    } else {
        0
    };
    let offset = 14 + header_size + masks + palette * 4;
    let mut file = Vec::with_capacity(14 + dib.len());
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&((14 + dib.len()) as u32).to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes());
    file.extend_from_slice(&(offset as u32).to_le_bytes());
    file.extend_from_slice(dib);
    image::load_from_memory_with_format(&file, image::ImageFormat::Bmp)
        .ok()
        .map(|i| i.to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(w: i32, h: i32, bits: u16, compression: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&40u32.to_le_bytes());
        v.extend_from_slice(&w.to_le_bytes());
        v.extend_from_slice(&h.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&bits.to_le_bytes());
        v.extend_from_slice(&compression.to_le_bytes());
        v.extend_from_slice(&[0u8; 20]);
        v
    }

    include!("../../tests/1_tests/clip_history.dib.tests.rs");

    include!("../../tests/0_tests/clip_history.dib.tests.rs");
}
