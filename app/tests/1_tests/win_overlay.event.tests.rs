// 線段端點游標跟隨方向
#[test]
fn line_end_cursor_follows_the_line_direction() {
    assert!(line_resize_cursor((100, 0)) == IDC_SIZEWE);
    assert!(line_resize_cursor((-100, 20)) == IDC_SIZEWE);
    assert!(line_resize_cursor((0, -80)) == IDC_SIZENS);
    assert!(line_resize_cursor((10, 80)) == IDC_SIZENS);
    assert!(line_resize_cursor((100, 100)) == IDC_SIZENWSE);
    assert!(line_resize_cursor((-60, -90)) == IDC_SIZENWSE);
    assert!(line_resize_cursor((100, -100)) == IDC_SIZENESW);
    assert!(line_resize_cursor((-70, 50)) == IDC_SIZENESW);
}
