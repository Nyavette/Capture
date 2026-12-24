use super::*;
pub(super) fn load_history() -> bool {
    let Some(path) = index_path() else {
        return false;
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return true,
        Err(e) => {
            log::error!("Cannot read clipboard index: {e}");
            return false;
        }
    };
    let history = match validated_history(&text) {
        Some(history) => history,
        None => {
            // Keep both the damaged index and its image files together.
            let Some(dir) = path.parent() else {
                return false;
            };
            let backup = dir.with_file_name(format!(
                "clipboard-recovery-{}-{}",
                now_secs(),
                std::process::id()
            ));
            if let Err(e) = std::fs::rename(dir, backup) {
                log::error!("Cannot preserve damaged clipboard store: {e}");
                return false;
            }
            log::warn!("Damaged clipboard history preserved for recovery");
            History::new()
        }
    };
    *lock() = history;
    true
}

fn validated_history(text: &str) -> Option<History> {
    let history: History = serde_json::from_str(text).ok()?;
    let mut ids = std::collections::HashSet::new();
    (history.next_id > 0
        && history.next_id < u64::MAX - 1
        && history
            .entries
            .iter()
            .all(|e| e.id < history.next_id && ids.insert(e.id)))
    .then_some(history)
}

fn save_history() -> std::io::Result<()> {
    let path = index_path().ok_or_else(|| std::io::Error::other("APPDATA not set"))?;
    let json = {
        let store = STORE.lock().unwrap_or_else(|e| e.into_inner());
        serde_json::to_string(&*store)
    };
    let json = json?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(tmp, path)
}

fn delete_files(entry: &store::Entry) {
    if entry.is_image() {
        remove_image_files(entry.id);
    }
}
pub(super) fn remove_image_files(id: u64) {
    for path in [image_path(id), thumb_path(id)].into_iter().flatten() {
        if let Err(e) = std::fs::remove_file(path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                log::warn!("Clipboard file cleanup: {e}");
            }
        }
    }
}

pub(super) fn save_image_files(id: u64, img: &RgbaImage) -> Result<(), String> {
    let (Some(full), Some(thumb)) = (image_path(id), thumb_path(id)) else {
        return Err("APPDATA not set".into());
    };
    if let Some(dir) = full.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let (w, h) = img.dimensions();
    let scale = (THUMB_W as f32 / w as f32)
        .min(THUMB_H as f32 / h as f32)
        .min(1.0);
    let tw = ((w as f32 * scale).round() as u32).max(1);
    let th = ((h as f32 * scale).round() as u32).max(1);
    // thumbnail：專為縮小設計的區塊平均，比一般縮放快數倍，清單縮圖的畫質足夠。
    let small = image::imageops::thumbnail(img, tw, th);
    crate::save_screenshot::write_png_file(&small, &thumb)?;
    crate::save_screenshot::write_png_file(img, &full)
}

// ── 工作執行緒：整理紀錄、寫檔 ──

// Only this worker mutates the history. Keep retired files until the new
// index has replaced the old one, including across transient write errors.
pub(super) fn worker(rx: Receiver<Job>) {
    let mut retired = Vec::new();
    let mut retry = false;
    loop {
        let job = if retry {
            match rx.recv_timeout(std::time::Duration::from_secs(2)) {
                Ok(job) => Some(job),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                Err(_) => break,
            }
        } else {
            match rx.recv() {
                Ok(job) => Some(job),
                Err(_) => break,
            }
        };
        let mut dirty = retry;
        if let Some(job) = job {
            dirty |= process(job, &mut retired);
        }
        for job in rx.try_iter().take(7) {
            dirty |= process(job, &mut retired);
        }
        if dirty {
            retry = !commit(&mut retired, save_history, delete_files);
        }
    }
}

fn commit(
    retired: &mut Vec<store::Entry>,
    save: impl FnOnce() -> std::io::Result<()>,
    delete: impl Fn(&store::Entry),
) -> bool {
    if let Err(e) = save() {
        log::warn!("Clipboard history save: {e}");
        return false;
    }
    for entry in retired.drain(..) {
        delete(&entry);
    }
    true
}

#[cfg(test)]
mod persistence_tests {
    use super::*;
    include!("../../tests/0_tests/clip_history.persistence.persistence_tests.rs");
}
