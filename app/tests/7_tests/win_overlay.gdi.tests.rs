// 局部重畫與整張重畫一致
/// 模擬一連串操作：每一步先照正常流程重繪（多半只更新局部），
/// 再強制整面重繪，兩者的畫面必須逐像素相同。
#[test]
fn partial_repaint_matches_full_repaint() {
    use crate::win_overlay::session::{ResizeEdge, StyleMenu, ToolMode};
    unsafe {
        let (width, height) = (420, 400);
        let len = (width * height * 4) as usize;
        let source: Vec<u8> = (0..len)
            .map(|i| if i % 4 == 3 { 255 } else { (i * 7 % 251) as u8 })
            .collect();
        let dark: Vec<u8> = source.iter().map(|&v| v / 3).collect();
        let (original_dc, original_bitmap, original_bits) = create_dib(width, height, &source);
        let (dark_dc, dark_bitmap, _) = create_dib(width, height, &dark);
        let (compose_dc, compose_bitmap, compose_bits) = create_dib_uninit(width, height);
        let resources = OverlayResources::new(
            width,
            height,
            original_bits,
            compose_bits,
            original_dc,
            dark_dc,
            compose_dc,
            original_bitmap,
            dark_bitmap,
            compose_bitmap,
        );
        let hwnd = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            ptr::null(),
            WS_POPUP,
            0,
            0,
            width,
            height,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        );
        assert!(!hwnd.is_null());
        let mut st = resources.bind_state(OverlaySession::new(
            MosaicStyle::Pixelate,
            ArrowStyle::Arrow,
            115,
        ));
        let mut step = 0;
        let mut check = |st: &State| {
            step += 1;
            let snapshot = || {
                GdiFlush();
                std::slice::from_raw_parts(compose_bits, len).to_vec()
            };
            InvalidateRect(hwnd, ptr::null(), 0);
            paint(hwnd, st);
            let normal = snapshot();
            st.frame.set(None);
            InvalidateRect(hwnd, ptr::null(), 0);
            paint(hwnd, st);
            let full = snapshot();
            if let Some(index) = (0..len).find(|&i| normal[i] != full[i]) {
                let pixel = index / 4;
                panic!(
                    "第 {step} 步：局部重繪與整面重繪不同，位置 ({}, {})",
                    pixel % width as usize,
                    pixel / width as usize
                );
            }
        };

        // 「上次的框」：出現、準星經過、在框裡點一下套用後拖走。
        st.last_selection = Some([150, 120, 330, 260]);
        for (x, y) in [(60, 70), (160, 100), (200, 200), (390, 380)] {
            st.track_pointer(x, y);
            check(&st);
        }
        st.begin_selection(200, 200);
        check(&st);
        st.finish_selection(200, 200);
        assert!(st.has_selection);
        check(&st);
        st.begin_drag(200, 200);
        for (x, y) in [(170, 110), (60, 60), (200, 150)] {
            st.drag_to(x, y);
            check(&st);
        }
        st.finish_drag();
        check(&st);
        st.has_selection = false;
        check(&st);
        st.last_selection = None;
        check(&st);
        // 未選取：準星移動，包含放大鏡翻到另一側。
        for (x, y) in [
            (50, 60),
            (58, 66),
            (300, 80),
            (390, 380),
            (20, 390),
            (200, 200),
        ] {
            st.track_pointer(x, y);
            check(&st);
        }
        // 拖曳框選：放大、縮小、反向。
        st.begin_selection(120, 100);
        check(&st);
        for (x, y) in [
            (121, 101),
            (200, 150),
            (330, 300),
            (260, 220),
            (90, 70),
            (125, 300),
            (400, 380),
        ] {
            st.track_pointer(x, y);
            check(&st);
        }
        st.finish_selection(380, 330);
        check(&st);
        // 移動與調整選取區（尚無標註）。
        st.begin_drag(200, 200);
        for (x, y) in [(203, 202), (180, 170), (60, 40), (230, 240), (200, 200)] {
            st.drag_to(x, y);
            check(&st);
        }
        st.finish_drag();
        check(&st);
        st.begin_resize(ResizeEdge::BottomRight);
        for (x, y) in [(360, 320), (300, 250), (385, 345)] {
            st.resize_to(x, y, 10);
            check(&st);
        }
        st.finish_resize();
        check(&st);
        // 工具列拖曳與選單。
        st.toolbar_pos = Some((30, 30));
        check(&st);
        st.toolbar_pos = Some((36, 300));
        check(&st);
        st.toolbar_pos = None;
        check(&st);
        // 畫筆：筆畫逐點延伸，放開後成為標註。
        st.tool_mode = ToolMode::Brush;
        check(&st);
        assert!(st.begin_brush(150, 130));
        check(&st);
        for (x, y) in [(160, 136), (190, 170), (140, 210), (300, 215), (500, 120)] {
            st.extend_brush(x, y);
            check(&st);
        }
        st.finish_brush(260, 140);
        check(&st);
        assert!(st.begin_brush(200, 300));
        for (x, y) in [(210, 290), (250, 310), (251, 250)] {
            st.extend_brush(x, y);
            check(&st);
        }
        st.finish_brush(251, 250);
        check(&st);
        // 形狀、箭頭、螢光筆與馬賽克的拖曳預覽。
        for (tool, style) in [
            (ToolMode::Rect, MosaicStyle::Pixelate),
            (ToolMode::Ellipse, MosaicStyle::Pixelate),
            (ToolMode::Arrow, MosaicStyle::Pixelate),
            (ToolMode::Highlighter, MosaicStyle::Pixelate),
            (ToolMode::Mosaic, MosaicStyle::Pixelate),
            (ToolMode::Mosaic, MosaicStyle::GaussianBlur),
        ] {
            st.tool_mode = tool;
            st.mosaic_style = style;
            check(&st);
            let points = [
                (140, 120),
                (150, 128),
                (260, 230),
                (180, 300),
                (372, 322),
                (300, 200),
            ];
            if tool == ToolMode::Mosaic {
                st.mosaic_drawing = true;
                st.mosaic_start = points[0];
            } else {
                st.shape_drawing = true;
                st.shape_draw_tool = tool;
                st.shape_start = points[0];
            }
            for &point in &points {
                st.mosaic_end = point;
                st.shape_end = point;
                check(&st);
            }
            st.finish_pending_action();
            check(&st);
        }
        assert_eq!(st.draw_actions.len(), 8);
        // 選擇模式：滑過、選取、移動、拉控制點、改樣式、調順序、刪除、復原與重做。
        st.tool_mode = ToolMode::Pick;
        check(&st);
        for index in 0..st.draw_actions.len() {
            // 每個物件（包含被別的標註蓋住的）都拖一段，放開後再拖回來。
            st.pick(Some(index));
            check(&st);
            let o = st.draw_actions[index].outline();
            let grab = st.draw_actions[index].handle_points().first().map(|h| h.1);
            st.lift = Some(index);
            for (dx, dy) in [(3, 2), (40, 25), (-60, 30), (90, -70), (0, 0)] {
                let mut moved = st.draw_actions[index].clone();
                moved.translate(dx, dy);
                let original = std::mem::replace(&mut st.draw_actions[index], moved);
                check(&st);
                st.draw_actions[index] = original;
            }
            st.lift = None;
            check(&st);
            if let Some((hx, hy)) = grab {
                assert!(st.pick_press(hx, hy));
                for (x, y) in [(hx + 5, hy + 4), (hx - 30, hy - 20), (hx + 45, hy + 60)] {
                    st.pick_drag(x, y);
                    check(&st);
                }
                st.pick_release(hx + 45, hy + 60);
                check(&st);
                st.undo();
                check(&st);
            }
            st.update_hover(o[0] + 1, o[1] + 1);
            check(&st);
        }
        // 用滑鼠選取並拖曳；放開後改樣式、調順序。
        st.pick(None);
        let target = 2;
        let on_line = {
            let [l, t, _, b] = st.draw_actions[target].frame().unwrap();
            (l + 1, (t + b) / 2)
        };
        st.update_hover(on_line.0, on_line.1);
        check(&st);
        assert!(st.pick_press(on_line.0, on_line.1));
        check(&st);
        for (x, y) in [
            (on_line.0 + 2, on_line.1 + 1),
            (on_line.0 + 70, on_line.1 - 40),
        ] {
            st.pick_drag(x, y);
            check(&st);
        }
        st.pick_release(on_line.0 + 70, on_line.1 - 40);
        check(&st);
        st.toggle_picked_menu();
        assert!(st.style_menu.is_some());
        check(&st);
        st.shape_color = 0x0000FF;
        st.shape_thickness = 5;
        st.highlight_alpha = 90;
        st.apply_style_to_picked(true);
        check(&st);
        st.begin_style_drag();
        for alpha in [40, 120, 220] {
            st.highlight_alpha = alpha;
            st.shape_color = 0xFF0000 | alpha as u32;
            st.apply_style_to_picked(false);
            check(&st);
        }
        st.finish_style_drag();
        check(&st);
        st.style_menu = None;
        check(&st);
        for up in [true, true, false, false, false] {
            st.reorder_picked(up);
            check(&st);
        }
        assert!(st.nudge_picked(-7, 9));
        check(&st);
        assert!(st.delete_picked());
        check(&st);
        for _ in 0..6 {
            st.undo();
            check(&st);
        }
        for _ in 0..6 {
            st.redo();
            check(&st);
        }
        for _ in 0..2 {
            st.undo();
            check(&st);
        }
        st.pick(None);
        check(&st);
        assert_eq!(st.draw_actions.len(), 8);
        // 選單開關與樣式調整（透明度拖曳時螢光筆預覽不存在，只重畫選單）。
        for (tool, menu) in [
            (ToolMode::Highlighter, StyleMenu::Shape),
            (ToolMode::Rect, StyleMenu::Shape),
            (ToolMode::Arrow, StyleMenu::Arrow),
            (ToolMode::Mosaic, StyleMenu::Mosaic),
        ] {
            st.tool_mode = tool;
            st.style_menu = Some(menu);
            check(&st);
            st.shape_color = 0x00FF00;
            st.shape_thickness = 5;
            st.highlight_alpha = 200;
            check(&st);
            st.arrow_style = ArrowStyle::Line;
            st.highlight_alpha = 60;
            check(&st);
        }
        st.style_menu = None;
        check(&st);
        // 有選單時畫筆經過選單下方。
        st.tool_mode = ToolMode::Brush;
        st.style_menu = Some(StyleMenu::Shape);
        assert!(st.begin_brush(130, 110));
        for (x, y) in [(200, 320), (370, 325), (130, 330)] {
            st.extend_brush(x, y);
            check(&st);
        }
        st.undo();
        check(&st);
        st.style_menu = None;
        // 復原、已有標註時移動選取區。
        st.undo();
        check(&st);
        st.undo();
        check(&st);
        st.tool_mode = ToolMode::Select;
        st.begin_drag(200, 200);
        for (x, y) in [(190, 190), (150, 160)] {
            st.drag_to(x, y);
            check(&st);
        }
        st.finish_drag();
        check(&st);
        // 重新框選會清除標註。
        st.draw_actions.clear();
        st.begin_selection(30, 30);
        check(&st);
        st.track_pointer(200, 180);
        check(&st);
        st.finish_selection(200, 180);
        check(&st);
        DestroyWindow(hwnd);
        let partial_frames = PARTIAL_PAINTS.get();
        assert!(partial_frames > 80, "局部重繪只發生 {partial_frames} 次");
    }
}

#[test]
#[ignore = "排程量測完整重繪"]
fn benchmark_overlay_repaint() {
    use std::hash::Hasher;
    unsafe {
        let (width, height) = (1920, 1080);
        let source: Vec<u8> = (0..width * height * 4)
            .map(|i| (i ^ (i >> 9)) as u8)
            .collect();
        let (original_dc, original_bitmap, original_bits) = create_dib(width, height, &source);
        let (dark_dc, dark_bitmap, _) = create_dib_uninit(width, height);
        let (compose_dc, compose_bitmap, compose_bits) = create_dib_uninit(width, height);
        let resources = OverlayResources::new(
            width,
            height,
            original_bits,
            compose_bits,
            original_dc,
            dark_dc,
            compose_dc,
            original_bitmap,
            dark_bitmap,
            compose_bitmap,
        );
        let hwnd = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            ptr::null(),
            WS_POPUP,
            0,
            0,
            width,
            height,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        );
        assert!(!hwnd.is_null());
        for (name, style) in [
            ("模糊", MosaicStyle::GaussianBlur),
            ("馬賽克", MosaicStyle::Pixelate),
        ] {
            let mut st =
                resources.bind_state(OverlaySession::new(style, ArrowStyle::Arrow, 115));
            st.begin_selection(10, 10);
            st.finish_selection(1910, 1060);
            st.draw_actions
                .push(DrawAction::Mosaic([80, 80, 1760, 900], style));
            for frame in 0..4 {
                st.brush_stroke = Some(BrushStroke {
                    points: vec![(100, 100), (200 + frame * 10, 150)],
                    color: 0x0000FF,
                    thickness: 5,
                });
                let start = std::time::Instant::now();
                InvalidateRect(hwnd, ptr::null(), 0);
                paint(hwnd, &st);
                GdiFlush();
                let elapsed = start.elapsed().as_micros();
                let mut hash = std::collections::hash_map::DefaultHasher::new();
                hash.write(std::slice::from_raw_parts(compose_bits, source.len()));
                println!("{name} {frame} {elapsed} {}", hash.finish());
            }
        }
        DestroyWindow(hwnd);
    }
}
