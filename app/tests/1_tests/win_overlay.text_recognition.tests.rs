// 開始辨識後正確接收文字
#[test]
fn begin_hides_request_protocol_and_normalizes_success() {
    let mut recognition = TextRecognition::new();
    recognition.begin_with(request(), |job| {
        assert_eq!(job.origin, (10, 20));
        job.reply
            .send(Ok(OcrOutput {
                words: vec![RecognizedWord {
                    text: "Capture".into(),
                    rect: [10, 20, 30, 40],
                    line: 0,
                    space_before: false,
                }],
                can_open_language_settings: false,
                offer_download: false,
            }))
            .unwrap();
        Ok(())
    });

    assert!(recognition.active());
    assert!(recognition.complete());
    assert_eq!(recognition.selected_text().as_deref(), Some("Capture"));
}

// 沒認出字時仍可提示下載
#[test]
fn download_hint_also_shows_when_nothing_recognized() {
    let recognition = finish_with(true, Vec::new());
    assert!(recognition.offers_download());
    assert!(!finish_with(false, Vec::new()).offers_download());
}

// 未安裝時才提示下載
#[test]
fn download_hint_shows_only_when_not_installed() {
    let not_installed = finish_with(true, one_word());
    assert!(not_installed.offers_download());
    let hint = not_installed.selection().unwrap().feedback().unwrap();
    assert!(hint.starts_with("按 D 下載高精度識別"), "{hint}");

    let installed = finish_with(false, one_word());
    assert!(!installed.offers_download());
    assert_eq!(installed.selection().unwrap().feedback(), None);
}

// 空結果仍能開啟語言設定
#[test]
fn empty_result_preserves_language_settings_action() {
    let mut recognition = TextRecognition::new();
    recognition.begin_with(request(), |job| {
        job.reply
            .send(Ok(OcrOutput {
                words: Vec::new(),
                can_open_language_settings: true,
                offer_download: false,
            }))
            .unwrap();
        Ok(())
    });

    assert!(recognition.complete());
    assert!(recognition.can_open_language_settings());
    assert!(matches!(
        recognition.mode(),
        TextMode::Error { message, .. }
            if message == "沒有識別到文字"
    ));
}

// 視窗關閉後停止通知
#[test]
fn invalidating_window_retires_notification_token() {
    let mut recognition = TextRecognition::new();
    let mut token = None;
    recognition.begin_with(request(), |job| {
        token = Some(job.window_alive);
        Ok(())
    });

    recognition.invalidate_window();

    assert!(token.as_ref().and_then(std::sync::Weak::upgrade).is_none());
}

// 離開辨識後忽略遲到結果
#[test]
fn leave_invalidates_pending_notification_and_late_result() {
    let mut recognition = TextRecognition::new();
    let mut reply = None;
    let mut window_alive = None;
    recognition.begin_with(request(), |job| {
        reply = Some(job.reply);
        window_alive = Some(job.window_alive);
        Ok(())
    });

    recognition.leave();

    assert!(!recognition.active());
    assert!(matches!(recognition.mode(), TextMode::Inactive));
    assert!(window_alive.unwrap().upgrade().is_none());
    assert!(reply
        .unwrap()
        .send(Err(OcrFailure {
            message: "late".into(),
            can_open_language_settings: false,
        }))
        .is_err());
    assert!(!recognition.complete());
}

// 新辨識不受舊回覆影響
#[test]
fn replacing_pending_request_isolates_old_reply() {
    let mut recognition = TextRecognition::new();
    let mut old_reply = None;
    recognition.begin_with(request(), |job| {
        old_reply = Some(job.reply);
        Ok(())
    });
    recognition.begin_with(request(), |job| {
        assert!(old_reply
            .take()
            .unwrap()
            .send(Err(OcrFailure {
                message: "舊請求失敗".into(),
                can_open_language_settings: false,
            }))
            .is_err());
        job.reply
            .send(Ok(OcrOutput {
                words: vec![RecognizedWord {
                    text: "新結果".into(),
                    rect: [10, 20, 30, 40],
                    line: 0,
                    space_before: false,
                }],
                can_open_language_settings: false,
                offer_download: false,
            }))
            .unwrap();
        Ok(())
    });

    assert!(recognition.complete());
    assert_eq!(recognition.selected_text().as_deref(), Some("新結果"));
    assert!(!recognition.complete());
}

// 下載開始後顯示進度提示
#[test]
fn starting_download_replaces_hint_with_progress_notice() {
    let mut recognition = finish_with(true, one_word());
    recognition.report_download_started();
    assert!(!recognition.offers_download());
    assert_eq!(
        recognition.selection().unwrap().feedback(),
        Some(DOWNLOAD_STARTED)
    );

    let mut empty = finish_with(true, Vec::new());
    empty.report_download_started();
    assert!(!empty.offers_download());
    assert!(matches!(
        empty.mode(),
        TextMode::Error { message, .. } if message == DOWNLOAD_STARTED
    ));
}

// 無法送出辨識時顯示錯誤
#[test]
fn submission_failure_becomes_visible_error() {
    let mut recognition = TextRecognition::new();
    recognition.begin_with(request(), |_| Err("worker stopped".into()));

    assert!(matches!(
        recognition.mode(),
        TextMode::Error {
            message,
            can_open_language_settings: false,
            offer_download: false,
        } if message == "worker stopped"
    ));
}
