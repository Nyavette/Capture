// 取消筆畫保留先前操作
#[test]
fn brush_cancellation_keeps_previous_actions() {
    let mut session = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
    session.begin_selection(0, 0);
    session.finish_selection(90, 80);
    session.begin_brush(20, 20);
    session.finish_brush(20, 20);
    session.begin_brush(40, 40);
    session.extend_brush(50, 50);
    session.undo();
    session.finish_brush(60, 60);
    assert!(session.brush_stroke.is_none());
    assert_eq!(session.draw_actions.len(), 1);
}

// 輸出保留框外座標與未完成筆畫
#[test]
fn brush_export_keeps_offscreen_points_and_the_visible_unfinished_stroke() {
    let mut session = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
    session.begin_selection(10, 20);
    session.finish_selection(90, 80);
    session.begin_brush(15, 30);
    session.extend_brush(5, 35);
    session.finish_brush(25, 40);
    session.begin_brush(30, 40);
    session.extend_brush(100, 90);
    let plan = session.edit_plan(200, 200);
    let [DrawAction::Brush(first), DrawAction::Brush(second)] = plan.actions.as_slice() else {
        panic!("輸出應包含完成與進行中的筆畫");
    };
    assert_eq!(first.points, [(15, 30), (5, 35), (25, 40)]);
    assert_eq!(second.points, [(30, 40), (100, 90)]);
}

// 點選上次框選區域可重用
#[test]
fn click_inside_last_selection_reuses_it() {
    let new = || {
        let mut s = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
        s.last_selection = Some([600, 600, 800, 800]);
        s
    };
    let click = |s: &mut OverlaySession, down: (i32, i32), up: (i32, i32)| {
        s.begin_selection(down.0, down.1);
        assert!(s.ghost().is_none(), "框選期間不顯示上次的框");
        s.finish_selection(up.0, up.1);
        s.has_selection
    };

    // 在框裡點一下：同位置同大小。
    let mut s = new();
    assert!(s.ghost().is_some());
    assert!(click(&mut s, (700, 700), (701, 700)));
    let r = sel_rect(&s);
    assert_eq!((r.left, r.top, r.right, r.bottom), (600, 600, 800, 800));
    assert!(s.ghost().is_none());

    // 在框外點一下：沒有選取，框還在。
    let mut s = new();
    assert!(!click(&mut s, (100, 100), (100, 100)));
    assert!(!s.has_selection && s.ghost().is_some());

    // 從框裡開始拉框：照常框選。
    let mut s = new();
    assert!(click(&mut s, (650, 650), (750, 720)));
    let r = sel_rect(&s);
    assert_eq!((r.left, r.top, r.right, r.bottom), (650, 650, 750, 720));
}

// 點選重疊物件可向下輪選
#[test]
fn click_picks_the_top_object_and_clicking_again_cycles_below() {
    let mut s = picking_session();
    assert!(s.update_hover(101, 140));
    assert_eq!(s.hovered(), Some(1));
    click(&mut s, 101, 140);
    assert_eq!(s.picked(), Some(1));
    assert!(s.hovered().is_none());
    // 同一點再點：換成下面那個，再點又回來。
    click(&mut s, 101, 140);
    assert_eq!(s.picked(), Some(0));
    click(&mut s, 101, 140);
    assert_eq!(s.picked(), Some(1));
    // 點別的物件直接換過去；點空白取消選取。
    click(&mut s, 301, 140);
    assert_eq!(s.picked(), Some(2));
    assert!(!s.pick_press(250, 300));
    assert!(s.picked().is_none());
    // 離開選擇模式後不再有選取。
    click(&mut s, 301, 140);
    s.tool_mode = ToolMode::Rect;
    assert!(s.picked().is_none());
}

// 物件移動和縮放可復原
#[test]
fn dragging_moves_or_resizes_the_picked_object_and_can_be_undone() {
    let mut s = picking_session();
    // 被蓋在下面的物件：先點兩下選到它，再拖曳時移動的是它。
    click(&mut s, 101, 140);
    click(&mut s, 101, 140);
    assert_eq!(s.picked(), Some(0));
    assert!(s.pick_press(101, 120));
    assert!(!s.pick_drag(101, 120));
    assert!(s.lift.is_none());
    assert!(s.pick_drag(121, 130));
    assert_eq!(s.lift, Some(0));
    assert_eq!(s.base_len(), 0);
    s.pick_release(121, 130);
    assert!(s.lift.is_none());
    assert!(s.draw_actions[0] == shape(120, 110, 100, 80));
    assert!(s.draw_actions[1] == shape(100, 100, 100, 80));
    assert_eq!(s.picked(), Some(0));

    // 拉右下角的控制點放大。
    assert!(
        s.pick_target(223, 193)
            == super::PickTarget::Handle(super::Handle::Edge(super::ResizeEdge::BottomRight))
    );
    assert!(s.pick_press(223, 193));
    s.pick_drag(253, 213);
    s.pick_release(253, 213);
    assert!(s.draw_actions[0] == shape(120, 110, 130, 100));

    // 拖曳途中取消：回到拖曳前。
    assert!(s.pick_press(121, 150));
    s.pick_drag(300, 300);
    assert!(s.cancel_object_drag());
    assert!(s.draw_actions[0] == shape(120, 110, 130, 100));

    // 復原兩步回到最初，重做一步回到「移動後」。
    s.undo();
    assert!(s.draw_actions[0] == shape(120, 110, 100, 80));
    s.undo();
    assert!(s.draw_actions[0] == shape(100, 100, 100, 80));
    assert_eq!(s.picked(), Some(0));
    s.redo();
    assert!(s.draw_actions[0] == shape(120, 110, 100, 80));
    // 新的修改會清掉可重做的步驟。
    assert!(s.nudge_picked(1, 0));
    assert!(!s.can_redo());
}

// 最大化和全螢幕下仍可手動框選
#[test]
fn maximized_and_fullscreen_block_only_window_selection() {
    for (bounds, maximized) in [([0, 0, 1000, 960], true), ([0, 0, 1000, 1000], false)] {
        let mut s = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
        s.windows = [
            ([10, 10, 80, 80], false),
            (bounds, maximized),
            ([100, 100, 800, 800], false),
        ]
        .into_iter()
        .map_while(|(rect, zoomed)| WindowTarget::from_clipped(rect, (1000, 1000), || zoomed))
        .collect();
        assert_eq!(s.windows.len(), if maximized { 3 } else { 1 });
        s.track_pointer(40, 40);
        assert_eq!(s.selection_preview, Some([10, 10, 80, 80]));
        s.track_pointer(200, 200);
        assert_eq!(s.selection_preview, None);
        s.begin_selection(200, 200);
        s.finish_selection(200, 200);
        assert!(!s.has_selection);
        s.last_selection = Some([150, 150, 300, 300]);
        s.track_pointer(200, 200);
        assert_eq!(s.selection_preview, s.last_selection);
        s.begin_selection(400, 400);
        s.finish_selection(600, 650);
        assert!(s.has_selection);
        assert_eq!((s.sel_start, s.sel_end), ((400, 400), (600, 650)));
    }
}

// 移動釘圖時框選與標註同步
#[test]
fn moving_pin_shifts_selection_and_annotations_within_screen() {
    use crate::edit::BrushStroke;
    let mut s = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
    s.begin_selection(100, 100);
    s.finish_selection(200, 150);
    s.draw_actions.push(DrawAction::Brush(BrushStroke {
        points: vec![(110, 110)],
        color: 0,
        thickness: 3,
    }));
    s.begin_drag(120, 120);
    assert_eq!(
        s.move_pin_to(130, 125, 1000, 1000),
        Some(((100, 100), 10, 5))
    );
    let r = sel_rect(&s);
    assert_eq!((r.left, r.top, r.right, r.bottom), (110, 105, 210, 155));
    assert!(matches!(&s.draw_actions[0], DrawAction::Brush(b) if b.points[0] == (120, 115)));
    // clamped to screen
    s.move_pin_to(-500, -500, 1000, 1000);
    let r = sel_rect(&s);
    assert_eq!((r.left, r.top), (0, 0));
    assert_eq!(s.pin_offset, (-100, -100));
    s.translate_pin(100, 100);
    assert_eq!(s.pin_offset, (0, 0));
}

// 拖曳前優先選取上次區域
#[test]
fn previous_area_takes_priority_over_window_until_drag() {
    let mut s = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
    s.windows = vec![WindowTarget {
        bounds: [0, 0, 900, 900],
        selectable: true,
    }];
    s.last_selection = Some([100, 100, 400, 400]);
    s.track_pointer(400, 200);
    assert_eq!(s.selection_preview, Some(s.windows[0].bounds));
    assert_eq!(s.ghost(), s.last_selection);
    s.track_pointer(100, 100);
    assert_eq!(s.selection_preview, s.last_selection);
    assert_eq!(s.ghost(), None);
    s.begin_selection(150, 150);
    s.finish_selection(150, 150);
    assert!(s.has_selection);
    assert_eq!((s.sel_start, s.sel_end), ((100, 100), (400, 400)));
    s.has_selection = false;
    s.begin_selection(400, 200);
    s.finish_selection(400, 200);
    assert!(s.has_selection);
    assert_eq!((s.sel_start, s.sel_end), ((0, 0), (900, 900)));
    s.has_selection = false;
    s.begin_selection(150, 150);
    s.finish_selection(220, 250);
    assert!(s.has_selection);
    assert_eq!((s.sel_start, s.sel_end), ((150, 150), (220, 250)));
}

// 反向拖曳仍有正確邊界
#[test]
fn selection_rect_normalizes_reverse_drag() {
    let mut session = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
    session.sel_start = (90, 70);
    session.sel_end = (10, 20);

    let rect = sel_rect(&session);

    assert_eq!(
        (rect.left, rect.top, rect.right, rect.bottom),
        (10, 20, 90, 70)
    );
}

// 過短標註只預覽不保存
#[test]
fn small_drags_are_previewed_but_not_kept() {
    let mut session = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
    session.begin_selection(0, 0);
    session.finish_selection(90, 80);
    session.mosaic_drawing = true;
    session.mosaic_start = (10, 10);
    session.mosaic_end = (12, 30);
    assert!(session.pending_action().is_some());
    session.finish_pending_action();
    assert!(session.draw_actions.is_empty());
    assert!(!session.mosaic_drawing);

    session.shape_drawing = true;
    session.shape_draw_tool = ToolMode::Arrow;
    session.shape_start = (10, 10);
    session.shape_end = (10, 13);
    session.finish_pending_action();
    assert!(matches!(
        session.draw_actions.as_slice(),
        [DrawAction::Arrow(_)]
    ));
    assert!(!session.shape_drawing);
}

// 樣式選單切換工具與收合
#[test]
fn style_menu_switches_tools_and_only_toggles_the_same_tool_closed() {
    let mut session = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
    session.toggle_style_menu(ToolMode::Rect);
    assert!(session.style_menu == Some(StyleMenu::Shape));

    session.toggle_style_menu(ToolMode::Ellipse);
    assert!(session.style_menu == Some(StyleMenu::Shape));
    assert!(session.tool_mode == ToolMode::Ellipse);

    session.toggle_style_menu(ToolMode::Ellipse);
    assert!(session.style_menu.is_none());
    assert!(session.tool_mode == ToolMode::Ellipse);

    session.toggle_style_menu(ToolMode::Highlighter);
    assert!(session.style_menu == Some(StyleMenu::Shape));
    assert_eq!(session.highlight_alpha, 115);

    session.toggle_style_menu(ToolMode::Arrow);
    assert!(session.style_menu == Some(StyleMenu::Arrow));
    session.toggle_style_menu(ToolMode::Mosaic);
    assert!(session.style_menu == Some(StyleMenu::Mosaic));
}
