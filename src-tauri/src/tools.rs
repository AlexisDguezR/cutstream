//! Locating the external programs Clipper drives: ffmpeg, yt-dlp, whisper.cpp.
//!
//! Lookup order: the user's PATH, then common Homebrew / system folders.
//! Apps launched from Finder don't inherit the shell PATH, so the fallback
//! folders matter. Bundled sidecars will be checked first once we ship them.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    /// Stable id used by the frontend ("ffmpeg", "ytdlp", "whisper").
    pub id: &'static str,
    /// Human-readable name.
    pub name: &'static str,
    /// What the tool does in the pipeline.
    pub purpose: &'static str,
    pub path: Option<String>,
    pub version: Option<String>,
    /// How to install it if missing.
    pub install_hint: &'static str,
}

struct ToolSpec {
    id: &'static str,
    name: &'static str,
    purpose: &'static str,
    binary: &'static str,
    version_args: &'static [&'static str],
    install_hint: &'static str,
}

const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        id: "ffmpeg",
        name: "FFmpeg",
        purpose: "Cuts clips, crops to 9:16 and burns in subtitles",
        binary: "ffmpeg",
        version_args: &["-version"],
        install_hint: "brew install ffmpeg",
    },
    ToolSpec {
        id: "ytdlp",
        name: "yt-dlp",
        purpose: "Downloads VODs from Twitch, YouTube, Kick and more",
        binary: "yt-dlp",
        version_args: &["--version"],
        install_hint: "brew install yt-dlp",
    },
    ToolSpec {
        id: "whisper",
        name: "whisper.cpp",
        purpose: "Transcribes speech with word-level timestamps",
        binary: "whisper-cli",
        version_args: &["--version"],
        install_hint: "brew install whisper-cpp",
    },
];

const FALLBACK_DIRS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"];

/// Find a binary by name. Returns its absolute path.
pub fn find_binary(binary: &str) -> Option<PathBuf> {
    if let Ok(p) = which::which(binary) {
        return Some(p);
    }
    let exe = if cfg!(windows) { format!("{binary}.exe") } else { binary.to_string() };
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

fn read_version(path: &Path, args: &[&str]) -> Option<String> {
    let out = command(path).args(args).output().ok()?;
    let text = if out.stdout.is_empty() { out.stderr } else { out.stdout };
    String::from_utf8_lossy(&text)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(80).collect())
}

pub fn check_all() -> Vec<ToolStatus> {
    TOOLS
        .iter()
        .map(|spec| {
            let path = find_binary(spec.binary);
            let version = path.as_ref().and_then(|p| read_version(p, spec.version_args));
            ToolStatus {
                id: spec.id,
                name: spec.name,
                purpose: spec.purpose,
                path: path.map(|p| p.display().to_string()),
                version,
                install_hint: spec.install_hint,
            }
        })
        .collect()
}
