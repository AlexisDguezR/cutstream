//! AI picking (levels 2 and 3): a model picks the best of the free-scoring
//! candidates and writes their titles.
//!
//! - Local (free): an open model on this computer with llama.cpp. Nothing
//!   leaves the computer. llama-server runs only for this step, on a
//!   private port, held by the task so Cancel stops it.
//! - Cloud (the user's own key): Claude (`anthropic.rs`) or any
//!   OpenAI-compatible API (`llm.rs`). Only the candidates' text is sent.
//!
//! The model gets the candidates (time, length, score, why they scored and
//! what was said), not the whole transcript: choosing and titling from a
//! short list is what a small model does reliably, it fits a small context
//! (8 GB machines), and it keeps cloud requests to a few cents.

use serde::Deserialize;
use serde_json::{json, Value};
use std::fs::{self, File};
use std::net::TcpListener;
use std::path::Path;
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use crate::ctx::AppHandle;

use crate::jobs::{self, Job, JobProgress, Stage};
use crate::scoring::{self, Clip};
use crate::tasks::{StepError, Task};
use crate::{anthropic, llm, models, settings, tools, transcribe};

/// Context size: enough for ~40 candidates; about 1.2 GB of memory with the
/// 4B model on top of its 2.5 GB.
const CONTEXT: u32 = 8192;
/// At most this many words of each candidate go to the model.
const WORDS_PER_CANDIDATE: usize = 110;
const MAX_CANDIDATES: usize = 40;
const LOG_FILE: &str = "llama.log";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Engine {
    Local,
    Cloud,
}

/// Who picks with `engine`, for notifications: "Claude", "OpenAI", "the local AI"…
pub fn engine_label(settings: &settings::Settings, engine: Engine) -> String {
    match engine {
        Engine::Cloud => Cloud::from_settings(settings).map(|c| c.label()).unwrap_or_else(|_| tr!("Cloud AI", "La IA en la nube")),
        Engine::Local => tr!("The local AI", "La IA local"),
    }
}

/// Pick and title clips with the chosen engine; rewrites `clips.json`.
pub fn run(app: &AppHandle, task: &Task, job: &Job, engine: Engine) -> Result<(), StepError> {
    let report = |detail: &str| {
        let mut p = JobProgress::new(&job.id, Stage::Ai);
        p.detail = Some(detail.into());
        p.emit(app);
    };
    let clips = scoring::load_clips(app, &job.id)?;
    if clips.is_empty() {
        return Ok(());
    }
    let words = transcribe::collapse_repeats(transcribe::load(app, &job.id)?.words);
    let candidates: Vec<&Clip> = clips.iter().take(MAX_CANDIDATES).collect();
    let wanted = (job.options.clip_count.max(1) as usize).min(candidates.len());
    let user = prompt(&candidates, &words, job, wanted);

    let session = Session::open(app, task, &job.id, engine, &report)?;
    report(&match session.cloud_label() {
        Some(name) => tr!("Asking {name} about {} moments", "Consultando a {name} sobre {} momentos", candidates.len()),
        None => tr!("Reading {} moments", "Leyendo {} momentos", candidates.len()),
    });
    // The local grammar can enforce the count; cloud schemas can't.
    let answer = session.ask(SYSTEM, &user, &schema(Some(wanted)), &schema(None), 2000)?;
    let picks: Vec<Pick> = serde_json::from_value(answer["picks"].clone())
        .map_err(|e| tr!("The AI's picks were incomplete: {e}", "La selección de la IA llegó incompleta: {e}"))?;
    let clips = apply(clips, &picks, wanted);
    if !clips.iter().any(|c| c.ai_note.is_some()) {
        return Err(tr!("The AI didn't pick any of the moments.", "La IA no eligió ninguno de los momentos.").into());
    }
    scoring::save_clips(app, &job.id, &clips)?;

    // While the model is loaded: the kept clips' key words, if the
    // captions show them. A failure leaves the free picks.
    if settings::load(app).unwrap_or_default().caption_style.key_words {
        let kept: Vec<&Clip> = clips.iter().filter(|c| c.keep).collect();
        match crate::keywords::ensure_ai(app, &session, &job.id, &kept, &words, false, &report) {
            Err(StepError::Cancelled) => return Err(StepError::Cancelled),
            Err(StepError::Failed(m)) => log::warn!("job {}: key words with AI failed: {m}", job.id),
            Ok(()) => {}
        }
    }
    Ok(())
}

/// The answer's shape. `max` only for the local model: cloud structured
/// outputs don't take array length limits, so the count is checked in
/// `apply` instead.
fn schema(max: Option<usize>) -> Value {
    let mut picks = json!({
        "type": "array",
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
    });
    if let Some(max) = max {
        picks["minItems"] = json!(1);
        picks["maxItems"] = json!(max);
    }
    json!({
        "type": "object",
        "properties": {"picks": picks},
        "required": ["picks"],
        "additionalProperties": false
    })
}

/// A cloud provider set up in Settings, with its key from the keychain.
/// A model ready to answer questions: the local one, started here and
/// stopped when the session is dropped (Cancel stops it too), or the cloud
/// service set up in Settings.
pub struct Session<'a> {
    task: &'a Task,
    cloud: Option<Cloud>,
    /// The local server's API address, its process and its memory slot.
    local: Option<(String, Server<'a>, crate::tasks::HeavySlot)>,
}

impl<'a> Session<'a> {
    /// Starts the local model (downloading it the first time), or checks the
    /// cloud settings so a missing key fails before any work.
    pub fn open(app: &AppHandle, task: &'a Task, job_id: &str, engine: Engine, report: &dyn Fn(&str)) -> Result<Self, StepError> {
        let settings = settings::load(app).unwrap_or_default();
        if engine == Engine::Cloud {
            return Ok(Self { task, cloud: Some(Cloud::from_settings(&settings)?), local: None });
        }
        let server = tools::find_binary("llama-server").ok_or_else(|| tools::missing("llama-server"))?;
        let quality = crate::system::effective(&settings).local_ai;
        let model = models::llm(app, task, job_id, &quality)?;
        // Standard: the 2.5 GB model plus its 8k context, ~4 GB. High: the
        // 18.6 GB model, mostly in the graphics card; ~12 GB of RAM.
        let need = if quality == "high" { 12.0 } else { 4.0 };
        let slot = crate::tasks::heavy(task, need, || report(&tr!("Waiting for memory: another job is using it", "Esperando memoria: otro trabajo la está usando")))?;
        report(&tr!("Starting the AI model", "Iniciando el modelo de IA"));
        let log = jobs::job_dir(app, job_id)?.join(LOG_FILE);
        let port = free_port()?;
        let process = Server::start(task, &server, &model, port, &log, quality == "high")?;
        wait_ready(task, port, &log)?;
        Ok(Self { task, cloud: None, local: Some((format!("http://127.0.0.1:{port}/v1"), process, slot)) })
    }

    /// The cloud service's name; None for the local model.
    pub fn cloud_label(&self) -> Option<String> {
        self.cloud.as_ref().map(Cloud::label)
    }

    /// A JSON answer shaped by a schema: `local_schema` for the local model
    /// (its grammar takes limits such as array lengths), `cloud_schema` for
    /// cloud structured outputs, which don't.
    pub fn ask(&self, system: &str, user: &str, local_schema: &Value, cloud_schema: &Value, max_tokens: u32) -> Result<Value, StepError> {
        if let Some(cloud) = &self.cloud {
            let (cloud, system, user, schema) = (cloud.clone(), system.to_string(), user.to_string(), cloud_schema.clone());
            return Ok(cancellable(self.task, move || cloud.ask(&system, &user, &schema))??);
        }
        let (base, _, _) = self.local.as_ref().expect("a session is local or cloud");
        let answer = llm::chat_json(&llm::ChatRequest {
            base_url: base,
            api_key: None,
            model: "local",
            system,
            user,
            schema: local_schema,
            max_tokens: Some(max_tokens),
            temperature: Some(0.3),
        });
        self.task.check()?;
        Ok(answer?)
    }
}

#[derive(Clone)]
struct Cloud {
    provider: String,
    api_key: Option<String>,
    model: String,
    base_url: String,
}

impl Cloud {
    fn from_settings(s: &settings::Settings) -> Result<Self, String> {
        let provider = s.cloud_provider.clone();
        let api_key = settings::get_api_key(&provider)?.filter(|k| !k.trim().is_empty());
        match provider.as_str() {
            "anthropic" => {
                let api_key = api_key.ok_or_else(|| tr!("Add your Claude API key in Settings → Clip picking, or switch to free picking.", "Agrega tu clave de API de Claude en Ajustes → Selección de clips, o cambia a la selección gratuita."))?;
                let model = Some(s.claude_model.trim()).filter(|m| !m.is_empty()).unwrap_or("claude-opus-5-5");
                Ok(Self { provider, api_key: Some(api_key), model: model.into(), base_url: String::new() })
            }
            "openai" => {
                let base_url = s.openai_base_url.trim().to_string();
                if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
                    return Err(tr!("Set the API address in Settings → Clip picking (for example https://api.openai.com/v1).", "Escribe la dirección de la API en Ajustes → Selección de clips (por ejemplo https://api.openai.com/v1).").into());
                }
                let model = s.openai_model.trim().to_string();
                if model.is_empty() {
                    return Err(tr!("Set the model name in Settings → Clip picking (for example gpt-5-mini).", "Escribe el nombre del modelo en Ajustes → Selección de clips (por ejemplo gpt-5-mini).").into());
                }
                // Ollama and other local servers need no key.
                let local = base_url.contains("://localhost") || base_url.contains("://127.0.0.1");
                if api_key.is_none() && !local {
                    return Err(tr!("Add the API key for this provider in Settings → Clip picking.", "Agrega la clave de API de este proveedor en Ajustes → Selección de clips.").into());
                }
                Ok(Self { provider, api_key, model, base_url })
            }
            other => Err(tr!("Unknown AI provider \"{other}\". Pick one in Settings.", "Proveedor de IA desconocido \"{other}\". Elige uno en Ajustes.")),
        }
    }

    /// The service's name for progress messages (matches cloudName in api.ts).
    fn label(&self) -> String {
        if self.provider == "anthropic" {
            return "Claude".into();
        }
        let host = self.base_url.split("://").nth(1).unwrap_or("").split('/').next().unwrap_or("").to_lowercase();
        let known = [
            ("api.openai.com", "OpenAI"),
            ("generativelanguage.googleapis.com", "Gemini"),
            ("api.x.ai", "Grok"),
            ("api.groq.com", "Groq"),
            ("openrouter.ai", "OpenRouter"),
            ("localhost:11434", "Ollama"),
        ];
        known.iter().find(|(h, _)| host == *h).map(|(_, n)| n.to_string()).unwrap_or_else(|| self.model.clone())
    }

    fn ask(&self, system: &str, user: &str, schema: &Value) -> Result<Value, String> {
        if self.provider == "anthropic" {
            anthropic::chat_json(&anthropic::Request {
                api_key: self.api_key.as_deref().unwrap_or(""),
                model: &self.model,
                system,
                user,
                schema,
                effort: "medium",
            })
        } else {
            llm::chat_json(&llm::ChatRequest {
                base_url: &self.base_url,
                api_key: self.api_key.as_deref(),
                model: &self.model,
                system,
                user,
                schema,
                max_tokens: None,
                temperature: None,
            })
        }
    }
}

/// Send a tiny request to check the cloud key, model and address.
pub fn test_cloud(app: &AppHandle) -> Result<String, String> {
    let cloud = Cloud::from_settings(&settings::load(app)?)?;
    let schema = json!({
        "type": "object",
        "properties": {"ok": {"type": "boolean"}},
        "required": ["ok"],
        "additionalProperties": false
    });
    let answer = cloud.ask("You check that a connection works.", "Reply with ok set to true.", &schema)?;
    if answer["ok"] == true {
        Ok(tr!("Connected: {} answered.", "Conectado: {} respondió.", cloud.model))
    } else {
        Err(tr!("The AI answered, but not as expected: {answer}", "La IA respondió, pero no como se esperaba: {answer}"))
    }
}

/// Run a network call off this thread so Cancel works mid-request; a
/// cancelled call finishes in the background and its answer is dropped.
fn cancellable<T: Send + 'static>(task: &Task, f: impl FnOnce() -> T + Send + 'static) -> Result<T, StepError> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    loop {
        task.check()?;
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(v) => return Ok(v),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(tr!("The AI request stopped unexpectedly.", "La solicitud a la IA se detuvo inesperadamente.").into()),
        }
    }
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

pub(crate) fn free_port() -> Result<u16, String> {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| tr!("No free local port for the AI model: {e}", "No hay un puerto local libre para el modelo de IA: {e}"))
}

/// llama-server, held by the task while it runs; stopped when dropped.
pub(crate) struct Server<'a> {
    task: &'a Task,
}

impl<'a> Server<'a> {
    /// `fit`: let llama.cpp split a big model between the graphics card and
    /// RAM by itself, instead of putting every layer on the GPU.
    pub(crate) fn start(task: &'a Task, bin: &Path, model: &Path, port: u16, log: &Path, fit: bool) -> Result<Self, StepError> {
        let log_file = File::create(log).map_err(|e| e.to_string())?;
        let err_file = log_file.try_clone().map_err(|e| e.to_string())?;
        let mut cmd = tools::heavy_command(bin);
        cmd.arg("-m")
            .arg(model)
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args(["-c", &CONTEXT.to_string(), "-np", "1", "--no-webui"])
            .args(["-t", &tools::heavy_threads().to_string()]);
        if !fit {
            cmd.args(["-ngl", "99"]);
        }
        log::info!("llama-server: {}", crate::tasks::describe(&cmd));
        let child = cmd
            .stdin(Stdio::null())
            .stdout(log_file)
            .stderr(err_file)
            .spawn()
            .map_err(|e| tr!("Could not start llama.cpp: {e}", "No se pudo iniciar llama.cpp: {e}"))?;
        tools::contain(&child);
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
pub(crate) fn wait_ready(task: &Task, port: u16, log: &Path) -> Result<(), StepError> {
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
            return Err(tr!("The AI model stopped while loading: {last}", "El modelo de IA se detuvo mientras cargaba: {last}").into());
        }
        if client
            .get(format!("http://127.0.0.1:{port}/health"))
            .send()
            .is_ok_and(|r| r.status().is_success())
        {
            return Ok(());
        }
        if started.elapsed() > Duration::from_secs(180) {
            return Err(tr!("The AI model took too long to load.", "El modelo de IA tardó demasiado en cargar.").into());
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
            layout: None,
            track: None,
            show_captions: None,
            tighten_pauses: false,
            cover_ms: None,
            hook_text: None,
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
        let _s = Server::start(&task, &tools::find_binary("llama-server").unwrap(), &model, port, &std::env::temp_dir().join("llama-test.log"), false).unwrap();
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
    /// The cloud code path (OpenAI-compatible, no key, like Ollama) against
    /// a real model: JOB_DIR=... cargo test live_cloud_path -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_cloud_path() {
        let dir = std::path::PathBuf::from(std::env::var("JOB_DIR").unwrap());
        let job: Job = serde_json::from_str(&fs::read_to_string(dir.join("job.json")).unwrap()).unwrap();
        let clips: Vec<Clip> = serde_json::from_str(&fs::read_to_string(dir.join("clips.json")).unwrap()).unwrap();
        let t: transcribe::Transcript = serde_json::from_str(&fs::read_to_string(dir.join("transcript.json")).unwrap()).unwrap();
        let words = transcribe::collapse_repeats(t.words);
        let cands: Vec<&Clip> = clips.iter().take(MAX_CANDIDATES).collect();
        let user = prompt(&cands, &words, &job, 4);
        let task = Task::default();
        let port = free_port().unwrap();
        let log = std::env::temp_dir().join("llama-cloud-test.log");
        let _s = Server::start(&task, &tools::find_binary("llama-server").unwrap(), &dirs_model(), port, &log, false).unwrap();
        wait_ready(&task, port, &log).unwrap();
        let cloud = Cloud { provider: "openai".into(), api_key: None, model: "local".into(), base_url: format!("http://127.0.0.1:{port}/v1") };
        let t0 = Instant::now();
        let answer = cancellable(&task, move || cloud.ask(SYSTEM, &user, &schema(None))).unwrap().unwrap();
        println!("answered in {:?}", t0.elapsed());
        let picks: Vec<Pick> = serde_json::from_value(answer["picks"].clone()).unwrap();
        let out = apply(clips.clone(), &picks, 4);
        for c in out.iter().filter(|c| c.ai_note.is_some()) {
            println!("{} | {} | {}", c.id, c.title, c.ai_note.as_deref().unwrap_or(""));
        }
        assert!(out.iter().filter(|c| c.keep).count() <= 4 && out[0].ai_note.is_some());
    }

    fn dirs_model() -> std::path::PathBuf {
        std::path::PathBuf::from(std::env::var("HOME").unwrap()).join("Library/Application Support/com.cutstream.app/models").join(models::LLM_FILE)
    }
}
