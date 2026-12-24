//! Key words: the words of a clip that carry the moment ("NO PUEDE SER",
//! "GG"), drawn in their own color and size (`captions.rs`) when the
//! caption style has `key_words` on.
//!
//! Picked for free, with no AI: the user's reaction words (Settings), and
//! words said clearly louder than the streamer's usual voice in the clip
//! (the loudness the scoring step measured). At most one word in
//! `KEY_EVERY`, so they stay special. The user marks or unmarks any word
//! in Review; marks are kept in `keywords.json` by the word's start (ms),
//! like word fixes, and win over the automatic choice.
//!
//! With an AI (local or cloud, `ai::Session`), the AI picks them instead:
//! the punchline, not just the loud words. It runs at the end of AI picking
//! while the model is loaded (when the caption style has key words on), and
//! from Review (`pick_with_ai`), never at render. Its picks are kept per
//! clip with a fingerprint of the clip's words (`AiPick`), and used while
//! the words are the same; other clips get the free picks. The user's marks
//! win over both.
//!
//! Captions translated into another language have no key words: the
//! translated words don't line up with the spoken ones.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use crate::ctx::AppHandle;
#[cfg(feature = "gui")]
use crate::ctx::{Emitter, Manager};

use crate::ai::{Engine, Session};
use crate::jobs;
use crate::scoring::{self, Clip, FLOOR_DB, FRAME_MS};
use crate::settings;
use crate::tasks::{StepError, Task, Tasks};
use crate::transcribe::{normalize, Word};

pub const FILE: &str = "keywords.json";
/// A word this many dB over the clip's usual voice is a shout.
const LOUD_DB: f32 = 8.0;
/// At most one automatic key word in this many words.
const KEY_EVERY: usize = 5;
/// Words too common to be key just for being loud.
const COMMON: &[&str] = &[
    "a", "al", "con", "de", "del", "el", "en", "es", "la", "las", "le", "lo", "los", "me", "mi", "no", "o", "pa", "para", "por",
    "que", "se", "si", "su", "te", "tu", "un", "una", "y", "ya", "yo", "and", "i", "in", "is", "it", "of", "on", "or", "the", "to",
    "you", "it's", "im", "a", "an", "at", "be", "but", "for", "my", "so", "that", "this", "we",
];

/// The AI picks at most one word in this many (fewer is fine).
const AI_EVERY: usize = 3;
/// Clips per AI request.
const AI_BATCH: usize = 6;
/// A line of the clip, as the AI sees it, ends after a pause this long
/// (ms) or this many words.
const LINE_PAUSE: u64 = 600;
const LINE_WORDS: usize = 12;
/// Progress of `pick_with_ai`: `{ jobId, detail }`.
pub const EVENT_PROGRESS: &str = "keywords-progress";

/// The user's marks: words made key (`on`) or not (`off`), by start (ms),
/// and the AI's picks per clip (in the same file, `keywords.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Marks {
    pub on: BTreeSet<u64>,
    pub off: BTreeSet<u64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub ai: BTreeMap<String, AiPick>,
}

/// The AI's key words for a clip, while its words stay `said`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AiPick {
    /// `fingerprint` of the clip's words when picked.
    pub said: u64,
    pub keys: BTreeSet<u64>,
}

/// What picking key words needs from a job, loaded once.
pub struct Picker {
    marks: Marks,
    loudness: Vec<f32>,
    reactions: Vec<Vec<String>>,
}

/// The words of `clip`.
fn clip_words<'a>(clip: &Clip, words: &'a [Word]) -> Vec<&'a Word> {
    words.iter().filter(|w| w.start >= clip.start && w.start < clip.end).collect()
}

/// Which words a clip has (FNV-1a over starts and text): the AI's picks
/// hold while it's the same.
fn fingerprint(words: &[&Word]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for w in words {
        for b in w.start.to_le_bytes().iter().chain(w.text.as_bytes()).chain(b"\0") {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h
}

impl Picker {
    pub fn load(app: &AppHandle, job_id: &str) -> Self {
        let reaction_words = settings::load(app).unwrap_or_default().reaction_words;
        Self::new(load(app, job_id), scoring::loudness(app, job_id).unwrap_or_default(), &reaction_words)
    }

    fn new(marks: Marks, loudness: Vec<f32>, reaction_words: &[String]) -> Self {
        let reactions = reaction_words
            .iter()
            .map(|r| normalize(r).split_whitespace().map(String::from).collect::<Vec<_>>())
            .filter(|r| !r.is_empty())
            .collect();
        Self { marks, loudness, reactions }
    }

    /// The key words of a clip, by start (ms): picked, plus the user's
    /// marks.
    pub fn for_clip(&self, clip: &Clip, words: &[Word]) -> BTreeSet<u64> {
        let words = clip_words(clip, words);
        let mut keys = match self.ai_keys(clip, &words) {
            Some(keys) => keys.clone(),
            None => self.auto(&words),
        };
        keys.retain(|s| !self.marks.off.contains(s));
        keys.extend(words.iter().map(|w| w.start).filter(|s| self.marks.on.contains(s)));
        keys
    }

    /// The AI's picks for the clip, if they're for its current words.
    fn ai_keys(&self, clip: &Clip, words: &[&Word]) -> Option<&BTreeSet<u64>> {
        self.marks.ai.get(&clip.id).filter(|p| p.said == fingerprint(words)).map(|p| &p.keys)
    }

    /// The words picked without the user or the AI.
    fn auto(&self, words: &[&Word]) -> BTreeSet<u64> {
        if words.is_empty() {
            return BTreeSet::new();
        }
        let norm: Vec<String> = words.iter().map(|w| normalize(&w.text)).collect();
        // Reaction words and phrases: every word of the phrase.
        let mut reaction = vec![false; words.len()];
        for phrase in &self.reactions {
            for i in 0..words.len().saturating_sub(phrase.len() - 1) {
                if phrase.iter().enumerate().all(|(k, p)| &norm[i + k] == p) {
                    reaction[i..i + phrase.len()].iter_mut().for_each(|r| *r = true);
                }
            }
        }
        // Shouts: clearly over the clip's usual voice.
        let loud: Vec<f32> = words.iter().map(|w| self.level(w)).collect();
        let mut sorted = loud.clone();
        sorted.sort_by(f32::total_cmp);
        let voice = sorted[sorted.len() / 2];
        let shout = |i: usize| {
            loud[i] > FLOOR_DB && loud[i] >= voice + LOUD_DB && norm[i].chars().count() >= 3 && !COMMON.contains(&norm[i].as_str())
        };

        // Candidates: each run of reaction words (a phrase) and each shout.
        let mut units: Vec<(std::ops::Range<usize>, bool, f32)> = Vec::new();
        let mut i = 0;
        while i < words.len() {
            if reaction[i] {
                let from = i;
                while i < words.len() && reaction[i] {
                    i += 1;
                }
                let peak = loud[from..i].iter().copied().fold(FLOOR_DB, f32::max);
                units.push((from..i, true, peak));
            } else {
                if shout(i) {
                    units.push((i..i + 1, false, loud[i]));
                }
                i += 1;
            }
        }
        // Reactions first, then the loudest; one in `KEY_EVERY` words.
        units.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.total_cmp(&a.2)));
        units.truncate(words.len().div_ceil(KEY_EVERY).max(1));
        units.into_iter().flat_map(|(r, _, _)| r).map(|i| words[i].start).collect()
    }

    /// How loud a word is: the loudest moment it covers.
    fn level(&self, w: &Word) -> f32 {
        (w.start / FRAME_MS..=w.end / FRAME_MS)
            .map(|f| self.loudness.get(f as usize).copied().unwrap_or(FLOOR_DB))
            .fold(FLOOR_DB, f32::max)
    }
}

/// Ask the AI for the key words of `clips` (those whose words it hasn't
/// seen yet, unless `again`), in batches; saved after each batch, so a
/// cancelled run keeps what's done.
pub fn ensure_ai(
    app: &AppHandle,
    session: &Session,
    job_id: &str,
    clips: &[&Clip],
    words: &[Word],
    again: bool,
    report: &dyn Fn(&str),
) -> Result<(), StepError> {
    let marks = load(app, job_id);
    let todo: Vec<(&Clip, Vec<&Word>)> = clips
        .iter()
        .map(|c| (*c, clip_words(c, words)))
        .filter(|(c, w)| !w.is_empty() && (again || marks.ai.get(&c.id).is_none_or(|p| p.said != fingerprint(w))))
        .collect();
    let batches: Vec<_> = todo.chunks(AI_BATCH).collect();
    for (n, batch) in batches.iter().enumerate() {
        report(&match session.cloud_label() {
            Some(name) => tr!("Picking key words with {name} ({} of {})", "Eligiendo palabras clave con {name} ({} de {})", n + 1, batches.len()),
            None => tr!("Picking key words ({} of {})", "Eligiendo palabras clave ({} de {})", n + 1, batches.len()),
        });
        let user = ai_prompt(batch);
        let words_in: usize = batch.iter().map(|(_, w)| w.len()).sum();
        let answer = session.ask(AI_SYSTEM, &user, &ai_schema(Some(batch.len())), &ai_schema(None), (words_in as u32 * 2 + 200).min(3000))?;
        let picked = parse_ai(&answer, batch).map_err(|e| StepError::Failed(tr!("Couldn't pick key words: {e}", "No se pudieron elegir las palabras clave: {e}")))?;
        // Saved on top of the file as it is now: the user may have marked
        // words meanwhile.
        let mut marks = load(app, job_id);
        for ((clip, w), keys) in batch.iter().zip(picked) {
            marks.ai.insert(clip.id.clone(), AiPick { said: fingerprint(w), keys });
        }
        save(app, job_id, &marks)?;
    }
    Ok(())
}

/// Pick key words with the AI from Review: for `again` (picked anew) and
/// every other kept clip it hasn't seen, as the job's task, with the AI
/// set for picking (cloud, else the local model).
pub fn pick_with_ai(app: &AppHandle, job_id: &str, again: Vec<String>) -> Result<ForReview, String> {
    let clips = scoring::load_clips(app, job_id)?;
    let words = crate::transcribe::collapse_repeats(crate::transcribe::load(app, job_id)?.words);
    let tasks = app.state::<Tasks>();
    let task = tasks.start(job_id).ok_or_else(|| tr!("This job is already running.", "Este trabajo ya está en curso."))?;
    struct Done<'a>(&'a Tasks, &'a str);
    impl Drop for Done<'_> {
        fn drop(&mut self) {
            self.0.finish(self.1);
        }
    }
    let _done = Done(&tasks, job_id);
    let report = |detail: &str| {
        let _ = app.emit(EVENT_PROGRESS, json!({ "jobId": job_id, "detail": detail }));
    };
    let run = |task: &Task| -> Result<(), StepError> {
        let engine = if settings::load(app).unwrap_or_default().pick_mode == "cloud" { Engine::Cloud } else { Engine::Local };
        let session = Session::open(app, task, job_id, engine, &report)?;
        // The clips asked for again first, so they're done even if Cancel
        // comes during the others.
        let forced: Vec<&Clip> = clips.iter().filter(|c| again.contains(&c.id)).collect();
        ensure_ai(app, &session, job_id, &forced, &words, true, &report)?;
        let rest: Vec<&Clip> = clips.iter().filter(|c| c.keep && !again.contains(&c.id)).collect();
        ensure_ai(app, &session, job_id, &rest, &words, false, &report)
    };
    match run(&task) {
        Ok(()) => Ok(for_review(app, job_id, &clips, &words)),
        Err(StepError::Cancelled) => Err(CANCELLED.into()),
        Err(StepError::Failed(m)) => {
            log::warn!("job {job_id}: key words with AI failed: {m}");
            Err(m)
        }
    }
}

/// What `pick_with_ai` fails with when cancelled (the UI matches it).
pub const CANCELLED: &str = "cancelled";

const AI_SYSTEM: &str = "You pick the key words in the captions of short vertical clips from livestreams. \
Key words are drawn bigger and in color, so viewers catch the moment at a glance: the punchline, the \
reaction (\"no puede ser\", \"what\"), the surprising word, a name or number that matters. \
Pick few: often one or two per line, none in lines that only set things up, and never more than one \
word in three. A short phrase counts as its words; pick all of them. Never pick filler (articles, \
\"like\", \"um\", \"o sea\"), chat commands or words that are only repeated. \
Each word is shown with its number in brackets; answer with the numbers, for every clip in order, \
and only with JSON.";

/// The clips' words, numbered, in lines.
fn ai_prompt(clips: &[(&Clip, Vec<&Word>)]) -> String {
    let mut out = format!("Pick the key words of each of these {} clips:\n", clips.len());
    for (n, (clip, words)) in clips.iter().enumerate() {
        out += &format!("\nClip {} (\"{}\"):\n", n + 1, clip.title.trim());
        let mut in_line = 0;
        for (i, w) in words.iter().enumerate() {
            let pause = i > 0 && w.start.saturating_sub(words[i - 1].end) > LINE_PAUSE;
            if i > 0 && (pause || in_line >= LINE_WORDS) {
                out.push('\n');
                in_line = 0;
            } else if i > 0 {
                out.push(' ');
            }
            out += &format!("[{i}]{}", w.text.trim());
            in_line += 1;
        }
        out.push('\n');
    }
    out
}

fn ai_schema(count: Option<usize>) -> Value {
    let clip = json!({
        "type": "object",
        "properties": {"keys": {"type": "array", "items": {"type": "integer"}}},
        "required": ["keys"],
        "additionalProperties": false
    });
    let mut clips = json!({"type": "array", "items": clip});
    if let Some(n) = count {
        clips["minItems"] = json!(n);
        clips["maxItems"] = json!(n);
    }
    json!({
        "type": "object",
        "properties": {"clips": clips},
        "required": ["clips"],
        "additionalProperties": false
    })
}

/// Each clip's key words (starts) from the answer: numbers out of range
/// dropped, and no more than one in `AI_EVERY` words (the first ones).
fn parse_ai(answer: &Value, clips: &[(&Clip, Vec<&Word>)]) -> Result<Vec<BTreeSet<u64>>, String> {
    let got = answer["clips"].as_array().ok_or("no clips in the answer")?;
    if got.len() != clips.len() {
        return Err(format!("{} clips in the answer, {} asked", got.len(), clips.len()));
    }
    Ok(clips
        .iter()
        .zip(got)
        .map(|((_, words), c)| {
            let most = words.len().div_ceil(AI_EVERY).max(1);
            let mut seen = BTreeSet::new();
            c["keys"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_u64())
                .filter_map(|i| words.get(i as usize).map(|w| w.start))
                .filter(|s| seen.insert(*s))
                .take(most)
                .collect()
        })
        .collect())
}

fn save(app: &AppHandle, job_id: &str, m: &Marks) -> Result<(), String> {
    let path = jobs::job_dir(app, job_id)?.join(FILE);
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(m).map_err(|e| e.to_string())?)
        .and_then(|_| fs::rename(&tmp, &path))
        .map_err(|e| e.to_string())
}

pub fn load(app: &AppHandle, job_id: &str) -> Marks {
    jobs::job_dir(app, job_id)
        .ok()
        .and_then(|d| fs::read_to_string(d.join(FILE)).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Make the word starting at `start` key (`Some(true)`), not key
/// (`Some(false)`), or leave it to the automatic choice (`None`).
pub fn mark(app: &AppHandle, job_id: &str, start: u64, key: Option<bool>) -> Result<(), String> {
    let mut m = load(app, job_id);
    m.on.remove(&start);
    m.off.remove(&start);
    match key {
        Some(true) => m.on.insert(start),
        Some(false) => m.off.insert(start),
        None => false,
    };
    save(app, job_id, &m)
}

/// What Review shows: each clip's key words (start ms), which of them the
/// user marked, and the clips whose picks are the AI's.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForReview {
    pub clips: BTreeMap<String, Vec<u64>>,
    pub marks: ReviewMarks,
    pub ai: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ReviewMarks {
    pub on: BTreeSet<u64>,
    pub off: BTreeSet<u64>,
}

pub fn for_review(app: &AppHandle, job_id: &str, clips: &[Clip], words: &[Word]) -> ForReview {
    let picker = Picker::load(app, job_id);
    ForReview {
        clips: clips.iter().map(|c| (c.id.clone(), picker.for_clip(c, words).into_iter().collect())).collect(),
        ai: clips.iter().filter(|c| picker.ai_keys(c, &clip_words(c, words)).is_some()).map(|c| c.id.clone()).collect(),
        marks: ReviewMarks { on: picker.marks.on.clone(), off: picker.marks.off.clone() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(start: u64, text: &str) -> Word {
        Word { start, end: start + 400, text: text.into() }
    }

    fn clip() -> Clip {
        Clip {
            id: "c".into(),
            start: 0,
            end: 60_000,
            title: String::new(),
            reasons: vec![],
            score: 0,
            keep: true,
            output: None,
            rendered_key: None,
            ai_note: None,
            layout: None,
            track: None,
            show_captions: None,
            tighten_pauses: false,
            cover_ms: None,
            hook_text: None,
        }
    }

    /// Loudness every 500 ms: -30 dB, with these words' frames at `db`.
    fn loudness(loud: &[(u64, f32)]) -> Vec<f32> {
        let mut l = vec![-30.0; 200];
        for &(start, db) in loud {
            l[(start / FRAME_MS) as usize] = db;
        }
        l
    }

    fn sentence() -> Vec<Word> {
        // "me mató con un solo golpe qué asco de juego no mames"
        ["me", "mató", "con", "un", "solo", "golpe", "qué", "asco", "de", "juego", "no", "mames"]
            .iter()
            .enumerate()
            .map(|(i, t)| w(i as u64 * 1000, t))
            .collect()
    }

    #[test]
    fn picks_reactions_and_shouts() {
        let words = sentence();
        // "golpe" shouted, "de" shouted too but too common.
        let p = Picker::new(Marks::default(), loudness(&[(5000, -12.0), (8000, -10.0)]), &["no mames".into()]);
        let keys = p.for_clip(&clip(), &words);
        assert_eq!(keys, BTreeSet::from([5000, 10_000, 11_000]), "golpe + no mames");
    }

    #[test]
    fn keeps_them_rare() {
        // Every word shouted: one key word in five.
        let words = sentence();
        let all: Vec<(u64, f32)> = words.iter().map(|w| (w.start, -5.0)).collect();
        let mut l = loudness(&all);
        // The usual voice is the median, so make most words normal.
        l.iter_mut().take(4).for_each(|x| *x = -30.0);
        let p = Picker::new(Marks::default(), l, &[]);
        assert!(p.for_clip(&clip(), &words).len() <= 3);
    }

    #[test]
    fn the_users_marks_win() {
        let words = sentence();
        let marks = Marks { on: BTreeSet::from([1000]), off: BTreeSet::from([5000]), ..Default::default() };
        let p = Picker::new(marks, loudness(&[(5000, -12.0)]), &[]);
        assert_eq!(p.for_clip(&clip(), &words), BTreeSet::from([1000]));
    }

    #[test]
    fn the_ais_picks_replace_the_free_ones_while_the_words_hold() {
        let words = sentence();
        let refs: Vec<&Word> = words.iter().collect();
        let ai = AiPick { said: fingerprint(&refs), keys: BTreeSet::from([7000]) };
        let marks = Marks { on: BTreeSet::from([1000]), ai: BTreeMap::from([("c".to_string(), ai.clone())]), ..Default::default() };
        let p = Picker::new(marks, loudness(&[(5000, -12.0)]), &[]);
        // "asco" from the AI, "mató" marked; the shout "golpe" not.
        assert_eq!(p.for_clip(&clip(), &words), BTreeSet::from([1000, 7000]));
        // The words changed (a word fixed): back to the free picks.
        let mut fixed = words.clone();
        fixed[2].text = "con".into();
        fixed[3].text = "uno".into();
        assert_eq!(p.for_clip(&clip(), &fixed), BTreeSet::from([1000, 5000]));
    }

    #[test]
    fn reads_the_ais_answer() {
        let words = sentence();
        let c = clip();
        let batch = vec![(&c, words.iter().collect::<Vec<_>>()), (&c, words[..3].iter().collect())];
        // Out of range, repeated, and too many (12 words: at most 4).
        let answer = json!({"clips": [{"keys": [10, 11, 99, 10, 7, 5, 1]}, {"keys": []}]});
        let got = parse_ai(&answer, &batch).unwrap();
        assert_eq!(got[0], BTreeSet::from([10_000, 11_000, 7000, 5000]));
        assert!(got[1].is_empty());
        assert!(parse_ai(&json!({"clips": [{"keys": []}]}), &batch).is_err());
        let prompt = ai_prompt(&batch);
        assert!(prompt.contains("[0]me [1]mató"), "{prompt}");
    }

    #[test]
    fn quiet_clips_have_none() {
        let p = Picker::new(Marks::default(), loudness(&[]), &["jajaja".into()]);
        assert!(p.for_clip(&clip(), &sentence()).is_empty());
        assert!(Picker::new(Marks::default(), vec![], &[]).for_clip(&clip(), &[]).is_empty());
    }
}

/// Shows the key words picked in a real job's kept clips:
/// `JOB_DIR=<job folder> cargo test live_keywords -- --ignored --nocapture`.
#[cfg(test)]
#[test]
#[ignore]
fn live_keywords() {
    let dir = std::path::PathBuf::from(std::env::var("JOB_DIR").unwrap());
    let read = |f: &str| fs::read_to_string(dir.join(f)).unwrap();
    let clips: Vec<Clip> = serde_json::from_str(&read(scoring::CLIPS_FILE)).unwrap();
    let t: crate::transcribe::Transcript = serde_json::from_str(&read(crate::transcribe::TRANSCRIPT_FILE)).unwrap();
    let words = crate::transcribe::collapse_repeats(t.words);
    let picker = Picker::new(Marks::default(), serde_json::from_str(&read(scoring::LOUDNESS_FILE)).unwrap(), &settings::Settings::default().reaction_words);
    for clip in clips.iter().filter(|c| c.keep) {
        let keys = picker.for_clip(clip, &words);
        let text: Vec<String> = words
            .iter()
            .filter(|w| w.start >= clip.start && w.start < clip.end)
            .map(|w| if keys.contains(&w.start) { w.text.to_uppercase() } else { w.text.clone() })
            .collect();
        println!("\n=== {} ({} key words)\n{}", clip.title, keys.len(), text.join(" "));
    }
}
