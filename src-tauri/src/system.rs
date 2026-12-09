//! What this computer can handle: memory (total and free now) and cores,
//! for running heavy steps side by side safely and for warning on modest
//! machines.

use serde::Serialize;
use sysinfo::System;

const GB: f64 = 1024.0 * 1024.0 * 1024.0;

/// (total, available) memory in GB.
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
pub struct Info {
    pub memory_gb: f64,
    pub cores: usize,
    /// Apple Silicon Mac (fast on-chip GPU for whisper and the AI model).
    pub apple_silicon: bool,
    /// "ok", "tight" (works; keep other big apps closed during heavy steps)
    /// or "low" (heavy steps will be slow and the computer may lag).
    pub level: &'static str,
}

pub fn info() -> Info {
    let (memory_gb, _) = memory_gb();
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let apple_silicon = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    let intel_mac = cfg!(target_os = "macos") && !apple_silicon;
    let level = level(memory_gb, cores, intel_mac);
    Info { memory_gb: (memory_gb * 10.0).round() / 10.0, cores, apple_silicon, level }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_machines() {
        assert_eq!(level(8.0, 8, false), "tight");
        assert_eq!(level(16.0, 8, false), "ok");
        assert_eq!(level(4.0, 8, false), "low");
        assert_eq!(level(32.0, 2, false), "low");
        assert_eq!(level(16.0, 8, true), "low");
    }

    #[test]
    fn reads_memory() {
        let (total, available) = memory_gb();
        assert!(total > 1.0 && available > 0.0 && available <= total);
    }
}
