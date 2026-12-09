//! Local AI picking (level 2, optional and free): an open model running on
//! this computer with llama.cpp picks the best of the free-scoring
//! candidates and writes their titles. Nothing leaves the computer.
//!
//! The model gets the candidates (time, length, score, why they scored and
//! what was said), not the whole transcript: choosing and titling from a
//! short list is what a small model does reliably, and it fits in a small
//! context (8 GB machines). llama-server runs only for this step, on a
//! private port, held by the task so Cancel stops it.

use serde::Deserialize;
use serde_json::json;
use std::fs::{self, File};
use std::net::TcpListener;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tauri::AppHandle;

use crate::jobs::{self, Job, JobProgress, Stage};
use crate::scoring::{self, Clip};
use crate::tasks::{StepError, Task};
use crate::{llm, models, tools, transcribe};

/// Context size: enough for ~40 candidates; about 1.2 GB of memory with the
/// 4B model on top of its 2.5 GB.
const CONTEXT: u32 = 8192;
/// At most this many words of each candidate go to the model.
const WORDS_PER_CANDIDATE: usize = 110;
const MAX_CANDIDATES: usize = 40;
const LOG_FILE: &str = "llama.log";

/// Pick and title clips with the local model; rewrites `clips.json`.
pub fn run(app: &AppHandle, task: &Task, job: &Job) -> Result<(), StepError> {
    let server = tools::find_binary("llama-server")
        .ok_or("Local AI needs llama.cpp. Install it with: brew install llama.cpp")?;
    let model = models::llm(app, task, &job.id)?;
    let report = |detail: &str| {
        let mut p = JobProgress::new(&job.id, Stage::Ai);
        p.detail = Some(detail.into());
        p.emit(app);
    };
    report("Starting the AI model");

    let clips = scoring::load_clips(app, &job.id)?;
    if clips.is_empty() {
        return Ok(());
    }
    let words = transcribe::collapse_repeats(transcribe::load(app, &job.id)?.words);
    let candidates: Vec<&Clip> = clips.iter().take(MAX_CANDIDATES).collect();
    let wanted = (job.options.clip_count.max(1) as usize).min(candidates.len());
    let user = prompt(&candidates, &words, job, wanted);

    let dir = jobs::job_dir(app, &job.id)?;
    let port = free_port()?;
    let _server = Server::start(task, &server, &model, port, &dir.join(LOG_FILE))?;
    wait_ready(task, port, &dir.join(LOG_FILE))?;

    report(&format!("Reading {} moments", candidates.len()));
    let schema = json!({
        "type": "object",
        "properties": {
            "picks": {
                "type": "array",
                "minItems": 1,
                "maxItems": wanted,
                "items": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer"},
                        "title": {"type": "string"},
                        "why": {"type": "string"}
                    },
                    "required": ["id", "title", "why"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["picks"],
        "additionalProperties": false
    });
    let base = format!("http://127.0.0.1:{port}/v1");
    let answer = llm::chat_json(&llm::ChatRequest {
        base_url: &base,
        api_key: None,
        model: "local",
        system: SYSTEM,
        user: &user,
        schema: &schema,
        max_tokens: 2000,
        temperature: Some(0.3),
    });
    task.check()?;
    let answer = answer?;
    let picks: Vec<Pick> = serde_json::from_value(answer["picks"].clone())
        .map_err(|e| format!("The AI's picks were incomplete: {e}"))?;
    let clips = apply(clips, &picks, wanted);
    if !clips.iter().any(|c| c.ai_note.is_some()) {
        return Err("The AI didn't pick any of the moments.".into());
    }
    scoring::save_clips(app, &job.id, &clips)?;
    Ok(())
}

const SYSTEM: &str = "You choose the best moments of a livestream to post as short vertical clips \
(TikTok, Reels, YouTube Shorts). A good clip makes sense on its own without context, hooks the \
viewer in the first seconds, and has a payoff: a funny or emotional reaction, a surprising \
moment, a complete joke, story or rant. Avoid moments that are only reading chat, quiet \
gameplay talk, technical explanations without a payoff, or that stop mid-thought. \
Titles are short (under 60 characters), catchy and specific to what happens, written like a \
clip title by the streamer: no hashtags, no quotes, no emoji.";

#[derive(Debug, Deserialize)]
struct Pick {
    id: usize,
    title: String,
    why: String,
}

fn language_name(code: Option<&str>) -> &'static str {
    match code.unwrap_or("") {
        "es" => "Spanish",
        "en" => "English",
        "pt" => "Portuguese",
        "fr" => "French",
        "de" => "German",
        "it" => "Italian",
        _ => "the same language the streamer speaks",
    }
}

/// The candidate list for the model.
fn prompt(candidates: &[&Clip], words: &[transcribe::Word], job: &Job, wanted: usize) -> String {
    let mut out = format!(
        "The streamer asks: {}\n\nPick the {wanted} best clips from these {} candidate moments. \
Write each title in {}. Write \"why\" in English, one short sentence.\n\n",
        job.options.prompt.trim(),
        candidates.len(),
        language_name(job.language.as_deref())
    );
    for (i, c) in candidates.iter().enumerate() {
        let said: Vec<&str> = words
            .iter()
            .filter(|w| w.start >= c.start && w.start < c.end)
            .map(|w| w.text.as_str())
            .collect();
        let mut text = said.iter().take(WORDS_PER_CANDIDATE).copied().collect::<Vec<_>>().join(" ");
        if said.len() > WORDS_PER_CANDIDATE {
            text.push_str(" …");
        }
        out.push_str(&format!(
            "[{}] at {} · {} s · score {} · {}\n\"{}\"\n\n",
            i + 1,
            clock(c.start),
            (c.end - c.start) / 1000,
            c.score,
            c.reasons.join(", "),
            text
        ));
    }
    out
}

/// AI picks first (in its order, with its titles), then the other moments
/// as they were, not selected.
fn apply(clips: Vec<Clip>, picks: &[Pick], wanted: usize) -> Vec<Clip> {
    let mut chosen: Vec<usize> = Vec::new();
    for p in picks {
        let i = p.id.wrapping_sub(1);
        if i < clips.len() && !chosen.contains(&i) && chosen.len() < wanted {
            chosen.push(i);
        }
    }
    let mut picked = Vec::new();
    let mut rest = Vec::new();
    for (i, mut c) in clips.into_iter().enumerate() {
        c.reasons.retain(|r| r != AI_REASON);
        if let Some(rank) = chosen.iter().position(|&x| x == i) {
            let p = picks.iter().find(|p| p.id == i + 1).expect("chosen from picks");
            let title: String = p.title.trim().trim_matches('"').chars().take(70).collect();
            if !title.is_empty() {
                c.title = title;
            }
            c.keep = true;
            c.ai_note = Some(p.why.trim().to_string()).filter(|w| !w.is_empty());
            c.reasons.insert(0, AI_REASON.into());
            picked.push((rank, c));
        } else {
            c.keep = false;
            c.ai_note = None;
            rest.push(c);
        }
    }
    picked.sort_by_key(|(rank, _)| *rank);
    picked.into_iter().map(|(_, c)| c).chain(rest).collect()
}

const AI_REASON: &str = "AI pick";

fn clock(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn free_port() -> Result<u16, String> {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| format!("No free local port for the AI model: {e}"))
}

/// llama-server, held by the task while it runs; stopped when dropped.
struct Server<'a> {
    task: &'a Task,
}

impl<'a> Server<'a> {
    fn start(task: &'a Task, bin: &Path, model: &Path, port: u16, log: &Path) -> Result<Self, StepError> {
        let log_file = File::create(log).map_err(|e| e.to_string())?;
        let err_file = log_file.try_clone().map_err(|e| e.to_string())?;
        let child = tools::command(bin)
            .arg("-m")
            .arg(model)
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args(["-c", &CONTEXT.to_string(), "-np", "1", "-ngl", "99", "--no-webui"])
            .stdin(Stdio::null())
            .stdout(log_file)
            .stderr(err_file)
            .spawn()
            .map_err(|e| format!("Could not start llama.cpp: {e}"))?;
        task.hold(child);
        Ok(Self { task })
    }
}

impl Drop for Server<'_> {
    fn drop(&mut self) {
        if let Some(mut child) = self.task.release() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Wait until the model is loaded and the server answers.
fn wait_ready(task: &Task, port: u16, log: &Path) -> Result<(), StepError> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|e| e.to_string())?;
    let started = Instant::now();
    loop {
        task.check()?;
        if task.held_exited() {
            let tail = fs::read_to_string(log).unwrap_or_default();
            let last = tail.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no output");
            return Err(format!("The AI model stopped while loading: {last}").into());
        }
        if client
            .get(format!("http://127.0.0.1:{port}/health"))
            .send()
            .is_ok_and(|r| r.status().is_success())
        {
            return Ok(());
        }
        if started.elapsed() > Duration::from_secs(180) {
            return Err("The AI model took too long to load.".into());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(id: &str, start: u64) -> Clip {
        Clip {
            id: id.into(),
            start,
            end: start + 30_000,
            title: format!("t{id}"),
            reasons: vec!["loud".into()],
            score: 50,
            keep: true,
            output: None,
            rendered_key: None,
            ai_note: None,
        }
    }

    fn pick(id: usize, title: &str) -> Pick {
        Pick { id, title: title.into(), why: "funny".into() }
    }

    #[test]
    fn picks_go_first_in_ai_order_with_titles() {
        let clips = vec![clip("a", 0), clip("b", 60_000), clip("c", 120_000)];
        let out = apply(clips, &[pick(3, "\"El mejor\""), pick(1, "Otro"), pick(3, "dup"), pick(9, "bad")], 2);
        let ids: Vec<&str> = out.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["c", "a", "b"]);
        assert_eq!(out[0].title, "El mejor");
        assert_eq!(out[0].reasons[0], "AI pick");
        assert!(out[0].keep && out[1].keep && !out[2].keep);
        assert_eq!(out[2].ai_note, None);
    }

    #[test]
    fn rerunning_doesnt_stack_ai_reasons() {
        let first = apply(vec![clip("a", 0)], &[pick(1, "x")], 1);
        let again = apply(first, &[pick(1, "y")], 1);
        assert_eq!(again[0].reasons.iter().filter(|r| *r == "AI pick").count(), 1);
    }

    #[test]
    fn prompt_lists_candidates_with_what_was_said() {
        let words = vec![transcribe::Word { start: 1000, end: 1500, text: "hola".into() }];
        let c = clip("a", 0);
        let job: Job = serde_json::from_value(serde_json::json!({
            "id": "1", "createdAt": 0, "source": {"kind": "url", "url": "u"},
            "options": {"prompt": "Lo más gracioso", "clipCount": 1, "minClipSeconds": 20,
                        "maxClipSeconds": 60, "subtitleLanguage": "auto", "cropMode": "blur"},
            "status": "review", "title": null, "videoPath": null, "error": null, "language": "es"
        }))
        .unwrap();
        let p = prompt(&[&c], &words, &job, 1);
        assert!(p.contains("Lo más gracioso"));
        assert!(p.contains("[1] at 0:00:00 · 30 s · score 50 · loud\n\"hola\""));
        assert!(p.contains("in Spanish"));
    }
}

#[cfg(test)]
mod live {
    use super::*;
    /// Real run against a job folder: JOB_DIR=... cargo test live_pick -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_pick() {
        let dir = std::path::PathBuf::from(std::env::var("JOB_DIR").unwrap());
        let job: Job = serde_json::from_str(&fs::read_to_string(dir.join("job.json")).unwrap()).unwrap();
        let clips: Vec<Clip> = serde_json::from_str(&fs::read_to_string(dir.join("clips.json")).unwrap()).unwrap();
        let t: transcribe::Transcript = serde_json::from_str(&fs::read_to_string(dir.join("transcript.json")).unwrap()).unwrap();
        let words = transcribe::collapse_repeats(t.words);
        let cands: Vec<&Clip> = clips.iter().take(MAX_CANDIDATES).collect();
        let wanted = 6;
        let user = prompt(&cands, &words, &job, wanted);
        println!("prompt chars: {}", user.len());
        let task = Task::default();
        let model = dirs_model();
        let port = free_port().unwrap();
        let t0 = Instant::now();
        let _s = Server::start(&task, &tools::find_binary("llama-server").unwrap(), &model, port, &std::env::temp_dir().join("llama-test.log")).unwrap();
        wait_ready(&task, port, &std::env::temp_dir().join("llama-test.log")).unwrap();
        println!("loaded in {:?}", t0.elapsed());
        let schema = json!({"type":"object","properties":{"picks":{"type":"array","minItems":1,"maxItems":wanted,"items":{"type":"object","properties":{"id":{"type":"integer"},"title":{"type":"string"},"why":{"type":"string"}},"required":["id","title","why"],"additionalProperties":false}}},"required":["picks"],"additionalProperties":false});
        let t1 = Instant::now();
        let base = format!("http://127.0.0.1:{port}/v1");
        let body = json!({"model":"local","messages":[{"role":"system","content":SYSTEM},{"role":"user","content":user}],"max_tokens":2000,"temperature":0.3,
            "response_format":{"type":"json_schema","json_schema":{"name":"result","strict":true,"schema":schema}}});
        let r: serde_json::Value = reqwest::blocking::Client::builder().timeout(Duration::from_secs(600)).build().unwrap()
            .post(format!("{base}/chat/completions")).json(&body).send().unwrap().json().unwrap();
        println!("answered in {:?}", t1.elapsed());
        println!("usage {}", r["usage"]);
        println!("RAW<<{}>>", r["choices"][0]["message"]["content"].as_str().unwrap_or(""));
    }
    fn dirs_model() -> std::path::PathBuf {
        std::path::PathBuf::from(std::env::var("HOME").unwrap()).join("Library/Application Support/com.clipper.app/models").join(models::LLM_FILE)
    }
}
