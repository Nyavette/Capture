// 辨識後可逐字選取
#[test]
fn paddle_lines_split_into_selectable_words() {
    let words = super::words_from_lines(
        &[line("下載 Capture v1.2", [0.0, 0.0, 150.0, 20.0])],
        (100, 200),
    );
    let texts: Vec<_> = words
        .iter()
        .map(|w| (w.text.as_str(), w.space_before))
        .collect();
    assert_eq!(
        texts,
        [
            ("下", false),
            ("載", false),
            ("Capture", true),
            ("v1.2", true)
        ]
    );
    // 每個字的框落在原本的位置（加上選區左上角）
    assert_eq!(words[0].rect, [100, 200, 110, 220]);
    assert_eq!(words[3].rect[2], 250);
}

// 還原縮放與補邊前的文字位置
#[test]
fn rects_map_back_through_padding_and_scale() {
    let pixels = bgra_from_gray(&[255u8; 100 * 50]);
    let prepared = prepare_pixels(&pixels, 100, 50, 4096).unwrap();
    let pad = OCR_PADDING as f32;
    // 原圖 (10,5)-(30,15) → 放大 2 倍再加補邊
    let mapped = prepared.map_rect(
        Rect {
            X: pad + 20.0,
            Y: pad + 10.0,
            Width: 40.0,
            Height: 20.0,
        },
        (1000, 2000),
    );
    assert_eq!(mapped, [1010, 2005, 1030, 2015]);
    // 落在補邊區的框會被夾回選區內
    let clamped = prepared.map_rect(
        Rect {
            X: 0.0,
            Y: 0.0,
            Width: 10.0,
            Height: 10.0,
        },
        (0, 0),
    );
    assert_eq!(clamped, [0, 0, 0, 0]);
}
