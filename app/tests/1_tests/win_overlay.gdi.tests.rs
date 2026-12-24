// 馬賽克預覽與完成後輸出一致
#[test]
fn mosaic_preview_and_committed_pixels_match_annotation_output() {
    unsafe {
        let (width, height) = (400, 400);
        let (original_dc, original_bitmap, original_bits) =
            create_dib(width, height, &vec![255; (width * height * 4) as usize]);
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
        let mut comparisons = Vec::new();
        for style in [MosaicStyle::Pixelate, MosaicStyle::GaussianBlur] {
            let blur = style == MosaicStyle::GaussianBlur;
            for committed in [false, true] {
                let mut st =
                    resources.bind_state(OverlaySession::new(style, ArrowStyle::Arrow, 115));
                st.begin_selection(40, 40);
                st.finish_selection(360, 300);
                st.draw_actions = vec![
                    DrawAction::Brush(BrushStroke {
                        points: vec![(80, 100), (160, 100)],
                        color: 0x0000FF,
                        thickness: 5,
                    }),
                    DrawAction::Highlight(HighlightItem {
                        rect: [80, 80, 100, 80],
                        color: 0xFF0000,
                        alpha: 128,
                    }),
                ];
                if committed {
                    st.draw_actions
                        .push(DrawAction::Mosaic([90, 90, 40, 40], style));
                } else {
                    st.mosaic_drawing = true;
                    st.mosaic_start = (90, 90);
                    st.mosaic_end = (130, 130);
                }
                if committed {
                    // 比對增添、復原、同長度替換及選區改變後的完整畫面。
                    let selection = sel_rect(&st);
                    let snapshot = |state: &State, area: &RECT| {
                        paint_layer(state, area, true);
                        GdiFlush();
                        std::slice::from_raw_parts(compose_bits, (width * height * 4) as usize)
                            .to_vec()
                    };
                    let verify = |state: &State, area: &RECT| {
                        let cached = snapshot(state, area);
                        *state.layer.borrow_mut() = Layer::default();
                        assert!(cached == snapshot(state, area));
                    };
                    verify(&st, &selection);
                    st.draw_actions
                        .push(DrawAction::Mosaic([75, 85, 33, 29], style));
                    verify(&st, &selection);
                    st.draw_actions.pop();
                    verify(&st, &selection);
                    let last = st.draw_actions.pop().unwrap();
                    st.draw_actions
                        .push(DrawAction::Mosaic([70, 80, 45, 50], style));
                    verify(&st, &selection);
                    verify(
                        &st,
                        &RECT {
                            left: 105,
                            ..selection
                        },
                    );
                    st.draw_actions.pop();
                    st.draw_actions.push(last);
                }
                let mut plan = st.edit_plan(width, height);
                if !committed {
                    plan.actions
                        .push(DrawAction::Mosaic([90, 90, 40, 40], style));
                }
                let expected = crate::image_edit::render(&plan, |_, _, w, h| {
                    Ok(image::RgbaImage::from_pixel(w, h, image::Rgba([255; 4])))
                })
                .unwrap()
                .unwrap();
                // 重繪兩次，確認模糊不會因畫面更新而反覆累加。
                for _ in 0..2 {
                    InvalidateRect(hwnd, ptr::null(), 0);
                    paint(hwnd, &st);
                    GdiFlush();
                    for y in 90..130 {
                        for x in 90..130 {
                            let pixel = compose_bits.add(((y * width + x) * 4) as usize);
                            let actual = [*pixel.add(2), *pixel.add(1), *pixel];
                            let output = expected.get_pixel((x - 40) as u32, (y - 40) as u32);
                            comparisons.push((
                                actual,
                                [output[0], output[1], output[2]],
                                blur,
                                committed,
                            ));
                        }
                    }
                }
            }
        }
        DestroyWindow(hwnd);
        for (actual, expected, blur, committed) in comparisons {
            assert_eq!(actual, expected, "blur={blur}，committed={committed}");
        }
    }
}

// 背景變暗時各顏色正確
#[test]
fn packed_darken_matches_per_channel_formula() {
    for v in 0..=255u32 {
        let p = 0x80_00_00_00 | v << 16 | (255 - v) << 8 | v;
        let d = darken_pixel(p);
        let f = |c: u32| (c * 100) >> 8;
        assert_eq!(d, 0x80_00_00_00 | f(v) << 16 | f(255 - v) << 8 | f(v));
    }
}
