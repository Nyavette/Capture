use windows_sys::Win32::Foundation::RECT;

pub(super) const EAR_H: i32 = 19;
pub(super) const TITLE_H: i32 = 27;
pub(super) const CLOSE_SIZE: i32 = 27;
pub(super) const TITLE_TOP: i32 = EAR_H;

pub(super) const WIN_W: i32 = 408;
pub(super) const CONTENT_TOP: i32 = EAR_H + TITLE_H;

// ── 設定清單 ───────────────────────────────────
pub(super) const CARD_LEFT: i32 = 14;
pub(super) const CARD_RIGHT: i32 = WIN_W - 14;
pub(super) const CARD_RADIUS: i32 = 12;
pub(super) const ROW_H: i32 = 52;
/// 列內文字左緣與右側控制項右緣。
pub(super) const TEXT_LEFT: i32 = CARD_LEFT + 12;
pub(super) const CTRL_RIGHT: i32 = CARD_RIGHT - 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    General,
    Storage,
}

pub(super) const NAV_BOTTOM: i32 = CONTENT_TOP + ROW_H;
pub(super) const FIRST_TOP: i32 = NAV_BOTTOM + 30;
pub(super) const SECOND_TOP: i32 = FIRST_TOP + ROW_H + 32;
pub(super) const HOTKEY_ROW_TOP: i32 = FIRST_TOP;
pub(super) const LANGUAGE_ROW_TOP: i32 = SECOND_TOP;
pub(super) const AUTOSTART_ROW_TOP: i32 = LANGUAGE_ROW_TOP + ROW_H;
pub(super) const CACHE_ROW_TOP: i32 = FIRST_TOP;
pub(super) const OCR_ROW_TOP: i32 = SECOND_TOP;

pub(super) const fn second_card_bottom(page: Page) -> i32 {
    let last_row = match page {
        Page::General => AUTOSTART_ROW_TOP,
        Page::Storage => OCR_ROW_TOP,
    };
    row_rect(last_row).bottom
}

pub(super) const fn tab_rect(page: Page) -> RECT {
    let left = match page {
        Page::General => CARD_LEFT,
        Page::Storage => CARD_LEFT + 80,
    };
    RECT {
        left,
        top: CONTENT_TOP + 5,
        right: left + 76,
        bottom: NAV_BOTTOM,
    }
}

/// 兩頁共用較高的一般頁底線，切換時提示列與視窗高度不變。
pub(super) const MSG_Y: i32 = second_card_bottom(Page::General) + 6;
pub(super) const MSG_H: i32 = 18;

pub(super) const WIN_H: i32 = MSG_Y + MSG_H + 4;

// ── 右側控制項 ─────────────────────────────────
pub(super) const TOGGLE_W: i32 = 36;
pub(super) const TOGGLE_H: i32 = 20;
pub(super) const BTN_H: i32 = 26;
pub(super) const CLEAR_BTN_W: i32 = 56;
pub(super) const OCR_BTN_W: i32 = 132;

pub(super) const fn row_rect(top: i32) -> RECT {
    RECT {
        left: CARD_LEFT,
        top,
        right: CARD_RIGHT,
        bottom: top + ROW_H,
    }
}

/// 在列內垂直置中、靠右對齊的控制項。
const fn right_ctrl(row_top: i32, w: i32, h: i32) -> RECT {
    let top = row_top + (ROW_H - h) / 2;
    RECT {
        left: CTRL_RIGHT - w,
        top,
        right: CTRL_RIGHT,
        bottom: top + h,
    }
}

pub(super) const fn board_rect() -> RECT {
    right_ctrl(CONTENT_TOP, 128, BTN_H)
}

pub(super) const fn language_rect(english: bool) -> RECT {
    let mut rect = right_ctrl(LANGUAGE_ROW_TOP, 90, BTN_H);
    if !english {
        rect.left -= 96;
        rect.right -= 96;
    }
    rect
}

pub(super) const fn toggle_rect() -> RECT {
    right_ctrl(AUTOSTART_ROW_TOP, TOGGLE_W, TOGGLE_H)
}

pub(super) const fn clear_btn_rect() -> RECT {
    right_ctrl(CACHE_ROW_TOP, CLEAR_BTN_W, BTN_H)
}

pub(super) const fn ocr_btn_rect() -> RECT {
    right_ctrl(OCR_ROW_TOP, OCR_BTN_W, BTN_H)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SettingsAction {
    Switch(Page),
    OpenBoard,
    Language(bool),
    RecordHotkey,
    ToggleAutostart,
    ClearCache,
    OcrModel,
}

fn contains(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// 快捷鍵與開機啟動整列都可點；清空與刪除只認按鈕本身，避免誤觸。
pub(super) fn action_at(page: Page, x: i32, y: i32, recording: bool) -> Option<SettingsAction> {
    if recording {
        return None;
    }
    if contains(&board_rect(), x, y) {
        return Some(SettingsAction::OpenBoard);
    }
    for target in [Page::General, Page::Storage] {
        if contains(&tab_rect(target), x, y) && page != target {
            return Some(SettingsAction::Switch(target));
        }
    }
    match page {
        Page::General => {
            for english in [false, true] {
                if contains(&language_rect(english), x, y) {
                    return Some(SettingsAction::Language(english));
                }
            }
            if contains(&row_rect(HOTKEY_ROW_TOP), x, y) {
                return Some(SettingsAction::RecordHotkey);
            }
            if contains(&row_rect(AUTOSTART_ROW_TOP), x, y) {
                return Some(SettingsAction::ToggleAutostart);
            }
        }
        Page::Storage => {
            if contains(&clear_btn_rect(), x, y) {
                return Some(SettingsAction::ClearCache);
            }
            if contains(&ocr_btn_rect(), x, y) {
                return Some(SettingsAction::OcrModel);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("../../tests/0_tests/settings.layout.tests.rs");

    include!("../../tests/1_tests/settings.layout.tests.rs");
}
