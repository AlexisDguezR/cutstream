//! Claude over raw HTTPS (there is no official Rust SDK): one streamed
//! `POST /v1/messages` that returns JSON following a schema.
//!
//! - Structured output: `output_config.format` = json_schema.
//! - Thinking: left at the model's default (adaptive on current models);
//!   `budget_tokens`, `temperature` and assistant prefill are not sent,
//!   current models reject them. Depth is set with `output_config.effort`
//!   on models that accept it.
//! - Refusals: models that support it get server-side fallbacks
//!   (`fallbacks: "default"`), so a declined request is retried on the
//!   recommended model inside the same call; `stop_reason` is checked
//!   before the answer is read (`refusal`, `max_tokens`).
//! - Streaming, so long answers never hit an HTTP timeout. A fallback that
//!   happens mid-stream continues the same text, so all text blocks are
//!   joined in order.
//! - Retries 429/5xx/overloaded with backoff (honoring `retry-after`),
//!   except a spend-limit 429. Errors are classified by status and
//!   `error.type` / `error.details.error_code`, never by message text.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::time::Duration;

const API_URL: &str = "https://api.anthropic.com/v1/messages";
const API_VERSION: &str = "2026-10-21";
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
const MAX_TOKENS: u32 = 16_000;
const ATTEMPTS: u32 = 4;

pub struct Request<'a> {
    pub api_key: &'a str,
    pub model: &'a str,
    pub system: &'a str,
    pub user: &'a str,
    pub schema: &'a Value,
    /// "low" | "medium" | "high"…, for models that accept effort.
    pub effort: &'a str,
}

/// Models that take `output_config.effort` (older ones reject it).
fn supports_effort(model: &str) -> bool {
    [
        "claude-opus-5", "claude-sonnet-5", "claude-haiku-5", "claude-fable-5", "claude-mythos-5",
        "claude-opus-4-8", "claude-opus-4-7", "claude-opus-4-6", "claude-sonnet-4-6",
    ]
    .iter()
    .any(|p| model.starts_with(p))
}

/// Models with server-side refusal fallbacks (`fallbacks: "default"`).
fn supports_fallbacks(model: &str) -> bool {
    matches!(model, "claude-fable-5-2" | "claude-fable-5-1" | "claude-opus-5-5" | "claude-opus-5" | "claude-sonnet-5-5")
}

fn body(req: &Request, fallbacks: bool) -> Value {
    let mut output_config = json!({"format": {"type": "json_schema", "schema": req.schema}});
    if supports_effort(req.model) {
        output_config["effort"] = json!(req.effort);
    }
    let mut body = json!({
        "model": req.model,
        "max_tokens": MAX_TOKENS,
        "stream": true,
        "system": req.system,
        "messages": [{"role": "user", "content": req.user}],
        "output_config": output_config,
    });
    if fallbacks {
        body["fallbacks"] = json!("default");
    }
    body
}

/// What went wrong, for the user and for deciding whether to retry.
#[derive(Debug)]
struct Failure {
    message: String,
    retry: bool,
    /// Seconds the API asked us to wait.
    wait: Option<u64>,
}

impl Failure {
    fn fatal(message: impl Into<String>) -> Self {
        Self { message: message.into(), retry: false, wait: None }
    }
}

/// Ask Claude and return the JSON answer.
pub fn chat_json(req: &Request) -> Result<Value, String> {
    chat_json_at(API_URL, req)
}

fn chat_json_at(url: &str, req: &Request) -> Result<Value, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(900))
        .build()
        .map_err(|e| e.to_string())?;
    let mut fallbacks = supports_fallbacks(req.model);
    let mut last = String::new();
    for attempt in 0..ATTEMPTS {
        match send(&client, url, req, fallbacks) {
            Ok(v) => return Ok(v),
            // The fallback beta may not be enabled for every account: one
            // retry without it before giving up on a 400.
            Err(f) if fallbacks && f.message.starts_with(&bad_request()) => {
                fallbacks = false;
                last = f.message;
            }
            Err(f) if f.retry && attempt + 1 < ATTEMPTS => {
                let wait = f.wait.unwrap_or(2u64 << attempt).min(30);
                std::thread::sleep(Duration::from_secs(wait));
                last = f.message;
            }
            Err(f) => return Err(f.message),
        }
    }
    Err(last)
}

fn bad_request() -> String {
    tr!("Claude rejected the request", "Claude rechazó la solicitud")
}

fn send(client: &reqwest::blocking::Client, url: &str, req: &Request, fallbacks: bool) -> Result<Value, Failure> {
    let mut call = client
        .post(url)
        .header("x-api-key", req.api_key)
        .header("anthropic-version", API_VERSION)
        .header("content-type", "application/json")
        .json(&body(req, fallbacks));
    if fallbacks {
        call = call.header("anthropic-beta", FALLBACK_BETA);
    }
    let resp = call.send().map_err(|e| Failure {
        message: tr!("Couldn't reach Claude: {e}. Check your internet connection.", "No se pudo conectar con Claude: {e}. Revisa tu conexión a internet."),
        retry: true,
        wait: None,
    })?;
    let status = resp.status().as_u16();
    if status != 200 {
        let wait = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        let err: Value = resp.json().unwrap_or(Value::Null);
        return Err(http_failure(status, &err["error"], req.model, wait));
    }
    read_stream(BufReader::new(resp), req.model)
}

/// A non-200 answer as a message the user can act on.
fn http_failure(status: u16, error: &Value, model: &str, wait: Option<u64>) -> Failure {
    let kind = error["type"].as_str().unwrap_or("");
    let code = error["details"]["error_code"].as_str().unwrap_or("");
    let detail = error["message"].as_str().unwrap_or("no details");
    let retry = |message: String| Failure { message, retry: true, wait };
    match (status, kind) {
        (401, _) | (_, "authentication_error") => {
            Failure::fatal(tr!("Claude rejected the API key. Check it in Settings → Clip picking.", "Claude rechazó la clave de API. Revísala en Ajustes → Selección de clips."))
        }
        (402, _) | (_, "billing_error") => Failure::fatal(tr!(
            "Your Anthropic account has a billing problem (out of credits?). Check console.anthropic.com → Billing.",
            "Tu cuenta de Anthropic tiene un problema de facturación (¿sin créditos?). Revisa console.anthropic.com → Billing.",
        )),
        (403, _) | (_, "permission_error") => {
            Failure::fatal(tr!("This API key isn't allowed to use {model}. Pick another model in Settings.", "Esta clave de API no tiene permiso para usar {model}. Elige otro modelo en Ajustes."))
        }
        (404, _) | (_, "not_found_error") => Failure::fatal(tr!(
            "The model {model} isn't available to your account. Pick another model in Settings.",
            "El modelo {model} no está disponible para tu cuenta. Elige otro modelo en Ajustes."
        )),
        (413, _) | (_, "request_too_large") => Failure::fatal(tr!("This stream has too much text for one request.", "Este stream tiene demasiado texto para una sola solicitud.")),
        (429, _) if code == "enforced_spend_limit_reached" => Failure::fatal(tr!(
            "Your Anthropic account reached its monthly spend limit. Raise it at console.anthropic.com, or use free picking.",
            "Tu cuenta de Anthropic llegó a su límite de gasto mensual. Súbelo en console.anthropic.com, o usa la selección gratuita.",
        )),
        (429, _) | (_, "rate_limit_error") => {
            retry(tr!("Claude is rate limiting this key. Try again in a minute.", "Claude está limitando las solicitudes de esta clave. Inténtalo de nuevo en un minuto."))
        }
        (500 | 502 | 503 | 504 | 529, _) | (_, "overloaded_error" | "api_error" | "timeout_error") => {
            retry(tr!("Claude is overloaded or having trouble right now. Try again in a few minutes.", "Claude está saturado o tiene problemas en este momento. Inténtalo de nuevo en unos minutos."))
        }
        (400, _) | (_, "invalid_request_error") => Failure::fatal(format!("{}: {detail}", bad_request())),
        _ => Failure::fatal(tr!("Claude returned an error ({status}): {detail}", "Claude devolvió un error ({status}): {detail}")),
    }
}

/// Read the server-sent events and return the parsed JSON answer.
fn read_stream(reader: impl BufRead, model: &str) -> Result<Value, Failure> {
    let mut text = String::new();
    let mut stop_reason: Option<String> = None;
    let mut stop_details = Value::Null;
    let mut block_is_text: Vec<bool> = Vec::new();
    for line in reader.lines() {
        let line = line.map_err(|e| Failure {
            message: tr!("The connection to Claude dropped: {e}", "Se cortó la conexión con Claude: {e}"),
            retry: true,
            wait: None,
        })?;
        let Some(data) = line.strip_prefix("data:") else { continue };
        let Ok(event) = serde_json::from_str::<Value>(data.trim()) else { continue };
        match event["type"].as_str().unwrap_or("") {
            "content_block_start" => {
                let i = event["index"].as_u64().unwrap_or(0) as usize;
                if block_is_text.len() <= i {
                    block_is_text.resize(i + 1, false);
                }
                let block = &event["content_block"];
                block_is_text[i] = block["type"] == "text";
                if let Some(t) = block["text"].as_str() {
                    if block_is_text[i] {
                        text.push_str(t);
                    }
                }
            }
            "content_block_delta" => {
                let i = event["index"].as_u64().unwrap_or(0) as usize;
                let delta = &event["delta"];
                if block_is_text.get(i).copied().unwrap_or(false) && delta["type"] == "text_delta" {
                    text.push_str(delta["text"].as_str().unwrap_or(""));
                }
            }
            "message_delta" => {
                if let Some(r) = event["delta"]["stop_reason"].as_str() {
                    stop_reason = Some(r.to_string());
                }
                if !event["delta"]["stop_details"].is_null() {
                    stop_details = event["delta"]["stop_details"].clone();
                }
            }
            "error" => {
                let error = &event["error"];
                // Status is 200 on a stream error: classify by type.
                let status = match error["type"].as_str().unwrap_or("") {
                    "overloaded_error" => 529,
                    "rate_limit_error" => 429,
                    "api_error" => 500,
                    _ => 0,
                };
                return Err(http_failure(status, error, model, None));
            }
            _ => {}
        }
    }
    finish(stop_reason.as_deref(), &stop_details, &text)
}

/// Check why Claude stopped before trusting the text.
fn finish(stop_reason: Option<&str>, stop_details: &Value, text: &str) -> Result<Value, Failure> {
    match stop_reason {
        Some("end_turn") | Some("stop_sequence") => {}
        Some("refusal") => {
            let why = stop_details["explanation"].as_str().map(|e| format!(" ({e})")).unwrap_or_default();
            return Err(Failure::fatal(tr!(
                "Claude declined to pick clips from this stream{why}. The free picks are kept.",
                "Claude no quiso elegir clips de este stream{why}. Se conservan los de la selección gratuita."
            )));
        }
        Some("max_tokens") => {
            return Err(Failure::fatal(tr!("Claude's answer was cut off before it finished. Try again.", "La respuesta de Claude se cortó antes de terminar. Inténtalo de nuevo.")));
        }
        Some(other) => return Err(Failure::fatal(tr!("Claude stopped unexpectedly ({other}).", "Claude se detuvo inesperadamente ({other})."))),
        None => {
            return Err(Failure {
                message: tr!("The answer from Claude ended early. Try again.", "La respuesta de Claude terminó antes de tiempo. Inténtalo de nuevo."),
                retry: true,
                wait: None,
            })
        }
    }
    crate::llm::parse_json(text).map_err(Failure::fatal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(model: &str) -> Request<'static> {
        static SCHEMA: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
        Request {
            api_key: "k",
            model: Box::leak(model.to_string().into_boxed_str()),
            system: "s",
            user: "u",
            schema: SCHEMA.get_or_init(|| json!({"type": "object"})),
            effort: "medium",
        }
    }

    #[test]
    fn request_body_follows_current_api() {
        let b = body(&req("claude-opus-5-5"), true);
        assert_eq!(b["output_config"]["format"]["type"], "json_schema");
        assert_eq!(b["output_config"]["effort"], "medium");
        assert_eq!(b["fallbacks"], "default");
        assert_eq!(b["stream"], true);
        // Rejected by current models.
        for field in ["temperature", "top_p", "top_k", "thinking"] {
            assert!(b.get(field).is_none(), "{field}");
        }
        // Older models don't get effort; Haiku 5.5 has no server-side fallback.
        assert!(body(&req("claude-haiku-4-5"), false)["output_config"].get("effort").is_none());
        assert!(!supports_fallbacks("claude-haiku-5-5"));
        assert!(supports_effort("claude-haiku-5-5"));
    }

    fn sse(events: &[Value]) -> String {
        events.iter().map(|e| format!("event: {}\ndata: {}\n\n", e["type"].as_str().unwrap(), e)).collect()
    }

    #[test]
    fn joins_text_and_skips_thinking() {
        let s = sse(&[
            json!({"type": "message_start", "message": {"model": "claude-opus-5-5"}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": ""}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "{nope"}}),
            json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "{\"picks\": "}}),
            json!({"type": "ping"}),
            // A mid-stream fallback continues the same text in a new block.
            json!({"type": "content_block_start", "index": 2, "content_block": {"type": "fallback", "from": {}, "to": {}}}),
            json!({"type": "content_block_start", "index": 3, "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 3, "delta": {"type": "text_delta", "text": "[]}"}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 5}}),
            json!({"type": "message_stop"}),
        ]);
        let v = read_stream(BufReader::new(s.as_bytes()), "m").unwrap();
        assert_eq!(v, json!({"picks": []}));
    }

    #[test]
    fn refusal_and_cutoff_are_errors() {
        let refusal = sse(&[
            json!({"type": "message_delta", "delta": {"stop_reason": "refusal", "stop_details": {"type": "refusal", "category": null}}}),
        ]);
        let e = read_stream(BufReader::new(refusal.as_bytes()), "m").unwrap_err();
        assert!(e.message.contains("declined") && !e.retry);
        let cut = sse(&[json!({"type": "message_delta", "delta": {"stop_reason": "max_tokens"}})]);
        assert!(read_stream(BufReader::new(cut.as_bytes()), "m").unwrap_err().message.contains("cut off"));
        // Stream that ends without a stop reason: worth retrying.
        assert!(read_stream(BufReader::new("".as_bytes()), "m").unwrap_err().retry);
    }

    #[test]
    fn stream_errors_are_classified_by_type() {
        let s = sse(&[json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}})]);
        let e = read_stream(BufReader::new(s.as_bytes()), "m").unwrap_err();
        assert!(e.retry);
    }

    #[test]
    fn http_errors_become_actionable_messages() {
        let f = http_failure(401, &json!({"type": "authentication_error"}), "m", None);
        assert!(f.message.contains("API key") && !f.retry);
        let f = http_failure(429, &json!({"type": "rate_limit_error", "details": {"error_code": "enforced_spend_limit_reached"}}), "m", None);
        assert!(f.message.contains("spend limit") && !f.retry);
        let f = http_failure(429, &json!({"type": "rate_limit_error"}), "m", Some(7));
        assert!(f.retry && f.wait == Some(7));
        let f = http_failure(529, &json!({"type": "overloaded_error"}), "m", None);
        assert!(f.retry);
        let f = http_failure(404, &json!({"type": "not_found_error"}), "claude-x", None);
        assert!(f.message.contains("claude-x"));
        let f = http_failure(400, &json!({"type": "invalid_request_error", "message": "bad"}), "m", None);
        assert!(f.message.starts_with(&bad_request()));
    }

    fn stream_ok(text: &str) -> String {
        let events = [
            json!({"type": "message_start", "message": {"model": "claude-opus-5-5"}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 9}}),
            json!({"type": "message_stop"}),
        ];
        crate::llm::mock::http("200 OK", "", "text/event-stream", &sse(&events))
    }

    #[test]
    fn talks_to_the_messages_api() {
        use crate::llm::mock;
        let (url, got) = mock::serve(vec![
            // Overloaded first: retried after retry-after.
            mock::http("529 Overloaded", "retry-after: 0\r\n", "application/json",
                &json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}).to_string()),
            stream_ok("{\"picks\": [{\"id\": 1, \"title\": \"t\", \"why\": \"w\"}]}"),
        ]);
        let v = chat_json_at(&format!("{url}/v1/messages"), &req("claude-opus-5-5")).unwrap();
        assert_eq!(v["picks"][0]["id"], 1);
        let got = got.lock().unwrap();
        assert_eq!(got.len(), 2);
        let head = &got[1].head;
        assert!(head.starts_with("post /v1/messages "));
        assert!(head.contains("x-api-key: k\r\n"));
        assert!(head.contains("anthropic-version: 2026-10-21\r\n"));
        assert!(head.contains("anthropic-beta: server-side-fallback-2026-07-01\r\n"));
        assert!(head.contains("content-type: application/json"));
        let b = &got[1].body;
        assert_eq!(b["model"], "claude-opus-5-5");
        assert_eq!(b["messages"][0]["role"], "user");
        assert_eq!(b["system"], "s");
        assert_eq!(b["output_config"]["format"]["schema"], json!({"type": "object"}));
    }

    #[test]
    fn retries_without_fallbacks_if_the_beta_is_refused() {
        use crate::llm::mock;
        let (url, got) = mock::serve(vec![
            mock::json("400 Bad Request", &json!({"type": "error", "error": {"type": "invalid_request_error", "message": "Unexpected value(s) for the anthropic-beta header."}})),
            stream_ok("{\"ok\": true}"),
        ]);
        let v = chat_json_at(&url, &req("claude-opus-5-5")).unwrap();
        assert_eq!(v["ok"], true);
        let got = got.lock().unwrap();
        assert!(got[0].head.contains("anthropic-beta") && got[0].body["fallbacks"] == "default");
        assert!(!got[1].head.contains("anthropic-beta") && got[1].body.get("fallbacks").is_none());
    }

    #[test]
    fn a_rejected_key_is_not_retried() {
        use crate::llm::mock;
        let (url, got) = mock::serve(vec![mock::json(
            "401 Unauthorized",
            &json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}),
        )]);
        let e = chat_json_at(&url, &req("claude-opus-5-5")).unwrap_err();
        assert!(e.contains("API key"));
        assert_eq!(got.lock().unwrap().len(), 1);
    }

    /// Real request with a fake key: checks the URL and headers are accepted
    /// up to authentication. Run with: cargo test live_bad_key -- --ignored
    #[test]
    #[ignore]
    fn live_bad_key() {
        let e = chat_json(&Request { api_key: "sk-ant-not-a-real-key", ..req("claude-opus-5-5") }).unwrap_err();
        assert!(e.contains("API key"), "{e}");
    }
}
