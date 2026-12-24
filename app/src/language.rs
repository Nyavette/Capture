use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

fn directory() -> std::io::Result<std::path::PathBuf> {
    Ok(dirs::config_dir()
        .ok_or_else(|| std::io::Error::other("Missing configuration directory"))?
        .join("Nyavette")
        .join("Capture"))
}

pub fn load() {
    let saved = directory().and_then(|dir| std::fs::read_to_string(dir.join("language.txt")));
    ENGLISH.store(matches!(saved.as_deref(), Ok("en")), Ordering::Relaxed);
}

pub fn set(english: bool) -> std::io::Result<()> {
    ENGLISH.store(english, Ordering::Relaxed);
    let dir = directory()?;
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("language.txt"),
        if english { "en" } else { "zh-TW" },
    )
}

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn tr<'a>(zh: &'a str, en: &'a str) -> &'a str {
    if english() {
        en
    } else {
        zh
    }
}

macro_rules! localized_format {
    ($zh:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::language::english() {
            format!($en $(, $arg)*)
        } else {
            format!($zh $(, $arg)*)
        }
    };
}
pub(crate) use localized_format;
