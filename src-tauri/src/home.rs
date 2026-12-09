//! The home screen: every project with its clip counts, and the most
//! recently rendered clips across all of them.

use serde::Serialize;
use std::path::Path;
use std::time::UNIX_EPOCH;
use tauri::{AppHandle, Manager};

use crate::jobs::{self, Job};
use crate::scoring;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub job: Job,
    /// Moments found.
    pub moments: usize,
    /// Moments ticked to keep.
    pub kept: usize,
    /// Clips rendered and still on disk.
    pub rendered: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderedClip {
    pub job_id: String,
    pub job_title: Option<String>,
    pub clip_id: String,
    pub title: String,
    pub output: String,
    pub duration_ms: u64,
    /// When the file was written, ms since 1970.
    pub rendered_at: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Home {
    pub projects: Vec<Project>,
    /// Newest first, at most `clip_limit`.
    pub clips: Vec<RenderedClip>,
    /// All rendered clips, not just the ones listed.
    pub total_rendered: usize,
}

pub fn load(app: &AppHandle, clip_limit: usize) -> Result<Home, String> {
    let mut projects = Vec::new();
    let mut clips = Vec::new();
    for job in jobs::list(app)? {
        let list = scoring::load_clips(app, &job.id).unwrap_or_default();
        let mut rendered = 0;
        for c in &list {
            let Some(output) = c.output.as_deref().filter(|_| c.rendered_key.is_some()) else { continue };
            let Ok(meta) = Path::new(output).metadata() else { continue };
            rendered += 1;
            // Let the home screen play it (outputs live outside the app folder).
            let _ = app.asset_protocol_scope().allow_file(output);
            let rendered_at = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            clips.push(RenderedClip {
                job_id: job.id.clone(),
                job_title: job.title.clone(),
                clip_id: c.id.clone(),
                title: c.title.clone(),
                output: output.to_string(),
                duration_ms: c.end.saturating_sub(c.start),
                rendered_at,
            });
        }
        projects.push(Project { moments: list.len(), kept: list.iter().filter(|c| c.keep).count(), rendered, job });
    }
    clips.sort_by(|a, b| b.rendered_at.cmp(&a.rendered_at));
    let total_rendered = clips.len();
    clips.truncate(clip_limit);
    Ok(Home { projects, clips, total_rendered })
}
