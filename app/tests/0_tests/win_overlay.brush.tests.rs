// 框外筆畫不擠到邊緣
#[test]
fn offscreen_stroke_does_not_collapse_onto_selection_edge() {
    let mut image = RgbaImage::from_pixel(16, 16, Rgba([255; 4]));
    draw_on_image(
        &mut image,
        &BrushStroke {
            points: vec![(-10, 0), (-10, 15)],
            color: 0x0000FF,
            thickness: 5,
        },
    );
    assert!(image.pixels().all(|pixel| pixel.0 == [255; 4]));
}

// 筆畫預覽與裁切輸出一致
#[test]
fn preview_matches_cropped_output_without_drawing_outside_selection() {
    let (width, height) = (32, 24);
    let selection = RECT {
        left: 5,
        top: 4,
        right: 25,
        bottom: 20,
    };
    let stroke = BrushStroke {
        points: vec![(8, 8), (2, 11), (1, 17), (10, 18), (30, 3)],
        color: 0x193FE2,
        thickness: 5,
    };
    let mut preview = vec![255u8; (width * height * 4) as usize];
    unsafe {
        let (mut surface, origin) =
            BgraSurface::selection(preview.as_mut_ptr(), width, height, &selection).unwrap();
        draw(&mut surface, &stroke, origin);
    }
    let mut output = RgbaImage::from_pixel(20, 16, Rgba([255; 4]));
    draw(&mut RgbaSurface { img: &mut output }, &stroke, (5, 4));
    for y in 0..height {
        for x in 0..width {
            let offset = ((y * width + x) * 4) as usize;
            let pixel = &preview[offset..offset + 4];
            if (5..25).contains(&x) && (4..20).contains(&y) {
                let expected = output.get_pixel((x - 5) as u32, (y - 4) as u32);
                assert_eq!([pixel[2], pixel[1], pixel[0], pixel[3]], expected.0);
            } else {
                assert_eq!(pixel, &[255; 4]);
            }
        }
    }
}
