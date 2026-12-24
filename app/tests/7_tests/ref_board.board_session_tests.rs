// 參考板快捷鍵與視窗操作
#[test]
fn shortcuts_and_window_round_trip() {
    let dir = std::env::temp_dir().join(format!(
        "capture-window-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    unsafe {
        let image = image::RgbaImage::from_pixel(80, 40, image::Rgba([50, 90, 130, 255]));
        create_board_in(dir.clone(), Some(&image));
        let h = BOARD_HWND.load(Ordering::Relaxed) as HWND;
        assert!(!h.is_null());
        let state = GetWindowLongPtrW(h, 0) as *mut BoardState;
        let send = |msg, wp, lp| SendMessageW(h, msg, wp, lp);
        SetWindowPos(h, HWND_TOPMOST, 110, 110, 720, 450, SWP_NOACTIVATE);
        send(WM_LBUTTONDOWN, 1, xy(552, 18));
        assert!(!pinned(h));
        send(WM_LBUTTONDOWN, 1, xy(480, 320));
        send(WM_LBUTTONUP, 0, xy(480, 320));
        send(WM_LBUTTONDOWN, 1, xy(520, 340));
        send(WM_MOUSEMOVE, 1, xy(560, 360));
        send(WM_LBUTTONUP, 0, xy(560, 360));
        let item = (*state).items.first().unwrap();
        assert!(item.width > 80.0);
        assert_eq!(item.width, item.height * 2.0);
        send(WM_MBUTTONDOWN, 16, xy(60, 60));
        send(WM_MOUSEMOVE, 16, xy(83, 91));
        send(WM_MBUTTONUP, 0, xy(83, 91));
        assert_eq!((*state).canvas.offset_x, 23.0);
        send(WM_MOUSEWHEEL, 120 << 16, xy(200, 200));
        assert!((*state).canvas.zoom > 1.0);
        add_image_to_board(h, &image);
        let before = (&(*state).items)[0].x;
        ctrl(h, 'G');
        ctrl(h, 'S');
        assert_eq!((&(*state).items)[0].x, before);
        assert!(!dir.join("layout.json").exists());
        send(WM_LBUTTONDOWN, 1, xy(24, 18));
        assert_eq!((&(*state).items)[0].x, 0.0);
        assert!((&(*state).items)[1].x > 0.0);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !dir.join("layout.json").exists() && std::time::Instant::now() < deadline {
            crate::pump_messages(50);
        }
        assert!(dir.join("layout.json").is_file());
        send(WM_KEYDOWN, VK_DELETE as usize, 0);
        assert_eq!((*state).items.len(), 1);
        send(WM_NCLBUTTONDBLCLK, HTCAPTION as usize, 0);
        assert_ne!(IsZoomed(h), 0);
        send(WM_NCLBUTTONDBLCLK, HTCAPTION as usize, 0);
        assert_eq!(IsZoomed(h), 0);
        let mut normal: RECT = std::mem::zeroed();
        GetWindowRect(h, &mut normal);
        ShowWindow(h, SW_MAXIMIZE);
        send(WM_KEYDOWN, VK_ESCAPE as usize, 0);
        crate::pump_messages(0);
        assert_eq!(IsWindow(h), 0);
        create_board_in(dir.clone(), None);
        let restored = BOARD_HWND.load(Ordering::Relaxed) as HWND;
        assert_ne!(IsZoomed(restored), 0);
        assert!(!pinned(restored));
        ShowWindow(restored, SW_RESTORE);
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(restored, &mut r);
        assert_eq!(
            [r.left, r.top, r.right, r.bottom],
            [normal.left, normal.top, normal.right, normal.bottom]
        );
        let st = GetWindowLongPtrW(restored, 0) as *mut BoardState;
        assert_eq!((*st).items.len(), 1);
        SendMessageW(restored, WM_CLOSE, 0, 0);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
