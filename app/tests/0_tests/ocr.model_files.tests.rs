// 辨認內容錯誤的檔案
#[test]
fn file_check_rejects_wrong_content() {
    let dir =
        std::env::temp_dir().join(format!("capture-model-files-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("sample.bin");
    fs::write(&path, b"abc").unwrap();
    let good = ModelFile {
        name: "sample.bin",
        size: 3,
        sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    };
    let bad = ModelFile {
        sha256: "0000000000000000000000000000000000000000000000000000000000000000",
        ..good
    };
    assert!(file_matches(&path, &good));
    assert!(!file_matches(&path, &bad));
    fs::write(&path, b"abd").unwrap();
    assert!(!file_matches(&path, &good));
    let _ = fs::remove_dir_all(&dir);
}
