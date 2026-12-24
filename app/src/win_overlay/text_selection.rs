use crate::ocr::RecognizedWord;

#[derive(Clone, Copy)]
struct RecognizedLine {
    start: usize,
    end: usize,
    bounds: [i32; 4],
}

#[derive(Default)]
pub(super) struct TextSelection {
    words: Vec<RecognizedWord>,
    anchor: Option<usize>,
    focus: Option<usize>,
    dragging: bool,
    feedback: Option<String>,
    can_open_language_settings: bool,
    offer_download: bool,
    lines: Vec<RecognizedLine>,
}

impl TextSelection {
    pub fn new(
        words: Vec<RecognizedWord>,
        can_open_language_settings: bool,
        offer_download: bool,
    ) -> Self {
        let lines = index_lines(&words);
        let feedback = if offer_download {
            Some(super::text_recognition::download_offer())
        } else {
            can_open_language_settings.then(|| {
                crate::language::tr(
                    "目前使用其他語言辨識；按 Enter 開啟 Windows 語言設定",
                    "Using another language. Press Enter for Windows language settings.",
                )
                .into()
            })
        };
        let mut selection = Self {
            words,
            lines,
            can_open_language_settings,
            offer_download,
            feedback,
            ..Self::default()
        };
        selection.anchor = Some(0);
        selection.focus = Some(selection.words.len() - 1);
        selection
    }

    fn selected_range(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        let focus = self.focus?;
        Some((anchor.min(focus), anchor.max(focus)))
    }

    pub fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selected_range()?;
        let mut text = String::new();
        for index in start..=end {
            let word = &self.words[index];
            if index > start {
                let previous = &self.words[index - 1];
                if previous.line != word.line {
                    text.push('\n');
                } else if word.space_before {
                    text.push(' ');
                }
            }
            text.push_str(word.text.trim());
        }
        (!text.is_empty()).then_some(text)
    }

    pub fn selected_words(&self) -> Option<&[RecognizedWord]> {
        let (start, end) = self.selected_range()?;
        Some(&self.words[start..=end])
    }

    pub fn feedback(&self) -> Option<&str> {
        self.feedback.as_deref()
    }

    pub fn can_open_language_settings(&self) -> bool {
        self.can_open_language_settings
    }

    pub fn offers_download(&self) -> bool {
        self.offer_download
    }

    pub fn report_download_started(&mut self) {
        self.offer_download = false;
        self.feedback = Some(super::text_recognition::download_started().into());
    }

    pub fn contains_word(&self, x: i32, y: i32) -> bool {
        self.hit_word(x, y).is_some()
    }

    pub fn begin_pointer_selection(&mut self, x: i32, y: i32) -> bool {
        if let Some(index) = self.hit_word(x, y) {
            self.feedback = None;
            self.anchor = Some(index);
            self.focus = Some(index);
            self.dragging = true;
            true
        } else {
            self.clear();
            false
        }
    }

    pub fn update_pointer_selection(&mut self, x: i32, y: i32) -> bool {
        if !self.dragging {
            return false;
        }
        let focus = self.nearest_word(x, y);
        if focus == self.focus {
            return false;
        }
        self.focus = focus;
        true
    }

    pub fn finish_pointer_selection(&mut self, x: i32, y: i32) -> bool {
        if !self.dragging {
            return false;
        }
        self.focus = self.nearest_word(x, y);
        self.dragging = false;
        true
    }

    pub fn cancel_pointer_selection(&mut self) -> bool {
        if !self.dragging {
            return false;
        }
        self.dragging = false;
        true
    }

    pub fn report_copy_failure(&mut self) {
        self.feedback = Some(
            crate::language::tr(
                "無法複製文字，請再按一次 Ctrl+C",
                "Could not copy text. Press Ctrl+C to retry.",
            )
            .into(),
        );
    }

    fn hit_word(&self, x: i32, y: i32) -> Option<usize> {
        self.words.iter().position(|word| {
            let [left, top, right, bottom] = word.rect;
            x >= left && x <= right && y >= top && y <= bottom
        })
    }

    fn nearest_word(&self, x: i32, y: i32) -> Option<usize> {
        let line = self
            .lines
            .iter()
            .min_by_key(|line| distance_to_rect(x, y, line.bounds))?;
        (line.start..=line.end).min_by_key(|&index| distance_to_rect(x, y, self.words[index].rect))
    }

    fn clear(&mut self) {
        self.anchor = None;
        self.focus = None;
        self.dragging = false;
        self.feedback = None;
    }

    pub fn select_all(&mut self) {
        self.feedback = None;
        self.anchor = Some(0);
        self.focus = Some(self.words.len() - 1);
    }
}

fn index_lines(words: &[RecognizedWord]) -> Vec<RecognizedLine> {
    let mut lines: Vec<RecognizedLine> = Vec::new();
    for (index, word) in words.iter().enumerate() {
        if let Some(line) = lines.last_mut() {
            if words[line.start].line == word.line {
                line.end = index;
                line.bounds[0] = line.bounds[0].min(word.rect[0]);
                line.bounds[1] = line.bounds[1].min(word.rect[1]);
                line.bounds[2] = line.bounds[2].max(word.rect[2]);
                line.bounds[3] = line.bounds[3].max(word.rect[3]);
                continue;
            }
        }
        lines.push(RecognizedLine {
            start: index,
            end: index,
            bounds: word.rect,
        });
    }
    lines
}

fn distance_to_rect(x: i32, y: i32, rect: [i32; 4]) -> i32 {
    let [left, top, right, bottom] = rect;
    let dx = if x < left {
        left - x
    } else if x > right {
        x - right
    } else {
        0
    };
    let dy = if y < top {
        top - y
    } else if y > bottom {
        y - bottom
    } else {
        0
    };
    dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
}

#[cfg(test)]
mod tests {
    use super::TextSelection;
    use crate::ocr::RecognizedWord;

    fn word(text: &str, line: usize, left: i32) -> RecognizedWord {
        RecognizedWord {
            text: text.into(),
            rect: [left, line as i32 * 20, left + 10, line as i32 * 20 + 12],
            line,
            space_before: false,
        }
    }

    fn spaced(text: &str, line: usize, left: i32) -> RecognizedWord {
        RecognizedWord {
            space_before: true,
            ..word(text, line, left)
        }
    }

    include!("../../tests/0_tests/win_overlay.text_selection.tests.rs");

    include!("../../tests/1_tests/win_overlay.text_selection.tests.rs");
}
