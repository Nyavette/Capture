// 大圖裁切與逐行換色結果一致
#[test]
fn large_crop_matches_single_threaded_conversion() {
    let (width, height, stride) = (1500usize, 900usize, 1500 * 4 + 8);
    let pixels: Vec<u8> = (0..stride * height)
        .map(|i| ((i * 31) ^ (i >> 7)) as u8)
        .collect();
    let (x, y, w, h) = (3usize, 5usize, 1490usize, 890usize);
    let cropped = crop_bgra_to_rgba(
        &pixels,
        width as u32,
        stride,
        x as u32,
        y as u32,
        w as u32,
        h as u32,
    )
    .unwrap();
    for (row, line) in cropped.as_raw().chunks_exact(w * 4).enumerate() {
        let source = &pixels[(y + row) * stride + x * 4..][..w * 4];
        let expected: Vec<u8> = source
            .chunks_exact(4)
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        assert!(line == expected.as_slice(), "第 {row} 列不符");
    }
}
