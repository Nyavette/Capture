// 反向拖選與放開滑鼠
#[test]
fn pointer_gesture_owns_reverse_drag_and_release() {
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
    assert_eq!(selection.selected_text().as_deref(), Some("three"));

    assert!(selection.update_pointer_selection(5, 5));
    assert_eq!(selection.selected_text().as_deref(), Some("one two three"));

    assert!(selection.finish_pointer_selection(25, 5));
    assert_eq!(selection.selected_text().as_deref(), Some("two three"));
    assert!(!selection.finish_pointer_selection(25, 5));
}

// 保留換行與中英文間距
#[test]
fn selected_text_preserves_lines_and_cjk_spacing() {
    let selection = TextSelection::new(
        vec![
            word("這", 0, 0),
            word("是", 0, 12),
            word("Capture", 0, 24),
            spaced("OCR", 0, 40),
            word("下一行", 1, 0),
        ],
        false,
        false,
    );
    assert_eq!(
        selection.selected_text().as_deref(),
        Some("這是Capture OCR\n下一行")
    );
}
