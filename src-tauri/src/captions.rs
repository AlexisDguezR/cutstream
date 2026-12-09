//! Burned-in captions as ASS subtitles (rendered by ffmpeg's libass).
//!
//! TikTok style: short chunks of up to 3 words, uppercase, white with a thick
//! black outline, in the lower middle of the 1080×1920 frame (above the
//! platform's buttons and description). The word being spoken is highlighted:
//! each word gets its own event showing the whole chunk with that word in the
//! highlight color.

use serde::{Deserialize, Serialize};

use crate::transcribe::Word;

/// How captions look. A general setting (`Settings::caption_style`), the
/// same for every clip.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptionStyle {
    /// A font installed on both macOS and Windows (see `FONTS`).
    pub font: String,
    pub bold: bool,
    /// ASS font size on the 1080×1920 clip.
    pub size: u32,
    /// "#rrggbb"
    pub color: String,
    pub highlight: String,
    /// "color" | "pop" (color and a quick grow) | "none"
    pub highlight_mode: String,
    pub outline_color: String,
    /// Outline thickness in clip pixels.
    pub outline: u32,
    pub shadow: bool,
    /// Bottom of the text, as a share of the height from the bottom.
    pub position: f64,
    pub uppercase: bool,
    /// Words shown at a time.
    pub max_words: u32,
}

impl Default for CaptionStyle {
    fn default() -> Self {
        Self {
            font: "Arial Black".into(),
            bold: false,
            size: 86,
            color: "#ffffff".into(),
            highlight: "#ffd700".into(),
            highlight_mode: "color".into(),
            outline_color: "#000000".into(),
            outline: 7,
            shadow: true,
            position: 0.27,
            uppercase: true,
            max_words: 3,
        }
    }
}

/// Fonts that ship with both macOS and Windows.
pub const FONTS: &[&str] =
    &["Arial Black", "Impact", "Arial", "Verdana", "Trebuchet MS", "Georgia", "Comic Sans MS", "Tahoma"];

impl CaptionStyle {
    pub fn sanitized(mut self) -> Self {
        let d = Self::default();
        if !FONTS.contains(&self.font.as_str()) {
            self.font = d.font.clone();
        }
        for (c, def) in [
            (&mut self.color, &d.color),
            (&mut self.highlight, &d.highlight),
            (&mut self.outline_color, &d.outline_color),
        ] {
            if hex_to_ass(c).is_none() {
                *c = def.clone();
            }
        }
        if !matches!(self.highlight_mode.as_str(), "color" | "pop" | "none") {
            self.highlight_mode = d.highlight_mode;
        }
        self.size = self.size.clamp(40, 160);
        self.outline = self.outline.min(16);
        self.position = self.position.clamp(0.05, 0.85);
        self.max_words = self.max_words.clamp(1, 5);
        self
    }

    /// Max characters per chunk so it fits on one line at this size
    /// (18 at the default size).
    fn max_chars(&self) -> usize {
        ((18.0 * 86.0 / self.size as f64).round() as usize).clamp(6, 40)
    }
}

/// "#rrggbb" → ASS "&HBBGGRR&".
fn hex_to_ass(hex: &str) -> Option<String> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("&H{}{}{}&", &h[4..6], &h[2..4], &h[0..2]).to_uppercase())
}
/// A pause longer than this starts a new chunk.
const CHUNK_PAUSE_MS: u64 = 400;
/// How long a chunk stays up after its last word if nothing follows.
const LINGER_MS: u64 = 600;
const HEADER: &str = "[Script Info]
ScriptType: v4.00+
PlayResX: 1080
PlayResY: 1920
WrapStyle: 0
ScaledBorderAndShadow: yes

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
";

const EVENTS: &str = "
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
";

/// The ASS style line for `style`.
fn style_line(style: &CaptionStyle) -> String {
    let c = |hex: &str| hex_to_ass(hex).unwrap_or("&HFFFFFF&".into()).replace("&H", "&H00").trim_end_matches('&').to_string();
    format!(
        "Style: Caption,{},{},{},{},{},&H80000000,{},0,0,0,100,100,0,0,1,{},{},2,60,60,{},1\n",
        style.font,
        style.size,
        c(&style.color),
        c(&style.color),
        c(&style.outline_color),
        if style.bold { -1 } else { 0 },
        style.outline,
        if style.shadow { 3 } else { 0 },
        (style.position * 1920.0).round() as u32,
    )
}

/// ASS captions for the words spoken in `start..end` (ms on the source's
/// clock); event times are relative to `start`.
pub fn build(words: &[Word], start: u64, end: u64, style: &CaptionStyle) -> String {
    let words: Vec<&Word> = words.iter().filter(|w| w.start >= start && w.start < end).collect();
    let chunks = chunk(&words, style.max_words as usize, style.max_chars());
    let duration = end - start;
    let mut out = String::from(HEADER) + &style_line(style) + EVENTS;
    let base = hex_to_ass(&style.color).unwrap_or("&HFFFFFF&".into());
    let highlight = hex_to_ass(&style.highlight).unwrap_or("&H00D7FF&".into());
    for (ci, ch) in chunks.iter().enumerate() {
        let last_end = ch.last().map(|w| w.end).unwrap_or(start);
        let next_start = chunks.get(ci + 1).and_then(|c| c.first()).map(|w| w.start);
        let chunk_end = next_start.unwrap_or(u64::MAX).min(last_end + LINGER_MS);
        for (i, w) in ch.iter().enumerate() {
            let from = w.start;
            let to = ch.get(i + 1).map(|n| n.start).unwrap_or(chunk_end);
            let (from, to) = (from.saturating_sub(start).min(duration), to.saturating_sub(start).min(duration));
            if to <= from {
                continue;
            }
            let text: Vec<String> = ch
                .iter()
                .enumerate()
                .map(|(j, x)| {
                    let t = clean(&x.text, style.uppercase);
                    match (j == i, style.highlight_mode.as_str()) {
                        (true, "color") => format!("{{\\c{highlight}}}{t}{{\\c{base}}}"),
                        // Grows a little as it's spoken, then settles.
                        (true, "pop") => format!(
                            "{{\\c{highlight}\\fscx118\\fscy118\\t(0,120,\\fscx100\\fscy100)}}{t}{{\\c{base}\\fscx100\\fscy100}}"
                        ),
                        _ => t,
                    }
                })
                .collect();
            out.push_str(&format!(
                "Dialogue: 0,{},{},Caption,,0,0,0,,{}\n",
                timestamp(from),
                timestamp(to),
                text.join(" ")
            ));
        }
    }
    out
}

/// Group words into short chunks: break on length, pauses and punctuation.
fn chunk<'a>(words: &[&'a Word], max_words: usize, max_chars: usize) -> Vec<Vec<&'a Word>> {
    let mut chunks: Vec<Vec<&Word>> = Vec::new();
    let mut cur: Vec<&Word> = Vec::new();
    for &w in words {
        if let Some(prev) = cur.last() {
            let chars: usize = cur.iter().map(|x| x.text.chars().count() + 1).sum::<usize>() + w.text.chars().count();
            if cur.len() >= max_words || chars > max_chars || w.start.saturating_sub(prev.end) > CHUNK_PAUSE_MS {
                chunks.push(std::mem::take(&mut cur));
            }
        }
        cur.push(w);
        if w.text.ends_with(['.', '!', '?', ',', '…']) {
            chunks.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }
    chunks
}

/// Without characters that mean something to ASS; uppercase if asked.
fn clean(text: &str, uppercase: bool) -> String {
    let t: String = text.chars().filter(|c| !matches!(c, '{' | '}' | '\\' | '\n' | '\r')).collect();
    if uppercase { t.to_uppercase() } else { t }
}

/// 61_230 ms → "0:01:01.23"
pub(crate) fn timestamp(ms: u64) -> String {
    let cs = ms / 10;
    format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(start: u64, end: u64, text: &str) -> Word {
        Word { start, end, text: text.into() }
    }

    fn events(ass: &str) -> Vec<&str> {
        ass.lines().filter(|l| l.starts_with("Dialogue:")).collect()
    }

    #[test]
    fn highlights_each_word_in_its_chunk() {
        let words = [w(10_150, 10_800, "visión"), w(10_800, 10_960, "del"), w(10_960, 11_550, "creador")];
        let ass = build(&words, 10_000, 20_000, &CaptionStyle::default());
        let ev = events(&ass);
        assert_eq!(ev.len(), 3);
        assert_eq!(ev[0], "Dialogue: 0,0:00:00.15,0:00:00.80,Caption,,0,0,0,,{\\c&H00D7FF&}VISIÓN{\\c&HFFFFFF&} DEL CREADOR");
        // The last word lingers 600 ms after it is spoken.
        assert!(ev[2].starts_with("Dialogue: 0,0:00:00.96,0:00:02.15,"));
        assert!(ev[2].ends_with("VISIÓN DEL {\\c&H00D7FF&}CREADOR{\\c&HFFFFFF&}"));
    }

    #[test]
    fn splits_on_pauses_punctuation_and_length() {
        let words = [
            w(0, 200, "hola,"),
            w(250, 400, "qué"),
            w(1500, 1700, "pasa"),
            w(1750, 1900, "un"),
            w(1950, 2100, "dos"),
            w(2150, 2300, "tres"),
        ];
        let refs: Vec<&Word> = words.iter().collect();
        let texts: Vec<String> = chunk(&refs, 3, 18)
            .iter()
            .map(|c| c.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "))
            .collect();
        assert_eq!(texts, ["hola,", "qué", "pasa un dos", "tres"]);
    }

    #[test]
    fn stays_inside_the_clip_and_strips_ass_codes() {
        let words = [w(500, 900, "antes"), w(1000, 1500, "{\\b1}hola"), w(9_800, 10_400, "fin")];
        let ass = build(&words, 1000, 10_000, &CaptionStyle::default());
        let ev = events(&ass);
        assert!(ev.iter().all(|e| !e.contains("ANTES")));
        assert!(ev.iter().any(|e| e.contains("B1}HOLA") == false && e.contains("B1HOLA")));
        // "fin" starts inside the clip; its event is cut at the clip end.
        assert!(ev.last().unwrap().contains(",0:00:08.80,0:00:09.00,"));
    }

    #[test]
    fn style_changes_the_ass() {
        let words = [w(0, 300, "hola"), w(300, 600, "mundo")];
        let style = CaptionStyle {
            font: "Impact".into(),
            size: 100,
            color: "#112233".into(),
            highlight: "#ff0000".into(),
            highlight_mode: "pop".into(),
            uppercase: false,
            max_words: 1,
            position: 0.5,
            ..CaptionStyle::default()
        };
        let ass = build(&words, 0, 1000, &style);
        assert!(ass.contains("Style: Caption,Impact,100,&H00332211,"), "{ass}");
        assert!(ass.contains(",960,1\n"), "MarginV from position: {ass}");
        // One word at a time, lowercase kept, highlight pops.
        let ev = events(&ass);
        assert_eq!(ev.len(), 2);
        assert!(ev[0].contains("\\fscx118") && ev[0].contains("hola") && !ev[0].contains("mundo"));
    }

    #[test]
    fn no_highlight_and_sanitizing() {
        let style = CaptionStyle { highlight_mode: "none".into(), ..CaptionStyle::default() };
        let ass = build(&[w(0, 300, "hola")], 0, 1000, &style);
        assert!(!ass.contains("\\c&H"), "{ass}");
        let bad = CaptionStyle { font: "Wingdings".into(), color: "red".into(), size: 5, max_words: 0, ..CaptionStyle::default() }.sanitized();
        assert_eq!((bad.font.as_str(), bad.color.as_str(), bad.size, bad.max_words), ("Arial Black", "#ffffff", 40, 1));
    }
}
