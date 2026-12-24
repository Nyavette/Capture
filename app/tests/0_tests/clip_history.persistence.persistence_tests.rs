// 紀錄損壞時避免重用圖片編號
#[test]
fn damaged_index_cannot_reuse_live_image_ids() {
    assert!(validated_history("{").is_none());
    assert!(validated_history(
        r#"{"entries":[{"id":1,"hash":2,"kind":"image","width":1,"height":1}],"next_id":1}"#
    )
    .is_none());
    assert!(validated_history(r#"{"entries":[],"next_id":1}"#).is_some());
}

// 儲存失敗時先保留舊圖
#[test]
fn failed_commit_keeps_old_images_until_successful_retry() {
    let mut pending = vec![store::Entry {
        id: 5,
        hash: 1,
        content: Content::Image {
            width: 1,
            height: 1,
        },
        source: String::new(),
        time: 0,
    }];
    assert!(!commit(
        &mut pending,
        || Err(std::io::Error::other("full")),
        |_| panic!("deleted early")
    ));
    assert_eq!(pending.len(), 1);
    let deleted = std::cell::Cell::new(0);
    assert!(commit(&mut pending, || Ok(()), |e| deleted.set(e.id)));
    assert_eq!(deleted.get(), 5);
    assert!(pending.is_empty());
}
