//! Speech models for whisper.cpp, downloaded on first use into the app data
//! dir (`models/`). Two files: the whisper model the user picked in Settings,
//! and the small Silero VAD model that skips non-speech (faster, and stops
//! whisper inventing text over music and game audio).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use crate::ctx::AppHandle;
#[cfg(feature = "gui")]
use crate::ctx::Manager;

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
        return Err(tr!("Unknown speech model \"{name}\". Pick one in Settings.", "Modelo de voz desconocido \"{name}\". Elige uno en Ajustes.").into());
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

const NANOTRACK_URL: &str =
    "https://raw.githubusercontent.com/HonglinChu/SiamTrackers/refs/heads/master/NanoTrack/models/nanotrackv3";
const NANOTRACK_BACKBONE_FILE: &str = "nanotrack_backbone.onnx";
const NANOTRACK_HEAD_FILE: &str = "nanotrack_head.onnx";

/// Paths of the NanoTrack v2 ONNX backbone & head models (~1.7 MB total),
/// downloaded once into `models/` on first AI track use.
pub fn nanotrack(app: &AppHandle) -> Result<(PathBuf, PathBuf), String> {
    let backbone = ensure_direct(
        app,
        NANOTRACK_BACKBONE_FILE,
        &format!("{NANOTRACK_URL}/{NANOTRACK_BACKBONE_FILE}"),
    )?;
    let head = ensure_direct(
        app,
        NANOTRACK_HEAD_FILE,
        &format!("{NANOTRACK_URL}/{NANOTRACK_HEAD_FILE}"),
    )?;
    Ok((backbone, head))
}

fn ensure_direct(app: &AppHandle, file: &str, url: &str) -> Result<PathBuf, String> {
    let path = models_dir(app)?.join(file);
    if path.is_file() {
        return Ok(path);
    }
    let _guard = DOWNLOAD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if path.is_file() {
        return Ok(path);
    }
    let part = path.with_extension("onnx.part");
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;
    let mut resp = client
        .get(url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| tr!("Could not download tracking model: {e}", "No se pudo descargar el modelo de seguimiento: {e}"))?;
    let mut out = File::create(&part).map_err(|e| e.to_string())?;
    if let Err(e) = std::io::copy(&mut resp, &mut out) {
        let _ = fs::remove_file(&part);
        return Err(tr!("The tracking model download was interrupted: {e}", "La descarga del modelo de seguimiento se interrumpió: {e}"));
    }
    drop(out);
    fs::rename(&part, &path).map_err(|e| e.to_string())?;
    Ok(path)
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
    let result = fetch(app, task, job_id, url, &part, None);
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

/// On Windows with an NVIDIA GPU, download the CUDA build of `whisper-cli`
/// once into `<app data>/tools/whisper-cli-cuda/` so transcription runs on
/// the GPU instead of CPU (keeping the installer small for everyone else).
#[cfg(not(windows))]
pub fn whisper_cuda(_app: &AppHandle, _task: &Task, _job_id: &str) -> Result<Option<PathBuf>, StepError> {
    Ok(None)
}

#[cfg(windows)]
pub fn whisper_cuda(app: &AppHandle, task: &Task, job_id: &str) -> Result<Option<PathBuf>, StepError> {
    const TAG: &str = "b5907";
    const URL: &str = "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-win-cuda-12.4.0-x64.zip";

    if !crate::system::info().gpu.as_ref().is_some_and(|g| g.vendor == "nvidia") {
        return Ok(None);
    }
    let tools_dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("tools");
    let dir = tools_dir.join("whisper-cli-cuda");
    let exe = dir.join("whisper-cli.exe");
    let marker = dir.join(".version");
    let ready = || exe.is_file() && fs::read_to_string(&marker).ok().as_deref() == Some(TAG);
    if ready() {
        return Ok(Some(exe));
    }

    let _guard = DOWNLOAD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if ready() {
        return Ok(Some(exe));
    }
    fs::create_dir_all(&tools_dir).map_err(|e| e.to_string())?;
    let zip_part = tools_dir.join("whisper-cli-cuda.zip.part");
    let staging = tools_dir.join("whisper-cli-cuda-new");
    let _ = fs::remove_dir_all(&staging);

    let dl = fetch(
        app,
        task,
        job_id,
        URL,
        &zip_part,
        Some(&tr!("Downloading NVIDIA GPU support for transcription", "Descargando el soporte de GPU NVIDIA para transcribir")),
    );
    if let Err(e) = dl {
        let _ = fs::remove_file(&zip_part);
        return Err(e);
    }

    let extracted = extract_whisper_cuda(&zip_part, &staging);
    let _ = fs::remove_file(&zip_part);
    let staged_exe = match extracted {
        Ok(p) => p,
        Err(e) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(e.into());
        }
    };
    // Smoke-check that the CUDA DLLs load on this driver before swapping in.
    let ok = crate::tools::command(&staged_exe)
        .arg("--help")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        let _ = fs::remove_dir_all(&staging);
        return Err(tr!("CUDA whisper-cli could not start on this driver.", "whisper-cli con CUDA no pudo iniciar con este controlador.").into());
    }
    let _ = fs::write(staging.join(".version"), TAG);
    let old = tools_dir.join("whisper-cli-cuda-old");
    let _ = fs::remove_dir_all(&old);
    if dir.exists() {
        let _ = fs::rename(&dir, &old);
    }
    if let Err(e) = fs::rename(&staging, &dir) {
        let _ = fs::rename(&old, &dir);
        let _ = fs::remove_dir_all(&staging);
        return Err(e.to_string().into());
    }
    let _ = fs::remove_dir_all(&old);
    Ok(Some(exe))
}

/// Extract `whisper-cli.exe` and the runtime DLLs (skipping SDL2 and other
/// example binaries) flat into `dest`.
#[cfg(any(windows, test))]
fn extract_whisper_cuda(zip_path: &std::path::Path, dest: &std::path::Path) -> Result<PathBuf, String> {
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let file = File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| tr!("Invalid CUDA zip: {e}", "El zip de CUDA no es válido: {e}"))?;
    let mut found_exe = None;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let Some(name) = entry.enclosed_name().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        let keep = lower == "whisper-cli.exe" || (lower.ends_with(".dll") && lower != "sdl2.dll");
        if !keep {
            continue;
        }
        let target = dest.join(&name);
        let mut out = File::create(&target).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        if lower == "whisper-cli.exe" {
            found_exe = Some(target);
        }
    }
    found_exe.ok_or_else(|| tr!("whisper-cli.exe was not found in the CUDA archive.", "No se encontró whisper-cli.exe en el archivo de CUDA.").into())
}

fn fetch(
    app: &AppHandle,
    task: &Task,
    job_id: &str,
    url: &str,
    dest: &PathBuf,
    detail: Option<&str>,
) -> Result<(), StepError> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .timeout(None) // a 1.6 GB file can take a while
        .build()
        .map_err(|e| e.to_string())?;
    let mut resp = client
        .get(url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| tr!("Could not download the model: {e}", "No se pudo descargar el modelo: {e}"))?;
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
            .map_err(|e| tr!("The model download was interrupted: {e}", "La descarga del modelo se interrumpió: {e}"))?;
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
            p.detail = detail.map(String::from);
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
            return Err(tr!("The model download is incomplete ({done} of {t} bytes).", "La descarga del modelo está incompleta ({done} de {t} bytes).").into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_only_whisper_cli_and_runtime_dlls() {
        let dir = std::env::temp_dir().join(format!("cutstream-cuda-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("cuda.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut w = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            for name in [
                "Release/whisper-cli.exe",
                "Release/whisper.dll",
                "Release/ggml-cuda.dll",
                "Release/cublas64_12.dll",
                "Release/SDL2.dll",
                "Release/whisper-bench.exe",
            ] {
                w.start_file(name, opts).unwrap();
                w.write_all(b"stub").unwrap();
            }
            w.finish().unwrap();
        }
        let out = dir.join("out");
        let exe = extract_whisper_cuda(&zip_path, &out).unwrap();
        assert_eq!(exe, out.join("whisper-cli.exe"));
        assert!(out.join("whisper-cli.exe").is_file());
        assert!(out.join("whisper.dll").is_file());
        assert!(out.join("ggml-cuda.dll").is_file());
        assert!(out.join("cublas64_12.dll").is_file());
        assert!(!out.join("SDL2.dll").exists());
        assert!(!out.join("whisper-bench.exe").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
