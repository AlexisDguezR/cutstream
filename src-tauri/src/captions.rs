//! Burned-in captions as ASS subtitles (rendered by ffmpeg's libass).
//!
//! TikTok style: short chunks of up to 3 words, uppercase, white with a thick
//! black outline, in the lower middle of the 1080×1920 frame (above the
//! platform's buttons and description). The word being spoken is highlighted:
//! each word gets its own event showing the whole chunk with that word in the
//! highlight color.

use crate::transcribe::Word;

/// Max words per caption chunk.
const CHUNK_WORDS: usize = 3;
/// Max characters per chunk, so it fits on one line at this size.
const CHUNK_CHARS: usize = 18;
/// A pause longer than this starts a new chunk.
const CHUNK_PAUSE_MS: u64 = 400;
/// How long a chunk stays up after its last word if nothing follows.
const LINGER_MS: u64 = 600;
/// Highlight color (ASS is &HBBGGRR&): #FFD700 gold.
const HIGHLIGHT: &str = "&H00D7FF&";

const HEADER: &str = "[Script Info]
ScriptType: v4.00+
PlayResX: 1080
PlayResY: 1920
WrapStyle: 0
ScaledBorderAndShadow: yes

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Caption,Arial Black,86,&H00FFFFFF,&H00FFFFFF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,7,3,2,60,60,520,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
";

/// ASS captions for the words spoken in `start..end` (ms on the source's
/// clock); event times are relative to `start`.
pub fn build(words: &[Word], start: u64, end: u64) -> String {
    let words: Vec<&Word> = words.iter().filter(|w| w.start >= start && w.start < end).collect();
    let chunks = chunk(&words);
    let duration = end - start;
    let mut out = String::from(HEADER);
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
                    let t = clean(&x.text);
                    if j == i { format!("{{\\c{HIGHLIGHT}}}{t}{{\\c&HFFFFFF&}}") } else { t }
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
fn chunk<'a>(words: &[&'a Word]) -> Vec<Vec<&'a Word>> {
    let mut chunks: Vec<Vec<&Word>> = Vec::new();
    let mut cur: Vec<&Word> = Vec::new();
    for &w in words {
        if let Some(prev) = cur.last() {
            let chars: usize = cur.iter().map(|x| x.text.chars().count() + 1).sum::<usize>() + w.text.chars().count();
            if cur.len() >= CHUNK_WORDS || chars > CHUNK_CHARS || w.start.saturating_sub(prev.end) > CHUNK_PAUSE_MS {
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

/// Uppercase, without characters that mean something to ASS.
fn clean(text: &str) -> String {
    text.chars().filter(|c| !matches!(c, '{' | '}' | '\\' | '\n' | '\r')).collect::<String>().to_uppercase()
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
        let ass = build(&words, 10_000, 20_000);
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
        let texts: Vec<String> = chunk(&refs)
            .iter()
            .map(|c| c.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "))
            .collect();
        assert_eq!(texts, ["hola,", "qué", "pasa un dos", "tres"]);
    }

    #[test]
    fn stays_inside_the_clip_and_strips_ass_codes() {
        let words = [w(500, 900, "antes"), w(1000, 1500, "{\\b1}hola"), w(9_800, 10_400, "fin")];
        let ass = build(&words, 1000, 10_000);
        let ev = events(&ass);
        assert!(ev.iter().all(|e| !e.contains("ANTES")));
        assert!(ev.iter().any(|e| e.contains("B1}HOLA") == false && e.contains("B1HOLA")));
        // "fin" starts inside the clip; its event is cut at the clip end.
        assert!(ev.last().unwrap().contains(",0:00:08.80,0:00:09.00,"));
    }
}
