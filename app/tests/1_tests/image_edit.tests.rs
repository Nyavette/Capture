// 馬賽克之後的筆畫留在上層
#[test]
fn brush_after_mosaic_stays_on_top() {
    for blur in [false, true] {
        let plan = EditPlan {
            selection: Some((0, 0, 16, 16)),
            actions: vec![mosaic(4, 4, 8, 8, blur), stroke()],
        };
        let rendered = render(&plan, |_, _, _, _| {
            Ok(RgbaImage::from_pixel(16, 16, Rgba([255; 4])))
        })
        .unwrap()
        .unwrap();
        assert_eq!(rendered.get_pixel(8, 8).0, [255, 0, 0, 255]);
    }
}

// 筆畫與螢光筆依順序疊加
#[test]
fn brush_and_highlight_keep_their_drawing_order() {
    let render_actions = |actions| {
        render(
            &EditPlan {
                selection: Some((0, 0, 16, 16)),
                actions,
            },
            |_, _, _, _| Ok(RgbaImage::from_pixel(16, 16, Rgba([255; 4]))),
        )
        .unwrap()
        .unwrap()
    };
    let brush_last = render_actions(vec![highlight(), stroke()]);
    let highlight_last = render_actions(vec![stroke(), highlight()]);
    assert_eq!(brush_last.get_pixel(8, 8).0, [255, 0, 0, 255]);
    assert_eq!(highlight_last.get_pixel(8, 8).0, [127, 0, 128, 255]);
}

// 馬賽克包含先前畫的標註
#[test]
fn mosaic_includes_existing_brush_and_highlight_pixels() {
    for blur in [false, true] {
        for annotation in [stroke as fn() -> DrawAction, highlight] {
            let annotated = render(
                &EditPlan {
                    selection: Some((0, 0, 16, 16)),
                    actions: vec![annotation()],
                },
                |_, _, _, _| Ok(RgbaImage::from_pixel(16, 16, Rgba([255; 4]))),
            )
            .unwrap()
            .unwrap();
            let plan = EditPlan {
                selection: Some((0, 0, 16, 16)),
                actions: vec![annotation(), mosaic(4, 4, 8, 8, blur)],
            };
            let expected_outside = *annotated.get_pixel(3, 8);
            let rendered = render(&plan, |_, _, _, _| {
                Ok(RgbaImage::from_pixel(16, 16, Rgba([255; 4])))
            })
            .unwrap()
            .unwrap();
            let green = rendered.get_pixel(8, 8)[1];
            assert!(
                green > 0 && green < 255,
                "馬賽克必須包含已繪製的標註，blur={blur}，green={green}"
            );
            assert_eq!(*rendered.get_pixel(3, 8), expected_outside);
        }
    }
}
