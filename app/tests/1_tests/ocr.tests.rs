// 清晰文字維持原色
#[test]
fn clear_text_is_left_alone() {
    // 深色模式：深底（20）上清楚的淺色字（230），不需處理
    let mut values = vec![20u8; 90];
    values.extend(std::iter::repeat_n(230, 10));
    let pixels = bgra_from_gray(&values);
    let prepared = prepare_pixels(&pixels, 100, 1, 4096).unwrap();
    let core = core_gray(&prepared);
    assert_eq!(core[0], 20);
    assert_eq!(*core.last().unwrap(), 230);
    // 補邊顏色跟背景一致
    assert_eq!(prepared.pixels[0], 20);
}

// 淡字加強明暗對比
#[test]
fn faint_text_gets_full_contrast() {
    // 淺灰底（200）上淡灰字（150）
    let mut values = vec![200u8; 90];
    values.extend(std::iter::repeat_n(150, 10));
    let pixels = bgra_from_gray(&values);
    let prepared = prepare_pixels(&pixels, 100, 1, 4096).unwrap();
    let core = core_gray(&prepared);
    assert_eq!(core[0], 255);
    assert_eq!(*core.last().unwrap(), 0);
}

// 純色背景維持不變
#[test]
fn flat_color_is_left_alone() {
    let pixels = bgra_from_gray(&[200u8; 16]);
    let prepared = prepare_pixels(&pixels, 16, 1, 4096).unwrap();
    assert!(core_gray(&prepared).iter().all(|&v| v == 200));
}

// 大範圍只補邊不放大
#[test]
fn large_selection_is_not_scaled_but_padded() {
    let pixels = bgra_from_gray(&[255; 1001]);
    let prepared = prepare_pixels(&pixels, 1001, 1, 4096).unwrap();
    assert_eq!(prepared.scale, 1);
    assert_eq!(prepared.padding, OCR_PADDING);
    assert_eq!(prepared.width, 1001 + OCR_PADDING * 2);
    assert_eq!(prepared.height, 1 + OCR_PADDING * 2);
    assert!(prepared
        .pixels
        .chunks_exact(4)
        .all(|p| p == [255, 255, 255, 255]));
}

// 補邊會超過上限時略過
#[test]
fn padding_is_skipped_when_it_would_exceed_limit() {
    let pixels = bgra_from_gray(&vec![255u8; 4096]);
    let prepared = prepare_pixels(&pixels, 4096, 1, 4096).unwrap();
    assert_eq!(prepared.padding, 0);
    assert_eq!(prepared.width, 4096);
}

// 相鄰文字框合併為同一行
#[test]
fn paddle_boxes_group_into_lines() {
    let words = super::words_from_lines(
        &[
            line("左", [0.0, 0.0, 20.0, 20.0]),
            line("右", [100.0, 2.0, 120.0, 22.0]),
            line("下", [0.0, 40.0, 20.0, 60.0]),
        ],
        (0, 0),
    );
    let lines: Vec<_> = words.iter().map(|w| (w.line, w.space_before)).collect();
    // 同一行相隔較遠的兩段字以空格分開；換行不加空格
    assert_eq!(lines, [(0, false), (0, true), (1, false)]);
}

// 保留標點附近的間距
#[test]
fn paddle_keeps_punctuation_spacing() {
    let words = super::words_from_lines(
        &[line("#[derive(Clone, PartialEq)]", [0.0, 0.0, 270.0, 20.0])],
        (0, 0),
    );
    let texts: Vec<_> = words
        .iter()
        .map(|w| (w.text.as_str(), w.space_before))
        .collect();
    assert_eq!(texts, [("#[derive(Clone,", false), ("PartialEq)]", true)]);
}

// 平滑放大小範圍
#[test]
fn small_selection_is_scaled_smoothly() {
    let pixels = bgra_from_gray(&[0, 255]);
    let prepared = prepare_pixels(&pixels, 2, 1, 4096).unwrap();
    assert_eq!(prepared.scale, 2);
    let core = core_gray(&prepared);
    assert_eq!(core.len(), 4 * 2);
    // 中間兩點是過渡色而不是硬邊
    assert!(core[1] > 0 && core[1] < 255, "{core:?}");
    assert!(core[2] > 0 && core[2] < 255, "{core:?}");
    assert_eq!(core[0], 0);
    assert_eq!(core[3], 255);
}
