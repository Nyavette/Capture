// 拒絕無效尺寸及超過上限的點陣圖
#[test]
fn rejects_invalid_ranges_before_allocating() {
    assert_eq!(snapshot_size(0, 1), None);
    assert_eq!(snapshot_size(1, -1), None);
    assert_eq!(snapshot_size(i32::MAX, i32::MAX), None);
    assert_eq!(snapshot_size(8192, 8192), None);
    assert_eq!(snapshot_size(1115, 491), Some(40 + 1115 * 491 * 4));
}

// 無效點陣圖後仍能連續讀取同一張圖，保持列順序與顏色
#[test]
fn invalid_bitmap_then_repeated_snapshots() {
    unsafe {
        assert!(copy_bitmap(std::ptr::null_mut()).is_none());
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(
            std::ptr::null_mut(),
            &bitmapinfo_header(1, 2),
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        assert!(!bitmap.is_null());
        let pixels = [12u8, 34, 56, 255, 78, 90, 123, 255];
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
        for _ in 0..100 {
            let bytes = copy_bitmap(bitmap).unwrap();
            let img = super::super::dib::decode(&bytes).unwrap();
            assert_eq!(img.as_raw(), &[56, 34, 12, 255, 123, 90, 78, 255]);
        }
        assert_ne!(DeleteObject(bitmap), 0);
    }
}
