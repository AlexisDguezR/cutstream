//! Call to action ("Sígueme en Twitch · @handle"), drawn as ASS events on top
//! of the captions, so libass renders it sharp with its own animations and
//! no extra ffmpeg work.
//!
//! - `bar`: a pill with the platform's logo for the whole clip.
//! - `end`: the same pill on the clip's last frame, held still for
//!   `seconds` after the clip ends (`hold_ms`), so it never covers speech.
//!
//! The pill goes where the user dragged it (`x`, `y`: its center, in
//! fractions of the clip), kept inside the frame.
//!
//! Logos are SVG paths (`platforms.rs`) converted to ASS drawings. Text is
//! measured with the caption font so the pill fits it; the editor's CSS
//! preview mirrors this geometry (src/views/LayoutEditor.tsx).

use serde::{Deserialize, Serialize};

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
    /// "bar" (whole clip) | "end" (last frame held) | "page" (full-screen outro)
    pub mode: String,
    /// How long `end` or `page` holds at the end of the clip.
    pub seconds: u32,
    /// Center of the pill, in fractions of the clip's width and height.
    pub x: f64,
    pub y: f64,
    /// Before `x`/`y`: "top" | "bottom". Read from older settings only.
    #[serde(skip_serializing)]
    pub position: String,
    /// "#rrggbb"; empty = the platform's color.
    pub color: String,
    /// How it looks: "solid" (a pill in the color) | "glass" (dark,
    /// see-through) | "neon" (dark with a glowing edge in the color) |
    /// "badge" (compact, the handle only).
    pub style: String,
    /// Shape/arrangement: "pill" | "card" | "banner" | "minimal" | "float".
    pub layout: String,
    /// How it comes in: "pop" | "slide" (up from below) | "fade".
    pub animation: String,
    /// "bar" only: leave in the clip's last `EXIT_MS`, the entrance in
    /// reverse. Off by default, so saved layouts render as before.
    pub exit: bool,
    /// "page" mode: solid background color ("#rrggbb").
    pub page_bg: String,
    /// "page" mode: optional background image file path (overrides `page_bg`).
    pub page_image: String,
    /// Other platforms, shown as pills under the first (at most `MAX_MORE`).
    pub more: Vec<CtaLink>,
}

/// Another platform for the call to action.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CtaLink {
    pub platform: String,
    pub handle: String,
}

pub const MAX_MORE: usize = 2;

impl Default for Cta {
    fn default() -> Self {
        Self {
            enabled: false,
            platform: "twitch".into(),
            handle: String::new(),
            text: String::new(),
            mode: "end".into(),
            seconds: 3,
            x: 0.5,
            y: DEFAULT_Y,
            position: String::new(),
            color: String::new(),
            style: "solid".into(),
            layout: "pill".into(),
            animation: "pop".into(),
            exit: false,
            page_bg: "#111216".into(),
            page_image: String::new(),
            more: Vec::new(),
        }
    }
}

impl Cta {
    pub fn sanitized(mut self) -> Self {
        if !platforms::PLATFORMS.iter().any(|p| p.id == self.platform) {
            self.platform = "twitch".into();
        }
        // "start" (first seconds) is gone: a pill up front sat on the speech.
        if !matches!(self.mode.as_str(), "bar" | "end" | "page") {
            self.mode = "end".into();
        }
        // A layout from before x/y has no y (so the default) and a position.
        let old = std::mem::take(&mut self.position);
        if !old.is_empty() && self.y == DEFAULT_Y {
            self.y = if old == "top" { TOP_Y } else { BOTTOM_Y };
        }
        self.x = if self.x.is_finite() { self.x.clamp(0.0, 1.0) } else { 0.5 };
        self.y = if self.y.is_finite() { self.y.clamp(0.0, 1.0) } else { DEFAULT_Y };
        self.seconds = self.seconds.clamp(1, 10);
        if !self.color.is_empty() && parse_hex(&self.color).is_none() {
            self.color.clear();
        }
        if parse_hex(&self.page_bg).is_none() {
            self.page_bg = "#111216".into();
        }
        self.page_image = self.page_image.trim().to_string();
        if !STYLES.contains(&self.style.as_str()) {
            self.style = "solid".into();
        }
        if !LAYOUTS.contains(&self.layout.as_str()) {
            self.layout = "pill".into();
        }
        if !ANIMATIONS.contains(&self.animation.as_str()) {
            self.animation = "pop".into();
        }
        self.more.truncate(MAX_MORE);
        for l in &mut self.more {
            if !platforms::PLATFORMS.iter().any(|p| p.id == l.platform) {
                l.platform = "tiktok".into();
            }
            l.handle = l.handle.trim().chars().take(40).collect();
        }
        self.handle = self.handle.trim().chars().take(40).collect();
        self.text = self.text.trim().chars().take(40).collect();
        self
    }
}

/// How long the end card or full page holds at the end of the clip, or 0.
pub fn hold_ms(cta: &Cta) -> u64 {
    if cta.enabled && matches!(cta.mode.as_str(), "end" | "page") && (!cta.handle.is_empty() || (cta.mode == "page" && !cta.page_image.is_empty())) {
        cta.seconds as u64 * 1000
    } else {
        0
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

pub const STYLES: [&str; 4] = ["solid", "glass", "neon", "badge"];
pub const LAYOUTS: [&str; 5] = ["pill", "card", "banner", "minimal", "float"];
pub const ANIMATIONS: [&str; 3] = ["pop", "slide", "fade"];

/// A pill's geometry in clip pixels (1080×1920). Keep in sync with
/// CtaEditor.tsx.
struct Geo {
    h: f64,
    pad: f64,
    icon_d: f64,
    icon: f64,
    gap: f64,
    right: f64,
    /// The "Follow me on" line (0: none, the handle only).
    label_fs: f64,
    /// Vertical centers of the two lines, from the pill's top.
    label_y: f64,
    handle_y: f64,
    handle_fs: f64,
}

const PILL: Geo = Geo {
    h: 144.0,
    pad: 18.0,
    icon_d: 108.0,
    icon: 60.0,
    gap: 22.0,
    right: 44.0,
    label_fs: 40.0,
    label_y: 50.0,
    handle_y: 96.0,
    handle_fs: 64.0,
};
const BADGE: Geo = Geo {
    h: 104.0,
    pad: 14.0,
    icon_d: 76.0,
    icon: 44.0,
    gap: 18.0,
    right: 36.0,
    label_fs: 0.0,
    label_y: 0.0,
    handle_y: 52.0,
    handle_fs: 52.0,
};
const PILL_H: f64 = PILL.h;
const PILL_MAX_W: f64 = 1000.0;
const CARD_PAD_Y: f64 = 28.0;
const CARD_PAD_X: f64 = 48.0;
const CARD_RADIUS: f64 = 36.0;
const CARD_MIN_W: f64 = 420.0;
const BANNER_W: f64 = 980.0;
const BANNER_RADIUS: f64 = 22.0;
const BANNER_STRIPE: f64 = 12.0;

fn item_height(cta: &Cta, geo: &Geo) -> f64 {
    if matches!(cta.layout.as_str(), "card" | "float") {
        if geo.label_fs > 0.0 { 276.0 } else { 212.0 }
    } else {
        geo.h
    }
}
/// Where a new pill sits: its top at 1100, just above the default captions
/// (their top near 1300) and clear of the apps' bottom text and tab bar
/// (from ~1500 on TikTok, Reels and Shorts; `src/lib/safeAreas.ts`).
const DEFAULT_Y: f64 = (1100.0 + PILL_H / 2.0) / 1920.0;
/// Where the pill used to sit at the bottom (its top at 1512), for layouts
/// saved before `x`/`y`.
const BOTTOM_Y: f64 = (1512.0 + PILL_H / 2.0) / 1920.0;
/// The same at the top (its top at 150).
const TOP_Y: f64 = (150.0 + PILL_H / 2.0) / 1920.0;
const FONT: &str = "Arial Black";

/// ASS events for the call to action in a clip `duration_ms` long (before
/// the end card's hold), or "".
pub fn events(cta: &Cta, duration_ms: u64, language: Option<&str>) -> String {
    if !cta.enabled || cta.handle.is_empty() || duration_ms < 1000 {
        return String::new();
    }
    let geo = if cta.style == "badge" { &BADGE } else { &PILL };
    // The pills: the main platform, then the others with a handle. Each says
    // "Follow me on <its platform>"; a custom text is for the first one.
    let pills: Vec<Pill> = std::iter::once((cta.platform.as_str(), cta.handle.as_str(), cta.text.as_str()))
        .chain(cta.more.iter().filter(|l| !l.handle.is_empty()).map(|l| (l.platform.as_str(), l.handle.as_str(), "")))
        .map(|(platform, handle, text)| Pill::new(cta, geo, platforms::find(platform), handle, text, language))
        .collect();

    // One under the other, the stack centered on (x, y) and kept inside the frame.
    let item_h = item_height(cta, geo);
    let stack_h = pills.len() as f64 * item_h + (pills.len() - 1) as f64 * STACK_GAP;
    let top = (cta.y * 1920.0 - stack_h / 2.0).clamp(0.0, 1920.0 - stack_h).round();
    // The end card comes in on the held last frame; each pill a beat after the one above.
    let (from, to) = match hold_ms(cta) {
        0 => (400, duration_ms),
        hold => (duration_ms, duration_ms + hold),
    };
    let mut out = String::new();
    for (i, pill) in pills.iter().enumerate() {
        let x = (cta.x * 1080.0 - pill.w / 2.0).clamp(0.0, 1080.0 - pill.w).round();
        let y = top + i as f64 * (item_h + STACK_GAP);
        let start = (from + i as u64 * STAGGER_MS).min(to);
        out += &pill.events(cta, geo, x, y, item_h, start, to);
    }
    out
}

/// Space between stacked pills, and how much later each comes in.
const STACK_GAP: f64 = 24.0;
const STAGGER_MS: u64 = 120;

/// One pill of the call to action, measured.
struct Pill {
    platform: &'static platforms::Platform,
    rgb: (u8, u8, u8),
    label: String,
    handle: String,
    label_fs: f64,
    handle_fs: f64,
    label_w: f64,
    handle_w: f64,
    w: f64,
}

impl Pill {
    fn new(cta: &Cta, geo: &Geo, platform: &'static platforms::Platform, handle: &str, text: &str, language: Option<&str>) -> Self {
        let color = if cta.color.is_empty() { platform.color } else { cta.color.as_str() };
        let rgb = parse_hex(color).unwrap_or((145, 70, 255));
        let label = escape(&if text.is_empty() { follow_text(language, platform.name) } else { text.to_string() }.to_uppercase());
        let (text_x, room) = match cta.layout.as_str() {
            "card" | "float" => (0.0, PILL_MAX_W - 2.0 * CARD_PAD_X),
            "banner" => {
                let tx = geo.pad + BANNER_STRIPE + 16.0 + geo.icon_d + geo.gap;
                (tx, BANNER_W - tx - geo.right)
            }
            "minimal" => (geo.icon + geo.gap, PILL_MAX_W - geo.icon - geo.gap),
            _ => {
                let tx = geo.pad + geo.icon_d + geo.gap;
                (tx, PILL_MAX_W - tx - geo.right)
            }
        };
        let label_fs = if geo.label_fs > 0.0 { fit(&label, geo.label_fs, room) } else { 0.0 };
        let handle_fs = fit(handle, geo.handle_fs, room);
        let label_w = if geo.label_fs > 0.0 { text_width(&label, label_fs) } else { 0.0 };
        let handle_w = text_width(handle, handle_fs);
        let w = match cta.layout.as_str() {
            "card" | "float" => (label_w.max(handle_w) + 2.0 * CARD_PAD_X).max(CARD_MIN_W).round(),
            "banner" => BANNER_W,
            "minimal" => (text_x + label_w.max(handle_w)).round(),
            _ => (text_x + label_w.max(handle_w) + geo.right).round(),
        };
        Self { platform, rgb, label, handle: escape(handle), label_fs, handle_fs, label_w, handle_w, w }
    }

    /// The CTA item with its top-left at (`x`, `y`), coming in at `from`.
    fn events(&self, cta: &Cta, geo: &Geo, x: f64, y: f64, item_h: f64, from: u64, to: u64) -> String {
        let look = Look::of(&cta.style, self.rgb, self.platform.color);
        let accent = ass_color(self.rgb.0, self.rgb.1, self.rgb.2);
        let (pcx, pcy) = (x + self.w / 2.0, y + item_h / 2.0);
        let fg = look.fg;
        let mut els = Vec::new();

        if cta.layout == "minimal" || cta.layout == "float" {
            let is_float = cta.layout == "float";
            let icx = if is_float { pcx } else { x + geo.icon / 2.0 };
            let icy = if is_float { y + CARD_PAD_Y + geo.icon_d / 2.0 } else { pcy };
            let tx = geo.icon + geo.gap;
            els.push(El {
                layer: 13,
                cx: icx,
                cy: icy,
                tags: format!("\\bord4\\shad3\\3c&H000000&\\4c&H000000&\\4a&H80&\\1c{accent}\\p3"),
                content: icon(self.platform.path, geo.icon),
            });
            if geo.label_fs > 0.0 {
                els.push(El {
                    layer: 13,
                    cx: if is_float { pcx } else { x + tx + self.label_w / 2.0 },
                    cy: if is_float { y + CARD_PAD_Y + geo.icon_d + 32.0 } else { y + geo.label_y },
                    tags: format!("\\fn{FONT}\\fs{:.0}\\bord4\\shad3\\3c&H000000&\\4c&H000000&\\4a&H80&\\1c&HFFFFFF&\\1a&H18&", self.label_fs),
                    content: self.label.clone(),
                });
            }
            els.push(El {
                layer: 13,
                cx: if is_float { pcx } else { x + tx + self.handle_w / 2.0 },
                cy: if is_float {
                    if geo.label_fs > 0.0 { y + CARD_PAD_Y + geo.icon_d + 84.0 } else { y + CARD_PAD_Y + geo.icon_d + 46.0 }
                } else {
                    y + geo.handle_y
                },
                tags: format!("\\fn{FONT}\\fs{:.0}\\bord4\\shad3\\3c&H000000&\\4c&H000000&\\4a&H80&\\1c&HFFFFFF&", self.handle_fs),
                content: self.handle.clone(),
            });
        } else {
            let radius = match cta.layout.as_str() {
                "card" => CARD_RADIUS,
                "banner" => BANNER_RADIUS,
                _ => item_h / 2.0,
            };
            let shape = rect(self.w, item_h, radius);
            if cta.style == "neon" {
                els.push(El { layer: 10, cx: pcx, cy: pcy, tags: format!("\\bord10\\blur10\\shad0\\3c{accent}\\3a&H40&\\1a&HFF&\\p1"), content: shape.clone() });
            } else {
                els.push(El { layer: 10, cx: pcx, cy: pcy + 8.0, tags: "\\bord0\\shad0\\blur12\\1c&H000000&\\1a&H80&\\p1".into(), content: shape.clone() });
            }
            els.push(El { layer: 11, cx: pcx, cy: pcy, tags: format!("{}\\shad0\\1c{}\\1a{}\\p1", look.edge, look.body, look.body_alpha), content: shape });

            if cta.layout == "card" {
                let icy = y + CARD_PAD_Y + geo.icon_d / 2.0;
                els.push(El { layer: 12, cx: pcx, cy: icy, tags: format!("\\bord0\\shad0\\1c{}\\p1", look.circle), content: rect(geo.icon_d, geo.icon_d, geo.icon_d / 2.0) });
                els.push(El { layer: 13, cx: pcx, cy: icy, tags: format!("\\bord0\\shad0\\1c{}\\p3", look.logo), content: icon(self.platform.path, geo.icon) });
                let label_y = y + CARD_PAD_Y + geo.icon_d + 32.0;
                let handle_y = if geo.label_fs > 0.0 { y + CARD_PAD_Y + geo.icon_d + 84.0 } else { y + CARD_PAD_Y + geo.icon_d + 46.0 };
                if geo.label_fs > 0.0 {
                    els.push(El {
                        layer: 13,
                        cx: pcx,
                        cy: label_y,
                        tags: format!("\\fn{FONT}\\fs{:.0}\\bord0\\shad0\\1c{fg}\\1a&H30&", self.label_fs),
                        content: self.label.clone(),
                    });
                }
                els.push(El {
                    layer: 13,
                    cx: pcx,
                    cy: handle_y,
                    tags: format!("\\fn{FONT}\\fs{:.0}\\bord0\\shad0\\1c{fg}", self.handle_fs),
                    content: self.handle.clone(),
                });
            } else {
                let left_pad = if cta.layout == "banner" {
                    let stripe_x = x + 14.0 + BANNER_STRIPE / 2.0;
                    let stripe_color = if matches!(cta.style.as_str(), "glass" | "neon") { accent.as_str() } else { fg };
                    els.push(El {
                        layer: 12,
                        cx: stripe_x,
                        cy: pcy,
                        tags: format!("\\bord0\\shad0\\1c{stripe_color}\\p1"),
                        content: rect(BANNER_STRIPE, item_h - 28.0, BANNER_STRIPE / 2.0),
                    });
                    geo.pad + BANNER_STRIPE + 16.0
                } else {
                    geo.pad
                };
                let icx = x + left_pad + geo.icon_d / 2.0;
                let text_x = left_pad + geo.icon_d + geo.gap;
                els.push(El { layer: 12, cx: icx, cy: pcy, tags: format!("\\bord0\\shad0\\1c{}\\p1", look.circle), content: rect(geo.icon_d, geo.icon_d, geo.icon_d / 2.0) });
                els.push(El { layer: 13, cx: icx, cy: pcy, tags: format!("\\bord0\\shad0\\1c{}\\p3", look.logo), content: icon(self.platform.path, geo.icon) });
                if geo.label_fs > 0.0 {
                    els.push(El {
                        layer: 13,
                        cx: x + text_x + self.label_w / 2.0,
                        cy: y + geo.label_y,
                        tags: format!("\\fn{FONT}\\fs{:.0}\\bord0\\shad0\\1c{fg}\\1a&H30&", self.label_fs),
                        content: self.label.clone(),
                    });
                }
                els.push(El {
                    layer: 13,
                    cx: x + text_x + self.handle_w / 2.0,
                    cy: y + geo.handle_y,
                    tags: format!("\\fn{FONT}\\fs{:.0}\\bord0\\shad0\\1c{fg}", self.handle_fs),
                    content: self.handle.clone(),
                });
            }
        }
        // Whole clip with an exit: stay until `EXIT_MS` before the end, then leave.
        let leave = cta.exit && cta.mode == "bar" && to >= from + EXIT_MS + 600;
        let stay = if leave { to - EXIT_MS } else { to };
        let mut out = String::new();
        for e in &els {
            out += &match cta.animation.as_str() {
                "slide" => slide(e, from, stay),
                "fade" => fade(e, from, stay),
                _ => pop(e, (pcx, pcy), from, stay),
            };
            if leave {
                out += &exit(e, (pcx, pcy), &cta.animation, stay, to);
            }
        }
        out
    }
}

/// A style's colors (ASS), from the chosen color and the platform's own.
/// Mirrored by `look` in CtaEditor.tsx.
struct Look {
    body: String,
    body_alpha: &'static str,
    /// Override tags for the pill's edge.
    edge: String,
    fg: &'static str,
    /// The circle behind the logo, and the logo.
    circle: String,
    logo: String,
}

impl Look {
    fn of(style: &str, (r, g, b): (u8, u8, u8), brand: &str) -> Self {
        let accent = ass_color(r, g, b);
        let lum = luminance(r, g, b);
        // On a white circle the logo keeps its brand color, unless it's too
        // light to see there.
        let (br, bg, bb) = parse_hex(brand).unwrap_or((r, g, b));
        let brand_logo = if luminance(br, bg, bb) > 0.85 { "&H000000&".to_string() } else { ass_color(br, bg, bb) };
        // On a circle of the color: white, or black on a light color.
        let on_accent = if lum > 0.6 { "&H000000&" } else { "&HFFFFFF&" }.to_string();
        match style {
            "glass" => Self {
                body: "&H000000&".into(),
                body_alpha: "&H60&",
                edge: "\\bord2\\3c&HFFFFFF&\\3a&HA0&".into(),
                fg: "&HFFFFFF&",
                circle: accent,
                logo: on_accent,
            },
            "neon" => Self {
                body: "&H120A0A&".into(),
                body_alpha: "&H20&",
                edge: format!("\\bord4\\3c{accent}"),
                fg: "&HFFFFFF&",
                circle: accent,
                logo: on_accent,
            },
            // "solid", "badge": a pill of the color.
            _ => Self {
                body: accent,
                body_alpha: "&H00&",
                // A dark pill gets a light outline so it shows on dark games.
                edge: if lum < 0.15 { "\\bord3\\3c&HFFFFFF&\\3a&H90&".into() } else { "\\bord0".into() },
                fg: if lum > 0.6 { "&H000000&" } else { "&HFFFFFF&" },
                circle: "&HFFFFFF&".into(),
                logo: brand_logo,
            },
        }
    }
}

/// Slide-in: up from `SLIDE_FROM` px below, fading in, quick then easing.
const SLIDE_FROM: f64 = 90.0;
const SLIDE_FAST: u64 = 200;
const SLIDE_EASE: u64 = 160;
/// How much of the way the fast phase covers.
const SLIDE_SHARE: f64 = 0.85;
const FADE_MS: u64 = 320;

/// Events that slide `e` up into place: two linear phases, the second
/// shorter and slower, so it eases in.
fn slide(e: &El, from: u64, to: u64) -> String {
    let mid = (from + SLIDE_FAST).min(to);
    let y_mid = e.cy + SLIDE_FROM * (1.0 - SLIDE_SHARE);
    let line = |a: u64, b: u64, tags: String| {
        format!("Dialogue: {},{},{},Caption,,0,0,0,,{{\\an5{tags}{}}}{}\n", e.layer, timestamp(a), timestamp(b), e.tags, e.content)
    };
    let mut out = line(
        from,
        mid,
        format!("\\move({:.1},{:.1},{:.1},{y_mid:.1},0,{SLIDE_FAST})\\fad({SLIDE_FAST},0)", e.cx, e.cy + SLIDE_FROM, e.cx),
    );
    if to > mid {
        out += &line(mid, to, format!("\\move({:.1},{y_mid:.1},{:.1},{:.1},0,{SLIDE_EASE})", e.cx, e.cx, e.cy));
    }
    out
}

/// How long the exit takes.
pub(crate) const EXIT_MS: u64 = 250;

/// The event that takes `e` away over `from..to`, the entrance in reverse:
/// shrinking toward the group's `center` (pop), dropping (slide) or just
/// fading, always fading out.
pub(crate) fn exit(e: &El, center: (f64, f64), animation: &str, from: u64, to: u64) -> String {
    let d = to - from;
    let motion = match animation {
        "slide" => format!("\\move({:.1},{:.1},{:.1},{:.1},0,{d})", e.cx, e.cy, e.cx, e.cy + SLIDE_FROM / 2.0),
        "fade" => format!("\\pos({:.1},{:.1})", e.cx, e.cy),
        _ => {
            let (x, y) = (center.0 + (e.cx - center.0) * POP_FROM, center.1 + (e.cy - center.1) * POP_FROM);
            let s = POP_FROM * 100.0;
            format!("\\move({:.1},{:.1},{x:.1},{y:.1},0,{d})\\t(0,{d},\\fscx{s:.0}\\fscy{s:.0})", e.cx, e.cy)
        }
    };
    format!(
        "Dialogue: {},{},{},Caption,,0,0,0,,{{\\an5{motion}\\fad(0,{d}){}}}{}\n",
        e.layer,
        timestamp(from),
        timestamp(to),
        e.tags,
        e.content
    )
}

/// One event that fades `e` in where it is.
fn fade(e: &El, from: u64, to: u64) -> String {
    format!(
        "Dialogue: {},{},{},Caption,,0,0,0,,{{\\an5\\pos({:.1},{:.1})\\fad({FADE_MS},0){}}}{}\n",
        e.layer,
        timestamp(from),
        timestamp(to),
        e.cx,
        e.cy,
        e.tags,
        e.content
    )
}

/// One piece of the call to action (or the hook, `hook.rs`), centered on
/// (`cx`, `cy`).
pub(crate) struct El {
    pub layer: u32,
    pub cx: f64,
    pub cy: f64,
    /// Override tags, without position or scale.
    pub tags: String,
    pub content: String,
}

/// The events that bring `e` in over `from..to` with `animation` ("pop"
/// scales around the group's `center`).
pub(crate) fn enter(e: &El, center: (f64, f64), animation: &str, from: u64, to: u64) -> String {
    match animation {
        "slide" => slide(e, from, to),
        "fade" => fade(e, from, to),
        _ => pop(e, center, from, to),
    }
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
fn pop(e: &El, center: (f64, f64), from: u64, to: u64) -> String {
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
            format!("\\move({x1:.1},{y1:.1},{x2:.1},{y2:.1},0,{POP_SETTLE})\\fscx{s1:.0}\\fscy{s1:.0}\\t(0,{POP_SETTLE},\\fscx100\\fscy100)"),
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
pub(crate) fn rect(w: f64, h: f64, r: f64) -> String {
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

/// Width in clip pixels of `text` at ASS font size `fs` in the CTA's font.
pub fn text_width(text: &str, fs: f64) -> f64 {
    crate::fonts::text_width("Arial Black", false, text, fs)
}

pub(crate) fn escape(text: &str) -> String {
    text.replace('\\', "\u{29F5}").replace('{', "(").replace('}', ")").replace('\n', " ")
}

pub(crate) fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let n = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some((n(0)?, n(2)?, n(4)?))
}

pub(crate) fn ass_color(r: u8, g: u8, b: u8) -> String {
    format!("&H{b:02X}{g:02X}{r:02X}&")
}

pub(crate) fn luminance(r: u8, g: u8, b: u8) -> f64 {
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
    fn end_card_comes_after_the_clip() {
        let cta = on("end");
        assert_eq!(hold_ms(&cta), 3000);
        let ev = events(&cta, 30_000, Some("es"));
        // Pops in when the clip ends, on its held last frame; no dimming.
        assert!(ev.lines().all(|l| l.contains(",0:00:30.") && l.contains(",0:00:3")), "{ev}");
        assert!(ev.lines().filter(|l| l.contains(",0:00:33.00,")).count() == 6);
        assert!(!ev.contains("\\1a&H59&"));
        assert!(ev.contains("SÍGUEME EN TWITCH"));
        assert!(ev.contains("@t1mk1ll3r4ll"));
    }

    #[test]
    fn bar_stays_for_the_whole_clip() {
        assert_eq!(hold_ms(&on("bar")), 0);
        let ev = events(&on("bar"), 30_000, Some("en"));
        assert!(ev.lines().all(|l| l.contains(",0:00:00.40,") || l.contains(",0:00:30.00,")), "{ev}");
        // Two phases (grow, settle) for each of the six pieces.
        assert_eq!(ev.lines().count(), 12);
        assert!(ev.contains("FOLLOW ME ON TWITCH"));
    }

    #[test]
    fn custom_text_and_color() {
        let cta = Cta { text: "Sub en Kick".into(), platform: "kick".into(), color: "#112233".into(), ..on("end") };
        let ev = events(&cta, 30_000, Some("es"));
        assert!(ev.contains("SUB EN KICK"));
        assert!(ev.contains("\\1c&H332211&"));
    }

    #[test]
    fn pill_goes_where_dragged_and_stays_inside() {
        let at = |x: f64, y: f64| {
            let ev = events(&Cta { x, y, ..on("bar") }, 30_000, None);
            // The pill's settled center: the end of its second-phase \\move.
            let l = ev.lines().nth(3).unwrap();
            let m = &l[l.find("\\move(").unwrap() + 6..];
            let n: Vec<f64> = m[..m.find(')').unwrap()].split(',').map(|v| v.parse().unwrap()).collect();
            (n[2], n[3])
        };
        let (cx, cy) = at(0.5, 0.5);
        assert!((cx - 540.0).abs() < 1.0 && (cy - 960.0).abs() < 1.0, "{cx},{cy}");
        let (cx, cy) = at(0.0, 1.0);
        assert!(cx > 200.0 && (cy - (1920.0 - PILL_H / 2.0)).abs() < 1.0, "{cx},{cy}");
    }

    #[test]
    fn reads_old_positions() {
        let old: Cta = serde_json::from_str(r#"{"enabled":true,"mode":"start","position":"top"}"#).unwrap();
        let c = old.sanitized();
        assert_eq!((c.mode.as_str(), c.y), ("end", TOP_Y));
        assert!(!serde_json::to_string(&c).unwrap().contains("position"));
        let old: Cta = serde_json::from_str(r#"{"enabled":true,"position":"bottom"}"#).unwrap();
        assert_eq!(old.sanitized().y, BOTTOM_Y);
        let saved: Cta = serde_json::from_str(r#"{"enabled":true,"y":0.5}"#).unwrap();
        assert_eq!(saved.sanitized().y, 0.5);
        let c = Cta::default().sanitized();
        assert_eq!((c.x, c.y), (0.5, DEFAULT_Y));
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

    #[test]
    fn styles_and_animations() {
        // The logo keeps its brand color on a pill of another color.
        let pink = events(&Cta { color: "#ff2a85".into(), ..on("bar") }, 30_000, None);
        assert!(pink.contains("\\1c&HFF4691&\\p3"), "{pink}");
        // Badge: the handle only, no "Follow me on".
        let badge = events(&Cta { style: "badge".into(), ..on("end") }, 30_000, None);
        assert!(!badge.contains("FOLLOW ME") && badge.contains("@t1mk1ll3r4ll"));
        assert_eq!(badge.lines().filter(|l| l.contains(",0:00:33.00,")).count(), 5);
        // Neon: a glowing edge in the color instead of the drop shadow.
        let neon = events(&Cta { style: "neon".into(), ..on("end") }, 30_000, None);
        assert!(neon.contains("\\bord10\\blur10") && !neon.contains("\\blur12"));
        // Fade: one event per piece; slide: two, starting below.
        let fade = events(&Cta { animation: "fade".into(), ..on("bar") }, 30_000, None);
        assert!(fade.lines().count() == 6 && fade.contains("\\fad(320,0)"));
        let slide = events(&Cta { animation: "slide".into(), ..on("bar") }, 30_000, None);
        assert_eq!(slide.lines().count(), 12);
        // Unknown values fall back.
        let c = Cta { style: "wavy".into(), animation: "spin".into(), ..on("bar") }.sanitized();
        assert_eq!((c.style.as_str(), c.animation.as_str()), ("solid", "pop"));
    }

    #[test]
    fn several_platforms_stack() {
        let more = vec![
            CtaLink { platform: "tiktok".into(), handle: "@t1m".into() },
            CtaLink { platform: "youtube".into(), handle: String::new() },
        ];
        let ev = events(&Cta { more, animation: "fade".into(), ..on("end") }, 30_000, Some("es"));
        // Two pills (the empty handle is skipped), six pieces each.
        assert_eq!(ev.lines().count(), 12, "{ev}");
        assert!(ev.contains("SÍGUEME EN TWITCH") && ev.contains("SÍGUEME EN TIKTOK") && !ev.contains("YOUTUBE"));
        // The second comes in 120 ms later, under the first.
        let handles: Vec<&str> = ev.lines().filter(|l| l.ends_with("@t1mk1ll3r4ll") || l.ends_with("@t1m")).collect();
        assert!(handles[0].contains(",0:00:30.00,") && handles[1].contains(",0:00:30.12,"), "{handles:?}");
        let y = |l: &str| -> f64 { l.split("\\pos(").nth(1).unwrap().split([',', ')']).nth(1).unwrap().parse().unwrap() };
        assert!((y(handles[1]) - y(handles[0]) - (PILL_H + STACK_GAP)).abs() < 1.0);
        // At most two more, kept on save.
        let many = Cta { more: vec![CtaLink::default(); 5], ..on("bar") }.sanitized();
        assert_eq!(many.more.len(), MAX_MORE);
    }

    #[test]
    fn whole_clip_can_leave_at_the_end() {
        let ev = events(&Cta { exit: true, ..on("bar") }, 30_000, None);
        // Grow, settle, leave: three events per piece; the last 250 ms is the exit.
        assert_eq!(ev.lines().count(), 18, "{ev}");
        let leaving: Vec<&str> = ev.lines().filter(|l| l.contains(",0:00:29.75,0:00:30.00,")).collect();
        assert_eq!(leaving.len(), 6);
        assert!(leaving.iter().all(|l| l.contains("\\fad(0,250)") && l.contains("\\fscx40")));
        // Off, or on the end card: no exit.
        assert!(!events(&on("bar"), 30_000, None).contains("\\fad(0,"));
        assert!(!events(&Cta { exit: true, ..on("end") }, 30_000, None).contains("\\fad(0,"));
    }

    #[test]
    fn layouts_render_card_banner_and_minimal() {
        let card = events(&Cta { layout: "card".into(), animation: "fade".into(), ..on("end") }, 30_000, None);
        assert_eq!(card.lines().count(), 6);
        let banner = events(&Cta { layout: "banner".into(), animation: "fade".into(), ..on("end") }, 30_000, None);
        // Banner adds the left accent stripe (7 pieces).
        assert_eq!(banner.lines().count(), 7);
        let minimal = events(&Cta { layout: "minimal".into(), animation: "fade".into(), ..on("end") }, 30_000, None);
        // Minimal has no background or circle: icon + label + handle (3 pieces).
        assert_eq!(minimal.lines().count(), 3);
        assert!(!minimal.contains("\\p1"));
        let float = events(&Cta { layout: "float".into(), animation: "fade".into(), ..on("page") }, 30_000, None);
        assert_eq!(float.lines().count(), 3);
        assert!(!float.contains("\\p1"));
        assert_eq!(hold_ms(&Cta { mode: "page".into(), ..on("page") }), 3000);
        assert_eq!(Cta { layout: "bogus".into(), ..on("bar") }.sanitized().layout, "pill");
    }
}
