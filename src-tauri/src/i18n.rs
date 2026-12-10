//! The language of messages the backend shows (errors, progress details):
//! English or Spanish, following the UI. The frontend reports the language it
//! resolved (`set_ui_language`), since "auto" means the system language as the
//! webview sees it; the last one is kept so messages written at startup, before
//! the frontend loads, use it too.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static SPANISH: AtomicBool = AtomicBool::new(false);
static FILE: OnceLock<PathBuf> = OnceLock::new();

/// Whether messages should be in Spanish.
#[cfg(not(test))]
pub fn spanish() -> bool {
    SPANISH.load(Ordering::Relaxed)
}

// Tests run in parallel and check English messages: each test thread picks
// its own language.
#[cfg(test)]
thread_local!(pub static TEST_SPANISH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
#[cfg(test)]
pub fn spanish() -> bool {
    TEST_SPANISH.with(|c| c.get())
}

/// Pick the language at startup: the setting if it names one, else the last
/// language the UI reported (kept in `file`).
pub fn init(setting: &str, file: PathBuf) {
    let lang = match setting {
        "en" | "es" => setting.to_string(),
        _ => std::fs::read_to_string(&file).unwrap_or_default(),
    };
    SPANISH.store(lang.trim() == "es", Ordering::Relaxed);
    let _ = FILE.set(file);
}

/// The UI switched language ("en" or "es").
pub fn set(lang: &str) {
    let es = lang == "es";
    SPANISH.store(es, Ordering::Relaxed);
    if let Some(f) = FILE.get() {
        let lang = if es { "es" } else { "en" };
        if std::fs::read_to_string(f).ok().as_deref() != Some(lang) {
            let _ = std::fs::write(f, lang);
        }
    }
}

/// A message in the UI's language: `tr!("Could not {x}", "No se pudo {x}")`.
/// Both are `format!` strings, so inline arguments work in each.
macro_rules! tr {
    ($en:literal, $es:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::spanish() {
            format!($es $(, $arg)*)
        } else {
            format!($en $(, $arg)*)
        }
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn picks_the_language() {
        let n = 3;
        super::TEST_SPANISH.with(|c| c.set(true));
        assert_eq!(tr!("{n} clips", "{n} clips listos"), "3 clips listos");
        super::TEST_SPANISH.with(|c| c.set(false));
        assert_eq!(tr!("{n} clips", "{n} clips listos"), "3 clips");
    }
}
