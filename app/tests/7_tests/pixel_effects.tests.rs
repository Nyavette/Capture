// 大圖分區模糊與逐點計算一致
#[test]
fn parallel_bands_match_reference_on_large_images() {
    for (w, h) in [(700, 311), (1024, 257)] {
        let mut pixels: Vec<_> = (0..w * h * 4)
            .map(|i| ((i * 131) ^ (i >> 5)) as u8)
            .collect();
        let mut expected = pixels.clone();
        reference::<3>(&mut expected, w, h);
        blur::<3>(&mut pixels, w, h);
        assert!(pixels == expected);
    }
}
