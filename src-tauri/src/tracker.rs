//! Object / character tracking across a clip, for panning the vertical crop
//! to follow a moving character or subject.
//!
//! 1. Decodes the clip's video segment (from `sections/` or the local file) at
//!    `SAMPLE_FPS` scaled to `SAMPLE_W` wide as raw RGB24 frames via `ffmpeg`.
//! 2. Extracts the user's selected box (`target: Rect`) from the reference
//!    frame (`ref_ms`) and tracks it forward and backward using local-window
//!    Normalized Cross-Correlation (ZNCC).
//! 3. Smooths the horizontal path and returns `Vec<TrackPoint>` (`t_ms`, `x`)
//!    for `layout.rs` / `render.rs` to drive a smooth `crop=x=...` expression.

use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::AppHandle;

use crate::layout::Rect;
use crate::render;
use crate::tools;

/// Sample rate for tracking (frames per second).
const SAMPLE_FPS: f64 = 2.0;
/// Downscaled width for fast template matching.
const SAMPLE_W: usize = 320;
/// Search radius as a fraction of frame size per step.
const SEARCH_FRAC: f64 = 0.22;
/// Tracked keyframes within this distance (ms) of a manual keyframe are dropped.
const NEAR_MANUAL_MS: u64 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Key {
    /// Milliseconds from the start of the clip.
    pub at: u64,
    /// Normalized horizontal center (`0.0..1.0`) of the tracked subject.
    pub x: f64,
    /// Set by the user: kept when the clip is tracked again.
    #[serde(default)]
    pub manual: bool,
}

/// Track `target` (normalized `0..1` box on the frame at `ref_ms` from clip
/// start) across `start..end` of job `id`, preserving `manual` keyframes in `existing`.
pub fn track_clip(
    app: &AppHandle,
    id: &str,
    start: u64,
    end: u64,
    ref_ms: u64,
    target: Rect,
    existing: Option<&[Key]>,
) -> Result<Vec<Key>, String> {
    let ffmpeg = tools::find_binary("ffmpeg").ok_or_else(|| tools::missing("ffmpeg"))?;
    let video = render::clip_video(app, id, start, end)?;
    let frames = decode_frames(&ffmpeg, Path::new(&video.path), video.offset_ms, video.duration_ms)?;
    if frames.is_empty() {
        return Err(tr!("No video frames to track.", "No hay cuadros de video para seguir."));
    }
    let ref_idx = ((ref_ms as f64 / 1000.0) * SAMPLE_FPS).round() as usize;
    let ref_idx = ref_idx.min(frames.len() - 1);
    let raw = track_frames(&frames, ref_idx, target);
    let smoothed = smooth_points(&raw);
    Ok(match existing {
        Some(prev) => merge_manual(prev, &smoothed),
        None => smoothed,
    })
}

struct Frame {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
}

fn decode_frames(ffmpeg: &Path, path: &Path, offset_ms: u64, duration_ms: u64) -> Result<Vec<Frame>, String> {
    // Probe dimensions first? Even simpler: ask ffmpeg for PPM stream at fixed width.
    let out = tools::command(ffmpeg)
        .args([
            "-nostdin",
            "-v",
            "error",
            "-ss",
            &format!("{:.3}", offset_ms as f64 / 1000.0),
            "-t",
            &format!("{:.3}", duration_ms as f64 / 1000.0),
        ])
        .arg("-i")
        .arg(path)
        .args([
            "-vf",
            &format!("fps={SAMPLE_FPS},scale={SAMPLE_W}:-2"),
            "-f",
            "image2pipe",
            "-vcodec",
            "ppm",
            "-",
        ])
        .output()
        .map_err(|e| tr!("Could not start FFmpeg: {e}", "No se pudo iniciar FFmpeg: {e}"))?;
    Ok(parse_ppms(&out.stdout))
}

/// Parse concatenated binary PPM (P6) images from stdout.
fn parse_ppms(mut data: &[u8]) -> Vec<Frame> {
    let mut frames = Vec::new();
    while !data.is_empty() {
        let mut fields = Vec::new();
        let mut i = 0;
        while fields.len() < 4 {
            while data.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
                i += 1;
            }
            if i >= data.len() {
                return frames;
            }
            let start = i;
            while data.get(i).is_some_and(|b| !b.is_ascii_whitespace()) {
                i += 1;
            }
            let Ok(s) = std::str::from_utf8(&data[start..i]) else {
                return frames;
            };
            fields.push(s);
        }
        let (Ok(w), Ok(h)) = (fields[1].parse::<usize>(), fields[2].parse::<usize>()) else {
            break;
        };
        if fields[0] != "P6" || fields[3] != "255" || w == 0 || h == 0 {
            break;
        }
        let pix_start = i + 1;
        let pix_len = w * h * 3;
        let Some(rgb) = data.get(pix_start..pix_start + pix_len) else {
            break;
        };
        frames.push(Frame { w, h, rgb: rgb.to_vec() });
        data = &data[pix_start + pix_len..];
    }
    frames
}

/// Track `target` forward and backward from `ref_idx` across `frames`.
fn track_frames(frames: &[Frame], ref_idx: usize, target: Rect) -> Vec<Key> {
    let f0 = &frames[ref_idx];
    let tw = ((target.w * f0.w as f64).round() as usize).clamp(8, f0.w / 2);
    let th = ((target.h * f0.h as f64).round() as usize).clamp(8, f0.h / 2);
    let tx = ((target.x * f0.w as f64).round() as usize).min(f0.w - tw);
    let ty = ((target.y * f0.h as f64).round() as usize).min(f0.h - th);
    let template = extract_patch(f0, tx, ty, tw, th);

    let mut centers = vec![0.0f64; frames.len()];
    centers[ref_idx] = (tx as f64 + tw as f64 / 2.0) / f0.w as f64;

    // Forward
    let (mut cx, mut cy) = (tx, ty);
    for i in (ref_idx + 1)..frames.len() {
        let (nx, ny) = match_patch(&frames[i], &template, tw, th, cx, cy);
        cx = nx;
        cy = ny;
        centers[i] = (nx as f64 + tw as f64 / 2.0) / frames[i].w as f64;
    }

    // Backward
    let (mut cx, mut cy) = (tx, ty);
    for i in (0..ref_idx).rev() {
        let (nx, ny) = match_patch(&frames[i], &template, tw, th, cx, cy);
        cx = nx;
        cy = ny;
        centers[i] = (nx as f64 + tw as f64 / 2.0) / frames[i].w as f64;
    }

    centers
        .into_iter()
        .enumerate()
        .map(|(i, x)| Key {
            at: ((i as f64 / SAMPLE_FPS) * 1000.0).round() as u64,
            x: x.clamp(0.0, 1.0),
            manual: false,
        })
        .collect()
}

fn extract_patch(f: &Frame, x: usize, y: usize, w: usize, h: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(w * h * 3);
    for py in y..(y + h) {
        let row = (py * f.w + x) * 3;
        for px in 0..(w * 3) {
            out.push(f.rgb[row + px] as f32);
        }
    }
    let mean = out.iter().sum::<f32>() / out.len().max(1) as f32;
    for v in &mut out {
        *v -= mean;
    }
    out
}

/// Find the best-matching `(x, y)` in `f` near `(prev_x, prev_y)` via ZNCC.
fn match_patch(f: &Frame, tmpl: &[f32], tw: usize, th: usize, prev_x: usize, prev_y: usize) -> (usize, usize) {
    let rx = ((f.w as f64 * SEARCH_FRAC).round() as usize).max(8);
    let ry = ((f.h as f64 * SEARCH_FRAC).round() as usize).max(8);
    let x_min = prev_x.saturating_sub(rx);
    let y_min = prev_y.saturating_sub(ry);
    let x_max = (prev_x + rx).min(f.w.saturating_sub(tw));
    let y_max = (prev_y + ry).min(f.h.saturating_sub(th));

    let tmpl_norm = tmpl.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-5);
    let stride = if tw * th > 900 { 2 } else { 1 };

    let mut best_score = f32::NEG_INFINITY;
    let mut best = (prev_x.min(x_max), prev_y.min(y_max));

    for cy in (y_min..=y_max).step_by(stride) {
        for cx in (x_min..=x_max).step_by(stride) {
            let score = zncc_at(f, tmpl, tmpl_norm, cx, cy, tw, th, stride);
            if score > best_score {
                best_score = score;
                best = (cx, cy);
            }
        }
    }
    best
}

fn zncc_at(f: &Frame, tmpl: &[f32], tmpl_norm: f32, x: usize, y: usize, tw: usize, th: usize, step: usize) -> f32 {
    let mut sum = 0.0f32;
    let mut count = 0usize;
    for py in (0..th).step_by(step) {
        let row = ((y + py) * f.w + x) * 3;
        for px in (0..tw).step_by(step) {
            let idx = row + px * 3;
            sum += f.rgb[idx] as f32 + f.rgb[idx + 1] as f32 + f.rgb[idx + 2] as f32;
            count += 3;
        }
    }
    let mean = sum / count.max(1) as f32;
    let mut dot = 0.0f32;
    let mut img_sq = 0.0f32;
    for py in (0..th).step_by(step) {
        let row = ((y + py) * f.w + x) * 3;
        let trow = py * tw * 3;
        for px in (0..tw).step_by(step) {
            let idx = row + px * 3;
            let tidx = trow + px * 3;
            for c in 0..3 {
                let iv = f.rgb[idx + c] as f32 - mean;
                dot += iv * tmpl[tidx + c];
                img_sq += iv * iv;
            }
        }
    }
    dot / (tmpl_norm * img_sq.sqrt().max(1e-5))
}

/// Merge `tracked` keyframes with `existing` manual keyframes (manual wins
/// within `NEAR_MANUAL_MS`).
pub fn merge_manual(existing: &[Key], tracked: &[Key]) -> Vec<Key> {
    let manual: Vec<Key> = existing.iter().copied().filter(|k| k.manual).collect();
    let mut out: Vec<Key> = tracked
        .iter()
        .copied()
        .filter(|k| !manual.iter().any(|m| k.at.abs_diff(m.at) <= NEAR_MANUAL_MS))
        .collect();
    out.extend(manual);
    out.sort_by_key(|k| k.at);
    out
}
/// 3-tap moving average to remove single-frame jitter.
fn smooth_points(pts: &[Key]) -> Vec<Key> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    pts.iter()
        .enumerate()
        .map(|(i, p)| {
            let lo = i.saturating_sub(1);
            let hi = (i + 1).min(pts.len() - 1);
            let avg = pts[lo..=hi].iter().map(|q| q.x).sum::<f64>() / (hi - lo + 1) as f64;
            Key { at: p.at, x: avg, manual: p.manual }
        })
        .collect()
}

/// Build an ffmpeg `x` expression for `crop=w:h:x:y` that smoothly pans to
/// keep the tracked `x` centered: `min(max(iw*(expr)-ow/2,0),iw-ow)`.
pub fn crop_x_expr(pts: &[Key]) -> String {
    if pts.is_empty() {
        return "(iw-ow)/2".into();
    }
    if pts.len() == 1 {
        return format!("min(max(iw*{:.4}-ow/2\\,0)\\,iw-ow)", pts[0].x);
    }
    // Nested `if(lt(t, t1), lerp, ...)` piecewise linear expression (escaped for ffmpeg filter args).
    let mut expr = format!("{:.4}", pts.last().unwrap().x);
    for w in pts.windows(2).rev() {
        let (a, b) = (&w[0], &w[1]);
        let dt = ((b.at - a.at) as f64 / 1000.0).max(0.001);
        let t0 = a.at as f64 / 1000.0;
        let t1 = b.at as f64 / 1000.0;
        let dx = b.x - a.x;
        let seg = if dx.abs() < 0.001 {
            format!("{:.4}", a.x)
        } else {
            format!("{:.4}+{:.4}*(t-{t0:.3})/{dt:.3}", a.x, dx)
        };
        expr = format!("if(lt(t\\,{t1:.3})\\,{seg}\\,{expr})");
    }
    format!("min(max(iw*({expr})-ow/2\\,0)\\,iw-ow)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_a_moving_sprite_across_frames() {
        let make_frame = |sx: usize, sy: usize| {
            let (w, h) = (80, 45);
            let mut rgb = vec![30u8; w * h * 3];
            // Draw a bright 10x10 sprite at (sx, sy).
            for y in sy..(sy + 10) {
                for x in sx..(sx + 10) {
                    let i = (y * w + x) * 3;
                    rgb[i] = 240;
                    rgb[i + 1] = 220;
                    rgb[i + 2] = 40;
                }
            }
            Frame { w, h, rgb }
        };
        let frames = vec![make_frame(16, 18), make_frame(24, 18), make_frame(34, 18)];
        let target = Rect { x: 16.0 / 80.0, y: 18.0 / 45.0, w: 10.0 / 80.0, h: 10.0 / 45.0 };
        let pts = track_frames(&frames, 0, target);
        assert_eq!(pts.len(), 3);
        assert!((pts[0].x - 21.0 / 80.0).abs() < 0.03);
        assert!((pts[1].x - 29.0 / 80.0).abs() < 0.03);
        assert!((pts[2].x - 39.0 / 80.0).abs() < 0.03);
    }

    #[test]
    fn builds_piecewise_crop_expression() {
        let pts = vec![Key { at: 0, x: 0.25, manual: false }, Key { at: 1000, x: 0.75, manual: false }];
        let expr = crop_x_expr(&pts);
        assert!(expr.starts_with("min(max(iw*(") && expr.contains("0.5000*(t-0.000)/1.000"));
    }

    #[test]
    fn manual_keyframes_win_over_nearby_tracked_ones() {
        let existing = vec![Key { at: 2000, x: 0.8, manual: true }, Key { at: 500, x: 0.1, manual: false }];
        let tracked = vec![
            Key { at: 0, x: 0.3, manual: false },
            Key { at: 1500, x: 0.4, manual: false },
            Key { at: 4000, x: 0.5, manual: false },
        ];
        let merged = merge_manual(&existing, &tracked);
        assert_eq!(merged, vec![
            Key { at: 0, x: 0.3, manual: false },
            Key { at: 2000, x: 0.8, manual: true },
            Key { at: 4000, x: 0.5, manual: false },
        ]);
    }
}
