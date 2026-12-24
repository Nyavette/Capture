// 文字和圖片紀錄存取一致
#[test]
fn history_round_trips_through_json() {
    let mut h = History::new();
    h.add(
        1,
        text("x"),
        Meta {
            source: "Chrome".into(),
            time: 42,
        },
    );
    h.add(
        2,
        Content::Image {
            width: 10,
            height: 20,
        },
        m(),
    );
    let json = serde_json::to_string(&h).unwrap();
    let back: History = serde_json::from_str(&json).unwrap();
    assert_eq!(back.entries, h.entries);
    assert_eq!(back.next_id, h.next_id);
}

// 相同文字移到最上方且不重複
#[test]
fn same_text_moves_to_top_instead_of_duplicating() {
    let mut h = History::new();
    h.add(hash_bytes(b"a"), text("a"), m());
    let id = h.entries[0].id;
    h.add(hash_bytes(b"b"), text("b"), m());
    assert!(h.add(hash_bytes(b"a"), text("a"), m()).is_empty());
    assert_eq!(h.entries.len(), 2);
    assert_eq!(h.entries[0].id, id);
    assert_eq!(h.entries[0].content, text("a"));
}

// 搜尋忽略大小寫並依類型篩選
#[test]
fn search_is_case_insensitive_and_skips_images() {
    let mut h = History::new();
    h.add(1, text("Hello World"), m());
    let a = h.entries[0].id;
    h.add(
        2,
        Content::Image {
            width: 3,
            height: 4,
        },
        m(),
    );
    h.add(4, text("https://example.com"), m());
    h.add(3, text("剪貼簿 工具"), m());
    assert_eq!(h.search("world hello", Filter::All), vec![a]);
    assert_eq!(h.search("貼簿", Filter::All).len(), 1);
    assert_eq!(h.search("", Filter::All).len(), 4);
    assert!(h.search("zzz", Filter::All).is_empty());
    assert_eq!(h.search("", Filter::Image).len(), 1);
    assert_eq!(h.search("", Filter::Link).len(), 1);
    assert_eq!(h.search("", Filter::Text).len(), 2);
    assert!(h.search("hello", Filter::Link).is_empty());
}
