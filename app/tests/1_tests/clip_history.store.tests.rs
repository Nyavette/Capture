// 辨認連結與色碼
#[test]
fn links_and_colors_are_recognised() {
    assert!(is_link(" https://a.b/c "));
    assert!(is_link("www.example.com"));
    assert!(!is_link("see https://a.b"));
    assert_eq!(parse_color("#F06060"), Some((0xF0, 0x60, 0x60)));
    assert_eq!(parse_color("#fff"), Some((255, 255, 255)));
    assert_eq!(parse_color("#12345678"), Some((0x12, 0x34, 0x56)));
    assert_eq!(parse_color("#12345"), None);
    assert_eq!(parse_color("F06060"), None);
}

// 讀取缺少來源的舊紀錄
#[test]
fn old_history_without_source_still_loads() {
    let json = r#"{"entries":[{"id":1,"hash":5,"kind":"text","text":"hi"}],"next_id":2}"#;
    let h: History = serde_json::from_str(json).unwrap();
    assert_eq!(h.entries[0].source, "");
    assert_eq!(h.entries[0].time, 0);
}

// 超過上限先移除最舊紀錄
#[test]
fn oldest_entries_are_dropped_over_limit() {
    let mut h = History::new();
    for i in 0..MAX_ENTRIES + 2 {
        let s = i.to_string();
        h.add(hash_bytes(s.as_bytes()), text(&s), m());
    }
    assert_eq!(h.entries.len(), MAX_ENTRIES);
    let s = (MAX_ENTRIES + 2).to_string();
    let removed = h.add(hash_bytes(s.as_bytes()), text(&s), m());
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0].content, text("2"));
}

// 預覽整理空白並截短
#[test]
fn preview_collapses_whitespace_and_truncates() {
    assert_eq!(preview_text("\n  a   b \nc", 10), "a b c");
    assert_eq!(preview_text("abcdef", 3), "abc…");
}

// 重複複製更新時間與來源
#[test]
fn recopy_updates_time_and_source() {
    let mut h = History::new();
    h.add(
        1,
        text("a"),
        Meta {
            source: "A".into(),
            time: 1,
        },
    );
    h.add(2, text("b"), m());
    h.add(
        1,
        text("a"),
        Meta {
            source: "B".into(),
            time: 9,
        },
    );
    assert_eq!(h.entries[0].source, "B");
    assert_eq!(h.entries[0].time, 9);
}

// 顯示今天、昨天與跨年日期
#[test]
fn time_labels() {
    let today = (2026, 12, 8);
    let yesterday = (2026, 12, 7);
    assert_eq!(time_label((2026, 12, 8, 9, 5), today, yesterday), "09:05");
    assert_eq!(time_label((2026, 12, 7, 23, 0), today, yesterday), "昨天");
    assert_eq!(time_label((2026, 3, 1, 0, 0), today, yesterday), "3/1");
    assert_eq!(
        time_label((2025, 12, 31, 0, 0), today, yesterday),
        "2025/12/31"
    );
}
