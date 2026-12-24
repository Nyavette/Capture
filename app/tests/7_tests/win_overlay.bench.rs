//! 背景量測隱藏視窗的繪製與操作時間，不含螢幕顯示延遲。
use std::time::Instant;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::{MosaicStyle, State, ToolMode};

type WindowHook = Box<dyn FnOnce(HWND)>;
thread_local! {
    pub(super) static HOOK: std::cell::RefCell<Option<WindowHook>> =
        const { std::cell::RefCell::new(None) };
}

thread_local! {
    static PAINTED_AT: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

/// 第一幀已繪製完成的時間點。
pub(super) fn mark_painted() {
    unsafe { GdiFlush() };
    PAINTED_AT.set(Some(Instant::now()));
}

fn lparam(x: i32, y: i32) -> LPARAM {
    ((y as u16 as isize) << 16) | (x as u16 as isize)
}

unsafe fn frame(hwnd: HWND, msg: u32, x: i32, y: i32) -> f64 {
    let start = Instant::now();
    SendMessageW(hwnd, msg, 0, lparam(x, y));
    SendMessageW(hwnd, WM_PAINT, 0, 0);
    GdiFlush();
    start.elapsed().as_secs_f64() * 1000.0
}

/// 從 (x0,y0) 拖到 (x1,y1)，回傳每次移動的耗時（毫秒）。
unsafe fn drag(hwnd: HWND, from: (i32, i32), to: (i32, i32), steps: i32) -> Vec<f64> {
    frame(hwnd, WM_LBUTTONDOWN, from.0, from.1);
    let mut samples = Vec::new();
    for i in 1..=steps {
        let x = from.0 + (to.0 - from.0) * i / steps;
        let y = from.1 + (to.1 - from.1) * i / steps;
        samples.push(frame(hwnd, WM_MOUSEMOVE, x, y));
    }
    frame(hwnd, WM_LBUTTONUP, to.0, to.1);
    samples
}

fn report(name: &str, mut samples: Vec<f64>) {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "{name:<34} 每幀中位 {:>7.3} ms   最快 {:>7.3}   最慢 {:>7.3}",
        samples[samples.len() / 2],
        samples[0],
        samples[samples.len() - 1]
    );
}

#[test]
#[ignore = "排程量測背景繪圖"]
fn overlay_interaction() {
    let capture = crate::capture::DxgiCapture::new().unwrap();
    let (width, height) = capture.screen_size();
    let (w, h) = (width as i32, height as i32);
    // 剛建立時要先等到第一張有內容的畫面。
    drop(capture.acquire_frame().unwrap());

    // 與正式程式的主執行緒一致。
    unsafe { windows_sys::Win32::UI::Input::Ime::ImmDisableIME(0) };
    let mut open_samples = Vec::new();
    let mut painted_samples = Vec::new();
    let mut close_samples = Vec::new();
    for round in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let begin = Instant::now();
        let (sender, receiver) = std::sync::mpsc::channel();
        let last = round == 7;
        HOOK.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |hwnd| unsafe {
                GdiFlush();
                let _ = sender.send((begin.elapsed().as_secs_f64() * 1000.0, Instant::now()));
                if last {
                    interact(hwnd, w, h);
                }
                let _ = sender.send((0.0, Instant::now()));
                PostQuitMessage(0);
            }));
        });
        let frame = capture.acquire_frame().unwrap();
        super::run_overlay_with(width, height, None, |sink| {
            crate::fill_from_frame(frame, sink)
        })
        .unwrap();
        let closed = Instant::now();
        open_samples.push(receiver.recv().unwrap().0);
        close_samples.push((closed - receiver.recv().unwrap().1).as_secs_f64() * 1000.0);
        painted_samples.push((PAINTED_AT.take().unwrap() - begin).as_secs_f64() * 1000.0);
    }
    println!("螢幕 {width}x{height}");
    report("擷取 → 背景首幀完成", painted_samples);
    report("擷取 → 開始模擬操作", open_samples);
    report("關閉選取畫面", close_samples);
}

unsafe fn interact(hwnd: HWND, w: i32, h: i32) {
    let st = &mut *(GetWindowLongPtrW(hwnd, 0) as *mut State);
    let mut moves = Vec::new();
    for i in 0..80 {
        moves.push(frame(hwnd, WM_MOUSEMOVE, 300 + i * 9, 300 + i * 4));
    }
    report("移動準星（未選取）", moves);

    let sel = ((w / 8, h / 8), (w * 7 / 8, h * 7 / 8));
    report("拖曳框選大範圍", drag(hwnd, sel.0, sel.1, 80));

    let inside = (w / 2, h / 2);
    report(
        "拖曳移動選取框",
        drag(hwnd, inside, (inside.0 + 60, inside.1 + 40), 60),
    );
    frame(hwnd, WM_LBUTTONUP, 0, 0);

    st.tool_mode = ToolMode::Brush;
    report(
        "畫筆（第一筆）",
        drag(hwnd, (w / 4, h / 4), (w / 4 + 400, h / 4 + 200), 100),
    );
    report(
        "畫筆（已有標註）",
        drag(hwnd, (w / 3, h / 2), (w / 3 + 400, h / 2 + 100), 100),
    );

    st.tool_mode = ToolMode::Rect;
    report(
        "畫矩形",
        drag(hwnd, (w / 2, h / 4), (w / 2 + 500, h / 4 + 300), 60),
    );

    st.tool_mode = ToolMode::Arrow;
    report(
        "畫箭頭",
        drag(hwnd, (w / 2, h / 2), (w / 2 + 400, h / 2 + 250), 60),
    );

    st.tool_mode = ToolMode::Highlighter;
    report(
        "螢光筆",
        drag(hwnd, (w / 4, h / 2), (w / 4 + 500, h / 2 + 40), 60),
    );

    st.tool_mode = ToolMode::Mosaic;
    st.mosaic_style = MosaicStyle::Pixelate;
    report(
        "馬賽克",
        drag(hwnd, (w / 5, h / 5), (w / 5 + 500, h / 5 + 300), 60),
    );
    st.mosaic_style = MosaicStyle::GaussianBlur;
    report(
        "模糊",
        drag(hwnd, (w / 2, h / 5), (w / 2 + 500, h / 5 + 300), 60),
    );

    st.tool_mode = ToolMode::Brush;
    report(
        "畫筆（多個標註後）",
        drag(hwnd, (w / 3, h * 2 / 3), (w / 3 + 400, h * 2 / 3 + 60), 100),
    );

    // 選擇模式：拖曳已畫好的物件（最上層、最底層、被其他標註壓著的馬賽克）。
    st.tool_mode = ToolMode::Pick;
    let top = (w / 3, h * 2 / 3);
    report(
        "拖曳物件（最上層的筆畫）",
        drag(hwnd, top, (top.0 + 200, top.1 - 100), 60),
    );
    let bottom = (w / 4, h / 4);
    report(
        "拖曳物件（最底層的筆畫）",
        drag(hwnd, bottom, (bottom.0 + 200, bottom.1 + 100), 60),
    );
    let mosaic = (w / 5 + 50, h / 5 + 250);
    report(
        "拖曳物件（馬賽克）",
        drag(hwnd, mosaic, (mosaic.0 + 150, mosaic.1 + 100), 60),
    );
    let mut hover = Vec::new();
    for i in 0..80 {
        hover.push(frame(hwnd, WM_MOUSEMOVE, w / 4 + i * 9, h / 4 + i * 4));
    }
    report("選擇模式移動游標", hover);

    st.tool_mode = ToolMode::Select;
    let grip = super::toolbar::toolbar_rects(st, &super::sel_rect(st)).grip_r;
    report(
        "拖曳工具列",
        drag(
            hwnd,
            (grip.left + 2, grip.top + 2),
            (grip.left - 300, grip.top - 200),
            60,
        ),
    );
}
