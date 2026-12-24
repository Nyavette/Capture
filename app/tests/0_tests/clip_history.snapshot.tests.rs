// 複製前拒絕錯誤的圖片長度
#[test]
fn rejects_invalid_ranges_before_allocating() {
    let data = [0u8; 40];
    assert!(copy_snapshot(std::ptr::null(), 40).is_none());
    assert!(copy_snapshot(data.as_ptr().cast(), 39).is_none());
    assert!(copy_snapshot(data.as_ptr().cast(), MAX_DIB_BYTES + 1).is_none());
}

// 圖片尾端無法讀取後仍能處理下一張
#[test]
fn unreadable_tail_is_discarded_and_next_image_still_works() {
    // 當機紀錄中的 1115 × 491 圖片，約 88% 處開始無法讀取。
    let size = 52 + 1115 * 491 * 4;
    unsafe {
        let base = VirtualAlloc(
            std::ptr::null(),
            size,
            MEM_RESERVE | MEM_COMMIT,
            PAGE_READWRITE,
        );
        assert!(!base.is_null());
        let offset = size * 88 / 100;
        let mut old = 0;
        assert_ne!(
            VirtualProtect(
                base.cast::<u8>().add(offset).cast(),
                size - offset,
                PAGE_NOACCESS,
                &mut old
            ),
            0
        );
        let rejected = copy_snapshot(base, size).is_none();
        assert_ne!(VirtualFree(base, 0, MEM_RELEASE), 0);
        assert!(rejected);
    }
    let mut dib = [0u8; 44];
    dib[0] = 40;
    dib[4] = 1;
    dib[8] = 1;
    dib[12] = 1;
    dib[14] = 32;
    dib[40..].copy_from_slice(&[12, 34, 56, 255]);
    let bytes = copy_snapshot(dib.as_ptr().cast(), dib.len()).unwrap();
    assert_eq!(
        super::super::dib::decode(&bytes).unwrap().as_raw(),
        &[56, 34, 12, 255]
    );
}
