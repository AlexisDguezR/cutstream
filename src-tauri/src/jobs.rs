//! Jobs: one per source video. Each job has its own folder in the app data
//! dir (`jobs/<id>/`) holding `job.json` and everything the pipeline produces
//! for it (downloaded video, transcript, clips…).
//!
//! The first step is getting the source: either a local file (used in place,
//! never copied) or, for a VOD link, a download with yt-dlp that reports
//! progress to the UI.
//!
//! For links we download **only the audio** here. Transcribing and picking
//! moments need nothing else, and a multi-hour stream is ~0.5 GB of audio
//! against ~20 GB of 1080p60 video. The render step later downloads just the
//! video segment of each kept clip (yt-dlp `--download-sections`, with a few
//! seconds of margin since segments start on a keyframe). Audio and video come
//! from the same VOD, so they share one timeline.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

use crate::tools;

/// Emitted with a `Job` whenever its status or fields change.
pub const EVENT_JOB_UPDATED: &str = "job-updated";
/// Emitted with a `DownloadProgress` while yt-dlp is downloading.
pub const EVENT_DOWNLOAD_PROGRESS: &str = "download-progress";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Source {
    Url { url: String },
    File { path: String },
}

/// The user's choices for this job, kept for the later pipeline steps.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobOptions {
    pub prompt: String,
    pub clip_count: u32,
    pub min_clip_seconds: u32,
    pub max_clip_seconds: u32,
    pub subtitle_language: String,
    pub crop_mode: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobStatus {
    Downloading,
    /// The source video is on disk and the next step can start.
    Ready,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    /// Unix time in milliseconds.
    pub created_at: u64,
    pub source: Source,
    pub options: JobOptions,
    pub status: JobStatus,
    /// Video title from yt-dlp, or the file name.
    pub title: Option<String>,
    /// Absolute path of the source video: set for local files.
    pub video_path: Option<String>,
    /// Absolute path of the downloaded audio: set for VOD links. Their video
    /// is fetched per clip at render time.
    #[serde(default)]
    pub audio_path: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub job_id: String,
    /// 0–100, if the total size is known or estimated.
    pub percent: Option<f64>,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    /// Bytes per second.
    pub speed: Option<f64>,
    /// Seconds left.
    pub eta: Option<u64>,
}

struct Download {
    child: Mutex<Child>,
    cancelled: AtomicBool,
}

/// Running downloads, so they can be cancelled. Managed as Tauri state.
#[derive(Default)]
pub struct Downloads(Mutex<HashMap<String, Arc<Download>>>);

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn jobs_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("jobs");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn job_dir(app: &AppHandle, id: &str) -> Result<PathBuf, String> {
    // Ids come from the frontend: only accept the ones we generate.
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("invalid job id".into());
    }
    Ok(jobs_dir(app)?.join(id))
}

fn save(app: &AppHandle, job: &Job) -> Result<(), String> {
    let dir = job_dir(app, &job.id)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(job).map_err(|e| e.to_string())?;
    // Write then rename so a crash never leaves a half-written job.json.
    let tmp = dir.join("job.json.tmp");
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, dir.join("job.json")).map_err(|e| e.to_string())
}

pub fn load(app: &AppHandle, id: &str) -> Result<Job, String> {
    let path = job_dir(app, id)?.join("job.json");
    let text = fs::read_to_string(&path).map_err(|e| format!("job {id} not found: {e}"))?;
    let mut job: Job = serde_json::from_str(&text).map_err(|e| format!("job.json is invalid: {e}"))?;
    // A download can't survive an app restart.
    if job.status == JobStatus::Downloading && !is_downloading(app, id) {
        job.status = JobStatus::Failed;
        job.error = Some("The download was interrupted.".into());
        save(app, &job)?;
        remove_partial_files(&job_dir(app, id)?);
    }
    Ok(job)
}

/// Run at startup: mark downloads cut off by a quit or crash as failed and
/// delete their partial files, which can be several GB.
pub fn recover_interrupted(app: &AppHandle) {
    let Ok(entries) = jobs_dir(app).and_then(|d| fs::read_dir(d).map_err(|e| e.to_string())) else {
        return;
    };
    for e in entries.flatten() {
        if let Some(id) = e.file_name().to_str() {
            let _ = load(app, id);
        }
    }
}

fn is_downloading(app: &AppHandle, id: &str) -> bool {
    app.state::<Downloads>().0.lock().unwrap().contains_key(id)
}

/// Save the job and tell the UI about it.
fn publish(app: &AppHandle, job: &Job) -> Result<(), String> {
    save(app, job)?;
    let _ = app.emit(EVENT_JOB_UPDATED, job);
    Ok(())
}

pub fn create(app: &AppHandle, source: Source, options: JobOptions) -> Result<Job, String> {
    let id = format!("{}", now_millis());
    let mut job = Job {
        id,
        created_at: now_millis(),
        source: source.clone(),
        options,
        status: JobStatus::Downloading,
        title: None,
        video_path: None,
        audio_path: None,
        error: None,
    };

    match source {
        Source::File { path } => {
            let p = PathBuf::from(&path);
            if !p.is_file() {
                return Err(format!("File not found: {path}"));
            }
            job.title = p.file_stem().map(|s| s.to_string_lossy().into_owned());
            job.video_path = Some(path);
            job.status = JobStatus::Ready;
            save(app, &job)?;
        }
        Source::Url { url } => {
            let url = url.trim().to_string();
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err("Enter a link that starts with http:// or https://".into());
            }
            let ytdlp = tools::find_binary("yt-dlp")
                .ok_or("yt-dlp is not installed. Run: brew install yt-dlp")?;
            save(app, &job)?;
            start_download(app.clone(), job.clone(), ytdlp, url)?;
        }
    }
    Ok(job)
}

pub fn cancel(app: &AppHandle, id: &str) -> Result<(), String> {
    let download = app.state::<Downloads>().0.lock().unwrap().get(id).cloned();
    match download {
        Some(d) => {
            d.cancelled.store(true, Ordering::SeqCst);
            d.child.lock().unwrap().kill().map_err(|e| e.to_string())
        }
        None => Ok(()),
    }
}

/// Prefixes our `--print` / `--progress-template` lines so they can't be
/// confused with yt-dlp's other output.
const TAG_PROGRESS: &str = "CLIPPER_PROGRESS ";
const TAG_TITLE: &str = "CLIPPER_TITLE ";
const TAG_FILE: &str = "CLIPPER_FILE ";

fn start_download(app: AppHandle, mut job: Job, ytdlp: PathBuf, url: String) -> Result<(), String> {
    let dir = job_dir(&app, &job.id)?;
    let out_template = dir.join("audio.%(ext)s");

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
        .arg(format!("after_move:{TAG_FILE}%(filepath)s"))
        .arg("-o")
        .arg(&out_template);
    // Apps opened from Finder don't get the shell PATH, so point yt-dlp at
    // the ffmpeg we found (used for HLS streams and fallback merges).
    if let Some(ffmpeg) = tools::find_binary("ffmpeg") {
        cmd.arg("--ffmpeg-location").arg(ffmpeg);
    }
    cmd.arg("--").arg(&url);
    cmd.env("PYTHONUTF8", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| format!("Could not start yt-dlp: {e}"))?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let stderr = child.stderr.take().ok_or("no stderr")?;
    let download = Arc::new(Download {
        child: Mutex::new(child),
        cancelled: AtomicBool::new(false),
    });
    app.state::<Downloads>()
        .0
        .lock()
        .unwrap()
        .insert(job.id.clone(), download.clone());

    std::thread::spawn(move || {
        // yt-dlp writes progress and errors to either stream depending on
        // version and flags, so read both and parse every line the same way.
        let state = Arc::new(Mutex::new(ParseState::default()));
        let readers: Vec<_> = [Box::new(stdout) as Box<dyn Read + Send>, Box::new(stderr)]
            .into_iter()
            .map(|stream| {
                let app = app.clone();
                let job_id = job.id.clone();
                let state = state.clone();
                std::thread::spawn(move || read_lines(stream, |line| {
                    handle_line(&app, &job_id, line, &mut state.lock().unwrap())
                }))
            })
            .collect();
        for r in readers {
            let _ = r.join();
        }

        // Poll instead of wait() so cancel() can still take the lock to kill.
        let exit = loop {
            match download.child.lock().unwrap().try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => {}
                Err(e) => break Err(e),
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        };
        let cancelled = download.cancelled.load(Ordering::SeqCst);
        app.state::<Downloads>().0.lock().unwrap().remove(&job.id);
        let state = state.lock().unwrap();
        job.title = state.title.clone().or(job.title);

        match exit {
            Ok(s) if s.success() => match state.file.as_ref().filter(|f| Path::new(f).is_file()) {
                Some(file) => {
                    job.audio_path = Some(file.clone());
                    job.status = JobStatus::Ready;
                }
                None => {
                    job.status = JobStatus::Failed;
                    job.error = Some("yt-dlp finished but the downloaded file is missing.".into());
                }
            },
            _ if cancelled => {
                job.status = JobStatus::Cancelled;
                remove_partial_files(&dir);
            }
            Ok(_) => {
                job.status = JobStatus::Failed;
                job.error = Some(
                    state
                        .last_error
                        .clone()
                        .unwrap_or_else(|| "The download failed.".into()),
                );
            }
            Err(e) => {
                job.status = JobStatus::Failed;
                job.error = Some(format!("yt-dlp stopped unexpectedly: {e}"));
            }
        }
        let _ = publish(&app, &job);
    });
    Ok(())
}

#[derive(Default)]
struct ParseState {
    title: Option<String>,
    file: Option<String>,
    last_error: Option<String>,
}

/// Call `f` for each line, splitting on `\n` and `\r` and decoding lossily
/// (yt-dlp output isn't always valid UTF-8 on Windows).
fn read_lines(stream: impl Read, mut f: impl FnMut(&str)) {
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    while let Ok(n) = reader.read_until(b'\n', &mut buf) {
        if n == 0 {
            break;
        }
        for part in buf.split(|&b| b == b'\r' || b == b'\n') {
            let line = String::from_utf8_lossy(part);
            let line = line.trim();
            if !line.is_empty() {
                f(line);
            }
        }
        buf.clear();
    }
}

fn handle_line(app: &AppHandle, job_id: &str, line: &str, state: &mut ParseState) {
    if let Some(rest) = line.strip_prefix(TAG_PROGRESS) {
        if let Some(p) = parse_progress(job_id, rest) {
            let _ = app.emit(EVENT_DOWNLOAD_PROGRESS, p);
        }
    } else if let Some(title) = line.strip_prefix(TAG_TITLE) {
        let title = title.trim();
        if !title.is_empty() && title != "NA" {
            state.title = Some(title.to_string());
            if let Ok(mut job) = load(app, job_id) {
                job.title = state.title.clone();
                let _ = publish(app, &job);
            }
        }
    } else if let Some(file) = line.strip_prefix(TAG_FILE) {
        state.file = Some(file.trim().to_string());
    } else if let Some(err) = line.strip_prefix("ERROR:") {
        state.last_error = Some(err.trim().to_string());
    }
}

/// Parse "downloaded total total_estimate speed eta fragment_index
/// fragment_count"; any field may be "NA".
fn parse_progress(job_id: &str, s: &str) -> Option<DownloadProgress> {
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
    Some(DownloadProgress {
        job_id: job_id.to_string(),
        percent,
        downloaded_bytes: downloaded.map(|v| v as u64),
        total_bytes: total.map(|v| v as u64),
        speed: f[3],
        eta: f[4].map(|v| v as u64),
    })
}

/// Delete everything in the job folder except job.json.
fn remove_partial_files(dir: &Path) {
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let path = e.path();
            if path.file_name().is_some_and(|n| n != "job.json") && path.is_file() {
                let _ = fs::remove_file(path);
            }
        }
    }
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
    fn rejects_malformed_progress() {
        assert!(parse_progress("j", "1 2 3 4 5").is_none());
    }
}
