// 重開兩張參考圖且儲存失敗不丟資料
#[test]
fn reopen_two_images_and_preserve_last_commit_on_error() {
    let dir = std::env::temp_dir().join(format!(
        "capture-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let (mut store, mut canvas, mut items) = Store::open(dir.clone()).unwrap();
    assert!(Store::open(dir.clone()).is_err());
    canvas.zoom = 1.25;
    canvas.offset_x = -91.0;
    for n in [10, 20] {
        let image = image::RgbaImage::from_pixel(8, 6, image::Rgba([n, 3, 72, 123]));
        items.push(unsafe { BoardItem::from_rgba(&image, n as f64, -2.5) });
    }
    items[0].width = 4.25;
    store.save(&canvas, &mut items).unwrap();
    fs::create_dir(dir.join("layout.tmp")).unwrap();
    assert!(store.save(&canvas, &mut []).is_err());
    fs::remove_dir(dir.join("layout.tmp")).unwrap();
    drop(store);
    let (mut store, canvas, items) = Store::open(dir.clone()).unwrap();
    assert_eq!((canvas.zoom, canvas.offset_x), (1.25, -91.0));
    assert_eq!(items.len(), 2);
    assert_eq!((items[0].width, items[1].x, items[0].y), (4.25, 20.0, -2.5));
    assert_eq!(
        unsafe { std::slice::from_raw_parts(items[1].bits, 4) },
        &[72, 3, 20, 123]
    );
    store.save(&canvas, &mut []).unwrap();
    drop(store);
    assert!(Store::open(dir.clone()).unwrap().2.is_empty());
    fs::remove_dir_all(dir).unwrap();
}
