// 窄區域預覽與輸出透明度正確
#[test]
fn narrow_regions_keep_preview_and_output_alpha_behavior() {
    for (width, height) in [(1, 2), (2, 1)] {
        let mut preview = [10, 20, 30, 40, 30, 40, 50, 80];
        let mut output = preview;
        blur::<3>(&mut preview, width, height);
        blur::<4>(&mut output, width, height);
        assert_eq!(preview, [20, 30, 40, 40, 20, 30, 40, 80]);
        assert_eq!(output, [20, 30, 40, 60, 20, 30, 40, 60]);
    }
}
