// 取色順序與游標越界處理
#[test]
fn color_text_uses_bgra_pixel_and_clamps_cursor() {
    let pixels = [0x03, 0x02, 0x01, 0xFF, 0xCC, 0xBB, 0xAA, 0xFF];

    assert_eq!(color_text_at_bgra(&pixels, 2, 1, 1, 0), "#AABBCC");
    assert_eq!(color_text_at_bgra(&pixels, 2, 1, 99, -5), "#AABBCC");
}

// 保存上次選區並拒絕錯誤內容
#[test]
fn last_selection_text_round_trips_and_rejects_bad_content() {
    assert_eq!(
        parse_selection(&format_selection([600, 600, 800, 800])),
        Some([600, 600, 800, 800])
    );
    assert_eq!(parse_selection(" -5 0 10 20\n"), Some([-5, 0, 10, 20]));
    for bad in [
        "",
        "1 2 3",
        "1 2 3 4 5",
        "a b c d",
        "10 10 10 50",
        "10 10 5 50",
    ] {
        assert_eq!(parse_selection(bad), None, "{bad}");
    }
}

// 批次壓暗與逐點壓暗一致
#[test]
fn vector_darkening_matches_scalar_for_every_channel_and_tail() {
    for tail in 0..4 {
        let src: Vec<u8> = (0i32..256 + tail)
            .flat_map(|i| [i as u8, (i + 1) as u8, (255 - i) as u8, (i + 7) as u8])
            .collect();
        let mut actual = vec![0; src.len()];
        super::darken_into(&src, &mut actual);
        for (s, d) in src.chunks_exact(4).zip(actual.chunks_exact(4)) {
            assert_eq!(
                d,
                super::darken_pixel(u32::from_le_bytes(s.try_into().unwrap())).to_le_bytes()
            );
        }
    }
}
