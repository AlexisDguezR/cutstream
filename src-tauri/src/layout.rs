//! Vertical layouts: how a 16:9 stream frame becomes a 1080×1920 clip.
//!
//! - `blur`: the whole frame in the middle over a blurred copy of itself.
//! - `center`: the middle of the frame, filling the screen.
//! - `stacked`: the facecam on top, gameplay below.
//! - `circle` / `rounded`: gameplay (blur or center) with the facecam
//!   floating over it as a circle or a rounded square, with an optional
//!   border and drop shadow.
//!
//! The facecam is a rectangle the user draws on a frame of the stream, in
//! fractions of the frame so it works at any resolution. A layout is saved
//! per job and remembered per channel (`Settings::layouts`).
//!
//! The round shapes, border and shadow are drawn here once as images
//! (antialiased), so ffmpeg only overlays them instead of computing a mask
//! on every frame.

use serde::{Deserialize, Serialize};

use crate::cta::Cta;
use crate::hook::Hook;
use crate::watermark::Watermark;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const OUT_W: u32 = 1080;
pub const OUT_H: u32 = 1920;

const SHADOW_PAD: u32 = 48;
const SHADOW_OFFSET_Y: f64 = 14.0;
const SHADOW_BLUR: f64 = 30.0;
const SHADOW_OPACITY: f64 = 0.55;
/// Corner radius of the rounded square, as a share of its size.
const CORNER: f64 = 0.16;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Default for Rect {
    /// A guess at the usual spot: the top-left corner.
    fn default() -> Self {
        Self { x: 0.02, y: 0.03, w: 0.25, h: 0.25 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Layout {
    /// "blur" | "center" | "stacked" | "circle" | "rounded"
    pub kind: String,
    /// The facecam inside the source frame, in fractions of its size.
    pub cam: Rect,
    /// Stacked: share of the height that goes to the facecam.
    pub cam_height: f64,
    /// Horizontal crop center for gameplay (`0.0` = left, `0.5` = center, `1.0` = right).
    pub game_x: f64,
    /// Optional custom gameplay crop rectangle (takes precedence over `game_x`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<Rect>,
    /// Floating: facecam width as a share of the clip's width.
    pub cam_size: f64,
    /// Floating: center of the facecam, in fractions of the clip.
    pub cam_x: f64,
    pub cam_y: f64,
    /// Floating: gameplay behind the facecam, "blur" or "center".
    pub background: String,
    pub border: bool,
    /// Border thickness in clip pixels (of 1080 wide).
    pub border_width: u32,
    /// "#rrggbb"
    pub border_color: String,
    pub shadow: bool,
    /// "Follow me on…", drawn with the captions (`cta.rs`).
    pub cta: Cta,
    /// The clip's title over its first seconds (`hook.rs`).
    pub hook: Hook,
    /// Thin animated progress bar along the bottom of the 9:16 clip.
    pub progress_bar: bool,
    /// "#rrggbb" color for the bottom progress bar.
    pub progress_bar_color: String,
    /// Optional @handle watermark (static corner or DVD bounce).
    pub watermark: Watermark,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            kind: "blur".into(),
            cam: Rect::default(),
            cam_height: 0.4,
            game_x: 0.5,
            game: None,
            cam_size: 0.42,
            cam_x: 0.5,
            cam_y: 0.17,
            background: "blur".into(),
            border: true,
            border_width: 8,
            border_color: "#ffffff".into(),
            shadow: true,
            cta: Cta::default(),
            hook: Hook::default(),
            progress_bar: false,
            progress_bar_color: "#ff2a85".into(),
            watermark: Watermark::default(),
        }
    }
}

impl Layout {
    /// The layout for an older job that only has a crop mode.
    pub fn from_crop_mode(mode: &str) -> Self {
        let kind = if mode == "center" { "center" } else { "blur" };
        Self { kind: kind.into(), ..Self::default() }
    }

    /// Values pulled into range, so a hand-edited file can't break ffmpeg.
    pub fn sanitized(mut self) -> Self {
        if !matches!(self.kind.as_str(), "blur" | "center" | "stacked" | "circle" | "rounded") {
            self.kind = "blur".into();
        }
        if self.background != "center" {
            self.background = "blur".into();
        }
        let c = &mut self.cam;
        c.w = c.w.clamp(0.02, 1.0);
        c.h = c.h.clamp(0.02, 1.0);
        c.x = c.x.clamp(0.0, 1.0 - c.w);
        c.y = c.y.clamp(0.0, 1.0 - c.h);
        self.cam_height = self.cam_height.clamp(0.2, 0.6);
        self.game_x = self.game_x.clamp(0.0, 1.0);
        self.game = self.game.map(|mut g| {
            g.w = g.w.clamp(0.04, 1.0);
            g.h = g.h.clamp(0.04, 1.0);
            g.x = g.x.clamp(0.0, 1.0 - g.w);
            g.y = g.y.clamp(0.0, 1.0 - g.h);
            g
        });
        self.cam_size = self.cam_size.clamp(0.15, 0.8);
        self.cam_x = self.cam_x.clamp(0.0, 1.0);
        self.cam_y = self.cam_y.clamp(0.0, 1.0);
        self.border_width = self.border_width.clamp(2, 40);
        self.cta = self.cta.sanitized();
        self.hook = self.hook.sanitized();
        self.watermark = self.watermark.sanitized();
        if parse_hex(&self.border_color).is_none() {
            self.border_color = "#ffffff".into();
        }
        if parse_hex(&self.progress_bar_color).is_none() {
            self.progress_bar_color = "#ff2a85".into();
        }
        self
    }

    fn floating(&self) -> bool {
        matches!(self.kind.as_str(), "circle" | "rounded")
    }
}

/// Floating facecam geometry in output pixels.
struct Float {
    /// Facecam size (square).
    size: u32,
    border: u32,
    /// Top-left of the facecam.
    x: i64,
    y: i64,
}

impl Float {
    fn new(l: &Layout) -> Self {
        let size = even(OUT_W as f64 * l.cam_size);
        let border = if l.border { even(l.border_width as f64) } else { 0 };
        let outer = (size + 2 * border) as i64;
        // Keep the whole facecam, border included, on screen.
        let cx = (l.cam_x * OUT_W as f64).round() as i64;
        let cy = (l.cam_y * OUT_H as f64).round() as i64;
        let ox = (cx - outer / 2).clamp(0, OUT_W as i64 - outer);
        let oy = (cy - outer / 2).clamp(0, OUT_H as i64 - outer);
        Self { size, border, x: ox + border as i64, y: oy + border as i64 }
    }

    fn outer(&self) -> u32 {
        self.size + 2 * self.border
    }
}

/// Write the images a floating layout overlays (shape mask; border and
/// shadow) into `work`. Returns extra ffmpeg inputs, in the order `filter`
/// expects them (input 1, input 2).
pub fn prepare(l: &Layout, work: &Path) -> Result<Vec<PathBuf>, String> {
    if !l.floating() {
        return Ok(Vec::new());
    }
    let f = Float::new(l);
    let round = l.kind == "circle";
    let outer = f.outer();
    let outer_r = if round { outer as f64 / 2.0 } else { outer as f64 * CORNER };
    let inner_r = if round { f.size as f64 / 2.0 } else { (outer_r - f.border as f64).max(0.0) };

    // Border and shadow, behind the facecam.
    let pad = if l.shadow { SHADOW_PAD } else { 0 };
    let side = outer + 2 * pad;
    let (br, bg, bb) = parse_hex(&l.border_color).unwrap_or((255, 255, 255));
    let mut deco = Vec::with_capacity((side * side * 4) as usize);
    let center = side as f64 / 2.0;
    for y in 0..side {
        for x in 0..side {
            let (px, py) = (x as f64 + 0.5 - center, y as f64 + 0.5 - center);
            let half = outer as f64 / 2.0;
            let a_border = if l.border { coverage(sd_round_rect(px, py, half, outer_r)) } else { 0.0 };
            let a_shadow = if l.shadow {
                let d = sd_round_rect(px, py - SHADOW_OFFSET_Y, half, outer_r);
                SHADOW_OPACITY * (1.0 - smoothstep(-SHADOW_BLUR * 0.3, SHADOW_BLUR, d))
            } else {
                0.0
            };
            // Border over shadow (straight alpha).
            let a = a_border + a_shadow * (1.0 - a_border);
            let mix = |c: u8| if a > 0.0 { (c as f64 * a_border / a).round() as u8 } else { 0 };
            deco.extend_from_slice(&[mix(br), mix(bg), mix(bb), (a * 255.0).round() as u8]);
        }
    }
    let deco_path = work.join("deco.pam");
    write_pam(&deco_path, side, &deco)?;

    // The facecam's shape.
    let mut mask = Vec::with_capacity((f.size * f.size) as usize);
    let half = f.size as f64 / 2.0;
    for y in 0..f.size {
        for x in 0..f.size {
            let d = sd_round_rect(x as f64 + 0.5 - half, y as f64 + 0.5 - half, half, inner_r);
            mask.push((coverage(d) * 255.0).round() as u8);
        }
    }
    let mask_path = work.join("mask.pgm");
    write_pgm(&mask_path, f.size, &mask)?;
    Ok(vec![deco_path, mask_path])
}

/// The ffmpeg filter graph for a layout, ending in captions as `[v]`.
/// Input 0 is the video; floating layouts also need `prepare`'s images as
/// inputs 1 and 2. The render uses `filter_tracked`; this is for tests.
#[cfg(test)]
pub fn filter(l: &Layout) -> String {
    filter_tracked(l, None)
}

/// Same as `filter`, optionally panning the gameplay crop along `track`.
pub fn filter_tracked(l: &Layout, track: Option<&[crate::tracker::Key]>) -> String {
    let fill = |w: u32, h: u32| {
        format!("scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},setsar=1")
    };
    let fill_game = |w: u32, h: u32| match track {
        Some(pts) if !pts.is_empty() => format!(
            "scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}:{}:(ih-oh)/2,setsar=1",
            crate::tracker::crop_x_expr(pts)
        ),
        _ if l.game.is_some() => {
            let g = l.game.unwrap();
            format!("crop=iw*{:.4}:ih*{:.4}:iw*{:.4}:ih*{:.4},{}", g.w, g.h, g.x, g.y, fill(w, h))
        }
        _ if (l.game_x - 0.5).abs() > 0.001 => format!(
            "scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}:(iw-ow)*{:.4}:(ih-oh)/2,setsar=1",
            l.game_x.clamp(0.0, 1.0)
        ),
        _ => fill(w, h),
    };
    let blur_bg = format!(
        "[a]{},boxblur=24:3,eq=brightness=-0.12[bg0];[b]scale={OUT_W}:-2,setsar=1[fg];\
[bg0][fg]overlay=(W-w)/2:(H-h)/2",
        fill(OUT_W, OUT_H)
    );
    let c = l.cam;
    let cam_crop = format!("crop=iw*{:.4}:ih*{:.4}:iw*{:.4}:ih*{:.4}", c.w, c.h, c.x, c.y);
    match l.kind.as_str() {
        "center" => format!("[0:v]{},ass=captions.ass:fontsdir=fonts[v]", fill_game(OUT_W, OUT_H)),
        "stacked" => {
            let cam_h = even(OUT_H as f64 * l.cam_height);
            let game_h = OUT_H - cam_h;
            format!(
                "[0:v]split[a][b];[a]{cam_crop},{}[cam];[b]{}[game];[cam][game]vstack,ass=captions.ass:fontsdir=fonts[v]",
                fill(OUT_W, cam_h),
                fill_game(OUT_W, game_h)
            )
        }
        "circle" | "rounded" => {
            let f = Float::new(l);
            let pad = if l.shadow { SHADOW_PAD as i64 } else { 0 };
            let (dx, dy) = (f.x - f.border as i64 - pad, f.y - f.border as i64 - pad);
            // Every split output must be used, or ffmpeg refuses the graph.
            let (split, bg) = if l.background == "center" {
                ("split=2[a][c]", format!("[a]{}", fill_game(OUT_W, OUT_H)))
            } else {
                ("split=3[a][b][c]", blur_bg)
            };
            format!(
                "[0:v]{split};{bg}[bg];\
[c]{cam_crop},{},format=yuva420p[cam];[2:v]format=gray[mask];[cam][mask]alphamerge[camr];\
[bg][1:v]overlay={dx}:{dy}[deco];[deco][camr]overlay={}:{},ass=captions.ass:fontsdir=fonts[v]",
                fill(f.size, f.size),
                f.x,
                f.y
            )
        }
        _ => format!("[0:v]split[a][b];{blur_bg},ass=captions.ass:fontsdir=fonts[v]"),
    }
}

/// Signed distance from a point (relative to the center) to a square of
/// half-size `half` with corner radius `r`: negative inside.
fn sd_round_rect(px: f64, py: f64, half: f64, r: f64) -> f64 {
    let qx = px.abs() - (half - r);
    let qy = py.abs() - (half - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// How much of a pixel a shape covers, from its signed distance.
fn coverage(d: f64) -> f64 {
    (0.5 - d).clamp(0.0, 1.0)
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn even(v: f64) -> u32 {
    ((v / 2.0).round() as u32 * 2).max(2)
}

fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let n = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some((n(0)?, n(2)?, n(4)?))
}

/// RGBA image in PAM format (ffmpeg reads it; no image library needed).
fn write_pam(path: &Path, side: u32, rgba: &[u8]) -> Result<(), String> {
    let mut f = fs::File::create(path).map_err(|e| e.to_string())?;
    write!(f, "P7\nWIDTH {side}\nHEIGHT {side}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n")
        .and_then(|_| f.write_all(rgba))
        .map_err(|e| e.to_string())
}

/// Grayscale image in PGM format.
fn write_pgm(path: &Path, side: u32, gray: &[u8]) -> Result<(), String> {
    let mut f = fs::File::create(path).map_err(|e| e.to_string())?;
    write!(f, "P5\n{side} {side}\n255\n").and_then(|_| f.write_all(gray)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_crop_modes_map_to_layouts() {
        assert_eq!(Layout::from_crop_mode("center").kind, "center");
        assert_eq!(Layout::from_crop_mode("split").kind, "blur");
    }

    #[test]
    fn sanitizes_bad_values() {
        let l = Layout {
            kind: "weird".into(),
            cam: Rect { x: 0.9, y: -1.0, w: 0.5, h: 2.0 },
            cam_size: 5.0,
            border_color: "red".into(),
            ..Layout::default()
        }
        .sanitized();
        assert_eq!(l.kind, "blur");
        assert_eq!(l.cam, Rect { x: 0.5, y: 0.0, w: 0.5, h: 1.0 });
        assert_eq!(l.cam_size, 0.8);
        assert_eq!(l.border_color, "#ffffff");
    }

    #[test]
    fn every_filter_ends_in_captions() {
        for kind in ["blur", "center", "stacked", "circle", "rounded"] {
            let l = Layout { kind: kind.into(), ..Layout::default() };
            assert!(filter(&l).ends_with("ass=captions.ass:fontsdir=fonts[v]"), "{kind}");
        }
    }

    #[test]
    fn stacked_heights_add_up() {
        let l = Layout { kind: "stacked".into(), cam_height: 0.4, ..Layout::default() };
        let f = filter(&l);
        assert!(f.contains("crop=1080:768"), "{f}");
        assert!(f.contains("crop=1080:1152"), "{f}");
    }

    #[test]
    fn floating_cam_stays_on_screen() {
        let l = Layout { kind: "circle".into(), cam_x: 0.0, cam_y: 1.0, ..Layout::default() };
        let f = Float::new(&l);
        assert_eq!(f.x, f.border as i64);
        assert_eq!(f.y + f.size as i64 + f.border as i64, OUT_H as i64);
    }

    #[test]
    fn shapes_are_antialiased() {
        // Circle of radius 10: center inside, far corner outside, edge partial.
        assert_eq!(coverage(sd_round_rect(0.0, 0.0, 10.0, 10.0)), 1.0);
        assert_eq!(coverage(sd_round_rect(9.5, 9.5, 10.0, 10.0)), 0.0);
        let edge = coverage(sd_round_rect(10.0, 0.0, 10.0, 10.0));
        assert!(edge > 0.0 && edge < 1.0);
        // Square corners are filled when the radius is 0.
        assert_eq!(coverage(sd_round_rect(9.0, 9.0, 10.0, 0.0)), 1.0);
    }

    #[test]
    fn writes_images_for_floating_layouts() {
        let dir = std::env::temp_dir().join(format!("clipper-layout-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let l = Layout { kind: "rounded".into(), ..Layout::default() };
        let files = prepare(&l, &dir).unwrap();
        assert_eq!(files.len(), 2);
        assert!(files.iter().all(|f| f.is_file()));
        assert!(prepare(&Layout::default(), &dir).unwrap().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    /// Runs each layout through a real ffmpeg (if one with libass is
    /// installed) on a tiny generated video, so a broken graph fails here.
    #[test]
    fn every_layout_runs_in_ffmpeg() {
        let Some(ffmpeg) = crate::tools::find_ffmpeg_with_captions() else { return };
        let dir = std::env::temp_dir().join(format!("clipper-ffmpeg-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("captions.ass"), crate::captions::build(&[], 0, 1000, &Default::default())).unwrap();
        fs::create_dir_all(dir.join("fonts")).unwrap();
        for kind in ["blur", "center", "stacked", "circle", "rounded"] {
            for background in ["blur", "center"] {
                for (border, shadow) in [(true, true), (false, false)] {
                    let l = Layout { kind: kind.into(), background: background.into(), border, shadow, ..Layout::default() };
                    let mut cmd = std::process::Command::new(&ffmpeg);
                    cmd.current_dir(&dir).args(["-nostdin", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=640x360:d=0.2"]);
                    for image in prepare(&l, &dir).unwrap() {
                        cmd.args(["-loop", "1", "-i"]).arg(image);
                    }
                    let out = cmd
                        .args(["-t", "0.2", "-filter_complex", &filter(&l), "-map", "[v]", "-f", "null", "-"])
                        .output()
                        .unwrap();
                    assert!(out.status.success(), "{kind}/{background}/{border}: {}", String::from_utf8_lossy(&out.stderr));
                }
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
