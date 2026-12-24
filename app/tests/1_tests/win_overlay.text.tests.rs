// 每行選字合併成一塊亮色
#[test]
fn selected_words_are_merged_into_one_highlight_per_line() {
    let words = vec![
        word("one", [10, 20, 30, 40], 0),
        word("two", [40, 18, 70, 42], 0),
        word("three", [12, 50, 55, 70], 1),
    ];

    let rects = continuous_line_rects(&words);

    assert_eq!(rects.len(), 2);
    assert_eq!(
        [rects[0].left, rects[0].top, rects[0].right, rects[0].bottom],
        [10, 18, 70, 42]
    );
    assert_eq!(
        [rects[1].left, rects[1].top, rects[1].right, rects[1].bottom],
        [12, 50, 55, 70]
    );
}
