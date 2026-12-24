pub mod model_files;
mod paddle;

use std::sync::{mpsc, OnceLock, Weak};

use windows::core::Interface;
use windows::Foundation::Rect;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::Buffer;
use windows::Win32::System::WinRT::{
    IBufferByteAccess, RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_OCR_COMPLETE: u32 = WM_APP + 0x41;

#[derive(Clone, Debug, PartialEq)]
pub struct RecognizedWord {
    pub text: String,
    pub rect: [i32; 4],
    pub line: usize,
    /// 複製文字時，與同一行前一個字之間要不要加空格。
    pub space_before: bool,
}

#[derive(Debug)]
pub struct OcrFailure {
    pub message: String,
    pub can_open_language_settings: bool,
}

#[derive(Debug)]
pub struct OcrOutput {
    pub words: Vec<RecognizedWord>,
    pub can_open_language_settings: bool,
    /// 這次用一般識別，且高精度識別尚未下載：提示使用者可以下載。
    pub offer_download: bool,
}

pub struct OcrJob {
    pub hwnd: isize,
    pub bgra: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub origin: (i32, i32),
    pub reply: mpsc::Sender<Result<OcrOutput, OcrFailure>>,
    pub window_alive: Weak<()>,
}

static WORKER: OnceLock<mpsc::SyncSender<OcrJob>> = OnceLock::new();

pub fn submit(job: OcrJob) -> Result<(), String> {
    let sender = if let Some(sender) = WORKER.get() {
        sender
    } else {
        let (sender, receiver) = mpsc::sync_channel(2);
        std::thread::Builder::new()
            .name("capture-ocr".into())
            .spawn(move || worker_loop(receiver))
            .map_err(|e| {
                crate::localized_format!(
                    "無法啟動文字識別：{e}",
                    "Could not start text recognition: {e}"
                )
            })?;
        let _ = WORKER.set(sender);
        WORKER.get().expect("OCR worker was just set")
    };
    sender.try_send(job).map_err(|e| match e {
        mpsc::TrySendError::Full(_) => crate::language::tr(
            "文字識別忙碌中，請稍後再試",
            "Text recognition is busy. Try again later.",
        )
        .into(),
        mpsc::TrySendError::Disconnected(_) => {
            crate::language::tr("文字識別背景工作已停止", "Text recognition has stopped").into()
        }
    })
}

fn worker_loop(receiver: mpsc::Receiver<OcrJob>) {
    let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    if let Err(error) = initialized {
        let message = crate::localized_format!(
            "無法初始化 Windows 文字識別：{error}",
            "Could not start Windows text recognition: {error}"
        );
        while let Ok(job) = receiver.recv() {
            send_response(
                job,
                Err(OcrFailure {
                    message: message.clone(),
                    can_open_language_settings: false,
                }),
            );
        }
        return;
    }

    let mut recognizer = None;
    let mut paddle = PaddleState::NotLoaded;
    while let Ok(job) = receiver.recv() {
        let result = match recognize_paddle(&mut paddle, &job) {
            Some(output) => Ok(output),
            None => recognize(&mut recognizer, &job),
        };
        send_response(job, result);
    }
    unsafe { RoUninitialize() };
}

fn send_response(job: OcrJob, result: Result<OcrOutput, OcrFailure>) {
    let hwnd = job.hwnd;
    let _ = job.reply.send(result);
    if job.window_alive.upgrade().is_some() {
        unsafe {
            PostMessageW(hwnd as *mut core::ffi::c_void, WM_OCR_COMPLETE, 0, 0);
        }
    }
}

enum PaddleState {
    NotLoaded,
    Loaded(Box<paddle::PaddleEngine>),
    /// 載入或執行失敗過，本次執行期間改用一般識別。
    Broken,
}

/// 已下載高精度識別時使用；未下載或失敗時回傳 None，改走 Windows 識別。
fn recognize_paddle(state: &mut PaddleState, job: &OcrJob) -> Option<OcrOutput> {
    if !model_files::installed() {
        if matches!(state, PaddleState::Loaded(_)) {
            *state = PaddleState::NotLoaded;
        }
        return None;
    }
    if matches!(state, PaddleState::NotLoaded) {
        let (det, rec) = model_files::model_paths()?;
        *state = match paddle::PaddleEngine::load(&det, &rec) {
            Ok(engine) => PaddleState::Loaded(Box::new(engine)),
            Err(error) => {
                log::error!("High-accuracy OCR unavailable: {error}");
                PaddleState::Broken
            }
        };
    }
    let PaddleState::Loaded(engine) = state else {
        return None;
    };
    match engine.recognize(&job.bgra, job.width, job.height) {
        Ok(lines) => Some(OcrOutput {
            words: words_from_lines(&lines, job.origin),
            can_open_language_settings: false,
            offer_download: false,
        }),
        Err(error) => {
            log::error!("High-accuracy OCR failed: {error}");
            *state = PaddleState::Broken;
            None
        }
    }
}

/// 把每行結果切成可選取的字：中日韓文字一字一格，其他文字以空格分詞。
fn words_from_lines(lines: &[paddle::TextLine], origin: (i32, i32)) -> Vec<RecognizedWord> {
    let mut words: Vec<RecognizedWord> = Vec::new();
    let mut line_index = 0;
    let mut previous: Option<[f32; 4]> = None;
    for line in lines {
        let center = (line.rect[1] + line.rect[3]) / 2.0;
        // 中心落在上一個方框的上下範圍內，視為同一行
        let same_line = previous.is_some_and(|rect| center >= rect[1] && center <= rect[3]);
        if previous.is_some() && !same_line {
            line_index += 1;
        }
        previous = Some(line.rect);

        let chars = &line.text;
        let boundary = |i: usize| -> f32 {
            if i == 0 {
                line.rect[0]
            } else if i >= chars.len() {
                line.rect[2]
            } else {
                (chars[i - 1].center_x + chars[i].center_x) / 2.0
            }
        };
        // 同一行的不同方框（相隔較遠的兩段字）之間以空格分開
        let mut space_before = same_line && !words.is_empty();
        let mut start: Option<usize> = None;
        let push = |words: &mut Vec<RecognizedWord>, first: usize, end: usize, space: &mut bool| {
            let text: String = chars[first..end].iter().map(|c| c.value.as_str()).collect();
            words.push(RecognizedWord {
                text,
                rect: [
                    origin.0 + boundary(first).floor() as i32,
                    origin.1 + line.rect[1].floor() as i32,
                    origin.0 + boundary(end).ceil() as i32,
                    origin.1 + line.rect[3].ceil() as i32,
                ],
                line: line_index,
                space_before: *space,
            });
            *space = false;
        };
        for (i, ch) in chars.iter().enumerate() {
            let blank = ch.value.trim().is_empty();
            let cjk = ch.value.chars().any(is_cjk);
            if blank || cjk {
                if let Some(first) = start.take() {
                    push(&mut words, first, i, &mut space_before);
                }
            }
            if blank {
                space_before = true;
            } else if cjk {
                push(&mut words, i, i + 1, &mut space_before);
            } else if start.is_none() {
                start = Some(i);
            }
        }
        if let Some(first) = start {
            push(&mut words, first, chars.len(), &mut space_before);
        }
    }
    words
}

fn is_cjk(value: char) -> bool {
    matches!(value as u32,
        0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF
        | 0x20000..=0x2FA1F)
}

/// Windows 識別把中文一字一格、英文一詞一格，兩個英數字詞之間才補空格。
fn windows_needs_space(previous: &str, current: &str) -> bool {
    let Some(left) = previous.chars().rev().find(|c| !c.is_whitespace()) else {
        return false;
    };
    let Some(right) = current.chars().find(|c| !c.is_whitespace()) else {
        return false;
    };
    is_latin_word_char(left) && is_latin_word_char(right)
}

fn is_latin_word_char(value: char) -> bool {
    value.is_ascii_alphanumeric() || matches!(value, '\'' | '’' | '-' | '_')
}

fn recognize(
    cached_recognizer: &mut Option<Recognizer>,
    job: &OcrJob,
) -> Result<OcrOutput, OcrFailure> {
    if cached_recognizer.is_none() {
        *cached_recognizer = Some(create_engine()?);
    }
    let recognizer = cached_recognizer.as_ref().unwrap();
    let engine = &recognizer.engine;
    let max_dimension = OcrEngine::MaxImageDimension().map_err(system_error)?;
    let prepared = prepare_pixels(&job.bgra, job.width, job.height, max_dimension)?;
    let (pixels, width, height) = (&prepared.pixels, prepared.width, prepared.height);
    let buffer = Buffer::Create(pixels.len().try_into().map_err(|_| {
        OcrFailure {
            message: crate::language::tr(
                "選區太大，無法進行文字識別",
                "Selection too large for text recognition",
            )
            .into(),
            can_open_language_settings: false,
        }
    })?)
    .map_err(system_error)?;
    let access: IBufferByteAccess = buffer.cast().map_err(system_error)?;
    unsafe {
        let destination = access.Buffer().map_err(system_error)?;
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), destination, pixels.len());
    }
    buffer
        .SetLength(pixels.len() as u32)
        .map_err(system_error)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        width as i32,
        height as i32,
    )
    .map_err(system_error)?;
    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(system_error)?
        .get()
        .map_err(system_error)?;
    let lines = result.Lines().map_err(system_error)?;
    let mut recognized = Vec::new();
    for line_index in 0..lines.Size().map_err(system_error)? {
        let line = lines.GetAt(line_index).map_err(system_error)?;
        let words = line.Words().map_err(system_error)?;
        for word_index in 0..words.Size().map_err(system_error)? {
            let word = words.GetAt(word_index).map_err(system_error)?;
            let text = word.Text().map_err(system_error)?.to_string_lossy();
            if text.trim().is_empty() {
                continue;
            }
            let rect = word.BoundingRect().map_err(system_error)?;
            let space_before = recognized.last().is_some_and(|previous: &RecognizedWord| {
                previous.line == line_index as usize && windows_needs_space(&previous.text, &text)
            });
            recognized.push(RecognizedWord {
                text,
                rect: prepared.map_rect(rect, job.origin),
                space_before,
                line: line_index as usize,
            });
        }
    }
    Ok(OcrOutput {
        words: recognized,
        can_open_language_settings: recognizer.can_open_language_settings,
        offer_download: model_files::should_offer_download(),
    })
}

struct Recognizer {
    engine: OcrEngine,
    can_open_language_settings: bool,
}

fn create_engine() -> Result<Recognizer, OcrFailure> {
    let languages = OcrEngine::AvailableRecognizerLanguages().map_err(system_error)?;
    let mut fallback = None;
    let mut traditional = None;
    for index in 0..languages.Size().map_err(system_error)? {
        let language = languages.GetAt(index).map_err(system_error)?;
        let tag = language
            .LanguageTag()
            .map_err(system_error)?
            .to_string_lossy();
        if tag.eq_ignore_ascii_case("zh-Hant-TW") {
            return OcrEngine::TryCreateFromLanguage(&language)
                .map(|engine| Recognizer {
                    engine,
                    can_open_language_settings: false,
                })
                .map_err(system_error);
        }
        if traditional.is_none() && tag.to_ascii_lowercase().starts_with("zh-hant") {
            traditional = Some(language.clone());
        }
        if fallback.is_none() {
            fallback = Some(language);
        }
    }
    if let Some(language) = traditional {
        return OcrEngine::TryCreateFromLanguage(&language)
            .map(|engine| Recognizer {
                engine,
                can_open_language_settings: false,
            })
            .map_err(system_error);
    }
    if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(Recognizer {
            engine,
            can_open_language_settings: true,
        });
    }
    if let Some(language) = fallback {
        return OcrEngine::TryCreateFromLanguage(&language)
            .map(|engine| Recognizer {
                engine,
                can_open_language_settings: true,
            })
            .map_err(system_error);
    }
    Err(OcrFailure {
        message: crate::language::tr(
            "Windows 尚未安裝可用的文字識別語言包",
            "No Windows text recognition languages installed",
        )
        .into(),
        can_open_language_settings: true,
    })
}

/// 交給 Windows 前在圖片四周補的空白（像素，放大後的尺寸）。
const OCR_PADDING: u32 = 16;
/// 對比拉伸時忽略最暗、最亮各 0.5% 的像素，避免少數雜點影響。
const STRETCH_IGNORE_PER_MILLE: u64 = 5;
/// 明暗差距小於此值時視為純色區塊，不拉伸對比。
const MIN_STRETCH_RANGE: u32 = 24;
/// 明暗差距達到此值時文字已夠清楚，不拉伸對比（實測拉伸清楚的字反而變差）。
const MAX_STRETCH_RANGE: u32 = 128;

struct PreparedImage {
    pixels: Vec<u8>,
    width: u32,
    height: u32,
    source_width: u32,
    source_height: u32,
    scale: u32,
    padding: u32,
}

impl PreparedImage {
    /// 把 OCR 回傳的方框（處理後圖片座標）換回螢幕座標，並夾在選區內。
    fn map_rect(&self, rect: Rect, origin: (i32, i32)) -> [i32; 4] {
        let scale = self.scale as f32;
        let padding = self.padding as f32;
        let convert = |value: f32, limit: u32, round_up: bool| {
            let local = (value - padding) / scale;
            let local = if round_up {
                local.ceil()
            } else {
                local.floor()
            };
            (local as i32).clamp(0, limit as i32)
        };
        [
            origin.0 + convert(rect.X, self.source_width, false),
            origin.1 + convert(rect.Y, self.source_height, false),
            origin.0 + convert(rect.X + rect.Width, self.source_width, true),
            origin.1 + convert(rect.Y + rect.Height, self.source_height, true),
        ]
    }
}

fn prepare_pixels(
    bgra: &[u8],
    width: u32,
    height: u32,
    max_dimension: u32,
) -> Result<PreparedImage, OcrFailure> {
    if width > max_dimension || height > max_dimension {
        return Err(OcrFailure {
            message: crate::localized_format!(
                "選區超過 Windows 文字識別上限（{max_dimension}px）",
                "Selection exceeds the Windows limit ({max_dimension}px)"
            ),
            can_open_language_settings: false,
        });
    }

    // 1. 轉成灰階並統計明暗分布
    let mut gray = Vec::with_capacity(width as usize * height as usize);
    let mut histogram = [0u64; 256];
    for px in bgra.chunks_exact(4) {
        let value = ((px[2] as u32 * 77 + px[1] as u32 * 150 + px[0] as u32 * 29) >> 8) as u8;
        histogram[value as usize] += 1;
        gray.push(value);
    }

    // 2. 文字太淡時拉開對比
    let lut = build_tone_curve(&histogram, gray.len() as u64);
    for value in gray.iter_mut() {
        *value = lut[*value as usize];
    }
    let background = lut[percentile(&histogram, gray.len() as u64, 500) as usize];

    // 3. 小選區平滑放大 2 倍
    let scale = if width <= 1000
        && height <= 400
        && width.saturating_mul(2) <= max_dimension
        && height.saturating_mul(2) <= max_dimension
    {
        2
    } else {
        1
    };
    let (gray, scaled_width, scaled_height) = if scale == 2 {
        (
            upscale_2x(&gray, width as usize, height as usize),
            width * 2,
            height * 2,
        )
    } else {
        (gray, width, height)
    };

    // 4. 四周補一圈背景色的空白，讓貼邊的字也認得到
    let padding = if scaled_width + OCR_PADDING * 2 <= max_dimension
        && scaled_height + OCR_PADDING * 2 <= max_dimension
    {
        OCR_PADDING
    } else {
        0
    };
    let out_width = scaled_width + padding * 2;
    let out_height = scaled_height + padding * 2;
    let mut pixels = Vec::with_capacity(out_width as usize * out_height as usize * 4);
    let pad_row = |pixels: &mut Vec<u8>, count: u32| {
        for _ in 0..count {
            pixels.extend_from_slice(&[background, background, background, 255]);
        }
    };
    pad_row(&mut pixels, out_width * padding);
    for row in gray.chunks_exact(scaled_width as usize) {
        pad_row(&mut pixels, padding);
        for &value in row {
            pixels.extend_from_slice(&[value, value, value, 255]);
        }
        pad_row(&mut pixels, padding);
    }
    pad_row(&mut pixels, out_width * padding);

    Ok(PreparedImage {
        pixels,
        width: out_width,
        height: out_height,
        source_width: width,
        source_height: height,
        scale,
        padding,
    })
}

/// 回傳第 `per_mille`/1000 位置的灰階值（`per_mille` < 1000）。
fn percentile(histogram: &[u64; 256], total: u64, per_mille: u64) -> u8 {
    let target = total * per_mille / 1000;
    let mut seen = 0u64;
    for (value, &count) in histogram.iter().enumerate() {
        seen += count;
        if seen > target {
            return value as u8;
        }
    }
    255
}

fn build_tone_curve(histogram: &[u64; 256], total: u64) -> [u8; 256] {
    let low = percentile(histogram, total, STRETCH_IGNORE_PER_MILLE) as u32;
    let high = percentile(histogram, total, 1000 - STRETCH_IGNORE_PER_MILLE) as u32;
    let range = high.saturating_sub(low);
    if !(MIN_STRETCH_RANGE..MAX_STRETCH_RANGE).contains(&range) {
        return std::array::from_fn(|value| value as u8);
    }
    let mut lut = [0u8; 256];
    for (value, slot) in lut.iter_mut().enumerate() {
        let value = value as u32;
        *slot = ((value.clamp(low, high) - low) * 255 / range) as u8;
    }
    lut
}

/// 平滑放大 2 倍（每個新像素取周圍四點加權平均，邊緣不會鋸齒）。
fn upscale_2x(gray: &[u8], width: usize, height: usize) -> Vec<u8> {
    let taps = |target: usize, size: usize| {
        let near = target / 2;
        let far = if target.is_multiple_of(2) {
            near.saturating_sub(1)
        } else {
            (near + 1).min(size - 1)
        };
        (near, far)
    };
    let out_width = width * 2;
    let mut out = vec![0u8; out_width * height * 2];
    for ty in 0..height * 2 {
        let (y0, y1) = taps(ty, height);
        let row0 = &gray[y0 * width..(y0 + 1) * width];
        let row1 = &gray[y1 * width..(y1 + 1) * width];
        let out_row = &mut out[ty * out_width..(ty + 1) * out_width];
        for (tx, slot) in out_row.iter_mut().enumerate() {
            let (x0, x1) = taps(tx, width);
            let sum =
                9 * row0[x0] as u32 + 3 * row0[x1] as u32 + 3 * row1[x0] as u32 + row1[x1] as u32;
            *slot = ((sum + 8) / 16) as u8;
        }
    }
    out
}

fn system_error(error: windows::core::Error) -> OcrFailure {
    OcrFailure {
        message: crate::localized_format!(
            "Windows 文字識別失敗：{error}",
            "Windows text recognition failed: {error}"
        ),
        can_open_language_settings: false,
    }
}

#[cfg(test)]
mod tests {
    use super::{prepare_pixels, submit, OcrJob, Rect, OCR_PADDING};

    fn line(text: &str, rect: [f32; 4]) -> super::paddle::TextLine {
        let step = (rect[2] - rect[0]) / text.chars().count() as f32;
        super::paddle::TextLine {
            text: text
                .chars()
                .enumerate()
                .map(|(i, c)| super::paddle::RecognizedChar {
                    value: c.to_string(),
                    center_x: rect[0] + step * (i as f32 + 0.5),
                })
                .collect(),
            rect,
        }
    }

    fn bgra_from_gray(values: &[u8]) -> Vec<u8> {
        values.iter().flat_map(|&v| [v, v, v, 255]).collect()
    }

    fn core_gray(prepared: &super::PreparedImage) -> Vec<u8> {
        let pad = prepared.padding as usize;
        let w = prepared.width as usize;
        let mut out = Vec::new();
        for y in pad..prepared.height as usize - pad {
            for x in pad..w - pad {
                out.push(prepared.pixels[(y * w + x) * 4]);
            }
        }
        out
    }

    include!("../tests/1_tests/ocr.tests.rs");

    include!("../tests/0_tests/ocr.tests.rs");

    include!("../tests/7_tests/ocr.tests.rs");
}
