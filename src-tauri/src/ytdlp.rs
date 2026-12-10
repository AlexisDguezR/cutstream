//! Keeping yt-dlp up to date. Twitch, YouTube and Kick change often and
//! break older yt-dlp versions, so the copy bundled with the app goes stale
//! within weeks.
//!
//! The bundled copy can't be replaced (inside the signed app, maybe in a
//! read-only folder), so a newer release is downloaded into the app data
//! folder's `tools/yt-dlp/`, and `tools::find_binary("yt-dlp")` uses it
//! first. It's checked against yt-dlp's published SHA-256 and run once
//! before it replaces anything.
//!
//! Both copies are yt-dlp's unpacked build (the program plus `_internal/`):
//! the single-file build unpacks itself on every run, about 7 s on a Mac,
//! against a fraction of a second.
//!
//! Checked at most once a day in the background (Settings → Tools can turn
//! that off), right away from Settings, and after a yt-dlp failure, when a
//! new release is often the fix.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::tools;

const REPO: &str = "yt-dlp/yt-dlp";
/// Automatic checks: at most this often.
const DAILY: Duration = Duration::from_secs(24 * 60 * 60);
/// Checks after a failure: at most this often.
const AFTER_FAILURE: Duration = Duration::from_secs(10 * 60);
const MAX_BYTES: u64 = 200 * 1024 * 1024;

/// The release file for this computer: the unpacked build, zipped.
const ASSET: &str = if cfg!(target_os = "macos") {
    "yt-dlp_macos.zip"
} else if cfg!(windows) {
    "yt-dlp_win.zip"
} else {
    "yt-dlp_linux.zip"
};
/// The program in it, renamed to `exe_name()` once unpacked.
const PROGRAM: &str = if cfg!(target_os = "macos") {
    "yt-dlp_macos"
} else if cfg!(windows) {
    "yt-dlp.exe"
} else {
    "yt-dlp_linux"
};

static DIR: OnceLock<PathBuf> = OnceLock::new();
/// One check at a time.
static BUSY: Mutex<()> = Mutex::new(());
static LAST_FAILURE_CHECK: Mutex<Option<Instant>> = Mutex::new(None);

/// Where updates go (the app data folder's `tools/`). Set at startup.
pub fn init(dir: PathBuf) {
    let _ = DIR.set(dir);
}

fn exe_name() -> &'static str {
    if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" }
}

/// The downloaded update, if there is one: `<tools>/yt-dlp/yt-dlp(.exe)`.
pub fn updated_path() -> Option<PathBuf> {
    DIR.get().map(|d| d.join("yt-dlp").join(exe_name())).filter(|p| p.is_file())
}

fn remove(path: &Path) {
    let _ = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    /// Unix seconds of the last check.
    checked_at: u64,
}

fn state_path() -> Option<PathBuf> {
    DIR.get().map(|d| d.join("yt-dlp.json"))
}

fn load_state() -> State {
    state_path().and_then(|p| fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// "2026.12.06" (or a nightly's "2026.12.06.233016") as numbers to compare.
fn parse_version(v: &str) -> Vec<u64> {
    v.trim().split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

fn version_of(path: &Path) -> Option<String> {
    tools::cached_version(path, &["--version"], || version_now(path))
}

fn version_now(path: &Path) -> Option<String> {
    let out = tools::command(path).arg("--version").output().ok()?;
    let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !v.is_empty()).then_some(v)
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    UpToDate(String),
    Updated(String),
    /// Checked recently; nothing done.
    Skipped,
}

impl Outcome {
    pub fn message(&self) -> String {
        match self {
            Outcome::UpToDate(v) => tr!("yt-dlp is up to date ({v}).", "yt-dlp está al día ({v})."),
            Outcome::Updated(v) => tr!("yt-dlp updated to {v}.", "yt-dlp se actualizó a {v}."),
            Outcome::Skipped => tr!("yt-dlp was checked recently.", "yt-dlp se revisó hace poco."),
        }
    }
}

fn http() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent("CutStream")
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())
}

/// The newest release's version (its tag).
fn latest(client: &reqwest::blocking::Client) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
    }
    let r: Release = client
        .get(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.json())
        .map_err(|e| tr!("Couldn't check for a new yt-dlp: {e}", "No se pudo buscar un yt-dlp nuevo: {e}"))?;
    Ok(r.tag_name)
}

fn get_bytes(client: &reqwest::blocking::Client, url: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    client
        .get(url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| tr!("Couldn't download yt-dlp: {e}", "No se pudo descargar yt-dlp: {e}"))?
        .take(MAX_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| tr!("Couldn't download yt-dlp: {e}", "No se pudo descargar yt-dlp: {e}"))?;
    Ok(bytes)
}

/// The SHA-256 of `ASSET` in a release's SHA2-256SUMS file.
fn expected_sum(sums: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        let (sum, name) = (parts.next()?, parts.next()?);
        (name.trim_start_matches('*') == ASSET).then(|| sum.to_lowercase())
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Download, check and install release `tag`.
fn install(client: &reqwest::blocking::Client, dir: &Path, tag: &str) -> Result<(), String> {
    let base = format!("https://github.com/{REPO}/releases/download/{tag}");
    let sums = String::from_utf8(get_bytes(client, &format!("{base}/SHA2-256SUMS"))?).map_err(|e| e.to_string())?;
    let want = expected_sum(&sums).ok_or_else(|| tr!("yt-dlp's checksums don't list this computer's file.", "Las sumas de verificación de yt-dlp no incluyen el archivo de esta computadora."))?;
    let bytes = get_bytes(client, &format!("{base}/{ASSET}"))?;
    if sha256_hex(&bytes) != want {
        return Err(tr!("The downloaded yt-dlp didn't match its checksum, so it wasn't used.", "El yt-dlp descargado no coincidió con su suma de verificación, así que no se usó."));
    }
    let new = dir.join("yt-dlp-new");
    remove(&new);
    let result = unpack(&bytes, &new).and_then(|()| replace(dir, &new));
    remove(&new);
    result
}

/// Unpack the release into `new` and check that it runs.
fn unpack(bytes: &[u8], new: &Path) -> Result<(), String> {
    fs::create_dir_all(new).map_err(|e| tr!("Couldn't save yt-dlp: {e}", "No se pudo guardar yt-dlp: {e}"))?;
    zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .and_then(|mut z| z.extract(new))
        .map_err(|e| tr!("Couldn't unpack yt-dlp: {e}", "No se pudo descomprimir yt-dlp: {e}"))?;
    let exe = new.join(exe_name());
    if PROGRAM != exe_name() {
        fs::rename(new.join(PROGRAM), &exe).map_err(|e| tr!("Couldn't unpack yt-dlp: {e}", "No se pudo descomprimir yt-dlp: {e}"))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    match version_of(&exe) {
        Some(_) => Ok(()),
        None => Err(tr!("The new yt-dlp didn't start, so the current one stays.", "El yt-dlp nuevo no arrancó, así que se queda el actual.")),
    }
}

/// Put the folder `new` in place of `<dir>/yt-dlp`, keeping the current
/// one if that fails.
fn replace(dir: &Path, new: &Path) -> Result<(), String> {
    let current = dir.join("yt-dlp");
    let old = dir.join("yt-dlp-old");
    remove(&old);
    if current.exists() {
        fs::rename(&current, &old).map_err(|e| tr!("Couldn't replace yt-dlp (is it downloading something?): {e}", "No se pudo reemplazar yt-dlp (¿está descargando algo?): {e}"))?;
    }
    if let Err(e) = fs::rename(new, &current) {
        let _ = fs::rename(&old, &current);
        return Err(tr!("Couldn't replace yt-dlp: {e}", "No se pudo reemplazar yt-dlp: {e}"));
    }
    remove(&old);
    Ok(())
}

/// Look for a newer yt-dlp and install it. Without `force`, only if the
/// last check was more than `min_gap` ago.
fn check(force: bool, min_gap: Duration) -> Result<Outcome, String> {
    let dir = DIR.get().ok_or_else(|| tr!("The tools folder isn't set up.", "La carpeta de herramientas no está configurada."))?;
    let _one = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    if !force && now().saturating_sub(load_state().checked_at) < min_gap.as_secs() {
        return Ok(Outcome::Skipped);
    }
    let client = http()?;
    let tag = latest(&client)?;
    if let Some(p) = state_path() {
        let _ = fs::create_dir_all(dir);
        let _ = fs::write(p, serde_json::to_string(&State { checked_at: now() }).unwrap_or_default());
    }
    let current = tools::find_binary("yt-dlp").and_then(|p| version_of(&p));
    if current.as_deref().is_some_and(|c| parse_version(c) >= parse_version(&tag)) {
        return Ok(Outcome::UpToDate(current.unwrap_or(tag)));
    }
    install(&client, dir, &tag)?;
    Ok(Outcome::Updated(tag))
}

/// Settings → Tools → Check for update.
pub fn check_now() -> Result<Outcome, String> {
    check(true, Duration::ZERO)
}

/// After yt-dlp failed: a new release is often the fix. True when one was
/// installed, so the caller should try again.
pub fn update_after_failure() -> bool {
    {
        let mut last = LAST_FAILURE_CHECK.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < AFTER_FAILURE) {
            return false;
        }
        *last = Some(Instant::now());
    }
    matches!(check(true, Duration::ZERO), Ok(Outcome::Updated(_)))
}

/// At startup, in the background: drop a downloaded copy that's no newer
/// than the bundled one (the app was updated since), the daily check, then
/// every tool's version for Settings → Tools.
pub fn startup(auto_update: bool) {
    std::thread::spawn(move || {
        if let Some(dir) = DIR.get() {
            // Left by an interrupted update, and the single-file update
            // saved before (now a folder).
            for leftover in ["yt-dlp-new", "yt-dlp-old", "yt-dlp-new.exe", exe_name()] {
                let p = dir.join(leftover);
                if leftover != "yt-dlp" || p.is_file() {
                    remove(&p);
                }
            }
        }
        if let Some(updated) = updated_path() {
            let theirs = version_of(&updated);
            let bundled = tools::bundled_binary("yt-dlp").and_then(|p| version_of(&p));
            let stale = match (&theirs, &bundled) {
                (None, _) => true,
                (Some(t), Some(b)) => parse_version(b) >= parse_version(t),
                _ => false,
            };
            if stale {
                if let Some(folder) = updated.parent() {
                    remove(folder);
                }
            }
        }
        if auto_update {
            if let Err(e) = check(false, DAILY) {
                log::warn!("yt-dlp update: {e}");
            }
        }
        // Read every tool's version now, so Settings → Tools opens at once.
        tools::check_all();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_dates() {
        assert!(parse_version("2026.12.06") > parse_version("2026.11.30"));
        assert!(parse_version("2027.01.02") > parse_version("2026.12.31"));
        assert!(parse_version("2026.12.06.233016") > parse_version("2026.12.06"));
        assert_eq!(parse_version(" 2026.12.06\n"), parse_version("2026.12.06"));
    }

    #[test]
    fn finds_this_computers_checksum() {
        let sums = format!("aaa  yt-dlp\nBBB  {ASSET}\nccc  yt-dlp_linux_aarch64.zip\n");
        assert_eq!(expected_sum(&sums).as_deref(), Some("bbb"));
        assert_eq!(expected_sum("aaa  other\n"), None);
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn replace_swaps_the_folder() {
        let dir = std::env::temp_dir().join(format!("cutstream-ytdlp-swap-{}", std::process::id()));
        let new = dir.join("yt-dlp-new");
        fs::create_dir_all(dir.join("yt-dlp")).unwrap();
        fs::write(dir.join("yt-dlp").join("old"), "").unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(new.join("new"), "").unwrap();
        replace(&dir, &new).unwrap();
        assert!(dir.join("yt-dlp").join("new").is_file());
        assert!(!dir.join("yt-dlp").join("old").exists());
        assert!(!new.exists() && !dir.join("yt-dlp-old").exists());
        let _ = fs::remove_dir_all(dir);
    }

    /// Against GitHub: `cargo test live_ytdlp -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_ytdlp_update() {
        let dir = std::env::temp_dir().join(format!("cutstream-ytdlp-{}", std::process::id()));
        let client = http().unwrap();
        let tag = latest(&client).unwrap();
        println!("latest: {tag}");
        install(&client, &dir, &tag).unwrap();
        let v = version_of(&dir.join("yt-dlp").join(exe_name())).unwrap();
        println!("installed: {v}");
        assert_eq!(parse_version(&v), parse_version(&tag));
        let _ = fs::remove_dir_all(dir);
    }
}
