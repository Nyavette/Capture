// 讀圖失敗不開啟框選畫面
#[test]
fn failed_pixel_fill_returns_before_opening_overlay() {
    let result = run_overlay_with(2, 2, None, |sink| {
        assert_eq!(sink.size(), (2, 2));
        Err("像素讀取失敗".into())
    });
    assert_eq!(result.err().as_deref(), Some("像素讀取失敗"));
}

// 只對圖片輸出保留標註
#[test]
fn only_image_outputs_keep_annotation_data() {
    use super::shapes::DrawAction;
    use crate::edit::BrushStroke;

    for (action, expected_actions) in [
        (OverlayAction::Cancel, 0),
        (OverlayAction::ClosePin, 0),
        (OverlayAction::TextCopied(12), 0),
        (OverlayAction::Copy, 1),
        (OverlayAction::Save, 1),
        (OverlayAction::ClaudeSave, 1),
        (OverlayAction::Pin, 1),
        (OverlayAction::Board, 1),
    ] {
        let mut session = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
        session.begin_selection(10, 10);
        session.finish_selection(90, 90);
        session.draw_actions.push(DrawAction::Brush(BrushStroke {
            points: vec![(20, 20), (30, 30)],
            color: 0xFF,
            thickness: 3,
        }));
        session.action = Some(action);
        let result = finish_session(&mut session, 100, 100);
        assert_eq!(result.edit.actions.len(), expected_actions);
        assert_eq!(result.edit.selection.is_some(), expected_actions != 0);
    }
}

// 預選區域限制在螢幕內
#[test]
fn preselect_is_clamped_to_screen() {
    assert_eq!(
        clamp_preselect((1, 1, i32::MAX, i32::MAX), 1920, 1080),
        Some((1, 1, 1920, 1080))
    );
    assert_eq!(clamp_preselect((0, 0, 100, 100), -1, 0), None);
    assert_eq!(
        clamp_preselect((10, 20, 100, 50), 1920, 1080),
        Some((10, 20, 110, 70))
    );
    assert_eq!(
        clamp_preselect((-10, 1050, 100, 50), 1920, 1080),
        Some((0, 1050, 90, 1080))
    );
    assert_eq!(clamp_preselect((2000, 20, 100, 50), 1920, 1080), None);
}
