// 縮放時游標下方的圖像位置不變
#[test]
fn zoom_keeps_the_same_image_point_under_the_cursor() {
    let mut model = PinModel::new(100, 50);
    let update = model.zoom(120, (150, 150), (100, 100), 3).unwrap();
    assert_eq!(model.scale, 1.1);
    assert!(model.show_pct);
    assert_eq!((update.window_width, update.window_height), (116, 61));
    let old_image_x = (150 - 100 - 3) as f64;
    let new_image_x = (150 - update.window_x - 3) as f64 / model.scale;
    assert!((old_image_x - new_image_x).abs() < 1.0);
}
