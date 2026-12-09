//! Speech models for whisper.cpp, downloaded on first use into the app data
//! dir (`models/`). Two files: the whisper model the user picked in Settings,
//! and the small Silero VAD model that skips non-speech (faster, and stops
//! whisper inventing text over music and game audio).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

use crate::jobs::{JobProgress, Stage};
use crate::tasks::{StepError, Task};

const WHISPER_MODELS: &[&str] = &["small", "medium", "large-v3-turbo", "large-v3"];
const WHISPER_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";
const VAD_FILE: &str = "ggml-silero-v5.1.2.bin";
const VAD_URL: &str = "https://huggingface.co/ggml-org/whisper-vad/resolve/main";

/// One download at a time, so two jobs never fetch the same file at once.
static DOWNLOAD_LOCK: Mutex<()> = Mutex::new(());

fn models_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("models");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Path of the whisper model, downloading it first if needed.
pub fn whisper(app: &AppHandle, task: &Task, job_id: &str, name: &str) -> Result<PathBuf, StepError> {
    if !WHISPER_MODELS.contains(&name) {
        return Err(format!("Unknown speech model \"{name}\". Pick one in Settings.").into());
    }
    let file = format!("ggml-{name}.bin");
    ensure(app, task, job_id, &file, &format!("{WHISPER_URL}/{file}"))
}

/// Path of the VAD model, downloading it first if needed.
/// The local AI model (llama.cpp GGUF): Qwen3 4B Instruct 2507, Q4_K_M
/// (2.5 GB, Apache 2.0). Small enough for 8 GB of memory, good at Spanish
/// and at following a JSON schema.
pub const LLM_FILE: &str = "Qwen3-4B-Instruct-2507-Q4_K_M.gguf";
const LLM_URL: &str = "https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/main";

/// The "high" local AI model: Qwen3 30B-A3B Instruct 2507, Q4_K_M
/// (18.6 GB, Apache 2.0). A mixture of experts: 30B of knowledge, ~3B used
/// per token, so it stays fast with part of it in a 10–12 GB graphics card
/// and the rest in RAM (llama.cpp fits it automatically).
pub const LLM_HIGH_FILE: &str = "Qwen3-30B-A3B-Instruct-2507-Q4_K_M.gguf";
const LLM_HIGH_URL: &str = "https://huggingface.co/unsloth/Qwen3-30B-A3B-Instruct-2507-GGUF/resolve/main";

/// The local AI model for `quality` ("standard" or "high").
pub fn llm(app: &AppHandle, task: &Task, job_id: &str, quality: &str) -> Result<PathBuf, StepError> {
    if quality == "high" {
        ensure(app, task, job_id, LLM_HIGH_FILE, &format!("{LLM_HIGH_URL}/{LLM_HIGH_FILE}"))
    } else {
        ensure(app, task, job_id, LLM_FILE, &format!("{LLM_URL}/{LLM_FILE}"))
    }
}

pub fn vad(app: &AppHandle, task: &Task, job_id: &str) -> Result<PathBuf, StepError> {
    ensure(app, task, job_id, VAD_FILE, &format!("{VAD_URL}/{VAD_FILE}"))
}

fn ensure(app: &AppHandle, task: &Task, job_id: &str, file: &str, url: &str) -> Result<PathBuf, StepError> {
    let path = models_dir(app)?.join(file);
    if path.is_file() {
        return Ok(path);
    }
    let _guard = DOWNLOAD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if path.is_file() {
        return Ok(path); // another job just finished it
    }
    let part = path.with_extension("bin.part");
    let result = fetch(app, task, job_id, url, &part);
    match result {
        Ok(()) => {
            fs::rename(&part, &path).map_err(|e| e.to_string())?;
            Ok(path)
        }
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

fn fetch(app: &AppHandle, task: &Task, job_id: &str, url: &str, dest: &PathBuf) -> Result<(), StepError> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .timeout(None) // a 1.6 GB file can take a while
        .build()
        .map_err(|e| e.to_string())?;
    let mut resp = client
        .get(url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("Could not download the model: {e}"))?;
    let total = resp.content_length();
    let mut out = File::create(dest).map_err(|e| e.to_string())?;

    let mut buf = vec![0u8; 256 * 1024];
    let mut done: u64 = 0;
    let started = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    loop {
        task.check()?;
        let n = resp
            .read(&mut buf)
            .map_err(|e| format!("The model download was interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        if last_emit.elapsed() >= Duration::from_millis(250) {
            last_emit = Instant::now();
            let speed = done as f64 / started.elapsed().as_secs_f64().max(0.001);
            let mut p = JobProgress::new(job_id, Stage::Model);
            p.downloaded_bytes = Some(done);
            p.total_bytes = total;
            p.speed = Some(speed);
            if let Some(t) = total.filter(|t| *t > 0) {
                p.percent = Some((done as f64 / t as f64 * 100.0).min(100.0));
                p.eta = Some((t.saturating_sub(done) as f64 / speed.max(1.0)) as u64);
            }
            p.emit(app);
        }
    }
    out.flush().map_err(|e| e.to_string())?;
    if let Some(t) = total {
        if done != t {
            return Err(format!("The model download is incomplete ({done} of {t} bytes).").into());
        }
    }
    Ok(())
}
