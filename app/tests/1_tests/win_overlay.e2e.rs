//! 在隱藏視窗內模擬滑鼠、鍵盤操作，核對選區、標註與輸出。
use std::time::{Duration, Instant};

use image::RgbaImage;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::session::StyleMenu;
use super::shapes::{ArrowStyle, DrawAction};
use super::text_recognition::TextMode;
use super::toolbar::{
    arrow_style_menu_rects, shape_style_menu_rects, style_menu_rects, toolbar_rects,
};
use super::toolbar_layout::{BtnRect, SHAPE_COLORS};
use super::{sel_rect, MosaicStyle, OverlayAction, OverlayResult, State, ToolMode};

const W: i32 = 1000;
const H: i32 = 700;

/// 有細節的測試畫面（BGRA），馬賽克與模糊才看得出差異。
fn pattern() -> Vec<u8> {
    (0..(W * H * 4) as usize)
        .map(|i| if i % 4 == 3 { 255 } else { (i * 7 % 251) as u8 })
        .collect()
}

/// 白底黑字的測試畫面（BGRA），文字位於 (60, 60) 起的一行。
fn text_screen(text: &str) -> Vec<u8> {
    let fill = vec![255u8; (W * H * 4) as usize];
    unsafe {
        let (dc, bitmap, bits) = crate::platform::windows::create_dib(W, H, &fill);
        let font_name = crate::platform::windows::wide("Segoe UI");
        let label = crate::platform::windows::wide(text);
        let font = CreateFontW(
            -42,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            font_name.as_ptr(),
        );
        let old = SelectObject(dc, font as _);
        SetTextColor(dc, 0);
        SetBkMode(dc, TRANSPARENT as i32);
        TextOutW(dc, 60, 60, label.as_ptr(), (label.len() - 1) as i32);
        GdiFlush();
        let pixels = std::slice::from_raw_parts(bits, fill.len()).to_vec();
        SelectObject(dc, old);
        DeleteObject(font as _);
        DeleteDC(dc);
        DeleteObject(bitmap as _);
        pixels
    }
}

fn lparam(x: i32, y: i32) -> LPARAM {
    ((y as u16 as isize) << 16) | (x as u16 as isize)
}

fn center(r: &RECT) -> (i32, i32) {
    ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
}

/// 測試腳本操作選取畫面的手。
struct Ui {
    hwnd: HWND,
}

impl Ui {
    fn st(&self) -> &State {
        unsafe { &*(GetWindowLongPtrW(self.hwnd, 0) as *const State) }
    }

    fn send(&self, msg: u32, wparam: WPARAM, at: (i32, i32)) {
        unsafe {
            SendMessageW(self.hwnd, msg, wparam, lparam(at.0, at.1));
            SendMessageW(self.hwnd, WM_PAINT, 0, 0);
        }
    }

    fn click(&self, at: (i32, i32)) {
        self.send(WM_LBUTTONDOWN, 0, at);
        self.send(WM_LBUTTONUP, 0, at);
    }

    fn right_click(&self, at: (i32, i32)) {
        self.send(WM_RBUTTONDOWN, 0, at);
    }

    fn drag(&self, from: (i32, i32), to: (i32, i32)) {
        self.send(WM_LBUTTONDOWN, 0, from);
        for i in 1..=8 {
            let at = (
                from.0 + (to.0 - from.0) * i / 8,
                from.1 + (to.1 - from.1) * i / 8,
            );
            self.send(WM_MOUSEMOVE, 0, at);
        }
        self.send(WM_LBUTTONUP, 0, to);
    }

    fn key(&self, vk: VIRTUAL_KEY) {
        self.send(WM_KEYDOWN, vk as WPARAM, (0, 0));
    }

    fn ctrl_key(&self, vk: VIRTUAL_KEY) {
        super::TEST_CTRL.set(true);
        self.key(vk);
        super::TEST_CTRL.set(false);
    }

    fn buttons(&self) -> BtnRect {
        toolbar_rects(self.st(), &sel_rect(self.st()))
    }

    fn select(&self, from: (i32, i32), to: (i32, i32)) {
        self.drag(from, to);
        assert!(self.st().has_selection, "拖曳後應有選取區");
    }

    /// 目前畫面上的像素（BGRA）。
    fn screen(&self) -> Vec<u8> {
        unsafe {
            SendMessageW(self.hwnd, WM_PAINT, 0, 0);
            GdiFlush();
            std::slice::from_raw_parts(self.st().compose_bits, (W * H * 4) as usize).to_vec()
        }
    }

    /// 等文字識別結束（處理背景工作送回的完成通知）。
    fn wait_for_ocr(&self) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while matches!(self.st().text_recognition.mode(), TextMode::Recognizing) {
            assert!(Instant::now() < deadline, "文字識別逾時");
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                let wanted = crate::ocr::WM_OCR_COMPLETE;
                if PeekMessageW(&mut msg, self.hwnd, wanted, wanted, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                } else {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }
}

/// 以 `source` 當作截圖開啟選取畫面，執行 `script`（必須以會結束畫面的操作收尾），
/// 回傳結束結果、輸出圖片與腳本的回傳值。
fn run<T: 'static>(
    source: &[u8],
    script: impl FnOnce(&Ui) -> T + 'static,
) -> (OverlayResult, Option<RgbaImage>, T) {
    // 預設不帶「上次的框」，各測試互不影響；要測它時改用 run_keeping_last。
    super::save_last_selection(None);
    run_keeping_last(source, script)
}

fn run_keeping_last<T: 'static>(
    source: &[u8],
    script: impl FnOnce(&Ui) -> T + 'static,
) -> (OverlayResult, Option<RgbaImage>, T) {
    let (sender, receiver) = std::sync::mpsc::channel();
    super::bench::HOOK.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |hwnd| {
            let _ = sender.send(script(&Ui { hwnd }));
        }));
    });
    let row_bytes = W as usize * 4;
    let result = super::run_overlay_with(W as u32, H as u32, None, |sink| {
        sink.fill_rows(|first_row, rows| {
            let start = first_row * row_bytes;
            rows.copy_from_slice(&source[start..start + rows.len()]);
        });
        Ok(())
    })
    .unwrap();
    let output =
        crate::image_edit::render(&result.edit, |x, y, w, h| Ok(crop(source, x, y, w, h))).unwrap();
    (result, output, receiver.recv().expect("腳本沒有執行完"))
}

/// 從 BGRA 畫面裁出 RGBA 圖片。
fn crop(source: &[u8], x: u32, y: u32, w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |px, py| {
        let o = (((y + py) * W as u32 + x + px) * 4) as usize;
        image::Rgba([source[o + 2], source[o + 1], source[o], 255])
    })
}

#[test]
#[ignore = "排程在隱藏視窗中依序執行"]
fn e2e_select_then_each_finish_action() {
    let source = pattern();

    // 框選後按 Enter：複製，輸出就是選取區的原始像素。
    let (result, output, ()) = run(&source, |ui| {
        ui.select((120, 100), (520, 380));
        ui.key(VK_RETURN);
    });
    assert!(matches!(result.action, OverlayAction::Copy));
    assert_eq!(result.edit.selection, Some((120, 100, 400, 280)));
    assert!(result.edit.actions.is_empty());
    assert!(output.unwrap() == crop(&source, 120, 100, 400, 280));

    // 反方向拖曳得到相同的選取區。
    let (result, _, ()) = run(&source, |ui| {
        ui.select((520, 380), (120, 100));
        ui.key(VK_RETURN);
    });
    assert_eq!(result.edit.selection, Some((120, 100, 400, 280)));

    // 沒有選取區時 Enter 無效，Esc 取消。
    let (result, output, ()) = run(&source, |ui| {
        ui.key(VK_RETURN);
        assert!(ui.st().action.is_none());
        ui.key(VK_ESCAPE);
    });
    assert!(matches!(result.action, OverlayAction::Cancel));
    assert!(output.is_none());

    // 太小的拖曳不算選取。
    let (result, _, ()) = run(&source, |ui| {
        ui.drag((300, 300), (302, 302));
        assert!(!ui.st().has_selection);
        ui.key(VK_ESCAPE);
    });
    assert!(matches!(result.action, OverlayAction::Cancel));

    // 工具列每個結束按鈕對應的動作。
    type Pick = fn(&BtnRect) -> RECT;
    type Case = (Pick, fn(&OverlayAction) -> bool, &'static str);
    let cases: [Case; 6] = [
        (|b| b.pin_r, |a| matches!(a, OverlayAction::Pin), "釘選"),
        (
            |b| b.board_r,
            |a| matches!(a, OverlayAction::Board),
            "參考板",
        ),
        (|b| b.save_r, |a| matches!(a, OverlayAction::Save), "儲存"),
        (
            |b| b.claude_r,
            |a| matches!(a, OverlayAction::ClaudeSave),
            "存檔並複製路徑",
        ),
        (|b| b.copy_r, |a| matches!(a, OverlayAction::Copy), "複製"),
        (
            |b| b.cancel_r,
            |a| matches!(a, OverlayAction::Cancel),
            "取消",
        ),
    ];
    for (pick, expected, name) in cases {
        let (result, output, ()) = run(&source, move |ui| {
            ui.select((120, 100), (520, 380));
            ui.click(center(&pick(&ui.buttons())));
        });
        assert!(expected(&result.action), "按鈕「{name}」的動作不對");
        assert_eq!(output.is_some(), name != "取消", "按鈕「{name}」的輸出不對");
    }

    // Ctrl+S 儲存、Ctrl+C 複製。
    let (result, _, ()) = run(&source, |ui| {
        ui.select((120, 100), (520, 380));
        ui.ctrl_key(VK_S);
    });
    assert!(matches!(result.action, OverlayAction::Save));
    let (result, _, ()) = run(&source, |ui| {
        ui.select((120, 100), (520, 380));
        ui.ctrl_key(VK_C);
    });
    assert!(matches!(result.action, OverlayAction::Copy));
}

#[test]
#[ignore = "排程在隱藏視窗中依序執行"]
fn e2e_move_and_resize_selection() {
    let source = pattern();
    let (result, output, ()) = run(&source, |ui| {
        ui.select((200, 150), (500, 400));
        // 在選取區內拖曳：整個移動。
        ui.drag((350, 275), (400, 300));
        let r = sel_rect(ui.st());
        assert_eq!((r.left, r.top, r.right, r.bottom), (250, 175, 550, 425));
        // 拖右下角：調整大小。
        ui.drag((550, 425), (600, 450));
        let r = sel_rect(ui.st());
        assert_eq!((r.left, r.top, r.right, r.bottom), (250, 175, 600, 450));
        // 在選取區外拖曳：重新框選。
        ui.drag((50, 50), (150, 120));
        let r = sel_rect(ui.st());
        assert_eq!((r.left, r.top, r.right, r.bottom), (50, 50, 150, 120));
        ui.key(VK_RETURN);
    });
    assert_eq!(result.edit.selection, Some((50, 50, 100, 70)));
    assert!(output.unwrap() == crop(&source, 50, 50, 100, 70));
}

#[test]
#[ignore = "排程在隱藏視窗中依序執行"]
fn e2e_draw_with_every_tool_and_preview_matches_output() {
    let source = pattern();
    let (result, output, preview) = run(&source, |ui| {
        ui.select((100, 80), (800, 500));
        let count = |ui: &Ui| ui.st().draw_actions.len();
        let pick = |ui: &Ui, button: RECT, tool: ToolMode| {
            ui.click(center(&button));
            assert!(ui.st().tool_mode == tool, "點工具按鈕後應切到該工具");
        };

        // 箭頭、矩形、橢圓、螢光筆：點工具列按鈕後拖曳。
        pick(ui, ui.buttons().arrow_r, ToolMode::Arrow);
        ui.drag((130, 110), (260, 200));
        assert!(matches!(ui.st().draw_actions[0], DrawAction::Arrow(_)));
        pick(ui, ui.buttons().rect_r, ToolMode::Rect);
        ui.drag((300, 110), (420, 200));
        assert!(matches!(ui.st().draw_actions[1], DrawAction::Shape(_)));
        pick(ui, ui.buttons().ellipse_r, ToolMode::Ellipse);
        ui.drag((450, 110), (600, 220));
        assert!(matches!(ui.st().draw_actions[2], DrawAction::Shape(_)));
        pick(ui, ui.buttons().highlight_r, ToolMode::Highlighter);
        ui.drag((130, 240), (400, 280));
        assert!(matches!(ui.st().draw_actions[3], DrawAction::Highlight(_)));
        assert_eq!(count(ui), 4);

        // 太小的拖曳不留下標註。
        ui.drag((500, 300), (502, 301));
        assert_eq!(count(ui), 4);

        // 畫筆：單點一下留下一個點，拖曳留下一筆。
        pick(ui, ui.buttons().brush_r, ToolMode::Brush);
        ui.click((650, 130));
        match &ui.st().draw_actions[4] {
            DrawAction::Brush(stroke) => assert_eq!(stroke.points, [(650, 130)]),
            _ => panic!("單點應留下筆畫"),
        }
        ui.drag((620, 250), (760, 330));
        assert_eq!(count(ui), 6);
        // 選取區外不能下筆。
        ui.click((50, 50));
        assert_eq!(count(ui), 6);

        // Ctrl+Z 復原最後一筆，再畫回來。
        ui.ctrl_key(VK_Z);
        assert_eq!(count(ui), 5);
        ui.drag((620, 250), (760, 330));
        assert_eq!(count(ui), 6);

        // 馬賽克：右鍵開選單選「模糊」，再選「像素化」。
        ui.right_click(center(&ui.buttons().mosaic_r));
        assert!(ui.st().style_menu == Some(StyleMenu::Mosaic));
        let menu = style_menu_rects(ui.st(), &sel_rect(ui.st()));
        ui.click(center(&menu.blur_r));
        assert!(ui.st().style_menu.is_none());
        assert!(ui.st().tool_mode == ToolMode::Mosaic);
        ui.drag((130, 320), (300, 450));
        assert!(matches!(
            ui.st().draw_actions[6],
            DrawAction::Mosaic(_, MosaicStyle::GaussianBlur)
        ));
        ui.right_click(center(&ui.buttons().mosaic_r));
        let menu = style_menu_rects(ui.st(), &sel_rect(ui.st()));
        ui.click(center(&menu.pixelate_r));
        ui.drag((350, 320), (560, 450));
        assert!(matches!(
            ui.st().draw_actions[7],
            DrawAction::Mosaic(_, MosaicStyle::Pixelate)
        ));

        // 拖曳中按 Esc 取消這一筆；再按一次放下工具。
        ui.send(WM_LBUTTONDOWN, 0, (600, 350));
        ui.send(WM_MOUSEMOVE, 0, (700, 450));
        ui.key(VK_ESCAPE);
        ui.send(WM_LBUTTONUP, 0, (700, 450));
        assert_eq!(count(ui), 8);
        ui.key(VK_ESCAPE);
        assert!(ui.st().tool_mode == ToolMode::Select);

        let preview = ui.screen();
        ui.key(VK_RETURN);
        preview
    });
    assert!(matches!(result.action, OverlayAction::Copy));
    assert_eq!(result.edit.selection, Some((100, 80, 700, 420)));
    assert_eq!(result.edit.actions.len(), 8);
    let output = output.unwrap();
    assert!(
        output != crop(&source, 100, 80, 700, 420),
        "標註應出現在輸出圖片上"
    );

    // 畫面上看到的與輸出的圖片逐像素相同（略過選取框邊線與控制點佔用的外圈）。
    let inset = 8;
    for y in inset..420 - inset {
        for x in inset..700 - inset {
            let o = (((80 + y) * W as u32 + 100 + x) * 4) as usize;
            let shown = [preview[o + 2], preview[o + 1], preview[o]];
            let saved = output.get_pixel(x, y);
            assert_eq!(
                shown,
                [saved[0], saved[1], saved[2]],
                "預覽與輸出不同：x={x}, y={y}"
            );
        }
    }
}

#[test]
#[ignore = "排程在隱藏視窗中依序執行"]
fn e2e_style_menus_open_change_style_and_close() {
    let source = pattern();
    let (result, _, ()) = run(&source, |ui| {
        ui.select((100, 80), (800, 500));
        let inside_screen = |r: &RECT| r.left >= 0 && r.top >= 0 && r.right <= W && r.bottom <= H;
        let shape_menu =
            |ui: &Ui| shape_style_menu_rects(ui.st(), &sel_rect(ui.st()), ui.st().tool_mode);

        // 矩形：右鍵開選單，選顏色與粗細，選單保持開啟。
        ui.right_click(center(&ui.buttons().rect_r));
        assert!(ui.st().style_menu == Some(StyleMenu::Shape));
        assert!(ui.st().tool_mode == ToolMode::Rect);
        let menu = shape_menu(ui);
        assert!(inside_screen(&menu.panel_r));
        assert!(!menu.show_alpha);
        // 選單出現在矩形按鈕的正下方或正上方。
        let button = ui.buttons().rect_r;
        assert!(menu.panel_r.left <= button.right && menu.panel_r.right >= button.left);
        ui.click(center(&menu.color_rs[3]));
        assert_eq!(ui.st().shape_color, SHAPE_COLORS[3]);
        ui.click(center(&menu.thick_rs[2]));
        assert_eq!(ui.st().shape_thickness, 5);
        assert!(ui.st().style_menu == Some(StyleMenu::Shape));
        // 選單內空白處不關閉選單。
        ui.click((menu.panel_r.left + 1, menu.panel_r.top + 1));
        assert!(ui.st().style_menu == Some(StyleMenu::Shape));

        // 換到橢圓：選單跟著換；同一個按鈕再按一次關閉。
        ui.right_click(center(&ui.buttons().ellipse_r));
        assert!(ui.st().style_menu == Some(StyleMenu::Shape));
        assert!(ui.st().tool_mode == ToolMode::Ellipse);
        let button = ui.buttons().ellipse_r;
        let menu = shape_menu(ui);
        assert!(menu.panel_r.left <= button.right && menu.panel_r.right >= button.left);
        ui.right_click(center(&ui.buttons().ellipse_r));
        assert!(ui.st().style_menu.is_none());

        // 畫筆。
        ui.right_click(center(&ui.buttons().brush_r));
        assert!(ui.st().style_menu == Some(StyleMenu::Shape));
        assert!(ui.st().tool_mode == ToolMode::Brush);
        let button = ui.buttons().brush_r;
        let menu = shape_menu(ui);
        assert!(inside_screen(&menu.panel_r));
        assert!(menu.panel_r.left <= button.right && menu.panel_r.right >= button.left);

        // 螢光筆：顯示透明度滑桿，按下就跳到該位置並可拖曳。
        ui.right_click(center(&ui.buttons().highlight_r));
        assert!(ui.st().tool_mode == ToolMode::Highlighter);
        let menu = shape_menu(ui);
        assert!(menu.show_alpha);
        assert!(inside_screen(&menu.panel_r));
        let track = menu.alpha_track_r;
        let y = (menu.alpha_hit_r.top + menu.alpha_hit_r.bottom) / 2;
        ui.send(WM_LBUTTONDOWN, 0, (track.left + 2, y));
        assert!(ui.st().alpha_dragging);
        let low = ui.st().highlight_alpha;
        ui.send(WM_MOUSEMOVE, 0, (track.right - 2, y));
        let high = ui.st().highlight_alpha;
        ui.send(WM_LBUTTONUP, 0, (track.right - 2, y));
        assert!(!ui.st().alpha_dragging);
        assert!(low < high, "滑桿往右應更不透明（{low} → {high}）");
        assert!(ui.st().style_menu == Some(StyleMenu::Shape));

        // 箭頭：選單可切換成直線；Esc 關閉選單。
        ui.right_click(center(&ui.buttons().arrow_r));
        assert!(ui.st().style_menu == Some(StyleMenu::Arrow));
        let menu = arrow_style_menu_rects(ui.st(), &sel_rect(ui.st()));
        assert!(inside_screen(&menu.panel_r));
        ui.click(center(&menu.line_r));
        assert!(ui.st().arrow_style == ArrowStyle::Line);
        ui.click(center(&menu.color_rs[7]));
        assert_eq!(ui.st().shape_color, SHAPE_COLORS[7]);
        ui.click(center(&menu.arrow_r));
        assert!(ui.st().arrow_style == ArrowStyle::Arrow);
        ui.key(VK_ESCAPE);
        assert!(ui.st().style_menu.is_none());
        assert!(ui.st().tool_mode == ToolMode::Arrow);

        // 馬賽克選單開著時，在別處按右鍵：關閉選單並放下工具。
        ui.right_click(center(&ui.buttons().mosaic_r));
        assert!(ui.st().style_menu == Some(StyleMenu::Mosaic));
        ui.right_click((400, 300));
        assert!(ui.st().style_menu.is_none());
        assert!(ui.st().tool_mode == ToolMode::Select);

        // 左鍵點工具按鈕：選取該工具，再點一次放下。
        ui.click(center(&ui.buttons().rect_r));
        assert!(ui.st().tool_mode == ToolMode::Rect);
        ui.click(center(&ui.buttons().rect_r));
        assert!(ui.st().tool_mode == ToolMode::Select);

        super::save_highlight_alpha(115);
        ui.key(VK_ESCAPE);
    });
    assert!(matches!(result.action, OverlayAction::Cancel));
}

#[test]
#[ignore = "排程在隱藏視窗中依序執行"]
fn e2e_text_recognition_select_all_and_empty_area() {
    let source = text_screen("Capture OCR 123");
    let (result, _, ()) = run(&source, |ui| {
        // 框住文字後按文字識別。
        ui.select((40, 40), (500, 140));
        ui.click(center(&ui.buttons().ocr_r));
        assert!(ui.st().text_mode_active());
        ui.wait_for_ocr();
        let selected = || ui.st().text_recognition.selected_text();
        let all = selected().expect("識別完成後應預設全選").to_lowercase();
        assert!(
            all.contains("capture") && all.contains("123"),
            "識別結果：{all}"
        );

        // 點空白處取消選取，Ctrl+A 再全選。
        ui.click((480, 130));
        assert!(selected().is_none());
        ui.ctrl_key(VK_A);
        assert_eq!(selected().map(|text| text.to_lowercase()), Some(all));

        // Esc 離開文字模式，選取區還在。
        ui.key(VK_ESCAPE);
        assert!(!ui.st().text_mode_active());
        assert!(ui.st().has_selection);

        // 沒有字的區域：顯示「沒有識別到文字」。
        ui.select((100, 300), (500, 500));
        ui.click(center(&ui.buttons().ocr_r));
        ui.wait_for_ocr();
        match ui.st().text_recognition.mode() {
            TextMode::Error { message, .. } => assert_eq!(message, "沒有識別到文字"),
            _ => panic!("空白區域應顯示沒有識別到文字"),
        }
        // 此時 Ctrl+A 不應出錯。
        ui.ctrl_key(VK_A);
        ui.key(VK_ESCAPE);
        assert!(!ui.st().text_mode_active());
        ui.key(VK_ESCAPE);
    });
    assert!(matches!(result.action, OverlayAction::Cancel));
}

#[test]
#[ignore = "排程在隱藏視窗中依序執行"]
fn e2e_click_inside_last_selection_reuses_it() {
    let source = pattern();

    // 第一次截圖：沒有上次的框；完成後記住這次的選取區。
    let (result, _, ()) = run(&source, |ui| {
        assert!(ui.st().ghost().is_none());
        ui.select((600, 400), (800, 600));
        ui.key(VK_RETURN);
    });
    assert_eq!(result.edit.selection, Some((600, 400, 200, 200)));

    // 第二次：畫面上有提示框；在框外點一下沒有作用，在框裡點一下＝同位置同大小。
    let original = source.clone();
    let (result, output, ()) = run_keeping_last(&source, move |ui| {
        assert_eq!(ui.st().ghost(), Some([600, 400, 800, 600]));
        // 四角和邊線要能與背景區分，邊線內側保留暗色背景。
        let shown = ui.screen();
        let dark = |x: i32, y: i32| {
            let o = ((y * W + x) * 4) as usize;
            let p = u32::from_le_bytes([
                original[o],
                original[o + 1],
                original[o + 2],
                original[o + 3],
            ]);
            super::gdi::darken_pixel(p).to_le_bytes()
        };
        for (x, y) in [(600, 400), (799, 400), (600, 599), (799, 599), (601, 401), (700, 400)] {
            let o = ((y * W + x) * 4) as usize;
            assert_ne!(shown[o..o + 3], dark(x, y)[..3], "提示框缺少邊線或角標");
        }
        let inside = ((401 * W + 700) * 4) as usize;
        assert_eq!(shown[inside..inside + 3], dark(700, 401)[..3]);
        ui.click((300, 300));
        assert!(!ui.st().has_selection);
        ui.click((700, 500));
        assert!(ui.st().has_selection && ui.st().ghost().is_none());
        ui.key(VK_RETURN);
    });
    assert_eq!(result.edit.selection, Some((600, 400, 200, 200)));
    assert!(output.unwrap() == crop(&source, 600, 400, 200, 200));

    // 第三次：點一下套用後再拖走＝同大小、新位置。
    let (result, output, ()) = run_keeping_last(&source, move |ui| {
        ui.click((700, 500));
        ui.drag((700, 500), (200, 200));
        ui.key(VK_RETURN);
    });
    assert_eq!(result.edit.selection, Some((100, 100, 200, 200)));
    assert!(output.unwrap() == crop(&source, 100, 100, 200, 200));

    // 第四次：不理它照常拉框，框選期間提示框消失；框好後按 Esc 取消也會記住這個框。
    let (result, _, ()) = run_keeping_last(&source, |ui| {
        assert_eq!(ui.st().ghost(), Some([100, 100, 300, 300]));
        ui.send(WM_LBUTTONDOWN, 0, (400, 300));
        ui.send(WM_MOUSEMOVE, 0, (500, 380));
        assert!(ui.st().ghost().is_none());
        ui.send(WM_LBUTTONUP, 0, (500, 380));
        let r = sel_rect(ui.st());
        assert_eq!((r.left, r.top, r.right, r.bottom), (400, 300, 500, 380));
        ui.key(VK_ESCAPE);
    });
    assert!(matches!(result.action, OverlayAction::Cancel));
    assert_eq!(super::load_last_selection(), Some([400, 300, 500, 380]));

    // 第五次：沒有框選就按 Esc，記住的框不變。
    let (result, _, ()) = run_keeping_last(&source, |ui| {
        assert_eq!(ui.st().ghost(), Some([400, 300, 500, 380]));
        ui.key(VK_ESCAPE);
    });
    assert!(matches!(result.action, OverlayAction::Cancel));
    assert_eq!(super::load_last_selection(), Some([400, 300, 500, 380]));
    super::save_last_selection(None);
}

#[test]
#[ignore = "排程在隱藏視窗中依序執行"]
fn e2e_pick_objects_move_resize_restyle_reorder_delete() {
    use super::shapes::{ArrowItem, ShapeItem};
    let source = pattern();
    let (result, output, preview) = run(&source, |ui| {
        ui.select((100, 80), (800, 500));
        let actions = |ui: &Ui| ui.st().draw_actions.clone();
        let rect_of = |action: &DrawAction| match action {
            DrawAction::Shape(ShapeItem { rect, .. }) | DrawAction::Mosaic(rect, _) => *rect,
            _ => panic!("應該是矩形或馬賽克"),
        };
        let arrow_of = |action: &DrawAction| match action {
            DrawAction::Arrow(item) => item.clone(),
            _ => panic!("應該是箭頭"),
        };

        // 兩個完全重疊的矩形、一支箭頭、一塊馬賽克。畫圖工具只畫新的，不會抓到舊的。
        ui.click(center(&ui.buttons().rect_r));
        ui.drag((200, 150), (400, 300));
        ui.drag((200, 150), (400, 300));
        ui.click(center(&ui.buttons().arrow_r));
        ui.drag((450, 150), (600, 250));
        ui.click(center(&ui.buttons().mosaic_r));
        ui.drag((180, 320), (420, 450));
        assert_eq!(actions(ui).len(), 4);
        assert!(ui.st().picked().is_none());

        // 按「選擇」：滑過先亮起來，點一下選到上面那個，原地再點換下面那個。
        ui.click(center(&ui.buttons().pick_r));
        assert!(ui.st().tool_mode == ToolMode::Pick);
        ui.send(WM_MOUSEMOVE, 0, (201, 220));
        assert_eq!(ui.st().hovered(), Some(1));
        ui.click((201, 220));
        assert_eq!(ui.st().picked(), Some(1));
        ui.click((201, 220));
        assert_eq!(ui.st().picked(), Some(0));

        // 拖曳：移動的是選取中（被蓋在下面）的那個，上面那個不動。
        ui.drag((201, 190), (261, 230));
        assert_eq!(rect_of(&actions(ui)[0]), [260, 190, 200, 150]);
        assert_eq!(rect_of(&actions(ui)[1]), [200, 150, 200, 150]);
        assert_eq!(actions(ui).len(), 4);

        // 拉右下角控制點：調整大小。
        ui.drag((463, 343), (503, 363));
        assert_eq!(rect_of(&actions(ui)[0]), [260, 190, 240, 170]);

        // 箭頭：外框內不在線上的地方也點得到；拉終點的控制點改方向與長度。
        ui.click((580, 170));
        assert_eq!(ui.st().picked(), Some(2));
        ui.drag((600, 250), (650, 300));
        let arrow: ArrowItem = arrow_of(&actions(ui)[2]);
        assert_eq!((arrow.start, arrow.end), ((450, 150), (650, 300)));

        // 在物件上按右鍵：開它的樣式選單，改顏色與樣式都直接套到這個物件，仍留在選擇模式。
        ui.right_click((550, 225));
        assert!(ui.st().style_menu == Some(StyleMenu::Arrow));
        let menu = arrow_style_menu_rects(ui.st(), &sel_rect(ui.st()));
        // 選單貼著物件（箭頭 x 450..650、y 150..300）顯示：上方放不下，所以在它正下方，不在工具列旁。
        assert!(menu.panel_r.top >= 300 && menu.panel_r.top < 330);
        assert_eq!((menu.panel_r.left + menu.panel_r.right) / 2, 550);
        // 選單開著時用方向鍵移動物件，選單跟著移動。
        ui.key(VK_DOWN);
        let moved = arrow_style_menu_rects(ui.st(), &sel_rect(ui.st()));
        assert_eq!(moved.panel_r.top, menu.panel_r.top + 1);
        ui.key(VK_UP);
        ui.click(center(&menu.color_rs[7]));
        ui.click(center(&menu.line_r));
        let arrow = arrow_of(&actions(ui)[2]);
        assert_eq!(arrow.color, SHAPE_COLORS[7]);
        assert!(arrow.style == ArrowStyle::Line);
        ui.click(center(&menu.arrow_r));
        assert!(arrow_of(&actions(ui)[2]).style == ArrowStyle::Arrow);
        assert!(ui.st().tool_mode == ToolMode::Pick);
        assert_eq!(ui.st().picked(), Some(2));
        ui.key(VK_ESCAPE);
        assert!(ui.st().style_menu.is_none());

        // 馬賽克：點裡面任何地方都能選，移到矩形上面。
        ui.click((300, 400));
        assert_eq!(ui.st().picked(), Some(3));
        ui.drag((300, 400), (350, 380));
        assert_eq!(rect_of(&actions(ui)[3]), [230, 300, 240, 130]);

        // 拖曳途中按 Esc：放回原位。
        ui.send(WM_LBUTTONDOWN, 0, (350, 380));
        ui.send(WM_MOUSEMOVE, 0, (500, 200));
        assert_eq!(rect_of(&actions(ui)[3]), [380, 120, 240, 130]);
        ui.key(VK_ESCAPE);
        ui.send(WM_LBUTTONUP, 0, (500, 200));
        assert_eq!(rect_of(&actions(ui)[3]), [230, 300, 240, 130]);
        assert_eq!(ui.st().picked(), Some(3));

        // PageDown 往下一層、PageUp 往上一層。
        ui.key(VK_NEXT);
        assert_eq!(ui.st().picked(), Some(2));
        assert!(matches!(actions(ui)[3], DrawAction::Arrow(_)));
        ui.key(VK_PRIOR);
        assert_eq!(ui.st().picked(), Some(3));
        assert!(matches!(actions(ui)[3], DrawAction::Mosaic(..)));

        // 方向鍵微調；Delete 刪除；Ctrl+Z 復原、Ctrl+Y 重做。
        ui.key(VK_RIGHT);
        assert_eq!(rect_of(&actions(ui)[3]), [231, 300, 240, 130]);
        ui.key(VK_DELETE);
        assert_eq!(actions(ui).len(), 3);
        assert!(ui.st().picked().is_none());
        ui.ctrl_key(VK_Z);
        assert_eq!(actions(ui).len(), 4);
        assert_eq!(ui.st().picked(), Some(3));
        ui.ctrl_key(VK_Y);
        assert_eq!(actions(ui).len(), 3);
        ui.ctrl_key(VK_Z);
        ui.ctrl_key(VK_Z);
        assert_eq!(rect_of(&actions(ui)[3]), [230, 300, 240, 130]);

        // 在物件上按右鍵，選單底部的 ✗：刪掉這個物件；Ctrl+Z 可以救回來。
        ui.right_click((201, 160));
        assert_eq!(ui.st().picked(), Some(1));
        assert!(ui.st().style_menu == Some(StyleMenu::Shape));
        let menu = shape_style_menu_rects(ui.st(), &sel_rect(ui.st()), ToolMode::Rect);
        let shown = ui.screen();
        let (dx, dy) = center(&menu.delete_r);
        let o = ((dy * W + dx) * 4) as usize;
        assert_eq!(shown[o..o + 3], [0x9A, 0x9A, 0xEF], "刪除鍵的 ✗ 沒有畫出來");
        ui.click((dx, dy));
        assert_eq!(actions(ui).len(), 3);
        assert!(ui.st().style_menu.is_none() && ui.st().picked().is_none());
        ui.ctrl_key(VK_Z);
        assert_eq!(actions(ui).len(), 4);
        assert_eq!(rect_of(&actions(ui)[1]), [200, 150, 200, 150]);

        // 空心矩形的框內（離線條很遠）也點得到，範圍與選取後的外框相同。
        ui.click((700, 450));
        assert!(ui.st().picked().is_none());
        ui.click((230, 175));
        assert_eq!(ui.st().picked(), Some(1));

        // 點空白處取消選取；Esc 先取消選取，再按一次才放下工具。
        ui.click((700, 450));
        assert!(ui.st().picked().is_none());
        ui.click((300, 400));
        assert_eq!(ui.st().picked(), Some(3));
        ui.key(VK_ESCAPE);
        assert!(ui.st().picked().is_none());
        assert!(ui.st().tool_mode == ToolMode::Pick);

        let preview = ui.screen();
        ui.key(VK_ESCAPE);
        assert!(ui.st().tool_mode == ToolMode::Select);
        ui.key(VK_RETURN);
        preview
    });
    assert!(matches!(result.action, OverlayAction::Copy));
    assert_eq!(result.edit.actions.len(), 4);
    let output = output.unwrap();

    // 一連串修改之後，畫面上看到的仍與輸出的圖片逐像素相同。
    let inset = 8;
    for y in inset..420 - inset {
        for x in inset..700 - inset {
            let o = (((80 + y) * W as u32 + 100 + x) * 4) as usize;
            let shown = [preview[o + 2], preview[o + 1], preview[o]];
            let saved = output.get_pixel(x, y);
            assert_eq!(
                shown,
                [saved[0], saved[1], saved[2]],
                "預覽與輸出不同：x={x}, y={y}"
            );
        }
    }
}
