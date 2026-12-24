use std::sync::{
    mpsc::{self, Receiver},
    Arc,
};

use crate::ocr::{OcrFailure, OcrJob, OcrOutput};

use super::text_selection::TextSelection;

pub(super) struct RecognitionRequest {
    pub hwnd: isize,
    pub bgra: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub origin: (i32, i32),
}

pub(super) enum TextMode {
    Inactive,
    Recognizing,
    Ready(TextSelection),
    Error {
        message: String,
        can_open_language_settings: bool,
        offer_download: bool,
    },
}

pub(super) const DOWNLOAD_STARTED: &str = "高精度識別下載中，完成後會通知你";
pub(super) fn download_started() -> &'static str {
    crate::language::tr(
        DOWNLOAD_STARTED,
        "Downloading enhanced text recognition. You will be notified when ready.",
    )
}

pub(super) fn download_offer() -> String {
    crate::localized_format!(
        "按 D 下載高精度識別（約 {} MB，繁簡英都更準）",
        "Press D for enhanced Chinese and English recognition (~{} MB)",
        crate::ocr::model_files::download_size_mb()
    )
}

pub(super) struct TextRecognition {
    mode: TextMode,
    receiver: Option<Receiver<Result<OcrOutput, OcrFailure>>>,
    window_alive: Arc<()>,
}

impl TextRecognition {
    pub fn new() -> Self {
        Self {
            mode: TextMode::Inactive,
            receiver: None,
            window_alive: Arc::new(()),
        }
    }

    pub fn mode(&self) -> &TextMode {
        &self.mode
    }

    pub fn selection(&self) -> Option<&TextSelection> {
        match &self.mode {
            TextMode::Ready(selection) => Some(selection),
            _ => None,
        }
    }

    pub fn selection_mut(&mut self) -> Option<&mut TextSelection> {
        match &mut self.mode {
            TextMode::Ready(selection) => Some(selection),
            _ => None,
        }
    }

    pub fn active(&self) -> bool {
        !matches!(self.mode, TextMode::Inactive)
    }

    pub fn begin(&mut self, request: RecognitionRequest) {
        self.begin_with(request, crate::ocr::submit);
    }

    fn begin_with<F>(&mut self, request: RecognitionRequest, submit: F)
    where
        F: FnOnce(OcrJob) -> Result<(), String>,
    {
        // 每次請求使用獨立通道，替換 receiver 後舊回覆便無法送入。
        let (reply, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.mode = TextMode::Recognizing;

        let job = OcrJob {
            hwnd: request.hwnd,
            bgra: request.bgra,
            width: request.width,
            height: request.height,
            origin: request.origin,
            reply,
            window_alive: Arc::downgrade(&self.window_alive),
        };
        if let Err(message) = submit(job) {
            self.receiver = None;
            self.mode = TextMode::Error {
                message,
                can_open_language_settings: false,
                offer_download: false,
            };
        }
    }

    pub fn complete(&mut self) -> bool {
        let Some(response) = self
            .receiver
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok())
        else {
            return false;
        };
        self.receiver = None;
        self.mode = match response {
            Ok(output) if output.words.is_empty() => TextMode::Error {
                message: crate::language::tr("沒有識別到文字", "No text found").into(),
                can_open_language_settings: output.can_open_language_settings,
                offer_download: output.offer_download,
            },
            Ok(output) => TextMode::Ready(TextSelection::new(
                output.words,
                output.can_open_language_settings,
                output.offer_download,
            )),
            Err(error) => TextMode::Error {
                message: error.message,
                can_open_language_settings: error.can_open_language_settings,
                offer_download: crate::ocr::model_files::should_offer_download(),
            },
        };
        true
    }

    pub fn can_open_language_settings(&self) -> bool {
        match &self.mode {
            TextMode::Ready(selection) => selection.can_open_language_settings(),
            TextMode::Error {
                can_open_language_settings,
                ..
            } => *can_open_language_settings,
            _ => false,
        }
    }

    pub fn offers_download(&self) -> bool {
        match &self.mode {
            TextMode::Ready(selection) => selection.offers_download(),
            TextMode::Error { offer_download, .. } => *offer_download,
            _ => false,
        }
    }

    /// 使用者按下下載後，畫面改顯示「下載中」。
    pub fn report_download_started(&mut self) {
        match &mut self.mode {
            TextMode::Ready(selection) => selection.report_download_started(),
            TextMode::Error {
                message,
                offer_download,
                ..
            } => {
                *message = download_started().into();
                *offer_download = false;
            }
            _ => {}
        }
    }

    pub fn selected_text(&self) -> Option<String> {
        self.selection()?.selected_text()
    }

    pub fn report_copy_failure(&mut self) {
        if let Some(selection) = self.selection_mut() {
            selection.report_copy_failure();
        }
    }

    pub fn leave(&mut self) {
        self.receiver = None;
        self.window_alive = Arc::new(());
        self.mode = TextMode::Inactive;
    }

    pub fn invalidate_window(&mut self) {
        self.receiver = None;
        self.window_alive = Arc::new(());
    }
}

#[cfg(test)]
mod tests {
    use crate::ocr::{OcrFailure, OcrOutput, RecognizedWord};

    use super::{RecognitionRequest, TextMode, TextRecognition, DOWNLOAD_STARTED};

    fn request() -> RecognitionRequest {
        RecognitionRequest {
            hwnd: 0,
            bgra: vec![0, 0, 0, 255],
            width: 1,
            height: 1,
            origin: (10, 20),
        }
    }

    fn finish_with(offer_download: bool, words: Vec<RecognizedWord>) -> TextRecognition {
        let mut recognition = TextRecognition::new();
        recognition.begin_with(request(), |job| {
            job.reply
                .send(Ok(OcrOutput {
                    words,
                    can_open_language_settings: false,
                    offer_download,
                }))
                .unwrap();
            Ok(())
        });
        assert!(recognition.complete());
        recognition
    }

    fn one_word() -> Vec<RecognizedWord> {
        vec![RecognizedWord {
            text: "Capture".into(),
            rect: [10, 20, 30, 40],
            line: 0,
            space_before: false,
        }]
    }

    include!("../../tests/1_tests/win_overlay.text_recognition.tests.rs");
}
