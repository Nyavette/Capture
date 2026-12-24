// 放開滑鼠後停止拖動釘圖
#[test]
fn dragging_returns_window_origin_until_released() {
    let mut model = PinModel::new(100, 50);
    assert_eq!(model.drag_window_origin((50, 60)), None);
    model.begin_drag((5, 7));
    assert_eq!(model.drag_window_origin((50, 60)), Some((45, 53)));
    assert!(model.end_drag());
    assert!(!model.end_drag());
}

// 釘圖縮放不超過上下限
#[test]
fn zoom_stops_at_limits() {
    let mut model = PinModel::new(100, 50);
    for _ in 0..100 {
        model.zoom(-120, (0, 0), (0, 0), 3);
    }
    assert!((model.scale - SCALE_MIN).abs() < f64::EPSILON);
    assert!(model.zoom(-120, (0, 0), (0, 0), 3).is_none());
    for _ in 0..100 {
        model.zoom(120, (0, 0), (0, 0), 3);
    }
    assert!((model.scale - SCALE_MAX).abs() < f64::EPSILON);
    assert!(model.zoom(120, (0, 0), (0, 0), 3).is_none());
}
