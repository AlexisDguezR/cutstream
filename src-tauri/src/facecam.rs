//! Finding the facecam: faces in a few frames of the stream, and the box of
//! the camera around them, proposed to the user in the layout editor.
//!
//! 1. Faces: YuNet (OpenCV Zoo, MIT, 230 KB, built into the app) run by
//!    `tract` (pure Rust, nothing to install) on each frame scaled into its
//!    640×640 input. About 0.2 s a frame on a Mac.
//! 2. A facecam doesn't move: a face found at the same spot in several
//!    frames is the streamer, one seen once is likely the game's. Faces that
//!    keep their spot are grouped into cameras: two people side by side
//!    share one camera, faces far apart are separate cameras.
//! 3. The camera's box: the frames are averaged, so the gameplay blurs and
//!    the camera's straight edges (its border, or where the video meets the
//!    game) stay sharp, and each side is the strongest edge line near the
//!    faces, if it's sharp. A side with no sharp edge is guessed from the
//!    others and the usual 16:9 shape.

use serde::Serialize;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use crate::ctx::AppHandle;
use tract_onnx::prelude::*;

use crate::layout::Rect;
use crate::tools;

const MODEL: &[u8] = include_bytes!("../assets/face_detection_yunet_2023mar.onnx");
/// The model's fixed input size.
const SIZE: usize = 640;
/// Lowest face confidence kept.
const MIN_SCORE: f32 = 0.6;
/// At most this many frames are looked at.
pub const MAX_FRAMES: usize = 5;
/// A pixel step at least this big (0-255 gray) counts as an edge.
const EDGE_STEP: f32 = 18.0;
/// Share of a side's length that must be edge for it to count as the
/// camera's border.
const EDGE_COVER: f32 = 0.7;

/// A camera found in the frames.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Camera {
    /// The camera's box, in fractions of the frame.
    pub rect: Rect,
    /// The faces in it (their union), in fractions of the frame.
    pub faces: Rect,
    /// People in it.
    pub people: usize,
    /// Frames it was seen in.
    pub frames: usize,
}

/// What `find` saw: cameras, most likely first.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub cameras: Vec<Camera>,
    /// Frames looked at.
    pub frames: usize,
}

/// An RGB picture.
pub(crate) struct Image {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
}

/// A face, in pixels of its frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Face {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub score: f32,
}

impl Face {
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
}

/// Find the facecam in the job's frames at `times` (ms).
pub fn find(app: &AppHandle, id: &str, times: &[u64]) -> Result<Found, String> {
    let ffmpeg = tools::find_binary("ffmpeg").ok_or_else(|| tools::missing("ffmpeg"))?;
    let mut images = Vec::new();
    let mut last_error = None;
    for &at in times.iter().take(MAX_FRAMES) {
        match crate::render::frame(app, id, at).and_then(|path| read_image(&ffmpeg, Path::new(&path))) {
            Ok(img) => images.push(img),
            Err(e) => {
                log::warn!("facecam: no frame at {at} ms: {e}");
                last_error = Some(e);
            }
        }
    }
    if images.is_empty() {
        return Err(last_error.unwrap_or_else(|| tr!("No frames to look at.", "No hay cuadros que revisar.")));
    }
    let found = find_in(&images)?;
    log::info!("facecam: {} camera(s) in {} frame(s): {:?}", found.cameras.len(), found.frames, found.cameras);
    Ok(found)
}

fn find_in(images: &[Image]) -> Result<Found, String> {
    let model = model()?;
    let mut faces = Vec::new();
    for img in images {
        faces.push(detect(&model, img).map_err(|e| tr!("Couldn't look for faces: {e}", "No se pudieron buscar caras: {e}"))?);
    }
    // Everything in the first frame's pixels (frames of a job share a size).
    let (w, h) = (images[0].w, images[0].h);
    let faces: Vec<Vec<Face>> = images
        .iter()
        .zip(faces)
        .map(|(img, fs)| {
            let (sx, sy) = (w as f32 / img.w as f32, h as f32 / img.h as f32);
            fs.into_iter().map(|f| Face { x: f.x * sx, y: f.y * sy, w: f.w * sx, h: f.h * sy, ..f }).collect()
        })
        .collect();
    let gray = average_gray(images, w, h);
    let tracks = steady_faces(&faces);
    let mut cameras: Vec<Camera> = group(&tracks)
        .into_iter()
        .map(|members| {
            let faces: Vec<Face> = members.iter().map(|t| t.mean()).collect();
            let union = union(&faces);
            let b = camera_box(&gray, w, h, &faces);
            let frac = |x: f32, y: f32, bw: f32, bh: f32| Rect {
                x: (x / w as f32) as f64,
                y: (y / h as f32) as f64,
                w: (bw / w as f32) as f64,
                h: (bh / h as f32) as f64,
            };
            Camera {
                rect: frac(b.x, b.y, b.w, b.h),
                faces: frac(union.x, union.y, union.w, union.h),
                people: members.len(),
                frames: members.iter().map(|t| t.faces.len()).max().unwrap_or(0),
            }
        })
        .collect();
    cameras.sort_by(|a, b| b.frames.cmp(&a.frames).then((b.rect.w * b.rect.h).total_cmp(&(a.rect.w * a.rect.h))));
    Ok(Found { cameras, frames: images.len() })
}

pub(crate) type Model = TypedRunnableModel<TypedModel>;

/// The detector, loaded once.
pub(crate) fn model() -> Result<Arc<Model>, String> {
    static MODEL_PLAN: OnceLock<Result<Arc<Model>, String>> = OnceLock::new();
    MODEL_PLAN
        .get_or_init(|| {
            tract_onnx::onnx()
                .model_for_read(&mut std::io::Cursor::new(MODEL))
                .and_then(|m| m.with_input_fact(0, f32::fact([1, 3, SIZE, SIZE]).into()))
                .and_then(|m| m.into_optimized())
                .and_then(|m| m.into_runnable())
                .map(Arc::new)
                .map_err(|e| {
                    log::error!("facecam: could not load the face model: {e:?}");
                    tr!("Couldn't load the face detector: {e}", "No se pudo cargar el detector de caras: {e}")
                })
        })
        .clone()
}

/// Decode a picture into RGB with ffmpeg (as PPM, which says its size).
fn read_image(ffmpeg: &Path, path: &Path) -> Result<Image, String> {
    let out = tools::command(ffmpeg)
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "image2pipe", "-vcodec", "ppm", "-"])
        .output()
        .map_err(|e| tr!("Could not start FFmpeg: {e}", "No se pudo iniciar FFmpeg: {e}"))?;
    parse_ppm(&out.stdout).ok_or_else(|| {
        let msg = String::from_utf8_lossy(&out.stderr);
        tr!("Could not read the frame: {}", "No se pudo leer el cuadro: {}", msg.lines().last().unwrap_or("unknown error"))
    })
}

/// A binary PPM (P6, 8-bit).
pub(crate) fn parse_ppm(data: &[u8]) -> Option<Image> {
    // Header: "P6", width, height, maxval, each after whitespace, then one
    // whitespace byte before the pixels.
    let mut fields = Vec::new();
    let mut i = 0;
    while fields.len() < 4 {
        while data.get(i)?.is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while !data.get(i)?.is_ascii_whitespace() {
            i += 1;
        }
        fields.push(std::str::from_utf8(&data[start..i]).ok()?);
    }
    let (w, h): (usize, usize) = (fields[1].parse().ok()?, fields[2].parse().ok()?);
    if fields[0] != "P6" || fields[3] != "255" || w == 0 || h == 0 {
        return None;
    }
    let rgb = data.get(i + 1..i + 1 + w * h * 3)?.to_vec();
    Some(Image { w, h, rgb })
}

/// Faces in a picture, in its pixels.
pub(crate) fn detect(model: &Model, img: &Image) -> TractResult<Vec<Face>> {
    // Scaled to fit the square, top-left, the rest black.
    let scale = SIZE as f32 / img.w.max(img.h) as f32;
    let (sw, sh) = ((img.w as f32 * scale) as usize, (img.h as f32 * scale) as usize);
    let input: Tensor = tract_ndarray::Array4::from_shape_fn((1, 3, SIZE, SIZE), |(_, c, y, x)| {
        if x >= sw || y >= sh {
            return 0.0;
        }
        // The model wants BGR, 0-255.
        sample(img, (x as f32 + 0.5) / scale - 0.5, (y as f32 + 0.5) / scale - 0.5, 2 - c)
    })
    .into();
    let out = model.run(tvec!(input.into()))?;
    let mut faces = Vec::new();
    // Outputs: cls, obj, bbox and landmarks, each at strides 8, 16 and 32.
    for (k, stride) in [8usize, 16, 32].into_iter().enumerate() {
        let cls = out[k].as_slice::<f32>()?;
        let obj = out[3 + k].as_slice::<f32>()?;
        let bbox = out[6 + k].as_slice::<f32>()?;
        let cols = SIZE / stride;
        for (i, (c, o)) in cls.iter().zip(obj).enumerate() {
            let score = (c.clamp(0.0, 1.0) * o.clamp(0.0, 1.0)).sqrt();
            if score < MIN_SCORE {
                continue;
            }
            let Some(b) = bbox.get(i * 4..i * 4 + 4) else { break };
            let s = stride as f32;
            let cx = ((i % cols) as f32 + b[0]) * s;
            let cy = ((i / cols) as f32 + b[1]) * s;
            let (w, h) = (b[2].exp() * s, b[3].exp() * s);
            faces.push(Face { x: (cx - w / 2.0) / scale, y: (cy - h / 2.0) / scale, w: w / scale, h: h / scale, score });
        }
    }
    Ok(nms(faces))
}

/// A channel of `img` at a point, bilinear.
fn sample(img: &Image, x: f32, y: f32, c: usize) -> f32 {
    let x = x.clamp(0.0, (img.w - 1) as f32);
    let y = y.clamp(0.0, (img.h - 1) as f32);
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(img.w - 1), (y0 + 1).min(img.h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let p = |x: usize, y: usize| img.rgb[(y * img.w + x) * 3 + c] as f32;
    let top = p(x0, y0) * (1.0 - fx) + p(x1, y0) * fx;
    let bottom = p(x0, y1) * (1.0 - fx) + p(x1, y1) * fx;
    top * (1.0 - fy) + bottom * fy
}

/// The best of overlapping detections of the same face.
fn nms(mut faces: Vec<Face>) -> Vec<Face> {
    faces.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Face> = Vec::new();
    for f in faces {
        if kept.iter().all(|k| iou(k, &f) < 0.3) {
            kept.push(f);
        }
    }
    kept
}

fn iou(a: &Face, b: &Face) -> f32 {
    let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    if w <= 0.0 || h <= 0.0 {
        return 0.0;
    }
    let inter = w * h;
    inter / (a.w * a.h + b.w * b.h - inter)
}

/// One face seen at the same spot across frames.
#[derive(Debug)]
struct Track {
    faces: Vec<Face>,
}

impl Track {
    fn mean(&self) -> Face {
        let n = self.faces.len() as f32;
        let sum = |f: fn(&Face) -> f32| self.faces.iter().map(f).sum::<f32>() / n;
        Face { x: sum(|f| f.x), y: sum(|f| f.y), w: sum(|f| f.w), h: sum(|f| f.h), score: sum(|f| f.score) }
    }

    fn matches(&self, f: &Face) -> bool {
        let m = self.mean();
        (f.cx() - m.cx()).abs() < m.w * 0.5 && (f.cy() - m.cy()).abs() < m.h * 0.5 && (0.6..1.6).contains(&(f.w / m.w))
    }
}

/// Faces that keep their spot: in at least two frames when there are three
/// or more (a face seen once is likely the game's).
fn steady_faces(frames: &[Vec<Face>]) -> Vec<Track> {
    let mut tracks: Vec<Track> = Vec::new();
    for faces in frames {
        let mut used = vec![false; tracks.len()];
        for f in faces {
            match (0..used.len()).find(|&i| !used[i] && tracks[i].matches(f)) {
                Some(i) => {
                    tracks[i].faces.push(*f);
                    used[i] = true;
                }
                None => tracks.push(Track { faces: vec![*f] }),
            }
        }
    }
    let need = if frames.len() >= 3 { 2 } else { 1 };
    tracks.retain(|t| t.faces.len() >= need);
    tracks
}

/// Tracks that share a camera: faces side by side, close together.
fn group(tracks: &[Track]) -> Vec<Vec<&Track>> {
    let faces: Vec<Face> = tracks.iter().map(Track::mean).collect();
    let near = |a: &Face, b: &Face| {
        let size = (a.w + b.w) / 2.0;
        let gap = (a.x.max(b.x) - (a.x + a.w).min(b.x + b.w)).max(0.0);
        gap < size * 2.5 && (a.cy() - b.cy()).abs() < (a.h + b.h) / 2.0 * 1.5
    };
    // Union-find over "near".
    let mut root: Vec<usize> = (0..faces.len()).collect();
    fn find(root: &mut [usize], i: usize) -> usize {
        if root[i] != i {
            root[i] = find(root, root[i]);
        }
        root[i]
    }
    for i in 0..faces.len() {
        for j in i + 1..faces.len() {
            if near(&faces[i], &faces[j]) {
                let (a, b) = (find(&mut root, i), find(&mut root, j));
                root[a] = b;
            }
        }
    }
    let mut groups: Vec<(usize, Vec<&Track>)> = Vec::new();
    for (i, t) in tracks.iter().enumerate() {
        let r = find(&mut root, i);
        match groups.iter_mut().find(|(k, _)| *k == r) {
            Some((_, g)) => g.push(t),
            None => groups.push((r, vec![t])),
        }
    }
    groups.into_iter().map(|(_, g)| g).collect()
}

fn union(faces: &[Face]) -> Face {
    let x = faces.iter().map(|f| f.x).fold(f32::MAX, f32::min);
    let y = faces.iter().map(|f| f.y).fold(f32::MAX, f32::min);
    let r = faces.iter().map(|f| f.x + f.w).fold(f32::MIN, f32::max);
    let b = faces.iter().map(|f| f.y + f.h).fold(f32::MIN, f32::max);
    Face { x, y, w: r - x, h: b - y, score: 1.0 }
}

/// The frames' average, in gray (frames of another size are left out).
fn average_gray(images: &[Image], w: usize, h: usize) -> Vec<f32> {
    let same: Vec<&Image> = images.iter().filter(|i| i.w == w && i.h == h).collect();
    let mut out = vec![0.0f32; w * h];
    for img in &same {
        for (o, p) in out.iter_mut().zip(img.rgb.chunks_exact(3)) {
            *o += 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
        }
    }
    let n = same.len().max(1) as f32;
    out.iter_mut().for_each(|o| *o /= n);
    out
}

/// The camera's box around `faces`, in pixels.
fn camera_box(gray: &[f32], w: usize, h: usize, faces: &[Face]) -> Face {
    let u = union(faces);
    let fw = faces.iter().map(|f| f.w).sum::<f32>() / faces.len() as f32;
    let fh = faces.iter().map(|f| f.h).sum::<f32>() / faces.len() as f32;
    let (wf, hf) = (w as f32, h as f32);
    let rows = (clampi(u.y - fh * 0.5, h), clampi(u.y + u.h + fh * 0.5, h));
    let cols = (clampi(u.x - fw * 0.5, w), clampi(u.x + u.w + fw * 0.5, w));
    // The strongest edge line in a range of columns (vertical lines) or rows.
    let column = |from: f32, to: f32| strongest(from, to, w, |x| cover(rows, |y| step(gray, w, x, y, true)));
    let row = |from: f32, to: f32| strongest(from, to, h, |y| cover(cols, |x| step(gray, w, x, y, false)));
    let left = column(u.x - fw * 0.4, u.x - fw * 5.0);
    let right = column(u.x + u.w + fw * 0.4, u.x + u.w + fw * 5.0);
    let top = row(u.y - fh * 0.3, u.y - fh * 3.0);
    let bottom = row(u.y + u.h + fh * 0.3, u.y + u.h + fh * 4.0);

    // Sides without an edge: mirrored across the faces, or the usual size:
    // 16:9, the faces in the middle, a little smaller than a typical
    // facecam (on real streams, about 5.4 faces wide), since trimming some
    // of the room looks better than a strip of gameplay. Cameras without a
    // sharp border mostly land here: inside the camera, a desk lamp or
    // shoulders make stronger lines than its faint edge against the game.
    let cx = u.cx();
    let (l, r) = match (left, right) {
        (Some(l), Some(r)) => (l, r),
        (Some(l), None) => (l, cx + (cx - l)),
        (None, Some(r)) => (cx - (r - cx), r),
        (None, None) => (cx - (u.w / 2.0 + fw * 1.8), cx + (u.w / 2.0 + fw * 1.8)),
    };
    let bw = r - l;
    let (t, b) = match (top, bottom) {
        (Some(t), Some(b)) => (t, b),
        (Some(t), None) => (t, t + bw * 9.0 / 16.0),
        (None, Some(b)) => (b - bw * 9.0 / 16.0, b),
        (None, None) => {
            let bh = bw * 9.0 / 16.0;
            let t = u.cy() - bh * 0.5;
            (t, t + bh)
        }
    };
    let (l, r, t, b) = (l.max(0.0), r.min(wf), t.max(0.0), b.min(hf));
    let aspect = (r - l) / (b - t).max(1.0);
    let holds_faces = l <= u.x && r >= u.x + u.w && t <= u.y && b >= u.y + u.h;
    if holds_faces && (0.6..=3.0).contains(&aspect) {
        return Face { x: l, y: t, w: r - l, h: b - t, score: 1.0 };
    }
    // Edges that don't make a sensible box: the usual size.
    let bw = u.w + fw * 3.6;
    let bh = (bw * 9.0 / 16.0).max(u.h + fh);
    let (l, t) = ((cx - bw / 2.0).clamp(0.0, (wf - bw).max(0.0)), (u.cy() - bh * 0.5).clamp(0.0, (hf - bh).max(0.0)));
    Face { x: l, y: t, w: bw.min(wf), h: bh.min(hf), score: 1.0 }
}

fn clampi(v: f32, max: usize) -> usize {
    (v.max(0.0) as usize).min(max)
}

/// Gray step into pixel (x, y) from its left (`across`) or from above.
fn step(gray: &[f32], w: usize, x: usize, y: usize, across: bool) -> f32 {
    let here = gray[y * w + x];
    let before = if across { gray[y * w + x - 1] } else { gray[(y - 1) * w + x] };
    (here - before).abs()
}

/// Share of `range` where `step` is an edge.
fn cover(range: (usize, usize), step: impl Fn(usize) -> f32) -> f32 {
    let (from, to) = range;
    if to <= from {
        return 0.0;
    }
    (from..to).filter(|&i| step(i) > EDGE_STEP).count() as f32 / (to - from) as f32
}

/// The line between `from` and `to` (either order) where `cover` is
/// highest, if it's high enough to be the camera's edge.
fn strongest(from: f32, to: f32, len: usize, cover: impl Fn(usize) -> f32) -> Option<f32> {
    let (a, b) = (clampi(from.min(to), len).max(1), clampi(from.max(to), len));
    (a..b)
        .map(|i| (i, cover(i)))
        .filter(|&(_, c)| c >= EDGE_COVER)
        .max_by(|x, y| x.1.total_cmp(&y.1))
        .map(|(i, _)| i as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(x: f32, y: f32, w: f32) -> Face {
        Face { x, y, w, h: w * 1.25, score: 0.9 }
    }

    /// A 1280×720 gray picture of noise-free "gameplay" (value 60) with a
    /// camera box (value 140) drawn at `cam`.
    fn picture(cam: (usize, usize, usize, usize)) -> Vec<f32> {
        let (w, h) = (1280, 720);
        let (cx, cy, cw, ch) = cam;
        (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                if (cx..cx + cw).contains(&x) && (cy..cy + ch).contains(&y) { 140.0 } else { 60.0 }
            })
            .collect()
    }

    #[test]
    fn reads_ppm() {
        let mut data = b"P6\n2 1\n255\n".to_vec();
        data.extend([1, 2, 3, 4, 5, 6]);
        let img = parse_ppm(&data).unwrap();
        assert_eq!((img.w, img.h, img.rgb), (2, 1, vec![1, 2, 3, 4, 5, 6]));
        assert!(parse_ppm(b"P6\n2 1\n255\n\x01").is_none());
        assert!(parse_ppm(b"P5\n1 1\n255\n\x01").is_none());
    }

    #[test]
    fn keeps_faces_that_stay_put() {
        let cam = face(1100.0, 75.0, 50.0);
        let frames = vec![
            vec![cam, face(400.0, 300.0, 60.0)],
            vec![face(1102.0, 77.0, 52.0)],
            vec![face(700.0, 200.0, 60.0), face(1098.0, 74.0, 49.0)],
        ];
        let tracks = steady_faces(&frames);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].faces.len(), 3);
        // With one or two frames, a single sighting is enough.
        assert_eq!(steady_faces(&frames[..1]).len(), 2);
    }

    #[test]
    fn people_side_by_side_share_a_camera_and_far_apart_dont() {
        let t = |f: Face| Track { faces: vec![f, f] };
        let tracks = vec![t(face(1000.0, 80.0, 50.0)), t(face(1120.0, 85.0, 48.0)), t(face(100.0, 500.0, 50.0))];
        let groups = group(&tracks);
        let mut sizes: Vec<usize> = groups.iter().map(|g| g.len()).collect();
        sizes.sort();
        assert_eq!(sizes, [1, 2]);
    }

    #[test]
    fn finds_the_cameras_edges() {
        let gray = picture((982, 27, 268, 151));
        let b = camera_box(&gray, 1280, 720, &[face(1100.0, 75.0, 50.0)]);
        assert_eq!((b.x, b.y, b.x + b.w, b.y + b.h), (982.0, 27.0, 1250.0, 178.0));
    }

    #[test]
    fn a_camera_at_the_frames_edge_without_a_border_gets_the_usual_shape() {
        // Same color as the gameplay: no edges to find anywhere.
        let gray = vec![60.0; 1280 * 720];
        let b = camera_box(&gray, 1280, 720, &[face(1200.0, 20.0, 50.0)]);
        assert!(b.x + b.w <= 1280.0 && b.y >= 0.0, "{b:?}");
        assert!(b.x <= 1200.0 && b.x + b.w >= 1250.0 && b.y <= 20.0 && b.y + b.h >= 82.5, "{b:?}");
        let aspect = b.w / b.h;
        assert!((1.2..2.0).contains(&aspect), "{aspect}");
    }

    #[test]
    fn two_people_get_one_box_around_both() {
        let gray = picture((800, 400, 460, 300));
        let b = camera_box(&gray, 1280, 720, &[face(900.0, 480.0, 60.0), face(1100.0, 490.0, 60.0)]);
        assert_eq!((b.x, b.y, b.x + b.w, b.y + b.h), (800.0, 400.0, 1260.0, 700.0));
    }

    #[test]
    fn the_built_in_model_loads() {
        model().unwrap();
    }

    /// Runs on the frames saved in a real job (light: about 0.2 s a frame):
    /// `JOB_DIR=<job folder> cargo test live_facecam -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_facecam() {
        let dir = std::path::PathBuf::from(std::env::var("JOB_DIR").unwrap()).join("frames");
        let ffmpeg = tools::find_binary("ffmpeg").unwrap();
        let mut paths: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "jpg")).collect();
        paths.sort();
        let images: Vec<Image> = paths.iter().take(MAX_FRAMES).map(|p| read_image(&ffmpeg, p).unwrap()).collect();
        for (p, img) in paths.iter().zip(&images) {
            println!("{}: {:?}", p.display(), detect(&model().unwrap(), img).unwrap());
        }
        let started = std::time::Instant::now();
        let found = find_in(&images).unwrap();
        println!("{:.2} s: {found:#?}", started.elapsed().as_secs_f64());
    }
}

