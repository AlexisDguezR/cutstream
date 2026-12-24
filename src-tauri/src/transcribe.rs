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
use std::time::{Duration, Instant};
use crate::ctx::AppHandle;

use crate::jobs::{self, Job, JobProgress, LiveWords, Stage};
#[cfg(feature = "gui")]
use crate::ctx::Emitter;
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
/// Memory whisper needs with a model, for running side by side.
fn transcribe_gb(model: &str) -> f64 {
    match model {
        "small" => 1.0,
        "large-v3" => 4.0,
        _ => 2.0,
    }
}

pub fn run(app: &AppHandle, task: &Task, job: &mut Job) -> Result<(), StepError> {
    let input = job
        .audio_path
        .clone()
        .or_else(|| job.video_path.clone())
        .filter(|p| Path::new(p).is_file())
        .ok_or_else(|| tr!("The source file is missing.", "Falta el archivo de origen."))?;
    let dir = jobs::job_dir(app, &job.id)?;
    let ffmpeg = tools::find_binary("ffmpeg").ok_or_else(|| tools::missing("ffmpeg"))?;
    let whisper = tools::find_binary("whisper-cli")
        .ok_or_else(|| tools::missing("whisper-cli"))?;

    // 1. Models (downloaded once).
    let settings = settings::load(app).unwrap_or_default();
    let model_name = crate::system::effective(&settings).whisper_model;
    let model = models::whisper(app, task, &job.id, &model_name)?;
    let vad = models::vad(app, task, &job.id)?;
    let whisper = match models::whisper_cuda(app, task, &job.id) {
        Ok(Some(cuda)) => cuda,
        Err(StepError::Cancelled) => return Err(StepError::Cancelled),
        _ => whisper,
    };

    // Waits if other heavy steps leave too little memory (tasks::heavy).
    let _heavy = tasks::heavy(task, transcribe_gb(&model_name), || {
        let mut p = JobProgress::new(&job.id, Stage::Prepare);
        p.detail = Some(tr!("Waiting for memory: another job is using it", "Esperando memoria: otro trabajo la está usando"));
        p.emit(app);
    })?;

    // 2. 16 kHz mono 16-bit WAV, the format whisper.cpp reads.
    JobProgress::new(&job.id, Stage::Prepare).emit(app);
    let wav = dir.join("audio.wav");
    let mut cmd = tools::heavy_command(&ffmpeg);
    cmd.args(["-nostdin", "-y", "-v", "error", "-i"])
        .arg(&input)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
        .arg(&wav);
    let mut last_line = None;
    tasks::run(task, cmd, "ffmpeg", |l| last_line = Some(l.to_string()))
        .map_err(|e| e.with_detail(last_line.map(|l| tr!("Could not read the audio: {l}", "No se pudo leer el audio: {l}"))))?;
    // 32,000 bytes per second after the 44-byte header.
    let duration_ms = fs::metadata(&wav)
        .map(|m| m.len().saturating_sub(44) * 1000 / 32_000)
        .unwrap_or(0);

    // 3. whisper.cpp
    let out_base = dir.join("whisper");
    // Leaves cores for the rest of the computer (two in light mode).
    let threads = tools::heavy_threads();
    let mut cmd = tools::heavy_command(&whisper);
    cmd.arg("-m").arg(&model)
        .arg("-f").arg(&wav)
        .args(["-l", "auto"])
        .arg("--vad").arg("-vm").arg(&vad)
        // Default 0.5 misses short reactions under game audio ("¡Demasiado,
        // la puta madre!"); 0.3 caught those, but still skipped words said
        // softly after a pause, which whisper then wrote at the end of the
        // speech before the pause (seconds early, outside the clip). 0.2
        // keeps them where they're said; on 2×20 min of two streams it added
        // 1-3% words, nearly all real, and no loops. No VAD at all produced
        // "¡Suscríbete al canal!" ×271.
        .args(["-vt", "0.2"])
        .args(["-ml", "1", "-sow"])
        // Word times from DTW (aligning each token with the audio) instead of
        // whisper's own token times, which put the first words after a
        // pause seconds early: 10% of word starts landed on silence, 1% with
        // DTW. DTW needs flash attention off (~7% slower).
        .args(["-nfa", "-dtw", &dtw_preset(&model_name)])
        .args(["-ojf", "-pp"])
        .args(["-t", &threads.to_string()])
        .arg("-of").arg(&out_base);
    if let Some(prompt) = vocabulary_prompt(&settings.vocabulary) {
        cmd.arg("--prompt").arg(prompt);
    }
    let mut last_error = None;
    let mut progress = JobProgress::new(&job.id, Stage::Transcribe);
    // Time left is measured from the first progress report: before it,
    // whisper loads the model and scans for speech (minutes on long streams).
    let mut first_report: Option<(Instant, f64)> = None;
    let mut live: Vec<Word> = Vec::new();
    let mut last_live = Instant::now();
    let job_id = job.id.clone();
    let send_live = |words: &mut Vec<Word>| {
        if !words.is_empty() {
            #[cfg(feature = "gui")]
            use crate::ctx::Manager;
            app.state::<jobs::LiveState>().add_words(&job_id, words);
            let _ = app.emit(jobs::EVENT_LIVE_WORDS, LiveWords { job_id: job_id.clone(), words: std::mem::take(words) });
        }
    };
    let mut chunks: Vec<SpeechChunk> = Vec::new();
    // When whisper's words reach us, logged with each progress report and
    // the first few as written: on Windows the live transcript stalled while
    // progress kept climbing, and this shows whether whisper stopped writing
    // words or the app stopped showing them. About 100 lines per stream.
    let started = Instant::now();
    let mut words_seen = 0usize;
    let mut last_word_ms: Option<u64> = None;
    tasks::run(task, cmd, "whisper.cpp", |line| {
        if let Some(c) = parse_speech_chunk(line) {
            chunks.push(c);
        } else if let Some(mut word) = parse_live_word(line) {
            // whisper prints times on its speech-only clock; the VAD's
            // chunks, logged before any word, map them to the stream's,
            // like the final transcript.
            word.start = to_source_time(word.start, &chunks);
            word.end = to_source_time(word.end, &chunks).max(word.start);
            words_seen += 1;
            last_word_ms = Some(word.start);
            if words_seen <= 5 {
                log::info!(
                    "whisper.cpp word #{words_seen} at {:.1} s ({} speech chunks): {line}",
                    started.elapsed().as_secs_f64(),
                    chunks.len()
                );
            }
            live.push(word);
            if last_live.elapsed() >= Duration::from_millis(300) {
                send_live(&mut live);
                last_live = Instant::now();
            }
        } else if let Some(pct) = parse_whisper_progress(line) {
            log::info!(
                "whisper.cpp progress {pct}% at {:.1} s: {words_seen} words so far, newest at {}",
                started.elapsed().as_secs_f64(),
                last_word_ms.map_or("-".to_string(), |ms| format!("{:.1} s of the stream", ms as f64 / 1000.0)),
            );
            let (t0, p0) = *first_report.get_or_insert((Instant::now(), pct));
            progress.stage = Stage::Transcribe;
            progress.percent = Some(pct);
            progress.eta = (pct > p0)
                .then(|| (t0.elapsed().as_secs_f64() * (100.0 - pct) / (pct - p0)) as u64);
            progress.emit(app);
        } else if line.contains("detecting speech in") {
            // ~27 s per hour of audio on Apple silicon (measured).
            let mut p = JobProgress::new(&job_id, Stage::Speech);
            p.eta = Some(duration_ms / 3_600_000 * 27 + 5);
            p.emit(app);
        } else if line.to_ascii_lowercase().contains("error") {
            last_error = Some(line.to_string());
        }
    })
    .map_err(|e| e.with_detail(last_error.map(|l| tr!("whisper.cpp failed: {l}", "whisper.cpp falló: {l}"))))?;
    log::info!("whisper.cpp finished at {:.1} s: {words_seen} words", started.elapsed().as_secs_f64());
    send_live(&mut live);

    // 4. Clean up into our own format.
    let json_path = out_base.with_extension("json");
    // whisper.cpp can split a multi-byte character across tokens, which
    // leaves invalid UTF-8 in token text; decode lossily (we only use the
    // token offsets, segment text is whole words).
    let raw = fs::read(&json_path).map_err(|e| tr!("whisper.cpp wrote no output: {e}", "whisper.cpp no generó resultados: {e}"))?;
    let raw: serde_json::Value = serde_json::from_str(&String::from_utf8_lossy(&raw))
        .map_err(|e| tr!("Could not read whisper.cpp output: {e}", "No se pudo leer el resultado de whisper.cpp: {e}"))?;
    let transcript = parse_whisper_json(&raw, duration_ms, &chunks);
    let text = serde_json::to_string(&transcript).map_err(|e| e.to_string())?;
    fs::write(dir.join(TRANSCRIPT_FILE), text).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&wav);
    let _ = fs::remove_file(&json_path);

    job.language = transcript.language.clone();
    job.duration_ms = Some(duration_ms);
    job.word_count = Some(transcript.words.len());
    Ok(())
}

/// Re-transcribe just `start_ms..end_ms` of a job's audio and replace the words in that range.
pub fn retranscribe_range(app: &AppHandle, job_id: &str, start_ms: u64, end_ms: u64) -> Result<Transcript, String> {
    if end_ms <= start_ms {
        return Err(tr!("Invalid clip range.", "Rango de clip no válido."));
    }
    let job = jobs::load(app, job_id)?;
    let input = job
        .audio_path
        .as_deref()
        .or(job.video_path.as_deref())
        .filter(|p| Path::new(p).is_file())
        .ok_or_else(|| tr!("The source audio/video file is missing.", "Falta el archivo de audio o video de origen."))?
        .to_string();
    let dir = jobs::job_dir(app, job_id)?;
    let ffmpeg = tools::find_binary("ffmpeg").ok_or_else(|| tools::missing("ffmpeg").to_string())?;
    let whisper = tools::find_binary("whisper-cli").ok_or_else(|| tools::missing("whisper-cli").to_string())?;

    let settings = settings::load(app).unwrap_or_default();
    let model_name = crate::system::effective(&settings).whisper_model;
    let task = Task::default();
    let step_msg = |e: StepError| match e {
        StepError::Failed(m) => m,
        StepError::Cancelled => "cancelled".into(),
    };
    let model = models::whisper(app, &task, job_id, &model_name).map_err(step_msg)?;
    let vad = models::vad(app, &task, job_id).map_err(step_msg)?;
    let whisper = match models::whisper_cuda(app, &task, job_id) {
        Ok(Some(cuda)) => cuda,
        _ => whisper,
    };

    let pad_start = start_ms.saturating_sub(500);
    let pad_end = end_ms + 500;
    let pad_dur_ms = pad_end - pad_start;
    let ss = format!("{:.3}", pad_start as f64 / 1000.0);
    let dur = format!("{:.3}", pad_dur_ms as f64 / 1000.0);

    let slice_wav = dir.join("clip_slice.wav");
    let slice_base = dir.join("clip_slice");
    let slice_json = slice_base.with_extension("json");
    let _ = fs::remove_file(&slice_wav);
    let _ = fs::remove_file(&slice_json);

    let ff_out = tools::command(&ffmpeg)
        .args(["-nostdin", "-y", "-v", "error", "-ss", &ss, "-t", &dur, "-i"])
        .arg(&input)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
        .arg(&slice_wav)
        .output()
        .map_err(|e| tr!("Could not extract clip audio: {e}", "No se pudo extraer el audio del clip: {e}"))?;
    if !ff_out.status.success() {
        return Err(tr!(
            "Could not extract clip audio: {}",
            "No se pudo extraer el audio del clip: {}",
            String::from_utf8_lossy(&ff_out.stderr).trim()
        ));
    }

    let threads = tools::heavy_threads();
    let lang = job.language.as_deref().filter(|l| !l.trim().is_empty()).unwrap_or("auto");
    let mut cmd = tools::heavy_command(&whisper);
    cmd.arg("-m").arg(&model)
        .arg("-f").arg(&slice_wav)
        .args(["-l", lang])
        .arg("--vad").arg("-vm").arg(&vad)
        .args(["-vt", "0.2", "-ml", "1", "-sow", "-nfa", "-dtw", &dtw_preset(&model_name), "-ojf", "-pp"])
        .args(["-t", &threads.to_string()])
        .arg("-of").arg(&slice_base);
    if let Some(prompt) = vocabulary_prompt(&settings.vocabulary) {
        cmd.arg("--prompt").arg(prompt);
    }

    let mut chunks: Vec<SpeechChunk> = Vec::new();
    let mut last_error = None;
    tasks::run(&task, cmd, "whisper.cpp", |line| {
        if let Some(c) = parse_speech_chunk(line) {
            chunks.push(c);
        } else if line.to_ascii_lowercase().contains("error") {
            last_error = Some(line.to_string());
        }
    })
    .map_err(|e| step_msg(e.with_detail(last_error.map(|l| tr!("whisper.cpp failed: {l}", "whisper.cpp falló: {l}")))))?;

    let raw = fs::read(&slice_json)
        .map_err(|e| tr!("whisper.cpp wrote no output: {e}", "whisper.cpp no generó resultados: {e}"))?;
    let raw: serde_json::Value = serde_json::from_str(&String::from_utf8_lossy(&raw))
        .map_err(|e| tr!("Could not read whisper.cpp output: {e}", "No se pudo leer el resultado de whisper.cpp: {e}"))?;
    let slice_t = parse_whisper_json(&raw, pad_dur_ms, &chunks);
    let _ = fs::remove_file(&slice_wav);
    let _ = fs::remove_file(&slice_json);

    let new_words: Vec<Word> = slice_t
        .words
        .into_iter()
        .map(|mut w| {
            w.start += pad_start;
            w.end += pad_start;
            w
        })
        .filter(|w| w.start >= start_ms && w.start < end_ms)
        .collect();

    let t_path = dir.join(TRANSCRIPT_FILE);
    let t_text = fs::read_to_string(&t_path)
        .map_err(|e| tr!("No transcript yet: {e}", "Todavía no hay transcripción: {e}"))?;
    let mut transcript: Transcript = serde_json::from_str(&t_text)
        .map_err(|e| tr!("transcript.json is invalid: {e}", "transcript.json no es válido: {e}"))?;
    transcript.words = splice_range(transcript.words, start_ms, end_ms, new_words);

    let tmp = dir.join(format!("{TRANSCRIPT_FILE}.tmp"));
    fs::write(&tmp, serde_json::to_string(&transcript).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &t_path).map_err(|e| e.to_string())?;

    // Drop stale manual word edits inside the re-transcribed range.
    let mut edits = load_edits(app, job_id);
    let before = edits.len();
    edits.retain(|e| e.start < start_ms || e.start >= end_ms);
    if edits.len() != before {
        let etmp = dir.join(format!("{EDITS_FILE}.tmp"));
        if let Ok(s) = serde_json::to_string_pretty(&edits) {
            let _ = fs::write(&etmp, s).and_then(|_| fs::rename(&etmp, dir.join(EDITS_FILE)));
        }
    }

    load(app, job_id)
}

/// Replace all words in `start_ms..end_ms` with `replacement` and keep sorted order.
fn splice_range(mut words: Vec<Word>, start_ms: u64, end_ms: u64, replacement: Vec<Word>) -> Vec<Word> {
    words.retain(|w| w.start < start_ms || w.start >= end_ms);
    words.extend(replacement);
    words.sort_by_key(|w| w.start);
    words
}

/// The saved transcript with the user's word fixes applied.
pub fn load(app: &AppHandle, job_id: &str) -> Result<Transcript, String> {
    let path = jobs::job_dir(app, job_id)?.join(TRANSCRIPT_FILE);
    let text = fs::read_to_string(path).map_err(|e| tr!("No transcript yet: {e}", "Todavía no hay transcripción: {e}"))?;
    let mut t: Transcript =
        serde_json::from_str(&text).map_err(|e| tr!("transcript.json is invalid: {e}", "transcript.json no es válido: {e}"))?;
    // Transcripts saved before the repeat filter existed may still hold
    // whisper's loops; filtering again is harmless on ones that don't.
    t.words = collapse_repeats(std::mem::take(&mut t.words));
    apply_edits(&mut t.words, &load_edits(app, job_id));
    apply_fixes(&mut t.words, &settings::load(app).unwrap_or_default().word_fixes);
    Ok(t)
}

/// The user's fixes to single words of one job, made on the review screen.
pub const EDITS_FILE: &str = "word_edits.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WordEdit {
    /// Start of the word (ms), which identifies it.
    pub start: u64,
    /// New text; empty removes the word.
    pub text: String,
}

fn load_edits(app: &AppHandle, job_id: &str) -> Vec<WordEdit> {
    jobs::job_dir(app, job_id)
        .ok()
        .and_then(|d| fs::read_to_string(d.join(EDITS_FILE)).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Save fixes to words (each identified by its start) and return the
/// transcript with them applied. A word can become several ("dela" → "de
/// la"), timed as one.
pub fn edit_words(app: &AppHandle, job_id: &str, fixes: Vec<WordEdit>) -> Result<Transcript, String> {
    let mut edits = load_edits(app, job_id);
    for fix in fixes {
        let text = fix.text.split_whitespace().collect::<Vec<_>>().join(" ");
        edits.retain(|e| e.start != fix.start);
        edits.push(WordEdit { start: fix.start, text });
    }
    edits.sort_by_key(|e| e.start);
    let dir = jobs::job_dir(app, job_id)?;
    let tmp = dir.join(format!("{EDITS_FILE}.tmp"));
    fs::write(&tmp, serde_json::to_string_pretty(&edits).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    fs::rename(&tmp, dir.join(EDITS_FILE)).map_err(|e| e.to_string())?;
    load(app, job_id)
}

/// Replace (or, with empty text, remove) the words the user fixed.
pub fn apply_edits(words: &mut Vec<Word>, edits: &[WordEdit]) {
    if edits.is_empty() {
        return;
    }
    for w in words.iter_mut() {
        if let Some(e) = edits.iter().find(|e| e.start == w.start) {
            w.text = e.text.clone();
        }
    }
    words.retain(|w| !w.text.is_empty());
}

/// The vocabulary as one punctuated line ("Followsito, panda, Silksong.").
/// Whisper copies the hint's style: a bare lowercase list made it drop
/// accents and punctuation in tests, a punctuated line did not. No label
/// ("Words:") so it doesn't push any language.
fn vocabulary_prompt(words: &[String]) -> Option<String> {
    let words: Vec<&str> = words.iter().map(|w| w.trim()).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return None;
    }
    let line = words.join(", ");
    let mut chars = line.chars();
    let first = chars.next()?;
    Some(format!("{}{}.", first.to_uppercase(), chars.as_str()))
}

/// Replace whole words (case-insensitive), keeping the punctuation around
/// them and capitalizing the fix if the original was capitalized. A fix can
/// span several words ("polo ncito" → "followsito").
pub fn apply_fixes(words: &mut Vec<Word>, fixes: &[crate::settings::WordFix]) {
    for fix in fixes {
        let from: Vec<String> = fix.from.split_whitespace().map(normalize).collect();
        if from.is_empty() || from.iter().any(String::is_empty) || fix.to.trim().is_empty() {
            continue;
        }
        let mut i = 0;
        while i + from.len() <= words.len() {
            let hit = (0..from.len()).all(|k| normalize(&words[i + k].text) == from[k]);
            if !hit {
                i += 1;
                continue;
            }
            let first = &words[i].text;
            let last = &words[i + from.len() - 1].text;
            let lead: String = first.chars().take_while(|c| !c.is_alphanumeric()).collect();
            let trail: String = {
                let t: Vec<char> = last.chars().rev().take_while(|c| !c.is_alphanumeric()).collect();
                t.into_iter().rev().collect()
            };
            let capital = first.chars().find(|c| c.is_alphanumeric()).is_some_and(char::is_uppercase);
            let mut to = fix.to.trim().to_string();
            if capital {
                let mut c = to.chars();
                if let Some(f) = c.next() {
                    to = f.to_uppercase().chain(c).collect();
                }
            }
            let end = words[i + from.len() - 1].end;
            words[i].text = format!("{lead}{to}{trail}");
            words[i].end = end;
            words.drain(i + 1..i + from.len());
            i += 1;
        }
    }
}

/// "[00:01:02.380 --> 00:01:02.820]   Hola," → the word, in ms.
fn parse_live_word(line: &str) -> Option<Word> {
    let rest = line.strip_prefix('[')?;
    let (times, text) = rest.split_once(']')?;
    let (from, to) = times.split_once("-->")?;
    let ms = |t: &str| -> Option<u64> {
        let mut parts = t.trim().split(':');
        let (h, m, s) = (parts.next()?, parts.next()?, parts.next()?);
        let secs: f64 = s.parse().ok()?;
        Some(h.parse::<u64>().ok()? * 3_600_000 + m.parse::<u64>().ok()? * 60_000 + (secs * 1000.0).round() as u64)
    };
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(Word { start: ms(from)?, end: ms(to)?, text: text.to_string() })
}

/// "whisper_print_progress_callback: progress =  42%" → 42.0
fn parse_whisper_progress(line: &str) -> Option<f64> {
    let rest = line.split("progress =").nth(1)?;
    rest.trim().trim_end_matches('%').trim().parse().ok()
}

/// One stretch of speech found by the VAD, in ms on the source's clock
/// (`orig`) and on the speech-only clock whisper works on (`vad`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct SpeechChunk {
    orig_start: u64,
    orig_end: u64,
    vad_start: u64,
    vad_end: u64,
}

/// whisper.cpp logs each chunk: "vad_segment_info: orig_start: 87.39,
/// orig_end: 89.50, vad_start: 13.21, vad_end: 15.32" (seconds).
fn parse_speech_chunk(line: &str) -> Option<SpeechChunk> {
    let rest = line.split("vad_segment_info:").nth(1)?;
    let value = |key: &str| -> Option<u64> {
        let v = rest.split(key).nth(1)?.trim_start_matches(':').split(',').next()?.trim();
        v.parse::<f64>().ok().map(|s| (s * 1000.0).round() as u64)
    };
    Some(SpeechChunk {
        orig_start: value("orig_start")?,
        orig_end: value("orig_end")?,
        vad_start: value("vad_start")?,
        vad_end: value("vad_end")?,
    })
}

/// A time on the speech-only clock → the source's clock. Between two chunks
/// (the bit of silence whisper puts between them) it belongs to the next
/// chunk: a word starting there begins the speech after the pause.
/// (whisper.cpp snaps to the nearer chunk, which puts it before the pause.)
fn to_source_time(t: u64, chunks: &[SpeechChunk]) -> u64 {
    let Some(first) = chunks.first() else { return t };
    if t <= first.vad_start {
        return first.orig_start;
    }
    for (i, c) in chunks.iter().enumerate() {
        if t <= c.vad_end {
            return c.orig_start + (t - c.vad_start).min(c.orig_end - c.orig_start);
        }
        if let Some(next) = chunks.get(i + 1) {
            if t < next.vad_start {
                return next.orig_start;
            }
        }
    }
    chunks.last().map_or(t, |c| c.orig_end)
}

/// whisper.cpp's DTW preset for a model file name ("large-v3-turbo" →
/// "large.v3.turbo").
fn dtw_preset(model: &str) -> String {
    model.replace('-', ".")
}

fn parse_whisper_json(raw: &serde_json::Value, duration_ms: u64, chunks: &[SpeechChunk]) -> Transcript {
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
            // The DTW time of the word's first token (centiseconds on the
            // speech clock; -1 when DTW didn't run).
            let dtw = first["t_dtw"].as_i64().filter(|&t| t >= 0);
            if let (Some(t), false) = (dtw, chunks.is_empty()) {
                start = to_source_time(t as u64 * 10, chunks);
                end = start + spoken.max(100);
            } else if end > start + spoken + 1000 {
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

/// The longest phrase checked for repeat loops: whisper repeats whole
/// sentences ("O sea, te sube la estamina y aparte puedes hacer parry." ×11).
const MAX_LOOP_WORDS: usize = 40;

/// Drop whisper's repeat loops: the same words over and over, back to back.
/// A phrase of 4+ words repeated 3+ times in a row keeps one occurrence
/// (nobody says a whole sentence three times running); a shorter one keeps
/// two, and one word needs 5+ repeats, so real emphasis ("no, no, no")
/// survives. Repeats with other words between them are real speech
/// (catchphrases) and stay. Applied whenever a transcript is read, so it
/// fixes existing jobs too.
pub fn collapse_repeats(words: Vec<Word>) -> Vec<Word> {
    let norm: Vec<String> = words.iter().map(|w| normalize(&w.text)).collect();
    let mut keep = vec![true; words.len()];
    let mut i = 0;
    while i < words.len() {
        // The loop starting here that covers the most words; on a tie the
        // shortest phrase, so "A B A B A B" is "A B" ×3, not "A B A B" ×1.5.
        let mut best: Option<(usize, usize)> = None;
        for n in 1..=MAX_LOOP_WORDS {
            let min_reps = if n == 1 { 5 } else { 3 };
            if i + n * min_reps > words.len() {
                break;
            }
            let phrase = &norm[i..i + n];
            let mut reps = 1;
            while i + (reps + 1) * n <= words.len() && &norm[i + reps * n..i + (reps + 1) * n] == phrase {
                reps += 1;
            }
            if reps >= min_reps && best.is_none_or(|(bn, br)| reps * n > bn * br) {
                best = Some((n, reps));
            }
        }
        match best {
            Some((n, reps)) => {
                let kept = if n >= 4 { 1 } else { 2 };
                for k in keep.iter_mut().skip(i + kept * n).take((reps - kept) * n) {
                    *k = false;
                }
                i += reps * n;
            }
            None => i += 1,
        }
    }
    words.into_iter().zip(keep).filter(|(_, k)| *k).map(|(w, _)| w).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_speech_chunks_and_maps_times() {
        let line = "whisper_vad_segments_from_samples: vad_segment_info: orig_start: 87.39, orig_end: 89.50, vad_start: 13.21, vad_end: 15.32";
        let c = parse_speech_chunk(line).unwrap();
        assert_eq!(c, SpeechChunk { orig_start: 87_390, orig_end: 89_500, vad_start: 13_210, vad_end: 15_320 });
        assert_eq!(parse_speech_chunk("whisper_init: loading model"), None);

        let next = SpeechChunk { orig_start: 94_590, orig_end: 96_410, vad_start: 15_520, vad_end: 17_340 };
        let chunks = [c, next];
        // Inside a chunk: same offset from its start.
        assert_eq!(to_source_time(14_000, &chunks), 88_180);
        // In the silence between chunks: the start of the next one, not
        // the end of the one before the pause.
        assert_eq!(to_source_time(15_330, &chunks), 94_590);
        assert_eq!(to_source_time(15_510, &chunks), 94_590);
        assert_eq!(to_source_time(16_000, &chunks), 95_070);
        // Outside every chunk: the nearest end.
        assert_eq!(to_source_time(0, &chunks), 87_390);
        assert_eq!(to_source_time(99_000, &chunks), 96_410);
        assert_eq!(dtw_preset("large-v3-turbo"), "large.v3.turbo");
    }

    #[test]
    fn uses_dtw_times_when_there_are_any() {
        let tok = |text: &str, from: u64, to: u64, dtw: i64| json!({"text": text, "offsets": {"from": from, "to": to}, "t_dtw": dtw});
        let raw = json!({"transcription": [
            {"offsets": {"from": 89_290, "to": 89_390}, "text": " A", "tokens": [tok(" A", 15_220, 15_300, 1_533)]},
            {"offsets": {"from": 89_330, "to": 89_470}, "text": " esa", "tokens": [tok(" esa", 15_300, 15_370, 1_540)]},
        ]});
        let chunks = [
            SpeechChunk { orig_start: 87_390, orig_end: 89_500, vad_start: 13_210, vad_end: 15_320 },
            SpeechChunk { orig_start: 94_590, orig_end: 96_410, vad_start: 15_520, vad_end: 17_340 },
        ];
        let t = parse_whisper_json(&raw, 0, &chunks);
        // Both start after the pause (whisper's own times put them before it).
        assert_eq!(t.words[0].start, 94_590);
        assert_eq!(t.words[1].start, 94_590);
        // Without chunk times, whisper's own times are kept.
        let t = parse_whisper_json(&raw, 0, &[]);
        assert_eq!(t.words[0].start, 89_290);
    }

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
    fn builds_vocabulary_prompt() {
        let v = vec!["followsito".into(), " panda ".into(), "".into(), "Silksong".into()];
        assert_eq!(vocabulary_prompt(&v).as_deref(), Some("Followsito, panda, Silksong."));
        assert_eq!(vocabulary_prompt(&[]), None);
    }

    #[test]
    fn applies_word_fixes() {
        use crate::settings::WordFix;
        let mut ws = words("Muchas gracias por ese poloncito. ¡Poloncito! el de Tata");
        apply_fixes(
            &mut ws,
            &[
                WordFix { from: "poloncito".into(), to: "followsito".into() },
                WordFix { from: "de tata".into(), to: "de panda".into() },
            ],
        );
        assert_eq!(joined(&ws), "Muchas gracias por ese followsito. ¡Followsito! el de panda");
    }

    #[test]
    fn parses_live_words() {
        assert_eq!(
            parse_live_word("[01:02:03.380 --> 01:02:03.820]   Hola,"),
            Some(Word { start: 3_723_380, end: 3_723_820, text: "Hola,".into() })
        );
        assert_eq!(parse_live_word("[00:00:01.350 --> 00:00:01.450]  "), None);
        assert_eq!(parse_live_word("whisper_init: loading"), None);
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
        let t = parse_whisper_json(&raw, 22_074_081, &[]);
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
        let t = parse_whisper_json(&raw, 0, &[]);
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
            "el amuleto ¿Qué es lo que se llama? y ya"
        );
        // A whole sentence, longer than a short phrase.
        let sentence = "O sea, te sube la estamina y aparte puedes hacer parry. ";
        let ws = words(&format!("coño. {}jejeje", sentence.repeat(11)).replace("  ", " "));
        assert_eq!(joined(&collapse_repeats(ws)), format!("coño. {}jejeje", sentence));
        // Short phrases keep two, like real emphasis.
        let ws = words("ven acá ven acá ven acá ven acá ya");
        assert_eq!(joined(&collapse_repeats(ws)), "ven acá ven acá ya");
    }

    #[test]
    fn keeps_catchphrases_and_sentences_said_twice() {
        let twice = "te sube la estamina y puedes hacer parry. te sube la estamina y puedes hacer parry. bien";
        assert_eq!(joined(&collapse_repeats(words(twice))), twice);
        let apart = "increíble los dados y luego increíble los dados otra vez increíble los dados";
        assert_eq!(joined(&collapse_repeats(words(apart))), apart);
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
        let t = parse_whisper_json(&raw, 0, &[]);
        assert!(t.words[1].start >= t.words[0].start);
        assert!(t.words[1].end >= t.words[1].start);
    }

    #[test]
    fn edits_replace_or_remove_words() {
        let mut words = vec![
            Word { start: 0, end: 100, text: "tata".into() },
            Word { start: 100, end: 200, text: "eh".into() },
            Word { start: 200, end: 300, text: "hola".into() },
        ];
        let edits = [
            WordEdit { start: 0, text: "panda".into() },
            WordEdit { start: 100, text: String::new() },
            WordEdit { start: 999, text: "nadie".into() },
        ];
        apply_edits(&mut words, &edits);
        let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["panda", "hola"]);
    }

    #[test]
    fn splices_retranscribed_range() {
        let orig = vec![
            Word { start: 100, end: 200, text: "before".into() },
            Word { start: 1000, end: 1500, text: "old".into() },
            Word { start: 3000, end: 3200, text: "after".into() },
        ];
        let rep = vec![
            Word { start: 1050, end: 1200, text: "new".into() },
            Word { start: 1220, end: 1450, text: "words".into() },
        ];
        let out = splice_range(orig, 1000, 2000, rep);
        let texts: Vec<&str> = out.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, vec!["before", "new", "words", "after"]);
    }
}
