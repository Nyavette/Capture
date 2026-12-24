// 轉換顏色時保留綠色與透明度
#[test]
fn channel_swap_keeps_green_and_alpha_for_any_length() {
    for pixels in [0usize, 1, 2, 3, 7, 16, 33] {
        let source: Vec<u8> = (0..pixels * 4).map(|i| (i * 37 + 11) as u8).collect();
        let expected: Vec<u8> = source
            .chunks_exact(4)
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        let mut copied = vec![0u8; source.len()];
        swap_rb_copy(&source, &mut copied);
        assert_eq!(copied, expected);
        let mut inplace = source.clone();
        swap_rb_inplace(&mut inplace);
        assert_eq!(inplace, expected);
    }
}

// 裁切不超出螢幕且顏色正確
#[test]
fn crop_clips_at_screen_edge_and_converts_channels() {
    let pixels = [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
    let cropped = crop_bgra_to_rgba(&pixels, 2, 8, 1, 1, 8, 8).unwrap();
    assert_eq!(cropped.dimensions(), (1, 1));
    assert_eq!(cropped.get_pixel(0, 0).0, [12, 11, 10, 255]);
}

// 略過每行圖片末尾的空白資料
#[test]
fn crop_skips_gpu_row_padding() {
    let pixels = [
        1, 2, 3, 255, 4, 5, 6, 255, 99, 99, 99, 99, 7, 8, 9, 255, 10, 11, 12, 255, 88, 88, 88,
        88,
    ];
    let cropped = crop_bgra_to_rgba(&pixels, 2, 12, 1, 0, 1, 2).unwrap();
    assert_eq!(cropped.dimensions(), (1, 2));
    assert_eq!(cropped.as_raw(), &[6, 5, 4, 255, 12, 11, 10, 255]);
}

// 拒絕空白裁切範圍
#[test]
fn empty_crop_returns_error_instead_of_placeholder_image() {
    let pixels = [0; 16];
    for (x, y, w, h) in [(2, 0, 1, 1), (0, 2, 1, 1), (0, 0, 0, 1)] {
        assert!(crop_bgra_to_rgba(&pixels, 2, 8, x, y, w, h).is_err());
    }
    assert!(crop_bgra_to_rgba(&[], 0, 0, 0, 0, 1, 1).is_err());
}
