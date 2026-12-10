//! Measuring text the way libass draws it, so shapes drawn behind or around
//! text (the call to action's pill, the box behind the spoken word) fit it.
//!
//! Reads the font files of the caption fonts (`captions::FONTS`), which ship
//! with both macOS and Windows.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// File names of each caption font: (family, macOS regular, macOS bold,
/// Windows regular, Windows bold). Arial Black and Impact have no bold.
const FILES: &[(&str, &str, &str, &str, &str)] = &[
    ("Arial Black", "Arial Black.ttf", "", "ariblk.ttf", ""),
    ("Impact", "Impact.ttf", "", "impact.ttf", ""),
    ("Arial", "Arial.ttf", "Arial Bold.ttf", "arial.ttf", "arialbd.ttf"),
    ("Verdana", "Verdana.ttf", "Verdana Bold.ttf", "verdana.ttf", "verdanab.ttf"),
    ("Trebuchet MS", "Trebuchet MS.ttf", "Trebuchet MS Bold.ttf", "trebuc.ttf", "trebucbd.ttf"),
    ("Georgia", "Georgia.ttf", "Georgia Bold.ttf", "georgia.ttf", "georgiab.ttf"),
    ("Comic Sans MS", "Comic Sans MS.ttf", "Comic Sans MS Bold.ttf", "comic.ttf", "comicbd.ttf"),
    ("Tahoma", "Tahoma.ttf", "Tahoma Bold.ttf", "tahoma.ttf", "tahomabd.ttf"),
];

fn candidates(family: &str, bold: bool) -> Vec<PathBuf> {
    let Some(&(_, mac, mac_bold, win, win_bold)) = FILES.iter().find(|f| f.0 == family) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    if bold {
        names.push((mac_bold, win_bold));
    }
    names.push((mac, win));
    let mut out = Vec::new();
    for (m, w) in names.into_iter().filter(|(m, _)| !m.is_empty()) {
        out.push(PathBuf::from("/System/Library/Fonts/Supplemental").join(m));
        out.push(PathBuf::from("/Library/Fonts").join(m));
        if let Ok(windir) = std::env::var("WINDIR") {
            out.push(PathBuf::from(windir).join("Fonts").join(w));
        }
    }
    out
}

/// The font file's bytes, read once per family and weight.
fn data(family: &str, bold: bool) -> Option<&'static [u8]> {
    static CACHE: OnceLock<Mutex<HashMap<(String, bool), Option<&'static [u8]>>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
    *cache.entry((family.to_string(), bold)).or_insert_with(|| {
        let bytes = candidates(family, bold).into_iter().find_map(|p| fs::read(p).ok())?;
        // Kept for the life of the app: a handful of fonts, read once.
        Some(Box::leak(bytes.into_boxed_slice()))
    })
}

/// Width in clip pixels of `text` at ASS font size `fs`. libass (like
/// VSFilter) scales fonts so that `fs` is the font's full ascent + descent
/// height, not its em size.
pub fn text_width(family: &str, bold: bool, text: &str, fs: f64) -> f64 {
    if let Some(face) = data(family, bold).and_then(|d| ttf_parser::Face::parse(d, 0).ok()) {
        let height = face
            .tables()
            .os2
            // ttf-parser reports the descent as a negative number.
            .map(|t| t.windows_ascender() as f64 + (t.windows_descender() as f64).abs())
            .filter(|h| *h > 0.0)
            .unwrap_or(face.units_per_em() as f64);
        let fallback = face.units_per_em() as f64 * 0.7;
        let units: f64 = text
            .chars()
            .map(|c| {
                face.glyph_index(c)
                    .and_then(|g| face.glyph_hor_advance(g))
                    .map(|a| a as f64)
                    .unwrap_or(fallback)
            })
            .sum();
        return units * fs / height;
    }
    // No font file: an average Arial Black advance.
    text.chars().count() as f64 * fs * 0.56
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_with_the_right_font_file() {
        let a = text_width("Arial", false, "HELLO", 86.0);
        assert!(a > 100.0, "{a}");
        assert!(text_width("Arial", false, "HELLO HELLO", 86.0) > a * 1.9);
        // The bold file is used when asked for.
        assert!(text_width("Arial", true, "HELLO", 86.0) > a * 1.02);
        // Fonts without a bold measure as regular.
        assert_eq!(text_width("Impact", true, "HELLO", 86.0), text_width("Impact", false, "HELLO", 86.0));
    }
}
