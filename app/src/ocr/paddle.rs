//! PP-OCRv6 高精度文字識別：先找出文字所在的區塊，再逐塊辨識。
//!
//! 圖片前處理、區塊判斷與解碼規則對齊 RapidOCR（PP-OCR 的 Python 版），
//! 實測準確率才能與實驗結果一致；螢幕文字幾乎都是水平的，所以文字區塊
//! 一律以水平方框處理。

use std::path::Path;

use ort::session::Session;
use ort::value::Tensor;

/// 整張圖最長邊上限，超過先縮小。
const MAX_SIDE: u32 = 2000;
/// 整張圖最短邊下限，不足先放大。
const MIN_SIDE: u32 = 30;
/// 圖片太矮或太扁時，上下補黑邊讓找字模型看得清楚。
const MIN_HEIGHT: u32 = 30;
const MAX_WIDTH_HEIGHT_RATIO: f32 = 8.0;
/// 找字時圖片最長邊上限（實測 640～1600 準確率相同，1600 對整頁截圖較保險）。
const DET_LIMIT_SIDE: u32 = 1600;
const DET_THRESHOLD: f32 = 0.3;
const DET_BOX_THRESHOLD: f32 = 0.5;
const DET_UNCLIP_RATIO: f32 = 1.6;
const DET_MIN_SIZE: f32 = 3.0;
const DET_MAX_CANDIDATES: usize = 1000;
/// 同一行的判斷：方框上緣相差小於此值（找字圖片的像素）。
const LINE_Y_THRESHOLD: i32 = 10;
const REC_HEIGHT: usize = 48;
const REC_BASE_WIDTH: usize = 320;
const REC_BATCH: usize = 6;
/// 平均把握低於此值的整行結果捨棄。
const TEXT_SCORE_THRESHOLD: f32 = 0.5;

pub struct PaddleEngine {
    det: Session,
    rec: Session,
    /// 索引 0 是 CTC 空白，最後一個是空格。
    characters: Vec<String>,
}

/// 一行辨識結果，座標都是原圖像素。
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    pub text: Vec<RecognizedChar>,
    pub rect: [f32; 4],
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecognizedChar {
    pub value: String,
    /// 字元中心的 x 座標（原圖像素）。
    pub center_x: f32,
}

type RecognizedCrops = Vec<Option<Vec<(String, f32)>>>;
impl PaddleEngine {
    pub fn load(det_model: &Path, rec_model: &Path) -> Result<Self, String> {
        let _verified = super::model_files::verified_files(det_model, rec_model)?;
        let det = build_session(det_model)?;
        let rec = build_session(rec_model)?;
        let dictionary = rec
            .metadata()
            .map_err(|error| format!("讀取識別字典失敗：{error}"))?
            .custom("character")
            .ok_or("識別模型缺少字典")?;
        let mut characters = Vec::with_capacity(dictionary.len() / 2);
        characters.push(String::new());
        characters.extend(dictionary.lines().map(str::to_owned));
        characters.push(" ".into());
        Ok(Self {
            det,
            rec,
            characters,
        })
    }

    pub fn recognize(
        &mut self,
        bgra: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Vec<TextLine>, String> {
        let source = BgrImage::from_bgra(bgra, width, height);
        let (image, ratio_x, ratio_y) = fit_within_bounds(source);
        let (image, pad_top) = pad_vertically(image);
        let boxes = self.detect(&image)?;
        if boxes.is_empty() {
            return Ok(Vec::new());
        }
        let crops: Vec<Crop> = boxes.iter().map(|b| Crop::cut(&image, *b)).collect();
        let decoded = self.recognize_crops(&crops)?;

        let mut lines = Vec::new();
        for ((rect, crop), decoded) in boxes.iter().zip(&crops).zip(decoded) {
            let Some(chars) = decoded else { continue };
            let to_x = |x: f32| x * ratio_x;
            let to_y = |y: f32| (y - pad_top as f32) * ratio_y;
            let chars = chars
                .into_iter()
                .map(|(value, crop_x)| RecognizedChar {
                    value,
                    center_x: to_x(rect[0] as f32 + crop.map_x(crop_x)),
                })
                .collect();
            lines.push(TextLine {
                text: chars,
                rect: [
                    to_x(rect[0] as f32),
                    to_y(rect[1] as f32).max(0.0),
                    to_x(rect[2] as f32),
                    to_y(rect[3] as f32).max(0.0),
                ],
            });
        }
        Ok(lines)
    }

    fn detect(&mut self, image: &BgrImage) -> Result<Vec<[i32; 4]>, String> {
        let (target_w, target_h) = det_target_size(image.width, image.height);
        if target_w == 0 || target_h == 0 {
            return Ok(Vec::new());
        }
        let input = normalized_chw(image, target_w, target_h, target_w);
        let tensor =
            Tensor::from_array(([1usize, 3, target_h, target_w], input)).map_err(ort_error)?;
        let outputs = self.det.run(ort::inputs![tensor]).map_err(ort_error)?;
        let (_, probability) = outputs[0].try_extract_tensor::<f32>().map_err(ort_error)?;
        Ok(boxes_from_probability(
            probability,
            target_w,
            target_h,
            image.width as usize,
            image.height as usize,
        ))
    }

    /// 回傳每個區塊的字元與其在區塊內的 x 中心；把握不足的區塊為 None。
    fn recognize_crops(&mut self, crops: &[Crop]) -> Result<RecognizedCrops, String> {
        let mut order: Vec<usize> = (0..crops.len()).collect();
        order.sort_by(|&a, &b| crops[a].aspect().total_cmp(&crops[b].aspect()));
        let mut results = vec![None; crops.len()];
        for batch in order.chunks(REC_BATCH) {
            let max_ratio = batch
                .iter()
                .map(|&i| crops[i].aspect())
                .fold(REC_BASE_WIDTH as f32 / REC_HEIGHT as f32, f32::max);
            let input_width = (REC_HEIGHT as f32 * max_ratio) as usize;
            let mut input = vec![0f32; batch.len() * 3 * REC_HEIGHT * input_width];
            let mut resized_widths = Vec::with_capacity(batch.len());
            for (slot, &index) in batch.iter().enumerate() {
                let crop = &crops[index];
                let resized_w =
                    ((REC_HEIGHT as f32 * crop.aspect()).ceil() as usize).clamp(1, input_width);
                let plane = 3 * REC_HEIGHT * input_width;
                let values = normalized_chw(&crop.image, resized_w, REC_HEIGHT, input_width);
                input[slot * plane..(slot + 1) * plane].copy_from_slice(&values);
                resized_widths.push(resized_w);
            }
            let tensor = Tensor::from_array(([batch.len(), 3, REC_HEIGHT, input_width], input))
                .map_err(ort_error)?;
            let outputs = self.rec.run(ort::inputs![tensor]).map_err(ort_error)?;
            let (shape, probabilities) =
                outputs[0].try_extract_tensor::<f32>().map_err(ort_error)?;
            let steps = shape[1] as usize;
            let classes = shape[2] as usize;
            for (slot, &index) in batch.iter().enumerate() {
                let rows = &probabilities[slot * steps * classes..(slot + 1) * steps * classes];
                let step_width = input_width as f32 / steps as f32;
                let scale = crops[index].image.width as f32 / resized_widths[slot] as f32;
                results[index] = Some(ctc_decode(rows, classes))
                    .filter(|decoded| decoded.score >= TEXT_SCORE_THRESHOLD)
                    .map(|decoded| {
                        decoded
                            .chars
                            .into_iter()
                            .filter_map(|(class, step)| {
                                let value = self.characters.get(class)?;
                                let x = (step as f32 + 0.5) * step_width * scale;
                                Some((value.clone(), x))
                            })
                            .collect()
                    });
            }
        }
        Ok(results)
    }
}

fn build_session(path: &Path) -> Result<Session, String> {
    let environment = crate::ocr::model_files::environment()?;
    let mut builder = Session::builder(environment).map_err(ort_error)?;
    // 大小核處理器上，預設會把運算平均分給所有核心，整體被較慢的節能核心拖住；
    // 只用效能核心反而快（實測小選區約 3 倍）。一般處理器回傳 None，維持預設。
    if let Some(threads) = performance_core_count() {
        builder = builder.with_intra_threads(threads).map_err(ort_error)?;
    }
    builder
        .commit_from_file(path)
        .map_err(|error| format!("載入 {} 失敗：{error}", path.display()))
}

/// 大小核處理器的效能核心數；不是大小核（或查不到）時回傳 None。
fn performance_core_count() -> Option<usize> {
    use windows_sys::Win32::System::SystemInformation::{
        GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION,
    };
    let mut bytes = 0u32;
    unsafe {
        GetSystemCpuSetInformation(std::ptr::null_mut(), 0, &mut bytes, std::ptr::null_mut(), 0);
    }
    let entry = std::mem::size_of::<SYSTEM_CPU_SET_INFORMATION>();
    if (bytes as usize) < entry {
        return None;
    }
    // 以 u64 配置，確保對齊符合結構要求。
    let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
    let ok = unsafe {
        GetSystemCpuSetInformation(
            buffer.as_mut_ptr().cast(),
            bytes,
            &mut bytes,
            std::ptr::null_mut(),
            0,
        )
    };
    if ok == 0 {
        return None;
    }
    // (效率等級, 群組, 實體核心)；每筆資料自帶長度。
    let mut cores: Vec<(u8, u16, u8)> = Vec::new();
    let mut offset = 0usize;
    while offset + entry <= bytes as usize {
        let info = unsafe {
            &*(buffer.as_ptr().cast::<u8>().add(offset) as *const SYSTEM_CPU_SET_INFORMATION)
        };
        if info.Size == 0 {
            break;
        }
        let set = unsafe { info.Anonymous.CpuSet };
        cores.push((set.EfficiencyClass, set.Group, set.CoreIndex));
        offset += info.Size as usize;
    }
    cores.sort_unstable();
    cores.dedup();
    let fastest = cores.last()?.0;
    if cores.first()?.0 == fastest {
        return None;
    }
    Some(cores.iter().filter(|core| core.0 == fastest).count())
}

fn ort_error(error: impl std::fmt::Display) -> String {
    format!("高精度識別失敗：{error}")
}

struct BgrImage {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl BgrImage {
    fn from_bgra(bgra: &[u8], width: u32, height: u32) -> Self {
        let mut data = Vec::with_capacity(width as usize * height as usize * 3);
        for px in bgra.chunks_exact(4) {
            data.extend_from_slice(&px[..3]);
        }
        Self {
            width,
            height,
            data,
        }
    }

    fn resized(&self, width: u32, height: u32) -> Self {
        let mut data = vec![0u8; width as usize * height as usize * 3];
        let xs = linear_taps(self.width as usize, width as usize);
        let ys = linear_taps(self.height as usize, height as usize);
        let stride = self.width as usize * 3;
        for (y, &(y0, y1, fy)) in ys.iter().enumerate() {
            for (x, &(x0, x1, fx)) in xs.iter().enumerate() {
                for c in 0..3 {
                    let p = |yy: usize, xx: usize| self.data[yy * stride + xx * 3 + c] as f32;
                    let top = p(y0, x0) * (1.0 - fx) + p(y0, x1) * fx;
                    let bottom = p(y1, x0) * (1.0 - fx) + p(y1, x1) * fx;
                    data[(y * width as usize + x) * 3 + c] =
                        (top * (1.0 - fy) + bottom * fy).round() as u8;
                }
            }
        }
        Self {
            width,
            height,
            data,
        }
    }
}

/// 對齊 OpenCV INTER_LINEAR 的取樣點：每個目標像素對應的兩個來源像素與權重。
fn linear_taps(source: usize, target: usize) -> Vec<(usize, usize, f32)> {
    let scale = source as f32 / target as f32;
    (0..target)
        .map(|t| {
            let position = (t as f32 + 0.5) * scale - 0.5;
            let mut index = position.floor();
            let mut fraction = position - index;
            if index < 0.0 {
                index = 0.0;
                fraction = 0.0;
            }
            let index = index as usize;
            if index >= source - 1 {
                (source - 1, source - 1, 0.0)
            } else {
                (index, index + 1, fraction)
            }
        })
        .collect()
}

/// 縮放後轉成模型要的 3×H×W 浮點格式（值域 -1～1），右側不足處補 0。
fn normalized_chw(image: &BgrImage, width: usize, height: usize, padded_width: usize) -> Vec<f32> {
    let resized = image.resized(width as u32, height as u32);
    let plane = height * padded_width;
    let mut out = vec![0f32; 3 * plane];
    for (i, px) in resized.data.chunks_exact(3).enumerate() {
        let (y, x) = (i / width, i % width);
        for (c, &value) in px.iter().enumerate() {
            out[c * plane + y * padded_width + x] = value as f32 / 127.5 - 1.0;
        }
    }
    out
}

fn round_to_32(value: f32) -> u32 {
    ((value / 32.0).round() * 32.0) as u32
}

/// 回傳處理後的圖，以及處理後座標換回原圖座標的倍率。
fn fit_within_bounds(image: BgrImage) -> (BgrImage, f32, f32) {
    let (w, h) = (image.width, image.height);
    let mut current = image;
    let resize = |img: &BgrImage, ratio: f32| {
        let rw = round_to_32((img.width as f32 * ratio).trunc());
        let rh = round_to_32((img.height as f32 * ratio).trunc());
        (rw > 0 && rh > 0).then(|| img.resized(rw, rh))
    };
    if w.max(h) > MAX_SIDE {
        let ratio = MAX_SIDE as f32 / w.max(h) as f32;
        if let Some(img) = resize(&current, ratio) {
            current = img;
        }
    }
    let min_side = current.width.min(current.height);
    if min_side < MIN_SIDE {
        let ratio = MIN_SIDE as f32 / min_side as f32;
        if let Some(img) = resize(&current, ratio) {
            current = img;
        }
    }
    let ratio_x = w as f32 / current.width as f32;
    let ratio_y = h as f32 / current.height as f32;
    (current, ratio_x, ratio_y)
}

fn pad_vertically(image: BgrImage) -> (BgrImage, u32) {
    let (w, h) = (image.width, image.height);
    if h > MIN_HEIGHT && (w as f32 / h as f32) <= MAX_WIDTH_HEIGHT_RATIO {
        return (image, 0);
    }
    let new_h = ((w as f32 / MAX_WIDTH_HEIGHT_RATIO) as u32).max(MIN_HEIGHT) * 2;
    let pad = new_h.abs_diff(h) / 2;
    let row = w as usize * 3;
    let mut data = vec![0u8; row * (h + pad * 2) as usize];
    data[pad as usize * row..(pad + h) as usize * row].copy_from_slice(&image.data);
    (
        BgrImage {
            width: w,
            height: h + pad * 2,
            data,
        },
        pad,
    )
}

fn det_target_size(width: u32, height: u32) -> (usize, usize) {
    let longest = width.max(height);
    let ratio = if longest > DET_LIMIT_SIDE {
        DET_LIMIT_SIDE as f32 / longest as f32
    } else {
        1.0
    };
    (
        round_to_32((width as f32 * ratio).trunc()) as usize,
        round_to_32((height as f32 * ratio).trunc()) as usize,
    )
}

/// 從找字模型的機率圖找出文字方框（[左, 上, 右, 下]，dest 圖的像素），已排成閱讀順序。
fn boxes_from_probability(
    probability: &[f32],
    width: usize,
    height: usize,
    dest_width: usize,
    dest_height: usize,
) -> Vec<[i32; 4]> {
    // 二值化後往右下擴 1 像素（對齊 2×2 膨脹）
    let mut mask = vec![false; width * height];
    for y in 0..height {
        for x in 0..width {
            let hit = |xx: usize, yy: usize| probability[yy * width + xx] > DET_THRESHOLD;
            mask[y * width + x] = hit(x, y)
                || (x > 0 && hit(x - 1, y))
                || (y > 0 && hit(x, y - 1))
                || (x > 0 && y > 0 && hit(x - 1, y - 1));
        }
    }

    let mut boxes = Vec::new();
    let mut visited = vec![false; width * height];
    let mut stack = Vec::new();
    for start in 0..width * height {
        if !mask[start] || visited[start] {
            continue;
        }
        if boxes.len() >= DET_MAX_CANDIDATES {
            break;
        }
        visited[start] = true;
        stack.push(start);
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        while let Some(index) = stack.pop() {
            let (x, y) = (index % width, index / width);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= width as i32 || ny >= height as i32 {
                        continue;
                    }
                    let neighbor = ny as usize * width + nx as usize;
                    if mask[neighbor] && !visited[neighbor] {
                        visited[neighbor] = true;
                        stack.push(neighbor);
                    }
                }
            }
        }
        if let Some(rect) = component_box(
            probability,
            [x0, y0, x1, y1],
            (width, height),
            (dest_width, dest_height),
        ) {
            boxes.push(rect);
        }
    }
    sort_reading_order(&mut boxes);
    boxes
}

fn component_box(
    probability: &[f32],
    [x0, y0, x1, y1]: [usize; 4],
    (width, height): (usize, usize),
    (dest_width, dest_height): (usize, usize),
) -> Option<[i32; 4]> {
    let w = (x1 - x0) as f32;
    let h = (y1 - y0) as f32;
    if w.min(h) < DET_MIN_SIZE {
        return None;
    }
    let mut sum = 0f32;
    for y in y0..=y1 {
        sum += probability[y * width + x0..=y * width + x1]
            .iter()
            .sum::<f32>();
    }
    let score = sum / ((x1 - x0 + 1) * (y1 - y0 + 1)) as f32;
    if score < DET_BOX_THRESHOLD {
        return None;
    }
    let distance = w * h * DET_UNCLIP_RATIO / (2.0 * (w + h));
    if (w + 2.0 * distance).min(h + 2.0 * distance) < DET_MIN_SIZE + 2.0 {
        return None;
    }
    let scale_x = |v: f32| {
        (v / width as f32 * dest_width as f32)
            .round()
            .clamp(0.0, dest_width as f32 - 1.0) as i32
    };
    let scale_y = |v: f32| {
        (v / height as f32 * dest_height as f32)
            .round()
            .clamp(0.0, dest_height as f32 - 1.0) as i32
    };
    let rect = [
        scale_x((x0 as f32 - distance).round()),
        scale_y((y0 as f32 - distance).round()),
        scale_x((x1 as f32 + distance).round()),
        scale_y((y1 as f32 + distance).round()),
    ];
    (rect[2] - rect[0] > 3 && rect[3] - rect[1] > 3).then_some(rect)
}

/// 先由上到下；上緣相近（同一行）的再由左到右。
fn sort_reading_order(boxes: &mut [[i32; 4]]) {
    boxes.sort_by_key(|b| b[1]);
    let mut line = 0;
    let mut keyed: Vec<(usize, [i32; 4])> = Vec::with_capacity(boxes.len());
    for (i, b) in boxes.iter().enumerate() {
        if i > 0 && b[1] - boxes[i - 1][1] >= LINE_Y_THRESHOLD {
            line += 1;
        }
        keyed.push((line, *b));
    }
    keyed.sort_by_key(|(line, b)| (*line, b[0]));
    for (slot, (_, b)) in boxes.iter_mut().zip(keyed) {
        *slot = b;
    }
}

struct Crop {
    image: BgrImage,
    /// 直式文字（高 ≥ 1.5 倍寬）會轉 90 度再辨識，此時無法換算字元位置。
    rotated: bool,
}

impl Crop {
    fn cut(source: &BgrImage, [x0, y0, x1, y1]: [i32; 4]) -> Self {
        let w = (x1 - x0).max(1) as usize;
        let h = (y1 - y0).max(1) as usize;
        let stride = source.width as usize * 3;
        let mut data = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            let sy = (y0 as usize + y).min(source.height as usize - 1);
            for x in 0..w {
                let sx = (x0 as usize + x).min(source.width as usize - 1);
                data.extend_from_slice(&source.data[sy * stride + sx * 3..][..3]);
            }
        }
        let image = BgrImage {
            width: w as u32,
            height: h as u32,
            data,
        };
        if h as f32 / w as f32 >= 1.5 {
            Self {
                image: rotate_counterclockwise(&image),
                rotated: true,
            }
        } else {
            Self {
                image,
                rotated: false,
            }
        }
    }

    fn aspect(&self) -> f32 {
        self.image.width as f32 / self.image.height as f32
    }

    /// 區塊內字元 x 位置換成區塊左緣起算的距離；直式區塊一律回傳中央。
    fn map_x(&self, x: f32) -> f32 {
        if self.rotated {
            self.image.height as f32 / 2.0
        } else {
            x
        }
    }
}

fn rotate_counterclockwise(image: &BgrImage) -> BgrImage {
    let (w, h) = (image.width as usize, image.height as usize);
    let mut data = vec![0u8; w * h * 3];
    for ny in 0..w {
        for nx in 0..h {
            let (sx, sy) = (w - 1 - ny, nx);
            data[(ny * h + nx) * 3..][..3].copy_from_slice(&image.data[(sy * w + sx) * 3..][..3]);
        }
    }
    BgrImage {
        width: h as u32,
        height: w as u32,
        data,
    }
}

struct Decoded {
    /// (字典索引, 時間步)
    chars: Vec<(usize, usize)>,
    score: f32,
}

/// CTC 解碼：每步取最可能的字，去掉連續重複與空白。
fn ctc_decode(rows: &[f32], classes: usize) -> Decoded {
    let mut chars = Vec::new();
    let mut confidence = 0f32;
    let mut previous = usize::MAX;
    for (step, row) in rows.chunks_exact(classes).enumerate() {
        // 取最大值的位置（相同時取最後一個）。字典近兩萬字，先以可批次比較的
        // 整數鍵找出最大值再找位置；排序規則與 f32::total_cmp 完全相同。
        let key = |value: &f32| {
            let bits = value.to_bits() as i32;
            bits ^ (((bits >> 31) as u32) >> 1) as i32
        };
        let best = row
            .iter()
            .map(key)
            .max()
            .expect("chunks_exact 只產生非空列");
        let class = row
            .iter()
            .rposition(|value| key(value) == best)
            .expect("最大值一定在列內");
        let probability = row[class];
        if class != previous && class != 0 {
            chars.push((class, step));
            confidence += probability;
        }
        previous = class;
    }
    let score = if chars.is_empty() {
        0.0
    } else {
        confidence / chars.len() as f32
    };
    Decoded { chars, score }
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("../../tests/1_tests/ocr.paddle.tests.rs");
}
