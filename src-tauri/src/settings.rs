//! User settings (saved as JSON in the app config folder) and the
//! Anthropic API key (saved in the OS keychain, never on disk in plain text).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use crate::captions::CaptionStyle;
use crate::layout::Layout;
use crate::ctx::AppHandle;
#[cfg(feature = "gui")]
use crate::ctx::Manager;

const KEYCHAIN_SERVICE: &str = "com.cutstream.app";
/// Where keys were stored when the app was called Clipper.
const OLD_KEYCHAIN_SERVICE: &str = "com.clipper.app";

/// Move API keys saved under the old app name to the new one (once; a key
/// already saved under the new name wins).
pub fn migrate_keys() {
    for provider in PROVIDERS {
        let account = format!("{provider}_api_key");
        let (Ok(old), Ok(new)) =
            (keyring::Entry::new(OLD_KEYCHAIN_SERVICE, &account), keyring::Entry::new(KEYCHAIN_SERVICE, &account))
        else {
            continue;
        };
        if let Ok(key) = old.get_password() {
            if matches!(new.get_password(), Err(keyring::Error::NoEntry)) && new.set_password(&key).is_ok() {
                let _ = old.delete_credential();
            }
        }
    }
}
/// Cloud AI providers that take an API key.
pub const PROVIDERS: &[&str] = &["anthropic", "openai"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// How clips are picked: "free" (scoring, plus local AI when enabled)
    /// or "cloud" (the provider below, with the user's own key).
    pub pick_mode: String,
    /// Use a local AI model (llama.cpp) on top of free scoring.
    pub local_ai: bool,
    /// Download new yt-dlp releases (checked daily) as sites change.
    pub ytdlp_auto_update: bool,
    /// Look for a new version of CutStream at startup (lib/updates.ts).
    pub app_auto_update: bool,
    /// Show what failed helpers said in error banners (Settings → About).
    pub debug_mode: bool,
    /// System notifications for long steps (download, transcription, AI
    /// picking, failures) while CutStream isn't in front.
    pub notifications: bool,
    /// UI language: "auto" (the system's: Spanish for any es-* locale,
    /// else English), "en" or "es" (src/i18n).
    pub ui_language: String,
    /// "anthropic" or "openai" (any OpenAI-compatible API).
    pub cloud_provider: String,
    /// Claude model used to pick moments (provider "anthropic").
    pub claude_model: String,
    /// Base URL of the OpenAI-compatible API, e.g. https://api.openai.com/v1
    pub openai_base_url: String,
    /// Model name for the OpenAI-compatible API.
    pub openai_model: String,
    /// Words and phrases that signal a reaction worth clipping.
    pub reaction_words: Vec<String>,
    /// whisper.cpp model name, e.g. "small", "medium", "large-v3-turbo".
    pub whisper_model: String,
    /// Names, slang and game titles whisper should recognize ("followsito",
    /// "Silksong"). Sent to whisper as a hint.
    pub vocabulary: Vec<String>,
    /// Find-and-replace fixes for words whisper keeps getting wrong, applied
    /// whenever a transcript is read (so they fix existing jobs too).
    pub word_fixes: Vec<WordFix>,
    /// "auto" = same language as the video, otherwise an ISO code ("en", "es", ...).
    pub subtitle_language: String,
    /// Layout for new jobs from a channel with no saved layout:
    /// "center" | "blur" ("split" = blur, from older versions).
    pub crop_mode: String,
    /// "auto" (from the detected hardware), "light" (keep the computer
    /// fast: 2 cores, one heavy step at a time, lowest priority),
    /// "balanced" or "max" (every core, normal priority).
    pub performance: String,
    /// Video encoding: "auto", "hardware" or "software".
    pub encoder: String,
    /// Rendered clips' quality: "standard" (fast, the old default),
    /// "high" or "max" (bigger files, slower software encoding).
    pub render_quality: String,
    /// Local AI model: "auto", "standard" (4B) or "high" (30B).
    pub local_ai_quality: String,
    /// The first-run welcome was finished or skipped.
    pub welcomed: bool,
    /// The user's channels ("My channels"), canonical links.
    pub channels: Vec<String>,
    /// How captions look, for every clip.
    pub caption_style: CaptionStyle,
    /// Saved layout per channel (lowercase name; "" = local files).
    pub layouts: BTreeMap<String, Layout>,
    pub clip_count: u32,
    pub min_clip_seconds: u32,
    pub max_clip_seconds: u32,
    /// Where finished clips are written. Empty = ~/Movies/Clipper.
    pub output_dir: String,
    /// Default instructions sent to Claude along with the transcript.
    pub default_prompt: String,
    /// Normalize exported clip audio to -14 LUFS (`ffmpeg` `loudnorm`).
    pub normalize_audio: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WordFix {
    pub from: String,
    pub to: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            pick_mode: "free".into(),
            local_ai: false,
            ytdlp_auto_update: true,
            app_auto_update: true,
            debug_mode: false,
            notifications: true,
            ui_language: "auto".into(),
            cloud_provider: "anthropic".into(),
            claude_model: "claude-opus-5-5".into(),
            openai_base_url: "https://api.openai.com/v1".into(),
            openai_model: String::new(),
            reaction_words: [
                // Not "qué" / "what": in normal questions they're everywhere
                // and drown out real reactions.
                "jajaja", "jaja", "no mames", "no manches", "nooo", "wey", "güey",
                "la puta madre", "puta", "mierda", "no puede ser", "clip", "clipea",
                "lol", "oh my god", "no way",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            whisper_model: "auto".into(),
            vocabulary: Vec::new(),
            word_fixes: Vec::new(),
            subtitle_language: "auto".into(),
            crop_mode: "blur".into(),
            layouts: BTreeMap::new(),
            caption_style: CaptionStyle::default(),
            channels: Vec::new(),
            welcomed: false,
            performance: "auto".into(),
            encoder: "auto".into(),
            render_quality: "standard".into(),
            local_ai_quality: "auto".into(),
            clip_count: 6,
            min_clip_seconds: 20,
            max_clip_seconds: 60,
            output_dir: String::new(),
            normalize_audio: false,
            default_prompt: "Find the funniest and most interesting moments of this stream. \
Each clip must make sense on its own and hook the viewer in the first 3 seconds."
                .into(),
        }
    }
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("settings.json"))
}

pub fn load(app: &AppHandle) -> Result<Settings, String> {
    let path = settings_path(app)?;
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Settings>(&text)
            .map(|mut s| {
                // Older caption styles (the "reveal" switch) read as today's.
                s.caption_style = s.caption_style.sanitized();
                s
            })
            .map_err(|e| format!("settings.json is invalid: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn save(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let path = settings_path(app)?;
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| e.to_string())
}

fn keychain_entry(provider: &str) -> Result<keyring::Entry, String> {
    if !PROVIDERS.contains(&provider) {
        return Err(format!("Unknown provider: {provider}"));
    }
    keyring::Entry::new(KEYCHAIN_SERVICE, &format!("{provider}_api_key")).map_err(|e| e.to_string())
}

pub fn set_api_key(provider: &str, key: &str) -> Result<(), String> {
    keychain_entry(provider)?.set_password(key.trim()).map_err(|e| e.to_string())
}

pub fn clear_api_key(provider: &str) -> Result<(), String> {
    match keychain_entry(provider)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// The stored key, if any. Only used inside the backend; never sent to the UI.
/// An environment variable wins over the keychain, so the headless CLI
/// (and CI) can pass a key without a desktop keychain:
/// `CUTSTREAM_ANTHROPIC_API_KEY` / `CUTSTREAM_OPENAI_API_KEY`, or the
/// providers' usual `ANTHROPIC_API_KEY` / `OPENAI_API_KEY`.
pub fn get_api_key(provider: &str) -> Result<Option<String>, String> {
    let env = match provider {
        "anthropic" => ["CUTSTREAM_ANTHROPIC_API_KEY", "ANTHROPIC_API_KEY"],
        "openai" => ["CUTSTREAM_OPENAI_API_KEY", "OPENAI_API_KEY"],
        _ => return Err(format!("Unknown provider: {provider}")),
    };
    for name in env {
        if let Ok(key) = std::env::var(name) {
            let key = key.trim();
            if !key.is_empty() {
                return Ok(Some(key.to_string()));
            }
        }
    }
    match keychain_entry(provider)?.get_password() {
        Ok(k) => Ok(Some(k)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
