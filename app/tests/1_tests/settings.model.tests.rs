// 排程變更成功才更新開關
#[test]
fn autostart_changes_only_after_success() {
    let mut model = SettingsModel::new(false, OcrStatus::NotInstalled);

    assert!(model
        .finish_autostart_change(true, Err("denied".into()))
        .is_some());
    assert!(!model.autostart);
    assert_eq!(model.cache_msg.as_deref(), Some("啟用失敗: denied"));

    assert!(model.finish_autostart_change(true, Ok(())).is_none());
    assert!(model.autostart);
    assert_eq!(model.cache_msg.as_deref(), Some("已啟用開機啟動"));

    assert!(model
        .finish_autostart_change(false, Err("denied".into()))
        .is_some());
    assert!(model.autostart);
    assert_eq!(model.cache_msg.as_deref(), Some("關閉失敗: denied"));
}

// 下載按鈕反映安裝狀態
#[test]
fn ocr_button_follows_install_state() {
    let mut model = SettingsModel::new(false, OcrStatus::NotInstalled);
    assert_eq!(model.ocr_button_label(53), "下載（約 53 MB）");
    assert_eq!(model.press_ocr_button(), OcrCommand::Download);

    assert!(model.update_ocr_status(OcrStatus::Downloading { percent: 40 }));
    assert_eq!(model.ocr_button_label(53), "下載中… 40%");
    assert_eq!(model.press_ocr_button(), OcrCommand::None);
    assert!(!model.update_ocr_status(OcrStatus::Downloading { percent: 40 }));

    assert!(model.update_ocr_status(OcrStatus::Installed));
    assert!(model.ocr_description().is_empty());
    assert_eq!(model.press_ocr_button(), OcrCommand::None);
    assert_eq!(model.ocr_button_label(53), "再按一次確認刪除");
    assert_eq!(model.press_ocr_button(), OcrCommand::Remove);
}

// 下載失敗顯示原因並可重試
#[test]
fn ocr_error_shows_in_description_and_button_offers_retry() {
    let mut model = SettingsModel::new(false, OcrStatus::NotInstalled);
    assert!(model.ocr_description().starts_with("未安裝"));
    model.ocr_msg = Some("下載失敗，請重試".into());
    assert_eq!(model.ocr_description(), "下載失敗，請重試");
    assert_eq!(model.ocr_button_label(53), "重試下載");
    assert_eq!(model.press_ocr_button(), OcrCommand::Download);
    assert!(model.ocr_msg.is_none());
}

// 錄製快捷鍵與清除快取的提示
#[test]
fn recording_and_cache_messages_are_model_state() {
    let mut model = SettingsModel::new(true, OcrStatus::NotInstalled);
    model.begin_recording();
    assert!(model.recording);
    model.stop_recording();
    model.report_cache_cleared(4);
    assert!(!model.recording);
    assert_eq!(model.cache_msg.as_deref(), Some("已清除 4 個檔案"));
}
