//! Free moment scoring: finds clip candidates without any AI.
//!
//! 1. Loudness: ffmpeg measures the RMS level of every 0.5 s of audio
//!    (~20 s for a 6 h stream), saved as `loudness.json`.
//! 2. Every window of clip length (step 5 s) is scored by:
//!    - speech louder than the streamer's usual voice (screams, laughter),
//!    - how fast they talk (stories, rants, reactions),
//!    - reaction words (user setting) and exclamations.
//!    Loudness alone is not enough: on its own it picks intro music and
//!    game sounds where nobody talks, so it only counts during speech.
//! 3. The best non-overlapping windows become clips, cut so no word is split,
//!    titled with their most expressive line, saved as `clips.json`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use crate::ctx::AppHandle;

use crate::jobs::{self, Job, JobOptions, JobProgress, Stage};
use crate::tasks::{self, StepError, Task};
use crate::transcribe::{self, normalize, Word};
use crate::{settings, tools};

pub const CLIPS_FILE: &str = "clips.json";
pub const LOUDNESS_FILE: &str = "loudness.json";
/// Loudness is measured per this many milliseconds.
pub(crate) const FRAME_MS: u64 = 500;
/// Level used for digital silence (-inf dB).
pub(crate) const FLOOR_DB: f32 = -90.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: String,
    /// Milliseconds from the start of the source.
    pub start: u64,
    pub end: u64,
    pub title: String,
    /// Why it was suggested, for the review screen.
    pub reasons: Vec<String>,
    /// Relative to the best moment of this stream (100).
    pub score: u32,
    pub keep: bool,
    /// The rendered MP4, once rendered.
    #[serde(default)]
    pub output: Option<String>,
    /// Fingerprint of what `output` was rendered from (edges, layout,
    /// captions); a mismatch means it must be rendered again.
    #[serde(default)]
    pub rendered_key: Option<String>,
    /// Why the local or cloud AI picked it, if it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_note: Option<String>,
    /// Optional per-clip layout override (none = use the stream's base layout).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<crate::layout::Layout>,
    /// Tracked horizontal path for panning the gameplay crop along a subject.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<Vec<crate::tracker::Key>>,
    /// Per-clip caption toggle (`None` or `Some(true)` = on; `Some(false)` = off).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_captions: Option<bool>,
    /// Jump-cut long pauses (>1.5s of silence) in this clip.
    #[serde(default)]
    pub tighten_pauses: bool,
    /// Relative offset within the clip (ms) for its cover/thumbnail frame (`None` = first frame).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_ms: Option<u64>,
    /// Optional custom hook text for this clip (`None` = use `title`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_text: Option<String>,
}

/// Measure loudness, score the transcript and save suggested clips.
pub fn run(app: &AppHandle, task: &Task, job: &Job) -> Result<(), StepError> {
    let dir = jobs::job_dir(app, &job.id)?;
    let input = job
        .audio_path
        .clone()
        .or_else(|| job.video_path.clone())
        .filter(|p| Path::new(p).is_file())
        .ok_or_else(|| tr!("The source file is missing.", "Falta el archivo de origen."))?;
    let transcript = transcribe::load(app, &job.id)?;
    let duration_ms = job.duration_ms.unwrap_or(transcript.duration_ms);

    let loudness = measure_loudness(app, task, job, &input, &dir, duration_ms)?;
    let reaction_words = settings::load(app).unwrap_or_default().reaction_words;
    // Older transcripts were saved before repeat loops were removed.
    let words = transcribe::collapse_repeats(transcript.words);
    let wanted = initial_count(&job.options, duration_ms);
    let clips = pick(&words, &loudness, duration_ms, &job.options, &reaction_words, &[], wanted);
    save_clips(app, &job.id, &clips)?;
    Ok(())
}

/// How many moments to suggest at first: at least twice the clips wanted,
/// and about 3 per hour so long streams get a real choice.
fn initial_count(options: &JobOptions, duration_ms: u64) -> usize {
    let per_hour = (duration_ms as f64 / 3_600_000.0 * 3.0).round() as usize;
    (options.clip_count.max(1) as usize * 2).max(10).max(per_hour)
}

/// Add up to `extra` moments that don't overlap the existing ones, keeping
/// the user's edits. Uses the saved transcript and loudness: under a second.
pub fn more(app: &AppHandle, job_id: &str, extra: usize) -> Result<Vec<Clip>, String> {
    let job = jobs::load(app, job_id)?;
    let dir = jobs::job_dir(app, job_id)?;
    let mut clips = load_clips(app, job_id)?;
    let transcript = transcribe::load(app, job_id)?;
    let loudness: Vec<f32> = fs::read_to_string(dir.join(LOUDNESS_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or_else(|| tr!("The loudness data is missing. Retry the job to measure it again.", "Faltan los datos de volumen. Reintenta el trabajo para medirlos de nuevo."))?;
    let duration_ms = job.duration_ms.unwrap_or(transcript.duration_ms);
    let reaction_words = settings::load(app).unwrap_or_default().reaction_words;
    let words = transcribe::collapse_repeats(transcript.words);
    let new = pick(&words, &loudness, duration_ms, &job.options, &reaction_words, &clips, extra);
    clips.extend(new);
    save_clips(app, job_id, &clips)?;
    Ok(clips)
}

/// The stream's loudness (dB every 0.5 s), for the trim timeline.
pub fn loudness(app: &AppHandle, job_id: &str) -> Result<Vec<f32>, String> {
    let path = jobs::job_dir(app, job_id)?.join(LOUDNESS_FILE);
    let text = fs::read_to_string(path).map_err(|_| tr!("The loudness data is missing.", "Faltan los datos de volumen."))?;
    serde_json::from_str(&text).map_err(|e| format!("loudness.json is invalid: {e}"))
}

pub fn load_clips(app: &AppHandle, job_id: &str) -> Result<Vec<Clip>, String> {
    let path = jobs::job_dir(app, job_id)?.join(CLIPS_FILE);
    let text = fs::read_to_string(path).map_err(|e| tr!("No clips yet: {e}", "Todavía no hay clips: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("clips.json is invalid: {e}"))
}

pub fn save_clips(app: &AppHandle, job_id: &str, clips: &[Clip]) -> Result<(), String> {
    let dir = jobs::job_dir(app, job_id)?;
    let text = serde_json::to_string_pretty(clips).map_err(|e| e.to_string())?;
    let tmp = dir.join("clips.json.tmp");
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(tmp, dir.join(CLIPS_FILE)).map_err(|e| e.to_string())
}

/// RMS level in dB of every `FRAME_MS` of audio.
fn measure_loudness(
    app: &AppHandle,
    task: &Task,
    job: &Job,
    input: &str,
    dir: &Path,
    duration_ms: u64,
) -> Result<Vec<f32>, StepError> {
    let cached = dir.join(LOUDNESS_FILE);
    if let Ok(text) = fs::read_to_string(&cached) {
        if let Ok(v) = serde_json::from_str::<Vec<f32>>(&text) {
            return Ok(v);
        }
    }
    let ffmpeg = tools::find_binary("ffmpeg").ok_or_else(|| tools::missing("ffmpeg"))?;
    let raw = dir.join("loudness.txt");
    // ffmpeg filter syntax treats ':' and '\' specially; escape the path.
    let raw_escaped = raw
        .to_string_lossy()
        .replace('\\', "/")
        .replace(':', "\\\\:")
        .replace('\'', "\\\\'");
    let samples = 16_000 * FRAME_MS / 1000;
    let filter = format!(
        "aresample=16000,asetnsamples=n={samples},\
astats=metadata=1:reset=1:measure_perchannel=none:measure_overall=RMS_level,\
ametadata=print:key=lavfi.astats.Overall.RMS_level:file={raw_escaped}"
    );

    let mut progress = JobProgress::new(&job.id, Stage::Analyze);
    progress.emit(app);
    let mut cmd = tools::heavy_command(&ffmpeg);
    cmd.args(["-nostdin", "-v", "error", "-nostats", "-progress", "pipe:1", "-i"])
        .arg(input)
        .args(["-vn", "-af", &filter, "-f", "null", "-"]);
    let mut last_error = None;
    tasks::run(task, cmd, "ffmpeg", |line| {
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<u64>().ok()) {
            if duration_ms > 0 {
                progress.percent = Some((us as f64 / 1000.0 / duration_ms as f64 * 100.0).min(100.0));
                progress.emit(app);
            }
        } else if !line.contains('=') {
            last_error = Some(line.to_string());
        }
    })
    .map_err(|e| e.with_detail(last_error.map(|l| tr!("Could not measure loudness: {l}", "No se pudo medir el volumen: {l}"))))?;

    let text = fs::read_to_string(&raw).map_err(|e| tr!("Could not read loudness: {e}", "No se pudo leer el volumen: {e}"))?;
    let _ = fs::remove_file(&raw);
    let levels = parse_loudness(&text);
    if let Ok(json) = serde_json::to_string(&levels.iter().map(|v| v.round()).collect::<Vec<_>>()) {
        let _ = fs::write(&cached, json);
    }
    Ok(levels)
}

/// Lines like "lavfi.astats.Overall.RMS_level=-25.4" (or "-inf") → dB values.
fn parse_loudness(text: &str) -> Vec<f32> {
    text.lines()
        .filter_map(|l| l.split_once("RMS_level=").map(|(_, v)| v.trim()))
        .map(|v| v.parse::<f32>().ok().filter(|x| x.is_finite()).unwrap_or(FLOOR_DB).max(FLOOR_DB))
        .collect()
}

struct Window {
    /// Index range into `words`.
    first: usize,
    last: usize,
    score: f64,
    loud_db: f64,
    words_per_min: f64,
    reactions: Vec<String>,
    exclamations: usize,
}

/// Score windows and turn the best `wanted` ones into clips that don't
/// overlap each other or `taken`. Pure, for tests.
pub fn pick(
    words: &[Word],
    loudness: &[f32],
    duration_ms: u64,
    options: &JobOptions,
    reaction_words: &[String],
    taken: &[Clip],
    wanted: usize,
) -> Vec<Clip> {
    if words.is_empty() {
        return Vec::new();
    }
    let min_ms = options.min_clip_seconds.max(5) as u64 * 1000;
    let max_ms = (options.max_clip_seconds as u64 * 1000).max(min_ms);
    let window = 30_000u64.clamp(min_ms, max_ms);
    let step = 5_000u64;

    // How loud each word is, and the streamer's usual speaking level.
    let level_at = |ms: u64| loudness.get((ms / FRAME_MS) as usize).copied().unwrap_or(FLOOR_DB);
    let word_loud: Vec<f32> = words
        .iter()
        .map(|w| {
            (w.start / FRAME_MS..=w.end / FRAME_MS)
                .map(|f| level_at(f * FRAME_MS))
                .fold(FLOOR_DB, f32::max)
        })
        .collect();
    let mut sorted = word_loud.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let voice = sorted[sorted.len() / 2] as f64;

    let reactions: Vec<String> = reaction_words
        .iter()
        .map(|r| normalize(r).split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|r| !r.is_empty())
        .collect();

    // Skip intros and outros (music, "hola", "bye") on longer videos.
    let edge = if duration_ms > 10 * 60_000 { 120_000 } else { 0 };
    let first_start = edge;
    let last_start = duration_ms.saturating_sub(edge + window);

    let mut windows = Vec::new();
    let mut first = 0usize;
    let mut start = first_start;
    while start <= last_start {
        while first < words.len() && words[first].start < start {
            first += 1;
        }
        let mut last = first;
        while last < words.len() && words[last].start < start + window {
            last += 1;
        }
        if last - first >= 4 {
            windows.push(score_window(words, &word_loud, voice, &reactions, window, first, last));
        }
        start += step;
    }
    windows.sort_by(|a, b| b.score.total_cmp(&a.score));

    // Scores are relative to the stream's best window, so they stay
    // comparable when more moments are added later.
    let best = windows.first().map(|w| w.score).unwrap_or(1.0).max(0.001);
    let avg_wpm = words.len() as f64 / (duration_ms.max(1) as f64 / 60_000.0);

    // Best windows whose clips don't overlap, with some air between them.
    const GAP: u64 = 30_000;
    let mut ranges: Vec<(u64, u64)> = taken.iter().map(|c| (c.start, c.end)).collect();
    let mut clips = Vec::new();
    for w in &windows {
        if clips.len() == wanted {
            break;
        }
        let (first, last) = whole_sentences(words, w.first, w.last, max_ms);
        let (start, end) = clip_bounds(words, first, last, min_ms, max_ms, duration_ms);
        if ranges.iter().any(|&(s, e)| start < e + GAP && s < end + GAP) {
            continue;
        }
        ranges.push((start, end));
        clips.push(Clip {
            id: start.to_string(),
            start,
            end,
            title: title_for(&words[first..last], &word_loud[first..last], &reactions),
            reasons: reasons_for(w, avg_wpm),
            score: (w.score / best * 100.0).round() as u32,
            // Pre-select the top ones only on the first pass.
            keep: taken.is_empty() && clips.len() < options.clip_count as usize,
            output: None,
            rendered_key: None,
            ai_note: None,
            layout: None,
            track: None,
            show_captions: None,
            tighten_pauses: false,
            cover_ms: None,
            hook_text: None,
        });
    }
    clips
}

fn ends_sentence(w: &Word) -> bool {
    w.text.ends_with(['.', '!', '?', '…'])
}

/// Widen `first..last` (word indexes, end exclusive) so the clip starts and
/// ends on sentence boundaries: a pause or sentence punctuation. Stops if the
/// clip would get longer than `max_ms` (with the air `clip_bounds` adds).
fn whole_sentences(words: &[Word], first: usize, last: usize, max_ms: u64) -> (usize, usize) {
    const PAUSE: u64 = 700;
    let span = |f: usize, l: usize| (words[l - 1].end + 1200).saturating_sub(words[f].start.saturating_sub(800));
    let (mut f, mut l) = (first, last);
    while l < words.len() {
        let (prev, next) = (&words[l - 1], &words[l]);
        if ends_sentence(prev) || next.start.saturating_sub(prev.end) > PAUSE || span(f, l + 1) > max_ms {
            break;
        }
        l += 1;
    }
    while f > 0 {
        let (prev, cur) = (&words[f - 1], &words[f]);
        if ends_sentence(prev) || cur.start.saturating_sub(prev.end) > PAUSE || span(f - 1, l) > max_ms {
            break;
        }
        f -= 1;
    }
    (f, l)
}

#[allow(clippy::too_many_arguments)]
fn score_window(
    words: &[Word],
    word_loud: &[f32],
    voice: f64,
    reactions: &[String],
    window: u64,
    first: usize,
    last: usize,
) -> Window {
    // Mean of the 3 loudest words, in dB above the usual voice.
    let mut louds: Vec<f64> = word_loud[first..last].iter().map(|l| *l as f64 - voice).collect();
    louds.sort_by(|a, b| b.total_cmp(a));
    let top = &louds[..louds.len().min(3)];
    let loud_db = (top.iter().sum::<f64>() / top.len() as f64).max(0.0);

    let words_per_min = (last - first) as f64 / (window as f64 / 60_000.0);
    let text = format!(
        " {} ",
        words[first..last].iter().map(|w| normalize(&w.text)).collect::<Vec<_>>().join(" ")
    );
    let found: Vec<String> = reactions
        .iter()
        .filter(|r| text.contains(&format!(" {r} ")))
        .cloned()
        .collect();
    let reaction_hits: usize = reactions.iter().map(|r| text.matches(&format!(" {r} ")).count()).sum();
    let exclamations = words[first..last].iter().filter(|w| w.text.contains('!')).count();

    let score = loud_db + words_per_min / 20.0 + exclamations as f64 * 0.7 + reaction_hits as f64 * 1.2;
    Window { first, last, score, loud_db, words_per_min, reactions: found, exclamations }
}

/// Clip edges around the window's speech: a little air before the first word
/// and after the last, never splitting a word, within min/max length.
fn clip_bounds(words: &[Word], first: usize, last: usize, min_ms: u64, max_ms: u64, duration_ms: u64) -> (u64, u64) {
    let mut start = words[first].start.saturating_sub(800);
    let mut end = words[last - 1].end + 1200;
    if end - start > max_ms {
        // End on the last word that fits.
        let limit = start + max_ms;
        end = words[first..last]
            .iter()
            .rev()
            .find(|w| w.end + 300 <= limit)
            .map(|w| w.end + 300)
            .unwrap_or(limit);
    }
    if end - start < min_ms {
        let missing = min_ms - (end - start);
        start = start.saturating_sub(missing / 2);
        end = start + min_ms;
    }
    if duration_ms > 0 && end > duration_ms {
        end = duration_ms;
        start = end.saturating_sub(min_ms.max(end - start));
    }
    // Don't cut through a word at either edge.
    if let Some(w) = words.iter().find(|w| w.start < start && w.end > start) {
        start = w.start.saturating_sub(100);
    }
    if let Some(w) = words.iter().find(|w| w.start < end && w.end > end) {
        end = if w.end + 200 - start <= max_ms { w.end + 200 } else { w.start.saturating_sub(100) };
    }
    (start, end.max(start + 1000))
}

/// The most expressive line of the clip, shortened.
fn title_for(words: &[Word], loud: &[f32], reactions: &[String]) -> String {
    // Split into lines at pauses and sentence ends.
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut from = 0;
    for i in 0..words.len() {
        let end_of_line = i + 1 == words.len()
            || words[i + 1].start.saturating_sub(words[i].end) > 1000
            || words[i].text.ends_with(['.', '!', '?', '…'])
            || i + 1 - from >= 14;
        if end_of_line {
            lines.push((from, i + 1));
            from = i + 1;
        }
    }
    let rate = |(a, b): &(usize, usize)| {
        let text = format!(" {} ", words[*a..*b].iter().map(|w| normalize(&w.text)).collect::<Vec<_>>().join(" "));
        let hits = reactions.iter().filter(|r| text.contains(&format!(" {r} "))).count() as f64;
        let peak = loud[*a..*b].iter().copied().fold(FLOOR_DB, f32::max) as f64;
        let len = (b - a) as f64;
        // Prefer lines with reactions, then loud ones; very short lines lose.
        hits * 10.0 + peak / 3.0 + len.min(6.0)
    };
    let best = lines.iter().max_by(|x, y| rate(x).total_cmp(&rate(y))).copied().unwrap_or((0, words.len()));
    let text = words[best.0..best.1].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");

    let mut title = String::new();
    for word in text.split_whitespace() {
        if title.chars().count() + word.chars().count() > 60 {
            title.push('…');
            break;
        }
        if !title.is_empty() {
            title.push(' ');
        }
        title.push_str(word);
    }
    let mut chars = title.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => title,
    }
}

fn reasons_for(w: &Window, avg_wpm: f64) -> Vec<String> {
    let mut out = Vec::new();
    if w.loud_db >= 3.0 {
        out.push(format!("Loud reaction (+{:.0} dB over normal voice)", w.loud_db));
    }
    if w.words_per_min >= (avg_wpm * 1.5).max(60.0) {
        out.push(format!("Talking fast ({:.0} words/min)", w.words_per_min));
    }
    if !w.reactions.is_empty() {
        let set: BTreeSet<&String> = w.reactions.iter().collect();
        let list: Vec<&str> = set.into_iter().take(4).map(String::as_str).collect();
        out.push(format!("Says \"{}\"", list.join("\", \"")));
    }
    if w.exclamations >= 2 {
        out.push("Exclamations".into());
    }
    if out.is_empty() {
        out.push("Steady talking".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(count: u32, min: u32, max: u32) -> JobOptions {
        JobOptions {
            prompt: String::new(),
            clip_count: count,
            min_clip_seconds: min,
            max_clip_seconds: max,
            subtitle_language: "auto".into(),
            crop_mode: "blur".into(),
        }
    }

    /// A word every `gap` ms from `from` to `to`, all saying `text`.
    fn talk(from: u64, to: u64, gap: u64, text: &str) -> Vec<Word> {
        (from..to)
            .step_by(gap as usize)
            .map(|t| Word { start: t, end: t + gap * 8 / 10, text: text.into() })
            .collect()
    }

    #[test]
    fn parses_loudness_lines() {
        let text = "frame:0\nlavfi.astats.Overall.RMS_level=-25.5\nframe:1\nlavfi.astats.Overall.RMS_level=-inf\n";
        assert_eq!(parse_loudness(text), vec![-25.5, FLOOR_DB]);
    }

    #[test]
    fn prefers_loud_reactive_speech() {
        let duration = 20 * 60_000;
        // Calm talking all along, plus a loud "no mames" burst at 10:00.
        let mut words = talk(0, duration, 2000, "bueno");
        words.extend(talk(600_000, 615_000, 400, "no mames"));
        words.sort_by_key(|w| w.start);
        let mut loudness = vec![-30.0f32; (duration / FRAME_MS) as usize];
        for f in (600_000 / FRAME_MS)..(615_000 / FRAME_MS) {
            loudness[f as usize] = -12.0;
        }
        let clips = pick(&words, &loudness, duration, &opts(1, 20, 60), &["no mames".into()], &[], 10);
        let top = &clips[0];
        assert!(top.start <= 600_000 && top.end >= 610_000, "top clip {top:?}");
        assert!(top.keep);
        assert_eq!(top.score, 100);
        assert!(top.reasons.iter().any(|r| r.contains("no mames")));
        assert!(!clips[1].keep);
    }

    #[test]
    fn clips_respect_length_limits_and_do_not_overlap() {
        let duration = 30 * 60_000;
        let words = talk(0, duration, 700, "hola");
        let loudness = vec![-30.0f32; (duration / FRAME_MS) as usize];
        let clips = pick(&words, &loudness, duration, &opts(4, 20, 45), &[], &[], 8);
        assert!(clips.len() >= 5);
        for c in &clips {
            let len = c.end - c.start;
            assert!((20_000..=45_000).contains(&len), "length {len}");
        }
        let mut sorted = clips.clone();
        sorted.sort_by_key(|c| c.start);
        for pair in sorted.windows(2) {
            assert!(pair[0].end <= pair[1].start);
        }
    }

    #[test]
    fn skips_intro_and_outro() {
        let duration = 30 * 60_000;
        let words = talk(0, 100_000, 300, "hola");
        let loudness = vec![-30.0f32; (duration / FRAME_MS) as usize];
        assert!(pick(&words, &loudness, duration, &opts(3, 20, 60), &[], &[], 6).is_empty());
    }

    #[test]
    fn more_moments_skip_existing_and_keep_scores_comparable() {
        let duration = 30 * 60_000;
        let words = talk(0, duration, 700, "hola");
        let loudness = vec![-30.0f32; (duration / FRAME_MS) as usize];
        let first = pick(&words, &loudness, duration, &opts(2, 20, 45), &[], &[], 4);
        let more = pick(&words, &loudness, duration, &opts(2, 20, 45), &[], &first, 4);
        assert_eq!(more.len(), 4);
        assert!(more.iter().all(|c| !c.keep));
        for m in &more {
            assert!(first.iter().all(|f| m.end + 30_000 <= f.start || f.end + 30_000 <= m.start));
        }
    }

    #[test]
    fn extends_to_the_end_of_the_sentence() {
        // "… ocupar esa mierda ¿Pido otra?" — the window ends at "¿Pido".
        let text = "pero está divertido ocupar esa mierda ¿Pido otra? luego";
        let mut words: Vec<Word> = text
            .split(' ')
            .enumerate()
            .map(|(i, t)| Word { start: i as u64 * 300, end: i as u64 * 300 + 250, text: t.into() })
            .collect();
        words[8].start += 2000; // pause before "luego"
        words[8].end += 2000;
        let (f, l) = whole_sentences(&words, 2, 7, 60_000);
        assert_eq!(&words[l - 1].text, "otra?");
        assert_eq!(f, 0);
    }

    #[test]
    fn titles_pick_the_reaction_line() {
        let words: Vec<Word> = "vamos a ver qué pasa aquí. ¡no mames qué fue eso!"
            .split(' ')
            .enumerate()
            .map(|(i, t)| Word { start: i as u64 * 300, end: i as u64 * 300 + 250, text: t.into() })
            .collect();
        let loud = vec![-30.0; words.len()];
        assert_eq!(title_for(&words, &loud, &["no mames".into()]), "¡no mames qué fue eso!");
    }
}
