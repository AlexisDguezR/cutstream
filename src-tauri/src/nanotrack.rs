//! Optional AI object tracker powered by NanoTrack v2 ONNX via `tract-onnx`.
//!
//! Runs completely offline after a one-time ~1.7 MB model download into
//! `<app_data>/models/`. Produces the same center-X keyframes as the built-in
//! fast pixel tracker, while handling scale changes, rotation, and fast motion
//! much more reliably.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use tract_onnx::prelude::*;

type Model = TypedRunnableModel<TypedModel>;

const EXEMPLAR_SIZE: usize = 127;
const INSTANCE_SIZE: usize = 255;
const STRIDE: f32 = 16.0;
const CONTEXT_AMOUNT: f32 = 0.5;
// Tuned for 8 fps (125 ms/frame): balanced Hann penalty for fast motion without border drift.
const WINDOW_INFLUENCE: f32 = 0.35;
const PENALTY_K: f32 = 0.138;
const LR: f32 = 0.348;

pub struct RgbFrame<'a> {
    pub at_ms: u64,
    pub w: u32,
    pub h: u32,
    pub rgb: &'a [u8],
}

#[derive(Clone)]
struct Models {
    backbone_z: Arc<Model>,
    backbone_x: Arc<Model>,
    head: Arc<Model>,
    score_size: usize,
}

static NANOTRACK_MODELS: OnceLock<Result<Models, String>> = OnceLock::new();

fn load_models(backbone_path: &Path, head_path: &Path) -> Result<Models, String> {
    NANOTRACK_MODELS
        .get_or_init(|| {
            let backbone_z_model = tract_onnx::onnx()
                .model_for_path(backbone_path)
                .and_then(|m| {
                    m.with_input_fact(0, f32::fact([1, 3, EXEMPLAR_SIZE, EXEMPLAR_SIZE]).into())
                })
                .and_then(|m| m.into_optimized())
                .map_err(|e| format!("nanotrack backbone_z: {e}"))?;

            let z_shape = backbone_z_model
                .output_fact(0)
                .map_err(|e| format!("nanotrack z_shape: {e}"))?
                .shape
                .as_concrete()
                .ok_or_else(|| "nanotrack z_shape not concrete".to_string())?
                .to_vec();

            let backbone_z = backbone_z_model
                .into_runnable()
                .map(Arc::new)
                .map_err(|e| format!("nanotrack backbone_z runnable: {e}"))?;

            let backbone_x_model = tract_onnx::onnx()
                .model_for_path(backbone_path)
                .and_then(|m| {
                    m.with_input_fact(0, f32::fact([1, 3, INSTANCE_SIZE, INSTANCE_SIZE]).into())
                })
                .and_then(|m| m.into_optimized())
                .map_err(|e| format!("nanotrack backbone_x: {e}"))?;

            let x_shape = backbone_x_model
                .output_fact(0)
                .map_err(|e| format!("nanotrack x_shape: {e}"))?
                .shape
                .as_concrete()
                .ok_or_else(|| "nanotrack x_shape not concrete".to_string())?
                .to_vec();

            let backbone_x = backbone_x_model
                .into_runnable()
                .map(Arc::new)
                .map_err(|e| format!("nanotrack backbone_x runnable: {e}"))?;

            let head_model = tract_onnx::onnx()
                .model_for_path(head_path)
                .and_then(|m| m.with_input_fact(0, f32::fact(&z_shape).into()))
                .and_then(|m| m.with_input_fact(1, f32::fact(&x_shape).into()))
                .and_then(|m| m.into_optimized())
                .map_err(|e| format!("nanotrack head: {e}"))?;

            let cls_shape = head_model
                .output_fact(0)
                .map_err(|e| format!("nanotrack cls_shape: {e}"))?
                .shape
                .as_concrete()
                .ok_or_else(|| "nanotrack cls_shape not concrete".to_string())?
                .to_vec();
            let score_size = *cls_shape.last().unwrap_or(&16);

            let head = head_model
                .into_runnable()
                .map(Arc::new)
                .map_err(|e| format!("nanotrack head runnable: {e}"))?;

            log::info!(
                "nanotrack: loaded ONNX models (z={z_shape:?}, x={x_shape:?}, cls={cls_shape:?})"
            );
            Ok(Models {
                backbone_z,
                backbone_x,
                head,
                score_size,
            })
        })
        .clone()
}

struct Instance {
    models: Models,
    zf: TValue,
    cx: f32,
    cy: f32,
    bw: f32,
    bh: f32,
    avg_bgr: [f32; 3],
    window: Vec<f32>,
    points: Vec<(f32, f32)>,
}

impl Instance {
    fn init(models: Models, frame: &RgbFrame<'_>, x: f32, y: f32, w: f32, h: f32) -> Result<Self, String> {
        let cx = x + (w - 1.0) * 0.5;
        let cy = y + (h - 1.0) * 0.5;
        let avg_bgr = frame_avg_bgr(frame);

        let w_z = w + CONTEXT_AMOUNT * (w + h);
        let h_z = h + CONTEXT_AMOUNT * (w + h);
        let s_z = (w_z * h_z).sqrt().round().max(1.0);

        let z_crop = get_subwindow(frame, cx, cy, s_z, EXEMPLAR_SIZE, avg_bgr);
        let z_out = models
            .backbone_z
            .run(tvec!(z_crop.into()))
            .map_err(|e| format!("nanotrack backbone_z run: {e}"))?;
        let zf = z_out.into_iter().next().ok_or("nanotrack: empty z output")?;

        let n = models.score_size;
        let hann = hanning_1d(n);
        let mut window = Vec::with_capacity(n * n);
        for &hy in &hann {
            for &hx in &hann {
                window.push(hy * hx);
            }
        }

        let ori = -((n / 2) as f32) * STRIDE;
        let mut points = Vec::with_capacity(n * n);
        for dy in 0..n {
            let py = ori + STRIDE * dy as f32;
            for dx in 0..n {
                let px = ori + STRIDE * dx as f32;
                points.push((px, py));
            }
        }

        Ok(Self {
            models,
            zf,
            cx,
            cy,
            bw: w.max(8.0),
            bh: h.max(8.0),
            avg_bgr,
            window,
            points,
        })
    }

    fn track(&mut self, frame: &RgbFrame<'_>) -> Result<(f32, f32), String> {
        let w_z = self.bw + CONTEXT_AMOUNT * (self.bw + self.bh);
        let h_z = self.bh + CONTEXT_AMOUNT * (self.bw + self.bh);
        let s_z = (w_z * h_z).sqrt().max(1.0);
        let scale_z = EXEMPLAR_SIZE as f32 / s_z;
        let s_x = (s_z * (INSTANCE_SIZE as f32 / EXEMPLAR_SIZE as f32)).round().max(1.0);

        let x_crop = get_subwindow(frame, self.cx, self.cy, s_x, INSTANCE_SIZE, self.avg_bgr);
        let x_out = self
            .models
            .backbone_x
            .run(tvec!(x_crop.into()))
            .map_err(|e| format!("nanotrack backbone_x run: {e}"))?;
        let xf = x_out.into_iter().next().ok_or("nanotrack: empty x output")?;

        let head_out = self
            .models
            .head
            .run(tvec!(self.zf.clone(), xf))
            .map_err(|e| format!("nanotrack head run: {e}"))?;
        if head_out.len() < 2 {
            return Err("nanotrack: expected 2 head outputs".into());
        }

        let cls_view = head_out[0]
            .to_array_view::<f32>()
            .map_err(|e| format!("nanotrack cls view: {e}"))?;
        let loc_view = head_out[1]
            .to_array_view::<f32>()
            .map_err(|e| format!("nanotrack loc view: {e}"))?;

        let n = self.models.score_size;
        let cells = n * n;
        let cls_channels = cls_view.shape().get(1).copied().unwrap_or(2);
        let cls_slice = cls_view.as_slice().ok_or("nanotrack: non-contiguous cls")?;
        let loc_slice = loc_view.as_slice().ok_or("nanotrack: non-contiguous loc")?;

        let mut scores = Vec::with_capacity(cells);
        if cls_channels == 1 {
            for i in 0..cells {
                scores.push(1.0 / (1.0 + (-cls_slice[i]).exp()));
            }
        } else {
            for i in 0..cells {
                let a = cls_slice[i];
                let b = cls_slice[cells + i];
                let m = a.max(b);
                let ea = (a - m).exp();
                let eb = (b - m).exp();
                scores.push(eb / (ea + eb));
            }
        }

        let target_sz = sz(self.bw * scale_z, self.bh * scale_z).max(1e-6);
        let target_ar = (self.bw / self.bh.max(1e-6)).max(1e-6);

        let mut best_idx = 0usize;
        let mut best_pscore = f32::NEG_INFINITY;
        let mut best_box = (0.0f32, 0.0f32, self.bw, self.bh);
        let mut best_penalty = 1.0f32;

        for i in 0..cells {
            let (px, py) = self.points[i];
            let x1 = px - loc_slice[i];
            let y1 = py - loc_slice[cells + i];
            let x2 = px + loc_slice[2 * cells + i];
            let y2 = py + loc_slice[3 * cells + i];

            let bcx = (x1 + x2) * 0.5;
            let bcy = (y1 + y2) * 0.5;
            let bw = (x2 - x1).max(1.0);
            let bh = (y2 - y1).max(1.0);

            let s_c = change(sz(bw, bh) / target_sz);
            let r_c = change(target_ar / (bw / bh));
            let penalty = (-(r_c * s_c - 1.0) * PENALTY_K).exp();
            let pscore =
                penalty * scores[i] * (1.0 - WINDOW_INFLUENCE) + self.window[i] * WINDOW_INFLUENCE;

            if pscore > best_pscore {
                best_pscore = pscore;
                best_idx = i;
                best_box = (bcx / scale_z, bcy / scale_z, bw / scale_z, bh / scale_z);
                best_penalty = penalty;
            }
        }

        let best_score = scores[best_idx];
        // If confidence drops (e.g. fast dash or brief occlusion), try a wide
        // re-detection scan across the frame; otherwise hold position so we
        // don't lock onto dark background walls.
        if best_score < 0.32 {
            if let Some((rx, ry)) = self.try_relocate(frame, s_z)? {
                self.cx = rx.clamp(0.0, frame.w as f32);
                self.cy = ry.clamp(0.0, frame.h as f32);
            }
            return Ok((self.cx / frame.w as f32, best_score));
        }
        let lr = (best_penalty * best_score * LR).clamp(0.0, 1.0);

        let new_cx = (best_box.0 + self.cx).clamp(0.0, frame.w as f32);
        let new_cy = (best_box.1 + self.cy).clamp(0.0, frame.h as f32);
        let new_bw = (self.bw * (1.0 - lr) + best_box.2 * lr).clamp(10.0, frame.w as f32);
        let new_bh = (self.bh * (1.0 - lr) + best_box.3 * lr).clamp(10.0, frame.h as f32);

        self.cx = new_cx;
        self.cy = new_cy;
        self.bw = new_bw;
        self.bh = new_bh;

        Ok((self.cx / frame.w as f32, best_score))
    }

    /// Scans across the frame when local tracking loses confidence, returning
    /// `(cx, cy)` if the target is re-acquired with high confidence.
    fn try_relocate(&self, frame: &RgbFrame<'_>, s_z: f32) -> Result<Option<(f32, f32)>, String> {
        let fw = frame.w as f32;
        let fh = frame.h as f32;
        let s_x = (s_z * (INSTANCE_SIZE as f32 / EXEMPLAR_SIZE as f32)).round().max(1.0);
        let scale_z = EXEMPLAR_SIZE as f32 / s_z;
        let n = self.models.score_size;
        let cells = n * n;

        let xs = [fw * 0.2, fw * 0.4, fw * 0.6, fw * 0.8];
        let mut ys = vec![self.cy.clamp(fh * 0.15, fh * 0.85)];
        if (ys[0] - fh * 0.5).abs() > fh * 0.15 {
            ys.push(fh * 0.5);
        }

        let mut best_score = 0.62f32;
        let mut found: Option<(f32, f32)> = None;

        for &cy in &ys {
            for &cx in &xs {
                let x_crop = get_subwindow(frame, cx, cy, s_x, INSTANCE_SIZE, self.avg_bgr);
                let x_out = self
                    .models
                    .backbone_x
                    .run(tvec!(x_crop.into()))
                    .map_err(|e| format!("nanotrack relocate backbone_x: {e}"))?;
                let xf = x_out.into_iter().next().ok_or("nanotrack: empty x output")?;
                let head_out = self
                    .models
                    .head
                    .run(tvec!(self.zf.clone(), xf))
                    .map_err(|e| format!("nanotrack relocate head: {e}"))?;
                if head_out.len() < 2 {
                    continue;
                }
                let cls_view = head_out[0].to_array_view::<f32>().map_err(|e| format!("{e}"))?;
                let loc_view = head_out[1].to_array_view::<f32>().map_err(|e| format!("{e}"))?;
                let cls_channels = cls_view.shape().get(1).copied().unwrap_or(2);
                let Some(cls_slice) = cls_view.as_slice() else { continue };
                let Some(loc_slice) = loc_view.as_slice() else { continue };

                for i in 0..cells {
                    let s = if cls_channels == 1 {
                        1.0 / (1.0 + (-cls_slice[i]).exp())
                    } else {
                        let a = cls_slice[i];
                        let b = cls_slice[cells + i];
                        let m = a.max(b);
                        let ea = (a - m).exp();
                        let eb = (b - m).exp();
                        eb / (ea + eb)
                    };
                    if s > best_score {
                        best_score = s;
                        let (px, py) = self.points[i];
                        let dx = ((px - loc_slice[i]) + (px + loc_slice[2 * cells + i])) * 0.5;
                        let dy = ((py - loc_slice[cells + i]) + (py + loc_slice[3 * cells + i])) * 0.5;
                        found = Some((cx + dx / scale_z, cy + dy / scale_z));
                    }
                }
            }
        }

        Ok(found)
    }
}

/// Run NanoTrack bidirectionally from `ref_idx`, returning `(at_ms, x_frac)`
/// for every frame in chronological order.
pub fn track_frames(
    backbone_path: &Path,
    head_path: &Path,
    frames: &[RgbFrame<'_>],
    ref_idx: usize,
    target_x_frac: f64,
    target_y_frac: f64,
    target_w_frac: f64,
    target_h_frac: f64,
    mut on_step: impl FnMut(usize, usize, u64, f64),
) -> Result<Vec<(u64, f64)>, String> {
    if frames.is_empty() {
        return Ok(Vec::new());
    }
    let models = load_models(backbone_path, head_path)?;
    let rf = &frames[ref_idx];
    let bx = (target_x_frac * rf.w as f64) as f32;
    let by = (target_y_frac * rf.h as f64) as f32;
    let bw = (target_w_frac * rf.w as f64) as f32;
    let bh = (target_h_frac * rf.h as f64) as f32;

    let mut xs = vec![(rf.cx_frac(bx, bw)) as f64; frames.len()];
    let mut done = 1usize;
    let total = frames.len();
    on_step(done, total, rf.at_ms, xs[ref_idx]);

    // Forward from ref_idx + 1 .. len
    if ref_idx + 1 < frames.len() {
        let mut tracker = Instance::init(models.clone(), rf, bx, by, bw, bh)?;
        for i in (ref_idx + 1)..frames.len() {
            let (cx_frac, _score) = tracker.track(&frames[i])?;
            xs[i] = (cx_frac as f64).clamp(0.0, 1.0);
            done += 1;
            on_step(done, total, frames[i].at_ms, xs[i]);
        }
    }

    // Backward from ref_idx - 1 ..= 0
    if ref_idx > 0 {
        let mut tracker = Instance::init(models, rf, bx, by, bw, bh)?;
        for i in (0..ref_idx).rev() {
            let (cx_frac, _score) = tracker.track(&frames[i])?;
            xs[i] = (cx_frac as f64).clamp(0.0, 1.0);
            done += 1;
            on_step(done, total, frames[i].at_ms, xs[i]);
        }
    }

    Ok(frames
        .iter()
        .enumerate()
        .map(|(i, f)| (f.at_ms, xs[i]))
        .collect())
}

impl RgbFrame<'_> {
    fn cx_frac(&self, bx: f32, bw: f32) -> f32 {
        ((bx + bw * 0.5) / self.w.max(1) as f32).clamp(0.0, 1.0)
    }
}

#[inline]
fn sz(w: f32, h: f32) -> f32 {
    let pad = (w + h) * 0.5;
    ((w + pad) * (h + pad)).sqrt()
}

#[inline]
fn change(r: f32) -> f32 {
    r.max(1.0 / r.max(1e-6))
}

fn hanning_1d(n: usize) -> Vec<f32> {
    if n <= 1 {
        return vec![1.0; n];
    }
    let denom = (n - 1) as f32;
    (0..n)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / denom).cos())
        .collect()
}

fn frame_avg_bgr(frame: &RgbFrame<'_>) -> [f32; 3] {
    let px_count = (frame.w as usize) * (frame.h as usize);
    if px_count == 0 || frame.rgb.len() < px_count * 3 {
        return [0.0, 0.0, 0.0];
    }
    let (mut sr, mut sg, mut sb) = (0u64, 0u64, 0u64);
    for chunk in frame.rgb.chunks_exact(3) {
        sr += chunk[0] as u64;
        sg += chunk[1] as u64;
        sb += chunk[2] as u64;
    }
    let n = px_count as f32;
    [sb as f32 / n, sg as f32 / n, sr as f32 / n]
}

/// Extracts a square patch of side `original_sz` centered at `(cx, cy)` and
/// resizes it to `(model_sz, model_sz)` in NCHW BGR float32 `[0..255]`, padding
/// out-of-bounds areas with `avg_bgr`.
fn get_subwindow(
    frame: &RgbFrame<'_>,
    cx: f32,
    cy: f32,
    original_sz: f32,
    model_sz: usize,
    avg_bgr: [f32; 3],
) -> Tensor {
    let fw = frame.w as i32;
    let fh = frame.h as i32;
    let plane = model_sz * model_sz;
    let mut data = vec![0.0f32; 3 * plane];

    for dy in 0..model_sz {
        let sy = cy + ((dy as f32 + 0.5) / model_sz as f32 - 0.5) * original_sz;
        let y_lo = sy.floor() as i32;
        let fy = sy - y_lo as f32;
        let y_hi = y_lo + 1;

        for dx in 0..model_sz {
            let sx = cx + ((dx as f32 + 0.5) / model_sz as f32 - 0.5) * original_sz;
            let x_lo = sx.floor() as i32;
            let fx = sx - x_lo as f32;
            let x_hi = x_lo + 1;

            let sample = |px: i32, py: i32| -> [f32; 3] {
                if px < 0 || py < 0 || px >= fw || py >= fh {
                    avg_bgr
                } else {
                    let off = ((py as usize) * (fw as usize) + (px as usize)) * 3;
                    [
                        frame.rgb[off + 2] as f32,
                        frame.rgb[off + 1] as f32,
                        frame.rgb[off] as f32,
                    ]
                }
            };

            let p00 = sample(x_lo, y_lo);
            let p10 = sample(x_hi, y_lo);
            let p01 = sample(x_lo, y_hi);
            let p11 = sample(x_hi, y_hi);

            let w00 = (1.0 - fx) * (1.0 - fy);
            let w10 = fx * (1.0 - fy);
            let w01 = (1.0 - fx) * fy;
            let w11 = fx * fy;

            let idx = dy * model_sz + dx;
            for ch in 0..3 {
                data[ch * plane + idx] =
                    p00[ch] * w00 + p10[ch] * w10 + p01[ch] * w01 + p11[ch] * w11;
            }
        }
    }

    Tensor::from_shape(&[1, 3, model_sz, model_sz], &data).expect("nanotrack tensor shape")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subwindow_pads_with_avg_and_preserves_bgr() {
        let mut rgb = vec![0u8; 4 * 4 * 3];
        // Pixel (1, 1) = pure red in RGB (255, 0, 0) -> BGR (0, 0, 255)
        let off = (4 + 1) * 3;
        rgb[off] = 255;
        let frame = RgbFrame { at_ms: 0, w: 4, h: 4, rgb: &rgb };
        let t = get_subwindow(&frame, 1.0, 1.0, 3.0, 3, [10.0, 20.0, 30.0]);
        let s = t.as_slice::<f32>().unwrap();
        assert_eq!(s.len(), 3 * 9);
        // Center pixel (1,1) in 3x3: B=0, G=0, R=255
        assert!((s[4] - 0.0).abs() < 1e-3);
        assert!((s[9 + 4] - 0.0).abs() < 1e-3);
        assert!((s[18 + 4] - 255.0).abs() < 1e-3);
    }

    #[test]
    fn tracks_synthetic_sprite_if_models_present() {
        let b = Path::new("/tmp/nanotrack_v3_backbone.onnx");
        let h = Path::new("/tmp/nanotrack_v3_head.onnx");
        if !b.is_file() || !h.is_file() {
            return;
        }
        let w = 320u32;
        let h_px = 180u32;
        let make_frame = |_at_ms: u64, cx: i32| -> Vec<u8> {
            let mut buf = vec![20u8; (w * h_px * 3) as usize];
            for y in 70..110 {
                for x in (cx - 16)..(cx + 16) {
                    if x >= 0 && x < w as i32 {
                        let off = ((y as u32 * w + x as u32) * 3) as usize;
                        buf[off] = 230;
                        buf[off + 1] = 60;
                        buf[off + 2] = 90;
                    }
                }
            }
            buf
        };
        let f0 = make_frame(0, 80);
        let f1 = make_frame(125, 120);
        let f2 = make_frame(250, 160);
        let frames = vec![
            RgbFrame { at_ms: 0, w, h: h_px, rgb: &f0 },
            RgbFrame { at_ms: 125, w, h: h_px, rgb: &f1 },
            RgbFrame { at_ms: 250, w, h: h_px, rgb: &f2 },
        ];
        let res = track_frames(
            b,
            h,
            &frames,
            0,
            64.0 / w as f64,
            70.0 / h_px as f64,
            32.0 / w as f64,
            40.0 / h_px as f64,
            |_, _, _, _| {},
        )
        .unwrap();
        assert_eq!(res.len(), 3);
        assert!(res[1].1 > res[0].1 + 0.05, "frame 0={} frame 1={}", res[0].1, res[1].1);
        assert!(res[2].1 > res[1].1 + 0.05, "frame 1={} frame 2={}", res[1].1, res[2].1);
    }
}
