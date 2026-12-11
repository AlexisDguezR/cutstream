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
//! Captions translated into another language have no key words: the
//! translated words don't line up with the spoken ones.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use tauri::AppHandle;

use crate::jobs;
use crate::scoring::{self, Clip, FLOOR_DB, FRAME_MS};
use crate::settings;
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

/// The user's marks: words made key (`on`) or not (`off`), by start (ms).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Marks {
    pub on: BTreeSet<u64>,
    pub off: BTreeSet<u64>,
}

/// What picking key words needs from a job, loaded once.
pub struct Picker {
    marks: Marks,
    loudness: Vec<f32>,
    reactions: Vec<Vec<String>>,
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
        let words: Vec<&Word> = words.iter().filter(|w| w.start >= clip.start && w.start < clip.end).collect();
        let mut keys = self.auto(&words);
        keys.retain(|s| !self.marks.off.contains(s));
        keys.extend(words.iter().map(|w| w.start).filter(|s| self.marks.on.contains(s)));
        keys
    }

    /// The words picked without the user.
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
    let path = jobs::job_dir(app, job_id)?.join(FILE);
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(&m).map_err(|e| e.to_string())?)
        .and_then(|_| fs::rename(&tmp, &path))
        .map_err(|e| e.to_string())
}

/// What Review shows: each clip's key words (start ms), and which of them
/// the user marked.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForReview {
    pub clips: BTreeMap<String, Vec<u64>>,
    pub marks: Marks,
}

pub fn for_review(app: &AppHandle, job_id: &str, clips: &[Clip], words: &[Word]) -> ForReview {
    let picker = Picker::load(app, job_id);
    ForReview {
        clips: clips.iter().map(|c| (c.id.clone(), picker.for_clip(c, words).into_iter().collect())).collect(),
        marks: picker.marks,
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
        let marks = Marks { on: BTreeSet::from([1000]), off: BTreeSet::from([5000]) };
        let p = Picker::new(marks, loudness(&[(5000, -12.0)]), &[]);
        assert_eq!(p.for_clip(&clip(), &words), BTreeSet::from([1000]));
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
