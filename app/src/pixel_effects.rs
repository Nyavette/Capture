pub(crate) const MOSAIC_BLOCK_SIZE: u32 = 10;
const BLUR_RADIUS: usize = 5;

/// 以 `MOSAIC_BLOCK_SIZE` 方塊平均前三個通道，不轉換 RGBA/BGRA 排列。
/// 範圍為已裁切至影像內的 `[x0, x1) × [y0, y1)`；第四通道寫入 `alpha`。
pub(crate) fn pixelate(
    pixels: &mut [u8],
    stride: usize,
    (x0, y0, x1, y1): (usize, usize, usize, usize),
    alpha: u8,
) {
    let block = MOSAIC_BLOCK_SIZE as usize;
    for by in (y0..y1).step_by(block) {
        let bh = block.min(y1 - by);
        for bx in (x0..x1).step_by(block) {
            let bw = block.min(x1 - bx);
            let mut sums = [0u32; 3];
            for y in by..by + bh {
                let row = &pixels[y * stride + bx * 4..y * stride + (bx + bw) * 4];
                for pixel in row.chunks_exact(4) {
                    for c in 0..3 {
                        sums[c] += pixel[c] as u32;
                    }
                }
            }
            let count = (bw * bh) as u32;
            let color = [
                (sums[0] / count) as u8,
                (sums[1] / count) as u8,
                (sums[2] / count) as u8,
                alpha,
            ];
            for y in by..by + bh {
                let row = &mut pixels[y * stride + bx * 4..y * stride + (bx + bw) * 4];
                for pixel in row.chunks_exact_mut(4) {
                    pixel.copy_from_slice(&color);
                }
            }
        }
    }
}

/// 對連續的四通道像素執行三輪方框模糊，不轉換 RGBA/BGRA 排列。
/// 預覽處理三個色彩通道；輸出保留原本連透明度一起模糊的行為。
/// 大面積時依列分段交給多個核心同時處理，結果與單執行緒完全相同。
pub(crate) fn blur<const CHANNELS: usize>(pixels: &mut [u8], width: usize, height: usize) {
    if width == 0 || height == 0 {
        return;
    }
    let stride = width * 4;
    let mut temporary = vec![0; stride * height];
    let bands = blur_bands(width, height);
    let rows_per_band = height.div_ceil(bands);
    for _ in 0..3 {
        // 水平：每列獨立。
        run_bands(&mut temporary, stride * rows_per_band, |offset, dst| {
            let src = &pixels[offset..offset + dst.len()];
            for (src, dst) in src.chunks_exact(stride).zip(dst.chunks_exact_mut(stride)) {
                blur_row::<CHANNELS>(src, dst, width);
            }
        });
        // 垂直：每段只寫自己的列，讀取共用的水平結果。
        let source = &temporary;
        run_bands(pixels, stride * rows_per_band, |offset, dst| {
            blur_columns::<CHANNELS>(source, dst, width, height, offset / stride);
        });
    }
}

fn blur_bands(width: usize, height: usize) -> usize {
    const MIN_PIXELS_PER_BAND: usize = 64 * 1024;
    let cores = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(16);
    cores
        .min(width * height / MIN_PIXELS_PER_BAND)
        .clamp(1, height)
}

/// 逐像素轉換（色彩通道交換等）適合分成幾段平行處理：小圖不分段，大圖最多 8 段。
pub(crate) fn band_count(pixels: usize) -> usize {
    const MIN_PIXELS_PER_BAND: usize = 256 * 1024;
    let cores = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(8);
    cores.min(pixels / MIN_PIXELS_PER_BAND).max(1)
}

/// 將 `data` 切成每段 `chunk` 位元組，第一段在目前執行緒，其餘平行處理。
pub(crate) fn run_bands(data: &mut [u8], chunk: usize, work: impl Fn(usize, &mut [u8]) + Sync) {
    if chunk >= data.len() {
        work(0, data);
        return;
    }
    std::thread::scope(|scope| {
        let mut parts = data.chunks_mut(chunk).enumerate();
        let first = parts.next();
        for (index, part) in parts {
            let work = &work;
            scope.spawn(move || work(index * chunk, part));
        }
        if let Some((_, part)) = first {
            work(0, part);
        }
    });
}

#[inline]
fn blur_row<const CHANNELS: usize>(src: &[u8], dst: &mut [u8], width: usize) {
    let mut sums = [0u16; CHANNELS];
    for pixel in src.chunks_exact(4).take(BLUR_RADIUS) {
        for c in 0..CHANNELS {
            sums[c] += pixel[c] as u16;
        }
    }
    for x in 0..width {
        let end = x + BLUR_RADIUS;
        let count = end.min(width - 1) - x.saturating_sub(BLUR_RADIUS) + 1;
        if end < width {
            for c in 0..CHANNELS {
                sums[c] += src[end * 4 + c] as u16;
            }
        }
        for c in 0..CHANNELS {
            dst[x * 4 + c] = average(sums[c], count);
        }
        if x >= BLUR_RADIUS {
            for c in 0..CHANNELS {
                sums[c] -= src[(x - BLUR_RADIUS) * 4 + c] as u16;
            }
        }
    }
}

/// 對 `dst`（自第 `y0` 列起的連續列）執行垂直方框平均，來源為整張 `source`。
fn blur_columns<const CHANNELS: usize>(
    source: &[u8],
    dst: &mut [u8],
    width: usize,
    height: usize,
    y0: usize,
) {
    let stride = width * 4;
    let row = |y: usize| &source[y * stride..(y + 1) * stride];
    let mut columns = vec![0u16; stride];
    for y in y0.saturating_sub(BLUR_RADIUS)..(y0 + BLUR_RADIUS).min(height) {
        for (sum, &v) in columns.iter_mut().zip(row(y)) {
            *sum += v as u16;
        }
    }
    for (index, out) in dst.chunks_exact_mut(stride).enumerate() {
        let y = y0 + index;
        let end = y + BLUR_RADIUS;
        if end < height {
            for (sum, &v) in columns.iter_mut().zip(row(end)) {
                *sum += v as u16;
            }
        }
        let count = end.min(height - 1) - y.saturating_sub(BLUR_RADIUS) + 1;
        for (pixel, sums) in out.chunks_exact_mut(4).zip(columns.chunks_exact(4)) {
            for c in 0..CHANNELS {
                pixel[c] = average(sums[c], count);
            }
        }
        if y >= BLUR_RADIUS {
            for (sum, &v) in columns.iter_mut().zip(row(y - BLUR_RADIUS)) {
                *sum -= v as u16;
            }
        }
    }
}

#[inline]
fn average(sum: u16, count: usize) -> u8 {
    const FULL: usize = BLUR_RADIUS * 2 + 1;
    if count == FULL {
        (sum / FULL as u16) as u8
    } else {
        (sum / count as u16) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::{blur, pixelate, BLUR_RADIUS, MOSAIC_BLOCK_SIZE};

    include!("../tests/0_tests/pixel_effects.tests.rs");

    include!("../tests/3_tests/pixel_effects.tests.rs");

    fn reference<const CHANNELS: usize>(pixels: &mut [u8], width: usize, height: usize) {
        let mut temporary = pixels.to_vec();
        for _ in 0..3 {
            for y in 0..height {
                for x in 0..width {
                    let low = x.saturating_sub(BLUR_RADIUS);
                    let high = (x + BLUR_RADIUS).min(width - 1);
                    let count = (high - low + 1) as u32;
                    for channel in 0..CHANNELS {
                        let sum: u32 = (low..=high)
                            .map(|i| pixels[(y * width + i) * 4 + channel] as u32)
                            .sum();
                        temporary[(y * width + x) * 4 + channel] = (sum / count) as u8;
                    }
                }
            }
            for y in 0..height {
                for x in 0..width {
                    let low = y.saturating_sub(BLUR_RADIUS);
                    let high = (y + BLUR_RADIUS).min(height - 1);
                    let count = (high - low + 1) as u32;
                    for channel in 0..CHANNELS {
                        let sum: u32 = (low..=high)
                            .map(|i| temporary[(i * width + x) * 4 + channel] as u32)
                            .sum();
                        pixels[(y * width + x) * 4 + channel] = (sum / count) as u8;
                    }
                }
            }
        }
    }

    include!("../tests/7_tests/pixel_effects.tests.rs");

    include!("../tests/1_tests/pixel_effects.tests.rs");
}
