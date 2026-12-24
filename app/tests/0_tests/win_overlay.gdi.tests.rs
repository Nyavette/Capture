// 移動選區後預覽與成品一致
#[test]
fn preview_matches_output_after_selection_moves_past_annotations() {
    unsafe {
        let (width, height) = (240, 200);
        let source: Vec<u8> = (0..width * height * 4)
            .map(|i| if i % 4 == 3 { 255 } else { (i * 7 % 251) as u8 })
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
        let mut st = resources.bind_state(OverlaySession::new(
            MosaicStyle::Pixelate,
            ArrowStyle::Arrow,
            115,
        ));
        st.begin_selection(20, 20);
        st.finish_selection(200, 180);
        st.draw_actions = vec![
            DrawAction::Shape(ShapeItem {
                kind: ShapeKind::Rectangle,
                rect: [30, 30, 60, 40],
                color: 0x00FF00,
                thickness: 4,
            }),
            DrawAction::Shape(ShapeItem {
                kind: ShapeKind::Ellipse,
                rect: [40, 90, 70, 50],
                color: 0xFF0000,
                thickness: 3,
            }),
            DrawAction::Arrow(ArrowItem {
                start: (35, 160),
                end: (150, 40),
                color: 0x0000FF,
                thickness: 5,
                style: ArrowStyle::Arrow,
            }),
            DrawAction::Highlight(HighlightItem {
                rect: [25, 120, 80, 30],
                color: 0x00FFFF,
                alpha: 128,
            }),
            DrawAction::Mosaic([28, 50, 45, 33], MosaicStyle::Pixelate),
            DrawAction::Mosaic([120, 100, 40, 40], MosaicStyle::GaussianBlur),
        ];
        // 拖曳選取區，讓所有標註都跨過左上邊界。
        st.begin_drag(20, 20);
        st.drag_to(55, 60);
        st.finish_drag();
        let r = sel_rect(&st);
        paint_layer(&st, &r, true);
        GdiFlush();

        let plan = st.edit_plan(width, height);
        let (sx, sy, sw, sh) = plan.selection.unwrap();
        let expected = crate::image_edit::render(&plan, |x, y, w, h| {
            Ok(image::RgbaImage::from_fn(w, h, |px, py| {
                let o = (((y + py) * width as u32 + x + px) * 4) as usize;
                image::Rgba([source[o + 2], source[o + 1], source[o], 255])
            }))
        })
        .unwrap()
        .unwrap();
        for py in 0..sh {
            for px in 0..sw {
                let o = (((sy + py) * width as u32 + sx + px) * 4) as usize;
                let actual = [
                    *compose_bits.add(o + 2),
                    *compose_bits.add(o + 1),
                    *compose_bits.add(o),
                ];
                let output = expected.get_pixel(px, py);
                assert_eq!(actual, [output[0], output[1], output[2]], "x={px}, y={py}");
            }
        }
    }
}
