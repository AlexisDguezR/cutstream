mod jobs;
mod settings;
mod tools;

use jobs::{Job, JobOptions, Source};
use settings::Settings;
use tools::ToolStatus;

/// Report which external tools are installed and their versions.
#[tauri::command]
async fn check_tools() -> Vec<ToolStatus> {
    tauri::async_runtime::spawn_blocking(tools::check_all)
        .await
        .unwrap_or_default()
}

#[tauri::command]
fn get_settings(app: tauri::AppHandle) -> Result<Settings, String> {
    settings::load(&app)
}

#[tauri::command]
fn save_settings(app: tauri::AppHandle, settings: Settings) -> Result<(), String> {
    settings::save(&app, &settings)
}

#[tauri::command]
fn set_api_key(key: String) -> Result<(), String> {
    if key.trim().is_empty() {
        return Err("API key is empty".into());
    }
    settings::set_api_key(&key)
}

#[tauri::command]
fn clear_api_key() -> Result<(), String> {
    settings::clear_api_key()
}

/// Whether a key is stored. The key itself never leaves the backend.
#[tauri::command]
fn has_api_key() -> Result<bool, String> {
    Ok(settings::get_api_key()?.is_some())
}

/// Create a job. A URL starts a background download; watch the
/// `job-updated` and `download-progress` events for its progress.
#[tauri::command]
fn create_job(app: tauri::AppHandle, source: Source, options: JobOptions) -> Result<Job, String> {
    jobs::create(&app, source, options)
}

#[tauri::command]
fn get_job(app: tauri::AppHandle, id: String) -> Result<Job, String> {
    jobs::load(&app, &id)
}

#[tauri::command]
fn cancel_job(app: tauri::AppHandle, id: String) -> Result<(), String> {
    jobs::cancel(&app, &id)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(jobs::Downloads::default())
        .setup(|app| {
            jobs::recover_interrupted(app.handle());
            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            check_tools,
            get_settings,
            save_settings,
            set_api_key,
            clear_api_key,
            has_api_key,
            create_job,
            get_job,
            cancel_job,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
