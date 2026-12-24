//! Following a face: in a full-screen crop (`center`), the shot pans so the
//! person stays in it, like a camera operator would.
//!
//! 1. Faces: the facecam detector (`facecam.rs`) on the clip's frames,
//!    `FPS` a second.
//! 2. The person: the biggest face at first, then the face nearest to where
//!    they were (a face in the game doesn't steal the shot); looked for
//!    again after `LOST_MS` without them. Between sightings the shot holds.
//! 3. The shot: it moves only when the person leaves a dead zone around its
//!    middle, and eases toward them, so small moves don't shake it.
//! 4. Keyframes: the path reduced to the points it turns at, which the
//!    video eases between. These are what an editor shows; keyframes set by
//!    hand (`manual`) win over tracked ones near them
//!    (`tracker::merge_manual`), and the render pans with
//!    `tracker::crop_x_expr`, like a tracked character.

use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;
use crate::ctx::AppHandle;
#[cfg(feature = "gui")]
use crate::ctx::{Emitter, Manager};

use crate::facecam::{self, Image};
use crate::tasks::{self, StepError, Task, Tasks};
use crate::tools;
use crate::tracker;

/// Progress of `follow_job`: `{ jobId, percent }`.
pub const EVENT_PROGRESS: &str = "follow-progress";

/// Frames looked at per second of clip.
pub const FPS: f64 = 4.0;
/// Width of the frames the faces are looked for in.
const FRAME_W: u32 = 640;
/// After this long without the person, the biggest face is taken again.
const LOST_MS: u64 = 1500;
/// The person moved to another face if it's this far (share of the frame's
/// width) from where they were.
const SAME_PERSON: f64 = 0.12;
/// The shot doesn't move while the person is within this share of its
/// width from its middle.
const DEAD_ZONE: f64 = 0.15;
/// How far the shot moves toward the person each frame looked at.
const EASE: f64 = 0.4;
/// Keyframes keep the path within this share of the shot's width.
const KEEP_WITHIN: f64 = 0.03;
/// A face narrower than this share of the frame is a facecam overlay's
/// (about 0.04 on a 1080p gaming stream), not a full-screen camera's.
const OVERLAY_FACE: f64 = 0.07;

/// What following found.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Followed {
    /// Empty when there's nobody to follow or the shot can't pan: the shot
    /// stays in the middle.
    pub keys: Vec<Key>,
    /// The person is small, as in a facecam overlay: following them pans
    /// the shot to the overlay's corner, and Stacked shows them better.
    pub overlay: bool,
}

/// Where the shot is at a moment of the clip: `x` is the shot's middle,
/// as a share of the source's width.
pub use crate::tracker::Key;

/// A face in a frame, in shares of the frame.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spot {
    x: f64,
    w: f64,
    score: f64,
}

/// The faces of one frame looked at.
#[derive(Debug, Clone, PartialEq)]
struct Sample {
    at: u64,
    faces: Vec<Spot>,
}

/// Follow the face in `start..end` of job `id` as the job's task (Cancel
/// stops it), reporting progress, with the user's keyframes in `existing`
/// kept.
pub fn follow_job(app: &AppHandle, id: &str, start: u64, end: u64, existing: &[Key]) -> Result<Followed, String> {
    let tasks = app.state::<Tasks>();
    let task = tasks
        .start(id)
        .ok_or_else(|| tr!("This job is already running.", "Este trabajo ya está en curso."))?;
    struct Done<'a>(&'a Tasks, &'a str);
    impl Drop for Done<'_> {
        fn drop(&mut self) {
            self.0.finish(self.1);
        }
    }
    let _done = Done(&tasks, id);
    let report = |percent: u32| {
        let _ = app.emit(EVENT_PROGRESS, json!({ "jobId": id, "percent": percent }));
    };
    report(0);
    let video = crate::render::clip_video(app, id, start, end)?;
    task.check().map_err(cancelled)?;
    let work = crate::jobs::job_dir(app, id)?;
    let found = follow(&task, Path::new(&video.path), video.offset_ms, video.duration_ms, &work, &|done, total| {
        report((done * 100 / total.max(1)) as u32)
    })
    .map_err(cancelled)?;
    Ok(Followed { keys: tracker::merge_manual(existing, &found.keys), ..found })
}

fn cancelled(e: StepError) -> String {
    match e {
        StepError::Cancelled => CANCELLED.into(),
        StepError::Failed(m) => m,
    }
}

/// What `follow_job` fails with when cancelled (the UI matches it, so it
/// stays the same in every language).
pub const CANCELLED: &str = "cancelled";

/// Keyframes that follow the person in `duration_ms` of `input` from
/// `offset_ms`. Frames go through `work` and are removed after;
/// `progress(done, total)` after each frame looked at.
pub fn follow(
    task: &Task,
    input: &Path,
    offset_ms: u64,
    duration_ms: u64,
    work: &Path,
    progress: &dyn Fn(usize, usize),
) -> Result<Followed, StepError> {
    let ffmpeg = tools::find_binary("ffmpeg").ok_or_else(|| tools::missing("ffmpeg"))?;
    let model = facecam::model()?;
    let dir = Frames(work.join("track-frames"));
    let _ = fs::remove_dir_all(&dir.0);
    fs::create_dir_all(&dir.0).map_err(|e| e.to_string())?;

    let mut cmd = tools::heavy_command(&ffmpeg);
    cmd.args(["-nostdin", "-y", "-v", "error", "-ss", &secs(offset_ms), "-t", &secs(duration_ms)])
        .arg("-i")
        .arg(input)
        .args(["-an", "-vf", &format!("fps={FPS},scale={FRAME_W}:-2"), "-f", "image2"])
        .arg(dir.0.join("%05d.ppm"));
    let mut last_error = None;
    tasks::run(task, cmd, "ffmpeg", |l| last_error = Some(l.to_string()))
        .map_err(|e| e.with_detail(last_error.map(|l| tr!("Could not read the clip's frames: {l}", "No se pudieron leer los cuadros del clip: {l}"))))?;

    let mut files: Vec<PathBuf> = fs::read_dir(&dir.0)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "ppm"))
        .collect();
    files.sort();
    let mut samples = Vec::new();
    let mut aspect = None;
    for (i, path) in files.iter().enumerate() {
        task.check()?;
        let Some(img) = fs::read(path).ok().and_then(|d| facecam::parse_ppm(&d)) else { continue };
        let _ = fs::remove_file(path);
        aspect.get_or_insert(img.w as f64 / img.h as f64);
        let faces = facecam::detect(&model, &img).map_err(|e| tr!("Couldn't look for faces: {e}", "No se pudieron buscar caras: {e}"))?;
        samples.push(Sample { at: (i as f64 * 1000.0 / FPS) as u64, faces: spots(&img, &faces) });
        progress(i + 1, files.len());
    }
    let keys = aspect.map(|a| plan(&samples, a)).unwrap_or_default();
    let overlay = !keys.is_empty() && overlay(&samples);
    log::info!(
        "track: {} frames, {} with faces, {} keyframes{}",
        samples.len(),
        samples.iter().filter(|s| !s.faces.is_empty()).count(),
        keys.len(),
        if overlay { ", small face (facecam overlay?)" } else { "" }
    );
    Ok(Followed { keys, overlay })
}

/// Whether the person followed is facecam-overlay small (their median width).
fn overlay(samples: &[Sample]) -> bool {
    let seen = person_spots(samples);
    let mut widths: Vec<f64> = seen.iter().flatten().map(|f| f.w).collect();
    if widths.is_empty() {
        return false;
    }
    widths.sort_by(f64::total_cmp);
    widths[widths.len() / 2] < OVERLAY_FACE
}

/// Removes the frames folder however `follow` ends.
struct Frames(PathBuf);

impl Drop for Frames {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn spots(img: &Image, faces: &[facecam::Face]) -> Vec<Spot> {
    faces
        .iter()
        .map(|f| Spot { x: f.cx() as f64 / img.w as f64, w: f.w as f64 / img.w as f64, score: f.score as f64 })
        .collect()
}

/// The shot's width as a share of a source `aspect` (width/height) wide,
/// for a 9:16 clip.
fn shot_width(aspect: f64) -> f64 {
    (9.0 / 16.0) / aspect
}

/// Keyframes from the faces seen.
fn plan(samples: &[Sample], aspect: f64) -> Vec<Key> {
    let shot = shot_width(aspect);
    if shot >= 0.99 || samples.is_empty() {
        return Vec::new();
    }
    let Some(person) = fill(&person(samples)) else { return Vec::new() };
    let half = shot / 2.0;
    let dead = shot * DEAD_ZONE;
    let mut cam = person[0].clamp(half, 1.0 - half);
    let path: Vec<(u64, f64)> = samples
        .iter()
        .zip(&person)
        .map(|(s, &x)| {
            let target = if x > cam + dead {
                x - dead
            } else if x < cam - dead {
                x + dead
            } else {
                cam
            };
            cam = (cam + EASE * (target - cam)).clamp(half, 1.0 - half);
            (s.at, cam)
        })
        .collect();
    simplify(&path, shot * KEEP_WITHIN)
        .into_iter()
        .map(|(at, x)| Key { at, x: (x * 10_000.0).round() / 10_000.0, manual: false })
        .collect()
}

/// Where the person is in each frame, if seen.
fn person(samples: &[Sample]) -> Vec<Option<f64>> {
    person_spots(samples).into_iter().map(|f| f.map(|f| f.x)).collect()
}

/// The person's face in each frame, if seen.
fn person_spots(samples: &[Sample]) -> Vec<Option<Spot>> {
    let mut last: Option<(Spot, u64)> = None;
    samples
        .iter()
        .map(|s| {
            if last.is_some_and(|(_, at)| s.at.saturating_sub(at) > LOST_MS) {
                last = None;
            }
            let next = match last {
                Some((prev, _)) => s
                    .faces
                    .iter()
                    .filter(|f| (f.x - prev.x).abs() < SAME_PERSON && (0.5..2.0).contains(&(f.w / prev.w)))
                    .min_by(|a, b| (a.x - prev.x).abs().total_cmp(&(b.x - prev.x).abs())),
                None => s.faces.iter().max_by(|a, b| (a.w * a.score).total_cmp(&(b.w * b.score))),
            };
            if let Some(f) = next {
                last = Some((*f, s.at));
            }
            next.copied()
        })
        .collect()
}

/// Gaps filled: before the first sighting, the first; after, the last.
/// None when the person is never seen.
fn fill(seen: &[Option<f64>]) -> Option<Vec<f64>> {
    let first = seen.iter().flatten().next().copied()?;
    let mut held = first;
    Some(
        seen.iter()
            .map(|x| {
                if let Some(x) = x {
                    held = *x;
                }
                held
            })
            .collect(),
    )
}

/// The points a path turns at, so that straight lines between them stay
/// within `within` of it (Ramer-Douglas-Peucker, measured along x). A path
/// that barely moves is one point.
pub(crate) fn simplify(path: &[(u64, f64)], within: f64) -> Vec<(u64, f64)> {
    if path.len() < 2 {
        return path.to_vec();
    }
    let (lo, hi) = path.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    if hi - lo <= within {
        return vec![(path[0].0, (lo + hi) / 2.0)];
    }
    let mut keep = vec![false; path.len()];
    keep[0] = true;
    keep[path.len() - 1] = true;
    let mut stack = vec![(0, path.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (ta, xa) = (path[a].0 as f64, path[a].1);
        let (tb, xb) = (path[b].0 as f64, path[b].1);
        let off = |i: usize| {
            let (t, x) = (path[i].0 as f64, path[i].1);
            let on_line = if tb > ta { xa + (xb - xa) * (t - ta) / (tb - ta) } else { xa };
            (x - on_line).abs()
        };
        if let Some((i, d)) = (a + 1..b).map(|i| (i, off(i))).max_by(|x, y| x.1.total_cmp(&y.1)) {
            if d > within {
                keep[i] = true;
                stack.push((a, i));
                stack.push((i, b));
            }
        }
    }
    path.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

fn secs(ms: u64) -> String {
    format!("{:.3}", ms as f64 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: f64 = 16.0 / 9.0;

    /// One face per frame at these places (shares of the width), 4 a second.
    fn walk(xs: &[f64]) -> Vec<Sample> {
        xs.iter()
            .enumerate()
            .map(|(i, &x)| Sample { at: i as u64 * 250, faces: vec![Spot { x, w: 0.08, score: 0.9 }] })
            .collect()
    }

    #[test]
    fn a_still_person_is_one_keyframe() {
        let xs: Vec<f64> = (0..40).map(|i| 0.42 + if i % 2 == 0 { 0.01 } else { -0.01 }).collect();
        let keys = plan(&walk(&xs), WIDE);
        assert_eq!(keys.len(), 1, "{keys:?}");
        assert!((keys[0].x - 0.43).abs() < 0.02, "{keys:?}");
    }

    #[test]
    fn the_shot_follows_a_walk_smoothly_with_few_keyframes() {
        // 0.3 → 0.7 over 5 s, then standing still for 3 s.
        let xs: Vec<f64> = (0..32).map(|i| 0.3 + 0.4 * (i.min(20) as f64 / 20.0)).collect();
        let keys = plan(&walk(&xs), WIDE);
        assert!(keys.len() >= 2 && keys.len() <= 8, "{keys:?}");
        assert!(keys.windows(2).all(|p| p[1].x >= p[0].x && p[1].at > p[0].at), "{keys:?}");
        let end = keys.last().unwrap().x;
        // Stops once the person is back inside the dead zone.
        assert!(end > 0.62 && end <= 0.7, "{keys:?}");
    }

    #[test]
    fn the_shot_stays_inside_the_frame() {
        let keys = plan(&walk(&[0.02; 12]), WIDE);
        let half = shot_width(WIDE) / 2.0;
        assert!(keys.iter().all(|k| (k.x - half).abs() < 1e-3), "{keys:?}");
    }

    #[test]
    fn a_face_in_the_game_doesnt_steal_the_shot() {
        let mut s = walk(&[0.3; 12]);
        for f in &mut s[4..8] {
            f.faces.push(Spot { x: 0.8, w: 0.2, score: 0.95 });
        }
        let seen = person(&s);
        assert!(seen.iter().all(|x| *x == Some(0.3)), "{seen:?}");
    }

    #[test]
    fn a_lost_person_holds_the_shot_then_is_found_again() {
        let mut s = walk(&[0.3; 20]);
        for f in &mut s[4..12] {
            f.faces.clear(); // gone for 2 s
        }
        for f in &mut s[12..] {
            f.faces[0].x = 0.7; // back, somewhere else
        }
        let filled = fill(&person(&s)).unwrap();
        assert_eq!(filled[8], 0.3);
        assert_eq!(filled[15], 0.7);
        assert!(fill(&[None, None]).is_none());
        assert!(plan(&walk(&[]), WIDE).is_empty());
    }

    #[test]
    fn tells_a_facecam_overlay_from_a_full_screen_camera() {
        let mut small = walk(&[0.86; 8]);
        small.iter_mut().for_each(|s| s.faces[0].w = 0.04);
        assert!(overlay(&small));
        assert!(!overlay(&walk(&[0.5; 8])));
        assert!(!overlay(&walk(&[])));
    }

    #[test]
    fn no_panning_when_the_source_is_as_narrow_as_the_clip() {
        assert!(plan(&walk(&[0.3; 8]), 9.0 / 16.0).is_empty());
    }

    /// Tracks the first seconds of a clip video saved by a real job:
    /// `VIDEO=<file.mp4> SECONDS=15 cargo test live_track -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_track() {
        let video = PathBuf::from(std::env::var("VIDEO").unwrap());
        let seconds: u64 = std::env::var("SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(15);
        let work = std::env::temp_dir().join("cutstream-track-test");
        let started = std::time::Instant::now();
        let found = follow(&Task::default(), &video, 0, seconds * 1000, &work, &|_, _| {}).unwrap();
        println!("{:.1} s for {seconds} s of clip: {found:#?}", started.elapsed().as_secs_f64());
    }
}
