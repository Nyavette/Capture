// 畫布與螢幕座標可互相還原
#[test]
fn coordinate_conversion_round_trips() {
    let canvas = Canvas {
        offset_x: 25.0,
        offset_y: -10.0,
        zoom: 2.5,
    };
    let screen = canvas.canvas_to_screen(12.0, 8.0);
    assert_eq!(canvas.screen_to_canvas(screen.0, screen.1), (12.0, 8.0));
}
