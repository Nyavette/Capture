// 反覆建立圖片後釋放系統資源
#[test]
fn repeated_bitmap_lifecycle_releases_all_handles() {
    for _ in 0..1_000 {
        unsafe {
            let (dc, bmp, bits) = create_dib_uninit(64, 64);
            assert!(!bits.is_null());
            assert_ne!(DeleteDC(dc), 0);
            assert_ne!(DeleteObject(bmp), 0);
        }
    }
}
