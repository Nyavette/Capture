// 下載大小包含所有必要檔案
#[test]
fn download_size_covers_every_file() {
    assert_eq!(download_size_mb(), 53);
    assert!(FILES.iter().any(|f| f.name == RUNTIME_LIBRARY));
    assert!(FILES.iter().any(|f| f.name == DET_MODEL));
    assert!(FILES.iter().any(|f| f.name == REC_MODEL));
    for name in RUNTIME_DEPENDENCIES {
        assert!(FILES.iter().any(|f| f.name == name));
    }
}
