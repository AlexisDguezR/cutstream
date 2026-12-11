//! Subtle @handle watermark over the 9:16 clip (static corner).
//! Rendered as ASS dialogue lines so it works with every ffmpeg build (no libfreetype required).

use serde::{Deserialize, Serialize};

use crate::cta::escape;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Watermark {
    pub enabled: bool,
    pub text: String,
    /// "top-left" | "top-right" | "bottom-left" | "bottom-right"
    pub position: String,
    /// 0.15..0.90
    pub opacity: f64,
}

impl Default for Watermark {
    fn default() -> Self {
        Self {
            enabled: false,
            text: String::new(),
            position: "bottom-right".into(),
            opacity: 0.45,
        }
    }
}

impl Watermark {
    pub fn sanitized(mut self) -> Self {
        if !matches!(self.position.as_str(), "top-left" | "top-right" | "bottom-left" | "bottom-right") {
            self.position = "bottom-right".into();
        }
        self.opacity = self.opacity.clamp(0.15, 0.9);
        self
    }
}

fn ass_time(ms: u64) -> String {
    let cs = (ms + 5) / 10;
    let s = cs / 100;
    format!("{}:{:02}:{:02}.{:02}", s / 3600, (s / 60) % 60, s % 60, cs % 100)
}

/// ASS Dialogue line for the static corner watermark across `0..duration_ms`.
pub fn events(w: &Watermark, duration_ms: u64) -> String {
    let text = w.text.trim();
    if !w.enabled || text.is_empty() || duration_ms == 0 {
        return String::new();
    }
    let alpha = ((1.0 - w.opacity.clamp(0.15, 0.9)) * 255.0).round() as u8;
    let border_alpha = (alpha as u16 + 40).min(255) as u8;
    let base = format!(
        "\\fnArial\\fs40\\b1\\bord2\\shad0\\1c&HFFFFFF&\\3c&H000000&\\1a&H{alpha:02X}&\\3a&H{border_alpha:02X}&"
    );
    let safe_text = escape(text);
    let pos = match w.position.as_str() {
        "top-left" => "\\an7\\pos(36,48)",
        "top-right" => "\\an9\\pos(1044,48)",
        "bottom-left" => "\\an1\\pos(36,1856)",
        _ => "\\an3\\pos(1044,1856)",
    };
    format!(
        "Dialogue: 4,0:00:00.00,{},Default,,0,0,0,,{{{base}{pos}}}{safe_text}\n",
        ass_time(duration_ms)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_watermark_emits_ass_dialogue() {
        let w = Watermark {
            enabled: true,
            text: "@alexis".into(),
            position: "top-left".into(),
            opacity: 0.5,
        };
        let s = events(&w, 10_000);
        assert!(s.contains("\\an7\\pos(36,48)"));
        assert!(s.contains("@alexis"));
    }
}
