// 拒絕錯誤圖片尺寸
#[test]
fn invalid_bitmap_sizes_are_rejected() {
    unsafe {
        assert!(create_dib(1, 1, &[0; 8]).2.is_null());
        assert!(create_dib(2, 2, &[0; 4]).2.is_null());
        assert!(create_dib_uninit(3, i32::MIN).2.is_null());
    }
}
