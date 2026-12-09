//! Downloading a VOD's audio with yt-dlp.
//!
//! Only the audio: transcribing and picking moments need nothing else, and a
//! multi-hour stream is ~0.5 GB of audio against ~20 GB of 1080p60 video. The
//! render step later downloads just the video segment of each kept clip
//! (yt-dlp `--download-sections`, with a few seconds of margin since segments
//! start on a keyframe). Audio and video come from the same VOD, so they
//! share one timeline.

use std::path::Path;
use tauri::AppHandle;

use crate::jobs::{self, Job, JobProgress, Source, Stage};
use crate::tasks::{self, StepError, Task};
use crate::tools;

/// Prefixes for our `--print` / `--progress-template` lines so they can't be
/// confused with yt-dlp's other output.
const TAG_PROGRESS: &str = "CLIPPER_PROGRESS ";
const TAG_TITLE: &str = "CLIPPER_TITLE ";
const TAG_META: &str = "CLIPPER_META ";
const TAG_FILE: &str = "CLIPPER_FILE ";

/// Download the job's audio and set `job.audio_path` (and `job.title`).
pub fn run(app: &AppHandle, task: &Task, job: &mut Job) -> Result<(), StepError> {
    let Source::Url { url } = job.source.clone() else {
        return Err("This job has no link to download.".into());
    };
    let ytdlp = tools::find_binary("yt-dlp")
        .ok_or("yt-dlp is not installed. Run: brew install yt-dlp")?;
    let dir = jobs::job_dir(app, &job.id)?;

    let mut cmd = tools::command(&ytdlp);
    cmd.arg("--newline")
        .arg("--no-playlist")
        .arg("--no-part")
        .arg("--progress")
        // HLS streams (Twitch) come as thousands of small fragments; fetching
        // them one at a time is ~7× slower than 8 in parallel.
        .args(["--concurrent-fragments", "8"])
        // Audio only; fall back to the smallest full file if a site has no
        // separate audio stream.
        .args(["-f", "ba/wv*+ba/w"])
        .arg("--progress-template")
        .arg(format!(
            "download:{TAG_PROGRESS}%(progress.downloaded_bytes)s %(progress.total_bytes)s \
%(progress.total_bytes_estimate)s %(progress.speed)s %(progress.eta)s \
%(progress.fragment_index)s %(progress.fragment_count)s"
        ))
        .arg("--print")
        .arg(format!("before_dl:{TAG_TITLE}%(title)s"))
        .arg("--print")
        .arg(format!("before_dl:{TAG_META}%(.{{uploader,upload_date,duration,thumbnail}})j"))
        .arg("--print")
        .arg(format!("after_move:{TAG_FILE}%(filepath)s"))
        .arg("-o")
        .arg(dir.join("audio.%(ext)s"));
    // Apps opened from Finder don't get the shell PATH, so point yt-dlp at
    // the ffmpeg we found (used for HLS streams and fallback merges).
    if let Some(ffmpeg) = tools::find_binary("ffmpeg") {
        cmd.arg("--ffmpeg-location").arg(ffmpeg);
    }
    cmd.arg("--").arg(&url);
    cmd.env("PYTHONUTF8", "1");

    let mut file: Option<String> = None;
    let mut last_error: Option<String> = None;
    let result = tasks::run(task, cmd, "yt-dlp", |line| {
        if let Some(rest) = line.strip_prefix(TAG_PROGRESS) {
            if let Some(p) = parse_progress(&job.id, rest) {
                p.emit(app);
            }
        } else if let Some(title) = line.strip_prefix(TAG_TITLE) {
            let title = title.trim();
            if !title.is_empty() && title != "NA" {
                job.title = Some(title.to_string());
                jobs::publish(app, job);
            }
        } else if let Some(meta) = line.strip_prefix(TAG_META) {
            if apply_meta(job, meta) {
                jobs::publish(app, job);
            }
        } else if let Some(f) = line.strip_prefix(TAG_FILE) {
            file = Some(f.trim().to_string());
        } else if let Some(err) = line.strip_prefix("ERROR:") {
            last_error = Some(err.trim().to_string());
        }
    });
    result.map_err(|e| e.with_detail(last_error))?;

    match file.filter(|f| Path::new(f).is_file()) {
        Some(f) => {
            job.audio_path = Some(f);
            Ok(())
        }
        None => Err("yt-dlp finished but the downloaded file is missing.".into()),
    }
}

/// Fill channel, date, length and thumbnail from yt-dlp's JSON. True if
/// anything changed.
fn apply_meta(job: &mut Job, json: &str) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return false;
    };
    let text = |k: &str| v[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    job.channel = text("uploader").or(job.channel.take());
    job.upload_date = text("upload_date").or(job.upload_date.take());
    job.thumbnail = text("thumbnail").filter(|t| t.starts_with("https://")).or(job.thumbnail.take());
    // Approximate until transcription measures the audio exactly.
    if job.duration_ms.is_none() {
        job.duration_ms = v["duration"].as_f64().map(|d| (d * 1000.0) as u64);
    }
    true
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
        let meta = r#"{"uploader": "T1MK1LL3R4LL", "upload_date": "20261205", "duration": 22010, "thumbnail": "https://static-cdn.jtvnw.net/x.jpg"}"#;
        assert!(apply_meta(&mut job, meta));
        assert_eq!(job.channel.as_deref(), Some("T1MK1LL3R4LL"));
        assert_eq!(job.upload_date.as_deref(), Some("20261205"));
        assert_eq!(job.duration_ms, Some(22_010_000));
        assert!(job.thumbnail.is_some());
    }

    #[test]
    fn rejects_malformed_progress() {
        assert!(parse_progress("j", "1 2 3 4 5").is_none());
    }
}
