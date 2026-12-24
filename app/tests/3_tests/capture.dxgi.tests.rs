#[test]
#[ignore = "requires a live Windows desktop with DXGI duplication"]
fn direct_region_matches_acquired_frame_after_release() {
    let capture = DxgiCapture::new().unwrap();
    let (width, height) = capture.screen_size();
    let row_bytes = width as usize * 4;
    let mut pixels = vec![0; row_bytes * height as usize];
    capture
        .acquire_frame()
        .unwrap()
        .with_pixels(|bgra, stride| {
            for (source, target) in bgra
                .chunks_exact(stride)
                .zip(pixels.chunks_exact_mut(row_bytes))
            {
                crate::capture::swap_rb_copy(&source[..row_bytes], target);
            }
            Ok(())
        })
        .unwrap();
    let full = image::RgbaImage::from_raw(width, height, pixels).unwrap();

    for (x, y, w, h) in [
        (0, 0, width.min(31), height.min(17)),
        (width / 2, height / 2, 1, 1),
        (width - 1, height - 1, 10, 10),
    ] {
        let expected =
            image::imageops::crop_imm(&full, x, y, w.min(width - x), h.min(height - y))
                .to_image();
        assert_eq!(capture.read_region(x, y, w, h).unwrap(), expected);
    }
}
