//! Transcription with whisper.cpp (`whisper-cli`), one word per entry with
//! start/end times on the source's own clock.
//!
//! Steps: ffmpeg converts the source to 16 kHz mono WAV → whisper-cli runs
//! with language auto-detection, Silero VAD and one word per segment
//! (`-ml 1 -sow`) → we clean the result into `transcript.json`.
//!
//! Why these flags (measured on a 6 h Spanish Twitch stream, which took
//! 7 min with large-v3-turbo on Apple silicon):
//! - VAD skips non-speech: ~5× faster, and no invented lines ("I'm sorry"
//!   ×5, "¡Suscríbete al canal!" ×271) over music or game audio.
//! - With VAD, token offsets are on a speech-only clock, but segment offsets
//!   are mapped back to the real one, so one word per segment gives real
//!   word times. A word right after a long pause can get a stretched end
//!   (39 s → 102 s); we cap it using the word's spoken length from its tokens.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::time::Instant;
use tauri::AppHandle;

use crate::jobs::{self, Job, JobProgress, Stage};
use crate::tasks::{self, StepError, Task};
use crate::{models, settings, tools};

pub const TRANSCRIPT_FILE: &str = "transcript.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    /// Milliseconds from the start of the source.
    pub start: u64,
    pub end: u64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    /// Detected spoken language (ISO code), e.g. "es".
    pub language: Option<String>,
    pub duration_ms: u64,
    pub words: Vec<Word>,
}

/// Transcribe the job's source into `transcript.json`; sets the job's
/// language, duration and word count.
pub fn run(app: &AppHandle, task: &Task, job: &mut Job) -> Result<(), StepError> {
    let input = job
        .audio_path
        .clone()
        .or_else(|| job.video_path.clone())
        .filter(|p| Path::new(p).is_file())
        .ok_or("The source file is missing.")?;
    let dir = jobs::job_dir(app, &job.id)?;
    let ffmpeg = tools::find_binary("ffmpeg").ok_or("FFmpeg is not installed. Run: brew install ffmpeg")?;
    let whisper = tools::find_binary("whisper-cli")
        .ok_or("whisper.cpp is not installed. Run: brew install whisper-cpp")?;

    // 1. Models (downloaded once).
    let model_name = settings::load(app).unwrap_or_default().whisper_model;
    let model = models::whisper(app, task, &job.id, &model_name)?;
    let vad = models::vad(app, task, &job.id)?;

    // 2. 16 kHz mono 16-bit WAV, the format whisper.cpp reads.
    JobProgress::new(&job.id, Stage::Prepare).emit(app);
    let wav = dir.join("audio.wav");
    let mut cmd = tools::command(&ffmpeg);
    cmd.args(["-nostdin", "-y", "-v", "error", "-i"])
        .arg(&input)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
        .arg(&wav);
    let mut last_line = None;
    tasks::run(task, cmd, "ffmpeg", |l| last_line = Some(l.to_string()))
        .map_err(|e| e.with_detail(last_line.map(|l| format!("Could not read the audio: {l}"))))?;
    // 32,000 bytes per second after the 44-byte header.
    let duration_ms = fs::metadata(&wav)
        .map(|m| m.len().saturating_sub(44) * 1000 / 32_000)
        .unwrap_or(0);

    // 3. whisper.cpp
    let out_base = dir.join("whisper");
    let threads = std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4);
    let mut cmd = tools::command(&whisper);
    cmd.arg("-m").arg(&model)
        .arg("-f").arg(&wav)
        .args(["-l", "auto"])
        .arg("--vad").arg("-vm").arg(&vad)
        // Default 0.5 misses short reactions under game audio ("¡Demasiado,
        // la puta madre!"); 0.3 catches them and still invented nothing in
        // tests, while no VAD at all produced "¡Suscríbete al canal!" ×271.
        .args(["-vt", "0.3"])
        .args(["-ml", "1", "-sow"])
        .args(["-ojf", "-pp"])
        .args(["-t", &threads.to_string()])
        .arg("-of").arg(&out_base);
    let started = Instant::now();
    let mut last_error = None;
    let mut transcribe_progress = JobProgress::new(&job.id, Stage::Transcribe);
    transcribe_progress.emit(app);
    tasks::run(task, cmd, "whisper.cpp", |line| {
        if let Some(pct) = parse_whisper_progress(line) {
            let p = &mut transcribe_progress;
            p.percent = Some(pct);
            if pct > 0.0 {
                let elapsed = started.elapsed().as_secs_f64();
                p.eta = Some((elapsed * (100.0 - pct) / pct) as u64);
            }
            p.emit(app);
        } else if line.to_ascii_lowercase().contains("error") {
            last_error = Some(line.to_string());
        }
    })
    .map_err(|e| e.with_detail(last_error.map(|l| format!("whisper.cpp failed: {l}"))))?;

    // 4. Clean up into our own format.
    let json_path = out_base.with_extension("json");
    // whisper.cpp can split a multi-byte character across tokens, which
    // leaves invalid UTF-8 in token text; decode lossily (we only use the
    // token offsets, segment text is whole words).
    let raw = fs::read(&json_path).map_err(|e| format!("whisper.cpp wrote no output: {e}"))?;
    let raw: serde_json::Value = serde_json::from_str(&String::from_utf8_lossy(&raw))
        .map_err(|e| format!("Could not read whisper.cpp output: {e}"))?;
    let transcript = parse_whisper_json(&raw, duration_ms);
    let text = serde_json::to_string(&transcript).map_err(|e| e.to_string())?;
    fs::write(dir.join(TRANSCRIPT_FILE), text).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&wav);
    let _ = fs::remove_file(&json_path);

    job.language = transcript.language.clone();
    job.duration_ms = Some(duration_ms);
    job.word_count = Some(transcript.words.len());
    Ok(())
}

pub fn load(app: &AppHandle, job_id: &str) -> Result<Transcript, String> {
    let path = jobs::job_dir(app, job_id)?.join(TRANSCRIPT_FILE);
    let text = fs::read_to_string(path).map_err(|e| format!("No transcript yet: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("transcript.json is invalid: {e}"))
}

/// "whisper_print_progress_callback: progress =  42%" → 42.0
fn parse_whisper_progress(line: &str) -> Option<f64> {
    let rest = line.split("progress =").nth(1)?;
    rest.trim().trim_end_matches('%').trim().parse().ok()
}

fn parse_whisper_json(raw: &serde_json::Value, duration_ms: u64) -> Transcript {
    let language = raw["result"]["language"].as_str().map(str::to_string);
    let mut words: Vec<Word> = Vec::new();

    for seg in raw["transcription"].as_array().into_iter().flatten() {
        let text = seg["text"].as_str().unwrap_or("").trim();
        if text.is_empty() {
            continue;
        }
        let mut start = seg["offsets"]["from"].as_u64().unwrap_or(0);
        let mut end = seg["offsets"]["to"].as_u64().unwrap_or(start);

        // Spoken length of the word, from its (speech-clock) token offsets.
        let tokens: Vec<_> = seg["tokens"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| !t["text"].as_str().unwrap_or("").starts_with("[_"))
            .collect();
        if let (Some(first), Some(last)) = (tokens.first(), tokens.last()) {
            let spoken = last["offsets"]["to"]
                .as_u64()
                .unwrap_or(0)
                .saturating_sub(first["offsets"]["from"].as_u64().unwrap_or(0));
            if end > start + spoken + 1000 {
                end = start + spoken.max(100);
            }
        }

        // Keep times in order.
        if let Some(prev) = words.last() {
            start = start.max(prev.start);
        }
        if duration_ms > 0 {
            start = start.min(duration_ms);
            end = end.min(duration_ms);
        }
        end = end.max(start);

        // Stray punctuation belongs to the word before it.
        if !text.chars().any(char::is_alphanumeric) {
            if let Some(prev) = words.last_mut() {
                prev.text.push_str(text);
                prev.end = prev.end.max(end);
                continue;
            }
        }
        words.push(Word { start, end, text: text.to_string() });
    }
    Transcript { language, duration_ms, words: collapse_repeats(words) }
}

/// Lowercase word without punctuation, for comparing words.
pub fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Drop whisper's repeat loops ("¿Qué es lo que se llama?" ×12): a phrase of
/// 2–8 words repeated 3+ times in a row, or one word 5+ times, keeps only its
/// first two occurrences. Real emphasis ("no, no, no") survives.
pub fn collapse_repeats(words: Vec<Word>) -> Vec<Word> {
    let norm: Vec<String> = words.iter().map(|w| normalize(&w.text)).collect();
    let mut keep = vec![true; words.len()];
    let mut i = 0;
    'outer: while i < words.len() {
        for n in (1..=8).rev() {
            let min_reps = if n == 1 { 5 } else { 3 };
            if i + n * min_reps > words.len() {
                continue;
            }
            let phrase = &norm[i..i + n];
            let mut reps = 1;
            while i + (reps + 1) * n <= words.len() && &norm[i + reps * n..i + (reps + 1) * n] == phrase {
                reps += 1;
            }
            if reps >= min_reps {
                for k in keep.iter_mut().skip(i + 2 * n).take((reps - 2) * n) {
                    *k = false;
                }
                i += reps * n;
                continue 'outer;
            }
        }
        i += 1;
    }
    words.into_iter().zip(keep).filter(|(_, k)| *k).map(|(w, _)| w).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn seg(from: u64, to: u64, text: &str, tokens: &[(u64, u64)]) -> serde_json::Value {
        json!({
            "offsets": {"from": from, "to": to},
            "text": text,
            "tokens": tokens.iter().map(|(f, t)| json!({"text": "x", "offsets": {"from": f, "to": t}})).collect::<Vec<_>>()
        })
    }

    #[test]
    fn parses_progress_line() {
        assert_eq!(parse_whisper_progress("whisper_print_progress_callback: progress =  42%"), Some(42.0));
        assert_eq!(parse_whisper_progress("whisper_init: loading model"), None);
    }

    #[test]
    fn caps_words_stretched_over_a_pause() {
        // Real case: "P*ta" mapped to 39.3 s → 102.2 s, spoken for 260 ms.
        let raw = json!({
            "result": {"language": "es"},
            "transcription": [
                seg(38900, 39330, " shit!", &[(11770, 12240)]),
                seg(39330, 102240, " P*ta", &[(12270, 12320), (12400, 12530)]),
            ]
        });
        let t = parse_whisper_json(&raw, 22_074_081);
        assert_eq!(t.language.as_deref(), Some("es"));
        assert_eq!(t.words[1], Word { start: 39330, end: 39590, text: "P*ta".into() });
    }

    #[test]
    fn skips_empty_and_attaches_punctuation() {
        let raw = json!({
            "result": {"language": "es"},
            "transcription": [
                seg(1350, 1450, "", &[]),
                seg(1380, 1750, " Hola", &[(30, 400)]),
                seg(1750, 1800, " !", &[(400, 450)]),
            ]
        });
        let t = parse_whisper_json(&raw, 0);
        assert_eq!(t.words, vec![Word { start: 1380, end: 1800, text: "Hola!".into() }]);
    }

    fn words(text: &str) -> Vec<Word> {
        text.split(' ')
            .enumerate()
            .map(|(i, t)| Word { start: i as u64 * 100, end: i as u64 * 100 + 90, text: t.into() })
            .collect()
    }

    fn joined(ws: &[Word]) -> String {
        ws.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn collapses_repeat_loops() {
        let loop_text = "¿Qué es lo que se llama? ".repeat(6);
        let ws = words(&format!("el amuleto {}y ya", loop_text).replace("  ", " "));
        assert_eq!(
            joined(&collapse_repeats(ws)),
            "el amuleto ¿Qué es lo que se llama? ¿Qué es lo que se llama? y ya"
        );
    }

    #[test]
    fn keeps_real_emphasis() {
        let ws = words("no, no, no, no mames");
        assert_eq!(joined(&collapse_repeats(ws)), "no, no, no, no mames");
        let ws = words("¿Funcionará? ¿Funcionará? sí");
        assert_eq!(joined(&collapse_repeats(ws)), "¿Funcionará? ¿Funcionará? sí");
    }

    #[test]
    fn keeps_times_in_order() {
        let raw = json!({
            "result": {"language": "en"},
            "transcription": [
                seg(5000, 5400, " one", &[(0, 400)]),
                seg(4900, 5600, " two", &[(400, 1100)]),
            ]
        });
        let t = parse_whisper_json(&raw, 0);
        assert!(t.words[1].start >= t.words[0].start);
        assert!(t.words[1].end >= t.words[1].start);
    }
}
