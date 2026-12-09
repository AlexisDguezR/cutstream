//! User settings (saved as JSON in the app config folder) and the
//! Anthropic API key (saved in the OS keychain, never on disk in plain text).

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

const KEYCHAIN_SERVICE: &str = "com.clipper.app";
const KEYCHAIN_ACCOUNT: &str = "anthropic_api_key";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Claude model used to pick moments.
    pub claude_model: String,
    /// whisper.cpp model name, e.g. "small", "medium", "large-v3-turbo".
    pub whisper_model: String,
    /// "auto" = same language as the video, otherwise an ISO code ("en", "es", ...).
    pub subtitle_language: String,
    /// "center" | "blur" | "split"
    pub crop_mode: String,
    pub clip_count: u32,
    pub min_clip_seconds: u32,
    pub max_clip_seconds: u32,
    /// Where finished clips are written. Empty = ~/Movies/Clipper.
    pub output_dir: String,
    /// Default instructions sent to Claude along with the transcript.
    pub default_prompt: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            claude_model: "claude-opus-5-5".into(),
            whisper_model: "large-v3-turbo".into(),
            subtitle_language: "auto".into(),
            crop_mode: "blur".into(),
            clip_count: 6,
            min_clip_seconds: 20,
            max_clip_seconds: 60,
            output_dir: String::new(),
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
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("settings.json is invalid: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn save(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let path = settings_path(app)?;
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| e.to_string())
}

fn keychain_entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT).map_err(|e| e.to_string())
}

pub fn set_api_key(key: &str) -> Result<(), String> {
    keychain_entry()?.set_password(key.trim()).map_err(|e| e.to_string())
}

pub fn clear_api_key() -> Result<(), String> {
    match keychain_entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// The stored key, if any. Only used inside the backend; never sent to the UI.
pub fn get_api_key() -> Result<Option<String>, String> {
    match keychain_entry()?.get_password() {
        Ok(k) => Ok(Some(k)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
