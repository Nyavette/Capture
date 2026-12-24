// 只有點按鈕才執行清除等操作
#[test]
fn destructive_rows_only_react_on_their_buttons() {
    assert_eq!(
        action_at(Page::Storage, TEXT_LEFT, CACHE_ROW_TOP + 20, false),
        None
    );
    assert_eq!(
        action_at(Page::Storage, TEXT_LEFT, OCR_ROW_TOP + 20, false),
        None
    );
}

#[test]
fn board_and_language_buttons_are_independent() {
    assert!(board_rect().bottom <= NAV_BOTTOM);
    assert!(tab_rect(Page::Storage).right < board_rect().left);
    assert!(language_rect(false).right < language_rect(true).left);
    for (r, action) in [
        (board_rect(), SettingsAction::OpenBoard),
        (language_rect(false), SettingsAction::Language(false)),
        (language_rect(true), SettingsAction::Language(true)),
    ] {
        assert_eq!(action_at(Page::General, r.left, r.top, false), Some(action));
        assert_eq!(action_at(Page::General, r.right, r.top, false), None);
        assert_eq!(action_at(Page::General, r.left, r.top, true), None);
    }
}

#[test]
fn only_visible_page_handles_clicks() {
    for (from, to) in [
        (Page::General, Page::Storage),
        (Page::Storage, Page::General),
    ] {
        let tab = tab_rect(to);
        assert_eq!(
            action_at(from, tab.left, tab.top, false),
            Some(SettingsAction::Switch(to))
        );
        assert_eq!(action_at(from, tab.left, tab.top, true), None);
        assert_eq!(action_at(to, tab.left, tab.top, false), None);
        assert_eq!(
            action_at(from, board_rect().left, board_rect().top, false),
            Some(SettingsAction::OpenBoard)
        );
    }
    let clear = clear_btn_rect();
    assert_eq!(
        action_at(Page::General, clear.left, clear.top, false),
        Some(SettingsAction::RecordHotkey)
    );
    assert_eq!(
        action_at(Page::Storage, TEXT_LEFT, AUTOSTART_ROW_TOP + 10, false),
        None
    );
}
