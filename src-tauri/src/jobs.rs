//! Jobs: one per source video. Each job has its own folder in the app data
//! dir (`jobs/<id>/`) holding `job.json` and everything the pipeline produces
//! for it (audio, transcript, clips…).
//!
//! Pipeline, run on a background thread per job:
//! 1. Source: a local file is used in place (never copied). For a VOD link,
//!    `download.rs` fetches **only the audio**; the video of each kept clip
//!    is downloaded per segment at render time.
//! 2. Transcribe: `transcribe.rs` (whisper.cpp, word-level timestamps).
//! 3. Pick: `scoring.rs` (free scoring by loudness and speech) → clips to
//!    review.
//!
//! Steps whose output already exists are skipped, so Retry resumes.
//!
//! Progress goes to the UI as `job-progress` events; every status change is
//! saved and sent as `job-updated`.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use crate::ctx::AppHandle;
#[cfg(feature = "gui")]
use crate::ctx::{Emitter, Manager};

use crate::tasks::{StepError, Task, Tasks};
use crate::layout::Layout;
use crate::{ai, download, notify, render, scoring, settings, transcribe};

/// Emitted with a `Job` whenever its status or fields change.
pub const EVENT_JOB_UPDATED: &str = "job-updated";
/// Emitted with a `JobProgress` while a step is running.
pub const EVENT_JOB_PROGRESS: &str = "job-progress";
/// Emitted with `LiveWords` as whisper recognizes speech.
pub const EVENT_LIVE_WORDS: &str = "live-words";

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
    /// Includes the one-time model download and audio conversion.
    /// (`ready` is what jobs saved before transcription existed called this
    /// point; they load as an interrupted transcription and can be retried.)
    #[serde(alias = "ready")]
    Transcribing,
    /// Only seen on jobs saved before picking existed; resumable.
    Transcribed,
    /// Scoring the stream for moments.
    Picking,
    /// Suggested clips are ready for the user to review (and, after
    /// rendering, to watch). A render problem shows as `error` here.
    Review,
    /// Rendering the kept clips.
    Rendering,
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
    /// Channel name, from yt-dlp.
    #[serde(default)]
    pub channel: Option<String>,
    /// Date the stream was published, "YYYYMMDD", from yt-dlp.
    #[serde(default)]
    pub upload_date: Option<String>,
    /// Thumbnail image URL, from yt-dlp.
    #[serde(default)]
    pub thumbnail: Option<String>,
    /// Absolute path of the source video: set for local files.
    pub video_path: Option<String>,
    /// Absolute path of the downloaded audio: set for VOD links. Their video
    /// is fetched per clip at render time.
    #[serde(default)]
    pub audio_path: Option<String>,
    /// Spoken language detected by whisper (ISO code, e.g. "es").
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    #[serde(default)]
    pub word_count: Option<usize>,
    /// How clips are laid out; `None` until the user picks one (then the
    /// channel's saved layout, or the crop mode, applies: see `layout_for`).
    #[serde(default)]
    pub layout: Option<Layout>,
    pub error: Option<String>,
    /// With `error`: what the failed helper program said (command line, exit
    /// status, last output), shown in debug mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_detail: Option<String>,
    /// While rendering: the clips asked for ("Render this clip"), or `None`
    /// for every kept clip. The render screen shows just these.
    #[serde(default)]
    pub render_only: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    /// yt-dlp downloading the source audio.
    Download,
    /// One-time download of a speech model.
    Model,
    /// Converting the audio for whisper.
    Prepare,
    /// whisper scanning the audio for speech (VAD), before transcribing.
    Speech,
    Transcribe,
    /// Measuring loudness for scoring.
    Analyze,
    /// Downloading and rendering clips.
    Render,
    /// A local AI model picking and titling clips.
    Ai,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobProgress {
    pub job_id: String,
    pub stage: Stage,
    /// 0–100, if known.
    pub percent: Option<f64>,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    /// Bytes per second.
    pub speed: Option<f64>,
    /// Seconds left.
    pub eta: Option<u64>,
    /// What exactly is happening, e.g. "Clip 2 of 6 · rendering".
    pub detail: Option<String>,
    /// Rendering: the clip being worked on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip_id: Option<String>,
    /// When this stage started (Unix ms), so the UI can show elapsed time
    /// even if it opened midway. Set by `emit`.
    pub started_at: u64,
}

/// What a running job has reported so far, kept so a page opened midway
/// (or reopened after switching) can catch up. Managed as Tauri state.
#[derive(Default)]
pub struct LiveState(Mutex<HashMap<String, Live>>);

#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    pub progress: Option<JobProgress>,
    /// The most recent words whisper recognized.
    pub words: VecDeque<crate::transcribe::Word>,
}

/// Keep at most this many live words per job (~a few hundred lines).
const LIVE_WORDS_KEPT: usize = 4000;

impl LiveState {
    pub fn get(&self, job_id: &str) -> Live {
        self.0.lock().unwrap().get(job_id).cloned().unwrap_or_default()
    }

    fn clear(&self, job_id: &str) {
        self.0.lock().unwrap().remove(job_id);
    }

    pub fn add_words(&self, job_id: &str, words: &[crate::transcribe::Word]) {
        let mut map = self.0.lock().unwrap();
        let live = map.entry(job_id.to_string()).or_default();
        live.words.extend(words.iter().cloned());
        while live.words.len() > LIVE_WORDS_KEPT {
            live.words.pop_front();
        }
    }
}

impl JobProgress {
    pub fn new(job_id: &str, stage: Stage) -> Self {
        Self {
            job_id: job_id.to_string(),
            stage,
            percent: None,
            downloaded_bytes: None,
            total_bytes: None,
            speed: None,
            eta: None,
            detail: None,
            clip_id: None,
            started_at: 0,
        }
    }

    /// Remember and send this progress. The stage's start time carries over
    /// from earlier reports of the same stage.
    pub fn emit(&self, app: &AppHandle) {
        let mut p = self.clone();
        {
            let state = app.state::<LiveState>();
            let mut map = state.0.lock().unwrap();
            let live = map.entry(p.job_id.clone()).or_default();
            p.started_at = match &live.progress {
                Some(prev) if prev.stage == p.stage => prev.started_at,
                _ => now_millis(),
            };
            live.progress = Some(p.clone());
        }
        let _ = app.emit(EVENT_JOB_PROGRESS, &p);
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveWords {
    pub job_id: String,
    pub words: Vec<crate::transcribe::Word>,
}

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

pub fn job_dir(app: &AppHandle, id: &str) -> Result<PathBuf, String> {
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

/// Change the language a job's captions are in: "auto" (as spoken) or an
/// ISO code to translate into. Its clips then need a render.
pub fn set_caption_language(app: &AppHandle, id: &str, language: &str) -> Result<Job, String> {
    let language = language.trim();
    let valid = language == "auto" || (2..=3).contains(&language.len()) && language.chars().all(|c| c.is_ascii_lowercase());
    if !valid {
        return Err(tr!("Unknown language \"{language}\".", "Idioma desconocido \"{language}\"."));
    }
    if app.state::<Tasks>().is_running(id) {
        return Err(tr!("Wait until the job is done to change the caption language.", "Espera a que el trabajo termine para cambiar el idioma de los subtítulos."));
    }
    let mut job = load(app, id)?;
    job.options.subtitle_language = language.to_string();
    publish(app, &job);
    Ok(job)
}

/// Save the job and tell the UI about it.
pub fn publish(app: &AppHandle, job: &Job) {
    if let Err(e) = save(app, job) {
        log::error!("could not save job {}: {e}", job.id);
    }
    let _ = app.emit(EVENT_JOB_UPDATED, job);
}

/// Delete a job and its folder (downloaded audio, transcript, previews).
/// A local source video lives outside the folder and is never touched.
/// Returns the bytes freed.
pub fn delete(app: &AppHandle, id: &str) -> Result<u64, String> {
    if app.state::<Tasks>().is_running(id) {
        return Err(tr!("Cancel this job before deleting it.", "Cancela este trabajo antes de eliminarlo."));
    }
    let dir = job_dir(app, id)?;
    let size = dir_size(&dir);
    fs::remove_dir_all(&dir).map_err(|e| tr!("Could not delete the job: {e}", "No se pudo eliminar el trabajo: {e}"))?;
    Ok(size)
}

/// Total size in bytes of the given jobs' folders.
pub fn disk_usage(app: &AppHandle, ids: &[String]) -> u64 {
    ids.iter().filter_map(|id| job_dir(app, id).ok()).map(|d| dir_size(&d)).sum()
}

fn dir_size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| match e.metadata() {
                    Ok(m) if m.is_dir() => dir_size(&e.path()),
                    Ok(m) => m.len(),
                    Err(_) => 0,
                })
                .sum()
        })
        .unwrap_or(0)
}

/// All jobs, newest first. Unreadable folders are skipped.
pub fn list(app: &AppHandle) -> Result<Vec<Job>, String> {
    let mut jobs: Vec<Job> = fs::read_dir(jobs_dir(app)?)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter_map(|id| load(app, &id).ok())
        .collect();
    jobs.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(jobs)
}

/// A short audio file of `start..end` (ms) for the review screen to play,
/// cut on demand and cached in `previews/`. The webview can't reliably seek
/// inside a several-hundred-MB file served from disk, but a clip-sized file
/// plays at once; it also works for local videos in any codec.
/// Key for a channel's saved layout; local files share "".
fn channel_key(job: &Job) -> String {
    key_for_channel(job.channel.as_deref().unwrap_or(""))
}

/// Key of a channel in `Settings::layouts` ("" = local files).
fn key_for_channel(channel: &str) -> String {
    channel.trim().to_lowercase()
}

/// The layout new jobs from `channel` start with.
pub fn channel_layout(app: &AppHandle, channel: &str) -> Layout {
    let settings = settings::load(app).unwrap_or_default();
    match settings.layouts.get(&key_for_channel(channel)) {
        Some(l) => l.clone().sanitized(),
        None => Layout::from_crop_mode(&settings.crop_mode),
    }
}

/// Make `layout` the default for new jobs from `channel`. Jobs that already
/// have a layout keep theirs.
pub fn save_channel_layout(app: &AppHandle, channel: &str, layout: Layout) -> Result<(), String> {
    let mut s = settings::load(app)?;
    s.layouts.insert(key_for_channel(channel), layout.sanitized());
    settings::save(app, &s)
}

/// The layout clips of this job are rendered with.
pub fn layout_for(app: &AppHandle, job: &Job) -> Layout {
    if let Some(l) = &job.layout {
        return l.clone().sanitized();
    }
    let settings = settings::load(app).unwrap_or_default();
    match settings.layouts.get(&channel_key(job)) {
        Some(l) => l.clone().sanitized(),
        None => Layout::from_crop_mode(&job.options.crop_mode),
    }
}

/// Save the job's layout and, with `remember`, make it the channel's default.
pub fn save_layout(app: &AppHandle, id: &str, layout: Layout, remember: bool) -> Result<Job, String> {
    if app.state::<Tasks>().is_running(id) {
        return Err(tr!("Wait for this job to finish before changing its layout.", "Espera a que este trabajo termine para cambiar su diseño."));
    }
    let layout = layout.sanitized();
    let mut job = load(app, id)?;
    if remember {
        let mut s = settings::load(app)?;
        s.layouts.insert(channel_key(&job), layout.clone());
        settings::save(app, &s)?;
    }
    job.layout = Some(layout);
    publish(app, &job);
    Ok(job)
}

pub fn clip_preview(app: &AppHandle, id: &str, start: u64, end: u64) -> Result<String, String> {
    let job = load(app, id)?;
    let input = job
        .audio_path
        .or(job.video_path)
        .filter(|p| Path::new(p).is_file())
        .ok_or_else(|| tr!("The source file is missing.", "Falta el archivo de origen."))?;
    if end <= start {
        return Err(tr!("The clip is empty.", "El clip está vacío."));
    }
    let dir = job_dir(app, id)?.join("previews");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join(format!("{start}-{end}.m4a"));
    if out.is_file() {
        return Ok(out.to_string_lossy().into_owned());
    }
    let ffmpeg = crate::tools::find_binary("ffmpeg").ok_or_else(|| crate::tools::missing("ffmpeg"))?;
    let tmp = dir.join(format!("{start}-{end}.tmp.m4a"));
    let result = crate::tools::command(&ffmpeg)
        .args(["-nostdin", "-y", "-v", "error"])
        // Seek before -i: instant, even hours into the file.
        .args(["-ss", &format!("{:.3}", start as f64 / 1000.0)])
        .arg("-i")
        .arg(&input)
        .args(["-t", &format!("{:.3}", (end - start) as f64 / 1000.0)])
        .args(["-vn", "-ac", "2", "-c:a", "aac", "-b:a", "128k"])
        .arg(&tmp)
        .output()
        .map_err(|e| tr!("Could not start FFmpeg: {e}", "No se pudo iniciar FFmpeg: {e}"))?;
    if !result.status.success() {
        let _ = fs::remove_file(&tmp);
        let msg = String::from_utf8_lossy(&result.stderr);
        return Err(tr!("Could not cut the preview: {}", "No se pudo cortar la vista previa: {}", msg.lines().last().unwrap_or("unknown error")));
    }
    fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
    Ok(out.to_string_lossy().into_owned())
}

/// Files saved inside the job's folder keep their full path in job.json.
/// When the data folder moves (Clipper became CutStream and its folder
/// was renamed), point them at the same file in the job's folder now.
/// True if something changed.
fn relocate(job: &mut Job, job_json: &Path) -> bool {
    let Some(dir) = job_json.parent() else { return false };
    let mut changed = false;
    for path in [&mut job.audio_path, &mut job.video_path] {
        let Some(p) = path.as_deref().map(Path::new).filter(|p| !p.is_file()) else { continue };
        let Some(moved) = p.file_name().map(|n| dir.join(n)).filter(|m| m.is_file()) else { continue };
        *path = Some(moved.to_string_lossy().into_owned());
        changed = true;
    }
    changed
}

/// Extract a JPEG thumbnail for an imported local video file if none exists yet.
fn ensure_file_thumbnail(app: &AppHandle, job: &mut Job) -> bool {
    if job.thumbnail.is_some() || !matches!(job.source, Source::File { .. }) {
        return false;
    }
    let Some(video) = job.video_path.as_deref().map(Path::new).filter(|p| p.is_file()) else {
        return false;
    };
    let Ok(dir) = job_dir(app, &job.id) else {
        return false;
    };
    let thumb = dir.join("thumbnail.jpg");
    if !thumb.is_file() {
        let Some(ffmpeg) = crate::tools::find_binary("ffmpeg") else {
            return false;
        };
        for ss in ["5", "0"] {
            let _ = crate::tools::command(&ffmpeg)
                .args(["-nostdin", "-y", "-v", "error", "-ss", ss, "-i"])
                .arg(video)
                .args(["-frames:v", "1", "-vf", "scale=640:-2", "-q:v", "3"])
                .arg(&thumb)
                .output();
            if thumb.is_file() {
                break;
            }
        }
    }
    if thumb.is_file() {
        job.thumbnail = Some(thumb.to_string_lossy().into_owned());
        true
    } else {
        false
    }
}

pub fn load(app: &AppHandle, id: &str) -> Result<Job, String> {
    let path = job_dir(app, id)?.join("job.json");
    let text = fs::read_to_string(&path).map_err(|e| format!("job {id} not found: {e}"))?;
    let mut job: Job =
        serde_json::from_str(&text).map_err(|e| format!("job.json is invalid: {e}"))?;
    let mut dirty = relocate(&mut job, &path);
    if ensure_file_thumbnail(app, &mut job) {
        dirty = true;
    }
    if dirty {
        save(app, &job)?;
    }
    // Work can't survive an app restart.
    let active = matches!(
        job.status,
        JobStatus::Downloading | JobStatus::Transcribing | JobStatus::Picking
    );
    if job.status == JobStatus::Rendering && !app.state::<Tasks>().is_running(id) {
        job.status = JobStatus::Review;
        job.render_only = None;
        job.error = Some(tr!(
            "Rendering was interrupted. Finished clips were kept; render again to continue.",
            "El renderizado se interrumpió. Los clips terminados se conservaron; renderiza de nuevo para continuar."
        ));
        save(app, &job)?;
    }
    if active && !app.state::<Tasks>().is_running(id) {
        job.status = JobStatus::Failed;
        job.error = Some(tr!(
            "This was interrupted when the app closed. Click Retry to continue.",
            "Esto se interrumpió al cerrar la app. Haz clic en Reintentar para continuar."
        ));
        remove_temp_files(&job_dir(app, id)?, &job);
        save(app, &job)?;
    }
    Ok(job)
}

/// Run at startup: mark work cut off by a quit or crash as failed and delete
/// its temporary files, which can be several GB.
pub fn recover_interrupted(app: &AppHandle) {
    let Ok(entries) = jobs_dir(app).and_then(|d| fs::read_dir(d).map_err(|e| e.to_string()))
    else {
        return;
    };
    for e in entries.flatten() {
        if let Some(id) = e.file_name().to_str() {
            let _ = load(app, id);
        }
    }
}

pub fn create(app: &AppHandle, source: Source, options: JobOptions) -> Result<Job, String> {
    let job = build(app, source, options)?;
    save(app, &job)?;
    start(app, job.clone(), run_pipeline)?;
    Ok(job)
}

/// Like `create`, but runs the pipeline on this thread and returns when
/// the clips are ready to review (or the job failed). The headless CLI
/// has no window to watch events in, so it waits here instead.
pub fn create_blocking(app: &AppHandle, source: Source, options: JobOptions) -> Result<Job, String> {
    let job = build(app, source, options)?;
    save(app, &job)?;
    run_blocking(app, job, run_pipeline)
}

/// Like `render`, but waits for the clips to finish.
pub fn render_blocking(app: &AppHandle, id: &str, only: Option<Vec<String>>) -> Result<Job, String> {
    let mut job = load(app, id)?;
    if job.status != JobStatus::Review {
        return Err(tr!("Clips can be rendered once the job is ready to review.", "Los clips se pueden renderizar cuando el trabajo esté listo para revisar."));
    }
    job.status = JobStatus::Rendering;
    job.error = None;
    job.error_detail = None;
    job.render_only = only.clone();
    publish(app, &job);
    run_blocking(app, job, move |app, task, job| run_render(app, task, job, only.as_deref()))
}

/// A new job, validated but not saved or started yet.
fn build(app: &AppHandle, source: Source, options: JobOptions) -> Result<Job, String> {
    let mut job = Job {
        id: now_millis().to_string(),
        created_at: now_millis(),
        source: source.clone(),
        options,
        status: JobStatus::Downloading,
        title: None,
        channel: None,
        upload_date: None,
        thumbnail: None,
        video_path: None,
        audio_path: None,
        language: None,
        duration_ms: None,
        word_count: None,
        layout: None,
        error: None,
        error_detail: None,
        render_only: None,
    };
    match source {
        Source::File { path } => {
            let p = PathBuf::from(&path);
            if !p.is_file() {
                return Err(tr!("File not found: {path}", "No se encontró el archivo: {path}"));
            }
            job.title = p.file_stem().map(|s| s.to_string_lossy().into_owned());
            job.video_path = Some(path);
            job.status = JobStatus::Transcribing;
            ensure_file_thumbnail(app, &mut job);
        }
        Source::Url { url } => {
            let url = url.trim();
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err(tr!("Enter a link that starts with http:// or https://", "Escribe un enlace que empiece con http:// o https://"));
            }
            job.source = Source::Url { url: url.to_string() };
        }
    }
    Ok(job)
}

/// Continue a failed, cancelled or older job from where it stopped.
pub fn retry(app: &AppHandle, id: &str) -> Result<Job, String> {
    let mut job = load(app, id)?;
    if !matches!(job.status, JobStatus::Failed | JobStatus::Cancelled | JobStatus::Transcribed) {
        return Err(tr!("This job is already running or finished.", "Este trabajo ya está en curso o terminó."));
    }
    // A source that disappeared since (moved file, cleaned folder) must be
    // fetched again, or reported.
    if job.audio_path.as_ref().is_some_and(|p| !Path::new(p).is_file()) {
        job.audio_path = None;
    }
    if let Some(p) = job.video_path.as_ref().filter(|p| !Path::new(p).is_file()) {
        return Err(tr!("The video file is no longer there: {p}", "El archivo de video ya no está ahí: {p}"));
    }
    job.error = None;
    job.error_detail = None;
    job.status = if job.audio_path.is_none() && job.video_path.is_none() {
        JobStatus::Downloading
    } else if has_file(app, &job.id, transcribe::TRANSCRIPT_FILE) {
        JobStatus::Picking
    } else {
        JobStatus::Transcribing
    };
    publish(app, &job);
    start(app, job.clone(), run_pipeline)?;
    Ok(job)
}

/// Render the job's kept clips in the background.
/// Render the kept clips, or only the clips in `only`.
pub fn render(app: &AppHandle, id: &str, only: Option<Vec<String>>) -> Result<Job, String> {
    let mut job = load(app, id)?;
    if job.status != JobStatus::Review {
        return Err(tr!("Clips can be rendered once the job is ready to review.", "Los clips se pueden renderizar cuando el trabajo esté listo para revisar."));
    }
    job.status = JobStatus::Rendering;
    job.error = None;
    job.error_detail = None;
    job.render_only = only.clone();
    publish(app, &job);
    start(app, job.clone(), move |app, task, job| run_render(app, task, job, only.as_deref()))?;
    Ok(job)
}

pub fn cancel(app: &AppHandle, id: &str) {
    app.state::<Tasks>().cancel(id);
}


/// Run `runner` for `job` on a background thread.
fn start<F>(app: &AppHandle, job: Job, runner: F) -> Result<(), String>
where
    F: FnOnce(&AppHandle, &Arc<Task>, &mut Job) -> Result<(), StepError> + Send + 'static,
{
    let task = app
        .state::<Tasks>()
        .start(&job.id)
        .ok_or_else(|| tr!("This job is already running.", "Este trabajo ya está en curso."))?;
    let app = app.clone();
    std::thread::spawn(move || {
        execute(&app, &task, job, runner);
    });
    Ok(())
}

/// Run `runner` for `job` on this thread (the CLI; see `create_blocking`).
fn run_blocking<F>(app: &AppHandle, job: Job, runner: F) -> Result<Job, String>
where
    F: FnOnce(&AppHandle, &Arc<Task>, &mut Job) -> Result<(), StepError>,
{
    let task = app
        .state::<Tasks>()
        .start(&job.id)
        .ok_or_else(|| tr!("This job is already running.", "Este trabajo ya está en curso."))?;
    Ok(execute(app, &task, job, runner))
}

/// Run one job step to the end: status, cleanup and the final save are
/// the same whether it runs on a background thread (the app) or on the
/// caller's thread (the CLI).
fn execute<F>(app: &AppHandle, task: &Arc<Task>, mut job: Job, runner: F) -> Job
where
    F: FnOnce(&AppHandle, &Arc<Task>, &mut Job) -> Result<(), StepError>,
{
    log::info!("job {}: {:?} started ({:?})", job.id, job.status, job.source);
    job.error_detail = None;
    let result = runner(app, task, &mut job);
    match result {
        Ok(()) => {}
        Err(StepError::Cancelled) => {
            job.status = JobStatus::Cancelled;
            job.error = None;
        }
        Err(StepError::Failed(msg)) => {
            notify::send(app, &tr!("Failed: {}", "Falló: {}", notify::job_name(&job)), &msg);
            job.status = JobStatus::Failed;
            job.error = Some(msg);
            job.error_detail = task.take_failure();
        }
    }
    match &job.error {
        Some(e) => log::warn!("job {}: now {:?}: {e}", job.id, job.status),
        None => log::info!("job {}: now {:?}", job.id, job.status),
    }
    if let Ok(dir) = job_dir(app, &job.id) {
        remove_temp_files(&dir, &job);
    }
    app.state::<Tasks>().finish(&job.id);
    app.state::<LiveState>().clear(&job.id);
    publish(app, &job);
    job
}

fn has_file(app: &AppHandle, id: &str, name: &str) -> bool {
    job_dir(app, id).is_ok_and(|d| d.join(name).is_file())
}

fn run_pipeline(app: &AppHandle, task: &Arc<Task>, job: &mut Job) -> Result<(), StepError> {
    // Steps that finish and start at the same moment share one notification.
    let mut downloaded = false;
    if job.audio_path.is_none() && job.video_path.is_none() {
        job.status = JobStatus::Downloading;
        publish(app, job);
        download::run(app, task, job)?;
        downloaded = true;
    }
    task.check()?;
    let mut transcribed = false;
    if !has_file(app, &job.id, transcribe::TRANSCRIPT_FILE) {
        let name = notify::job_name(job);
        if downloaded {
            notify::send(app, &tr!("Audio downloaded", "Audio descargado"), &tr!("{name} · Transcribing now", "{name} · Transcribiendo"));
        } else {
            notify::send(app, &tr!("Transcribing", "Transcribiendo"), &name);
        }
        job.status = JobStatus::Transcribing;
        publish(app, job);
        transcribe::run(app, task, job)?;
        transcribed = true;
    } else if downloaded {
        notify::send(app, &tr!("Audio downloaded", "Audio descargado"), &notify::job_name(job));
    }
    task.check()?;
    // Never re-score a job that has clips: it would discard the user's edits.
    if !has_file(app, &job.id, scoring::CLIPS_FILE) {
        let engine = ai_engine(app);
        let name = notify::job_name(job);
        match (engine, transcribed) {
            (Some(e), true) => {
                let who = ai::engine_label(&settings::load(app).unwrap_or_default(), e);
                notify::send(app, &tr!("Transcript ready", "Transcripción lista"), &tr!("{name} · {who} is picking moments", "{name} · {who} está eligiendo momentos"));
            }
            (Some(e), false) => {
                let who = ai::engine_label(&settings::load(app).unwrap_or_default(), e);
                notify::send(app, &tr!("Picking moments", "Eligiendo momentos"), &tr!("{name} · {who}", "{name} · {who}"));
            }
            (None, true) => notify::send(app, &tr!("Transcript ready", "Transcripción lista"), &name),
            (None, false) => {}
        }
        job.status = JobStatus::Picking;
        publish(app, job);
        scoring::run(app, task, job)?;
        if let Some(engine) = engine {
            ai_step(app, task, job, engine)?;
        }
        notify::send(app, &tr!("Moments ready to review", "Momentos listos para revisar"), &name);
    }
    job.status = JobStatus::Review;
    Ok(())
}

/// Which AI picks clips after free scoring, from Settings: the cloud
/// provider in cloud mode, the local model if it's on, otherwise none.
fn ai_engine(app: &AppHandle) -> Option<ai::Engine> {
    let s = settings::load(app).unwrap_or_default();
    if s.pick_mode == "cloud" {
        Some(ai::Engine::Cloud)
    } else if s.local_ai {
        Some(ai::Engine::Local)
    } else {
        None
    }
}

/// Run the AI; if it fails, the free-scoring clips stay and the review
/// screen says why. Only Cancel stops the job.
fn ai_step(app: &AppHandle, task: &Task, job: &mut Job, engine: ai::Engine) -> Result<(), StepError> {
    match ai::run(app, task, job, engine) {
        Ok(()) => Ok(()),
        Err(StepError::Cancelled) => Err(StepError::Cancelled),
        Err(StepError::Failed(msg)) => {
            job.error_detail = task.take_failure();
            job.error = Some(if engine == ai::Engine::Cloud {
                tr!(
                    "Cloud AI couldn't pick clips, so these come from free scoring. {msg}",
                    "La IA en la nube no pudo elegir clips, así que estos vienen de la selección gratuita. {msg}"
                )
            } else {
                tr!(
                    "Local AI couldn't pick clips, so these come from free scoring. {msg}",
                    "La IA local no pudo elegir clips, así que estos vienen de la selección gratuita. {msg}"
                )
            });
            Ok(())
        }
    }
}

/// Re-pick an existing job's clips with the AI chosen in Settings (the
/// local model when no AI is set up: the button means "use AI").
pub fn ai_pick(app: &AppHandle, id: &str) -> Result<Job, String> {
    let mut job = load(app, id)?;
    if job.status != JobStatus::Review {
        return Err(tr!("The AI can pick clips once the job is ready to review.", "La IA puede elegir clips cuando el trabajo esté listo para revisar."));
    }
    let engine = ai_engine(app).unwrap_or(ai::Engine::Local);
    job.status = JobStatus::Picking;
    job.error = None;
    job.error_detail = None;
    publish(app, &job);
    start(app, job.clone(), move |app, task, job| {
        job.error = None;
        job.error_detail = None;
        let result = ai_step(app, task, job, engine);
        // Cancelling goes back to the clips as they were.
        if matches!(result, Err(StepError::Cancelled)) {
            job.error = Some(tr!("The AI was cancelled; the clips are as they were.", "Se canceló la IA; los clips quedaron como estaban."));
        } else if job.error.is_none() {
            // Started by hand, so only the end is announced.
            notify::send(app, &tr!("AI picks ready", "Selección de la IA lista"), &notify::job_name(job));
        }
        job.status = JobStatus::Review;
        Ok(())
    })?;
    Ok(job)
}

/// Rendering always returns to the review screen; problems show there as a
/// message, and finished clips are kept.
fn run_render(app: &AppHandle, task: &Arc<Task>, job: &mut Job, only: Option<&[String]>) -> Result<(), StepError> {
    let result = render::run(app, task, job, only);
    job.status = JobStatus::Review;
    job.render_only = None;
    job.error = match result {
        Ok(note) => {
            // The payoff: say the clips are ready, even when the window is away.
            let ready = scoring::load_clips(app, &job.id)
                .map(|c| c.iter().filter(|c| c.keep && c.output.is_some() && c.rendered_key.is_some()).count())
                .unwrap_or(0);
            if ready > 0 {
                let name = notify::job_name(job);
                let body = if ready == 1 {
                    tr!("{name} · 1 clip ready to post", "{name} · 1 clip listo para publicar")
                } else {
                    tr!("{name} · {ready} clips ready to post", "{name} · {ready} clips listos para publicar")
                };
                notify::send(app, &tr!("Clips ready", "Clips listos"), &body);
            }
            note
        }
        Err(StepError::Cancelled) => Some(tr!("Rendering was cancelled. Finished clips were kept.", "Se canceló el renderizado. Los clips terminados se conservaron.")),
        Err(StepError::Failed(msg)) => {
            job.error_detail = task.take_failure();
            Some(msg)
        }
    };
    if let Ok(dir) = job_dir(app, &job.id) {
        let _ = fs::remove_dir_all(dir.join("render"));
    }
    Ok(())
}

/// Delete everything in the job folder that isn't a finished result:
/// partial downloads, yt-dlp fragments, intermediate WAV and whisper output.
fn remove_temp_files(dir: &Path, job: &Job) {
    let keep = |path: &Path| {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        name == "job.json"
            || name == transcribe::TRANSCRIPT_FILE
            || name == scoring::CLIPS_FILE
            || name == scoring::LOUDNESS_FILE
            || name == transcribe::EDITS_FILE
            || name == crate::translate::FILE
            || name == crate::keywords::FILE
            || name == crate::posts::FILE
            || job.audio_path.as_deref().is_some_and(|a| Path::new(a) == path)
    };
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let path = e.path();
            if path.is_file() && !keep(&path) {
                let _ = fs::remove_file(path);
            }
        }
    }
}
