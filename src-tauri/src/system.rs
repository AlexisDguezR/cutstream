//! What this computer can do, and the settings that fit it.
//!
//! Detected once (and again on "Re-detect"): memory, cores, processor,
//! graphics card and the hardware video encoders that really work (each is
//! tried on a tiny test video: an encoder can be listed by ffmpeg and still
//! fail without the right card or driver). Settings left on "auto" resolve
//! from this (`effective`), so the same app suits an 8 GB laptop and a
//! gaming PC.

use serde::Serialize;
use std::process::Stdio;
use std::sync::Mutex;
use sysinfo::System;

use crate::settings::Settings;
use crate::tools;

const GB: f64 = 1024.0 * 1024.0 * 1024.0;

/// If memory can't be read, assume a tight machine: heavy steps then run
/// one at a time, which is always safe.
pub fn memory_gb() -> (f64, f64) {
    match System::new() {
        Ok(mut sys) => {
            sys.refresh_memory();
            (sys.total_memory() as f64 / GB, sys.available_memory() as f64 / GB)
        }
        Err(_) => (8.0, 1.0),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    pub name: String,
    /// "apple" | "nvidia" | "amd" | "intel" | "other"
    pub vendor: String,
    /// Dedicated video memory; `None` when shared with the system (Apple).
    pub memory_gb: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub memory_gb: f64,
    pub cores: usize,
    pub cpu: String,
    /// Apple Silicon Mac (fast shared-memory GPU for whisper and the AI).
    pub apple_silicon: bool,
    pub gpu: Option<Gpu>,
    /// Hardware H.264 encoders that passed a test encode, best first.
    pub encoders: Vec<String>,
    /// "low", "tight" or "ok": for warnings on modest machines.
    pub level: &'static str,
    /// What "auto" settings become on this computer.
    pub recommended: Recommended,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Recommended {
    /// "light" | "balanced" | "max"
    pub performance: String,
    /// An ffmpeg encoder: a hardware one, or "libx264".
    pub encoder: String,
    /// "standard" (4B) | "high" (30B)
    pub local_ai: String,
    pub whisper_model: String,
}

static CACHE: Mutex<Option<Info>> = Mutex::new(None);

/// The detected info (detected on first use; `redetect` refreshes it).
pub fn info() -> Info {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.get_or_insert_with(detect).clone()
}

pub fn redetect() -> Info {
    let fresh = detect();
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(fresh.clone());
    fresh
}

fn detect() -> Info {
    let (memory_gb, _) = memory_gb();
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let apple_silicon = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    let intel_mac = cfg!(target_os = "macos") && !apple_silicon;
    let cpu = cpu_name();
    let gpu = detect_gpu(apple_silicon, &cpu);
    let encoders = working_encoders();
    let level = level(memory_gb, cores, intel_mac);
    let recommended = recommend(memory_gb, cores, gpu.as_ref(), &encoders, level);
    Info { memory_gb: (memory_gb * 10.0).round() / 10.0, cores, cpu, apple_silicon, gpu, encoders, level, recommended }
}

fn level(memory_gb: f64, cores: usize, intel_mac: bool) -> &'static str {
    if memory_gb < 7.5 || cores < 4 || intel_mac {
        "low"
    } else if memory_gb < 12.0 {
        "tight"
    } else {
        "ok"
    }
}

fn recommend(memory_gb: f64, cores: usize, gpu: Option<&Gpu>, encoders: &[String], level: &str) -> Recommended {
    let vram = gpu.and_then(|g| g.memory_gb).unwrap_or(0.0);
    let nvidia = gpu.is_some_and(|g| g.vendor == "nvidia");
    let apple = gpu.is_some_and(|g| g.vendor == "apple");
    let performance = if level == "low" {
        "light"
    } else if memory_gb >= 24.0 && (cores >= 10 || vram >= 8.0) {
        "max"
    } else {
        "balanced"
    };
    // The 30B model (18.6 GB) needs room: a big graphics card plus RAM, or
    // a Mac with lots of shared memory.
    let local_ai = if (vram >= 10.0 && memory_gb >= 24.0) || (apple && memory_gb >= 36.0) { "high" } else { "standard" };
    // Full Large v3 is a bit more accurate on fast speech and practical
    // with a strong GPU; Turbo elsewhere; Small only on low-memory machines.
    let whisper_model = if nvidia && vram >= 8.0 {
        "large-v3"
    } else if memory_gb < 7.5 {
        "small"
    } else {
        "large-v3-turbo"
    };
    Recommended {
        performance: performance.into(),
        encoder: encoders.first().cloned().unwrap_or_else(|| "libx264".into()),
        local_ai: local_ai.into(),
        whisper_model: whisper_model.into(),
    }
}

/// The settings actually used: "auto" values resolved for this computer.
#[derive(Debug, Clone, PartialEq)]
pub struct Effective {
    pub performance: String,
    pub encoder: String,
    pub local_ai: String,
    pub whisper_model: String,
}

pub fn effective(s: &Settings) -> Effective {
    let r = info().recommended;
    let pick = |v: &str, auto: &str| if v.is_empty() || v == "auto" { auto.to_string() } else { v.to_string() };
    let encoder = match s.encoder.as_str() {
        "software" => "libx264".to_string(),
        // "hardware" with none working falls back to software.
        "hardware" => info().encoders.first().cloned().unwrap_or_else(|| "libx264".into()),
        _ => r.encoder.clone(),
    };
    Effective {
        performance: pick(&s.performance, &r.performance),
        encoder,
        local_ai: pick(&s.local_ai_quality, &r.local_ai),
        whisper_model: pick(&s.whisper_model, &r.whisper_model),
    }
}

fn cpu_name() -> String {
    if cfg!(target_os = "macos") {
        if let Some(name) = run("sysctl", &["-n", "machdep.cpu.brand_string"]) {
            return name;
        }
    }
    if let Ok(mut sys) = System::new() {
        sys.refresh_cpu_all();
        if let Some(c) = sys.cpus().first() {
            let brand = c.brand().trim();
            if !brand.is_empty() {
                return brand.to_string();
            }
        }
    }
    tr!("Unknown processor", "Procesador desconocido")
}

fn detect_gpu(apple_silicon: bool, cpu: &str) -> Option<Gpu> {
    if apple_silicon {
        // The GPU is part of the chip and shares the system memory.
        return Some(Gpu { name: format!("{cpu} GPU"), vendor: "apple".into(), memory_gb: None });
    }
    // NVIDIA's driver ships nvidia-smi on Windows and Linux.
    if let Some(line) = run("nvidia-smi", &["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"]) {
        if let Some((name, mib)) = line.lines().next().and_then(|l| l.rsplit_once(',')) {
            return Some(Gpu {
                name: name.trim().to_string(),
                vendor: "nvidia".into(),
                memory_gb: mib.trim().parse::<f64>().ok().map(|m| (m / 1024.0 * 10.0).round() / 10.0),
            });
        }
    }
    // Other cards (AMD, Intel) are detected through Windows with the
    // Windows build; until then, encoders below still find their video
    // engines.
    None
}

/// Hardware encoders that encode a tiny test video successfully.
fn working_encoders() -> Vec<String> {
    let Some(ffmpeg) = tools::find_ffmpeg_with_captions().or_else(|| tools::find_binary("ffmpeg")) else {
        return Vec::new();
    };
    let candidates: &[&str] = if cfg!(target_os = "macos") {
        &["h264_videotoolbox"]
    } else {
        &["h264_nvenc", "h264_qsv", "h264_amf"]
    };
    candidates
        .iter()
        .filter(|enc| {
            tools::command(&ffmpeg)
                .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=black:s=256x256:d=0.2"])
                .args(["-c:v", enc, "-f", "null", "-"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        })
        .map(|e| e.to_string())
        .collect()
}

/// Run a small system tool and return its trimmed output.
fn run(program: &str, args: &[&str]) -> Option<String> {
    let path = tools::find_binary(program).unwrap_or_else(|| std::path::PathBuf::from(program));
    let out = tools::command(&path).args(args).stderr(Stdio::null()).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !text.is_empty()).then_some(text)
}

/// ffmpeg arguments for an encoder at a quality preset ("standard",
/// "high" or "max"). Standard is about libx264 CRF 20 on every encoder
/// (VideoToolbox q60 measured equal on stream footage, with 42% less
/// processor time); high and max spend more bits and, in software, more
/// time.
pub fn encoder_args(encoder: &str, threads: usize, quality: &str) -> Vec<String> {
    let q = match quality {
        "max" => 2,
        "high" => 1,
        _ => 0,
    };
    let a: Vec<String> = match encoder {
        "h264_videotoolbox" => {
            let level = ["60", "70", "80"][q];
            vec!["-c:v", "h264_videotoolbox", "-q:v", level].into_iter().map(String::from).collect()
        }
        "h264_nvenc" => {
            let (preset, cq) = [("p5", "21"), ("p6", "19"), ("p7", "17")][q];
            let mut a: Vec<String> = ["-c:v", "h264_nvenc", "-preset", preset, "-tune", "hq", "-rc", "vbr", "-cq", cq, "-b:v", "0"]
                .into_iter()
                .map(String::from)
                .collect();
            if q > 0 {
                // Spends bits where the eye looks (flat areas, faces) and
                // plans ahead: supported by every NVENC that does H.264.
                a.extend(["-profile:v", "high", "-spatial-aq", "1", "-aq-strength", "8", "-rc-lookahead", "20", "-bf", "3"].map(String::from));
            }
            a
        }
        "h264_qsv" => {
            let gq = ["21", "19", "17"][q];
            vec!["-c:v", "h264_qsv", "-global_quality", gq].into_iter().map(String::from).collect()
        }
        "h264_amf" => {
            let (i, p) = [("20", "22"), ("18", "20"), ("16", "18")][q];
            vec!["-c:v", "h264_amf", "-quality", "quality", "-rc", "cqp", "-qp_i", i, "-qp_p", p]
                .into_iter()
                .map(String::from)
                .collect()
        }
        _ => {
            let (preset, crf) = [("veryfast", "20"), ("fast", "18"), ("medium", "16")][q];
            return ["-c:v", "libx264", "-preset", preset, "-crf", crf, "-threads"]
                .iter()
                .map(|s| s.to_string())
                .chain([threads.to_string()])
                .collect();
        }
    };
    a
}

/// Audio bitrate for a quality preset.
pub fn audio_bitrate(quality: &str) -> &'static str {
    if matches!(quality, "high" | "max") { "192k" } else { "160k" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu(vendor: &str, vram: Option<f64>) -> Gpu {
        Gpu { name: "x".into(), vendor: vendor.into(), memory_gb: vram }
    }

    #[test]
    fn rates_machines() {
        assert_eq!(level(8.0, 8, false), "tight");
        assert_eq!(level(16.0, 8, false), "ok");
        assert_eq!(level(4.0, 8, false), "low");
        assert_eq!(level(32.0, 2, false), "low");
        assert_eq!(level(16.0, 8, true), "low");
    }

    #[test]
    fn recommends_for_an_8gb_mac() {
        let r = recommend(8.0, 8, Some(&gpu("apple", None)), &["h264_videotoolbox".into()], "tight");
        assert_eq!(r.performance, "balanced");
        assert_eq!(r.encoder, "h264_videotoolbox");
        assert_eq!(r.local_ai, "standard");
        assert_eq!(r.whisper_model, "large-v3-turbo");
    }

    #[test]
    fn recommends_for_a_gaming_pc() {
        // i5-13600KF (20 threads), 32 GB, RTX 4070 (12 GB).
        let r = recommend(32.0, 20, Some(&gpu("nvidia", Some(12.0))), &["h264_nvenc".into()], "ok");
        assert_eq!(r.performance, "max");
        assert_eq!(r.encoder, "h264_nvenc");
        assert_eq!(r.local_ai, "high");
        assert_eq!(r.whisper_model, "large-v3");
    }

    #[test]
    fn recommends_for_a_weak_laptop() {
        let r = recommend(4.0, 4, None, &[], "low");
        assert_eq!(r.performance, "light");
        assert_eq!(r.encoder, "libx264");
        assert_eq!(r.whisper_model, "small");
    }

    #[test]
    fn encoder_args_cover_software_and_hardware() {
        assert_eq!(encoder_args("libx264", 4, "standard").last().unwrap(), "4");
        assert!(encoder_args("h264_nvenc", 4, "standard").contains(&"-cq".to_string()));
        assert!(!encoder_args("h264_videotoolbox", 4, "standard").contains(&"-threads".to_string()));
        // Standard keeps the settings clips were always rendered with.
        assert!(!encoder_args("h264_nvenc", 4, "standard").contains(&"-spatial-aq".to_string()));
        assert!(encoder_args("h264_nvenc", 4, "max").contains(&"p7".to_string()));
        assert!(encoder_args("libx264", 4, "high").contains(&"18".to_string()));
    }

    #[test]
    fn reads_memory() {
        let (total, available) = memory_gb();
        assert!(total > 1.0 && available > 0.0 && available <= total);
    }
}
