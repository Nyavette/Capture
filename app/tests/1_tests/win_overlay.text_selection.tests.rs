// 取消選字只放開滑鼠一次
#[test]
fn cancelling_pointer_selection_releases_only_once() {
    let mut selection =
        TextSelection::new(vec![word("one", 0, 0), spaced("two", 0, 20)], false, false);

    assert!(selection.begin_pointer_selection(5, 5));
    assert!(selection.cancel_pointer_selection());
    assert!(!selection.cancel_pointer_selection());
    assert_eq!(selection.selected_text().as_deref(), Some("one"));
}

// 優先搜尋最近一行的文字
#[test]
fn nearest_word_limits_search_to_the_nearest_line() {
    let mut selection = TextSelection::new(
        vec![
            word("left", 0, 0),
            spaced("right", 0, 30),
            word("below", 1, 0),
        ],
        false,
        false,
    );

    assert!(selection.contains_word(5, 5));
    assert!(!selection.contains_word(20, 5));
    assert!(selection.begin_pointer_selection(5, 5));
    assert!(selection.update_pointer_selection(24, 5));
    assert_eq!(selection.selected_text().as_deref(), Some("left right"));
    assert!(selection.finish_pointer_selection(5, 25));
    assert_eq!(
        selection.selected_text().as_deref(),
        Some("left right\nbelow")
    );
}

// 點空白處清除選字
#[test]
fn pointer_down_on_empty_space_clears_without_capture() {
    let mut selection = TextSelection::new(
        vec![word("left", 0, 0), spaced("right", 0, 30)],
        true,
        false,
    );

    assert!(!selection.begin_pointer_selection(20, 5));
    assert_eq!(selection.selected_text(), None);
    assert_eq!(selection.feedback(), None);
}

// 辨識後預設全選
#[test]
fn recognition_selects_all_words_by_default() {
    let selection = TextSelection::new(
        vec![word("one", 0, 0), spaced("two", 0, 20), word("three", 1, 0)],
        false,
        false,
    );

    assert_eq!(selection.selected_words().map(|words| words.len()), Some(3));
    assert_eq!(selection.selected_text().as_deref(), Some("one two\nthree"));
}

// 反向選字仍按閱讀順序排列
#[test]
fn reverse_selection_uses_reading_order() {
    let mut selection = TextSelection::new(
        vec![
            word("one", 0, 0),
            spaced("two", 0, 20),
            spaced("three", 0, 40),
        ],
        false,
        false,
    );
    assert!(selection.begin_pointer_selection(45, 5));
    assert!(selection.update_pointer_selection(5, 5));

    assert_eq!(selection.selected_text().as_deref(), Some("one two three"));
}
