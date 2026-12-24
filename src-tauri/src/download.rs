//! Downloading a VOD's audio with yt-dlp.
//!
//! Only the audio: transcribing and picking moments need nothing else, and a
//! multi-hour stream is ~0.5 GB of audio against ~20 GB of 1080p60 video. The
//! render step later downloads just the video segment of each kept clip
//! (yt-dlp `--download-sections`, with a few seconds of margin since segments
//! start on a keyframe). Audio and video come from the same VOD, so they
//! share one timeline.

use std::path::Path;
use crate::ctx::AppHandle;

use crate::jobs::{self, Job, JobProgress, Source, Stage};
use crate::tasks::{self, StepError, Task};
use crate::tools;

/// Prefixes for our `--print` / `--progress-template` lines so they can't be
/// confused with yt-dlp's other output.
const TAG_PROGRESS: &str = "CLIPPER_PROGRESS ";
const TAG_META: &str = "CLIPPER_META ";
const TAG_FILE: &str = "CLIPPER_FILE ";

/// yt-dlp's fast downloader can't read some HLS playlists: Twitch VODs of
/// streams that dropped and reconnected carry a new initialization segment
/// after each reconnect. ffmpeg handles them, one fragment at a time.
const NEEDS_FFMPEG: &str = "Initialization fragment found after media fragments";

/// Download the job's audio and set `job.audio_path` (and `job.title`).
/// If yt-dlp fails and a newer release is out (sites change and break old
/// versions), it's installed and the download tried once more.
pub fn run(app: &AppHandle, task: &Task, job: &mut Job) -> Result<(), StepError> {
    match download(app, task, job) {
        Err(StepError::Failed(msg)) => {
            let mut p = JobProgress::new(&job.id, Stage::Download);
            p.detail = Some(tr!("Download failed; checking for a newer yt-dlp", "La descarga falló; buscando un yt-dlp más nuevo"));
            p.emit(app);
            if crate::ytdlp::update_after_failure() {
                remove_partial(&jobs::job_dir(app, &job.id)?);
                download(app, task, job)
            } else {
                Err(StepError::Failed(msg))
            }
        }
        other => other,
    }
}

fn download(app: &AppHandle, task: &Task, job: &mut Job) -> Result<(), StepError> {
    let Source::Url { url } = job.source.clone() else {
        return Err(tr!("This job has no link to download.", "Este trabajo no tiene un enlace para descargar.").into());
    };
    let ytdlp = tools::find_binary("yt-dlp")
        .ok_or_else(|| tools::missing("yt-dlp"))?;
    let dir = jobs::job_dir(app, &job.id)?;

    let file = match attempt(app, task, job, &ytdlp, &dir, &url, false) {
        Ok(f) => f,
        Err((e, Some(msg))) if msg.contains(NEEDS_FFMPEG) => {
            remove_partial(&dir);
            let mut p = JobProgress::new(&job.id, Stage::Download);
            p.detail = Some(tr!(
            "This stream reconnected midway; downloading it the slower, sturdier way",
            "Este stream se reconectó a la mitad; se descarga de la forma más lenta y segura"
        ));
            p.emit(app);
            drop(e);
            attempt(app, task, job, &ytdlp, &dir, &url, true).map_err(|(e, msg)| e.with_detail(msg))?
        }
        Err((e, msg)) => return Err(e.with_detail(msg)),
    };
    job.audio_path = Some(file);
    Ok(())
}

/// Leftovers of a failed download, before trying again.
fn remove_partial(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("audio.") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// One yt-dlp run. With `ffmpeg`, ffmpeg downloads the stream (sturdier,
/// slower, and silent about progress, so the file's growth is measured
/// against yt-dlp's size estimate). Returns the file, or the error and
/// yt-dlp's last ERROR line.
fn attempt(
    app: &AppHandle,
    task: &Task,
    job: &mut Job,
    ytdlp: &Path,
    dir: &Path,
    url: &str,
    ffmpeg: bool,
) -> Result<String, (StepError, Option<String>)> {
    let mut cmd = tools::command(ytdlp);
    cmd.arg("--newline").arg("--no-playlist").arg("--no-part").arg("--progress");
    if ffmpeg {
        cmd.args(["--downloader", "ffmpeg"]);
    } else {
        // HLS streams (Twitch) come as thousands of small fragments; fetching
        // them one at a time is ~7× slower than 8 in parallel.
        cmd.args(["--concurrent-fragments", "8"]);
    }
    // Audio only; fall back to the smallest full file if a site has no
    // separate audio stream.
    cmd.args(["-f", "ba/wv*+ba/w"])
        .arg("--progress-template")
        .arg(format!(
            "download:{TAG_PROGRESS}%(progress.downloaded_bytes)s %(progress.total_bytes)s \
%(progress.total_bytes_estimate)s %(progress.speed)s %(progress.eta)s \
%(progress.fragment_index)s %(progress.fragment_count)s"
        ))
        // JSON output escapes non-ASCII as \uXXXX, so Windows codepages can't
        // mangle titles or file paths with accented characters.
        .arg("--print")
        .arg(format!("before_dl:{TAG_META}%(.{{title,uploader,upload_date,duration,thumbnail,filesize_approx,tbr}})j"))
        .arg("--print")
        .arg(format!("after_move:{TAG_FILE}%(filepath)j"))
        .arg("-o")
        .arg(dir.join("audio.%(ext)s"));
    // Apps opened from Finder don't get the shell PATH, so point yt-dlp at
    // the ffmpeg we found (used for HLS streams and fallback merges).
    if let Some(ff) = tools::find_binary("ffmpeg") {
        cmd.arg("--ffmpeg-location").arg(ff);
    }
    cmd.arg("--").arg(url);
    cmd.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");

    let mut file: Option<String> = None;
    let mut last_error: Option<String> = None;
    let size_estimate = std::sync::atomic::AtomicU64::new(0);
    let done = std::sync::atomic::AtomicBool::new(false);
    let job_id = job.id.clone();
    let result = std::thread::scope(|s| {
        if ffmpeg {
            s.spawn(|| watch_growth(app, &job_id, dir, &size_estimate, &done));
        }
        let r = tasks::run(task, cmd, "yt-dlp", |line| {
            if let Some(rest) = line.strip_prefix(TAG_PROGRESS) {
                if let Some(p) = parse_progress(&job.id, rest) {
                    p.emit(app);
                }
            } else if let Some(meta) = line.strip_prefix(TAG_META) {
                if let Some(size) = serde_json::from_str::<serde_json::Value>(meta).ok().and_then(|v| size_estimate_of(&v)) {
                    size_estimate.store(size as u64, std::sync::atomic::Ordering::Relaxed);
                }
                if apply_meta(job, meta) {
                    jobs::publish(app, job);
                }
            } else if let Some(f) = line.strip_prefix(TAG_FILE) {
                if let Some(path) = parse_filepath(f) {
                    file = Some(path);
                }
            } else if let Some(err) = line.strip_prefix("ERROR:") {
                last_error = Some(err.trim().to_string());
            }
        });
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        r
    });
    if let Err(e) = result {
        return Err((e, last_error));
    }
    match file.filter(|f| Path::new(f).is_file()) {
        Some(f) => Ok(f),
        None => Err((tr!("yt-dlp finished but the downloaded file is missing.", "yt-dlp terminó, pero falta el archivo descargado.").into(), None)),
    }
}

/// The download's expected size: yt-dlp's estimate, or length × bitrate.
fn size_estimate_of(v: &serde_json::Value) -> Option<f64> {
    v["filesize_approx"]
        .as_f64()
        .or_else(|| Some(v["duration"].as_f64()? * v["tbr"].as_f64()? * 1000.0 / 8.0))
        .filter(|s| *s > 0.0)
}

/// Progress for the ffmpeg downloader: how big the audio file is so far,
/// against yt-dlp's estimate of its final size.
fn watch_growth(
    app: &AppHandle,
    job_id: &str,
    dir: &Path,
    estimate: &std::sync::atomic::AtomicU64,
    done: &std::sync::atomic::AtomicBool,
) {
    use std::sync::atomic::Ordering;
    let started = std::time::Instant::now();
    while !done.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let size: u64 = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("audio."))
            .filter_map(|e| e.metadata().ok().map(|m| m.len()))
            .sum();
        if size == 0 {
            continue;
        }
        let total = estimate.load(Ordering::Relaxed);
        let speed = size as f64 / started.elapsed().as_secs_f64().max(0.5);
        let mut p = JobProgress::new(job_id, Stage::Download);
        p.downloaded_bytes = Some(size);
        p.speed = Some(speed);
        p.detail = Some(tr!(
            "This stream reconnected midway; downloading it the slower, sturdier way",
            "Este stream se reconectó a la mitad; se descarga de la forma más lenta y segura"
        ));
        if total > 0 {
            p.total_bytes = Some(total);
            // An estimate: never claim done before yt-dlp says so.
            p.percent = Some((size as f64 / total as f64 * 100.0).min(99.0));
            p.eta = Some((total.saturating_sub(size) as f64 / speed.max(1.0)) as u64);
        }
        p.emit(app);
    }
}

/// Fill title, channel, date, length and thumbnail from yt-dlp's JSON. True if
/// anything changed.
fn apply_meta(job: &mut Job, json: &str) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return false;
    };
    let text = |k: &str| v[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    job.title = text("title").filter(|t| t != "NA").or(job.title.take());
    job.channel = text("uploader").or(job.channel.take());
    job.upload_date = text("upload_date").or(job.upload_date.take());
    job.thumbnail = text("thumbnail").filter(|t| t.starts_with("https://")).or(job.thumbnail.take());
    // Approximate until transcription measures the audio exactly.
    if job.duration_ms.is_none() {
        job.duration_ms = v["duration"].as_f64().map(|d| (d * 1000.0) as u64);
    }
    true
}

/// Decode a JSON-encoded file path from yt-dlp's `%(filepath)j` (ASCII-safe
/// `\uXXXX` escapes), ignoring `null` or empty values.
fn parse_filepath(raw: &str) -> Option<String> {
    let s = raw.trim();
    if let Ok(path) = serde_json::from_str::<String>(s) {
        let path = path.trim();
        return (!path.is_empty() && path != "NA").then(|| path.to_string());
    }
    if s.is_empty() || s == "null" || s == "NA" {
        return None;
    }
    Some(s.to_string())
}

/// Parse "downloaded total total_estimate speed eta fragment_index
/// fragment_count"; any field may be "NA".
fn parse_progress(job_id: &str, s: &str) -> Option<JobProgress> {
    let f: Vec<Option<f64>> = s
        .split_whitespace()
        .map(|v| v.parse::<f64>().ok().filter(|x| x.is_finite() && *x >= 0.0))
        .collect();
    if f.len() != 7 {
        return None;
    }
    let downloaded = f[0];
    let total = f[1].or(f[2]).filter(|t| *t > 0.0);
    // For fragmented streams (HLS), the byte total is an estimate that jumps
    // around early on; the fragment count is exact, so prefer it.
    let percent = match (f[5], f[6].filter(|c| *c > 0.0), downloaded, total) {
        (Some(i), Some(c), _, _) => Some(i / c * 100.0),
        (_, _, Some(d), Some(t)) => Some(d / t * 100.0),
        _ => None,
    }
    .map(|p| p.clamp(0.0, 100.0));
    let mut p = JobProgress::new(job_id, Stage::Download);
    p.percent = percent;
    p.downloaded_bytes = downloaded.map(|v| v as u64);
    p.total_bytes = total.map(|v| v as u64);
    p.speed = f[3];
    p.eta = f[4].map(|v| v as u64);
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_progress_with_known_total() {
        let p = parse_progress("j", "500 1000 NA 250.5 2 NA NA").unwrap();
        assert_eq!(p.percent, Some(50.0));
        assert_eq!(p.total_bytes, Some(1000));
        assert_eq!(p.speed, Some(250.5));
        assert_eq!(p.eta, Some(2));
    }

    #[test]
    fn falls_back_to_estimate_and_handles_na() {
        let p = parse_progress("j", "250 NA 1000.0 NA NA NA NA").unwrap();
        assert_eq!(p.percent, Some(25.0));
        assert_eq!(p.speed, None);
        assert_eq!(p.eta, None);
        let p = parse_progress("j", "NA NA NA NA NA NA NA").unwrap();
        assert_eq!(p.percent, None);
    }

    #[test]
    fn prefers_fragment_count() {
        // Byte estimate says 10%, fragments say 50%: trust the fragments.
        let p = parse_progress("j", "100 NA 1000 NA NA 5 10").unwrap();
        assert_eq!(p.percent, Some(50.0));
    }

    #[test]
    fn reads_metadata() {
        let mut job: Job = serde_json::from_value(serde_json::json!({
            "id": "1", "createdAt": 0, "source": {"kind": "url", "url": "https://x"},
            "options": {"prompt": "", "clipCount": 6, "minClipSeconds": 20, "maxClipSeconds": 60,
                        "subtitleLanguage": "auto", "cropMode": "blur"},
            "status": "downloading", "title": null, "videoPath": null, "error": null
        }))
        .unwrap();
        let meta = r#"{"title": "T-3 Ep. #081 \u00bfse acaba hoy el acto 2?", "uploader": "T1MK1LL3R4LL", "upload_date": "20261205", "duration": 22010, "thumbnail": "https://static-cdn.jtvnw.net/x.jpg"}"#;
        assert!(apply_meta(&mut job, meta));
        assert_eq!(job.title.as_deref(), Some("T-3 Ep. #081 ¿se acaba hoy el acto 2?"));
        assert_eq!(job.channel.as_deref(), Some("T1MK1LL3R4LL"));
        assert_eq!(job.upload_date.as_deref(), Some("20261205"));
        assert_eq!(job.duration_ms, Some(22_010_000));
        assert!(job.thumbnail.is_some());
    }

    #[test]
    fn decodes_json_filepath() {
        assert_eq!(
            parse_filepath(r#""C:\\Users\\Jos\u00e9\\AppData\\audio.m4a""#).as_deref(),
            Some(r"C:\Users\José\AppData\audio.m4a")
        );
        assert_eq!(parse_filepath("null"), None);
        assert_eq!(parse_filepath("NA"), None);
        assert_eq!(parse_filepath(r#""""#), None);
    }

    #[test]
    fn rejects_malformed_progress() {
        assert!(parse_progress("j", "1 2 3 4 5").is_none());
    }

    #[test]
    fn estimates_size_from_bitrate() {
        let v = serde_json::json!({"duration": 26931, "tbr": 173.343});
        // ~556 MiB, as yt-dlp -F shows for this VOD.
        let mib = size_estimate_of(&v).unwrap() / 1024.0 / 1024.0;
        assert!((mib - 556.5).abs() < 1.0, "{mib}");
        assert_eq!(size_estimate_of(&serde_json::json!({"filesize_approx": 10.0})), Some(10.0));
        assert_eq!(size_estimate_of(&serde_json::json!({"duration": 5})), None);
    }
}
