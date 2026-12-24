use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

use crate::platform::windows::wide;

use super::{State, TextMode};

const PANEL_BG: u32 = 0x00302828;
const TEXT_COLOR: u32 = 0x00FFFFFF;

pub(super) unsafe fn draw_text_mode(st: &State, selection: &RECT) {
    match st.text_recognition.mode() {
        TextMode::Inactive => (),
        TextMode::Recognizing => {
            draw_status(
                st,
                selection,
                crate::language::tr("辨識中…", "Recognizing text…"),
            );
        }
        TextMode::Error {
            message,
            can_open_language_settings,
            offer_download,
        } => {
            if *offer_download {
                let message = format!("{message}；{}", super::text_recognition::download_offer());
                draw_status(st, selection, &message);
            } else if *can_open_language_settings {
                let message = crate::localized_format!(
                    "{message}；按 Enter 開啟 Windows 語言設定",
                    "{message}. Press Enter for Windows language settings."
                );
                draw_status(st, selection, &message);
            } else {
                draw_status(st, selection, message);
            }
        }
        TextMode::Ready(text) => {
            if let Some(words) = text.selected_words() {
                for rect in continuous_line_rects(words) {
                    InvertRect(st.hdc_compose, &rect);
                }
            }
            if let Some(message) = text.feedback() {
                draw_status(st, selection, message);
            }
        }
    }
}

fn word_rect(rect: [i32; 4]) -> RECT {
    RECT {
        left: rect[0],
        top: rect[1],
        right: rect[2],
        bottom: rect[3],
    }
}

fn continuous_line_rects(words: &[crate::ocr::RecognizedWord]) -> Vec<RECT> {
    let mut lines: Vec<(usize, RECT)> = Vec::new();
    for word in words {
        if let Some((line, rect)) = lines.last_mut() {
            if *line == word.line {
                rect.left = rect.left.min(word.rect[0]);
                rect.top = rect.top.min(word.rect[1]);
                rect.right = rect.right.max(word.rect[2]);
                rect.bottom = rect.bottom.max(word.rect[3]);
                continue;
            }
        }
        lines.push((word.line, word_rect(word.rect)));
    }
    lines.into_iter().map(|(_, rect)| rect).collect()
}

unsafe fn draw_status(st: &State, selection: &RECT, message: &str) {
    let width = (message.chars().count() as i32 * 17 + 32)
        .clamp(150, 520)
        .min(st.width);
    let height = 42;
    let left = ((selection.left + selection.right - width) / 2).clamp(0, (st.width - width).max(0));
    let top =
        ((selection.top + selection.bottom - height) / 2).clamp(0, (st.height - height).max(0));
    let rect = RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    };
    let brush = CreateSolidBrush(PANEL_BG);
    FillRect(st.hdc_compose, &rect, brush);
    DeleteObject(brush as _);
    draw_centered_text(st, &rect, message);
}

unsafe fn draw_centered_text(st: &State, rect: &RECT, text: &str) {
    let old_font = SelectObject(st.hdc_compose, st.mag_font as _);
    let old_mode = SetBkMode(st.hdc_compose, TRANSPARENT as i32);
    let old_color = SetTextColor(st.hdc_compose, TEXT_COLOR);
    let value = wide(text);
    let mut text_rect = *rect;
    DrawTextW(
        st.hdc_compose,
        value.as_ptr(),
        -1,
        &mut text_rect,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    SetTextColor(st.hdc_compose, old_color);
    SetBkMode(st.hdc_compose, old_mode);
    SelectObject(st.hdc_compose, old_font);
}

#[cfg(test)]
mod tests {
    use super::continuous_line_rects;
    use crate::ocr::RecognizedWord;

    fn word(text: &str, rect: [i32; 4], line: usize) -> RecognizedWord {
        RecognizedWord {
            text: text.into(),
            rect,
            line,
            space_before: false,
        }
    }

    include!("../../tests/1_tests/win_overlay.text.tests.rs");
}
