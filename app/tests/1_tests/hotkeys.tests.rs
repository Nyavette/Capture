// 設定檔放在正確位置
#[test]
fn config_uses_capture_directory() {
    assert!(super::config_path()
        .unwrap()
        .ends_with("Nyavette/Capture/config.json"));
}
