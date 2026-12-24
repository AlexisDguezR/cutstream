//! Post text: for each kept clip, a title, a caption and hashtags to paste
//! when posting it on TikTok, Reels or Shorts, written by the same AI as the
//! caption translation (cloud when clip picking uses the cloud, else the
//! local model). In the language the clip's captions are in. Saved in the
//! job's `posts.json`; the review screen shows and edits them.

use std::collections::BTreeMap;
use std::fs;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use crate::ctx::AppHandle;
#[cfg(feature = "gui")]
use crate::ctx::{Emitter, Manager};

use crate::ai::{Engine, Session};
use crate::jobs::{self, JobStatus};
use crate::scoring::{self, Clip};
use crate::settings;
use crate::tasks::{StepError, Tasks};
use crate::transcribe::{self, Word};
use crate::translate;

pub const FILE: &str = "posts.json";
/// Clips per request: enough to share the model's start, small enough for
/// the local model's 8k context.
const BATCH: usize = 6;
/// What was said, cut to this many words per clip.
const MAX_WORDS: usize = 120;
const MAX_HASHTAGS: usize = 6;
pub const EVENT_PROGRESS: &str = "posts-progress";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Post {
    pub title: String,
    pub caption: String,
    /// Each with its "#".
    pub hashtags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Posts {
    /// The language they're written in.
    pub language: String,
    pub clips: BTreeMap<String, Post>,
}

pub fn load(app: &AppHandle, job_id: &str) -> Posts {
    jobs::job_dir(app, job_id)
        .ok()
        .and_then(|d| fs::read_to_string(d.join(FILE)).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save(app: &AppHandle, job_id: &str, posts: &Posts) -> Result<(), String> {
    let dir = jobs::job_dir(app, job_id)?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    fs::write(&tmp, serde_json::to_string_pretty(posts).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    fs::rename(&tmp, dir.join(FILE)).map_err(|e| e.to_string())
}

/// Save a post edited by hand.
pub fn edit(app: &AppHandle, job_id: &str, clip_id: &str, post: Post) -> Result<Posts, String> {
    let mut posts = load(app, job_id);
    posts.clips.insert(clip_id.to_string(), clean(post));
    save(app, job_id, &posts)?;
    Ok(posts)
}

/// Trimmed, hashtags with one "#" each and no spaces, at most `MAX_HASHTAGS`.
fn clean(post: Post) -> Post {
    let mut tags: Vec<String> = Vec::new();
    for t in post.hashtags.iter().flat_map(|t| t.split([' ', ','])) {
        let t: String = t.trim().trim_start_matches('#').chars().filter(|c| c.is_alphanumeric() || *c == '_').collect();
        let tag = format!("#{t}");
        if t.is_empty() || tags.iter().any(|x| x.to_lowercase() == tag.to_lowercase()) {
            continue;
        }
        tags.push(tag);
    }
    tags.truncate(MAX_HASHTAGS);
    Post { title: one_line(&post.title), caption: post.caption.trim().to_string(), hashtags: tags }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches('"').to_string()
}

/// The language posts are written in: the captions' if they're translated,
/// else what was spoken.
fn language(job: &jobs::Job) -> String {
    translate::target(job).or_else(|| job.language.clone()).unwrap_or_default()
}

/// What was said in `clip`, cut to `MAX_WORDS`.
fn said(words: &[Word], clip: &Clip) -> String {
    let all: Vec<&str> = words.iter().filter(|w| w.start >= clip.start && w.start < clip.end).map(|w| w.text.trim()).collect();
    let mut text = all.iter().take(MAX_WORDS).copied().collect::<Vec<_>>().join(" ");
    if all.len() > MAX_WORDS {
        text.push('…');
    }
    text
}

/// Write the post text of the kept clips (or `only` these) and save it.
/// Runs as the job's task, so Cancel stops it and it can't overlap a render.
pub fn write(app: &AppHandle, job_id: &str, only: Option<Vec<String>>) -> Result<Posts, String> {
    let job = jobs::load(app, job_id)?;
    if job.status != JobStatus::Review {
        return Err(tr!(
            "Post text can be written once the job is ready to review.",
            "El texto para publicar se puede escribir cuando el trabajo esté listo para revisar."
        ));
    }
    let clips: Vec<Clip> = scoring::load_clips(app, job_id)?
        .into_iter()
        .filter(|c| match &only {
            Some(ids) => ids.contains(&c.id),
            None => c.keep,
        })
        .collect();
    if clips.is_empty() {
        return Err(tr!("Keep at least one clip first.", "Primero conserva al menos un clip."));
    }
    let words = transcribe::collapse_repeats(transcribe::load(app, job_id)?.words);
    let lang = language(&job);

    let tasks = app.state::<Tasks>();
    let task = tasks
        .start(job_id)
        .ok_or_else(|| tr!("This job is already running.", "Este trabajo ya está en curso."))?;
    // Free the job for other work however this ends.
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
    log::info!("job {job_id}: writing post text for {} clips", clips.len());
    let result = (|| -> Result<Posts, StepError> {
        let engine = if settings::load(app).unwrap_or_default().pick_mode == "cloud" { Engine::Cloud } else { Engine::Local };
        let session = Session::open(app, &task, job_id, engine, &report)?;
        let mut posts = load(app, job_id);
        if posts.language != lang {
            posts = Posts { language: lang.clone(), clips: BTreeMap::new() };
        }
        let batches: Vec<&[Clip]> = clips.chunks(BATCH).collect();
        for (n, batch) in batches.iter().enumerate() {
            report(&match session.cloud_label() {
                Some(name) => tr!("Writing post text with {name} ({} of {})", "Escribiendo el texto con {name} ({} de {})", n + 1, batches.len()),
                None => tr!("Writing post text ({} of {})", "Escribiendo el texto ({} de {})", n + 1, batches.len()),
            });
            let user = prompt(&job, &lang, batch, &words);
            let answer = session.ask(&system(&lang), &user, &schema(Some(batch.len())), &schema(None), 260 * batch.len() as u32 + 200)?;
            let written = parse(&answer, batch.len())
                .map_err(|e| StepError::Failed(tr!("Couldn't write the post text: {e}", "No se pudo escribir el texto: {e}")))?;
            for (clip, post) in batch.iter().zip(written) {
                posts.clips.insert(clip.id.clone(), post);
            }
            save(app, job_id, &posts)?;
        }
        Ok(posts)
    })();
    match result {
        Ok(posts) => Ok(posts),
        Err(StepError::Cancelled) => Err(tr!("Cancelled.", "Cancelado.")),
        Err(StepError::Failed(m)) => {
            log::warn!("job {job_id}: post text failed: {m}");
            Err(m)
        }
    }
}

fn system(lang: &str) -> String {
    let lang = if lang.is_empty() { "the language the streamer speaks".to_string() } else { translate::language_name(lang) };
    format!(
        "You write what goes with a short vertical clip from a livestream when it's posted on TikTok, \
Instagram Reels and YouTube Shorts. For each clip write, in {lang}:\n\
- \"title\": a hook that makes people stop scrolling, at most 70 characters, no hashtags, no \
quotes. Write a new one: don't copy the clip title, which is only what was said.\n\
- \"caption\": one or two short, casual sentences, the way the streamer talks to their viewers; it \
may end with a question that invites comments; at most two emoji; no hashtags; don't repeat the title.\n\
- \"hashtags\": 3 to 6 hashtags, each starting with #, without spaces: the channel, the game only if \
the stream title or what was said names it, the clip's topic, and one or two general ones such as \
#twitch, #clips or #gaming. Never make hashtags from chat commands (words starting with !), episode \
numbers or other bits of the stream title.\n\
Only use what the clip shows: don't invent events, names or results. Keep names and game names \
as they are. Answer only with JSON."
    )
}

fn prompt(job: &jobs::Job, lang: &str, clips: &[Clip], words: &[Word]) -> String {
    let mut out = String::new();
    if let Some(ch) = &job.channel {
        out += &format!("Channel: {ch}\n");
    }
    if let Some(title) = &job.title {
        out += &format!("Stream: {title}\n");
    }
    if !lang.is_empty() {
        out += &format!("Write in {}.\n", translate::language_name(lang));
    }
    out += &format!("\nWrite the post for each of these {} clips, in order:\n", clips.len());
    for (i, c) in clips.iter().enumerate() {
        out += &format!("\n[{}] Clip title: {}\nWhat was said: \"{}\"\n", i + 1, c.title, said(words, c));
    }
    out
}

fn schema(count: Option<usize>) -> Value {
    let post = json!({
        "type": "object",
        "properties": {
            "title": {"type": "string"},
            "caption": {"type": "string"},
            "hashtags": {"type": "array", "items": {"type": "string"}}
        },
        "required": ["title", "caption", "hashtags"],
        "additionalProperties": false
    });
    let mut posts = json!({"type": "array", "items": post});
    if let Some(n) = count {
        posts["minItems"] = json!(n);
        posts["maxItems"] = json!(n);
    }
    json!({
        "type": "object",
        "properties": {"posts": posts},
        "required": ["posts"],
        "additionalProperties": false
    })
}

fn parse(answer: &Value, count: usize) -> Result<Vec<Post>, String> {
    let list = answer["posts"].as_array().ok_or_else(|| tr!("the AI sent no posts", "la IA no envió textos"))?;
    if list.len() != count {
        return Err(tr!("the AI sent {} posts for {count} clips", "la IA envió {} textos para {count} clips", list.len()));
    }
    Ok(list
        .iter()
        .map(|p| {
            clean(Post {
                title: p["title"].as_str().unwrap_or("").to_string(),
                caption: p["caption"].as_str().unwrap_or("").to_string(),
                hashtags: p["hashtags"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)).collect(),
            })
        })
        .collect())
}

/// A post as one text to paste: title, caption, hashtags.
pub fn as_text(post: &Post) -> String {
    [post.title.as_str(), post.caption.as_str(), &post.hashtags.join(" ")]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_what_the_ai_sends() {
        let p = clean(Post {
            title: "  \"No puede ser\"  ".into(),
            caption: " ¿Lo viste? 😳 ".into(),
            hashtags: vec!["#Twitch".into(), "twitch".into(), "clips gaming".into(), "#".into(), "#silk-song".into(), "#a".into(), "#b".into(), "#c".into()],
        });
        assert_eq!(p.title, "No puede ser");
        assert_eq!(p.caption, "¿Lo viste? 😳");
        // One "#", no duplicates (any case), no punctuation, at most six.
        assert_eq!(p.hashtags, ["#Twitch", "#clips", "#gaming", "#silksong", "#a", "#b"]);
        assert_eq!(as_text(&p), "No puede ser\n\n¿Lo viste? 😳\n\n#Twitch #clips #gaming #silksong #a #b");
    }

    #[test]
    fn reads_the_answer_and_checks_the_count() {
        let answer = json!({"posts": [{"title": "Uno", "caption": "Hola", "hashtags": ["#x"]}]});
        assert_eq!(parse(&answer, 1).unwrap()[0].title, "Uno");
        assert!(parse(&answer, 2).is_err());
        assert!(parse(&json!({}), 1).is_err());
        assert_eq!(schema(Some(3))["properties"]["posts"]["maxItems"], 3);
    }

    #[test]
    fn prompt_has_what_was_said_cut_short() {
        let words: Vec<Word> = (0..200).map(|i| Word { start: i * 100, end: i * 100 + 90, text: format!("w{i}") }).collect();
        let clip = Clip { id: "a".into(), start: 0, end: 20_000, title: "Título".into(), reasons: vec![], score: 50, keep: true, output: None, rendered_key: None, ai_note: None, layout: None, track: None, show_captions: None, tighten_pauses: false, cover_ms: None, hook_text: None };
        let s = said(&words, &clip);
        assert_eq!(s.split_whitespace().count(), MAX_WORDS);
        assert!(s.ends_with('…'));
    }

    /// The local model writing posts for a real job's top clips:
    /// JOB_DIR=<app data>/jobs/<id> cargo test live_posts -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_posts() {
        use crate::ai::{free_port, wait_ready, Server};
        use crate::tasks::Task;
        use crate::{llm, models, tools};
        let dir = std::path::PathBuf::from(std::env::var("JOB_DIR").unwrap());
        let job: jobs::Job = serde_json::from_str(&fs::read_to_string(dir.join("job.json")).unwrap()).unwrap();
        let mut clips: Vec<Clip> = serde_json::from_str(&fs::read_to_string(dir.join("clips.json")).unwrap()).unwrap();
        clips.truncate(3);
        let t: transcribe::Transcript = serde_json::from_str(&fs::read_to_string(dir.join("transcript.json")).unwrap()).unwrap();
        let words = transcribe::collapse_repeats(t.words);
        let model = std::path::PathBuf::from(std::env::var("HOME").unwrap())
            .join("Library/Application Support/com.cutstream.app/models")
            .join(models::LLM_FILE);
        let task = Task::default();
        let port = free_port().unwrap();
        let log = std::env::temp_dir().join("llama-posts-test.log");
        let _s = Server::start(&task, &tools::find_binary("llama-server").unwrap(), &model, port, &log, false).unwrap();
        wait_ready(&task, port, &log).unwrap();
        let lang = language(&job);
        let started = std::time::Instant::now();
        let answer = llm::chat_json(&llm::ChatRequest {
            base_url: &format!("http://127.0.0.1:{port}/v1"),
            api_key: None,
            model: "local",
            system: &system(&lang),
            user: &prompt(&job, &lang, &clips, &words),
            schema: &schema(Some(clips.len())),
            max_tokens: Some(260 * clips.len() as u32 + 200),
            temperature: Some(0.3),
        })
        .unwrap();
        println!("\n({:.1} s)", started.elapsed().as_secs_f64());
        for (c, p) in clips.iter().zip(parse(&answer, clips.len()).unwrap()) {
            println!("\n=== {}\nsaid: {}\n---\n{}", c.title, said(&words, c), as_text(&p));
        }
    }
}
