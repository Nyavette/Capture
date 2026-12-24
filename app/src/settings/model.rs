use crate::ocr::model_files::Status as OcrStatus;

pub(super) struct SettingsModel {
    pub recording: bool,
    pub autostart: bool,
    pub close_hover: bool,
    pub cache_msg: Option<String>,
    pub ocr_status: OcrStatus,
    /// 刪除要按兩次，避免誤刪後又得重新下載。
    pub ocr_confirm_delete: bool,
    pub ocr_msg: Option<String>,
}

/// 按下高精度識別按鈕後要做的事。
#[derive(Debug, PartialEq, Eq)]
pub(super) enum OcrCommand {
    None,
    Download,
    Remove,
}

impl SettingsModel {
    pub(super) fn new(autostart: bool, ocr_status: OcrStatus) -> Self {
        Self {
            recording: false,
            autostart,
            close_hover: false,
            cache_msg: None,
            ocr_status,
            ocr_confirm_delete: false,
            ocr_msg: None,
        }
    }

    /// 列右側按鈕的短文字。
    pub(super) fn ocr_button_label(&self, size_mb: u64) -> String {
        match self.ocr_status {
            OcrStatus::NotInstalled if self.ocr_msg.is_some() => {
                crate::language::tr("重試下載", "Retry download").into()
            }
            OcrStatus::NotInstalled => {
                crate::localized_format!("下載（約 {size_mb} MB）", "Download (~{size_mb} MB)")
            }
            OcrStatus::Downloading { percent } => {
                crate::localized_format!("下載中… {percent}%", "Downloading… {percent}%")
            }
            OcrStatus::Installed if self.ocr_confirm_delete => {
                crate::language::tr("再按一次確認刪除", "Confirm deletion").into()
            }
            OcrStatus::Installed => crate::language::tr("刪除", "Delete").into(),
        }
    }

    /// 列標題下方的狀態說明；有錯誤訊息時優先顯示。
    pub(super) fn ocr_description(&self) -> &str {
        if let Some(message) = &self.ocr_msg {
            let english = if self.ocr_status == OcrStatus::NotInstalled {
                "Download failed. Try again."
            } else {
                "Could not delete model."
            };
            return crate::language::tr(message, english);
        }
        match self.ocr_status {
            OcrStatus::NotInstalled => crate::language::tr(
                "未安裝 · 目前使用 Windows 內建辨識",
                "Not installed · Using Windows",
            ),
            OcrStatus::Downloading { .. } => {
                crate::language::tr("下載中，可以先關閉視窗", "You can close this window")
            }
            OcrStatus::Installed => "",
        }
    }

    pub(super) fn press_ocr_button(&mut self) -> OcrCommand {
        self.ocr_msg = None;
        match self.ocr_status {
            OcrStatus::NotInstalled => OcrCommand::Download,
            OcrStatus::Downloading { .. } => OcrCommand::None,
            OcrStatus::Installed if self.ocr_confirm_delete => {
                self.ocr_confirm_delete = false;
                OcrCommand::Remove
            }
            OcrStatus::Installed => {
                self.ocr_confirm_delete = true;
                OcrCommand::None
            }
        }
    }

    /// 狀態有變才回傳 true，讓畫面重畫。
    pub(super) fn update_ocr_status(&mut self, status: OcrStatus) -> bool {
        if status == self.ocr_status {
            return false;
        }
        if status == OcrStatus::NotInstalled
            && matches!(self.ocr_status, OcrStatus::Downloading { .. })
        {
            self.ocr_msg = crate::ocr::model_files::last_error().map(|_| {
                crate::language::tr("下載失敗，請重試", "Download failed. Try again.").into()
            });
        }
        self.ocr_status = status;
        true
    }

    pub(super) fn begin_recording(&mut self) {
        self.recording = true;
    }

    pub(super) fn stop_recording(&mut self) {
        self.recording = false;
    }

    pub(super) fn requested_autostart(&self) -> bool {
        !self.autostart
    }

    pub(super) fn finish_autostart_change(
        &mut self,
        requested: bool,
        result: Result<(), String>,
    ) -> Option<String> {
        match result {
            Ok(()) => {
                self.autostart = requested;
                self.cache_msg = Some(
                    if requested {
                        crate::language::tr("已啟用開機啟動", "Start at sign-in enabled")
                    } else {
                        crate::language::tr("已關閉開機啟動", "Start at sign-in disabled")
                    }
                    .into(),
                );
                None
            }
            Err(error) => {
                let short: String = error.chars().take(60).collect();
                let action = if requested {
                    crate::language::tr("啟用", "Enable")
                } else {
                    crate::language::tr("關閉", "Disable")
                };
                self.cache_msg = Some(crate::localized_format!(
                    "{action}失敗: {short}",
                    "{action} failed: {short}"
                ));
                Some(error)
            }
        }
    }

    pub(super) fn report_cache_cleared(&mut self, count: usize) {
        self.cache_msg = Some(crate::localized_format!(
            "已清除 {count} 個檔案",
            "Files cleared: {count}"
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::{OcrCommand, OcrStatus, SettingsModel};

    include!("../../tests/1_tests/settings.model.tests.rs");
}
