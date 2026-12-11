//! The hook: the clip's title over its first seconds ("NO PUEDE SER 😳"),
//! the way most shorts open. ASS events added to the captions, like the call
//! to action (`cta.rs`), whose animations it shares.
//!
//! - `box`: each line on its own rounded box (TikTok style), text in a color
//!   that reads on it.
//! - `outline`: the text with a thick outline, like the captions.
//!
//! In the captions' font. Long titles wrap to at most `MAX_LINES` lines,
//! shrinking first. The editor's preview mirrors this (src/views/HookEditor.tsx).

use serde::{Deserialize, Serialize};

use crate::captions::CaptionStyle;
use crate::cta::{ass_color, enter, escape, exit, luminance, parse_hex, rect, El, EXIT_MS};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Hook {
    /// Off by default, so saved layouts render as before.
    pub enabled: bool,
    /// How long it stays, from the clip's start.
    pub seconds: u32,
    /// "box" | "outline"
    pub style: String,
    /// "#rrggbb": the box's color, or the text's with `outline`.
    pub color: String,
    /// Font size on the 1080×1920 clip (shrinks for long titles).
    pub size: u32,
    pub uppercase: bool,
    /// Vertical center, as a share of the height (centered across).
    pub y: f64,
    /// "pop" | "slide" | "fade", like the call to action; it leaves the same way.
    pub animation: String,
}

/// Where a new hook sits: the top third, below the apps' top bar
/// (`src/lib/safeAreas.ts`).
const DEFAULT_Y: f64 = 0.22;

impl Default for Hook {
    fn default() -> Self {
        Self {
            enabled: false,
            seconds: 3,
            style: "box".into(),
            color: "#ffffff".into(),
            size: 72,
            uppercase: true,
            y: DEFAULT_Y,
            animation: "pop".into(),
        }
    }
}

pub const STYLES: [&str; 2] = ["box", "outline"];

impl Hook {
    pub fn sanitized(mut self) -> Self {
        let d = Self::default();
        self.seconds = self.seconds.clamp(1, 8);
        if !STYLES.contains(&self.style.as_str()) {
            self.style = d.style;
        }
        if parse_hex(&self.color).is_none() {
            self.color = d.color;
        }
        self.size = self.size.clamp(MIN_SIZE as u32, 120);
        self.y = if self.y.is_finite() { self.y.clamp(0.0, 1.0) } else { DEFAULT_Y };
        if !crate::cta::ANIMATIONS.contains(&self.animation.as_str()) {
            self.animation = d.animation;
        }
        self
    }
}

// Geometry, as shares of the font size unless said. Keep in sync with HookEditor.tsx.
/// Widest a line of text may be, in clip pixels.
pub const MAX_W: f64 = 900.0;
pub const MAX_LINES: usize = 3;
/// Long titles shrink to this before they're cut.
const MIN_SIZE: f64 = 40.0;
const SHRINK_STEP: f64 = 4.0;
/// The box around a line: space on the sides, height, corner radius.
pub const PAD_X: f64 = 0.28;
pub const BOX_H: f64 = 1.22;
pub const RADIUS: f64 = 0.22;
/// From one line's center to the next: a little less than a box, so the
/// boxes touch.
pub const LINE_STEP: f64 = 1.18;
/// Outline thickness with `outline`.
pub const OUTLINE: f64 = 0.09;
/// It comes in this long after the clip starts.
const START_MS: u64 = 100;

/// The title in lines that fit `MAX_W`, and the font size that made them fit.
fn wrap(title: &str, style: &CaptionStyle, size: f64) -> (Vec<String>, f64) {
    let words: Vec<&str> = title.split_whitespace().collect();
    let width = |t: &str, fs: f64| crate::fonts::text_width(&style.font, style.bold, t, fs);
    let mut fs = size;
    loop {
        let mut lines: Vec<String> = Vec::new();
        for w in &words {
            match lines.last_mut() {
                Some(line) if width(&format!("{line} {w}"), fs) <= MAX_W => {
                    line.push(' ');
                    line.push_str(w);
                }
                _ => lines.push(w.to_string()),
            }
        }
        let fits_width = lines.iter().all(|l| width(l, fs) <= MAX_W);
        if (lines.len() <= MAX_LINES && fits_width) || fs - SHRINK_STEP < MIN_SIZE {
            if lines.len() > MAX_LINES {
                lines.truncate(MAX_LINES);
                lines[MAX_LINES - 1].push('…');
            }
            return (lines, fs);
        }
        fs -= SHRINK_STEP;
    }
}

/// ASS events for `title` over the start of a clip `duration_ms` long, or "".
pub fn events(hook: &Hook, title: &str, style: &CaptionStyle, duration_ms: u64) -> String {
    let title = title.trim();
    if !hook.enabled || title.is_empty() || duration_ms < 1000 {
        return String::new();
    }
    let title = if hook.uppercase { title.to_uppercase() } else { title.to_string() };
    let (lines, fs) = wrap(&title, style, hook.size as f64);
    let (font, bold) = crate::fonts::ass_name(&style.font, style.bold);
    let (r, g, b) = parse_hex(&hook.color).unwrap_or((255, 255, 255));
    let color = ass_color(r, g, b);
    let font_tags = format!("\\fn{font}\\b{}\\fs{fs:.0}", if bold { 1 } else { 0 });
    let text_tags = if hook.style == "outline" {
        let edge = if luminance(r, g, b) < 0.15 { "&HFFFFFF&" } else { "&H000000&" };
        format!("{font_tags}\\1c{color}\\3c{edge}\\bord{:.0}\\shad3\\4c&H000000&\\4a&H80&", (OUTLINE * fs).max(2.0))
    } else {
        let ink = if luminance(r, g, b) > 0.6 { "&H000000&" } else { "&HFFFFFF&" };
        format!("{font_tags}\\1c{ink}\\bord0\\shad0")
    };

    let box_h = BOX_H * fs;
    let step = LINE_STEP * fs;
    let block_h = (lines.len() - 1) as f64 * step + box_h;
    let top = (hook.y * 1920.0 - block_h / 2.0).clamp(0.0, 1920.0 - block_h);
    let center = (540.0, top + block_h / 2.0);

    let mut els = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let cy = top + box_h / 2.0 + i as f64 * step;
        if hook.style == "box" {
            let w = crate::fonts::text_width(&style.font, style.bold, line, fs) + 2.0 * PAD_X * fs;
            els.push(El {
                layer: 20,
                cx: 540.0,
                cy,
                tags: format!("\\bord0\\shad0\\1c{color}\\p1"),
                content: rect(w, box_h, RADIUS * fs),
            });
        }
        els.push(El { layer: 21, cx: 540.0, cy, tags: text_tags.clone(), content: escape(line) });
    }

    let to = (hook.seconds as u64 * 1000).min(duration_ms);
    let leave = to >= START_MS + EXIT_MS + 600;
    let stay = if leave { to - EXIT_MS } else { to };
    let mut out = String::new();
    for e in &els {
        out += &enter(e, center, &hook.animation, START_MS, stay);
        if leave {
            out += &exit(e, center, &hook.animation, stay, to);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on() -> Hook {
        Hook { enabled: true, ..Hook::default() }
    }

    #[test]
    fn nothing_when_off_or_without_a_title() {
        let style = CaptionStyle::default();
        assert_eq!(events(&Hook::default(), "hola", &style, 30_000), "");
        assert_eq!(events(&on(), "   ", &style, 30_000), "");
    }

    #[test]
    fn a_box_per_line_over_the_first_seconds() {
        let style = CaptionStyle::default();
        let ev = events(&on(), "no puede ser", &style, 30_000);
        // One line: a box and its text, each growing, settling and leaving.
        assert_eq!(ev.lines().count(), 6, "{ev}");
        assert!(ev.contains("NO PUEDE SER") && ev.contains("\\p1"));
        // Black text on the default white box, in the captions' font.
        assert!(ev.contains("\\fnArial Black") && ev.contains("\\1c&H000000&"));
        // Gone by 3 s, leaving over its last 250 ms.
        assert!(ev.lines().any(|l| l.contains(",0:00:02.75,0:00:03.00,")));
        assert!(!ev.contains("0:00:03.01"));
    }

    #[test]
    fn long_titles_wrap_then_shrink_then_cut() {
        let style = CaptionStyle::default();
        let (lines, fs) = wrap("el clip más gracioso de todo el stream de hoy", &style, 72.0);
        assert!(lines.len() > 1 && lines.len() <= MAX_LINES, "{lines:?}");
        assert_eq!(fs, 72.0);
        let long = "palabra ".repeat(40);
        let (lines, fs) = wrap(long.trim(), &style, 72.0);
        assert_eq!(lines.len(), MAX_LINES);
        assert!(lines[2].ends_with('…') && fs < 72.0);
        // Every line fits.
        assert!(lines.iter().all(|l| crate::fonts::text_width(&style.font, style.bold, l, fs) <= MAX_W + fs));
    }

    #[test]
    fn outline_style_and_sanitizing() {
        let style = CaptionStyle::default();
        let h = Hook { style: "outline".into(), color: "#ffd700".into(), ..on() };
        let ev = events(&h, "hola", &style, 30_000);
        assert!(!ev.contains("\\p1") && ev.contains("\\1c&H00D7FF&") && ev.contains("\\3c&H000000&"));
        let bad = Hook { seconds: 0, style: "wavy".into(), color: "red".into(), size: 5, y: f64::NAN, ..on() }.sanitized();
        assert_eq!((bad.seconds, bad.style.as_str(), bad.color.as_str(), bad.size, bad.y), (1, "box", "#ffffff", 40, DEFAULT_Y));
    }
}
