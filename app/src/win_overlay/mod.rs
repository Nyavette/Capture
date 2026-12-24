//! Win32 native overlay — GDI BitBlt, zero flash.

pub(crate) mod aa;
#[cfg(test)]
#[path = "../../tests/7_tests/win_overlay.bench.rs"]
mod bench;
pub(crate) mod brush;
#[cfg(test)]
#[path = "../../tests/1_tests/win_overlay.e2e.rs"]
mod e2e;
mod event;
pub(crate) mod gdi;
mod resources;
mod session;
pub(crate) mod shapes;
mod text;
mod text_recognition;
mod text_selection;
pub(crate) mod toolbar;
mod toolbar_layout;
#[cfg(not(test))]
mod window_preview;

use std::ptr;
use std::sync::atomic::{AtomicU8, Ordering};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::Ime::ImmAssociateContext;
#[cfg(not(test))]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

#[cfg(test)]
thread_local! {
    static TEST_CTRL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[inline]
fn modifier_down(key: u16) -> bool {
    #[cfg(test)]
    {
        key == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL && TEST_CTRL.get()
    }
    #[cfg(not(test))]
    unsafe {
        GetAsyncKeyState(key as i32) < 0
    }
}
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::edit::EditPlan;
use crate::platform::windows::{app_icon, create_dib_uninit, wide};
use gdi::*;
use resources::OverlayResources;
pub(crate) use session::MosaicStyle;
pub use session::OverlayAction;
use session::{sel_rect, OverlaySession, ResizeEdge, ToolMode, MIN_SELECTION_PX};
use shapes::ArrowStyle;
use text_recognition::TextMode;

// ── color constants (BGR format for GDI) ───────
const COLOR_WHITE: u32 = 0x00FFFFFF;
const MAG_BORDER_COLOR: u32 = 0x00FF9640;
const MAG_CROSS_COLOR: u32 = 0x00B4FF40;
const MAG_INFO_BG_COLOR: u32 = 0x00282828;
const MAG_COORD_COLOR: u32 = 0x00B4B4B4;

pub struct OverlayResult {
    pub action: OverlayAction,
    pub edit: EditPlan,
    /// 編輯釘選圖時使用者把釘選圖移動的距離（`edit` 仍以開啟時的位置為準）。
    pub pin_offset: (i32, i32),
}

/// 要編輯的釘選圖：螢幕位置（x, y, 寬, 高），與編輯畫面顯示後要執行的動作
/// （呼叫端藉此隱藏真正的釘選圖；overlay 不需要知道釘選圖視窗）。
pub struct PinEditTarget {
    pub rect: (i32, i32, i32, i32),
    pub on_shown: Box<dyn FnOnce()>,
}

// 0 = Pixelate, 1 = GaussianBlur
static LAST_MOSAIC_STYLE: AtomicU8 = AtomicU8::new(0);

fn load_mosaic_style() -> MosaicStyle {
    match LAST_MOSAIC_STYLE.load(Ordering::Relaxed) {
        1 => MosaicStyle::GaussianBlur,
        _ => MosaicStyle::Pixelate,
    }
}

fn save_mosaic_style(s: MosaicStyle) {
    let v = match s {
        MosaicStyle::Pixelate => 0,
        MosaicStyle::GaussianBlur => 1,
    };
    LAST_MOSAIC_STYLE.store(v, Ordering::Relaxed);
}

// 0 = Arrow, 1 = Line
static LAST_ARROW_STYLE: AtomicU8 = AtomicU8::new(0);

fn load_arrow_style() -> ArrowStyle {
    match LAST_ARROW_STYLE.load(Ordering::Relaxed) {
        1 => ArrowStyle::Line,
        _ => ArrowStyle::Arrow,
    }
}

fn save_arrow_style(s: ArrowStyle) {
    let v = match s {
        ArrowStyle::Arrow => 0,
        ArrowStyle::Line => 1,
    };
    LAST_ARROW_STYLE.store(v, Ordering::Relaxed);
}

// Highlighter fill alpha (raw 0-255, default 115 ≈ 45%)
static LAST_HIGHLIGHT_ALPHA: AtomicU8 = AtomicU8::new(115);

fn load_highlight_alpha() -> u8 {
    LAST_HIGHLIGHT_ALPHA.load(Ordering::Relaxed)
}

fn save_highlight_alpha(a: u8) {
    LAST_HIGHLIGHT_ALPHA.store(a, Ordering::Relaxed);
}

/// 上次完成截圖的選取區（left, top, right, bottom）；下次開啟選取畫面時顯示提示框。
/// 第一個欄位：是否已從檔案讀過（程式重開後第一次截圖才讀一次）。
static LAST_SELECTION: std::sync::Mutex<(bool, Option<[i32; 4]>)> =
    std::sync::Mutex::new((false, None));

/// 記住上次選取區的檔案；測試時不讀寫，避免動到使用者的資料。
fn last_selection_path() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    Some(
        std::path::PathBuf::from(std::env::var_os("APPDATA")?)
            .join("Nyavette")
            .join("Capture")
            .join("last_selection.txt"),
    )
}

fn parse_selection(text: &str) -> Option<[i32; 4]> {
    let mut parts = text.split_whitespace().map(|part| part.parse::<i32>().ok());
    let s = [
        parts.next()??,
        parts.next()??,
        parts.next()??,
        parts.next()??,
    ];
    (parts.next().is_none() && s[2] > s[0] && s[3] > s[1]).then_some(s)
}

fn format_selection(s: [i32; 4]) -> String {
    format!("{} {} {} {}", s[0], s[1], s[2], s[3])
}

fn load_last_selection() -> Option<[i32; 4]> {
    let mut last = LAST_SELECTION.lock().unwrap_or_else(|e| e.into_inner());
    if !last.0 {
        last.0 = true;
        last.1 = last_selection_path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| parse_selection(&text));
    }
    last.1
}

fn save_last_selection(selection: Option<[i32; 4]>) {
    let mut last = LAST_SELECTION.lock().unwrap_or_else(|e| e.into_inner());
    let changed = !last.0 || last.1 != selection;
    *last = (true, selection);
    drop(last);
    let (true, Some(selection), Some(path)) = (changed, selection, last_selection_path()) else {
        return;
    };
    // 在背景寫檔，不拖慢截圖後的複製或存檔。
    if let Err(error) = std::thread::Builder::new()
        .name("capture-selection-save".into())
        .spawn(move || {
            static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
            if LAST_SELECTION.lock().unwrap_or_else(|e| e.into_inner()).1 != Some(selection) {
                return;
            }
            let save = || -> std::io::Result<()> {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
                std::fs::write(&tmp, format_selection(selection))?;
                std::fs::rename(tmp, &path)
            };
            if let Err(e) = save() {
                log::error!("Save last selection: {e}");
            }
        })
    {
        log::error!("Start selection writer: {error}");
    }
}

// ── internal state ──────────────────────────────

struct State {
    layer: std::cell::RefCell<gdi::Layer>,
    /// 上一幀各個動態元素的範圍；None 代表下一幀需整面重繪。
    frame: std::cell::Cell<Option<gdi::Frame>>,
    /// 合成畫面目前與暗色底圖完全相同（開啟時已一併填好），第一幀不必再複製一次。
    compose_is_dark: std::cell::Cell<bool>,
    pub width: i32,
    pub height: i32,
    // Pre-built DCs with bitmaps
    pub hdc_orig: HDC,
    pub hdc_dark: HDC,
    pub hdc_compose: HDC,
    // Raw pointer to orig DIB bits for direct
    // pixel reads (avoids slow GetPixel calls)
    pub orig_bits: *const u8,
    pub compose_bits: *mut u8,
    // Cached GDI objects (created once, reused
    // every paint to avoid kernel alloc churn)
    pub mag_font: HFONT,
    pub pen_border: HPEN,
    pub pen_cross: HPEN,
    pub pen_white: HPEN,
    pub pen_info_border: HPEN,
    pub pen_sel_border: HPEN,
    pub brush_info_bg: HBRUSH,
    session: OverlaySession,
}

impl std::ops::Deref for State {
    type Target = OverlaySession;

    fn deref(&self) -> &Self::Target {
        &self.session
    }
}

impl std::ops::DerefMut for State {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.session
    }
}

fn colorref_to_rgb(cr: u32) -> (u8, u8, u8) {
    let r = (cr & 0xFF) as u8;
    let g = ((cr >> 8) & 0xFF) as u8;
    let b = ((cr >> 16) & 0xFF) as u8;
    (r, g, b)
}

fn color_text_at_bgra(pixels: &[u8], width: usize, height: usize, x: i32, y: i32) -> String {
    let px = x.clamp(0, width as i32 - 1) as usize;
    let py = y.clamp(0, height as i32 - 1) as usize;
    let off = (py * width + px) * 4;
    format!(
        "#{:02X}{:02X}{:02X}",
        pixels[off + 2],
        pixels[off + 1],
        pixels[off]
    )
}

// ── public entry point ──────────────────────────

/// 截圖像素的寫入端。呼叫端只提供「把第 N 列起的像素寫進這塊記憶體」的函式，
/// 由多個核心同時填入原圖，並順手產生暗色底圖與第一幀畫面。
pub struct PixelSink {
    orig: *mut u8,
    dark: *mut u8,
    compose: *mut u8,
    width: usize,
    height: usize,
    darken: bool,
}

/// 每次處理的列數：讓「複製 → 變暗 → 寫入畫面」三步都在處理器快取內完成。
const FILL_BLOCK_ROWS: usize = 24;

impl PixelSink {
    pub fn size(&self) -> (u32, u32) {
        (self.width as u32, self.height as u32)
    }

    /// `source(first_row, rows)`：把自 `first_row` 列起的 BGRA 像素寫入 `rows`
    /// （長度為整數列 × 寬 × 4）。會從多條執行緒同時呼叫，各自負責不重疊的列。
    pub fn fill_rows(&mut self, source: impl Fn(usize, &mut [u8]) + Sync) {
        let row_bytes = self.width * 4;
        let total = row_bytes * self.height;
        if total == 0 {
            return;
        }
        let threads = crate::pixel_effects::band_count(self.width * self.height);
        let band_bytes = self.height.div_ceil(threads) * row_bytes;
        let darken = self.darken;
        // 三個緩衝區大小相同且互不重疊，建立後尚未交給 GDI 繪製。
        let (orig, dark, compose) = unsafe {
            (
                std::slice::from_raw_parts_mut(self.orig, total),
                std::slice::from_raw_parts_mut(self.dark, total),
                std::slice::from_raw_parts_mut(self.compose, total),
            )
        };
        let work = |band: usize, orig: &mut [u8], dark: &mut [u8], compose: &mut [u8]| {
            let block_bytes = FILL_BLOCK_ROWS * row_bytes;
            let first_row = band * band_bytes / row_bytes;
            let blocks = orig
                .chunks_mut(block_bytes)
                .zip(dark.chunks_mut(block_bytes))
                .zip(compose.chunks_mut(block_bytes));
            for (index, ((orig, dark), compose)) in blocks.enumerate() {
                source(first_row + index * FILL_BLOCK_ROWS, orig);
                if darken {
                    darken_into(orig, dark);
                } else {
                    dark.copy_from_slice(orig);
                }
                compose.copy_from_slice(dark);
            }
        };
        let mut bands = orig
            .chunks_mut(band_bytes)
            .zip(dark.chunks_mut(band_bytes))
            .zip(compose.chunks_mut(band_bytes))
            .enumerate();
        let first = bands.next();
        std::thread::scope(|scope| {
            for (band, ((orig, dark), compose)) in bands {
                let work = &work;
                scope.spawn(move || work(band, orig, dark, compose));
            }
            if let Some((band, ((orig, dark), compose))) = first {
                work(band, orig, dark, compose);
            }
        });
    }
}

/// 將 `source` 的 BGRA 像素變暗後寫入 `target`（兩者等長）。
fn darken_into(source: &[u8], target: &mut [u8]) {
    debug_assert_eq!(source.len(), target.len());
    #[cfg(target_arch = "x86_64")]
    let (source, target) = {
        use std::arch::x86_64::*;
        let end = source.len().min(target.len()) & !15;
        // SSE2 is baseline on x64. Each unpacked byte is shifted left by
        // eight; multiplying high gives floor(c * factor / 256) exactly.
        // The two slices are disjoint, each iteration reads/writes 16 bytes.
        unsafe {
            let factors = _mm_set_epi16(256, 100, 100, 100, 256, 100, 100, 100);
            let zero = _mm_setzero_si128();
            for off in (0..end).step_by(16) {
                let block = _mm_loadu_si128(source.as_ptr().add(off).cast());
                let lo = _mm_mulhi_epu16(_mm_unpacklo_epi8(zero, block), factors);
                let hi = _mm_mulhi_epu16(_mm_unpackhi_epi8(zero, block), factors);
                _mm_storeu_si128(
                    target.as_mut_ptr().add(off).cast(),
                    _mm_packus_epi16(lo, hi),
                );
            }
        }
        (&source[end..], &mut target[end..])
    };
    for (target, source) in target.chunks_exact_mut(4).zip(source.chunks_exact(4)) {
        let pixel = u32::from_le_bytes([source[0], source[1], source[2], source[3]]);
        target.copy_from_slice(&darken_pixel(pixel).to_le_bytes());
    }
}

/// 填入原始 BGRA 像素後才開啟選取畫面；填入失敗會立即釋放資源。
/// `pin_edit`：編輯釘選圖模式——畫面不變暗、一開啟就框好釘選圖並顯示工具列，選取區固定。
pub fn run_overlay_with<F>(
    width: u32,
    height: u32,
    pin_edit: Option<PinEditTarget>,
    fill: F,
) -> Result<OverlayResult, String>
where
    F: FnOnce(&mut PixelSink) -> Result<(), String>,
{
    let darken = pin_edit.is_none();
    unsafe {
        // 先建立（尚未顯示的）視窗：這段時間顯示卡正在回傳截圖像素，兩件事同時進行。
        let window = OverlayWindow::create(width as i32, height as i32)?;
        let resources = prepare_buffers(width, height, darken, fill)?;
        Ok(run_overlay_inner(
            width as i32,
            height as i32,
            pin_edit,
            resources,
            window,
        ))
    }
}

/// 選取畫面的視窗與視窗類別；離開作用域時一併銷毀，錯誤路徑不會殘留視窗。
struct OverlayWindow {
    hwnd: HWND,
    class_name: Vec<u16>,
}

impl OverlayWindow {
    unsafe fn create(w: i32, h: i32) -> Result<Self, String> {
        let class_name = wide("CaptureOverlay");
        let hinstance = 0 as HINSTANCE;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(event::wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: std::mem::size_of::<*mut State>() as i32,
            hInstance: hinstance,
            hIcon: app_icon(),
            hCursor: LoadCursorW(0 as HINSTANCE, IDC_CROSS),
            hbrBackground: 0 as HBRUSH,
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: 0 as HICON,
        };
        RegisterClassExW(&wc);
        // 先不顯示：等像素與狀態都備妥才顯示並立即繪製，畫面不會閃過未繪製的視窗。
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST,
            class_name.as_ptr(),
            wide("Capture Overlay").as_ptr(),
            WS_POPUP,
            0,
            0,
            w,
            h,
            0 as HWND,
            0 as HMENU,
            hinstance,
            ptr::null(),
        );
        if hwnd.is_null() {
            UnregisterClassW(class_name.as_ptr(), hinstance);
            return Err(crate::language::tr(
                "無法建立截圖選取視窗",
                "Could not open the selection window",
            )
            .into());
        }
        Ok(Self { hwnd, class_name })
    }
}

impl Drop for OverlayWindow {
    fn drop(&mut self) {
        unsafe {
            // 視窗銷毀期間仍會收到訊息，先解除狀態指標。
            SetWindowLongPtrW(self.hwnd, 0, 0);
            DestroyWindow(self.hwnd);
            UnregisterClassW(self.class_name.as_ptr(), 0 as HINSTANCE);
        }
    }
}

/// 建立原圖、暗色底圖與合成畫面三個緩衝區，並填入截圖像素。
unsafe fn prepare_buffers<F>(
    width: u32,
    height: u32,
    darken: bool,
    fill: F,
) -> Result<OverlayResources, String>
where
    F: FnOnce(&mut PixelSink) -> Result<(), String>,
{
    let w = width as i32;
    let h = height as i32;
    let (hdc_orig, hbmp_orig, orig_bits) = create_dib_uninit(w, h);
    let (hdc_dark, hbmp_dark, dark_bits) = create_dib_uninit(w, h);
    let (hdc_compose, hbmp_compose, compose_bits) = create_dib_uninit(w, h);
    // 先交給 resources 管理，之後任何失敗都會一併釋放。
    let resources = OverlayResources::new(
        w,
        h,
        orig_bits,
        compose_bits,
        hdc_orig,
        hdc_dark,
        hdc_compose,
        hbmp_orig,
        hbmp_dark,
        hbmp_compose,
    );
    if hdc_orig.is_null()
        || orig_bits.is_null()
        || hdc_dark.is_null()
        || dark_bits.is_null()
        || hdc_compose.is_null()
        || compose_bits.is_null()
    {
        return Err(crate::language::tr(
            "無法建立截圖緩衝區",
            "Could not allocate screenshot memory",
        )
        .into());
    }
    let mut sink = PixelSink {
        orig: orig_bits,
        dark: dark_bits,
        compose: compose_bits,
        width: width as usize,
        height: height as usize,
        darken,
    };
    fill(&mut sink)?;
    Ok(resources)
}

unsafe fn run_overlay_inner(
    w: i32,
    h: i32,
    pin_edit: Option<PinEditTarget>,
    resources: OverlayResources,
    window: OverlayWindow,
) -> OverlayResult {
    let mut session = OverlaySession::new(
        load_mosaic_style(),
        load_arrow_style(),
        load_highlight_alpha(),
    );
    let (pin_rect, on_shown) = match pin_edit {
        Some(p) => (Some(p.rect), Some(p.on_shown)),
        None => (None, None),
    };
    if let Some(rect) = pin_rect.and_then(|r| clamp_preselect(r, w, h)) {
        session.begin_selection(rect.0, rect.1);
        session.finish_selection(rect.2, rect.3);
        session.lock_selection = true;
    } else if pin_rect.is_none() {
        // 一般截圖：帶入上次的選取區（裁切至目前畫面內）作為提示框。
        session.last_selection = load_last_selection()
            .and_then(|s| clamp_preselect((s[0], s[1], s[2] - s[0], s[3] - s[1]), w, h))
            .map(|(l, t, r, b)| [l, t, r, b]);
        #[cfg(not(test))]
        {
            session.windows = window_preview::snapshot(w, h);
            crate::clip_history::dismiss_after_capture();
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt) != 0 {
                session.track_pointer(pt.x, pt.y);
            }
        }
    }
    let mut state = resources.bind_state(session);
    // prepare_buffers 已把合成畫面填成與暗色底圖相同的內容。
    state.compose_is_dark.set(true);
    let hwnd = window.hwnd;

    ImmAssociateContext(hwnd, ptr::null_mut());

    if state.session.lock_selection {
        let r = sel_rect(&state.session);
        crate::platform::windows::apply_region(
            hwnd,
            CreateRectRgn(r.left - 2, r.top - 2, r.right + 2, r.bottom + 2),
            0,
        );
    }

    // Store state pointer
    SetWindowLongPtrW(hwnd, 0, &mut state as *mut State as isize);
    #[cfg(test)]
    {
        // 測試只繪製到記憶體，不能搶走使用者的前景視窗或輸入。
        assert_eq!(IsWindowVisible(hwnd), 0);
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        bench::mark_painted();
    }
    #[cfg(not(test))]
    {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE,
        );
        UpdateWindow(hwnd);

        // 剛收到快捷鍵或點擊的程式本來就有權取得前景；只有被系統拒絕時，
        // 才模擬按一下 Alt 來解除前景鎖定（最可靠的作法）。
        SetForegroundWindow(hwnd);
        if GetForegroundWindow() != hwnd {
            keybd_event(0xA4, 0, 0x0001, 0);
            keybd_event(0xA4, 0, 0x0001 | 0x0002, 0);
            SetForegroundWindow(hwnd);
        }
        SetFocus(hwnd);
    }

    if let Some(on_shown) = on_shown {
        on_shown();
    }
    #[cfg(test)]
    if let Some(hook) = bench::HOOK.with(|hook| hook.borrow_mut().take()) {
        hook(hwnd);
    }

    // Message loop
    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, 0 as HWND, 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    // 一般截圖（非編輯釘選圖）只要框過選取區就記住它，按 Esc 取消也一樣。
    if !state.session.lock_selection && state.session.has_selection {
        let r = sel_rect(&state.session);
        let on_screen = clamp_preselect((r.left, r.top, r.right - r.left, r.bottom - r.top), w, h);
        if let Some((left, top, right, bottom)) = on_screen {
            save_last_selection(Some([left, top, right, bottom]));
        }
    }
    let result = finish_session(&mut state.session, w, h);

    // Cleanup：先銷毀視窗（解除狀態指標），再釋放狀態與繪圖資源。
    state.session.text_recognition.invalidate_window();
    drop(window);

    result
}

/// (x, y, 寬, 高) → 裁切至畫面內的 (left, top, right, bottom)；完全在畫面外則回傳 None。
fn clamp_preselect(r: (i32, i32, i32, i32), w: i32, h: i32) -> Option<(i32, i32, i32, i32)> {
    if w <= 0 || h <= 0 {
        return None;
    }
    let left = r.0.clamp(0, w);
    let top = r.1.clamp(0, h);
    let right = r.0.saturating_add(r.2).clamp(0, w);
    let bottom = r.1.saturating_add(r.3).clamp(0, h);
    (right - left >= MIN_SELECTION_PX && bottom - top >= MIN_SELECTION_PX)
        .then_some((left, top, right, bottom))
}

fn finish_session(session: &mut OverlaySession, width: i32, height: i32) -> OverlayResult {
    let action = session.action.take().unwrap_or(OverlayAction::Cancel);
    // 輸出以開啟時的位置讀取截圖，先移回原位。
    let pin_offset = session.pin_offset;
    session.translate_pin(-pin_offset.0, -pin_offset.1);
    let edit = match action {
        OverlayAction::Cancel | OverlayAction::ClosePin | OverlayAction::TextCopied(_) => {
            EditPlan::default()
        }
        _ => session.edit_plan(width, height),
    };
    OverlayResult {
        action,
        edit,
        pin_offset,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("../../tests/0_tests/win_overlay.tests.rs");

    include!("../../tests/1_tests/win_overlay.tests.rs");
}
