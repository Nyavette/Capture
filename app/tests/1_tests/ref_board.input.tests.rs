// 拖曳角落保持比例與固定點
#[test]
fn corner_resize_preserves_aspect_ratio_and_anchor() {
    let geometry = resized_geometry(HandlePos::TL, (20.0, 40.0), (120.0, 90.0), (200.0, 100.0));
    assert_eq!(
        geometry,
        ItemGeometry {
            x: 20.0,
            y: 40.0,
            width: 100.0,
            height: 50.0,
        }
    );
}

// 拖曳邊緣保留最小尺寸
#[test]
fn edge_resize_clamps_to_minimum_size() {
    let vertical = resized_geometry(HandlePos::T, (0.0, 95.0), (10.0, 100.0), (80.0, 40.0));
    assert_eq!(
        vertical,
        ItemGeometry {
            x: 10.0,
            y: 80.0,
            width: 80.0,
            height: 20.0,
        }
    );

    let horizontal = resized_geometry(HandlePos::R, (15.0, 0.0), (10.0, 30.0), (80.0, 40.0));
    assert_eq!(
        horizontal,
        ItemGeometry {
            x: 10.0,
            y: 30.0,
            width: 20.0,
            height: 40.0,
        }
    );
}
