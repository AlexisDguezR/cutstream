//! Emoji in captions, the hook and the call to action, when someone types
//! them (a fixed caption word, a title, the call to action's text).
//!
//! libass can't draw color emoji: from the caption font they come out as
//! empty boxes. So emoji are drawn with Noto Emoji (Google Fonts, OFL), an
//! outline emoji font: they take the text's color and outline, like the
//! letters around them. It's downloaded the first time a clip has emoji
//! (`ensure`), like a caption font; without it (offline) emoji are left
//! out rather than drawn as boxes.
//!
//! The ASS is written as usual, then `apply` switches each run of emoji to
//! the emoji font and back, so no caption code has to know about them.
//! `fonts::text_width` measures emoji with this font, so boxes and pills
//! still fit.

use std::collections::HashMap;
use std::path::PathBuf;

/// The emoji font (Google Fonts).
pub const FAMILY: &str = "Noto Emoji";
/// Its file's name in a clip's `fonts/` folder.
pub const FILE_NAME: &str = "emoji.ttf";

/// A character that starts or is an emoji.
pub fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x1F000..=0x1FAFF // pictographs, faces, symbols, flags, skin tones
        | 0x2600..=0x27BF // ☀ ☕ ✅ ✨ ❤ ➡ …
        | 0x2B00..=0x2BFF // ⬆ ⭐ ⭕
        | 0x2300..=0x23FF // ⌚ ⌛ ⏰ ⏩ …
        | 0x2190..=0x21FF // arrows ↩ ↪
        | 0x3030 | 0x303D | 0x3297 | 0x3299
    )
}

/// A character that belongs to the emoji before it: joiner, variation
/// selector, keycap, tag.
fn joins(c: char) -> bool {
    matches!(c as u32, 0x200D | 0xFE0E | 0xFE0F | 0x20E3 | 0xE0020..=0xE007F)
}

pub fn has(text: &str) -> bool {
    text.chars().any(is_emoji)
}

/// The emoji font's file, if it's downloaded.
pub fn file() -> Option<PathBuf> {
    crate::fonts::render_file(FAMILY, false)
}

/// Download the emoji font if it isn't here yet; false if it can't be
/// (offline): emoji are then left out.
pub fn ensure() -> bool {
    if file().is_some() {
        return true;
    }
    match crate::fonts::get(FAMILY, false) {
        Ok(info) if info.ready => true,
        Ok(_) => false,
        Err(e) => {
            log::warn!("emoji font: {e}");
            false
        }
    }
}

/// `ass` with every run of emoji in the emoji font (back to the event's own
/// font after), or without them when the font isn't here.
pub fn apply(ass: &str) -> String {
    if !has(ass) {
        return ass.to_string();
    }
    let emoji_font = file().map(|_| crate::fonts::ass_name(FAMILY, false).0);
    apply_with(ass, emoji_font.as_deref())
}

fn apply_with(ass: &str, emoji_font: Option<&str>) -> String {
    // Each style's font and bold, to switch back to.
    let styles: HashMap<&str, (&str, bool)> = ass
        .lines()
        .filter_map(|l| l.strip_prefix("Style: "))
        .filter_map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            Some((*f.first()?, (*f.get(1)?, *f.get(7)? != "0")))
        })
        .collect();
    let mut out = String::with_capacity(ass.len() + 64);
    for line in ass.split_inclusive('\n') {
        let Some(fields) = line.strip_prefix("Dialogue: ") else {
            out.push_str(line);
            continue;
        };
        // Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
        let parts: Vec<&str> = fields.splitn(10, ',').collect();
        if parts.len() < 10 || !has(parts[9]) {
            out.push_str(line);
            continue;
        }
        let (font, bold) = styles.get(parts[3]).copied().unwrap_or(("Arial", false));
        out.push_str("Dialogue: ");
        out.push_str(&parts[..9].join(","));
        out.push(',');
        out.push_str(&switch_runs(parts[9], emoji_font, font, bold));
    }
    out
}

/// An event's text with its emoji runs (outside `{…}` overrides) in the
/// emoji font, or removed.
fn switch_runs(text: &str, emoji_font: Option<&str>, font: &str, bold: bool) -> String {
    let mut out = String::with_capacity(text.len() + 32);
    let mut run = String::new();
    let mut in_tags = false;
    let flush = |run: &mut String, out: &mut String| {
        if run.is_empty() {
            return;
        }
        match emoji_font {
            Some(e) => out.push_str(&format!("{{\\fn{e}\\b0}}{run}{{\\fn{font}\\b{}}}", u8::from(bold))),
            // Left out, with the space before it when one follows.
            None => {
                if out.ends_with(' ') {
                    out.pop();
                }
            }
        }
        run.clear();
    };
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_tags {
            out.push(c);
            in_tags = c != '}';
            continue;
        }
        if is_emoji(c) || (!run.is_empty() && joins(c)) {
            run.push(c);
            continue;
        }
        let dropped = emoji_font.is_none() && !run.is_empty();
        flush(&mut run, &mut out);
        // Removing "😳 " at the start of a line leaves no leading space.
        if dropped && c == ' ' && (out.is_empty() || out.ends_with('}')) {
            continue;
        }
        if c == '{' {
            in_tags = true;
        }
        out.push(c);
    }
    flush(&mut run, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "[V4+ Styles]\n\
Style: Caption,Arial Black,86,&H00FFFFFF,&H00FFFFFF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,7,3,2,60,60,500,1\n\
Style: Hook,Montserrat Black,90,&H00FFFFFF,&H00FFFFFF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,1,7,3,2,60,60,500,1\n\n\
[Events]\n";

    #[test]
    fn emoji_runs_switch_font_and_back() {
        let ass = format!("{DOC}Dialogue: 0,0:00:00.00,0:00:01.00,Caption,,0,0,0,,{{\\c&HFFFFFF&}}NO PUEDE SER 😳💀, QUÉ\n");
        let out = apply_with(&ass, Some("Noto Emoji"));
        assert!(out.ends_with(",,{\\c&HFFFFFF&}NO PUEDE SER {\\fnNoto Emoji\\b0}😳💀{\\fnArial Black\\b0}, QUÉ\n"), "{out}");
        // The hook's style is bold: back to bold.
        let hook = format!("{DOC}Dialogue: 2,0:00:00.00,0:00:01.00,Hook,,0,0,0,,GG 🔥\n");
        assert!(apply_with(&hook, Some("Noto Emoji")).contains("{\\fnNoto Emoji\\b0}🔥{\\fnMontserrat Black\\b1}"));
    }

    #[test]
    fn joined_emoji_stay_together() {
        let out = switch_runs("hola 👨‍👩‍👧 y 👍🏽 ❤️", Some("E"), "F", false);
        assert_eq!(out, "hola {\\fnE\\b0}👨‍👩‍👧{\\fnF\\b0} y {\\fnE\\b0}👍🏽{\\fnF\\b0} {\\fnE\\b0}❤️{\\fnF\\b0}");
    }

    #[test]
    fn without_the_font_emoji_are_left_out() {
        assert_eq!(switch_runs("NO PUEDE SER 😳", None, "F", false), "NO PUEDE SER");
        assert_eq!(switch_runs("😳 hola 🔥 jaja", None, "F", false), "hola jaja");
        assert_eq!(switch_runs("{\\an2}🔥 GG", None, "F", false), "{\\an2}GG");
    }

    #[test]
    fn leaves_overrides_drawings_and_plain_text_alone() {
        let plain = format!("{DOC}Dialogue: 0,0:00:00.00,0:00:01.00,Caption,,0,0,0,,{{\\p1}}m 0 0 l 10 0 10 10{{\\p0}} hola\n");
        assert_eq!(apply_with(&plain, Some("E")), plain);
        assert!(!has("¡Qué jugada! ñ á © ®"));
    }
}

/// Writes captions with emoji (box style, key words) to `ASS_OUT`, with the
/// emoji font from `FONTS_DIR/Noto Emoji/regular.ttf`, to look at in a frame.
#[cfg(test)]
#[test]
#[ignore]
fn sample_emoji() {
    use crate::captions::{build_keyed, CaptionStyle};
    use crate::transcribe::Word;
    crate::fonts::init(PathBuf::from(std::env::var("FONTS_DIR").unwrap()));
    let w = |start: u64, text: &str| Word { start, end: start + 300, text: text.into() };
    let words = [w(0, "no"), w(300, "puede"), w(600, "ser😳"), w(1000, "qué"), w(1300, "asco"), w(1600, "🔥🔥")];
    let style = CaptionStyle { key_words: true, highlight_mode: "box".into(), max_words: 3, ..CaptionStyle::default() }.sanitized();
    let ass = apply(&build_keyed(&words, 0, 3000, &style, &std::collections::BTreeSet::from([300, 1300])));
    std::fs::write(std::env::var("ASS_OUT").unwrap(), ass).unwrap();
}
