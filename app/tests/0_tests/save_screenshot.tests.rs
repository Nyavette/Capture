// 儲存截圖不覆寫舊檔
#[test]
fn saves_png_without_overwriting_existing_file() {
    let directory =
        std::env::temp_dir().join(format!("capture-save-test-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let image = RgbaImage::from_pixel(1, 1, image::Rgba([10, 20, 30, 255]));
    let first = save_to(&image, &directory, 123).unwrap();
    let second = save_to(&image, &directory, 123).unwrap();

    assert_ne!(first, second);
    assert_eq!(first.extension().unwrap(), "png");
    assert_eq!(image::open(&first).unwrap().to_rgba8(), image);
    assert_eq!(image::open(&second).unwrap().to_rgba8(), image);
    std::fs::remove_file(first).unwrap();
    std::fs::remove_file(second).unwrap();
    std::fs::remove_dir(directory).unwrap();
}
