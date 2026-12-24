// 從中心畫矩形
#[test]
fn center_mode() {
    assert_eq!(c((50, 50), (60, 55), false, true), [40, 45, 20, 10]);
    assert_eq!(c((50, 50), (40, 45), false, true), [40, 45, 20, 10]);
}

// 從中心畫正方形
#[test]
fn center_square() {
    assert_eq!(c((50, 50), (60, 53), true, true), [40, 40, 20, 20]);
}

// 從角落正反向畫矩形
#[test]
fn corner_mode() {
    assert_eq!(c((10, 10), (30, 20), false, false), [10, 10, 20, 10]);
    assert_eq!(c((30, 20), (10, 10), false, false), [10, 10, 20, 10]);
}
