// 連續加入一萬筆後重讀最新紀錄
#[test]
fn burst_keeps_latest_items_and_round_trips() {
    let start = std::time::Instant::now();
    let mut history = History::new();
    for i in 1..=10_000 {
        history.add(
            i,
            Content::Text {
                text: format!("sample-{i}"),
            },
            Meta {
                source: String::new(),
                time: i,
            },
        );
    }
    let bytes = serde_json::to_vec(&history).unwrap();
    let restored: History = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(restored.entries.len(), MAX_ENTRIES);
    assert_eq!(restored.entries, history.entries);
    assert_eq!(restored.entries[0].id, 10_000);
    println!("10000 clipboard entries: {:?}", start.elapsed());
}
