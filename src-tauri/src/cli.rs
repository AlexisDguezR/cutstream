//! Headless mode: `cutstream clip <vod-url-or-file> [options]`.
//!
//! The same pipeline the desktop app runs (download audio → transcribe →
//! pick moments → render vertical clips with burned-in captions), with
//! no window: progress goes to stderr and a JSON summary of the clips to
//! stdout, so scripts and agents can drive it. Built without the `gui`
//! feature it needs no webview libraries and runs on a Linux server;
//! the desktop binary also accepts `clip` as its first argument.
//!
//! External tools come from PATH (or `CUTSTREAM_FFMPEG`,
//! `CUTSTREAM_YT_DLP`, `CUTSTREAM_WHISPER_CLI`, `CUTSTREAM_LLAMA_SERVER`
//! pointing at a specific copy): FFmpeg with libass, yt-dlp and
//! whisper.cpp (`whisper-cli`). Speech and AI models download on first
//! use into the data folder, like in the app.

use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;

use crate::ctx::AppHandle;
use crate::jobs::{JobOptions, JobStatus, Source};
use crate::layout::{Layout, Rect};
use crate::{fonts, i18n, jobs, posts, scoring, settings, tools, tracker, ytdlp};

const HELP: &str = "\
CutStream — turn long streams into vertical clips with burned-in captions.

Usage:
  cutstream clip <vod-url-or-file> [options]
  cutstream --help
  cutstream --version

Without `clip`, the desktop app opens (GUI builds only).

Options:
  --count N            Clips to render (default 6)
  --out DIR            Folder for the finished clips (default: ~/Videos/CutStream,
                       one subfolder per stream, like the app)
  --picker MODE        free (default) | local | cloud
                         free:  loudness + speech scoring, no AI, no key
                         local: free scoring, then the local AI model picks
                                (needs llama-server; model downloads once)
                         cloud: free scoring, then a cloud AI picks, with
                                your own key in ANTHROPIC_API_KEY or
                                OPENAI_API_KEY (see --provider)
  --provider NAME      Cloud provider: anthropic (default) | openai
                       (any OpenAI-compatible API; see --base-url/--model)
  --model NAME         Cloud model name (default: the app's setting)
  --base-url URL       OpenAI-compatible API base, e.g. https://api.openai.com/v1
  --layout KIND        blur (default) | center | stacked | circle | rounded
                       stacked/circle/rounded put a facecam box over the
                       gameplay; move it with --cam
  --cam WHERE          Facecam box: X,Y,W,H as fractions of the frame
                       (e.g. a top-right webcam: 0.726,0.044,0.242,0.295),
                       `auto` to detect it (ai-tracker builds), or
                       `pinned` to reuse the box saved with --pin-cam.
                       With no --cam, a pinned box for the profile is
                       reused when one exists. Giving --cam without
                       --layout implies --layout stacked.
  --pin-cam            Save this run's facecam box (manual or detected)
                       as the pinned box for --cam-profile, so later
                       runs reuse it with no --cam at all. Pin once,
                       clip every stream; override per run with --cam
                       when the webcam moves (e.g. a bigger, offset
                       Clone Hero layout: --cam-profile guitar).
  --cam-profile NAME   Pinned-cam profile (default: default). Use one
                       per webcam placement, e.g. default / guitar.
  --tracker MODE       Pan the gameplay crop to follow the action:
                       none (default) | template | ai | face
                         template: built-in matcher follows
                                --track-target (no ML, any build)
                         ai: NanoTrack model follows --track-target
                                (ai-tracker builds; model downloads once)
                         face: follow the biggest face (ai-tracker
                                builds; implies --layout center)
  --track-target X,Y,W,H
                       Box to follow for template/ai, as fractions of
                       the frame at each clip's start
                       (default 0.40,0.35,0.20,0.30, screen center)
  --captions LANG      Caption language: auto (default, as spoken) or an ISO
                       code to translate into, e.g. es, en (translation
                       needs the local or cloud AI)
  --caption-font NAME  Caption font (a system font or a Google Fonts family)
  --caption-size N     Caption size in clip pixels (default 86)
  --min-seconds N      Shortest clip (default 20)
  --max-seconds N      Longest clip (default 60)
  --prompt TEXT        What to look for (guides the AI pickers)
  --whisper-model NAME Speech model: auto (default) | small | medium |
                       large-v3-turbo | large-v3 (downloads on first use)
  --performance MODE   auto (default) | light | balanced | max
  --posts              Also write post text (title, caption, hashtags)
                       with the local or cloud AI
  --data-dir DIR       Jobs, models and settings live here
                       (default: $CUTSTREAM_DATA_DIR, else the app data
                       folder for this system)
  --lang en|es         Language of progress and error messages
  --quiet              No progress on stderr (the JSON still prints)
  --help               This text

Output: progress on stderr; on stdout, one JSON object:
  {\"jobId\": \"…\", \"title\": \"…\", \"language\": \"es\", \"clips\": [
    {\"id\": \"…\", \"title\": \"…\", \"startMs\": 0, \"endMs\": 0, \"score\": 0,
     \"reasons\": [\"…\"], \"file\": \"/path/clip.mp4\",
     \"post\": {\"title\": \"…\", \"caption\": \"…\", \"hashtags\": [\"#…\"]}}]}

Examples:
  cutstream clip https://www.twitch.tv/videos/123456789 --count 3
  cutstream clip stream.mp4 --layout stacked --captions es --out ./clips
  # Pin a top-right webcam once, then every later run reuses it:
  cutstream clip stream.mp4 --cam 0.726,0.044,0.242,0.295 --pin-cam
  cutstream clip next-stream.mp4 --tracker ai
  # A different placement for one game, kept as its own profile:
  cutstream clip clone-hero.mp4 --cam-profile guitar --cam auto --pin-cam
  ANTHROPIC_API_KEY=… cutstream clip <url> --picker cloud --posts

Tools: FFmpeg (with libass), yt-dlp and whisper.cpp's whisper-cli must be
on PATH, or point CUTSTREAM_FFMPEG / CUTSTREAM_YT_DLP /
CUTSTREAM_WHISPER_CLI / CUTSTREAM_LLAMA_SERVER at them.
";

/// What `--cam` asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum CamArg {
    /// Detect the facecam in the stream's frames (ai-tracker builds).
    Auto,
    /// Reuse the pinned box for the profile.
    Pinned,
    /// This exact box, as fractions of the frame.
    Box(Rect),
}

#[derive(Debug, Default)]
struct Args {
    source: String,
    count: Option<u32>,
    out: Option<String>,
    picker: String,
    provider: Option<String>,
    model: Option<String>,
    base_url: Option<String>,
    layout: Option<String>,
    cam: Option<CamArg>,
    pin_cam: bool,
    cam_profile: String,
    tracker: Option<String>,
    track_target: Option<Rect>,
    captions: Option<String>,
    caption_font: Option<String>,
    caption_size: Option<u32>,
    min_seconds: Option<u32>,
    max_seconds: Option<u32>,
    prompt: Option<String>,
    whisper_model: Option<String>,
    performance: Option<String>,
    posts: bool,
    data_dir: Option<String>,
    lang: Option<String>,
    quiet: bool,
}

/// Entry point from `main`: `args` is everything after the program name.
/// Returns the process exit code.
pub fn run(args: &[String]) -> i32 {
    match run_inner(args) {
        Ok(()) => 0,
        Err(msg) => {
            eprintln!("cutstream: {msg}");
            1
        }
    }
}

fn run_inner(args: &[String]) -> Result<(), String> {
    let Some(first) = args.first().map(String::as_str) else {
        print!("{HELP}");
        return Ok(());
    };
    match first {
        "--help" | "-h" | "help" => {
            print!("{HELP}");
            Ok(())
        }
        "--version" | "-V" | "version" => {
            println!("cutstream {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "clip" => {
            let parsed = parse(&args[1..])?;
            clip(&parsed)
        }
        other => Err(format!(
            "unknown command \"{other}\". Run `cutstream --help`."
        )),
    }
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args { picker: "free".into(), cam_profile: "default".into(), ..Default::default() };
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        let mut value = |name: &str| -> Result<String, String> {
            // `--name value` and `--name=value` both work.
            if let Some(v) = arg.strip_prefix(&format!("{name}=")) {
                return Ok(v.to_string());
            }
            i += 1;
            args.get(i).cloned().ok_or_else(|| format!("{name} needs a value"))
        };
        let name = arg.split('=').next().unwrap_or(arg);
        match name {
            "--help" | "-h" => {
                print!("{HELP}");
                std::process::exit(0);
            }
            "--count" => a.count = Some(parse_num(&value(name)?, name)?),
            "--out" => a.out = Some(value(name)?),
            "--picker" => a.picker = value(name)?,
            "--provider" => a.provider = Some(value(name)?),
            "--model" => a.model = Some(value(name)?),
            "--base-url" => a.base_url = Some(value(name)?),
            "--layout" => a.layout = Some(value(name)?),
            "--cam" => a.cam = Some(parse_cam_arg(&value(name)?)?),
            "--pin-cam" => a.pin_cam = true,
            "--cam-profile" => a.cam_profile = value(name)?,
            "--tracker" => a.tracker = Some(value(name)?),
            "--track-target" => a.track_target = Some(parse_cam(&value(name)?)?),
            "--captions" => a.captions = Some(value(name)?),
            "--caption-font" => a.caption_font = Some(value(name)?),
            "--caption-size" => a.caption_size = Some(parse_num(&value(name)?, name)?),
            "--min-seconds" => a.min_seconds = Some(parse_num(&value(name)?, name)?),
            "--max-seconds" => a.max_seconds = Some(parse_num(&value(name)?, name)?),
            "--prompt" => a.prompt = Some(value(name)?),
            "--whisper-model" => a.whisper_model = Some(value(name)?),
            "--performance" => a.performance = Some(value(name)?),
            "--posts" => a.posts = true,
            "--data-dir" => a.data_dir = Some(value(name)?),
            "--lang" => a.lang = Some(value(name)?),
            "--quiet" => a.quiet = true,
            _ if name.starts_with('-') => {
                return Err(format!("unknown option \"{name}\". Run `cutstream --help`."));
            }
            _ => {
                if !a.source.is_empty() {
                    return Err(format!("unexpected extra argument \"{arg}\""));
                }
                a.source = arg.clone();
            }
        }
        i += 1;
    }
    if a.source.is_empty() {
        return Err("missing the VOD link or video file. Run `cutstream --help`.".into());
    }
    if !matches!(a.picker.as_str(), "free" | "local" | "cloud") {
        return Err(format!("--picker must be free, local or cloud, not \"{}\"", a.picker));
    }
    if let Some(l) = &a.layout {
        if !matches!(l.as_str(), "blur" | "center" | "stacked" | "circle" | "rounded") {
            return Err(format!(
                "--layout must be blur, center, stacked, circle or rounded, not \"{l}\""
            ));
        }
    }
    if let Some(p) = &a.provider {
        if !matches!(p.as_str(), "anthropic" | "openai") {
            return Err(format!("--provider must be anthropic or openai, not \"{p}\""));
        }
    }
    if let Some(p) = &a.performance {
        if !matches!(p.as_str(), "auto" | "light" | "balanced" | "max") {
            return Err(format!("--performance must be auto, light, balanced or max, not \"{p}\""));
        }
    }
    if let Some(m) = &a.tracker {
        if !matches!(m.as_str(), "none" | "template" | "ai" | "face") {
            return Err(format!("--tracker must be none, template, ai or face, not \"{m}\""));
        }
    }
    if a.cam_profile.is_empty()
        || !a.cam_profile.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err(format!(
            "--cam-profile needs letters, digits, - or _, not \"{}\"",
            a.cam_profile
        ));
    }
    if let Some(l) = &a.lang {
        if !matches!(l.as_str(), "en" | "es") {
            return Err(format!("--lang must be en or es, not \"{l}\""));
        }
    }
    Ok(a)
}

fn parse_num(text: &str, name: &str) -> Result<u32, String> {
    text.parse::<u32>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("{name} needs a positive number, not \"{text}\""))
}

fn parse_cam(text: &str) -> Result<Rect, String> {
    let parts: Vec<f64> = text
        .split(',')
        .map(|p| p.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("--cam needs X,Y,W,H as fractions, not \"{text}\""))?;
    match parts.as_slice() {
        [x, y, w, h] => Ok(Rect { x: *x, y: *y, w: *w, h: *h }),
        _ => Err(format!("--cam needs X,Y,W,H as fractions, not \"{text}\"")),
    }
}

fn parse_cam_arg(text: &str) -> Result<CamArg, String> {
    match text {
        "auto" => Ok(CamArg::Auto),
        "pinned" => Ok(CamArg::Pinned),
        _ => parse_cam(text).map(CamArg::Box),
    }
}

/// Pinned facecam boxes, one per profile, in the data folder
/// (`cli-cams.json`): a webcam that never moves is pinned once and
/// reused for every stream; a game where it sits elsewhere gets its
/// own profile.
fn pinned_cams(data_dir: &std::path::Path) -> std::collections::BTreeMap<String, Rect> {
    std::fs::read_to_string(data_dir.join("cli-cams.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn pin_cam(data_dir: &std::path::Path, profile: &str, rect: Rect) -> Result<(), String> {
    let mut cams = pinned_cams(data_dir);
    cams.insert(profile.to_string(), rect);
    let text = serde_json::to_string_pretty(&cams).map_err(|e| e.to_string())?;
    std::fs::write(data_dir.join("cli-cams.json"), text)
        .map_err(|e| format!("could not save the pinned cam: {e}"))
}

/// Detect the facecam in a few frames spread over the job.
#[cfg(feature = "ai-tracker")]
fn detect_cam(app: &AppHandle, job: &jobs::Job) -> Result<Rect, String> {
    let duration = job.duration_ms.unwrap_or(0);
    let times: Vec<u64> = if duration > 0 {
        (1..=5).map(|i| duration * i / 6).collect()
    } else {
        vec![1000, 5000, 10000]
    };
    let found = crate::facecam::find(app, &job.id, &times)?;
    found
        .cameras
        .first()
        .map(|c| c.rect)
        .ok_or_else(|| "no facecam found in the stream's frames; pass --cam X,Y,W,H".to_string())
}

#[cfg(not(feature = "ai-tracker"))]
fn detect_cam(_app: &AppHandle, _job: &jobs::Job) -> Result<Rect, String> {
    Err("--cam auto needs a build with --features ai-tracker          (cargo build --no-default-features --features ai-tracker)"
        .into())
}

/// Where jobs, models and settings live when `--data-dir` isn't given:
/// the same folder the desktop app uses on macOS/Windows, and the XDG
/// data folder on Linux.
fn default_data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("CUTSTREAM_DATA_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir.trim());
        }
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    #[cfg(target_os = "macos")]
    {
        home.join("Library/Application Support/com.cutstream.app")
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or(home)
            .join("com.cutstream.app")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"))
            .join("com.cutstream.app")
    }
}

fn default_video_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    #[cfg(target_os = "macos")]
    {
        home.join("Movies")
    }
    #[cfg(not(target_os = "macos"))]
    {
        home.join("Videos")
    }
}

/// Fail early, with the install hint, when a tool the run needs is absent
/// — instead of minutes in, mid-pipeline.
fn check_tools(args: &Args, is_url: bool) -> Result<(), String> {
    if tools::find_ffmpeg_with_captions().is_none() {
        return Err(tools::no_captions());
    }
    if tools::find_binary("whisper-cli").is_none() {
        return Err(tools::missing("whisper-cli"));
    }
    if is_url && tools::find_binary("yt-dlp").is_none() {
        return Err(tools::missing("yt-dlp"));
    }
    if args.picker == "local" && tools::find_binary("llama-server").is_none() {
        return Err(tools::missing("llama-server"));
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    job_id: String,
    title: Option<String>,
    channel: Option<String>,
    language: Option<String>,
    clips: Vec<SummaryClip>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SummaryClip {
    id: String,
    title: String,
    start_ms: u64,
    end_ms: u64,
    score: u32,
    reasons: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ai_note: Option<String>,
    file: Option<String>,
    post: SummaryPost,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SummaryPost {
    title: String,
    caption: String,
    hashtags: Vec<String>,
    /// The whole post, ready to paste.
    text: String,
}

/// Face-follow keyframes for one clip (ai-tracker builds).
#[cfg(feature = "ai-tracker")]
fn follow_face(app: &AppHandle, job_id: &str, start: u64, end: u64) -> Result<Vec<tracker::Key>, String> {
    Ok(crate::track::follow_job(app, job_id, start, end, &[])?.keys)
}

#[cfg(not(feature = "ai-tracker"))]
fn follow_face(_app: &AppHandle, _job_id: &str, _start: u64, _end: u64) -> Result<Vec<tracker::Key>, String> {
    Err("--tracker face needs a build with --features ai-tracker \
         (cargo build --no-default-features --features ai-tracker)"
        .into())
}

fn clip(args: &Args) -> Result<(), String> {
    let is_url = args.source.starts_with("http://") || args.source.starts_with("https://");
    let source = if is_url {
        Source::Url { url: args.source.clone() }
    } else {
        // Absolute, so the job still finds it from any folder later.
        let path = std::fs::canonicalize(&args.source)
            .map_err(|_| format!("file not found: {}", args.source))?;
        Source::File { path: path.to_string_lossy().into_owned() }
    };
    check_tools(args, is_url)?;

    let data_dir = args.data_dir.as_ref().map(PathBuf::from).unwrap_or_else(default_data_dir);
    std::fs::create_dir_all(&data_dir)
        .map_err(|e| format!("could not create {}: {e}", data_dir.display()))?;
    let quiet = args.quiet;
    // The pipeline reports progress many times a second; print a line
    // only when what it would say changes.
    let last_line = Arc::new(std::sync::Mutex::new(String::new()));
    let app = AppHandle::new(data_dir.clone(), data_dir.clone(), default_video_dir())
        .with_event_handler(Arc::new(move |event, payload| {
            if quiet || event != jobs::EVENT_JOB_PROGRESS {
                return;
            }
            let stage = payload.get("stage").and_then(|v| v.as_str()).unwrap_or("");
            let percent = payload.get("percent").and_then(|v| v.as_f64());
            let detail = payload.get("detail").and_then(|v| v.as_str()).unwrap_or("");
            let line = match percent {
                Some(p) => format!("[{stage}] {p:.0}% {detail}"),
                None if !detail.is_empty() => format!("[{stage}] {detail}"),
                None => format!("[{stage}]"),
            };
            let mut last = last_line.lock().unwrap();
            if *last != line {
                eprintln!("{}", line.trim_end());
                *last = line;
            }
        }));

    // The settings the pipeline reads, with this run's choices on top.
    // Saved in the data folder, so a later run (or the app, when the
    // folders match) starts from the same place.
    let mut settings = settings::load(&app).unwrap_or_default();
    i18n::init(args.lang.as_deref().unwrap_or(&settings.ui_language), data_dir.join("ui-language"));
    fonts::init(data_dir.join("fonts"));
    ytdlp::init(data_dir.join("tools"));
    settings.pick_mode = if args.picker == "cloud" { "cloud".into() } else { "free".into() };
    settings.local_ai = args.picker == "local";
    if let Some(p) = &args.provider {
        settings.cloud_provider = p.clone();
    }
    if let Some(m) = &args.model {
        if settings.cloud_provider == "openai" {
            settings.openai_model = m.clone();
        } else {
            settings.claude_model = m.clone();
        }
    }
    if let Some(u) = &args.base_url {
        settings.openai_base_url = u.clone();
    }
    if let Some(out) = &args.out {
        let out = std::path::absolute(out).map_err(|e| e.to_string())?;
        settings.output_dir = out.to_string_lossy().into_owned();
    }
    if let Some(w) = &args.whisper_model {
        settings.whisper_model = w.clone();
    }
    if let Some(f) = &args.caption_font {
        settings.caption_style.font = f.clone();
    }
    if let Some(s) = args.caption_size {
        settings.caption_style.size = s;
    }
    if let Some(p) = &args.performance {
        settings.performance = p.clone();
    }
    settings.caption_style = settings.caption_style.clone().sanitized();
    settings::save(&app, &settings)?;
    tools::set_performance(&crate::system::effective(&settings).performance);

    let options = JobOptions {
        prompt: args.prompt.clone().unwrap_or_else(|| settings.default_prompt.clone()),
        clip_count: args.count.unwrap_or(settings.clip_count).max(1),
        min_clip_seconds: args.min_seconds.unwrap_or(settings.min_clip_seconds),
        max_clip_seconds: args.max_seconds.unwrap_or(settings.max_clip_seconds),
        subtitle_language: args.captions.clone().unwrap_or_else(|| settings.subtitle_language.clone()),
        crop_mode: match args.layout.as_deref() {
            Some("center") => "center".into(),
            _ => "blur".into(),
        },
    };

    if !quiet {
        eprintln!("CutStream: {}", args.source);
    }
    let job = jobs::create_blocking(&app, source, options)?;
    if job.status != JobStatus::Review {
        return Err(job.error.unwrap_or_else(|| "the job failed".into()));
    }
    if let Some(note) = &job.error {
        // The AI picker failed and free scoring stayed (see jobs::ai_step).
        eprintln!("cutstream: {note}");
    }

    // The facecam box for this run: asked for, detected, or the pinned
    // box for the profile (a webcam that never moves is pinned once
    // with --pin-cam and reused every stream after).
    let pinned = pinned_cams(&data_dir).get(&args.cam_profile).copied();
    let cam = match args.cam {
        Some(CamArg::Box(rect)) => Some(rect),
        Some(CamArg::Pinned) => Some(pinned.ok_or_else(|| {
            format!(
                "no pinned cam for profile \"{}\" yet; pass --cam X,Y,W,H --pin-cam once",
                args.cam_profile
            )
        })?),
        Some(CamArg::Auto) => {
            let rect = detect_cam(&app, &job)?;
            if !quiet {
                eprintln!(
                    "CutStream: facecam detected at {:.3},{:.3},{:.3},{:.3}",
                    rect.x, rect.y, rect.w, rect.h
                );
            }
            Some(rect)
        }
        None => pinned,
    };
    if args.pin_cam {
        let rect = cam.ok_or("--pin-cam needs --cam X,Y,W,H or --cam auto")?;
        pin_cam(&data_dir, &args.cam_profile, rect)?;
        if !quiet {
            eprintln!(
                "CutStream: pinned cam profile \"{}\" at {:.3},{:.3},{:.3},{:.3}",
                args.cam_profile, rect.x, rect.y, rect.w, rect.h
            );
        }
    }

    // The layout for this run: the kind asked for, with the facecam box.
    // A cam box with no layout means stacked (facecam over gameplay);
    // face tracking with no layout means center (the shot follows).
    let tracker_mode = args.tracker.as_deref().unwrap_or("none");
    if args.layout.is_some() || cam.is_some() || tracker_mode == "face" {
        let mut layout = Layout::from_crop_mode(&job.options.crop_mode);
        layout.kind = match &args.layout {
            Some(kind) => kind.clone(),
            None if tracker_mode == "face" => "center".into(),
            None => "stacked".into(),
        };
        if let Some(rect) = cam {
            layout.cam = rect;
        }
        jobs::save_layout(&app, &job.id, layout.sanitized(), false)?;
    }

    // Tracking: pan each kept clip's gameplay crop along the subject,
    // saved on the clip so the render (and the app) use the same path.
    if tracker_mode != "none" {
        let target = args
            .track_target
            .unwrap_or(Rect { x: 0.40, y: 0.35, w: 0.20, h: 0.30 });
        let mut clips = scoring::load_clips(&app, &job.id)?;
        for clip in clips.iter_mut().filter(|c| c.keep) {
            let keys = match tracker_mode {
                "face" => follow_face(&app, &job.id, clip.start, clip.end)?,
                mode => tracker::track_clip(
                    &app,
                    &job.id,
                    clip.start,
                    clip.end,
                    0,
                    target,
                    None,
                    mode == "ai",
                )?,
            };
            if !quiet {
                eprintln!(
                    "CutStream: tracker ({tracker_mode}) clip {}: {} keyframes",
                    clip.id,
                    keys.len()
                );
            }
            clip.track = if keys.is_empty() { None } else { Some(keys) };
        }
        scoring::save_clips(&app, &job.id, &clips)?;
    }

    let job = jobs::render_blocking(&app, &job.id, None)?;
    if let Some(error) = &job.error {
        return Err(error.clone());
    }

    // Post text needs an AI; without --posts the summary carries the
    // clip's title as its post, ready to edit.
    let written = if args.posts {
        match posts::write(&app, &job.id, None) {
            Ok(posts) => posts,
            Err(e) => {
                eprintln!("cutstream: could not write post text: {e}");
                posts::load(&app, &job.id)
            }
        }
    } else {
        posts::load(&app, &job.id)
    };

    let clips = scoring::load_clips(&app, &job.id)?;
    let summary = Summary {
        job_id: job.id.clone(),
        title: job.title.clone(),
        channel: job.channel.clone(),
        language: job.language.clone(),
        clips: clips
            .iter()
            .filter(|c| c.keep)
            .map(|c| {
                let post = written.clips.get(&c.id);
                let (title, caption, hashtags) = match post {
                    Some(p) => (p.title.clone(), p.caption.clone(), p.hashtags.clone()),
                    None => (c.title.clone(), String::new(), Vec::new()),
                };
                let text = match post {
                    Some(p) => posts::as_text(p),
                    None => title.clone(),
                };
                SummaryClip {
                    id: c.id.clone(),
                    title: c.title.clone(),
                    start_ms: c.start,
                    end_ms: c.end,
                    score: c.score,
                    reasons: c.reasons.clone(),
                    ai_note: c.ai_note.clone(),
                    file: c.output.clone(),
                    post: SummaryPost { title, caption, hashtags, text },
                }
            })
            .collect(),
    };
    println!("{}", serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clip_options() {
        let args: Vec<String> = [
            "https://www.twitch.tv/videos/1", "--count=3", "--layout", "stacked",
            "--cam", "0.7,0.05,0.28,0.2", "--picker", "cloud", "--posts", "--quiet",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let a = parse(&args).unwrap();
        assert_eq!(a.count, Some(3));
        assert_eq!(a.layout.as_deref(), Some("stacked"));
        assert_eq!(a.cam, Some(CamArg::Box(Rect { x: 0.7, y: 0.05, w: 0.28, h: 0.2 })));
        assert_eq!(a.picker, "cloud");
        assert!(a.posts && a.quiet);
    }

    #[test]
    fn parses_cam_and_tracker_options() {
        let args: Vec<String> = [
            "x.mp4", "--cam", "auto", "--pin-cam", "--cam-profile", "guitar",
            "--tracker", "ai", "--track-target", "0.4,0.3,0.2,0.3",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let a = parse(&args).unwrap();
        assert_eq!(a.cam, Some(CamArg::Auto));
        assert!(a.pin_cam);
        assert_eq!(a.cam_profile, "guitar");
        assert_eq!(a.tracker.as_deref(), Some("ai"));
        assert_eq!(a.track_target.unwrap().x, 0.4);
        let pinned: Vec<String> =
            ["x.mp4", "--cam", "pinned"].iter().map(|s| s.to_string()).collect();
        assert_eq!(parse(&pinned).unwrap().cam, Some(CamArg::Pinned));
    }

    #[test]
    fn pinned_cam_round_trip() {
        let dir = std::env::temp_dir().join(format!("cutstream-cli-cams-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rect = Rect { x: 0.726, y: 0.044, w: 0.242, h: 0.295 };
        pin_cam(&dir, "default", rect).unwrap();
        pin_cam(&dir, "guitar", Rect { x: 0.6, y: 0.05, w: 0.35, h: 0.4 }).unwrap();
        let cams = pinned_cams(&dir);
        assert_eq!(cams["default"], rect);
        assert_eq!(cams["guitar"].w, 0.35);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_bad_options() {
        let bad = |v: &[&str]| parse(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>()).is_err();
        assert!(bad(&[]));
        assert!(bad(&["x.mp4", "--picker", "magic"]));
        assert!(bad(&["x.mp4", "--layout", "diagonal"]));
        assert!(bad(&["x.mp4", "--nope"]));
        assert!(bad(&["x.mp4", "--count", "0"]));
        assert!(bad(&["x.mp4", "y.mp4"]));
        assert!(bad(&["x.mp4", "--tracker", "magic"]));
        assert!(bad(&["x.mp4", "--cam-profile", "a/b"]));
        assert!(bad(&["x.mp4", "--cam", "somewhere"]));
    }
}
