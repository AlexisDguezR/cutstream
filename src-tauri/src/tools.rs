//! Locating the external programs CutStream drives: ffmpeg, yt-dlp,
//! whisper.cpp and llama.cpp.
//!
//! Lookup order: the copies shipped inside the app (see `bundled`), then the
//! user's PATH, then common Homebrew / system folders. Apps launched from
//! Finder don't inherit the shell PATH, so the fallback folders matter; they
//! are what a development build uses before `scripts/fetch-tools.sh` has run.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    /// Stable id used by the frontend ("ffmpeg", "ytdlp", "whisper").
    pub id: &'static str,
    /// Human-readable name.
    pub name: &'static str,
    /// What the tool does in the pipeline.
    pub purpose: String,
    pub path: Option<String>,
    pub version: Option<String>,
    /// What to do if it's missing.
    pub install_hint: String,
    /// A problem with the installed tool, e.g. FFmpeg without caption support.
    pub warning: Option<String>,
}

struct ToolSpec {
    id: &'static str,
    name: &'static str,
    purpose: &'static str,
    binary: &'static str,
    version_args: &'static [&'static str],
    /// Homebrew formula, for development builds without the bundled tools.
    install_hint: &'static str,
}

const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        id: "ffmpeg",
        name: "FFmpeg",
        purpose: "Cuts clips, crops to 9:16 and burns in subtitles",
        binary: "ffmpeg",
        version_args: &["-version"],
        install_hint: "ffmpeg-full",
    },
    ToolSpec {
        id: "ytdlp",
        name: "yt-dlp",
        purpose: "Downloads VODs from Twitch, YouTube, Kick and more",
        binary: "yt-dlp",
        version_args: &["--version"],
        install_hint: "yt-dlp",
    },
    ToolSpec {
        id: "whisper",
        name: "whisper.cpp",
        purpose: "Transcribes speech with word-level timestamps",
        binary: "whisper-cli",
        version_args: &["--version"],
        install_hint: "whisper-cpp",
    },
    ToolSpec {
        id: "llama",
        name: "llama.cpp",
        purpose: "Runs the free local AI that picks and titles clips (optional)",
        binary: "llama-server",
        version_args: &["--version"],
        install_hint: "llama.cpp",
    },
];

const FALLBACK_DIRS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"];

/// Homebrew's standard `ffmpeg` is built without libass, so it can't burn in
/// captions; the keg-only `ffmpeg-full` can. The bundled build has it.
const FFMPEG_FULL_DIRS: &[&str] = &["/opt/homebrew/opt/ffmpeg-full/bin", "/usr/local/opt/ffmpeg-full/bin"];

/// Remembers an ffmpeg that has caption support (only successes, so
/// installing one while the app runs is picked up).
static CAPTION_FFMPEG: Mutex<Option<PathBuf>> = Mutex::new(None);

/// An ffmpeg that can burn in ASS captions (has the `ass` filter).
pub fn find_ffmpeg_with_captions() -> Option<PathBuf> {
    if let Some(p) = CAPTION_FFMPEG.lock().unwrap().clone() {
        return Some(p);
    }
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let candidates = find_binary("ffmpeg")
        .into_iter()
        .chain(FFMPEG_FULL_DIRS.iter().map(|d| PathBuf::from(d).join(exe)).filter(|p| p.is_file()));
    for path in candidates {
        if has_ass_filter(&path) {
            *CAPTION_FFMPEG.lock().unwrap() = Some(path.clone());
            return Some(path);
        }
    }
    None
}

fn has_ass_filter(path: &Path) -> bool {
    command(path)
        .args(["-hide_banner", "-filters"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l.split_whitespace().nth(1) == Some("ass")))
        .unwrap_or(false)
}

fn exe_name(binary: &str) -> String {
    if cfg!(windows) { format!("{binary}.exe") } else { binary.to_string() }
}

/// The copy shipped inside the app. macOS: a sidecar next to the app's own
/// program (`CutStream.app/Contents/MacOS`), except yt-dlp, a folder in
/// `Contents/Resources/tools/yt-dlp/` (its unpacked build). Windows:
/// `tools/<binary>/` next to `cutstream.exe`, one folder per tool because
/// whisper.cpp and llama.cpp each bring their own, different, `ggml.dll` and
/// `llama.dll`. A development build finds resources in `target/debug/tools/`.
fn bundled(binary: &str) -> Option<PathBuf> {
    let exe = exe_name(binary);
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    // macOS resources: CutStream.app/Contents/Resources/tools/<binary>/.
    let resources = dir.parent().map(|c| c.join("Resources").join("tools").join(binary).join(&exe));
    [Some(dir.join(&exe)), Some(dir.join("tools").join(binary).join(&exe)), resources]
        .into_iter()
        .flatten()
        .find(|p| p.is_file())
}

/// What a tool does, in the UI's language.
fn purpose(spec: &ToolSpec) -> String {
    if !crate::i18n::spanish() {
        return spec.purpose.to_string();
    }
    match spec.id {
        "ffmpeg" => "Corta los clips, los recorta a 9:16 e incrusta los subtítulos",
        "ytdlp" => "Descarga VODs de Twitch, YouTube, Kick y más",
        "whisper" => "Transcribe la voz con tiempos palabra por palabra",
        "llama" => "Ejecuta la IA local gratuita que elige y titula los clips (opcional)",
        _ => spec.purpose,
    }
    .to_string()
}

/// What to tell the user when a tool can't be found.
pub fn missing(binary: &str) -> String {
    let spec = TOOLS.iter().find(|t| t.binary == binary);
    let name = spec.map_or(binary, |t| t.name);
    tr!("{name} is missing. {}", "Falta {name}. {}", fix_hint(spec.map_or(binary, |t| t.install_hint)))
}

/// What to tell the user when no FFmpeg can draw captions.
pub fn no_captions() -> String {
    tr!("This FFmpeg can't burn in captions. {}", "Este FFmpeg no puede incrustar subtítulos. {}", fix_hint("ffmpeg-full"))
}

/// A released app ships every tool, so a missing one means a damaged
/// install. A development build uses the ones installed on the computer.
fn fix_hint(formula: &str) -> String {
    if cfg!(target_os = "linux") {
        // No bundled tools on Linux: the CLI uses the system's.
        let apt = match formula {
            "ffmpeg-full" => "ffmpeg",
            "whisper-cpp" => "whisper.cpp (build it, or set CUTSTREAM_WHISPER_CLI)",
            other => other,
        };
        tr!(
            "Install it (for example: sudo apt install {apt}), or set CUTSTREAM_<TOOL> to its path. See the CLI section of the README.",
            "Instálalo (por ejemplo: sudo apt install {apt}) o apunta CUTSTREAM_<TOOL> a su ruta. Mira la sección de la CLI en el README."
        )
    } else if cfg!(debug_assertions) {
        tr!("Run scripts/fetch-tools.sh, or: brew install {formula}", "Ejecuta scripts/fetch-tools.sh, o: brew install {formula}")
    } else {
        tr!("Reinstall CutStream to restore it.", "Reinstala CutStream para recuperarlo.")
    }
}

/// The copy shipped inside the app, ignoring updates and installed ones.
pub fn bundled_binary(binary: &str) -> Option<PathBuf> {
    bundled(binary)
}

/// Find a binary by name. Returns its absolute path. yt-dlp: a newer
/// release downloaded by `ytdlp.rs` comes first.
pub fn find_binary(binary: &str) -> Option<PathBuf> {
    // An explicit path wins: `CUTSTREAM_FFMPEG`, `CUTSTREAM_YT_DLP`,
    // `CUTSTREAM_WHISPER_CLI`, `CUTSTREAM_LLAMA_SERVER`. This is how the
    // headless CLI on Linux points at tools installed outside PATH.
    let env = format!("CUTSTREAM_{}", binary.to_uppercase().replace('-', "_"));
    if let Ok(path) = std::env::var(&env) {
        let path = PathBuf::from(path.trim());
        if path.is_file() {
            return Some(path);
        }
    }
    if binary == "yt-dlp" {
        if let Some(p) = crate::ytdlp::updated_path() {
            return Some(p);
        }
    }
    if let Some(p) = bundled(binary) {
        return Some(p);
    }
    if let Ok(p) = which::which(binary) {
        return Some(p);
    }
    let exe = exe_name(binary);
    FALLBACK_DIRS
        .iter()
        .map(|d| PathBuf::from(d).join(&exe))
        .find(|p| p.is_file())
}

/// A `Command` for an external tool. On Windows it doesn't flash a console window.
pub fn command(path: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Tie a started helper (whisper, ffmpeg, yt-dlp, llama-server) to CutStream:
/// on Windows it goes into a job object that ends it, and whatever it starts
/// later, when CutStream closes, even from Task Manager. Only helpers go in:
/// CutStream itself stays out, so a browser or Explorer window it opens
/// stays open. Elsewhere nothing to do (helpers are ended on cancel and quit).
pub fn contain(child: &std::process::Child) {
    #[cfg(windows)]
    win_job::assign(child);
    #[cfg(not(windows))]
    let _ = child;
}

#[cfg(windows)]
mod win_job {
    use std::os::windows::io::AsRawHandle;
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    /// The job's handle (0 if it couldn't be made). Never closed: Windows
    /// closes it when CutStream's process ends, which ends the helpers.
    static JOB: OnceLock<usize> = OnceLock::new();

    fn job() -> Option<usize> {
        let handle = *JOB.get_or_init(|| unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return 0;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of_val(&info) as u32,
            );
            if ok == 0 {
                CloseHandle(job);
                return 0;
            }
            job as usize
        });
        (handle != 0).then_some(handle)
    }

    pub fn assign(child: &std::process::Child) {
        if let Some(job) = job() {
            // A failure leaves the helper as before: ended on cancel and quit.
            unsafe { AssignProcessToJobObject(job as _, child.as_raw_handle() as _) };
        }
    }
}

/// Performance mode in use (Settings → Performance, "auto" resolved):
/// 0 balanced, 1 light ("Keep my computer fast"), 2 max. Set at startup
/// and whenever settings are saved.
static MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_performance(mode: &str) {
    let m = match mode {
        "light" => 1,
        "max" => 2,
        _ => 0,
    };
    MODE.store(m, std::sync::atomic::Ordering::Relaxed);
}

/// Heavy steps should stay small: 2 cores, one at a time, lowest priority.
pub fn light() -> bool {
    MODE.load(std::sync::atomic::Ordering::Relaxed) == 1
}

fn max_speed() -> bool {
    MODE.load(std::sync::atomic::Ordering::Relaxed) == 2
}

/// Cores a heavy program may use: two in light mode, all but two when
/// balanced, all of them at max speed.
pub fn heavy_threads() -> usize {
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    if light() {
        2
    } else if max_speed() {
        cores.clamp(2, 16)
    } else {
        cores.saturating_sub(2).clamp(2, 12)
    }
}

/// A `Command` for heavy work (whisper, ffmpeg encoding, the AI model) at
/// lower priority, so the computer stays responsive: other apps get the
/// processor first, the work uses what's left. Unix runs it through `nice`
/// (which replaces itself with the program, so killing it still works);
/// Windows uses the below-normal priority class.
pub fn heavy_command(path: &Path) -> Command {
    #[cfg(unix)]
    {
        if let Some(nice) = ["/usr/bin/nice", "/bin/nice"].iter().map(Path::new).find(|p| p.is_file()) {
            let mut cmd = Command::new(nice);
            // 19 is the lowest priority: only spare processor time. Max
            // speed runs at normal priority.
            if max_speed() {
                return command(path);
            }
            cmd.args(["-n", if light() { "19" } else { "10" }]).arg(path);
            return cmd;
        }
        command(path)
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        const IDLE_PRIORITY_CLASS: u32 = 0x0000_0040;
        const NORMAL_PRIORITY_CLASS: u32 = 0x0000_0020;
        let priority = if light() {
            IDLE_PRIORITY_CLASS
        } else if max_speed() {
            NORMAL_PRIORITY_CLASS
        } else {
            BELOW_NORMAL_PRIORITY_CLASS
        };
        let mut cmd = Command::new(path);
        cmd.creation_flags(CREATE_NO_WINDOW | priority);
        cmd
    }
}

/// Versions already read, by file and arguments. A file's size and
/// modified time tell when it changed. yt-dlp's macOS build takes about 7 s
/// to start (it unpacks itself each run), so each file is asked only once.
type VersionKey = (PathBuf, String, u64, Option<std::time::SystemTime>);
static VERSIONS: Mutex<Vec<(VersionKey, String)>> = Mutex::new(Vec::new());

/// `read`'s answer for this file, remembered while the file is unchanged.
/// Failures aren't remembered.
pub fn cached_version(path: &Path, args: &[&str], read: impl FnOnce() -> Option<String>) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let key = (path.to_path_buf(), args.join(" "), meta.len(), meta.modified().ok());
    if let Some((_, v)) = VERSIONS.lock().unwrap().iter().find(|(k, _)| *k == key) {
        return Some(v.clone());
    }
    let v = read()?;
    let mut cache = VERSIONS.lock().unwrap();
    cache.retain(|(k, _)| k.0 != key.0 || k.1 != key.1);
    cache.push((key, v.clone()));
    Some(v)
}

fn read_version(path: &Path, args: &[&str]) -> Option<String> {
    cached_version(path, args, || read_version_now(path, args))
}

fn read_version_now(path: &Path, args: &[&str]) -> Option<String> {
    let out = command(path).args(args).output().ok()?;
    let text = if out.stdout.is_empty() { out.stderr } else { out.stdout };
    String::from_utf8_lossy(&text)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(80).collect())
}

/// Every tool's status, checked side by side (yt-dlp is slow to start).
pub fn check_all() -> Vec<ToolStatus> {
    std::thread::scope(|scope| {
        let checks: Vec<_> = TOOLS.iter().map(|spec| scope.spawn(move || check_one(spec))).collect();
        checks.into_iter().filter_map(|c| c.join().ok()).collect()
    })
}

fn check_one(spec: &ToolSpec) -> ToolStatus {
    let path = find_binary(spec.binary);
    let version = path.as_ref().and_then(|p| read_version(p, spec.version_args));
    let warning = (spec.id == "ffmpeg" && path.is_some() && find_ffmpeg_with_captions().is_none()).then(no_captions);
    ToolStatus {
        id: spec.id,
        name: spec.name,
        purpose: purpose(spec),
        path: path.map(|p| p.display().to_string()),
        version,
        install_hint: fix_hint(spec.install_hint),
        warning,
    }
}
