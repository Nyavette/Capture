// 偏移的圖片範圍也能置中
#[test]
fn fit_bounds_centers_non_zero_origin() {
    let mut canvas = Canvas::new();
    canvas.fit_bounds(100.0, 50.0, 300.0, 150.0, 500.0, 300.0, 20.0);
    let top_left = canvas.canvas_to_screen(100.0, 50.0);
    let bottom_right = canvas.canvas_to_screen(300.0, 150.0);
    assert!((top_left.0 - 20.0).abs() < 1e-9);
    assert!((bottom_right.0 - 480.0).abs() < 1e-9);
    assert!((top_left.1 - 35.0).abs() < 1e-9);
    assert!((bottom_right.1 - 265.0).abs() < 1e-9);
}

// 縮放畫布時保持游標位置
#[test]
fn zoom_keeps_anchor_under_cursor() {
    let mut canvas = Canvas::new();
    let anchor_before = canvas.screen_to_canvas(200.0, 150.0);
    canvas.zoom_at(200.0, 150.0, true);
    let anchor_after = canvas.screen_to_canvas(200.0, 150.0);
    assert!((anchor_before.0 - anchor_after.0).abs() < f64::EPSILON);
    assert!((anchor_before.1 - anchor_after.1).abs() < f64::EPSILON);
}
