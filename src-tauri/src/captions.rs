//! Burned-in captions as ASS subtitles (rendered by ffmpeg's libass).
//!
//! TikTok style: short chunks of up to 3 words, uppercase, white with a thick
//! black outline, in the lower middle of the 1080×1920 frame (above the
//! platform's buttons and description). The word being spoken is highlighted:
//! each word gets its own event showing the whole chunk with that word in the
//! highlight color, or ("box") in the outline color on a rounded box of the
//! highlight color. For the box, the chunk is laid out here, measuring words
//! with the font (`fonts.rs`), so the box lands behind the word.
//!
//! Key words (`key_words`, `keywords.rs` picks them): the words that carry
//! the moment ("NO PUEDE SER") stay in their own color and a little bigger
//! for as long as they're up; the spoken-word highlight still moves over
//! them.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use crate::transcribe::Word;

/// How captions look. A general setting (`Settings::caption_style`), the
/// same for every clip.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptionStyle {
    /// A font installed on both macOS and Windows, or a Google Fonts family
    /// (downloaded on first use; see `fonts.rs`).
    pub font: String,
    pub bold: bool,
    /// ASS font size on the 1080×1920 clip.
    pub size: u32,
    /// "#rrggbb"
    pub color: String,
    pub highlight: String,
    /// "color" | "pop" (color and a quick grow) | "box" (a rounded box of
    /// the highlight color behind the word) | "reveal" (words pop in one by
    /// one as they're spoken, the newest in the highlight color) | "none"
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
    /// Key words in their own color and size (off: every word alike).
    pub key_words: bool,
    /// "#rrggbb"
    pub key_color: String,
    /// Key words' size, in percent of the others'.
    pub key_scale: u32,
    /// Before "reveal" was a highlight mode it was this switch; read from
    /// older settings only (`sanitized` turns it into the mode).
    #[serde(skip_serializing)]
    pub reveal: bool,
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
            key_words: false,
            key_color: "#ff3b3b".into(),
            key_scale: 115,
            reveal: false,
        }
    }
}

impl CaptionStyle {
    pub fn sanitized(mut self) -> Self {
        let d = Self::default();
        self.font = self.font.trim().to_string();
        if !crate::fonts::is_system(&self.font) && !crate::fonts::valid_name(&self.font) {
            self.font = d.font.clone();
        }
        for (c, def) in [
            (&mut self.color, &d.color),
            (&mut self.highlight, &d.highlight),
            (&mut self.outline_color, &d.outline_color),
            (&mut self.key_color, &d.key_color),
        ] {
            if hex_to_ass(c).is_none() {
                *c = def.clone();
            }
        }
        if std::mem::take(&mut self.reveal) && self.highlight_mode != "box" {
            self.highlight_mode = "reveal".into();
        }
        if !matches!(self.highlight_mode.as_str(), "color" | "pop" | "box" | "reveal" | "none") {
            self.highlight_mode = d.highlight_mode;
        }
        self.size = self.size.clamp(40, 160);
        self.outline = self.outline.min(16);
        self.position = self.position.clamp(0.05, 0.85);
        self.max_words = self.max_words.clamp(1, 5);
        self.key_scale = self.key_scale.clamp(100, 140);
        self
    }

    /// A word's size in percent: `key_scale` for a key word.
    fn scale(&self, key: bool) -> u32 {
        if key { self.key_scale } else { 100 }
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
/// With `reveal`, a word starting this soon after the previous one pops in
/// with it, so fast speech shows as phrases rather than a flicker of words.
const PHRASE_MS: u64 = 150;
/// The pop of a revealed word: from nothing past full size, then settling.
const REVEAL_GROW_MS: u32 = 90;
const REVEAL_SETTLE_MS: u32 = 170;
const REVEAL_OVERSHOOT: u32 = 112;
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
    let (font, bold) = crate::fonts::ass_name(&style.font, style.bold);
    let c = |hex: &str| hex_to_ass(hex).unwrap_or("&HFFFFFF&".into()).replace("&H", "&H00").trim_end_matches('&').to_string();
    format!(
        "Style: Caption,{},{},{},{},{},&H80000000,{},0,0,0,100,100,0,0,1,{},{},2,60,60,{},1\n",
        font,
        style.size,
        c(&style.color),
        c(&style.color),
        c(&style.outline_color),
        if bold { -1 } else { 0 },
        style.outline,
        if style.shadow { 3 } else { 0 },
        (style.position * 1920.0).round() as u32,
    )
}

/// ASS captions for the words spoken in `start..end` (ms on the source's
/// clock); event times are relative to `start`. The render uses
/// `build_keyed`; this is for tests.
#[cfg(test)]
pub fn build(words: &[Word], start: u64, end: u64, style: &CaptionStyle) -> String {
    build_keyed(words, start, end, style, &BTreeSet::new())
}

/// `build`, with the words starting at `keys` (ms) as key words when the
/// style shows them.
pub fn build_keyed(words: &[Word], start: u64, end: u64, style: &CaptionStyle, keys: &BTreeSet<u64>) -> String {
    let split = split_fixed(words);
    // A word fixed into several: all its parts are key if it was.
    let keys: BTreeSet<u64> = if style.key_words {
        split.iter().filter(|(_, from)| keys.contains(from)).map(|(w, _)| w.start).collect()
    } else {
        BTreeSet::new()
    };
    let words: Vec<Word> = split.into_iter().map(|(w, _)| w).collect();
    let words: Vec<&Word> = words.iter().filter(|w| w.start >= start && w.start < end).collect();
    let is_key = |w: &Word| keys.contains(&w.start);
    // Key words are bigger: they count for as many characters as they're wide.
    let key_scale = style.key_scale as f64 / 100.0;
    let width = |w: &Word| w.text.chars().count() as f64 * if is_key(w) { key_scale } else { 1.0 };
    let chunks = chunk(&words, style.max_words as usize, style.max_chars(), &width);
    let duration = end - start;
    let mut out = String::from(HEADER) + &style_line(style) + EVENTS;
    let base = hex_to_ass(&style.color).unwrap_or("&HFFFFFF&".into());
    let highlight = hex_to_ass(&style.highlight).unwrap_or("&H00D7FF&".into());
    for (ci, ch) in chunks.iter().enumerate() {
        let last_end = ch.last().map(|w| w.end).unwrap_or(start);
        let next_start = chunks.get(ci + 1).and_then(|c| c.first()).map(|w| w.start);
        let chunk_end = next_start.unwrap_or(u64::MAX).min(last_end + LINGER_MS);
        if style.highlight_mode == "reveal" {
            let beats = beats(ch);
            for (bi, beat) in beats.iter().enumerate() {
                let from = ch[beat.start].start;
                let to = beats.get(bi + 1).map_or(chunk_end, |n| ch[n.start].start);
                let (from, to) = (from.saturating_sub(start).min(duration), to.saturating_sub(start).min(duration));
                if to > from {
                    out.push_str(&revealed(ch, beat.clone(), from, to, style, &is_key));
                }
            }
            continue;
        }
        for (i, w) in ch.iter().enumerate() {
            let from = w.start;
            let to = ch.get(i + 1).map(|n| n.start).unwrap_or(chunk_end);
            let (from, to) = (from.saturating_sub(start).min(duration), to.saturating_sub(start).min(duration));
            if to <= from {
                continue;
            }
            if style.highlight_mode == "box" {
                out.push_str(&boxed(ch, i, from, to, style, &is_key));
                continue;
            }
            let text: Vec<String> = ch
                .iter()
                .enumerate()
                .map(|(j, x)| {
                    let t = clean(&x.text, style.uppercase);
                    let key = is_key(x);
                    let s = style.scale(key);
                    match (j == i, style.highlight_mode.as_str()) {
                        (true, "color") if key => format!("{{\\c{highlight}\\fscx{s}\\fscy{s}}}{t}{{\\c{base}\\fscx100\\fscy100}}"),
                        (true, "color") => format!("{{\\c{highlight}}}{t}{{\\c{base}}}"),
                        // Grows a little as it's spoken, then settles.
                        (true, "pop") => format!(
                            "{{\\c{highlight}\\fscx{p}\\fscy{p}\\t(0,120,\\fscx{s}\\fscy{s})}}{t}{{\\c{base}\\fscx100\\fscy100}}",
                            p = s * 118 / 100
                        ),
                        _ if key => key_word(&t, style),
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

/// A key word drawn in the key color and size, then back to normal.
fn key_word(text: &str, style: &CaptionStyle) -> String {
    let key = hex_to_ass(&style.key_color).unwrap_or("&H3B3BFF&".into());
    let base = hex_to_ass(&style.color).unwrap_or("&HFFFFFF&".into());
    let s = style.key_scale;
    format!("{{\\c{key}\\fscx{s}\\fscy{s}}}{text}{{\\c{base}\\fscx100\\fscy100}}")
}

/// Widest a caption line may be: the frame less the style's side margins.
const MAX_LINE_W: f64 = 1080.0 - 2.0 * 60.0;
/// The box around the spoken word, as shares of the font size: space on
/// the sides, space cut from the line's top and bottom, corner radius.
pub(crate) const BOX_PAD_X: f64 = 0.16;
pub(crate) const BOX_INSET_Y: f64 = 0.04;
pub(crate) const BOX_RADIUS: f64 = 0.2;
/// Spaces are at least this much wider in the "box" style (drawn with
/// `\fscx`), so the box has room between the words; narrow fonts get more
/// (`box_space`). Every space, so words don't move as the box goes from
/// word to word.
pub(crate) const BOX_SPACE: f64 = 1.6;

/// How much wider than normal spaces are in the "box" style: enough for the
/// box's padding on both sides, the outline and a little air.
fn box_space(space: f64, fs: f64, outline: u32) -> f64 {
    let need = 2.0 * BOX_PAD_X * fs + outline as f64 + 0.04 * fs;
    if space <= 0.0 { BOX_SPACE } else { BOX_SPACE.max(need / space) }
}

/// The "box" events for word `active` of a chunk: the text (lines broken
/// here, so the layout is known) and, under it, a rounded box behind the
/// word. The word takes the outline color and loses its outline and shadow.
fn boxed(ch: &[&Word], active: usize, from: u64, to: u64, style: &CaptionStyle, is_key: &dyn Fn(&Word) -> bool) -> String {
    let fs = style.size as f64;
    let space_w = crate::fonts::text_width(&style.font, style.bold, " ", fs);
    let scale = (box_space(space_w, fs, style.outline) * 100.0).round();
    let laid = Laid::new(ch, style, scale / 100.0, is_key);
    let Laid { words, widths, lines, .. } = &laid;
    let gap = format!("{{\\fscx{scale}}} {{\\fscx100}}");

    let color = |hex: &str, def: &str| hex_to_ass(hex).unwrap_or(def.into());
    let base = color(&style.color, "&HFFFFFF&");
    let ink = color(&style.outline_color, "&H000000&");
    let fill = color(&style.highlight, "&H00D7FF&");
    let shadow = if style.shadow { 3 } else { 0 };
    let text = lines
        .iter()
        .map(|line| {
            line.iter()
                .map(|&j| {
                    let key = is_key(ch[j]);
                    if j == active && key {
                        let s = style.key_scale;
                        format!(
                            "{{\\c{ink}\\bord0\\shad0\\fscx{s}\\fscy{s}}}{}{{\\c{base}\\bord{}\\shad{shadow}\\fscx100\\fscy100}}",
                            words[j], style.outline
                        )
                    } else if j == active {
                        format!("{{\\c{ink}\\bord0\\shad0}}{}{{\\c{base}\\bord{}\\shad{shadow}}}", words[j], style.outline)
                    } else if key {
                        key_word(&words[j], style)
                    } else {
                        words[j].clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(&gap)
        })
        .collect::<Vec<_>>()
        .join("\\N");

    // Where the word is: lines are centered and one font size tall, the
    // last one's bottom at the caption position.
    let bottom = 1920.0 - (style.position * 1920.0).round();
    let (left, line_bottom) = laid.place(active, bottom, fs);
    // A key word is bigger, and so is its box.
    let k = style.scale(is_key(ch[active])) as f64 / 100.0;
    let x = left - BOX_PAD_X * fs;
    let y = line_bottom - fs * k + BOX_INSET_Y * fs * k;
    let (bw, bh) = (widths[active] + 2.0 * BOX_PAD_X * fs, fs * k * (1.0 - 2.0 * BOX_INSET_Y));
    let rect = crate::cta::rect(bw, bh, BOX_RADIUS * fs);

    let (from, to) = (timestamp(from), timestamp(to));
    format!(
        "Dialogue: 0,{from},{to},Caption,,0,0,0,,{{\\an7\\pos({},{})\\bord0\\shad0\\1c{fill}\\p1}}{rect}\n\
         Dialogue: 1,{from},{to},Caption,,0,0,0,,{{\\an2\\pos(540,{bottom})\\q2}}{text}\n",
        x.round(),
        y.round(),
    )
}

/// A chunk laid out the way libass draws it with `\\q2` and our own line
/// breaks: each word's text and width, the space between words, and lines
/// of word indexes, as many words as fit.
struct Laid {
    words: Vec<String>,
    widths: Vec<f64>,
    space: f64,
    lines: Vec<Vec<usize>>,
}

impl Laid {
    /// `space_scale`: spaces this many times their normal width. Key words
    /// are as much wider as they're bigger.
    fn new(ch: &[&Word], style: &CaptionStyle, space_scale: f64, is_key: &dyn Fn(&Word) -> bool) -> Self {
        let fs = style.size as f64;
        let words: Vec<String> = ch.iter().map(|w| clean(&w.text, style.uppercase)).collect();
        let width = |t: &str| crate::fonts::text_width(&style.font, style.bold, t, fs);
        let widths: Vec<f64> = words
            .iter()
            .zip(ch)
            .map(|(t, w)| width(t) * style.scale(is_key(w)) as f64 / 100.0)
            .collect();
        let space = width(" ") * space_scale;
        let mut lines: Vec<Vec<usize>> = Vec::new();
        let mut line_w = 0.0;
        for (j, w) in widths.iter().enumerate() {
            match lines.last_mut() {
                Some(line) if line_w + space + w <= MAX_LINE_W => {
                    line.push(j);
                    line_w += space + w;
                }
                _ => {
                    lines.push(vec![j]);
                    line_w = *w;
                }
            }
        }
        Self { words, widths, space, lines }
    }

    /// Word `j`'s left edge and its line's bottom, for text whose last line's
    /// bottom is at `bottom`: lines are centered and one font size tall.
    fn place(&self, j: usize, bottom: f64, fs: f64) -> (f64, f64) {
        let (li, line) = self.lines.iter().enumerate().find(|(_, l)| l.contains(&j)).expect("word in a line");
        let line_w: f64 = line.iter().map(|&i| self.widths[i]).sum::<f64>() + self.space * (line.len() - 1) as f64;
        let before: f64 = line.iter().take_while(|&&i| i != j).map(|&i| self.widths[i] + self.space).sum();
        (540.0 - line_w / 2.0 + before, bottom - (self.lines.len() - li - 1) as f64 * fs)
    }
}

/// With `reveal`: the words of a chunk in the groups they pop in by, a word
/// joining the group before when it starts within `PHRASE_MS` of the one
/// before it.
fn beats(ch: &[&Word]) -> Vec<std::ops::Range<usize>> {
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    for (i, w) in ch.iter().enumerate() {
        match out.last_mut() {
            Some(b) if w.start.saturating_sub(ch[i - 1].start) < PHRASE_MS => b.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}

/// The `reveal` events while `beat` is being spoken: the chunk with the words
/// already spoken showing and the rest hidden, so the layout stays put, and
/// each word of the beat drawn on its own at its place, popping in from
/// nothing (centered, so neighbours don't move). The beat takes the highlight
/// color unless the style has no highlight.
fn revealed(
    ch: &[&Word],
    beat: std::ops::Range<usize>,
    from: u64,
    to: u64,
    style: &CaptionStyle,
    is_key: &dyn Fn(&Word) -> bool,
) -> String {
    let fs = style.size as f64;
    let laid = Laid::new(ch, style, 1.0, is_key);
    let bottom = 1920.0 - (style.position * 1920.0).round();
    let text = laid
        .lines
        .iter()
        .map(|line| {
            line.iter()
                .map(|&j| {
                    let word = if is_key(ch[j]) { key_word(&laid.words[j], style) } else { laid.words[j].clone() };
                    if j == beat.start { format!("{{\\alpha&HFF&}}{word}") } else { word }
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\\N");
    let color = format!("\\c{}", hex_to_ass(&style.highlight).unwrap_or("&H00D7FF&".into()));
    let (from, to) = (timestamp(from), timestamp(to));
    let mut out = String::new();
    // Nothing spoken yet in this chunk: no text event (it would be all hidden).
    if beat.start > 0 {
        out.push_str(&format!("Dialogue: 0,{from},{to},Caption,,0,0,0,,{{\\an2\\pos(540,{bottom})\\q2}}{text}\n"));
    }
    for j in beat {
        let s = style.scale(is_key(ch[j]));
        let overshoot = REVEAL_OVERSHOOT * s / 100;
        let (left, line_bottom) = laid.place(j, bottom, fs);
        let cx = left + laid.widths[j] / 2.0;
        // Centered on the word: \\an5 at the middle of its line.
        let cy = line_bottom - fs / 2.0;
        out.push_str(&format!(
            "Dialogue: 1,{from},{to},Caption,,0,0,0,,{{\\an5\\pos({},{})\\q2{color}\\fscx0\\fscy0\\t(0,{REVEAL_GROW_MS},\\fscx{overshoot}\\fscy{overshoot})\\t({REVEAL_GROW_MS},{REVEAL_SETTLE_MS},\\fscx{s}\\fscy{s})}}{}\n",
            cx.round(),
            cy.round(),
            laid.words[j],
        ));
    }
    out
}

/// A word the user fixed into several ("dela" → "de la", or words added
/// after it) becomes separate words again, so each is highlighted on its
/// own: they share its time, up to the next word, by length. Each with the
/// start of the word it came from.
fn split_fixed(words: &[Word]) -> Vec<(Word, u64)> {
    let mut out = Vec::with_capacity(words.len());
    for (i, w) in words.iter().enumerate() {
        let parts: Vec<&str> = w.text.split_whitespace().collect();
        if parts.len() < 2 {
            out.push((w.clone(), w.start));
            continue;
        }
        let until = words.get(i + 1).map_or(w.end, |n| n.start.max(w.end)).max(w.start + 1);
        let total: usize = parts.iter().map(|p| p.chars().count()).sum::<usize>().max(1);
        let span = (until - w.start) as f64;
        let mut at = 0usize;
        for p in &parts {
            let from = w.start + (span * at as f64 / total as f64) as u64;
            at += p.chars().count();
            let to = w.start + (span * at as f64 / total as f64) as u64;
            out.push((Word { start: from, end: to.min(until), text: p.to_string() }, w.start));
        }
    }
    out
}

/// Group words into short chunks: break on length (`width`: a word's length
/// in characters), pauses and punctuation.
fn chunk<'a>(words: &[&'a Word], max_words: usize, max_chars: usize, width: &dyn Fn(&Word) -> f64) -> Vec<Vec<&'a Word>> {
    let mut chunks: Vec<Vec<&Word>> = Vec::new();
    let mut cur: Vec<&Word> = Vec::new();
    for &w in words {
        if let Some(prev) = cur.last() {
            let chars: f64 = cur.iter().map(|x| width(x) + 1.0).sum::<f64>() + width(w);
            if cur.len() >= max_words || chars > max_chars as f64 || w.start.saturating_sub(prev.end) > CHUNK_PAUSE_MS {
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

    #[test]
    fn splits_words_fixed_into_several() {
        let words = [w(1000, 1200, "dela"), w(1300, 1500, "partida")];
        let mut fixed = words.clone();
        fixed[0].text = "de la".into();
        let out: Vec<Word> = split_fixed(&fixed).into_iter().map(|(w, _)| w).collect();
        let texts: Vec<&str> = out.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["de", "la", "partida"]);
        // "de la" shares 1000..1300 (up to the next word) by length.
        assert_eq!((out[0].start, out[1].start, out[1].end), (1000, 1150, 1300));
        // Each gets its own highlighted event.
        let ass = build(&fixed, 0, 5000, &CaptionStyle::default());
        assert!(events(&ass).len() >= 3, "{ass}");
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
        let plain = |w: &Word| w.text.chars().count() as f64;
        let texts: Vec<String> = chunk(&refs, 3, 18, &plain)
            .iter()
            .map(|c| c.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "))
            .collect();
        assert_eq!(texts, ["hola,", "qué", "pasa un dos", "tres"]);
        // A bigger key word takes more room: "mataste" at 140% doesn't fit
        // with "me" and "otra" in 18 characters any more.
        let words = [w(0, 200, "me"), w(200, 400, "mataste"), w(400, 600, "otra"), w(600, 800, "vez")];
        let refs: Vec<&Word> = words.iter().collect();
        let len = |c: &Vec<Vec<&Word>>| c.iter().map(|c| c.len()).collect::<Vec<_>>();
        assert_eq!(len(&chunk(&refs, 3, 18, &plain)), [3, 1]);
        let keyed = |w: &Word| w.text.chars().count() as f64 * if w.text == "mataste" { 1.4 } else { 1.0 };
        assert_eq!(len(&chunk(&refs, 4, 16, &keyed)), [2, 2]);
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
        let google = CaptionStyle { font: " Montserrat ".into(), ..CaptionStyle::default() }.sanitized();
        assert_eq!(google.font, "Montserrat");
        let bad = CaptionStyle { font: "../Wingdings".into(), color: "red".into(), size: 5, max_words: 0, ..CaptionStyle::default() }.sanitized();
        assert_eq!((bad.font.as_str(), bad.color.as_str(), bad.size, bad.max_words), ("Arial Black", "#ffffff", 40, 1));
    }

    #[test]
    fn box_sits_behind_the_spoken_word() {
        let style = CaptionStyle { highlight_mode: "box".into(), max_words: 5, ..CaptionStyle::default() }.sanitized();
        let words = [w(0, 300, "let"), w(300, 600, "me"), w(600, 900, "show")];
        let ass = build(&words, 0, 2000, &style);
        let ev = events(&ass);
        // Per word: a box (layer 0) and the text (layer 1).
        assert_eq!(ev.len(), 6, "{ass}");
        let boxes: Vec<f64> = ev
            .iter()
            .filter(|l| l.starts_with("Dialogue: 0,"))
            .map(|l| l.split("\\pos(").nth(1).unwrap().split(',').next().unwrap().parse().unwrap())
            .collect();
        // The box moves right word by word and stays on the frame.
        assert!(boxes.windows(2).all(|p| p[1] > p[0]) && boxes[0] > 0.0, "{boxes:?}");
        // The spoken word is in the outline color, without its outline.
        assert!(ev[1].contains("{\\c&H000000&\\bord0\\shad0}LET{"), "{}", ev[1]);
        assert!(ev[5].contains("{\\c&H000000&\\bord0\\shad0}SHOW{"), "{}", ev[5]);
    }

    #[test]
    fn box_wraps_long_chunks() {
        let style = CaptionStyle { highlight_mode: "box".into(), max_words: 5, size: 120, ..CaptionStyle::default() };
        let words = [w(0, 100, "okay"), w(100, 200, "let"), w(200, 300, "me"), w(300, 400, "show"), w(400, 500, "something")];
        // One chunk regardless of max_chars, to force the wrap.
        let ch: Vec<&Word> = words.iter().collect();
        let out = boxed(&ch, 4, 0, 500, &style, &|_| false);
        assert!(out.contains("\\N"), "{out}");
        let y: f64 = out.split("\\pos(").nth(1).unwrap().split([',', ')']).nth(1).unwrap().parse().unwrap();
        // The last word is on the second line, its box one line above the bottom.
        let bottom = 1920.0 - (style.position * 1920.0).round();
        assert!((y - (bottom - 120.0 + BOX_INSET_Y * 120.0)).abs() < 1.0, "{y}");
    }

    #[test]
    fn key_words_keep_their_color_and_size() {
        let words = [w(0, 300, "no"), w(300, 600, "puede"), w(600, 900, "ser")];
        let keys = BTreeSet::from([300, 600]);
        let style = CaptionStyle { key_words: true, ..CaptionStyle::default() };
        let ev: Vec<String> = events(&build_keyed(&words, 0, 2000, &style, &keys)).into_iter().map(String::from).collect();
        // While "no" is spoken: PUEDE and SER in the key color (#ff3b3b), 115%.
        assert_eq!(
            ev[0],
            "Dialogue: 0,0:00:00.00,0:00:00.30,Caption,,0,0,0,,{\\c&H00D7FF&}NO{\\c&HFFFFFF&} \
{\\c&H3B3BFF&\\fscx115\\fscy115}PUEDE{\\c&HFFFFFF&\\fscx100\\fscy100} \
{\\c&H3B3BFF&\\fscx115\\fscy115}SER{\\c&HFFFFFF&\\fscx100\\fscy100}"
        );
        // A key word being spoken takes the highlight color, keeping its size.
        assert!(ev[1].contains("{\\c&H00D7FF&\\fscx115\\fscy115}PUEDE{"), "{}", ev[1]);
        // Off in the style: no key words, whatever is marked.
        let off = build_keyed(&words, 0, 2000, &CaptionStyle::default(), &keys);
        assert!(!off.contains("&H3B3BFF&") && !off.contains("fscx115"), "{off}");
        // Pop grows a key word from its own size.
        let pop = CaptionStyle { highlight_mode: "pop".into(), ..style.clone() };
        assert!(build_keyed(&words, 0, 2000, &pop, &keys).contains("\\fscx135\\fscy135\\t(0,120,\\fscx115\\fscy115)"));
    }

    #[test]
    fn a_key_word_fixed_into_several_stays_key() {
        let mut words = [w(0, 300, "nopuede"), w(400, 600, "ser")];
        words[0].text = "no puede".into();
        let style = CaptionStyle { key_words: true, max_words: 5, ..CaptionStyle::default() };
        let ass = build_keyed(&words, 0, 2000, &style, &BTreeSet::from([0]));
        assert!(ass.contains("{\\c&H3B3BFF&\\fscx115\\fscy115}PUEDE{"), "{ass}");
    }

    #[test]
    fn key_words_get_room_and_a_bigger_box() {
        let style = CaptionStyle { highlight_mode: "box".into(), key_words: true, max_words: 5, ..CaptionStyle::default() }.sanitized();
        let words = [w(0, 300, "gg"), w(300, 600, "gg")];
        let ch: Vec<&Word> = words.iter().collect();
        let width = |out: &str| -> f64 {
            // The box's drawing: "m x0 y0 ... " — its widest x.
            let draw = out.lines().next().unwrap().split("\\p1}").nth(1).unwrap();
            draw.split_whitespace().filter_map(|t| t.parse::<f64>().ok()).step_by(2).fold(0.0, f64::max)
        };
        let plain = boxed(&ch, 1, 0, 300, &style, &|_| false);
        let keyed = boxed(&ch, 1, 0, 300, &style, &|x: &Word| x.start == 300);
        assert!(width(&keyed) > width(&plain) * 1.05, "{plain}\n{keyed}");
        assert!(keyed.contains("\\fscx115\\fscy115}GG{"), "{keyed}");
    }

    #[test]
    fn reveal_pops_words_in_and_groups_fast_ones() {
        let style = CaptionStyle { highlight_mode: "reveal".into(), max_words: 5, ..CaptionStyle::default() }.sanitized();
        // "let" alone; "me" and "show" start 100 ms apart, so they pop in together.
        let words = [w(0, 300, "let"), w(400, 500, "me"), w(500, 900, "show")];
        let ass = build(&words, 0, 2000, &style);
        let ev = events(&ass);
        // Beat 1: only the popping word. Beat 2: the text with LET, then ME and SHOW popping.
        assert_eq!(ev.len(), 4, "{ass}");
        assert!(ev[0].starts_with("Dialogue: 1,0:00:00.00,0:00:00.40,") && ev[0].contains("\\fscx0\\fscy0") && ev[0].ends_with("LET"));
        assert!(ev[1].starts_with("Dialogue: 0,0:00:00.40,") && ev[1].contains("}LET {\\alpha&HFF&}ME SHOW"), "{}", ev[1]);
        assert!(ev[2].ends_with("ME") && ev[3].ends_with("SHOW") && ev[2].contains("\\c&H00D7FF&"));
        // Each word pops at its own place: SHOW right of ME, on the same line.
        let pos = |l: &str| -> (f64, f64) {
            let p = l.split("\\pos(").nth(1).unwrap();
            let mut n = p[..p.find(')').unwrap()].split(',').map(|v| v.parse::<f64>().unwrap());
            (n.next().unwrap(), n.next().unwrap())
        };
        let ((mx, my), (sx, sy)) = (pos(&ev[2]), pos(&ev[3]));
        assert!(sx > mx && my == sy, "{mx},{my} {sx},{sy}");
        // The old switch becomes the mode, and isn't saved any more.
        let old: CaptionStyle = serde_json::from_str(r#"{"highlightMode":"color","reveal":true}"#).unwrap();
        let old = old.sanitized();
        assert_eq!(old.highlight_mode, "reveal");
        assert!(!serde_json::to_string(&old).unwrap().contains("\"reveal\":"));
        // Box keeps its own events.
        let boxed = CaptionStyle { highlight_mode: "box".into(), ..style };
        assert!(!build(&words, 0, 2000, &boxed).contains("\\fscx0"));
    }
}

/// Writes a sample with key words to `ASS_OUT`, to look at in a frame:
/// `ASS_OUT=/tmp/c.ass MODE=box cargo test sample_key_words -- --ignored`.
#[cfg(test)]
#[test]
#[ignore]
fn sample_key_words() {
    let w = |start: u64, text: &str| Word { start, end: start + 300, text: text.into() };
    let words = [w(0, "no"), w(300, "puede"), w(600, "ser,"), w(1000, "me"), w(1300, "mató"), w(1600, "otra"), w(1900, "vez")];
    let mode = std::env::var("MODE").unwrap_or("color".into());
    let style = CaptionStyle { key_words: true, highlight_mode: mode, max_words: 4, ..CaptionStyle::default() }.sanitized();
    let ass = build_keyed(&words, 0, 3000, &style, &BTreeSet::from([300, 600, 1300]));
    std::fs::write(std::env::var("ASS_OUT").unwrap(), ass).unwrap();
}
