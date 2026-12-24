impl std::ops::BitOr for Modifiers {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Modifiers(self.0 | rhs.0)
    }
}

// 只放開已登記的快捷鍵
#[test]
fn picker_only_releases_the_registered_combination() {
    let f2 = Code::F2.to_vk();
    let id = shortcut_id(f2, Modifiers::SHIFT);
    let shift = |k| k == VK_SHIFT;
    assert!(matches_shortcut(id, f2, shift));
    assert!(!matches_shortcut(id, f2, |_| false));
    assert!(!matches_shortcut(id, f2, |k| shift(k) || k == VK_CONTROL));
    assert!(!matches_shortcut(id, Code::KeyA.to_vk(), shift));
    assert!(!matches_shortcut(0, f2, shift));
    let key = Code::KeyA.to_vk();
    let custom = shortcut_id(key, Modifiers::ALT | Modifiers::META);
    assert!(matches_shortcut(custom, key, |k| k == VK_MENU || k == VK_RWIN));
}
