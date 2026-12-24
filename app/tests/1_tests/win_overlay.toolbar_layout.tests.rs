// 選單留在畫面內且透明度不越界
#[test]
fn menus_stay_inside_screen_and_alpha_track_clamps() {
    let input = LayoutInput {
        screen_width: 800,
        screen_height: 600,
        toolbar_position: Some((10, 5)),
        pin_edit: false,
        anchor: None,
    };
    let selection = RECT {
        left: 10,
        top: 5,
        right: 500,
        bottom: 300,
    };

    let mosaic = style_menu_rects(input, &selection);
    let arrow = arrow_style_menu_rects(input, &selection);
    let shape = shape_style_menu_rects(input, &selection, ToolMode::Highlighter);

    for panel in [mosaic.panel_r, arrow.panel_r, shape.panel_r] {
        assert!(panel.left >= 0 && panel.top >= 0);
        assert!(panel.right <= input.screen_width);
        assert!(panel.bottom <= input.screen_height);
    }
    assert_eq!(
        alpha_from_slider_x(&shape.alpha_track_r, shape.alpha_track_r.left - 100,),
        ALPHA_MIN
    );
    assert_eq!(
        alpha_from_slider_x(&shape.alpha_track_r, shape.alpha_track_r.right + 100,),
        ALPHA_MAX
    );
}

// 物件選單靠近物件並可刪除
#[test]
fn object_menus_sit_next_to_the_object_and_offer_delete() {
    let sel = RECT {
        left: 100,
        top: 100,
        right: 1500,
        bottom: 900,
    };
    let base = LayoutInput {
        screen_width: 1920,
        screen_height: 1080,
        toolbar_position: None,
        pin_edit: false,
        anchor: None,
    };
    let object = RECT {
        left: 600,
        top: 500,
        right: 800,
        bottom: 600,
    };
    let picked = LayoutInput {
        anchor: Some(object),
        ..base
    };
    let inside = |outer: &RECT, r: &RECT| {
        r.left >= outer.left
            && r.right <= outer.right
            && r.top >= outer.top
            && r.bottom <= outer.bottom
            && r.bottom > r.top
    };

    // 一般選單沒有刪除鍵；物件選單在物件正上方、水平置中，刪除鍵在面板內最下面。
    let plain = shape_style_menu_rects(base, &sel, ToolMode::Rect);
    assert_eq!(plain.delete_r.bottom, plain.delete_r.top);
    let shape = shape_style_menu_rects(picked, &sel, ToolMode::Rect);
    assert!(shape.panel_r.bottom <= object.top);
    assert_eq!((shape.panel_r.left + shape.panel_r.right) / 2, 700);
    assert!(inside(&shape.panel_r, &shape.delete_r));
    assert!(shape.delete_r.top >= shape.thick_rs[0].bottom);
    let alpha = shape_style_menu_rects(picked, &sel, ToolMode::Highlighter);
    assert!(alpha.delete_r.top >= alpha.alpha_hit_r.bottom);
    let arrow = arrow_style_menu_rects(picked, &sel);
    assert!(arrow.panel_r.bottom <= object.top && inside(&arrow.panel_r, &arrow.delete_r));
    assert!(arrow.delete_r.top >= arrow.line_r.bottom);
    let mosaic = style_menu_rects(picked, &sel);
    assert!(mosaic.panel_r.bottom <= object.top && inside(&mosaic.panel_r, &mosaic.delete_r));
    assert!(mosaic.delete_r.top >= mosaic.blur_r.bottom);

    // 物件移動，選單跟著走；物件貼著畫面頂端時改放物件下方。
    let moved = RECT {
        left: 900,
        top: 700,
        right: 1100,
        bottom: 800,
    };
    let follow = shape_style_menu_rects(
        LayoutInput {
            anchor: Some(moved),
            ..base
        },
        &sel,
        ToolMode::Rect,
    );
    assert_eq!(follow.panel_r.left - shape.panel_r.left, 300);
    assert_eq!(follow.panel_r.top - shape.panel_r.top, 200);
    let high = RECT {
        left: 600,
        top: 20,
        right: 800,
        bottom: 120,
    };
    let under = shape_style_menu_rects(
        LayoutInput {
            anchor: Some(high),
            ..base
        },
        &sel,
        ToolMode::Rect,
    );
    assert!(under.panel_r.top >= high.bottom);
}

// 釘圖編輯時完成按鈕靠近取消
#[test]
fn pin_edit_moves_done_button_next_to_cancel() {
    let sel = RECT {
        left: 100,
        top: 100,
        right: 500,
        bottom: 300,
    };
    let base = LayoutInput {
        screen_width: 1920,
        screen_height: 1080,
        toolbar_position: Some((0, 0)),
        pin_edit: false,
        anchor: None,
    };
    let edit = LayoutInput {
        pin_edit: true,
        ..base
    };
    let a = toolbar_rects(base, &sel);
    let b = toolbar_rects(edit, &sel);
    assert_eq!(b.pin_r.left, a.copy_r.left);
    assert_eq!(b.copy_r.left, a.ocr_r.left);
    assert_eq!(b.board_r.left, a.pin_r.left);
    assert_eq!(b.cancel_r.right, a.cancel_r.right);
}

// 下方放不下時工具列移到上方
#[test]
fn toolbar_flips_above_and_stays_inside_screen() {
    let input = LayoutInput {
        screen_width: 1920,
        screen_height: 1080,
        toolbar_position: None,
        pin_edit: false,
        anchor: None,
    };
    let selection = RECT {
        left: 1700,
        top: 1000,
        right: 1910,
        bottom: 1070,
    };

    let buttons = toolbar_rects(input, &selection);

    assert!(buttons.grip_r.top < selection.top);
    assert!(buttons.grip_r.left >= 0);
    assert!(buttons.cancel_r.right <= input.screen_width);
    assert_eq!(buttons.grip_r.bottom - buttons.grip_r.top, BTN_H);
}

// 工具列保留指定位置與寬度
#[test]
fn toolbar_honors_user_position_and_keeps_full_width() {
    let input = LayoutInput {
        screen_width: 1920,
        screen_height: 1080,
        toolbar_position: Some((123, 456)),
        pin_edit: false,
        anchor: None,
    };
    let selection = RECT {
        left: 0,
        top: 0,
        right: 100,
        bottom: 100,
    };

    let buttons = toolbar_rects(input, &selection);

    assert_eq!((buttons.grip_r.left, buttons.grip_r.top), (123, 456));
    assert_eq!(buttons.cancel_r.right - buttons.grip_r.left, TB_TOTAL_W);
}
