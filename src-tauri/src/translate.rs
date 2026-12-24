//! Caption translation: captions in another language than the one spoken
//! (the job's caption language, `JobOptions::subtitle_language`).
//!
//! A clip's words are grouped into lines (a sentence or phrase), and the
//! whole clip goes to the AI at once so it has context: the cloud service
//! set up in Settings when picking uses it, otherwise the free local model.
//! Each translated line keeps its original line's time span, and its words
//! share that span by length, so word-by-word highlighting still works.
//!
//! Translations are made while rendering, only for the clips that need
//! them, and kept in the job's `translations.json`: a line is reused while
//! the clip's words stay the same, and the user can fix any line.
//!
//! When the layout shows the hook, the clip's title is translated in the
//! same request, so the hook is in the captions' language too.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use crate::ctx::AppHandle;

use crate::ai::{Engine, Session};
use crate::jobs::{self, Job};
use crate::scoring::Clip;
use crate::settings;
use crate::tasks::{StepError, Task};
use crate::transcribe::Word;

pub const FILE: &str = "translations.json";
/// A pause longer than this ends a line.
const LINE_PAUSE_MS: u64 = 700;
/// Lines are at most this many words: short enough to stay in step with
/// the video, long enough to translate with sense.
const LINE_MAX_WORDS: usize = 14;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    /// ms on the source's clock.
    pub start: u64,
    pub end: u64,
    /// What was said.
    pub source: String,
    /// The translation; empty removes the line's captions.
    pub text: String,
    /// Fixed by the user.
    #[serde(default)]
    pub edited: bool,
}

/// A clip's title in the captions' language, for the hook.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Title {
    /// The title it translates; a changed title is translated again.
    pub source: String,
    pub text: String,
    /// Fixed by the user.
    #[serde(default)]
    pub edited: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Translations {
    /// The language of every translation here (ISO code). Changing the
    /// job's caption language starts over.
    pub language: String,
    /// By clip id.
    pub clips: BTreeMap<String, Vec<Line>>,
    /// Hook titles, by clip id (files from before the hook have none).
    #[serde(default)]
    pub titles: BTreeMap<String, Title>,
}

/// What the review screen shows: translated lines and hook titles by clip id.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForReview {
    pub lines: BTreeMap<String, Vec<Line>>,
    pub titles: BTreeMap<String, Title>,
}

/// The language captions must be translated into, or None when they stay
/// in the spoken language.
pub fn target(job: &Job) -> Option<String> {
    let lang = job.options.subtitle_language.trim();
    (!lang.is_empty() && lang != "auto" && Some(lang) != job.language.as_deref()).then(|| lang.to_string())
}

/// A language's name for messages to the user, in the UI's language
/// (`language_name` is for prompts, always English).
pub fn display_name(code: &str) -> String {
    if !crate::i18n::spanish() {
        return language_name(code);
    }
    match code {
        "es" => "español",
        "en" => "inglés",
        "pt" => "portugués",
        "fr" => "francés",
        "de" => "alemán",
        "it" => "italiano",
        "ja" => "japonés",
        "ko" => "coreano",
        "zh" => "chino",
        "ru" => "ruso",
        other => return other.to_string(),
    }
    .to_string()
}

pub fn language_name(code: &str) -> String {
    match code {
        "es" => "Spanish",
        "en" => "English",
        "pt" => "Portuguese",
        "fr" => "French",
        "de" => "German",
        "it" => "Italian",
        "ja" => "Japanese",
        "ko" => "Korean",
        "zh" => "Chinese",
        "ru" => "Russian",
        other => return other.to_string(),
    }
    .to_string()
}

pub fn load(app: &AppHandle, job_id: &str) -> Translations {
    jobs::job_dir(app, job_id)
        .ok()
        .and_then(|d| fs::read_to_string(d.join(FILE)).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save(app: &AppHandle, job_id: &str, t: &Translations) -> Result<(), String> {
    let path = jobs::job_dir(app, job_id)?.join(FILE);
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(t).map_err(|e| e.to_string())?)
        .and_then(|_| fs::rename(&tmp, &path))
        .map_err(|e| e.to_string())
}

/// The clip's words grouped into lines to translate: a sentence or phrase,
/// broken at end punctuation, pauses and `LINE_MAX_WORDS`.
fn source_lines(words: &[Word], clip: &Clip) -> Vec<Line> {
    let words: Vec<&Word> = words.iter().filter(|w| w.start >= clip.start && w.start < clip.end).collect();
    let mut lines = Vec::new();
    let mut cur: Vec<&Word> = Vec::new();
    for (i, w) in words.iter().enumerate() {
        cur.push(w);
        let pause = words.get(i + 1).is_none_or(|n| n.start.saturating_sub(w.end) > LINE_PAUSE_MS);
        if pause || cur.len() >= LINE_MAX_WORDS || w.text.ends_with(['.', '!', '?', '…']) {
            let source = cur.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            lines.push(Line { start: cur[0].start, end: w.end.max(cur[0].start + 1), text: String::new(), source, edited: false });
            cur.clear();
        }
    }
    lines
}

/// The saved translation of a clip, if it's still for what the clip says.
fn current<'a>(t: &'a Translations, lang: &str, clip: &Clip, source: &[Line]) -> Option<&'a Vec<Line>> {
    let lines = t.clips.get(&clip.id).filter(|_| t.language == lang)?;
    let same = lines.len() == source.len()
        && lines.iter().zip(source).all(|(a, b)| a.start == b.start && a.end == b.end && a.source == b.source);
    same.then_some(lines)
}

/// Words to caption a clip with: the translation's, timed within each
/// line, or what was said when no translation is wanted (or none is made
/// yet; rendering makes it first).
pub fn caption_words(job: &Job, t: &Translations, clip: &Clip, words: &[Word]) -> Vec<Word> {
    let Some(lang) = target(job) else { return words.to_vec() };
    match current(t, &lang, clip, &source_lines(words, clip)) {
        Some(lines) => timed_words(lines),
        None => words.to_vec(),
    }
}

/// The saved translation of a clip's title, if it's still for its title.
fn current_title<'a>(t: &'a Translations, lang: &str, clip: &Clip) -> Option<&'a Title> {
    let title = clip.title.trim();
    t.titles.get(&clip.id).filter(|x| t.language == lang && !title.is_empty() && x.source == title)
}

/// The hook's text: the title in the captions' language once translated,
/// else as written.
pub fn hook_title<'a>(job: &Job, t: &'a Translations, clip: &'a Clip) -> &'a str {
    if let Some(custom) = clip.hook_text.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return custom;
    }
    target(job)
        .and_then(|lang| current_title(t, &lang, clip))
        .map_or(clip.title.as_str(), |x| x.text.as_str())
}

/// Each line's words share its time span in proportion to their length.
fn timed_words(lines: &[Line]) -> Vec<Word> {
    let mut out = Vec::new();
    for l in lines {
        let parts: Vec<&str> = l.text.split_whitespace().collect();
        let weights: Vec<u64> = parts.iter().map(|p| p.chars().count() as u64 + 1).collect();
        let total: u64 = weights.iter().sum();
        let span = l.end.saturating_sub(l.start).max(1);
        let mut at = 0;
        for (p, w) in parts.iter().zip(&weights) {
            let start = l.start + span * at / total;
            at += w;
            let end = (l.start + span * at / total).max(start + 1);
            out.push(Word { start, end, text: p.to_string() });
        }
    }
    out
}

/// The translated lines of every clip, for the review screen: only those
/// still valid for the job's caption language.
pub fn for_review(app: &AppHandle, job: &Job, clips: &[Clip], words: &[Word]) -> ForReview {
    let Some(lang) = target(job) else { return ForReview::default() };
    let t = load(app, &job.id);
    ForReview {
        lines: clips
            .iter()
            .filter_map(|c| current(&t, &lang, c, &source_lines(words, c)).map(|l| (c.id.clone(), l.clone())))
            .collect(),
        titles: clips
            .iter()
            .filter_map(|c| current_title(&t, &lang, c).map(|x| (c.id.clone(), x.clone())))
            .collect(),
    }
}

/// Translate the clips that need it, with the AI from Settings, and their
/// titles when `titles` (the layout shows the hook). Saves after each
/// clip, so a cancelled run keeps what's done.
pub fn ensure(
    app: &AppHandle,
    task: &Task,
    job: &Job,
    clips: &[&Clip],
    words: &[Word],
    titles: bool,
    report: &dyn Fn(&str),
) -> Result<(), StepError> {
    let Some(lang) = target(job) else { return Ok(()) };
    let mut t = load(app, &job.id);
    if t.language != lang {
        t = Translations { language: lang.clone(), ..Default::default() };
    }
    // Per clip: the lines to translate (none when the saved ones still
    // hold) and the title, when it needs translating.
    let todo: Vec<(&Clip, Vec<Line>, Option<&str>)> = clips
        .iter()
        .map(|c| {
            let src = source_lines(words, c);
            let lines = if current(&t, &lang, c, &src).is_some() { Vec::new() } else { src };
            let title = Some(c.title.trim()).filter(|x| titles && !x.is_empty() && current_title(&t, &lang, c).is_none());
            (*c, lines, title)
        })
        .filter(|(_, lines, title)| !lines.is_empty() || title.is_some())
        .collect();
    if todo.is_empty() {
        return Ok(());
    }
    let s = settings::load(app).unwrap_or_default();
    let engine = if s.pick_mode == "cloud" { Engine::Cloud } else { Engine::Local };
    let session = Session::open(app, task, &job.id, engine, report)?;
    let from = job.language.as_deref().map(language_name);
    let to = language_name(&lang);
    for (n, (clip, src, title)) in todo.iter().enumerate() {
        report(&match session.cloud_label() {
            Some(name) => tr!("Translating captions with {name} ({} of {})", "Traduciendo subtítulos con {name} ({} de {})", n + 1, todo.len()),
            None => tr!("Translating captions ({} of {})", "Traduciendo subtítulos ({} de {})", n + 1, todo.len()),
        });
        let texts: Vec<&str> = src.iter().map(|l| l.source.as_str()).collect();
        let words_in: usize = texts.iter().map(|t| t.split_whitespace().count()).sum();
        let answer = session.ask(
            &system(&to),
            &prompt(from.as_deref(), &to, &texts, *title),
            &schema(Some(texts.len()), title.is_some()),
            &schema(None, title.is_some()),
            (words_in as u32 * 6 + 300).min(4000),
        )?;
        let couldnt = |e: String| tr!("Couldn't translate the captions: {e}", "No se pudieron traducir los subtítulos: {e}");
        if !src.is_empty() {
            let out = parse(&answer, texts.len()).map_err(couldnt)?;
            let lines = src.iter().zip(out).map(|(l, text)| Line { text, ..l.clone() }).collect();
            t.clips.insert(clip.id.clone(), lines);
        }
        if let Some(title) = title {
            let text = parse_title(&answer).map_err(couldnt)?;
            t.titles.insert(clip.id.clone(), Title { source: title.to_string(), text, edited: false });
        }
        save(app, &job.id, &t)?;
    }
    Ok(())
}

/// Fix one translated line by hand; returns the clip's lines.
pub fn edit(app: &AppHandle, job_id: &str, clip_id: &str, index: usize, text: &str) -> Result<Vec<Line>, String> {
    let mut t = load(app, job_id);
    let lines = t.clips.get_mut(clip_id).ok_or_else(|| tr!("This clip has no translation yet.", "Este clip todavía no tiene traducción."))?;
    let line = lines.get_mut(index).ok_or_else(|| tr!("That line doesn't exist.", "Esa línea no existe."))?;
    line.text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    line.edited = true;
    let out = lines.clone();
    save(app, job_id, &t)?;
    Ok(out)
}

/// Fix a clip's translated hook title by hand.
pub fn edit_title(app: &AppHandle, job_id: &str, clip_id: &str, text: &str) -> Result<Title, String> {
    let mut t = load(app, job_id);
    let title = t.titles.get_mut(clip_id).ok_or_else(|| tr!("This clip's title isn't translated yet.", "El título de este clip todavía no está traducido."))?;
    title.text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    title.edited = true;
    let out = title.clone();
    save(app, job_id, &t)?;
    Ok(out)
}

fn system(to: &str) -> String {
    format!(
        "You translate the captions of livestream clips posted on TikTok, Reels and YouTube Shorts. \
Translate each line into natural, casual spoken {to}, the way the streamer would say it to their \
viewers. Translate the meaning, not word by word: slang and exclamations become the slang and \
exclamations {to} speakers really use (for example, Mexican Spanish \"¡puta!\" or \"¡verga!\" said \
alone are \"fuck!\", \"güey\" is \"dude\", \"no mames\" is \"no way\"). \
Keep names, usernames, game names and terms that {to}-speaking gamers also use. Keep the energy, \
jokes and swearing. Keep each line about as short as the original, and translate only what is \
in that line: never move words to another line. Return exactly one translated line for each line, \
in the same order, with no notes, numbers or quotes. When a title is given, translate it too, \
as a short, punchy title in the same style (keep its emoji and capitals)."
    )
}

fn prompt(from: Option<&str>, to: &str, lines: &[&str], title: Option<&str>) -> String {
    let from = from.map(|f| format!(" from {f}")).unwrap_or_default();
    let mut out = String::new();
    if !lines.is_empty() {
        out += &format!("Translate these {} lines{from} to {to}:\n\n", lines.len());
        for (i, l) in lines.iter().enumerate() {
            out.push_str(&format!("{}. {l}\n", i + 1));
        }
    }
    if let Some(title) = title {
        if lines.is_empty() {
            out += &format!("Translate this clip's title{from} to {to}. Send an empty list of lines.\n\n");
        } else {
            out += "\nAnd the clip's title, shown over its first seconds:\n\n";
        }
        out += &format!("Title: {title}\n");
    }
    out
}

/// `{"lines": [..]}`, plus `"title"` when one is asked; the local model's
/// grammar can also fix the count.
fn schema(count: Option<usize>, title: bool) -> Value {
    let mut lines = json!({"type": "array", "items": {"type": "string"}});
    if let Some(n) = count {
        lines["minItems"] = json!(n);
        lines["maxItems"] = json!(n);
    }
    let mut out = json!({
        "type": "object",
        "properties": {"lines": lines},
        "required": ["lines"],
        "additionalProperties": false
    });
    if title {
        out["properties"]["title"] = json!({"type": "string"});
        out["required"] = json!(["lines", "title"]);
    }
    out
}

/// The translated title of an answer.
fn parse_title(answer: &Value) -> Result<String, String> {
    let text = answer["title"].as_str().unwrap_or("").trim().trim_matches('"');
    let text = text.strip_prefix("Title:").unwrap_or(text).trim().trim_matches('"');
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err(tr!("the AI sent no title", "la IA no envió el título"));
    }
    Ok(text)
}

/// The translated lines, one per source line.
fn parse(answer: &Value, count: usize) -> Result<Vec<String>, String> {
    let lines: Vec<String> = answer["lines"]
        .as_array()
        .ok_or_else(|| tr!("the AI sent no lines", "la IA no envió líneas"))?
        .iter()
        .map(|l| {
            let t = l.as_str().unwrap_or("").trim();
            // Models sometimes number the lines anyway.
            let t = t.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(['.', ')']).trim();
            t.trim_matches('"').split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .collect();
    if lines.len() != count {
        return Err(tr!("the AI sent {} lines for {count}", "la IA envió {} líneas en lugar de {count}", lines.len()));
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A job whose speech is Spanish, with captions in `lang`.
    fn job(lang: &str) -> Job {
        serde_json::from_value(json!({
            "id": "j", "createdAt": 0, "source": {"kind": "url", "url": "https://x"},
            "options": {"prompt": "", "clipCount": 6, "minClipSeconds": 20, "maxClipSeconds": 60,
                        "subtitleLanguage": lang, "cropMode": "blur"},
            "status": "review", "title": null, "videoPath": null, "error": null, "language": "es"
        }))
        .unwrap()
    }

    fn w(start: u64, end: u64, text: &str) -> Word {
        Word { start, end, text: text.into() }
    }

    fn clip() -> Clip {
        Clip {
            id: "c1".into(),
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

    #[test]
    fn lines_break_at_sentences_and_pauses() {
        let words = [w(0, 300, "no"), w(300, 600, "manches."), w(700, 900, "qué"), w(900, 1200, "jugada"), w(3000, 3300, "hermano")];
        let lines = source_lines(&words, &clip());
        let src: Vec<&str> = lines.iter().map(|l| l.source.as_str()).collect();
        assert_eq!(src, ["no manches.", "qué jugada", "hermano"]);
        assert_eq!((lines[1].start, lines[1].end), (700, 1200));
    }

    #[test]
    fn translated_words_share_their_line_in_order() {
        let lines = [Line { start: 1000, end: 2000, source: "qué jugada".into(), text: "what a play".into(), edited: false }];
        let words = timed_words(&lines);
        let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["what", "a", "play"]);
        assert_eq!(words[0].start, 1000);
        assert!(words.windows(2).all(|p| p[0].end == p[1].start), "{words:?}");
        assert_eq!(words[2].end, 2000);
        // Longer words get more time.
        assert!(words[0].end - words[0].start > words[1].end - words[1].start);
    }

    #[test]
    fn only_translates_into_another_language() {
        let mut job = job("auto");
        for (lang, want) in [("auto", None), ("es", None), ("", None), ("en", Some("en"))] {
            job.options.subtitle_language = lang.into();
            assert_eq!(target(&job).as_deref(), want, "{lang}");
        }
    }

    #[test]
    fn saved_translation_is_used_while_the_words_match() {
        let job = job("en");
        let words = vec![w(0, 300, "qué"), w(300, 600, "jugada.")];
        let mut src = source_lines(&words, &clip());
        src[0].text = "what a play.".into();
        let mut t = Translations { language: "en".into(), clips: BTreeMap::from([("c1".to_string(), src)]), ..Default::default() };
        let out: Vec<String> = caption_words(&job, &t, &clip(), &words).into_iter().map(|w| w.text).collect();
        assert_eq!(out, ["what", "a", "play."]);
        // Another language, or edited words: back to what was said until it's translated again.
        t.language = "fr".into();
        assert_eq!(caption_words(&job, &t, &clip(), &words), words);
        t.language = "en".into();
        let edited = vec![w(0, 300, "qué"), w(300, 600, "partida.")];
        assert_eq!(caption_words(&job, &t, &clip(), &edited), edited);
    }

    #[test]
    fn hook_uses_the_translated_title_while_the_title_matches() {
        let job = job("en");
        let mut c = clip();
        c.title = "NO PUEDE SER 😳".into();
        let title = |text: &str| Title { source: "NO PUEDE SER 😳".into(), text: text.into(), edited: false };
        let mut t = Translations { language: "en".into(), titles: BTreeMap::from([("c1".to_string(), title("NO WAY 😳"))]), ..Default::default() };
        assert_eq!(hook_title(&job, &t, &c), "NO WAY 😳");
        // A changed title, another language, or captions as spoken: as written.
        c.title = "QUÉ JUGADA".into();
        assert_eq!(hook_title(&job, &t, &c), "QUÉ JUGADA");
        c.title = "NO PUEDE SER 😳".into();
        t.language = "fr".into();
        assert_eq!(hook_title(&job, &t, &c), "NO PUEDE SER 😳");
        t.language = "en".into();
        assert_eq!(hook_title(&self::job("auto"), &t, &c), "NO PUEDE SER 😳");
    }

    #[test]
    fn asks_for_the_title_only_when_needed() {
        assert!(schema(Some(2), false)["properties"].get("title").is_none());
        assert_eq!(schema(Some(2), true)["required"], json!(["lines", "title"]));
        let p = prompt(Some("Spanish"), "English", &[], Some("QUÉ JUGADA"));
        assert!(p.starts_with("Translate this clip's title from Spanish to English") && p.ends_with("Title: QUÉ JUGADA\n"), "{p}");
        let p = prompt(None, "English", &["hola"], Some("QUÉ JUGADA"));
        assert!(p.contains("1. hola\n") && p.contains("And the clip's title"), "{p}");
        assert_eq!(parse_title(&json!({"lines": [], "title": " \"Title: NO WAY\" "})).unwrap(), "NO WAY");
        assert!(parse_title(&json!({"lines": []})).is_err());
    }

    #[test]
    fn parses_answers_and_rejects_wrong_counts() {
        let a = json!({"lines": ["1. \"What a play\"", "  bro  "]});
        assert_eq!(parse(&a, 2).unwrap(), ["What a play", "bro"]);
        assert!(parse(&a, 3).unwrap_err().contains("2 lines for 3"));
        assert!(parse(&json!({}), 1).is_err());
    }

    /// Translates three clips of a real job with the local model:
    /// `JOB_DIR=<job folder> cargo test live_translate -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_translate() {
        use crate::ai::{free_port, wait_ready, Server};
        use crate::{llm, models, tools, transcribe};
        let dir = std::path::PathBuf::from(std::env::var("JOB_DIR").unwrap());
        let job: Job = serde_json::from_str(&fs::read_to_string(dir.join("job.json")).unwrap()).unwrap();
        let clips: Vec<Clip> = serde_json::from_str(&fs::read_to_string(dir.join("clips.json")).unwrap()).unwrap();
        let t: transcribe::Transcript = serde_json::from_str(&fs::read_to_string(dir.join("transcript.json")).unwrap()).unwrap();
        let words = transcribe::collapse_repeats(t.words);
        let model = std::path::PathBuf::from(std::env::var("HOME").unwrap())
            .join("Library/Application Support/com.cutstream.app/models")
            .join(models::LLM_FILE);
        let task = Task::default();
        let port = free_port().unwrap();
        let log = std::env::temp_dir().join("llama-translate-test.log");
        let _s = Server::start(&task, &tools::find_binary("llama-server").unwrap(), &model, port, &log, false).unwrap();
        wait_ready(&task, port, &log).unwrap();
        let base = format!("http://127.0.0.1:{port}/v1");
        for clip in clips.iter().filter(|c| c.keep).take(3) {
            let src = source_lines(&words, clip);
            let texts: Vec<&str> = src.iter().map(|l| l.source.as_str()).collect();
            let n: usize = texts.iter().map(|t| t.split_whitespace().count()).sum();
            let started = std::time::Instant::now();
            let answer = llm::chat_json(&llm::ChatRequest {
                base_url: &base,
                api_key: None,
                model: "local",
                system: &system("English"),
                user: &prompt(job.language.as_deref().map(language_name).as_deref(), "English", &texts, Some(&clip.title)),
                schema: &schema(Some(texts.len()), true),
                max_tokens: Some((n as u32 * 6 + 300).min(4000)),
                temperature: Some(0.3),
            })
            .unwrap();
            let out = parse(&answer, texts.len()).unwrap();
            println!("\n=== {} → {} ({} lines, {:.1} s)", clip.title, parse_title(&answer).unwrap(), texts.len(), started.elapsed().as_secs_f64());
            for (a, b) in texts.iter().zip(&out) {
                println!("  {a}\n  → {b}");
            }
        }
    }
}
