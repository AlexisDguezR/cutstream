//! "My channels": the user's own channels, saved in settings, and their
//! recent streams listed with yt-dlp (no login, no API key).
//!
//! `--flat-playlist` reads only the channel's video list (about 1.5 s on
//! Twitch); Twitch gives no dates that way, YouTube does. Thumbnails come as
//! a list (YouTube, Kick) or, on Twitch, as one `thumbnail` link.

use serde::{Deserialize, Serialize};

use crate::tools;

/// How many recent videos to list.
const LIMIT: u32 = 20;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelVideo {
    pub url: String,
    pub title: String,
    pub duration_ms: Option<u64>,
    pub views: Option<u64>,
    pub thumbnail: Option<String>,
    /// Unix time in seconds, when the platform gives it.
    pub timestamp: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelFeed {
    pub videos: Vec<ChannelVideo>,
    /// The YouTube tab listed: "streams" or "videos" (it falls back to
    /// videos when a channel has no streams). `None` elsewhere.
    pub tab: Option<String>,
}

/// A channel link in its canonical form ("https://www.twitch.tv/name"), or
/// an error the user can act on.
pub fn normalize(input: &str) -> Result<String, String> {
    let s = input.trim().trim_end_matches('/');
    let rest = s.split_once("://").map(|(_, r)| r).unwrap_or(s);
    let rest = rest.strip_prefix("www.").or_else(|| rest.strip_prefix("m.")).unwrap_or(rest);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let mut segs = path.split(['/', '?', '#']).filter(|p| !p.is_empty());
    let first = segs.next().unwrap_or("");
    let err = || {
        tr!(
            "Paste your channel link, like twitch.tv/yourname, youtube.com/@yourname or kick.com/yourname.",
            "Pega el enlace de tu canal, como twitch.tv/tunombre, youtube.com/@tunombre o kick.com/tunombre."
        )
    };
    match host.to_lowercase().as_str() {
        "twitch.tv" if !first.is_empty() && first != "videos" => Ok(format!("https://www.twitch.tv/{}", first.to_lowercase())),
        "youtube.com" if first.starts_with('@') => Ok(format!("https://www.youtube.com/{first}")),
        "youtube.com" if matches!(first, "channel" | "c" | "user") => {
            let id = segs.next().ok_or_else(err)?;
            Ok(format!("https://www.youtube.com/{first}/{id}"))
        }
        "kick.com" if !first.is_empty() => Ok(format!("https://kick.com/{}", first.to_lowercase())),
        _ => Err(err()),
    }
}

/// The list pages to try for a channel, best first. On YouTube `tab` picks
/// "videos" or "streams" (past live streams).
fn list_urls(channel: &str, tab: &str) -> Vec<String> {
    if channel.contains("twitch.tv/") {
        vec![format!("{channel}/videos?filter=archives&sort=time")]
    } else if channel.contains("youtube.com/") {
        if tab == "videos" {
            vec![format!("{channel}/videos")]
        } else {
            // Not every channel has a streams tab.
            vec![format!("{channel}/streams"), format!("{channel}/videos")]
        }
    } else {
        vec![format!("{channel}/videos")]
    }
}

/// The channel's most recent videos. Tried again once if yt-dlp fails and
/// a newer release is installed meanwhile.
pub fn videos(channel: &str, tab: &str) -> Result<ChannelFeed, String> {
    videos_once(channel, tab).or_else(|e| if crate::ytdlp::update_after_failure() { videos_once(channel, tab) } else { Err(e) })
}

fn videos_once(channel: &str, tab: &str) -> Result<ChannelFeed, String> {
    let channel = normalize(channel)?;
    let ytdlp = tools::find_binary("yt-dlp").ok_or_else(|| tools::missing("yt-dlp"))?;
    let mut last_error = tr!("No videos found.", "No se encontraron videos.");
    for url in list_urls(&channel, tab) {
        let out = tools::command(&ytdlp)
            .args(["--flat-playlist", "-J", "--playlist-end", &LIMIT.to_string()])
            .arg("--")
            .arg(&url)
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .output()
            .map_err(|e| tr!("Could not start yt-dlp: {e}", "No se pudo iniciar yt-dlp: {e}"))?;
        if out.status.success() {
            if let Some(mut feed) = parse(&out.stdout) {
                if channel.contains("youtube.com/") {
                    feed.tab = Some(if url.ends_with("/streams") { "streams" } else { "videos" }.into());
                }
                return Ok(feed);
            }
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        if let Some(e) = stderr.lines().rev().find_map(|l| l.strip_prefix("ERROR:")) {
            last_error = e.trim().to_string();
        }
    }
    Err(tr!("Could not list this channel's videos: {last_error}", "No se pudieron listar los videos de este canal: {last_error}"))
}

#[derive(Deserialize)]
struct RawPlaylist {
    entries: Option<Vec<RawEntry>>,
}

#[derive(Deserialize)]
struct RawEntry {
    url: Option<String>,
    title: Option<String>,
    duration: Option<f64>,
    view_count: Option<u64>,
    live_status: Option<String>,
    timestamp: Option<i64>,
    thumbnails: Option<Vec<RawThumb>>,
    thumbnail: Option<String>,
}

#[derive(Deserialize)]
struct RawThumb {
    url: Option<String>,
}

fn parse(json: &[u8]) -> Option<ChannelFeed> {
    let raw: RawPlaylist = serde_json::from_slice(json).ok()?;
    let videos = raw
        .entries?
        .into_iter()
        // A live or scheduled stream has no recording to clip yet.
        .filter(|e| !matches!(e.live_status.as_deref(), Some("is_live" | "is_upcoming")))
        .filter_map(|e| {
            // Kick links carry yt-dlp's private data after '#'.
            let url = e.url?.split('#').next()?.to_string();
            Some(ChannelVideo {
                url,
                title: e.title.unwrap_or_else(|| "Untitled".into()),
                duration_ms: e.duration.map(|d| (d * 1000.0) as u64),
                views: e.view_count,
                thumbnail: e.thumbnails.and_then(|t| t.into_iter().rev().find_map(|t| t.url)).or(e.thumbnail),
                timestamp: e.timestamp,
            })
        })
        .collect();
    Some(ChannelFeed { videos, tab: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_channel_links() {
        assert_eq!(normalize("twitch.tv/T1MK1LL3R4LL").unwrap(), "https://www.twitch.tv/t1mk1ll3r4ll");
        assert_eq!(
            normalize("https://www.twitch.tv/t1mk1ll3r4ll/videos?filter=archives").unwrap(),
            "https://www.twitch.tv/t1mk1ll3r4ll"
        );
        assert_eq!(normalize("https://m.youtube.com/@Someone/streams").unwrap(), "https://www.youtube.com/@Someone");
        assert_eq!(normalize("youtube.com/channel/UC123/").unwrap(), "https://www.youtube.com/channel/UC123");
        assert_eq!(normalize("https://kick.com/XQC").unwrap(), "https://kick.com/xqc");
        assert!(normalize("t1mk1ll3r4ll").is_err());
        assert!(normalize("https://www.twitch.tv/videos/2951647427").is_err());
    }

    #[test]
    fn parses_a_flat_playlist() {
        let json = br#"{"entries": [
            {"url": "https://www.twitch.tv/videos/1", "title": "Ep. #081", "duration": 26931.0, "view_count": 109},
            {"url": "https://www.youtube.com/watch?v=x", "title": "Live", "live_status": "is_live"},
            {"url": "https://kick.com/a/videos/b#__youtubedl_smuggle=x", "title": "K", "thumbnails": [{"url": "s"}, {"url": "big"}]},
            {"url": "https://www.twitch.tv/videos/1", "title": "T", "thumbnail": "https://static-cdn.jtvnw.net/t.jpg"},
            {"title": "no url"}
        ]}"#;
        let feed = parse(json).unwrap();
        assert_eq!(feed.videos.len(), 3);
        assert_eq!(feed.videos[0].duration_ms, Some(26_931_000));
        assert_eq!(feed.videos[1].url, "https://kick.com/a/videos/b");
        assert_eq!(feed.videos[1].thumbnail.as_deref(), Some("big"));
        assert_eq!(feed.videos[2].thumbnail.as_deref(), Some("https://static-cdn.jtvnw.net/t.jpg"));
    }
}
