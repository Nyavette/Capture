// 調整箭頭端點與筆畫比例
#[test]
fn arrow_ends_and_brush_scaling() {
    let arrow = line((10, 10), (90, 50));
    assert!(arrow.handle_at(91, 51) == Some(Handle::End));
    assert!(arrow.resized(Handle::End, 5, -5) == line((10, 10), (95, 45)));
    assert!(arrow.resized(Handle::Start, 5, -5) == line((15, 5), (90, 50)));

    let stroke = DrawAction::Brush(BrushStroke {
        points: vec![(0, 0), (50, 20), (100, 40)],
        color: 0,
        thickness: 3,
    });
    let doubled = stroke.resized(Handle::Edge(ResizeEdge::BottomRight), 100, 40);
    let DrawAction::Brush(doubled) = doubled else {
        panic!()
    };
    assert_eq!(doubled.points, [(0, 0), (100, 40), (200, 80)]);

    // 單點或水平直線：不提供無法作用的控制點。
    let dot = DrawAction::Brush(BrushStroke {
        points: vec![(5, 5)],
        color: 0,
        thickness: 3,
    });
    assert!(dot.handle_points().is_empty());
    let flat = DrawAction::Brush(BrushStroke {
        points: vec![(0, 5), (40, 5)],
        color: 0,
        thickness: 3,
    });
    assert_eq!(flat.handle_points().len(), 2);
}

// 沿整條筆畫都能選取
#[test]
fn brush_is_picked_along_its_whole_path() {
    let stroke = DrawAction::Brush(BrushStroke {
        points: vec![(10, 10), (60, 10), (60, 60)],
        color: 0,
        thickness: 3,
    });
    assert_eq!(stroke.distance(35, 10), 0.0);
    assert_eq!(stroke.distance(60, 40), 0.0);
    assert!(stroke.distance(30, 40) > 6.0);
}

// 依可見輪廓判斷距離
#[test]
fn distance_is_measured_to_the_visible_line() {
    let frame = rect(100, 100, 200, 100);
    assert_eq!(frame.distance(101, 150), 0.0);
    assert_eq!(frame.distance(298, 150), 0.0);
    assert!(frame.distance(200, 150) > 6.0);
    assert!(frame.distance(95, 150) <= 6.0);
    assert!(frame.distance(80, 150) > 6.0);

    let ellipse = DrawAction::Shape(ShapeItem {
        kind: ShapeKind::Ellipse,
        rect: [100, 100, 200, 100],
        color: 0,
        thickness: 3,
    });
    assert!(ellipse.distance(100, 150) <= 1.0);
    assert!(ellipse.distance(200, 100) <= 1.0);
    assert!(ellipse.distance(200, 150) > 6.0);
    assert!(ellipse.distance(102, 102) > 6.0);
}

// 縮放矩形不翻轉
#[test]
fn handles_resize_boxes_without_flipping() {
    let frame = rect(100, 100, 200, 100);
    assert!(frame.handle_at(97, 97) == Some(Handle::Edge(ResizeEdge::TopLeft)));
    assert!(frame.handle_at(303, 150) == Some(Handle::Edge(ResizeEdge::Right)));
    assert!(frame.handle_at(200, 150).is_none());

    let wider = frame.resized(Handle::Edge(ResizeEdge::Right), 50, 30);
    assert!(wider == rect(100, 100, 250, 100));
    let corner = frame.resized(Handle::Edge(ResizeEdge::TopLeft), 20, -10);
    assert!(corner == rect(120, 90, 180, 110));
    // 拉過頭不會翻面，停在最小邊長。
    let squeezed = frame.resized(Handle::Edge(ResizeEdge::Left), 500, 0);
    assert!(squeezed == rect(297, 100, 3, 100));
}

// 優先選最近線條，同距離選上層
#[test]
fn nearest_line_wins_and_ties_go_to_the_one_on_top() {
    // 兩個相鄰的框：游標在縫隙中偏左，選左邊。
    let actions = [rect(100, 100, 100, 100), rect(208, 100, 100, 100)];
    assert_eq!(pick_candidates(&actions, 203, 150), [0]);
    assert!(pick_candidates(&actions, 204, 150).is_empty());
    assert_eq!(pick_candidates(&actions, 205, 150), [1]);
    // 兩個外框重疊的地方：離線條近的排前面。
    let touching = [rect(100, 100, 100, 100), rect(204, 100, 100, 100)];
    assert_eq!(pick_candidates(&touching, 202, 150), [1, 0]);
    // 外框內任何位置都點得到（與選取後顯示的外框一致），框外才是空白。
    assert_eq!(pick_candidates(&actions, 150, 150), [0]);
    assert_eq!(pick_candidates(&actions, 97, 97), [0]);
    assert!(pick_candidates(&actions, 150, 96).is_empty());
    assert!(pick_candidates(&actions, 150, 250).is_empty());
    // 大框裡的小框：點小框裡面選小框（它的線比較近），點大框其餘地方選大框。
    let nested = [rect(0, 0, 400, 300), rect(150, 100, 60, 40)];
    assert_eq!(pick_candidates(&nested, 180, 120), [1, 0]);
    assert_eq!(pick_candidates(&nested, 330, 220), [0]);
    // 筆畫、箭頭與直線：整個外框內都算，不必點在線上；框外才是空白。
    let stroke = [DrawAction::Brush(BrushStroke {
        points: vec![(10, 10), (60, 10), (60, 60)],
        color: 0,
        thickness: 3,
    })];
    assert_eq!(pick_candidates(&stroke, 30, 40), [0]);
    let diagonal = [line((200, 200), (300, 300))];
    assert_eq!(pick_candidates(&diagonal, 280, 220), [0]);
    assert_eq!(pick_candidates(&diagonal, 196, 304), [0]);
    assert!(pick_candidates(&diagonal, 190, 250).is_empty());
    assert!(pick_candidates(&diagonal, 250, 310).is_empty());

    // 兩條線交叉：交點上一樣近，後畫的在前。
    let crossed = [line((0, 0), (100, 100)), line((0, 100), (100, 0))];
    assert_eq!(pick_candidates(&crossed, 50, 50), [1, 0]);
    assert_eq!(pick_candidates(&crossed, 20, 20), [0, 1]);

    // 馬賽克蓋在線條上：線條附近仍先選線條，其他地方選馬賽克。
    let covered = [
        line((0, 50), (100, 50)),
        DrawAction::Mosaic([0, 0, 100, 100], MosaicStyle::Pixelate),
    ];
    assert_eq!(pick_candidates(&covered, 50, 52), [0, 1]);
    assert_eq!(pick_candidates(&covered, 50, 80), [1]);
}
