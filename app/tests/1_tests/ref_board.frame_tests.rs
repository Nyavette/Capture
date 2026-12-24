// 參考板視窗邊框與按鈕判定
#[test]
fn frame_and_controls() {
    for (i, x) in [1, 480, 959].into_iter().enumerate() {
        for (j, y) in [1, 320, 639].into_iter().enumerate() {
            assert_eq!(
                hit(x, y, 960, 640, false),
                [
                    [HTTOPLEFT, HTLEFT, HTBOTTOMLEFT],
                    [HTTOP, HTCLIENT, HTBOTTOM],
                    [HTTOPRIGHT, HTRIGHT, HTBOTTOMRIGHT]
                ][i][j]
            );
        }
    }
    assert_eq!(hit(959, 1, 960, 640, true), HTCLIENT);
    assert_eq!(hit(250, 15, 960, 640, false), HTCAPTION);
    for (x, id) in [
        (40, ARRANGE),
        (72, 0),
        (792, PIN),
        (840, MINIMIZE),
        (888, MAXIMIZE),
        (936, CLOSE),
    ] {
        assert_eq!(button(x, 18, 960), id);
    }
}
