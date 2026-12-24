// 設定頁各區域對應正確操作
#[test]
fn hit_testing_maps_each_settings_control() {
    assert_eq!(
        action_at(Page::General, TEXT_LEFT, HOTKEY_ROW_TOP + 10, false),
        Some(SettingsAction::RecordHotkey)
    );
    assert_eq!(
        action_at(Page::General, TEXT_LEFT, AUTOSTART_ROW_TOP + 10, false),
        Some(SettingsAction::ToggleAutostart)
    );
    let c = clear_btn_rect();
    assert_eq!(
        action_at(Page::Storage, c.left, c.top, false),
        Some(SettingsAction::ClearCache)
    );
    let o = ocr_btn_rect();
    assert_eq!(
        action_at(Page::Storage, o.right - 1, o.bottom - 1, false),
        Some(SettingsAction::OcrModel)
    );
    assert_eq!(action_at(Page::General, 0, 0, false), None);
    assert_eq!(
        action_at(Page::General, TEXT_LEFT, HOTKEY_ROW_TOP + 10, true),
        None
    );
}

// 設定內容不超出視窗
#[test]
fn layout_fits_inside_window() {
    assert!(row_rect(HOTKEY_ROW_TOP).bottom < LANGUAGE_ROW_TOP);
    assert_eq!(row_rect(LANGUAGE_ROW_TOP).bottom, AUTOSTART_ROW_TOP);
    assert!(row_rect(CACHE_ROW_TOP).bottom < OCR_ROW_TOP);
    assert_eq!(second_card_bottom(Page::Storage) - SECOND_TOP, ROW_H);
    assert_eq!(second_card_bottom(Page::General) - SECOND_TOP, 2 * ROW_H);
    for page in [Page::General, Page::Storage] {
        assert!(second_card_bottom(page) <= MSG_Y);
    }
    const {
        assert!(MSG_Y + MSG_H <= WIN_H);
    }
    for r in [toggle_rect(), clear_btn_rect(), ocr_btn_rect()] {
        assert!(r.left > TEXT_LEFT && r.right <= CARD_RIGHT);
    }
    assert!(ocr_btn_rect().bottom <= second_card_bottom(Page::Storage));
}
