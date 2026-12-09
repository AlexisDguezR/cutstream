//! Call to action ("Sígueme en Twitch · @handle"), drawn as ASS events on top
//! of the captions, so libass renders it sharp with its own animations and
//! no extra ffmpeg work.
//!
//! - `bar`: a pill with the platform's logo for the whole clip.
//! - `start`: the same pill over the first seconds.
//! - `end`: an end card over the last seconds (dimmed video, big logo).
//!
//! Logos are SVG paths (`platforms.rs`) converted to ASS drawings. Text is
//! measured with the caption font so the pill fits it; the editor's CSS
//! preview mirrors this geometry (src/views/LayoutEditor.tsx).

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use crate::captions::timestamp;
use crate::platforms;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Cta {
    pub enabled: bool,
    /// "twitch" | "youtube" | "kick" | "tiktok" | "instagram" | "x"
    pub platform: String,
    /// Shown as typed, e.g. "@t1mk1ll3r4ll" or "twitch.tv/t1mk1ll3r4ll".
    pub handle: String,
    /// Line above the handle; empty = "Sígueme en Twitch" in the stream's language.
    pub text: String,
    /// "bar" (whole clip) | "start" (first seconds) | "end" (end card)
    pub mode: String,
    /// How long `start` and `end` stay up.
    pub seconds: u32,
    /// Where the pill goes: "top" | "bottom".
    pub position: String,
    /// "#rrggbb"; empty = the platform's color.
    pub color: String,
}

impl Default for Cta {
    fn default() -> Self {
        Self {
            enabled: false,
            platform: "twitch".into(),
            handle: String::new(),
            text: String::new(),
            mode: "end".into(),
            seconds: 3,
            position: "bottom".into(),
            color: String::new(),
        }
    }
}

impl Cta {
    pub fn sanitized(mut self) -> Self {
        if !platforms::PLATFORMS.iter().any(|p| p.id == self.platform) {
            self.platform = "twitch".into();
        }
        if !matches!(self.mode.as_str(), "bar" | "start" | "end") {
            self.mode = "end".into();
        }
        if self.position != "top" {
            self.position = "bottom".into();
        }
        self.seconds = self.seconds.clamp(1, 10);
        if !self.color.is_empty() && parse_hex(&self.color).is_none() {
            self.color.clear();
        }
        self.handle = self.handle.trim().chars().take(40).collect();
        self.text = self.text.trim().chars().take(40).collect();
        self
    }
}

/// "Follow me on" in the stream's language.
fn follow_text(language: Option<&str>, platform: &str) -> String {
    let lead = match language.unwrap_or("") {
        "es" => "Sígueme en",
        "pt" => "Me siga no",
        "fr" => "Suis-moi sur",
        "it" => "Seguimi su",
        "de" => "Folge mir auf",
        _ => "Follow me on",
    };
    format!("{lead} {platform}")
}

// Geometry in clip pixels (1080×1920). Keep in sync with LayoutEditor.tsx.
const PILL_H: f64 = 144.0;
const PILL_PAD: f64 = 18.0;
const PILL_ICON_D: f64 = 108.0;
const PILL_ICON: f64 = 60.0;
const PILL_GAP: f64 = 22.0;
const PILL_RIGHT: f64 = 44.0;
const PILL_LABEL_FS: f64 = 40.0;
/// Vertical centers of the two lines, from the pill's top.
const PILL_LABEL_Y: f64 = 50.0;
const PILL_HANDLE_Y: f64 = 96.0;
const PILL_HANDLE_FS: f64 = 64.0;
const PILL_TOP_Y: f64 = 150.0;
const PILL_BOTTOM_Y: f64 = 1512.0;
const PILL_MAX_W: f64 = 1000.0;
const END_CIRCLE_D: f64 = 240.0;
const END_ICON: f64 = 132.0;
const END_CIRCLE_Y: f64 = 640.0;
const END_LABEL_Y: f64 = 944.0;
const END_LABEL_FS: f64 = 52.0;
const END_HANDLE_Y: f64 = 1024.0;
const END_HANDLE_FS: f64 = 96.0;
const END_MAX_W: f64 = 980.0;
const FONT: &str = "Arial Black";

/// ASS events for the call to action in a clip `duration_ms` long, or "".
pub fn events(cta: &Cta, duration_ms: u64, language: Option<&str>) -> String {
    if !cta.enabled || cta.handle.is_empty() || duration_ms < 1000 {
        return String::new();
    }
    let platform = platforms::find(&cta.platform);
    let color = if cta.color.is_empty() { platform.color } else { cta.color.as_str() };
    let (r, g, b) = parse_hex(color).unwrap_or((145, 70, 255));
    let bg = ass_color(r, g, b);
    let fg = if luminance(r, g, b) > 0.6 { "&H000000&" } else { "&HFFFFFF&" };
    let label = if cta.text.is_empty() { follow_text(language, platform.name) } else { cta.text.clone() }.to_uppercase();
    let handle = escape(&cta.handle);
    let label = escape(&label);
    let secs = cta.seconds as u64 * 1000;

    if cta.mode == "end" {
        let from = duration_ms.saturating_sub(secs);
        let to = duration_ms;
        let mut out = format!(
            "Dialogue: 10,{},{},Caption,,0,0,0,,{{\\an7\\pos(0,0)\\bord0\\shad0\\1c&H000000&\\1a&H59&\\fad(300,0)\\p1}}{}\n",
            timestamp(from),
            timestamp(to),
            rect(1080.0, 1920.0, 0.0)
        );
        let circle = rect(END_CIRCLE_D, END_CIRCLE_D, END_CIRCLE_D / 2.0);
        let edge = if luminance(r, g, b) < 0.15 { "\\bord4\\3c&HFFFFFF&\\3a&H90&" } else { "\\bord0" };
        let ccy = END_CIRCLE_Y + END_CIRCLE_D / 2.0;
        let draw = icon(platform.path, END_ICON);
        let label_fs = fit(&label, END_LABEL_FS, END_MAX_W);
        let handle_fs = fit(&cta.handle, END_HANDLE_FS, END_MAX_W);
        let els = [
            El { layer: 11, cx: 540.0, cy: ccy + 10.0, tags: "\\bord0\\shad0\\blur14\\1c&H000000&\\1a&H70&\\p1".into(), content: circle.clone() },
            El { layer: 12, cx: 540.0, cy: ccy, tags: format!("{edge}\\shad0\\1c{bg}\\p1"), content: circle },
            El { layer: 13, cx: 540.0, cy: ccy, tags: format!("\\bord0\\shad0\\1c{fg}\\p3"), content: draw },
            El { layer: 13, cx: 540.0, cy: END_LABEL_Y, tags: format!("\\fn{FONT}\\fs{label_fs:.0}\\bord0\\shad2\\4a&H60&\\1c&HFFFFFF&\\1a&H20&"), content: label },
            El { layer: 13, cx: 540.0, cy: END_HANDLE_Y, tags: format!("\\fn{FONT}\\fs{handle_fs:.0}\\bord0\\shad3\\4a&H60&\\1c&HFFFFFF&"), content: handle },
        ];
        let center = (540.0, (END_CIRCLE_Y + END_HANDLE_Y + 50.0) / 2.0);
        for e in &els {
            out += &pop(e, center, from, to, 0);
        }
        return out;
    }

    // Pill: logo in a white circle, then the two lines of text.
    let (from, to, fade_out) = match cta.mode.as_str() {
        "start" => (300, (300 + secs).min(duration_ms), 300),
        _ => (400, duration_ms, 0),
    };
    let text_x = PILL_PAD + PILL_ICON_D + PILL_GAP;
    let room = PILL_MAX_W - text_x - PILL_RIGHT;
    let label_fs = fit(&label, PILL_LABEL_FS, room);
    let handle_fs = fit(&cta.handle, PILL_HANDLE_FS, room);
    let label_w = text_width(&label, label_fs);
    let handle_w = text_width(&cta.handle, handle_fs);
    let w = (text_x + label_w.max(handle_w) + PILL_RIGHT).round();
    let x = ((1080.0 - w) / 2.0).round();
    let y = if cta.position == "top" { PILL_TOP_Y } else { PILL_BOTTOM_Y };
    let pill = rect(w, PILL_H, PILL_H / 2.0);
    // A dark pill gets a light outline so it shows on dark games.
    let edge = if luminance(r, g, b) < 0.15 { "\\bord3\\3c&HFFFFFF&\\3a&H90&" } else { "\\bord0" };
    let icon_color = if luminance(r, g, b) > 0.85 { "&H000000&".to_string() } else { bg.clone() };
    let draw = icon(platform.path, PILL_ICON);
    let (pcx, pcy) = (x + w / 2.0, y + PILL_H / 2.0);
    let icx = x + PILL_PAD + PILL_ICON_D / 2.0;
    let els = [
        El { layer: 10, cx: pcx, cy: pcy + 8.0, tags: "\\bord0\\shad0\\blur12\\1c&H000000&\\1a&H80&\\p1".into(), content: pill.clone() },
        El { layer: 11, cx: pcx, cy: pcy, tags: format!("{edge}\\shad0\\1c{bg}\\p1"), content: pill },
        El { layer: 12, cx: icx, cy: pcy, tags: "\\bord0\\shad0\\1c&HFFFFFF&\\p1".into(), content: rect(PILL_ICON_D, PILL_ICON_D, PILL_ICON_D / 2.0) },
        El { layer: 13, cx: icx, cy: pcy, tags: format!("\\bord0\\shad0\\1c{icon_color}\\p3"), content: draw },
        El { layer: 13, cx: x + text_x + label_w / 2.0, cy: y + PILL_LABEL_Y, tags: format!("\\fn{FONT}\\fs{label_fs:.0}\\bord0\\shad0\\1c{fg}\\1a&H30&"), content: label },
        El { layer: 13, cx: x + text_x + handle_w / 2.0, cy: y + PILL_HANDLE_Y, tags: format!("\\fn{FONT}\\fs{handle_fs:.0}\\bord0\\shad0\\1c{fg}"), content: handle },
    ];
    let mut out = String::new();
    for e in &els {
        out += &pop(e, (pcx, pcy), from, to, fade_out);
    }
    out
}

/// One piece of the call to action, centered on (`cx`, `cy`).
struct El {
    layer: u32,
    cx: f64,
    cy: f64,
    /// Override tags, without position or scale.
    tags: String,
    content: String,
}

/// Pop-in timing: grow to `POP_PEAK` in `POP_GROW` ms, settle in `POP_SETTLE` ms.
const POP_FROM: f64 = 0.4;
const POP_PEAK: f64 = 1.08;
const POP_GROW: u64 = 180;
const POP_SETTLE: u64 = 120;

/// Events that pop `e` in, scaling around the group's `center`. libass
/// scales each event around its own anchor, so every piece is anchored at
/// its center and moved to where the scaled group puts it; each phase is
/// linear in both scale and position, so the pieces stay together.
fn pop(e: &El, center: (f64, f64), from: u64, to: u64, fade_out: u64) -> String {
    let at = |s: f64| (center.0 + (e.cx - center.0) * s, center.1 + (e.cy - center.1) * s);
    let mid = (from + POP_GROW).min(to);
    let ((x0, y0), (x1, y1), (x2, y2)) = (at(POP_FROM), at(POP_PEAK), at(1.0));
    let (s0, s1) = (POP_FROM * 100.0, POP_PEAK * 100.0);
    let line = |a: u64, b: u64, tags: String| {
        format!("Dialogue: {},{},{},Caption,,0,0,0,,{{\\an5{tags}{}}}{}\n", e.layer, timestamp(a), timestamp(b), e.tags, e.content)
    };
    let mut out = line(
        from,
        mid,
        format!("\\move({x0:.1},{y0:.1},{x1:.1},{y1:.1},0,{POP_GROW})\\fscx{s0:.0}\\fscy{s0:.0}\\t(0,{POP_GROW},\\fscx{s1:.0}\\fscy{s1:.0})\\fad(150,0)"),
    );
    if to > mid {
        out += &line(
            mid,
            to,
            format!("\\move({x1:.1},{y1:.1},{x2:.1},{y2:.1},0,{POP_SETTLE})\\fscx{s1:.0}\\fscy{s1:.0}\\t(0,{POP_SETTLE},\\fscx100\\fscy100)\\fad(0,{fade_out})"),
        );
    }
    out
}

/// Shrink a font size until the text fits `max_w`.
fn fit(text: &str, fs: f64, max_w: f64) -> f64 {
    let w = text_width(text, fs);
    if w <= max_w { fs } else { (fs * max_w / w).floor().max(12.0) }
}

/// A rounded rectangle as an ASS drawing (`\p1`), top-left at 0,0.
fn rect(w: f64, h: f64, r: f64) -> String {
    let r = r.min(w / 2.0).min(h / 2.0);
    let k = r * 0.5523; // circle-approximating bezier handle
    let n = |v: f64| format!("{}", v.round() as i64);
    let (w_, h_) = (w, h);
    let mut s = format!("m {} 0 l {} 0 ", n(r), n(w_ - r));
    s += &format!("b {} 0 {} {} {} {} ", n(w_ - r + k), n(w_), n(r - k), n(w_), n(r));
    s += &format!("l {} {} ", n(w_), n(h_ - r));
    s += &format!("b {} {} {} {} {} {} ", n(w_), n(h_ - r + k), n(w_ - r + k), n(h_), n(w_ - r), n(h_));
    s += &format!("l {} {} ", n(r), n(h_));
    s += &format!("b {} {} 0 {} 0 {} ", n(r - k), n(h_), n(h_ - r + k), n(h_ - r));
    s += &format!("l 0 {} ", n(r));
    s += &format!("b 0 {} {} 0 {} 0", n(r - k), n(r - k), n(r));
    s
}

/// A 24×24 SVG logo scaled to `size` px, as a `\p3` drawing (quarter-pixel
/// precision), moved so its bounding box starts at 0,0: with `\an5` libass
/// then centers the logo itself on the anchor.
fn icon(path: &str, size: f64) -> String {
    let segs = parse_svg_path(path);
    let pts = segs.iter().flat_map(|s| match s {
        Seg::Move(p) | Seg::Line(p) => vec![*p],
        Seg::Cubic(a, b, c) => vec![*a, *b, *c],
    });
    let (mut minx, mut miny) = (f64::MAX, f64::MAX);
    for (x, y) in pts {
        minx = minx.min(x);
        miny = miny.min(y);
    }
    let scale = size / 24.0;
    let q = |(x, y): (f64, f64)| format!("{} {}", ((x - minx) * scale * 4.0).round() as i64, ((y - miny) * scale * 4.0).round() as i64);
    let mut out = Vec::new();
    for s in &segs {
        out.push(match s {
            Seg::Move(p) => format!("m {}", q(*p)),
            Seg::Line(p) => format!("l {}", q(*p)),
            Seg::Cubic(a, b, c) => format!("b {} {} {}", q(*a), q(*b), q(*c)),
        });
    }
    out.join(" ")
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Seg {
    Move((f64, f64)),
    Line((f64, f64)),
    Cubic((f64, f64), (f64, f64), (f64, f64)),
}

/// SVG path data → absolute moves, lines and cubic curves.
fn parse_svg_path(d: &str) -> Vec<Seg> {
    let mut p = PathReader { s: d.as_bytes(), i: 0 };
    let mut segs = Vec::new();
    let (mut cur, mut start) = ((0.0, 0.0), (0.0, 0.0));
    // Last control point, for the smooth S and T commands.
    let mut last_c: Option<(f64, f64)> = None;
    let mut last_q: Option<(f64, f64)> = None;
    let mut cmd = b'M';
    loop {
        p.skip_sep();
        if p.i >= p.s.len() {
            break;
        }
        let c = p.s[p.i];
        if c.is_ascii_alphabetic() {
            cmd = c;
            p.i += 1;
            if cmd == b'Z' || cmd == b'z' {
                cur = start;
                last_c = None;
                last_q = None;
                continue;
            }
        } else if cmd == b'Z' || cmd == b'z' {
            break; // numbers after Z: malformed
        }
        let rel = cmd.is_ascii_lowercase();
        let off = |pt: (f64, f64), cur: (f64, f64)| if rel { (pt.0 + cur.0, pt.1 + cur.1) } else { pt };
        let Some(first) = p.number() else { break };
        let (mut nc, mut nq) = (None, None);
        match cmd.to_ascii_uppercase() {
            b'M' => {
                let pt = off((first, p.number().unwrap_or(0.0)), cur);
                segs.push(Seg::Move(pt));
                cur = pt;
                start = pt;
                // Further pairs are line-tos.
                cmd = if rel { b'l' } else { b'L' };
            }
            b'L' => {
                cur = off((first, p.number().unwrap_or(0.0)), cur);
                segs.push(Seg::Line(cur));
            }
            b'H' => {
                cur = (if rel { cur.0 + first } else { first }, cur.1);
                segs.push(Seg::Line(cur));
            }
            b'V' => {
                cur = (cur.0, if rel { cur.1 + first } else { first });
                segs.push(Seg::Line(cur));
            }
            b'C' => {
                let c1 = off((first, p.number().unwrap_or(0.0)), cur);
                let c2 = off(p.pair(), cur);
                let end = off(p.pair(), cur);
                segs.push(Seg::Cubic(c1, c2, end));
                nc = Some(c2);
                cur = end;
            }
            b'S' => {
                let c1 = last_c.map(|c| (2.0 * cur.0 - c.0, 2.0 * cur.1 - c.1)).unwrap_or(cur);
                let c2 = off((first, p.number().unwrap_or(0.0)), cur);
                let end = off(p.pair(), cur);
                segs.push(Seg::Cubic(c1, c2, end));
                nc = Some(c2);
                cur = end;
            }
            b'Q' | b'T' => {
                let (qc, end) = if cmd.to_ascii_uppercase() == b'Q' {
                    let qc = off((first, p.number().unwrap_or(0.0)), cur);
                    (qc, off(p.pair(), cur))
                } else {
                    let qc = last_q.map(|c| (2.0 * cur.0 - c.0, 2.0 * cur.1 - c.1)).unwrap_or(cur);
                    (qc, off((first, p.number().unwrap_or(0.0)), cur))
                };
                let c1 = (cur.0 + 2.0 / 3.0 * (qc.0 - cur.0), cur.1 + 2.0 / 3.0 * (qc.1 - cur.1));
                let c2 = (end.0 + 2.0 / 3.0 * (qc.0 - end.0), end.1 + 2.0 / 3.0 * (qc.1 - end.1));
                segs.push(Seg::Cubic(c1, c2, end));
                nq = Some(qc);
                cur = end;
            }
            b'A' => {
                let rx = first;
                let ry = p.number().unwrap_or(0.0);
                let rot = p.number().unwrap_or(0.0);
                let large = p.flag();
                let sweep = p.flag();
                let end = off(p.pair(), cur);
                segs.extend(arc(cur, end, rx, ry, rot, large, sweep));
                cur = end;
            }
            _ => break,
        }
        last_c = nc;
        last_q = nq;
    }
    segs
}

struct PathReader<'a> {
    s: &'a [u8],
    i: usize,
}

impl PathReader<'_> {
    fn skip_sep(&mut self) {
        while self.i < self.s.len() && (self.s[self.i].is_ascii_whitespace() || self.s[self.i] == b',') {
            self.i += 1;
        }
    }

    /// A number like "-1.5", ".5" or "1e-3". "1.5.5" reads as 1.5 then .5.
    fn number(&mut self) -> Option<f64> {
        self.skip_sep();
        let start = self.i;
        let s = self.s;
        if self.i < s.len() && (s[self.i] == b'-' || s[self.i] == b'+') {
            self.i += 1;
        }
        let mut dot = false;
        while self.i < s.len() && (s[self.i].is_ascii_digit() || (s[self.i] == b'.' && !dot)) {
            dot |= s[self.i] == b'.';
            self.i += 1;
        }
        if self.i < s.len() && (s[self.i] == b'e' || s[self.i] == b'E') {
            self.i += 1;
            if self.i < s.len() && (s[self.i] == b'-' || s[self.i] == b'+') {
                self.i += 1;
            }
            while self.i < s.len() && s[self.i].is_ascii_digit() {
                self.i += 1;
            }
        }
        std::str::from_utf8(&s[start..self.i]).ok()?.parse().ok()
    }

    fn pair(&mut self) -> (f64, f64) {
        (self.number().unwrap_or(0.0), self.number().unwrap_or(0.0))
    }

    /// Arc flags may be written without separators ("a1 1 0 01 5 5").
    fn flag(&mut self) -> bool {
        self.skip_sep();
        let f = self.s.get(self.i) == Some(&b'1');
        self.i += 1;
        f
    }
}

/// An SVG elliptical arc as cubic curves (SVG spec, appendix F.6).
fn arc(from: (f64, f64), to: (f64, f64), rx: f64, ry: f64, rot_deg: f64, large: bool, sweep: bool) -> Vec<Seg> {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || from == to {
        return vec![Seg::Line(to)];
    }
    let phi = rot_deg.to_radians();
    let (sin, cos) = phi.sin_cos();
    let dx = (from.0 - to.0) / 2.0;
    let dy = (from.1 - to.1) / 2.0;
    let x1 = cos * dx + sin * dy;
    let y1 = -sin * dx + cos * dy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = (num / den).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let cxp = k * rx * y1 / ry;
    let cyp = -k * ry * x1 / rx;
    let cx = cos * cxp - sin * cyp + (from.0 + to.0) / 2.0;
    let cy = sin * cxp + cos * cyp + (from.1 + to.1) / 2.0;
    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| {
        let a = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
        a
    };
    let ux = (x1 - cxp) / rx;
    let uy = (y1 - cyp) / ry;
    let vx = (-x1 - cxp) / rx;
    let vy = (-y1 - cyp) / ry;
    let theta1 = angle(1.0, 0.0, ux, uy);
    let mut delta = angle(ux, uy, vx, vy);
    if !sweep && delta > 0.0 {
        delta -= std::f64::consts::TAU;
    } else if sweep && delta < 0.0 {
        delta += std::f64::consts::TAU;
    }
    let n = (delta.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let step = delta / n as f64;
    let t = 4.0 / 3.0 * (step / 4.0).tan();
    let point = |a: f64| {
        let (s, c) = a.sin_cos();
        (cx + rx * c * cos - ry * s * sin, cy + rx * c * sin + ry * s * cos)
    };
    let deriv = |a: f64| {
        let (s, c) = a.sin_cos();
        (-rx * s * cos - ry * c * sin, -rx * s * sin + ry * c * cos)
    };
    let mut out = Vec::with_capacity(n);
    let mut a = theta1;
    for i in 0..n {
        let b = a + step;
        let (p0, p3) = (point(a), if i + 1 == n { to } else { point(b) });
        let (d0, d3) = (deriv(a), deriv(b));
        out.push(Seg::Cubic((p0.0 + t * d0.0, p0.1 + t * d0.1), (p3.0 - t * d3.0, p3.1 - t * d3.1), p3));
        a = b;
    }
    out
}

/// Font file for measuring text: the caption font (Arial Black).
fn font_data() -> Option<&'static [u8]> {
    static DATA: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut candidates = vec![
            PathBuf::from("/System/Library/Fonts/Supplemental/Arial Black.ttf"),
            PathBuf::from("/Library/Fonts/Arial Black.ttf"),
        ];
        if let Ok(windir) = std::env::var("WINDIR") {
            candidates.push(PathBuf::from(windir).join("Fonts").join("ariblk.ttf"));
        }
        candidates.into_iter().find_map(|p| fs::read(p).ok())
    })
    .as_deref()
}

/// Width in clip pixels of `text` at ASS font size `fs`. libass (like
/// VSFilter) scales fonts so that `fs` is the font's full ascent + descent
/// height, not its em size.
pub fn text_width(text: &str, fs: f64) -> f64 {
    if let Some(face) = font_data().and_then(|d| ttf_parser::Face::parse(d, 0).ok()) {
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

fn escape(text: &str) -> String {
    text.replace('\\', "\u{29F5}").replace('{', "(").replace('}', ")").replace('\n', " ")
}

fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let n = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some((n(0)?, n(2)?, n(4)?))
}

fn ass_color(r: u8, g: u8, b: u8) -> String {
    format!("&H{b:02X}{g:02X}{r:02X}&")
}

fn luminance(r: u8, g: u8, b: u8) -> f64 {
    (0.2126 * r as f64 + 0.7152 * g as f64 + 0.0722 * b as f64) / 255.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(mode: &str) -> Cta {
        Cta { enabled: true, handle: "@t1mk1ll3r4ll".into(), mode: mode.into(), ..Cta::default() }
    }

    #[test]
    fn nothing_when_off_or_without_handle() {
        assert_eq!(events(&Cta::default(), 30_000, None), "");
        assert_eq!(events(&Cta { handle: String::new(), ..on("bar") }, 30_000, None), "");
    }

    #[test]
    fn end_card_covers_the_last_seconds() {
        let ev = events(&on("end"), 30_000, Some("es"));
        // Pops in at 27 s; every piece is up until the end.
        assert!(ev.lines().all(|l| l.contains("0:00:27.") || l.contains(",0:00:30.00,")), "{ev}");
        assert!(ev.lines().filter(|l| l.contains(",0:00:30.00,")).count() >= 6);
        assert!(ev.contains("SÍGUEME EN TWITCH"));
        assert!(ev.contains("@t1mk1ll3r4ll"));
    }

    #[test]
    fn bar_stays_for_the_whole_clip() {
        let ev = events(&on("bar"), 30_000, Some("en"));
        assert!(ev.lines().all(|l| l.contains(",0:00:00.40,") || l.contains(",0:00:30.00,")), "{ev}");
        // Two phases (grow, settle) for each of the six pieces.
        assert_eq!(ev.lines().count(), 12);
        assert!(ev.contains("FOLLOW ME ON TWITCH"));
    }

    #[test]
    fn custom_text_and_color() {
        let cta = Cta { text: "Sub en Kick".into(), platform: "kick".into(), color: "#112233".into(), ..on("start") };
        let ev = events(&cta, 30_000, Some("es"));
        assert!(ev.contains("SUB EN KICK"));
        assert!(ev.contains("\\1c&H332211&"));
    }

    #[test]
    fn escapes_ass_codes_in_user_text() {
        let ev = events(&Cta { handle: "{\\b1}x".into(), ..on("bar") }, 30_000, None);
        assert!(!ev.contains("{\\b1}"));
    }

    #[test]
    fn parses_compact_svg_numbers() {
        let segs = parse_svg_path("M7.0301.084l1.5.5h2v-1zm0 0");
        let pt = |s: &Seg| match s {
            Seg::Move(p) | Seg::Line(p) => *p,
            Seg::Cubic(_, _, p) => *p,
        };
        let expect = [(7.0301, 0.084), (8.5301, 0.584), (10.5301, 0.584), (10.5301, -0.416), (7.0301, 0.084)];
        assert_eq!(segs.len(), expect.len());
        for (s, e) in segs.iter().zip(expect) {
            let p = pt(s);
            assert!((p.0 - e.0).abs() < 1e-9 && (p.1 - e.1).abs() < 1e-9, "{s:?} vs {e:?}");
        }
        // After z the pen is back at the subpath start.
        assert!(matches!(segs[4], Seg::Move(_)));
    }

    #[test]
    fn arcs_end_where_asked() {
        let segs = parse_svg_path("M0 0a5 5 0 1 0 10 0");
        let Some(Seg::Cubic(_, _, end)) = segs.last() else { panic!() };
        assert_eq!(*end, (10.0, 0.0));
        // A half circle needs two quarter curves.
        assert_eq!(segs.len(), 3);
    }

    #[test]
    fn every_logo_converts() {
        for p in platforms::PLATFORMS {
            let draw = icon(p.path, 54.0);
            assert!(draw.starts_with("m "), "{}", p.id);
            // All coordinates fit in the 54 px box (×4 for \p3).
            for n in draw.split(' ').filter_map(|t| t.parse::<i64>().ok()) {
                assert!((0..=54 * 4 + 1).contains(&n), "{}: {n}", p.id);
            }
        }
    }

    #[test]
    fn long_text_shrinks_to_fit() {
        let text = "W".repeat(30);
        let fs = fit(&text, 54.0, 800.0);
        assert!(fs < 54.0);
        assert!(text_width(&text, fs) <= 800.5);
    }
}
