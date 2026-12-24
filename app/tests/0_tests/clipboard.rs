// 剪貼簿圖片保留顏色與透明度
#[test]
fn clipboard_png_preserves_pixels_without_compression() {
    let img = RgbaImage::from_pixel(256, 128, image::Rgba([200, 42, 17, 93]));
    let bytes = clipboard_png(&img).unwrap();
    assert!(bytes.len() > img.as_raw().len());
    assert_eq!(image::load_from_memory(&bytes).unwrap().into_rgba8(), img);
}
