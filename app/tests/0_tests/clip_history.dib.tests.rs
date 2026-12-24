// 核對多種圖片排列的顏色與透明度
/// 標準排列的快速路徑必須與逐通道換算的結果完全相同（含透明度的各種情況）。
#[test]
fn standard_32_bit_layouts_match_mask_conversion() {
    let (w, h) = (5i32, 3i32);
    for alpha_values in [[0u8, 0, 0], [0, 128, 255], [255, 255, 255]] {
        let pixels: Vec<u8> = (0..(w * h) as usize)
            .flat_map(|i| {
                [
                    i as u8 * 3,
                    i as u8 * 5 + 1,
                    i as u8 * 7 + 2,
                    alpha_values[i % 3],
                ]
            })
            .collect();
        let expected = |row_order_bottom_up: bool, use_alpha: bool| -> Vec<u8> {
            let any = use_alpha && pixels.chunks_exact(4).any(|p| p[3] != 0);
            let mut out = Vec::new();
            for row in 0..h as usize {
                let source = if row_order_bottom_up {
                    h as usize - 1 - row
                } else {
                    row
                };
                for p in pixels[source * w as usize * 4..][..w as usize * 4].chunks_exact(4) {
                    out.extend_from_slice(&[p[2], p[1], p[0], if any { p[3] } else { 255 }]);
                }
            }
            out
        };
        // BI_RGB：第四個位元組視為透明度；由下往上與由上往下。
        for (height, bottom_up) in [(h, true), (-h, false)] {
            let mut dib = header(w, height, 32, 0);
            dib.extend_from_slice(&pixels);
            assert_eq!(decode(&dib).unwrap().into_raw(), expected(bottom_up, true));
        }
        // BI_BITFIELDS、40 位元組標頭：只有三個色彩遮罩，沒有透明度。
        let mut dib = header(w, h, 32, 3);
        for mask in [0x00ff_0000u32, 0x0000_ff00, 0x0000_00ff] {
            dib.extend_from_slice(&mask.to_le_bytes());
        }
        dib.extend_from_slice(&pixels);
        assert_eq!(decode(&dib).unwrap().into_raw(), expected(true, false));
        // V4 標頭（108 位元組）：含透明度遮罩。
        let mut dib = header(w, h, 32, 3);
        dib[0..4].copy_from_slice(&108u32.to_le_bytes());
        for mask in [0x00ff_0000u32, 0x0000_ff00, 0x0000_00ff, 0xff00_0000] {
            dib.extend_from_slice(&mask.to_le_bytes());
        }
        dib.resize(108, 0);
        dib.extend_from_slice(&pixels);
        assert_eq!(decode(&dib).unwrap().into_raw(), expected(true, true));
    }
}

// 拒絕殘缺圖片
#[test]
fn truncated_data_is_rejected() {
    let mut dib = header(4, 4, 32, 0);
    dib.extend_from_slice(&[0; 8]);
    assert!(decode(&dib).is_none());
}
