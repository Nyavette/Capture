//! 剪貼簿紀錄的資料模型、搜尋與存檔格式（不碰 Win32，可直接測試）。

use serde::{Deserialize, Serialize};

/// 最多保留幾筆；超過時刪最舊的。
pub const MAX_ENTRIES: usize = 300;
/// 單筆文字上限（字元），避免巨量文字拖慢存檔與搜尋。
pub const MAX_TEXT_CHARS: usize = 1_000_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Content {
    Text { text: String },
    Image { width: u32, height: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub hash: u64,
    #[serde(flatten)]
    pub content: Content,
    /// 從哪個程式複製的（顯示名稱）；舊紀錄沒有這欄。
    #[serde(default)]
    pub source: String,
    /// 複製時間（Unix 秒）；0 表示不明。
    #[serde(default)]
    pub time: u64,
}

impl Entry {
    pub fn is_image(&self) -> bool {
        matches!(self.content, Content::Image { .. })
    }

    pub fn kind(&self) -> Kind {
        match &self.content {
            Content::Image { .. } => Kind::Image,
            Content::Text { text } if is_link(text) => Kind::Link,
            Content::Text { .. } => Kind::Text,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Image,
    Link,
}

/// 清單上方的分類標籤。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Text,
    Image,
    Link,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::All, Filter::Text, Filter::Image, Filter::Link];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => crate::language::tr("全部", "All"),
            Filter::Text => crate::language::tr("文字", "Text"),
            Filter::Image => crate::language::tr("圖片", "Images"),
            Filter::Link => crate::language::tr("連結", "Links"),
        }
    }

    fn accepts(self, kind: Kind) -> bool {
        match self {
            Filter::All => true,
            Filter::Text => kind == Kind::Text,
            Filter::Image => kind == Kind::Image,
            Filter::Link => kind == Kind::Link,
        }
    }
}

/// 單行、以 http(s):// 或 www. 開頭的文字視為連結。
pub fn is_link(text: &str) -> bool {
    let t = text.trim();
    !t.contains(char::is_whitespace)
        && (t.starts_with("http://") || t.starts_with("https://") || t.starts_with("www."))
}

/// `#RGB`、`#RRGGBB`、`#RRGGBBAA` 色碼 → (r, g, b)。
pub fn parse_color(text: &str) -> Option<(u8, u8, u8)> {
    let hex = text.trim().strip_prefix('#')?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    match hex.len() {
        3 => {
            let d = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok().map(|v| v * 17);
            Some((d(0)?, d(1)?, d(2)?))
        }
        6 | 8 => Some((byte(0)?, byte(2)?, byte(4)?)),
        _ => None,
    }
}

/// 新紀錄的來源程式與時間。
pub struct Meta {
    pub source: String,
    pub time: u64,
}

#[derive(Serialize, Deserialize)]
pub struct History {
    /// 最新的在最前面。
    pub entries: Vec<Entry>,
    pub next_id: u64,
}

impl History {
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
            next_id: 1,
        }
    }

    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    fn position(&self, hash: u64, content: &Content) -> Option<usize> {
        self.entries.iter().position(|e| {
            e.hash == hash
                && match (&e.content, content) {
                    (Content::Text { text: a }, Content::Text { text: b }) => a == b,
                    (
                        Content::Image {
                            width: aw,
                            height: ah,
                        },
                        Content::Image {
                            width: bw,
                            height: bh,
                        },
                    ) => aw == bw && ah == bh,
                    _ => false,
                }
        })
    }

    /// 已有相同內容時移到最上面、更新來源與時間，並回傳 true。
    pub fn promote_existing(&mut self, hash: u64, content: &Content, meta: &Meta) -> bool {
        match self.position(hash, content) {
            Some(index) => {
                let mut entry = self.entries.remove(index);
                if !meta.source.is_empty() {
                    entry.source = meta.source.clone();
                }
                entry.time = meta.time;
                self.entries.insert(0, entry);
                true
            }
            None => false,
        }
    }

    /// 依 id 移到最上面（從清單貼上時）。
    pub fn promote_id(&mut self, id: u64, time: u64) {
        if let Some(index) = self.entries.iter().position(|e| e.id == id) {
            let mut entry = self.entries.remove(index);
            entry.time = time;
            self.entries.insert(0, entry);
        }
    }

    /// 新增或置頂紀錄，回傳超過上限而移除的紀錄，供存檔後清理圖片。
    pub fn add(&mut self, hash: u64, content: Content, meta: Meta) -> Vec<Entry> {
        if self.promote_existing(hash, &content, &meta) {
            return Vec::new();
        }
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        self.entries.insert(
            0,
            Entry {
                id,
                hash,
                content,
                source: meta.source,
                time: meta.time,
            },
        );
        if self.entries.len() > MAX_ENTRIES {
            self.entries.split_off(MAX_ENTRIES)
        } else {
            Vec::new()
        }
    }

    pub fn remove(&mut self, id: u64) -> Option<Entry> {
        let index = self.entries.iter().position(|e| e.id == id)?;
        Some(self.entries.remove(index))
    }

    /// 回傳符合分類與搜尋的紀錄 id（新到舊）。空字串回傳該分類全部；
    /// 有關鍵字時只比對文字，不分大小寫，空白分隔的每個詞都要出現。
    pub fn search(&self, query: &str, filter: Filter) -> Vec<u64> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        self.entries
            .iter()
            .filter(|e| filter.accepts(e.kind()))
            .filter(|e| {
                words.is_empty()
                    || match &e.content {
                        Content::Text { text } => {
                            let lower = text.to_lowercase();
                            words.iter().all(|w| lower.contains(w.as_str()))
                        }
                        Content::Image { .. } => false,
                    }
            })
            .map(|e| e.id)
            .collect()
    }
}

pub fn hash_bytes(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// 清單上的預覽文字：所有空白與換行壓成一個空格並截斷（卡片再自動折成兩行）。
pub fn preview_text(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    for word in text.split_whitespace() {
        if count > 0 {
            out.push(' ');
            count += 1;
        }
        for ch in word.chars() {
            if count >= max_chars {
                out.push('…');
                return out;
            }
            out.push(ch);
            count += 1;
        }
    }
    out
}

/// 時間標籤：今天顯示「14:32」、昨天「昨天」、今年「12/3」、更早「2025/12/3」。
/// 參數為當地時間的 (年, 月, 日, 時, 分)；`yesterday` 是昨天的 (年, 月, 日)。
pub fn time_label(
    at: (u16, u16, u16, u16, u16),
    today: (u16, u16, u16),
    yesterday: (u16, u16, u16),
) -> String {
    let day = (at.0, at.1, at.2);
    if day == today {
        format!("{:02}:{:02}", at.3, at.4)
    } else if day == yesterday {
        crate::language::tr("昨天", "Yesterday").into()
    } else if at.0 == today.0 {
        format!("{}/{}", at.1, at.2)
    } else {
        format!("{}/{}/{}", at.0, at.1, at.2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> Content {
        Content::Text { text: t.into() }
    }

    fn m() -> Meta {
        Meta {
            source: String::new(),
            time: 0,
        }
    }

    include!("../../tests/0_tests/clip_history.store.tests.rs");

    include!("../../tests/1_tests/clip_history.store.tests.rs");
}

#[cfg(test)]
mod burst_tests {
    use super::*;
    include!("../../tests/3_tests/clip_history.store.burst_tests.rs");
}
