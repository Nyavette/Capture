// 讀取圖片開頭之後的顏色設定
#[test]
fn bitfields_masks_after_header() {
    let mut dib = header(1, 1, 32, 3);
    dib.extend_from_slice(&0x00ff_0000u32.to_le_bytes());
    dib.extend_from_slice(&0x0000_ff00u32.to_le_bytes());
    dib.extend_from_slice(&0x0000_00ffu32.to_le_bytes());
    dib.extend_from_slice(&[1, 2, 3, 0]);
    let img = decode(&dib).unwrap();
    assert_eq!(img.get_pixel(0, 0).0, [3, 2, 1, 255]);
}

// 正確讀取由下往上儲存的圖片
#[test]
fn bottom_up_24_bit_with_row_padding() {
    let mut dib = header(1, 2, 24, 0);
    // 底列（畫面下方）先存：藍；再上一列：紅。每列補到 4 位元組。
    dib.extend_from_slice(&[255, 0, 0, 0]);
    dib.extend_from_slice(&[0, 0, 255, 0]);
    let img = decode(&dib).unwrap();
    assert_eq!(img.get_pixel(0, 0).0, [255, 0, 0, 255]);
    assert_eq!(img.get_pixel(0, 1).0, [0, 0, 255, 255]);
}

// 透明度全部為零時仍顯示圖片
#[test]
fn zero_alpha_32_bit_becomes_opaque() {
    let mut dib = header(1, -1, 32, 0);
    dib.extend_from_slice(&[10, 20, 30, 0]);
    let img = decode(&dib).unwrap();
    assert_eq!(img.get_pixel(0, 0).0, [30, 20, 10, 255]);
}
