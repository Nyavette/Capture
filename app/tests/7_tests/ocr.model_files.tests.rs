#[test]
#[ignore = "需要本機測試伺服器：P_SERVER=http://127.0.0.1:port P_BAD_SERVER=…"]
fn download_installs_verified_files_and_rejects_tampered_ones() {
    let base = std::env::var("P_SERVER").unwrap();
    let dir =
        std::env::temp_dir().join(format!("capture-download-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();

    let mut last = 0;
    download_into(&dir, &base, |done| last = done).unwrap();
    assert!(installed_in(&dir));
    assert_eq!(last, FILES.iter().map(|f| f.size).sum::<u64>());
    assert!(FILES.iter().all(|f| file_matches(&dir.join(f.name), f)));

    // 已有正確檔案時不重新下載
    let mut calls = 0;
    download_into(&dir, "http://127.0.0.1:9/none", |_| calls += 1).unwrap();
    assert_eq!(calls, 0);

    // 被竄改的檔案：拒收、不留暫存檔、不算安裝完成
    let bad = std::env::var("P_BAD_SERVER").unwrap();
    fs::remove_file(dir.join(DET_MODEL)).unwrap();
    let error = download_into(&dir, &bad, |_| {}).unwrap_err();
    assert!(error.contains(DET_MODEL), "{error}");
    assert!(!dir.join(format!("{DET_MODEL}.part")).exists());
    assert!(!installed_in(&dir));

    // 刪除後標記為未安裝
    fs::write(dir.join(REMOVED_MARKER), b"").unwrap();
    assert!(!installed_in(&dir));
    purge_marked(&dir);
    assert!(!dir.exists());
}
