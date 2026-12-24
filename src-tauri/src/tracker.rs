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
use std::time::{Duration, Instant};
use crate::ctx::AppHandle;
#[cfg(feature = "gui")]
use crate::ctx::Emitter;

use crate::layout::Rect;
use crate::render;
use crate::tools;

/// Sample rate for fast pixel tracking (frames per second).
const SAMPLE_FPS: f64 = 4.0;
/// Downscaled width for fast template matching.
const SAMPLE_W: usize = 320;
/// Sample rate and width for AI (NanoTrack) tracking — sharper & less motion blur.
const AI_SAMPLE_FPS: f64 = 8.0;
const AI_SAMPLE_W: usize = 640;
/// Search radius as a fraction of frame size per step.
const SEARCH_FRAC: f64 = 0.22;
/// Minimum ZNCC correlation score to accept a match (below this, hold previous position).
const MIN_SCORE: f32 = 0.32;
/// Minimum ZNCC score to adapt the active template toward the matched patch.
const ADAPT_SCORE: f32 = 0.70;
/// Minimum ZNCC score against the original template for full-frame re-acquire.
const REACQUIRE_SCORE: f32 = 0.48;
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

pub const EVENT_PROGRESS: &str = "track-progress";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TrackProgress {
    job_id: String,
    percent: u8,
    at_ms: u64,
    x: f64,
}

/// Extract a single JPEG frame from the exact same `clip_video` segment and
/// offset that `track_clip` decodes, so the selection box aligns 1:1 with tracking.
pub fn track_frame(app: &AppHandle, id: &str, start: u64, end: u64, at_ms: u64) -> Result<String, String> {
    let dir = crate::jobs::job_dir(app, id)?.join("frames");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join(format!("track-{start}-{end}-{at_ms}.jpg"));
    if out.is_file() {
        return Ok(out.to_string_lossy().into_owned());
    }
    let ffmpeg = tools::find_binary("ffmpeg").ok_or_else(|| tools::missing("ffmpeg"))?;
    let video = render::clip_video(app, id, start, end)?;
    let seek_ms = video.offset_ms + at_ms.min(video.duration_ms);
    let tmp = dir.join(format!("track-{start}-{end}-{at_ms}.tmp.jpg"));
    let res = tools::command(&ffmpeg)
        .args(["-nostdin", "-y", "-v", "error", "-ss", &format!("{:.3}", seek_ms as f64 / 1000.0)])
        .arg("-i")
        .arg(&video.path)
        .args(["-frames:v", "1", "-q:v", "3"])
        .arg(&tmp)
        .output()
        .map_err(|e| tr!("Could not start FFmpeg: {e}", "No se pudo iniciar FFmpeg: {e}"))?;
    if !res.status.success() || !tmp.is_file() {
        let _ = std::fs::remove_file(&tmp);
        return Err(tr!("Could not read that frame.", "No se pudo leer ese cuadro."));
    }
    std::fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
    Ok(out.to_string_lossy().into_owned())
}

/// Track `target` (normalized `0..1` box on the frame at `ref_ms` from clip
/// start) across `start..end` of job `id`, preserving `manual` keyframes in `existing`.
/// When `ai` is true, uses the NanoTrack ONNX model instead of the built-in ZNCC matcher.
pub fn track_clip(
    app: &AppHandle,
    id: &str,
    start: u64,
    end: u64,
    ref_ms: u64,
    target: Rect,
    existing: Option<&[Key]>,
    ai: bool,
) -> Result<Vec<Key>, String> {
    // The AI tracker needs tract (`ai-tracker` feature); without it the
    // built-in matcher below is the tracker.
    #[cfg(not(feature = "ai-tracker"))]
    if ai {
        return Err(tr!(
            "The AI tracker needs a build with --features ai-tracker.",
            "El seguimiento con IA necesita una compilación con --features ai-tracker."
        ));
    }
    #[cfg(feature = "ai-tracker")]
    let models = if ai { Some(crate::models::nanotrack(app)?) } else { None };
    #[cfg(not(feature = "ai-tracker"))]
    let _models: Option<(std::path::PathBuf, std::path::PathBuf)> = None;
    let (fps, sample_w) = if ai { (AI_SAMPLE_FPS, AI_SAMPLE_W) } else { (SAMPLE_FPS, SAMPLE_W) };
    let ffmpeg = tools::find_binary("ffmpeg").ok_or_else(|| tools::missing("ffmpeg"))?;
    let video = render::clip_video(app, id, start, end)?;
    let frames = decode_frames(&ffmpeg, Path::new(&video.path), video.offset_ms, video.duration_ms, fps, sample_w)?;
    if frames.is_empty() {
        return Err(tr!("No video frames to track.", "No hay cuadros de video para seguir."));
    }
    let ref_idx = ((ref_ms as f64 / 1000.0) * fps).round() as usize;
    let ref_idx = ref_idx.min(frames.len() - 1);
    let total = frames.len().max(1);
    let mut last_emit = Instant::now();
    let emit_progress = |done: usize, at_ms: u64, x: f64, last_emit: &mut Instant| {
        if done == total || last_emit.elapsed() >= Duration::from_millis(160) {
            *last_emit = Instant::now();
            let _ = app.emit(
                EVENT_PROGRESS,
                TrackProgress {
                    job_id: id.to_string(),
                    percent: ((done * 100) / total).min(100) as u8,
                    at_ms,
                    x: x.clamp(0.0, 1.0),
                },
            );
        }
    };
    #[cfg(feature = "ai-tracker")]
    let raw = if let Some((backbone, head)) = models {
        let rgb_frames: Vec<crate::nanotrack::RgbFrame<'_>> = frames
            .iter()
            .enumerate()
            .map(|(i, f)| crate::nanotrack::RgbFrame {
                at_ms: ((i as f64 / fps) * 1000.0).round() as u64,
                w: f.w as u32,
                h: f.h as u32,
                rgb: &f.rgb,
            })
            .collect();
        crate::nanotrack::track_frames(
            &backbone,
            &head,
            &rgb_frames,
            ref_idx,
            target.x,
            target.y,
            target.w,
            target.h,
            |done, _total, at_ms, x| emit_progress(done, at_ms, x, &mut last_emit),
        )?
        .into_iter()
        .map(|(at, x)| Key { at, x, manual: false })
        .collect()
    } else {
        let mut done = 1usize;
        track_frames_with(&frames, ref_idx, target, |idx, x| {
            done += 1;
            let at_ms = ((idx as f64 / fps) * 1000.0).round() as u64;
            emit_progress(done, at_ms, x, &mut last_emit);
        })
    };
    #[cfg(not(feature = "ai-tracker"))]
    let raw = {
        let mut done = 1usize;
        track_frames_with(&frames, ref_idx, target, |idx, x| {
            done += 1;
            let at_ms = ((idx as f64 / fps) * 1000.0).round() as u64;
            emit_progress(done, at_ms, x, &mut last_emit);
        })
    };
    let smoothed = smooth_points(&raw);
    let simplified = simplify_keys(&smoothed, 40);
    Ok(match existing {
        Some(prev) => merge_manual(prev, &simplified),
        None => simplified,
    })
}

/// Uniformly downsample a smoothed path to at most `max_pts` evenly spaced
/// keyframes (keeping start and end) so ffmpeg stays smooth and within
/// `av_expr_parse` limits without introducing uneven RDP corners.
fn simplify_keys(pts: &[Key], max_pts: usize) -> Vec<Key> {
    if pts.len() <= max_pts {
        return pts.to_vec();
    }
    let last = pts.len() - 1;
    let count = max_pts.max(2);
    (0..count)
        .map(|i| {
            let idx = (i * last) / (count - 1);
            pts[idx]
        })
        .collect()
}

struct Frame {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
}

fn decode_frames(ffmpeg: &Path, path: &Path, offset_ms: u64, duration_ms: u64, fps: f64, width: usize) -> Result<Vec<Frame>, String> {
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
            &format!("fps={fps},scale={width}:-2"),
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
#[cfg(test)]
fn track_frames(frames: &[Frame], ref_idx: usize, target: Rect) -> Vec<Key> {
    track_frames_with(frames, ref_idx, target, |_, _| {})
}

fn track_frames_with(
    frames: &[Frame],
    ref_idx: usize,
    target: Rect,
    mut on_step: impl FnMut(usize, f64),
) -> Vec<Key> {
    let f0 = &frames[ref_idx];
    let tw = ((target.w * f0.w as f64).round() as usize).clamp(8, f0.w / 2);
    let th = ((target.h * f0.h as f64).round() as usize).clamp(8, f0.h / 2);
    let tx = ((target.x * f0.w as f64).round() as usize).min(f0.w - tw);
    let ty = ((target.y * f0.h as f64).round() as usize).min(f0.h - th);
    let template = extract_patch(f0, tx, ty, tw, th);
    let flipped_template = flip_patch_x(&template, tw, th);

    let mut centers = vec![0.0f64; frames.len()];
    centers[ref_idx] = (tx as f64 + tw as f64 / 2.0) / f0.w as f64;

    // Forward
    let (mut cx, mut cy) = (tx, ty);
    let mut active_tmpl = template.clone();
    let mut active_flip = flipped_template.clone();
    let mut missed = 0usize;
    for i in (ref_idx + 1)..frames.len() {
        let (nx, ny, score, used_flip) = if missed >= 2 {
            let (rx, ry, rs, rf) = match_patch_global(&frames[i], &template, &flipped_template, tw, th);
            if rs >= REACQUIRE_SCORE {
                (rx, ry, rs, rf)
            } else {
                match_patch_both(&frames[i], &active_tmpl, &active_flip, tw, th, cx, cy, 1.6)
            }
        } else {
            let radius_mul = if missed > 0 { 1.6 } else { 1.0 };
            match_patch_both(&frames[i], &active_tmpl, &active_flip, tw, th, cx, cy, radius_mul)
        };
        if score >= MIN_SCORE {
            cx = nx;
            cy = ny;
            missed = 0;
            if score >= ADAPT_SCORE {
                let orig_s = zncc_at(&frames[i], &template, nx, ny, tw, th, 2)
                    .max(zncc_at(&frames[i], &flipped_template, nx, ny, tw, th, 2));
                if orig_s >= 0.38 {
                    let patch = extract_patch(&frames[i], nx, ny, tw, th);
                    let unflipped = if used_flip { flip_patch_x(&patch, tw, th) } else { patch };
                    blend_patch(&mut active_tmpl, &unflipped, 0.12);
                    active_flip = flip_patch_x(&active_tmpl, tw, th);
                }
            }
        } else {
            missed += 1;
        }
        let cx_norm = (cx as f64 + tw as f64 / 2.0) / frames[i].w as f64;
        centers[i] = cx_norm;
        on_step(i, cx_norm);
    }

    // Backward
    let (mut cx, mut cy) = (tx, ty);
    let mut active_tmpl = template.clone();
    let mut active_flip = flipped_template.clone();
    let mut missed = 0usize;
    for i in (0..ref_idx).rev() {
        let (nx, ny, score, used_flip) = if missed >= 2 {
            let (rx, ry, rs, rf) = match_patch_global(&frames[i], &template, &flipped_template, tw, th);
            if rs >= REACQUIRE_SCORE {
                (rx, ry, rs, rf)
            } else {
                match_patch_both(&frames[i], &active_tmpl, &active_flip, tw, th, cx, cy, 1.6)
            }
        } else {
            let radius_mul = if missed > 0 { 1.6 } else { 1.0 };
            match_patch_both(&frames[i], &active_tmpl, &active_flip, tw, th, cx, cy, radius_mul)
        };
        if score >= MIN_SCORE {
            cx = nx;
            cy = ny;
            missed = 0;
            if score >= ADAPT_SCORE {
                let orig_s = zncc_at(&frames[i], &template, nx, ny, tw, th, 2)
                    .max(zncc_at(&frames[i], &flipped_template, nx, ny, tw, th, 2));
                if orig_s >= 0.38 {
                    let patch = extract_patch(&frames[i], nx, ny, tw, th);
                    let unflipped = if used_flip { flip_patch_x(&patch, tw, th) } else { patch };
                    blend_patch(&mut active_tmpl, &unflipped, 0.12);
                    active_flip = flip_patch_x(&active_tmpl, tw, th);
                }
            }
        } else {
            missed += 1;
        }
        let cx_norm = (cx as f64 + tw as f64 / 2.0) / frames[i].w as f64;
        centers[i] = cx_norm;
        on_step(i, cx_norm);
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
    // Weight the center of the box 4x higher than the outer border so surrounding
    // background (fog, walls, floor) doesn't pull the match off the subject.
    for py in 0..h {
        let dy = ((py as f32 + 0.5) / h as f32 - 0.5).abs() * 2.0;
        for px in 0..w {
            let dx = ((px as f32 + 0.5) / w as f32 - 0.5).abs() * 2.0;
            let weight = if dx <= 0.6 && dy <= 0.6 { 1.0 } else { 0.25 };
            let idx = (py * w + px) * 3;
            for c in 0..3 {
                out[idx + c] = (out[idx + c] - mean) * weight;
            }
        }
    }
    out
}

fn flip_patch_x(tmpl: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; tmpl.len()];
    for y in 0..h {
        for x in 0..w {
            let src = (y * w + x) * 3;
            let dst = (y * w + (w - 1 - x)) * 3;
            out[dst..dst + 3].copy_from_slice(&tmpl[src..src + 3]);
        }
    }
    out
}

fn blend_patch(dst: &mut [f32], src: &[f32], alpha: f32) {
    let keep = 1.0 - alpha;
    for (d, s) in dst.iter_mut().zip(src.iter()) {
        *d = *d * keep + *s * alpha;
    }
}

/// Coarse full-frame search to re-acquire the subject after a dash/fall/room cut.
fn match_patch_global(f: &Frame, tmpl: &[f32], flip: &[f32], tw: usize, th: usize) -> (usize, usize, f32, bool) {
    let x_max = f.w.saturating_sub(tw);
    let y_max = f.h.saturating_sub(th);
    let step = 4usize;
    let mut best_score = f32::NEG_INFINITY;
    let mut best = (0usize, 0usize);
    let mut best_flip = false;
    for cy in (0..=y_max).step_by(step) {
        for cx in (0..=x_max).step_by(step) {
            let s1 = zncc_at(f, tmpl, cx, cy, tw, th, step);
            if s1 > best_score {
                best_score = s1;
                best = (cx, cy);
                best_flip = false;
            }
            let s2 = zncc_at(f, flip, cx, cy, tw, th, step);
            if s2 > best_score {
                best_score = s2;
                best = (cx, cy);
                best_flip = true;
            }
        }
    }
    (best.0, best.1, best_score, best_flip)
}

/// Find the best-matching `(x, y, score, flipped)` in `f` near `(prev_x, prev_y)` via ZNCC.
fn match_patch_both(
    f: &Frame,
    tmpl: &[f32],
    flip: &[f32],
    tw: usize,
    th: usize,
    prev_x: usize,
    prev_y: usize,
    radius_mul: f64,
) -> (usize, usize, f32, bool) {
    let rx = ((f.w as f64 * SEARCH_FRAC * radius_mul).round() as usize).max(8);
    let ry = ((f.h as f64 * SEARCH_FRAC * radius_mul).round() as usize).max(8);
    let x_min = prev_x.saturating_sub(rx);
    let y_min = prev_y.saturating_sub(ry);
    let x_max = (prev_x + rx).min(f.w.saturating_sub(tw));
    let y_max = (prev_y + ry).min(f.h.saturating_sub(th));

    let coarse = if tw * th > 400 { 3 } else { 2 };

    let mut best_score = f32::NEG_INFINITY;
    let mut best = (prev_x.min(x_max), prev_y.min(y_max));
    let mut best_flip = false;

    for cy in (y_min..=y_max).step_by(coarse) {
        for cx in (x_min..=x_max).step_by(coarse) {
            let s1 = zncc_at(f, tmpl, cx, cy, tw, th, coarse);
            if s1 > best_score {
                best_score = s1;
                best = (cx, cy);
                best_flip = false;
            }
            let s2 = zncc_at(f, flip, cx, cy, tw, th, coarse);
            if s2 > best_score {
                best_score = s2;
                best = (cx, cy);
                best_flip = true;
            }
        }
    }
    // Fine refinement around the coarse winner.
    let fx0 = best.0.saturating_sub(coarse).max(x_min);
    let fy0 = best.1.saturating_sub(coarse).max(y_min);
    let fx1 = (best.0 + coarse).min(x_max);
    let fy1 = (best.1 + coarse).min(y_max);
    let fine_step = if tw * th > 1600 { 2 } else { 1 };
    for cy in fy0..=fy1 {
        for cx in fx0..=fx1 {
            let s1 = zncc_at(f, tmpl, cx, cy, tw, th, fine_step);
            if s1 > best_score {
                best_score = s1;
                best = (cx, cy);
                best_flip = false;
            }
            let s2 = zncc_at(f, flip, cx, cy, tw, th, fine_step);
            if s2 > best_score {
                best_score = s2;
                best = (cx, cy);
                best_flip = true;
            }
        }
    }
    (best.0, best.1, best_score, best_flip)
}

fn zncc_at(f: &Frame, tmpl: &[f32], x: usize, y: usize, tw: usize, th: usize, step: usize) -> f32 {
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
    let mut tmpl_sq = 0.0f32;
    for py in (0..th).step_by(step) {
        let row = ((y + py) * f.w + x) * 3;
        let trow = py * tw * 3;
        for px in (0..tw).step_by(step) {
            let idx = row + px * 3;
            let tidx = trow + px * 3;
            for c in 0..3 {
                let iv = f.rgb[idx + c] as f32 - mean;
                let tv = tmpl[tidx + c];
                dot += iv * tv;
                img_sq += iv * iv;
                tmpl_sq += tv * tv;
            }
        }
    }
    dot / (tmpl_sq.sqrt().max(1e-5) * img_sq.sqrt().max(1e-5))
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
/// Smooth 5-tap Gaussian-like filter (2 passes) + max pan speed clamp so
/// the camera glides without wobbling on sprite flips while keeping up with dashes.
fn smooth_points(pts: &[Key]) -> Vec<Key> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let pass = |src: &[Key]| -> Vec<Key> {
        let n = src.len();
        src.iter()
            .enumerate()
            .map(|(i, p)| {
                let g = |idx: isize| src[idx.clamp(0, n as isize - 1) as usize].x;
                let ii = i as isize;
                let x = (g(ii - 2) + 4.0 * g(ii - 1) + 6.0 * g(ii) + 4.0 * g(ii + 1) + g(ii + 2)) / 16.0;
                Key { at: p.at, x, manual: p.manual }
            })
            .collect()
    };
    let mut out = pass(&pass(pts));
    // Limit pan speed to 1.5 frame-widths/sec using each segment's actual dt
    // so fast dashes stay framed without instant 1-frame teleports.
    for i in 1..out.len() {
        let dt = ((out[i].at.saturating_sub(out[i - 1].at)) as f64 / 1000.0).max(0.05);
        let max_step = 1.5 * dt;
        let dx = out[i].x - out[i - 1].x;
        if dx.abs() > max_step {
            out[i].x = out[i - 1].x + dx.signum() * max_step;
        }
    }
    out
}

/// One stretch between two keyframes: the shot's middle is
/// `a + s*(c1 + s*(c2 + s*c3))` with `s` going 0 → 1 from `t0` over `dt`
/// seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Segment {
    t0: f64,
    dt: f64,
    a: f64,
    c1: f64,
    c2: f64,
    c3: f64,
}

impl Segment {
    #[cfg(test)]
    fn at(&self, t: f64) -> f64 {
        let s = ((t - self.t0) / self.dt).clamp(0.0, 1.0);
        self.a + s * (self.c1 + s * (self.c2 + s * self.c3))
    }
}

/// The path through `pts` as a monotone cubic (Fritsch–Carlson): it passes
/// through every keyframe and never overshoots, eases in and out where the
/// shot holds or turns back (a pan between two far keyframes starts and
/// stops gently) and keeps its speed through keyframes that are on the way
/// (a dense track doesn't pulse). The ends ease too.
fn segments(pts: &[Key]) -> Vec<Segment> {
    let n = pts.len();
    if n < 2 {
        return Vec::new();
    }
    let h: Vec<f64> = pts.windows(2).map(|w| (w[1].at.saturating_sub(w[0].at) as f64 / 1000.0).max(0.001)).collect();
    let d: Vec<f64> = pts.windows(2).zip(&h).map(|(w, h)| (w[1].x - w[0].x) / h).collect();
    let mut m = vec![0.0; n];
    for k in 1..n - 1 {
        let (d0, d1) = (d[k - 1], d[k]);
        if d0 * d1 > 0.0 {
            let (w1, w2) = (2.0 * h[k] + h[k - 1], h[k] + 2.0 * h[k - 1]);
            m[k] = (w1 + w2) / (w1 / d0 + w2 / d1);
        }
    }
    pts.windows(2)
        .enumerate()
        .map(|(k, w)| {
            let (a, b, dt) = (w[0].x, w[1].x, h[k]);
            let (m0, m1) = (m[k] * dt, m[k + 1] * dt);
            Segment {
                t0: w[0].at as f64 / 1000.0,
                dt,
                a,
                c1: m0,
                c2: 3.0 * (b - a) - 2.0 * m0 - m1,
                c3: 2.0 * (a - b) + m0 + m1,
            }
        })
        .collect()
}

/// Build an ffmpeg `x` expression for `crop=w:h:x:y` that smoothly pans to
/// keep the tracked `x` centered: `min(max(iw*(expr)-ow/2,0),iw-ow)`, the
/// path being `segments` (commas escaped for a filter graph; no `;`, which
/// would end the filter).
pub fn crop_x_expr(pts: &[Key]) -> String {
    let owned;
    let pts = if pts.len() > 40 {
        owned = simplify_keys(pts, 40);
        &owned
    } else {
        pts
    };
    let Some(last) = pts.last() else {
        return "(iw-ow)/2".into();
    };
    let mut expr = format!("{:.4}", last.x);
    for seg in segments(pts).iter().rev() {
        let t1 = seg.t0 + seg.dt;
        let body = if seg.c1.abs() < 1e-5 && seg.c2.abs() < 1e-5 && seg.c3.abs() < 1e-5 {
            format!("{:.4}", seg.a)
        } else {
            let s = format!("((t-{:.3})/{:.3})", seg.t0, seg.dt);
            format!("({:.4}+{s}*({:.5}+{s}*({:.5}+{s}*{:.5})))", seg.a, seg.c1, seg.c2, seg.c3)
        };
        expr = format!("if(lt(t\\,{t1:.3})\\,{body}\\,{expr})");
    }
    if pts.len() > 1 {
        // Before the first keyframe, hold it.
        expr = format!("if(lt(t\\,{:.3})\\,{:.4}\\,{expr})", pts[0].at as f64 / 1000.0, pts[0].x);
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

    fn key(at: u64, x: f64) -> Key {
        Key { at, x, manual: false }
    }

    #[test]
    fn builds_piecewise_crop_expression() {
        let expr = crop_x_expr(&[key(0, 0.25), key(1000, 0.75)]);
        assert!(expr.starts_with("min(max(iw*(if(lt(t\\,0.000)"), "{expr}");
        assert!(!expr.contains(';'), "{expr}");
        assert_eq!(crop_x_expr(&[key(0, 0.4)]), "min(max(iw*(0.4000)-ow/2\\,0)\\,iw-ow)");
        assert_eq!(crop_x_expr(&[]), "(iw-ow)/2");
    }

    /// The path goes through each keyframe, eases out of a hold and into the
    /// next, and never goes past them.
    #[test]
    fn pans_ease_between_far_keyframes() {
        let segs = segments(&[key(0, 0.2), key(4000, 0.8), key(6000, 0.8)]);
        let x = |t: f64| segs.iter().find(|s| t < s.t0 + s.dt).unwrap_or(segs.last().unwrap()).at(t);
        assert!((x(0.0) - 0.2).abs() < 1e-9 && (x(4.0) - 0.8).abs() < 1e-9);
        // Slow at both ends of the pan, fastest in the middle.
        let speed = |t: f64| (x(t + 0.01) - x(t)) / 0.01;
        assert!(speed(0.0) < 0.02 && speed(3.98) < 0.02, "{} {}", speed(0.0), speed(3.98));
        assert!(speed(2.0) > 0.2, "{}", speed(2.0));
        assert!((0..=600).all(|i| { let v = x(i as f64 / 100.0); (0.2..=0.8 + 1e-9).contains(&v) }));
    }

    /// Through keyframes on the way, the shot keeps moving (no stop at each).
    #[test]
    fn dense_tracks_dont_pulse() {
        let pts: Vec<Key> = (0..9).map(|i| key(i * 500, 0.2 + 0.05 * i as f64)).collect();
        let segs = segments(&pts);
        let speed = |t: f64| {
            let s = segs.iter().find(|s| t < s.t0 + s.dt).unwrap();
            (s.at(t + 0.01) - s.at(t)) / 0.01
        };
        // At an inner keyframe the speed is the walk's (0.1 a second).
        assert!((speed(2.0) - 0.1).abs() < 0.01, "{}", speed(2.0));
    }

    /// ffmpeg accepts the expression in a filter graph and pans.
    #[test]
    fn ffmpeg_runs_the_expression() {
        let Some(ffmpeg) = tools::find_binary("ffmpeg") else { return };
        let pts = [key(0, 0.2), key(1500, 0.8), key(2000, 0.75), key(3000, 0.5)];
        let out = tools::command(&ffmpeg)
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc=size=640x360:rate=10:duration=3"])
            .args(["-filter_complex", &format!("[0:v]crop=202:360:{}:0[v]", crop_x_expr(&pts)), "-map", "[v]", "-f", "null", "-"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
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
