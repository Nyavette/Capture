#[test]
fn unfinished_capture_rebuild_never_blocks_the_hotkey() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut lazy = LazyCapture {
        pending: Some(receiver),
        capture: None,
    };
    // 建立執行緒仍在忙（sender 未送出）：必須立刻回傳，且不重複啟動。
    assert!(lazy.ready().is_none());
    lazy.rebuild();
    assert!(lazy.ready().is_none());
    assert!(sender.send(None).is_ok(), "原本的建立工作應仍被等待");
}
