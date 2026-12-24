// 馬賽克只平均指定範圍的顏色
#[test]
fn pixelate_averages_blocks_inside_range_only() {
    let block = MOSAIC_BLOCK_SIZE as usize;
    let (width, height) = (block + 3, 2);
    let stride = width * 4;
    let mut pixels: Vec<u8> = (0..width * height)
        .flat_map(|i| [i as u8, 100, 200, 7])
        .collect();
    let original = pixels.clone();
    // 範圍跨越一個完整方塊與一個 2 像素寬的殘餘方塊，第一行不處理。
    pixelate(&mut pixels, stride, (1, 0, width, height), 255);

    assert_eq!(&pixels[..4], &original[..4]);
    let first: u32 = (0..height)
        .flat_map(|y| (1..1 + block).map(move |x| (y * width + x) as u32))
        .sum();
    let avg = (first / (block * height) as u32) as u8;
    assert_eq!(&pixels[4..8], &[avg, 100, 200, 255]);
    assert_eq!(
        &pixels[stride + block * 4..stride + block * 4 + 4],
        &[avg, 100, 200, 255]
    );
    let rest: u32 = (0..height)
        .flat_map(|y| (1 + block..width).map(move |x| (y * width + x) as u32))
        .sum();
    let avg_rest = (rest / (2 * height) as u32) as u8;
    assert_eq!(
        &pixels[(width - 1) * 4..width * 4],
        &[avg_rest, 100, 200, 255]
    );
}
