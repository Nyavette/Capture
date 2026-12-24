// 文字框依行排序再從左到右排列
#[test]
fn boxes_sort_by_line_then_left_to_right() {
    let mut boxes = [[50, 12, 90, 30], [0, 10, 40, 30], [0, 60, 40, 80]];
    sort_reading_order(&mut boxes);
    assert_eq!(boxes, [[0, 10, 40, 30], [50, 12, 90, 30], [0, 60, 40, 80]]);
}

// 核對每個位置選出的文字類別
#[test]
fn ctc_picks_same_class_as_total_cmp() {
    let specials = [
        0.0f32,
        -0.0,
        1.0,
        -1.0,
        f32::NAN,
        -f32::NAN,
        f32::INFINITY,
        0.5,
        0.5,
    ];
    let mut seed = 12345u32;
    for classes in [1usize, 2, 7, 64, 257] {
        let rows: Vec<f32> = (0..classes * 50)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let pick = (seed >> 8) as usize;
                if pick.is_multiple_of(3) {
                    specials[pick / 3 % specials.len()]
                } else {
                    (pick % 16) as f32 / 16.0
                }
            })
            .collect();
        let mut expected = Vec::new();
        let mut previous = usize::MAX;
        for (step, row) in rows.chunks_exact(classes).enumerate() {
            let class = row
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap()
                .0;
            if class != previous && class != 0 {
                expected.push((class, step));
            }
            previous = class;
        }
        assert_eq!(
            ctc_decode(&rows, classes).chars,
            expected,
            "classes={classes}"
        );
    }
}

// 去掉重複和空白的辨識結果
#[test]
fn ctc_removes_repeats_and_blanks() {
    // 類別：0 空白、1 a、2 b；時間步：a a _ a b
    let rows = [
        0.1, 0.8, 0.1, //
        0.1, 0.7, 0.2, //
        0.9, 0.05, 0.05, //
        0.2, 0.6, 0.2, //
        0.1, 0.1, 0.8, //
    ];
    let decoded = ctc_decode(&rows, 3);
    assert_eq!(decoded.chars, vec![(1, 0), (1, 3), (2, 4)]);
    assert!((decoded.score - (0.8 + 0.6 + 0.8) / 3.0).abs() < 1e-6);
}

// 限制辨識圖片長寬並對齊尺寸
#[test]
fn det_size_is_multiple_of_32_and_limited() {
    assert_eq!(det_target_size(331, 100), (320, 96));
    assert_eq!(det_target_size(3200, 1800), (1600, 896));
}

// 放大圖片時取樣位置正確
#[test]
fn linear_taps_match_opencv_sampling() {
    // 2 → 4 放大：OpenCV 的取樣點為 -0.25, 0.25, 0.75, 1.25
    let taps = linear_taps(2, 4);
    assert_eq!(taps[0], (0, 1, 0.0));
    assert_eq!(taps[1], (0, 1, 0.25));
    assert_eq!(taps[2], (0, 1, 0.75));
    assert_eq!(taps[3], (1, 1, 0.0));
}

// 短扁圖片上下補邊
#[test]
fn probability_blob_becomes_expanded_box() {
    let (w, h) = (64, 32);
    let mut probability = vec![0f32; w * h];
    for y in 10..20 {
        for x in 8..50 {
            probability[y * w + x] = 0.9;
        }
    }
    let boxes = boxes_from_probability(&probability, w, h, w, h);
    assert_eq!(boxes.len(), 1);
    let [x0, y0, x1, y1] = boxes[0];
    // 膨脹後 8..=50 × 10..=20，再向外擴約 7 像素
    assert!(x0 < 8 && x1 > 50 && y0 < 10 && y1 > 20, "{:?}", boxes[0]);
}

// 高度足夠的圖片不補邊
#[test]
fn short_strips_get_vertical_padding() {
    let image = BgrImage {
        width: 320,
        height: 20,
        data: vec![255; 320 * 20 * 3],
    };
    let (padded, pad) = pad_vertically(image);
    // max(320/8, 30)*2 = 80 → 上下各補 30
    assert_eq!(pad, 30);
    assert_eq!(padded.height, 80);
    assert_eq!(padded.data[0], 0);
    assert_eq!(padded.data[(30 * 320) * 3], 255);
}

// 擴大可能含文字的範圍
#[test]
fn tall_enough_images_are_not_padded() {
    let image = BgrImage {
        width: 100,
        height: 40,
        data: vec![0; 100 * 40 * 3],
    };
    assert_eq!(pad_vertically(image).1, 0);
}

// 直排文字裁切後旋轉
#[test]
fn vertical_crops_rotate() {
    let source = BgrImage {
        width: 10,
        height: 40,
        data: (0..10 * 40 * 3).map(|i| (i % 251) as u8).collect(),
    };
    let crop = Crop::cut(&source, [0, 0, 10, 40]);
    assert!(crop.rotated);
    assert_eq!((crop.image.width, crop.image.height), (40, 10));
    // 逆時針轉：新左上角 = 原右上角
    assert_eq!(crop.image.data[..3], source.data[9 * 3..9 * 3 + 3]);
}

// 忽略過弱或太小的文字區域
#[test]
fn weak_or_tiny_blobs_are_ignored() {
    let (w, h) = (64, 32);
    let mut probability = vec![0f32; w * h];
    // 機率剛好過門檻但平均低於 0.5
    for y in 4..14 {
        for x in 4..30 {
            probability[y * w + x] = 0.35;
        }
    }
    // 太小的點
    probability[20 * w + 50] = 0.9;
    assert!(boxes_from_probability(&probability, w, h, w, h).is_empty());
}
