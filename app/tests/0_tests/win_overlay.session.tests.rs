// 完整筆畫含放開位置且可一次復原
#[test]
fn brush_records_one_action_including_the_release_position() {
    let mut session = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
    session.begin_selection(10, 20);
    session.finish_selection(90, 80);
    assert!(!session.begin_brush(5, 30));
    assert!(!session.begin_brush(90, 30));
    assert!(session.begin_brush(15, 30));
    session.extend_brush(15, 30);
    session.extend_brush(30, 40);
    session.finish_brush(45, 50);

    let [DrawAction::Brush(stroke)] = session.draw_actions.as_slice() else {
        panic!("應產生一筆完整筆畫");
    };
    assert_eq!(stroke.points, [(15, 30), (30, 40), (45, 50)]);
    assert_eq!(stroke.color, 0x3130D6);
    assert_eq!(stroke.thickness, 3);
    assert!(session.brush_stroke.is_none());
    session.undo();
    assert!(session.draw_actions.is_empty());
}

// 刪除、調序、改樣式各可復原
#[test]
fn delete_reorder_and_restyle_are_each_one_undo_step() {
    let mut s = picking_session();
    let original = s.draw_actions.clone();
    click(&mut s, 301, 140);
    assert_eq!(s.picked(), Some(2));

    // 往下兩層、到底後不能再往下；再往上一層。
    assert!(s.reorder_picked(false));
    assert!(s.reorder_picked(false));
    assert!(!s.reorder_picked(false));
    assert_eq!(s.picked(), Some(0));
    assert!(s.draw_actions[0] == original[2]);
    assert!(s.reorder_picked(true));
    assert_eq!(s.picked(), Some(1));

    // 開樣式選單：先顯示物件目前的樣式，選單貼著物件，改了就套到物件上。
    s.shape_color = 0x111111;
    assert!(s.menu_anchor().is_none());
    s.toggle_picked_menu();
    assert!(s.style_menu == Some(StyleMenu::Shape));
    assert!(s.menu_tool() == ToolMode::Rect);
    assert_eq!(s.menu_anchor(), Some(s.draw_actions[1].outline()));
    assert_eq!(s.shape_color, 0x3130D6);
    s.shape_color = 0x00FF00;
    s.shape_thickness = 5;
    s.apply_style_to_picked(true);
    assert!(
        matches!(&s.draw_actions[1], DrawAction::Shape(i) if i.color == 0x00FF00 && i.thickness == 5)
    );
    // 滑桿拖曳：中途多次變化只算一步，期間不接受復原、刪除、調順序、微調。
    s.begin_style_drag();
    assert_eq!(s.lift, Some(1));
    for color in [0x10, 0x20, 0x30] {
        s.shape_color = color;
        s.apply_style_to_picked(false);
    }
    let during = s.draw_actions.clone();
    s.undo();
    s.redo();
    assert!(!s.delete_picked() && !s.reorder_picked(false) && !s.nudge_picked(1, 1));
    assert!(s.draw_actions == during && !s.can_undo() && !s.can_redo());
    s.finish_style_drag();
    assert!(s.lift.is_none() && !s.alpha_dragging);
    s.undo();
    assert!(matches!(&s.draw_actions[1], DrawAction::Shape(i) if i.color == 0x00FF00));

    assert!(s.delete_picked());
    assert_eq!(s.draw_actions.len(), 2);
    assert!(s.picked().is_none());
    assert!(!s.delete_picked());

    // 一路復原回到最初的三個物件，再一路重做回到刪除後。
    for _ in 0..5 {
        s.undo();
    }
    assert!(s.draw_actions == original);
    for _ in 0..10 {
        s.redo();
    }
    assert_eq!(s.draw_actions.len(), 2);
    // 繼續復原到連物件都沒有。
    for _ in 0..10 {
        s.undo();
    }
    assert!(s.draw_actions.is_empty());
    assert!(!s.can_undo());
    // 重新框選會清掉所有紀錄。
    s.redo();
    assert_eq!(s.draw_actions.len(), 1);
    s.clear_actions();
    assert!(!s.can_undo() && !s.can_redo());
}

// 裁切選區後保留標註位置
#[test]
fn edit_plan_clips_selection_and_keeps_screen_coordinates() {
    let mut session = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
    session.begin_selection(-10, 5);
    session.finish_selection(50, 40);
    let mosaic = DrawAction::Mosaic([0, 10, 20, 10], MosaicStyle::GaussianBlur);
    session.draw_actions.push(mosaic.clone());

    let plan = session.edit_plan(100, 100);

    assert_eq!(plan.selection, Some((0, 5, 50, 35)));
    assert!(plan.actions == [mosaic]);
}

// 調整大小及移動框選區域
#[test]
fn resize_and_drag_preserve_selection_invariants() {
    let mut session = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
    session.begin_selection(10, 20);
    session.finish_selection(90, 70);

    session.begin_resize(super::ResizeEdge::Left);
    session.resize_to(200, 0, 8);
    let resized = sel_rect(&session);
    assert_eq!(resized.right - resized.left, 8);

    session.finish_resize();
    session.begin_drag(resized.left + 2, resized.top + 3);
    session.drag_to(42, 53);
    let moved = sel_rect(&session);
    assert_eq!((moved.left, moved.top), (40, 50));
    assert_eq!(
        (moved.right - moved.left, moved.bottom - moved.top),
        (8, 50)
    );
}

// 追蹤滑鼠並拒絕過小選區
#[test]
fn selection_lifecycle_tracks_pointer_and_rejects_tiny_rect() {
    let mut session = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);

    session.begin_selection(10, 20);
    session.track_pointer(12, 23);

    assert!(session.selecting);
    assert_eq!(session.sel_end, (12, 23));
    session.finish_selection(12, 23);
    assert!(!session.has_selection);

    session.begin_selection(90, 70);
    session.finish_selection(10, 20);
    assert!(session.has_selection);
    assert_eq!((session.cursor_x, session.cursor_y), (10, 20));
}

// 視窗預覽、點選和拖曳
#[test]
fn window_preview_click_and_drag() {
    let mut s = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
    s.windows = vec![
        WindowTarget {
            bounds: [500, 500, 900, 900],
            selectable: true,
        },
        WindowTarget {
            bounds: [400, 400, 950, 950],
            selectable: true,
        },
    ];
    s.track_pointer(900, 500);
    assert_eq!(s.selection_preview, Some(s.windows[1].bounds));
    s.track_pointer(950, 500);
    assert_eq!(s.selection_preview, None);
    s.track_pointer(500, 500);
    assert_eq!(s.selection_preview, Some(s.windows[0].bounds));
    assert!(!s.has_selection);
    s.begin_selection(500, 500);
    s.finish_selection(503, 500);
    assert!(s.has_selection);
    assert_eq!((s.sel_start, s.sel_end), ((500, 500), (900, 900)));
    s.track_pointer(450, 450);
    assert_eq!(s.selection_preview, None);
    s.has_selection = false;
    s.begin_selection(700, 700);
    s.track_pointer(696, 700);
    assert_eq!(s.selection_preview, None);
    s.track_pointer(700, 700);
    assert_eq!(s.selection_preview, None);
    s.finish_selection(600, 550);
    assert!(s.has_selection);
    assert_eq!((s.sel_start, s.sel_end), ((700, 700), (600, 550)));
}
