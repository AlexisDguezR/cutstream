//! System notifications for long job steps: the download finishing,
//! transcription starting and ending, AI picking starting and ending, and a
//! job failing. Only while CutStream isn't the window in front (the screen
//! already says it then), and only with the `notifications` setting on.

use crate::ctx::AppHandle;
#[cfg(feature = "gui")]
use crate::ctx::Manager;
#[cfg(feature = "gui")]
use tauri_plugin_notification::NotificationExt;

use crate::jobs::{Job, Source};
#[cfg(feature = "gui")]
use crate::settings;

/// The stream's name for a notification.
pub fn job_name(job: &Job) -> String {
    if let Some(t) = job.title.as_deref().filter(|t| !t.trim().is_empty()) {
        return t.trim().chars().take(80).collect();
    }
    match &job.source {
        Source::File { path } => std::path::Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone()),
        Source::Url { url } => url.clone(),
    }
}

/// Show `title` / `body`, unless notifications are off or CutStream is in front.
/// Headless there is no window to notify: the CLI prints progress itself.
#[cfg(not(feature = "gui"))]
pub fn send(_app: &AppHandle, _title: &str, _body: &str) {}

#[cfg(feature = "gui")]
pub fn send(app: &AppHandle, title: &str, body: &str) {
    if !settings::load(app).map(|s| s.notifications).unwrap_or(true) {
        return;
    }
    let focused = app.webview_windows().values().any(|w| w.is_focused().unwrap_or(false));
    if focused {
        return;
    }
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        log::warn!("notification failed: {e}");
    }
}
