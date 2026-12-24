// 單點留下圓點
#[test]
fn single_click_leaves_a_round_dot() {
    let mut image = RgbaImage::from_pixel(16, 16, Rgba([255; 4]));
    draw_on_image(
        &mut image,
        &BrushStroke {
            points: vec![(8, 8)],
            color: 0x0000FF,
            thickness: 5,
        },
    );
    assert_eq!(image.get_pixel(8, 8).0, [255, 0, 0, 255]);
    assert_eq!(image.get_pixel(4, 4).0, [255; 4]);
    assert!(image.get_pixel(10, 8)[1] > 0);
    assert!(image.get_pixel(10, 8)[1] < 255);
}

// 快速移動滑鼠仍能畫出連續線條
#[test]
fn sparse_pointer_samples_form_a_continuous_stroke() {
    let mut image = RgbaImage::from_pixel(64, 16, Rgba([255; 4]));
    draw_on_image(
        &mut image,
        &BrushStroke {
            points: vec![(4, 8), (60, 8)],
            color: 0x0000FF,
            thickness: 3,
        },
    );
    for x in 4..60 {
        assert_eq!(image.get_pixel(x, 8).0, [255, 0, 0, 255]);
    }
}
