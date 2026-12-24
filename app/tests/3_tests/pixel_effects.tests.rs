// 多種小圖模糊結果與逐點計算一致
#[test]
fn sliding_sums_match_direct_sampling() {
    fn compare<const C: usize>(w: usize, h: usize) {
        let mut pixels: Vec<_> = (0..w * h * 4)
            .map(|i| ((i * 71) ^ (i >> 3)) as u8)
            .collect();
        let mut expected = pixels.clone();
        reference::<C>(&mut expected, w, h);
        blur::<C>(&mut pixels, w, h);
        assert_eq!(pixels, expected);
    }
    for w in 0..17 {
        for h in 0..17 {
            compare::<3>(w, h);
            compare::<4>(w, h);
        }
    }
}
