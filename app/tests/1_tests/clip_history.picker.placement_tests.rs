// 多螢幕下選單不超出工作區
#[test]
fn scaled_popup_fits_negative_and_offset_monitor_bounds() {
    for (left, top) in [(-2560, 0), (0, -1440), (1920, 120)] {
        let work = RECT {
            left,
            top,
            right: left + 2560,
            bottom: top + 1400,
        };
        for dpi in [96, 120, 144, 192, 240] {
            let (w, h) = (360 * dpi / 96, 520 * dpi / 96);
            for pt in [
                POINT { x: left, y: top },
                POINT {
                    x: work.right - 1,
                    y: work.bottom - 1,
                },
            ] {
                let (x, y) = popup_position(work, pt, w, h, 24, 4 * dpi / 96);
                assert!(x >= left && y >= top && x + w <= work.right && y + h <= work.bottom);
            }
        }
    }
}
