#[macro_use]
mod i18n;
mod ai;
mod anthropic;
mod captions;
mod channels;
mod cta;
mod download;
mod emoji;
mod facecam;
mod fonts;
mod home;
mod hook;
mod jobs;
mod keywords;
mod layout;
mod llm;
mod models;
mod nanotrack;
mod notify;
mod platforms;
mod posts;
mod presets;
mod render;
mod scoring;
mod settings;
mod system;
mod tasks;
mod tracker;
mod transcribe;
mod ytdlp;
mod translate;
mod tools;
mod track;
mod watermark;

use jobs::{Job, JobOptions, Source};
use scoring::Clip;
use transcribe::Transcript;
use settings::Settings;
use tools::ToolStatus;

/// Report which external tools are installed and their versions.
#[tauri::command]
async fn check_tools() -> Vec<ToolStatus> {
    tauri::async_runtime::spawn_blocking(tools::check_all)
        .await
        .unwrap_or_default()
}

/// Fonts for captions: system fonts, the Google list and any Google font
/// added before.
#[tauri::command]
async fn caption_fonts() -> Result<Vec<fonts::FontInfo>, String> {
    tauri::async_runtime::spawn_blocking(fonts::list).await.map_err(|e| e.to_string())
}

/// One caption font, downloading it from Google Fonts if needed.
#[tauri::command]
async fn caption_font(family: String, bold: bool) -> Result<fonts::FontInfo, String> {
    tauri::async_runtime::spawn_blocking(move || fonts::get(&family, bold)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_settings(app: tauri::AppHandle) -> Result<Settings, String> {
    settings::load(&app)
}

#[tauri::command]
fn save_settings(app: tauri::AppHandle, mut settings: Settings) -> Result<(), String> {
    // Channel layouts are saved from the layout editor, not the Settings
    // page; keep the ones on disk so an older copy can't erase them.
    let current = settings::load(&app).unwrap_or_default();
    settings.layouts = current.layouts;
    // Same for channels, managed on the My channels page.
    settings.channels = current.channels;
    tools::set_performance(&system::effective(&settings).performance);
    settings::save(&app, &settings)
}

#[tauri::command]
fn set_api_key(provider: String, key: String) -> Result<(), String> {
    if key.trim().is_empty() {
        return Err(tr!("API key is empty", "La clave de API está vacía"));
    }
    settings::set_api_key(&provider, &key)
}

#[tauri::command]
fn clear_api_key(provider: String) -> Result<(), String> {
    settings::clear_api_key(&provider)
}

/// Whether a key is stored. The key itself never leaves the backend.
#[tauri::command]
fn has_api_key(provider: String) -> Result<bool, String> {
    Ok(settings::get_api_key(&provider)?.is_some())
}

/// Create a job and start its pipeline in the background; watch the
/// `job-updated` and `job-progress` events.
#[tauri::command]
fn create_job(app: tauri::AppHandle, source: Source, options: JobOptions) -> Result<Job, String> {
    jobs::create(&app, source, options)
}

#[tauri::command]
fn get_job(app: tauri::AppHandle, id: String) -> Result<Job, String> {
    jobs::load(&app, &id)
}

/// Progress and recent live words of a running job, for a page that opens
/// midway.
#[tauri::command]
fn get_live(app: tauri::AppHandle, id: String) -> jobs::Live {
    use tauri::Manager;
    app.state::<jobs::LiveState>().get(&id)
}

/// Delete a job and its files; returns the bytes freed.
#[tauri::command]
async fn delete_job(app: tauri::AppHandle, id: String) -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(move || jobs::delete(&app, &id))
        .await
        .map_err(|e| e.to_string())?
}

/// Disk space used by these jobs, in bytes.
#[tauri::command]
async fn jobs_disk_usage(app: tauri::AppHandle, ids: Vec<String>) -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(move || jobs::disk_usage(&app, &ids))
        .await
        .map_err(|e| e.to_string())
}

/// All jobs, newest first.
#[tauri::command]
async fn list_jobs(app: tauri::AppHandle) -> Result<Vec<Job>, String> {
    tauri::async_runtime::spawn_blocking(move || jobs::list(&app))
        .await
        .map_err(|e| e.to_string())?
}

/// Path of a short audio file for playing `start..end` of a job.
#[tauri::command]
async fn clip_preview(app: tauri::AppHandle, id: String, start: u64, end: u64) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || jobs::clip_preview(&app, &id, start, end))
        .await
        .map_err(|e| e.to_string())?
}

/// Playable video segment for `start..end` of a job, cached in `sections/`.
#[tauri::command]
async fn clip_video(app: tauri::AppHandle, id: String, start: u64, end: u64) -> Result<render::ClipVideo, String> {
    tauri::async_runtime::spawn_blocking(move || render::clip_video(&app, &id, start, end))
        .await
        .map_err(|e| e.to_string())?
}

/// Extract a frame from the exact `clip_video` segment used by `track_clip`.
#[tauri::command]
async fn track_frame(app: tauri::AppHandle, id: String, start: u64, end: u64, at_ms: u64) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || tracker::track_frame(&app, &id, start, end, at_ms))
        .await
        .map_err(|e| e.to_string())?
}

/// Track an object/character box across `start..end` of a job.
#[tauri::command]
async fn track_clip(
    app: tauri::AppHandle,
    id: String,
    start: u64,
    end: u64,
    ref_ms: u64,
    target: layout::Rect,
    existing: Option<Vec<tracker::Key>>,
    ai: Option<bool>,
) -> Result<Vec<tracker::Key>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        tracker::track_clip(&app, &id, start, end, ref_ms, target, existing.as_deref(), ai.unwrap_or(false))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Follow the biggest face across `start..end` of a job (full-screen
/// camera clips): keyframes for the crop, with the user's `manual` ones in
/// `existing` kept.
#[tauri::command]
async fn follow_face(
    app: tauri::AppHandle,
    id: String,
    start: u64,
    end: u64,
    existing: Option<Vec<tracker::Key>>,
) -> Result<track::Followed, String> {
    tauri::async_runtime::spawn_blocking(move || track::follow_job(&app, &id, start, end, existing.as_deref().unwrap_or_default()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn cancel_job(app: tauri::AppHandle, id: String) {
    jobs::cancel(&app, &id)
}

/// Continue a failed, cancelled or older job from where it stopped.
#[tauri::command]
fn retry_job(app: tauri::AppHandle, id: String) -> Result<Job, String> {
    jobs::retry(&app, &id)
}

/// Read in the background: a long stream's transcript is several MB.
#[tauri::command]
async fn get_transcript(app: tauri::AppHandle, id: String) -> Result<Transcript, String> {
    tauri::async_runtime::spawn_blocking(move || transcribe::load(&app, &id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_clips(app: tauri::AppHandle, id: String) -> Result<Vec<Clip>, String> {
    use tauri::Manager;
    let clips = scoring::load_clips(&app, &id)?;
    // Let the review screen play rendered clips (they live outside the app's
    // folder; permission doesn't survive a restart).
    for output in clips.iter().filter_map(|c| c.output.as_deref()) {
        let _ = app.asset_protocol_scope().allow_file(output);
    }
    Ok(clips)
}

/// Save the user's edits from the review screen.
#[tauri::command]
fn save_clips(app: tauri::AppHandle, id: String, clips: Vec<Clip>) -> Result<(), String> {
    scoring::save_clips(&app, &id, &clips)
}

/// Render the job's kept clips in the background.
#[tauri::command]
fn render_clips(app: tauri::AppHandle, id: String, only: Option<Vec<String>>) -> Result<Job, String> {
    jobs::render(&app, &id, only)
}

/// Ids of the kept clips that need rendering (new, edited, or the look changed).
#[tauri::command]
async fn outdated_clips(app: tauri::AppHandle, id: String, clips: Vec<Clip>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || render::outdated(&app, &id, &clips))
        .await
        .map_err(|e| e.to_string())?
}

/// Add a channel to My channels; returns the list.
#[tauri::command]
fn add_channel(app: tauri::AppHandle, url: String) -> Result<Vec<String>, String> {
    let url = channels::normalize(&url)?;
    let mut s = settings::load(&app)?;
    if !s.channels.contains(&url) {
        s.channels.push(url);
        settings::save(&app, &s)?;
    }
    Ok(s.channels)
}

/// Remove a channel from My channels; returns the list.
#[tauri::command]
fn remove_channel(app: tauri::AppHandle, url: String) -> Result<Vec<String>, String> {
    let mut s = settings::load(&app)?;
    s.channels.retain(|c| *c != url);
    settings::save(&app, &s)?;
    Ok(s.channels)
}

/// A channel's most recent videos.
#[tauri::command]
async fn channel_videos(channel: String, tab: String) -> Result<channels::ChannelFeed, String> {
    tauri::async_runtime::spawn_blocking(move || channels::videos(&channel, &tab))
        .await
        .map_err(|e| e.to_string())?
}

/// Fix words of a job's transcript (each by its start time); empty text
/// removes a word. Returns the updated transcript.
#[tauri::command]
async fn edit_words(app: tauri::AppHandle, id: String, edits: Vec<transcribe::WordEdit>) -> Result<Transcript, String> {
    tauri::async_runtime::spawn_blocking(move || transcribe::edit_words(&app, &id, edits))
        .await
        .map_err(|e| e.to_string())?
}

/// The translated caption lines and hook titles of a job's clips, by clip
/// id: only those still valid for its caption language (none when captions
/// are as spoken).
#[tauri::command]
async fn get_translations(app: tauri::AppHandle, id: String) -> Result<translate::ForReview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let job = jobs::load(&app, &id)?;
        let clips = scoring::load_clips(&app, &id)?;
        let words = transcribe::collapse_repeats(transcribe::load(&app, &id)?.words);
        Ok(translate::for_review(&app, &job, &clips, &words))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Each clip's key words (start ms) and the user's marks.
#[tauri::command]
async fn get_key_words(app: tauri::AppHandle, id: String) -> Result<keywords::ForReview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let clips = scoring::load_clips(&app, &id)?;
        let words = transcribe::collapse_repeats(transcribe::load(&app, &id)?.words);
        Ok(keywords::for_review(&app, &id, &clips, &words))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Pick key words with the AI: `again` anew, and the other kept clips it
/// hasn't seen.
#[tauri::command]
async fn pick_key_words(app: tauri::AppHandle, id: String, again: Vec<String>) -> Result<keywords::ForReview, String> {
    tauri::async_runtime::spawn_blocking(move || keywords::pick_with_ai(&app, &id, again))
        .await
        .map_err(|e| e.to_string())?
}

/// Make a word key (true), not key (false), or automatic (null); returns
/// every clip's key words again.
#[tauri::command]
async fn mark_key_word(app: tauri::AppHandle, id: String, start: u64, key: Option<bool>) -> Result<keywords::ForReview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        keywords::mark(&app, &id, start, key)?;
        let clips = scoring::load_clips(&app, &id)?;
        let words = transcribe::collapse_repeats(transcribe::load(&app, &id)?.words);
        Ok(keywords::for_review(&app, &id, &clips, &words))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Fix one translated caption line; returns the clip's lines.
#[tauri::command]
async fn edit_translation(app: tauri::AppHandle, id: String, clip_id: String, index: usize, text: String) -> Result<Vec<translate::Line>, String> {
    tauri::async_runtime::spawn_blocking(move || translate::edit(&app, &id, &clip_id, index, &text))
        .await
        .map_err(|e| e.to_string())?
}

/// Fix a clip's translated hook title.
#[tauri::command]
async fn edit_title_translation(app: tauri::AppHandle, id: String, clip_id: String, text: String) -> Result<translate::Title, String> {
    tauri::async_runtime::spawn_blocking(move || translate::edit_title(&app, &id, &clip_id, &text))
        .await
        .map_err(|e| e.to_string())?
}

/// The third-party notices shipped with the app (licenses/), for
/// Settings → About.
#[tauri::command]
fn notices_file(app: tauri::AppHandle) -> Result<String, String> {
    let dir = tauri::Manager::path(&app).resource_dir().map_err(|e| e.to_string())?.join("licenses");
    let file = dir.join("THIRD-PARTY-NOTICES.txt");
    if file.is_file() {
        Ok(file.to_string_lossy().into_owned())
    } else {
        Err(tr!("The license texts are missing from this copy of CutStream.", "Faltan los textos de las licencias en esta copia de CutStream."))
    }
}

/// The UI's language ("en" or "es"), for the backend's messages.
#[tauri::command]
fn set_ui_language(lang: String) {
    i18n::set(&lang);
}

/// The log file (`<logs>/cutstream.log`), for Settings → About. It holds
/// each helper's command and exit status and what went wrong, for bug reports.
#[tauri::command]
fn log_file(app: tauri::AppHandle) -> Result<String, String> {
    let file = tauri::Manager::path(&app).app_log_dir().map_err(|e| e.to_string())?.join(format!("{LOG_NAME}.log"));
    if file.is_file() {
        Ok(file.to_string_lossy().into_owned())
    } else {
        Err(tr!("There's no log file yet.", "Todavía no hay archivo de registro."))
    }
}

/// Everything useful in a bug report, as text: version, system, hardware,
/// tools, settings (without channels and folders) and the end of the log.
/// The user copies it; nothing is sent anywhere.
#[tauri::command]
async fn debug_info(app: tauri::AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = format!(
            "CutStream {} on {} {}\n",
            app.package_info().version,
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        if let Ok(hw) = serde_json::to_string_pretty(&system::info()) {
            out += &format!("\n## Hardware\n{hw}\n");
        }
        out += "\n## Tools\n";
        for t in tools::check_all() {
            out += &format!("{}: {} ({})\n", t.name, t.version.as_deref().unwrap_or("?"), t.path.as_deref().unwrap_or("missing"));
        }
        if let Ok(s) = settings::load(&app) {
            let mut v = serde_json::to_value(&s).unwrap_or_default();
            if let Some(m) = v.as_object_mut() {
                for personal in ["channels", "outputDir", "reactionWords", "layouts", "vocabulary", "wordFixes", "defaultPrompt"] {
                    m.remove(personal);
                }
            }
            out += &format!("\n## Settings\n{}\n", serde_json::to_string_pretty(&v).unwrap_or_default());
        }
        let log = tauri::Manager::path(&app).app_log_dir().ok().map(|d| d.join(format!("{LOG_NAME}.log")));
        if let Some(text) = log.and_then(|f| std::fs::read_to_string(f).ok()) {
            let lines: Vec<&str> = text.lines().collect();
            out += &format!("\n## Log (last {} lines)\n{}\n", lines.len().min(200), lines[lines.len().saturating_sub(200)..].join("\n"));
        }
        out
    })
    .await
    .map_err(|e| e.to_string())
}

/// Name of the log file, without ".log".
const LOG_NAME: &str = "cutstream";

/// Logs go to `<logs>/cutstream.log` (macOS ~/Library/Logs/com.cutstream.app,
/// Windows %LOCALAPPDATA%\com.cutstream.app\logs): up to 2 MB, then it starts
/// a new file, keeping the 3 newest. Info and up from CutStream; only warnings
/// from libraries, which are chatty.
fn log_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    use tauri_plugin_log::{RotationStrategy, Target, TargetKind, TimezoneStrategy};
    tauri_plugin_log::Builder::new()
        .clear_targets()
        .targets([
            Target::new(TargetKind::Stdout),
            Target::new(TargetKind::LogDir { file_name: Some(LOG_NAME.into()) }),
        ])
        // Errors the frontend shows (src/lib/toast.ts) arrive as warnings
        // and up too, under "webview:…".
        .level(log::LevelFilter::Warn)
        .level_for("cutstream_lib", log::LevelFilter::Info)
        .max_file_size(2_000_000)
        .rotation_strategy(RotationStrategy::KeepSome(3))
        .timezone_strategy(TimezoneStrategy::UseLocal)
        .build()
}

/// Look for a newer yt-dlp now and install it; says what happened.
#[tauri::command]
async fn update_ytdlp() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| ytdlp::check_now().map(|o| o.message()))
        .await
        .map_err(|e| e.to_string())?
}

/// The language a job's captions are in ("auto" = as spoken).
#[tauri::command]
fn set_caption_language(app: tauri::AppHandle, id: String, language: String) -> Result<Job, String> {
    jobs::set_caption_language(&app, &id, &language)
}

/// The stream's loudness (dB every 0.5 s), for the trim timeline.
#[tauri::command]
async fn get_loudness(app: tauri::AppHandle, id: String) -> Result<Vec<f32>, String> {
    tauri::async_runtime::spawn_blocking(move || scoring::loudness(&app, &id))
        .await
        .map_err(|e| e.to_string())?
}

/// Write post text (title, caption, hashtags) for the kept clips, or `only` these.
#[tauri::command]
async fn write_posts(app: tauri::AppHandle, id: String, only: Option<Vec<String>>) -> Result<posts::Posts, String> {
    tauri::async_runtime::spawn_blocking(move || posts::write(&app, &id, only))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_posts(app: tauri::AppHandle, id: String) -> posts::Posts {
    posts::load(&app, &id)
}

/// Save a post edited by hand.
#[tauri::command]
fn save_post(app: tauri::AppHandle, id: String, clip_id: String, post: posts::Post) -> Result<posts::Posts, String> {
    posts::edit(&app, &id, &clip_id, post)
}

/// Every rendered clip, for My Clips.
#[tauri::command]
async fn my_clips(app: tauri::AppHandle) -> Result<Vec<home::RenderedClip>, String> {
    tauri::async_runtime::spawn_blocking(move || home::all_clips(&app))
        .await
        .map_err(|e| e.to_string())?
}

/// Projects with clip counts and the latest rendered clips, for Home.
#[tauri::command]
async fn get_home(app: tauri::AppHandle, limit: usize) -> Result<home::Home, String> {
    tauri::async_runtime::spawn_blocking(move || home::load(&app, limit))
        .await
        .map_err(|e| e.to_string())?
}

/// This computer's hardware and the settings "auto" picks for it.
#[tauri::command]
async fn system_info() -> Result<system::Info, String> {
    tauri::async_runtime::spawn_blocking(system::info).await.map_err(|e| e.to_string())
}

/// Detect the hardware again (after a new graphics card or driver).
#[tauri::command]
async fn redetect_system(app: tauri::AppHandle) -> Result<system::Info, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let info = system::redetect();
        let s = settings::load(&app).unwrap_or_default();
        tools::set_performance(&system::effective(&s).performance);
        info
    })
    .await
    .map_err(|e| e.to_string())
}

/// Check the cloud AI settings with a tiny request.
#[tauri::command]
async fn test_cloud(app: tauri::AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || ai::test_cloud(&app))
        .await
        .map_err(|e| e.to_string())?
}

/// Let the local AI pick and title this job's clips (in the background).
#[tauri::command]
fn ai_pick(app: tauri::AppHandle, id: String) -> Result<Job, String> {
    jobs::ai_pick(&app, &id)
}

/// The layout this job's clips are rendered with.
#[tauri::command]
fn get_layout(app: tauri::AppHandle, id: String) -> Result<layout::Layout, String> {
    Ok(jobs::layout_for(&app, &jobs::load(&app, &id)?))
}

/// Save the job's layout; `remember` makes it the channel's default too.
#[tauri::command]
fn save_layout(app: tauri::AppHandle, id: String, layout: layout::Layout, remember: bool) -> Result<Job, String> {
    jobs::save_layout(&app, &id, layout, remember)
}

/// The layout new jobs from `channel` start with ("" = local files).
#[tauri::command]
fn get_channel_layout(app: tauri::AppHandle, channel: String) -> layout::Layout {
    jobs::channel_layout(&app, &channel)
}

/// Make `layout` the default for new jobs from `channel`.
#[tauri::command]
fn save_channel_layout(app: tauri::AppHandle, channel: String, layout: layout::Layout) -> Result<(), String> {
    jobs::save_channel_layout(&app, &channel, layout)
}

fn config_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    tauri::Manager::path(app).app_config_dir().map_err(|e| e.to_string())
}

/// Saved call-to-action presets.
#[tauri::command]
fn cta_presets(app: tauri::AppHandle) -> Result<Vec<presets::Preset>, String> {
    Ok(presets::load(&config_dir(&app)?))
}

/// Save a call to action as a preset (replacing one of the same name).
#[tauri::command]
fn save_cta_preset(app: tauri::AppHandle, name: String, cta: cta::Cta) -> Result<Vec<presets::Preset>, String> {
    presets::save(&config_dir(&app)?, &name, cta)
}

#[tauri::command]
fn delete_cta_preset(app: tauri::AppHandle, name: String) -> Result<Vec<presets::Preset>, String> {
    presets::delete(&config_dir(&app)?, &name)
}

/// Save how captions look, for every clip.
#[tauri::command]
fn save_caption_style(app: tauri::AppHandle, style: captions::CaptionStyle) -> Result<(), String> {
    let mut s = settings::load(&app)?;
    s.caption_style = style.sanitized();
    settings::save(&app, &s)
}

/// A frame of the stream (path to a JPEG), for drawing the facecam box.
#[tauri::command]
async fn layout_frame(app: tauri::AppHandle, id: String, at: u64) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || render::frame(&app, &id, at))
        .await
        .map_err(|e| e.to_string())?
}

/// Export a 9:16 JPEG cover image for one clip into the job's output folder.
#[tauri::command]
async fn export_cover(app: tauri::AppHandle, id: String, clip_id: String, include_hook: bool) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || render::export_cover(&app, &id, &clip_id, include_hook))
        .await
        .map_err(|e| e.to_string())?
}

/// Re-transcribe just `start_ms..end_ms` of a job and return the updated transcript.
#[tauri::command]
async fn retranscribe_clip(app: tauri::AppHandle, id: String, start_ms: u64, end_ms: u64) -> Result<transcribe::Transcript, String> {
    tauri::async_runtime::spawn_blocking(move || transcribe::retranscribe_range(&app, &id, start_ms, end_ms))
        .await
        .map_err(|e| e.to_string())?
}

/// Look for the facecam in the job's frames at `times` (ms), for the
/// layout editor to propose.
#[tauri::command]
async fn find_facecam(app: tauri::AppHandle, id: String, times: Vec<u64>) -> Result<facecam::Found, String> {
    tauri::async_runtime::spawn_blocking(move || facecam::find(&app, &id, &times))
        .await
        .map_err(|e| e.to_string())?
}

/// Suggest `extra` more moments, keeping the existing ones and their edits.
#[tauri::command]
async fn more_clips(app: tauri::AppHandle, id: String, extra: usize) -> Result<Vec<Clip>, String> {
    tauri::async_runtime::spawn_blocking(move || scoring::more(&app, &id, extra))
        .await
        .map_err(|e| e.to_string())?
}

/// Jobs, models (~4 GB) and settings move from the old app folder to the
/// new one in one rename (same disk: instant, nothing copied). Only when the
/// new folder doesn't hold data yet. Keys move from the old keychain entry.
fn migrate_from_clipper(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Ok(new) = app.path().app_data_dir() {
        if let Some(old) = new.parent().map(|p| p.join("com.clipper.app")) {
            // "No data yet" = no jobs: a first start may already have written
            // default settings there, which the old ones should replace.
            let has_jobs = std::fs::read_dir(new.join("jobs")).map(|mut d| d.next().is_some()).unwrap_or(false);
            if old.is_dir() && !has_jobs {
                let _ = std::fs::remove_dir_all(&new);
                if let Err(e) = std::fs::rename(&old, &new) {
                    log::warn!("could not move data from {}: {e}", old.display());
                }
            }
        }
    }
    settings::migrate_keys();
}

/// The bundled macOS FFmpeg has OpenSSL built in, which looks for trusted
/// certificates in a folder from the machine it was built on, so every HTTPS
/// download it makes (clip video, through yt-dlp) fails with "certificate
/// verify failed" (exit 251). Point it at the system's list; helpers inherit
/// it. Runs first thing, before any thread starts, so setting it is safe.
fn use_system_certificates() {
    #[cfg(target_os = "macos")]
    {
        let system = std::path::Path::new("/etc/ssl/cert.pem");
        if std::env::var_os("SSL_CERT_FILE").is_none() && system.is_file() {
            // SAFETY: called at the top of `run`, while the app has one thread.
            unsafe { std::env::set_var("SSL_CERT_FILE", system) };
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    use_system_certificates();
    tauri::Builder::default()
        .manage(tasks::Tasks::default())
        .manage(jobs::LiveState::default())
        .setup(|app| {
            let version = app.package_info().version.to_string();
            log::info!("CutStream {version} starting on {} {}", std::env::consts::OS, std::env::consts::ARCH);
            // A crash is logged before the app closes.
            let default_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                log::error!("crash: {info}");
                default_hook(info);
            }));
            #[cfg(desktop)]
            app.handle().plugin(tauri_plugin_updater::Builder::new().build())?;
            // The app was called Clipper (com.clipper.app); move its jobs,
            // models and settings to the new folder before anything reads them.
            migrate_from_clipper(app.handle());
            if let Ok(dir) = tauri::Manager::path(app).app_config_dir() {
                let setting = settings::load(app.handle()).map(|s| s.ui_language).unwrap_or_default();
                i18n::init(&setting, dir.join("ui-language"));
            }
            if let Ok(dir) = tauri::Manager::path(app).app_data_dir() {
                fonts::init(dir.join("fonts"));
                ytdlp::init(dir.join("tools"));
            }
            ytdlp::startup(settings::load(app.handle()).map(|s| s.ytdlp_auto_update).unwrap_or(true));
            // Detecting the hardware runs test encodes; keep startup instant.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let s = settings::load(&handle).unwrap_or_default();
                tools::set_performance(&system::effective(&s).performance);
            });
            jobs::recover_interrupted(app.handle());
            Ok(())
        })
        .plugin(log_plugin())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            set_ui_language,
            write_posts,
            get_posts,
            save_post,
            debug_info,
            my_clips,
            cta_presets,
            save_cta_preset,
            delete_cta_preset,
            check_tools,
            caption_fonts,
            caption_font,
            get_translations,
            edit_translation,
            get_key_words,
            mark_key_word,
            pick_key_words,
            edit_title_translation,
            set_caption_language,
            update_ytdlp,
            notices_file,
            log_file,
            get_settings,
            save_settings,
            set_api_key,
            clear_api_key,
            has_api_key,
            create_job,
            get_job,
            list_jobs,
            get_live,
            delete_job,
            jobs_disk_usage,
            clip_preview,
            clip_video,
            track_frame,
            track_clip,
            follow_face,
            cancel_job,
            retry_job,
            get_transcript,
            get_clips,
            save_clips,
            more_clips,
            render_clips,
            get_layout,
            save_layout,
            get_channel_layout,
            save_channel_layout,
            save_caption_style,
            layout_frame,
            export_cover,
            retranscribe_clip,
            find_facecam,
            outdated_clips,
            edit_words,
            add_channel,
            remove_channel,
            channel_videos,
            ai_pick,
            test_cloud,
            get_loudness,
            system_info,
            redetect_system,
            get_home,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
