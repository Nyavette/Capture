// 馬賽克裁切邊界與空區域
#[test]
fn mosaic_clips_partial_blocks_and_leaves_empty_regions_unchanged() {
    let source = RgbaImage::from_fn(12, 3, |x, y| Rgba([x as u8 * 10, y as u8 * 10, 100, 17]));
    let plan = EditPlan {
        selection: Some((0, 0, 12, 3)),
        actions: vec![mosaic(1, 1, i32::MAX, i32::MAX, false)],
    };
    let rendered = render(&plan, |_, _, _, _| Ok(source.clone()))
        .unwrap()
        .unwrap();
    for (x, y, pixel) in rendered.enumerate_pixels() {
        let expected = if x == 0 || y == 0 {
            *source.get_pixel(x, y)
        } else {
            Rgba([if x <= 10 { 55 } else { 110 }, 15, 100, 255])
        };
        assert_eq!(*pixel, expected, "x={x}, y={y}");
    }
    for (x, y, w, h) in [
        (0, 0, 0, 3),
        (0, 0, 12, 0),
        (12, 0, 1, 1),
        (0, 3, 1, 1),
        (-5, 0, 5, 3),
    ] {
        let plan = EditPlan {
            selection: Some((0, 0, 12, 3)),
            actions: vec![mosaic(x, y, w, h, false)],
        };
        assert_eq!(
            render(&plan, |_, _, _, _| Ok(source.clone()))
                .unwrap()
                .unwrap(),
            source
        );
    }
}

// 裁切後套用馬賽克
#[test]
fn render_crops_and_pixelates_inside_one_module() {
    let plan = EditPlan {
        selection: Some((4, 5, 2, 2)),
        actions: vec![mosaic(4, 5, 2, 2, false)],
    };
    let source = RgbaImage::from_raw(
        2,
        2,
        vec![
            10, 20, 30, 255, 30, 40, 50, 255, 50, 60, 70, 255, 70, 80, 90, 255,
        ],
    )
    .unwrap();

    let rendered = render(&plan, |x, y, width, height| {
        assert_eq!((x, y, width, height), (4, 5, 2, 2));
        Ok(source)
    })
    .unwrap()
    .unwrap();

    for pixel in rendered.pixels() {
        assert_eq!(*pixel, Rgba([40, 50, 60, 255]));
    }
}

// 讀圖失敗時停止輸出
#[test]
fn render_stops_when_source_pixels_cannot_be_read() {
    let plan = EditPlan {
        selection: Some((0, 0, 16, 16)),
        actions: vec![mosaic(0, 0, 16, 16, true)],
    };
    let error = render(&plan, |_, _, _, _| Err("讀取失敗".into())).unwrap_err();
    assert_eq!(error, "讀取失敗");
}

// 未框選時不讀取圖片
#[test]
fn render_without_selection_does_not_request_pixels() {
    let plan = EditPlan::default();

    assert!(render(&plan, |_, _, _, _| {
        panic!("source pixels must not be requested")
    })
    .unwrap()
    .is_none());
}
