//! Chat with an OpenAI-compatible API and get JSON that follows a schema.
//! Used for the local model (llama-server on this computer) and, later,
//! cloud providers that speak the same API (OpenAI, Gemini, Groq, Ollama…).

use serde_json::{json, Value};
use std::time::Duration;

pub struct ChatRequest<'a> {
    /// e.g. "http://127.0.0.1:9931/v1"
    pub base_url: &'a str,
    pub api_key: Option<&'a str>,
    pub model: &'a str,
    pub system: &'a str,
    pub user: &'a str,
    pub schema: &'a Value,
    pub max_tokens: u32,
    pub temperature: Option<f32>,
}

/// Send the chat and parse the answer as JSON.
pub fn chat_json(req: &ChatRequest) -> Result<Value, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| e.to_string())?;
    let mut body = json!({
        "model": req.model,
        "messages": [
            {"role": "system", "content": req.system},
            {"role": "user", "content": req.user},
        ],
        "max_tokens": req.max_tokens,
        "response_format": {
            "type": "json_schema",
            "json_schema": {"name": "result", "strict": true, "schema": req.schema},
        },
    });
    if let Some(t) = req.temperature {
        body["temperature"] = json!(t);
    }
    let mut call = client.post(format!("{}/chat/completions", req.base_url.trim_end_matches('/'))).json(&body);
    if let Some(key) = req.api_key {
        call = call.bearer_auth(key);
    }
    let resp = call.send().map_err(|e| format!("The AI didn't answer: {e}"))?;
    let status = resp.status();
    let reply: Value = resp.json().map_err(|e| format!("The AI sent an unreadable answer: {e}"))?;
    if !status.is_success() {
        let msg = reply["error"]["message"].as_str().unwrap_or("unknown error");
        return Err(format!("The AI returned an error ({status}): {msg}"));
    }
    let choice = &reply["choices"][0];
    if choice["finish_reason"] == "length" {
        return Err("The AI's answer was cut off before it finished.".into());
    }
    let text = choice["message"]["content"].as_str().ok_or("The AI's answer was empty.")?;
    parse_json(text)
}

/// The JSON in a model's answer, tolerating a code fence around it.
fn parse_json(text: &str) -> Result<Value, String> {
    let t = text.trim();
    let t = t.strip_prefix("```json").or_else(|| t.strip_prefix("```")).unwrap_or(t);
    let t = t.strip_suffix("```").unwrap_or(t).trim();
    serde_json::from_str(t).map_err(|e| format!("The AI's answer wasn't valid JSON: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_fenced_json() {
        assert_eq!(parse_json(r#"{"a":1}"#).unwrap()["a"], 1);
        assert_eq!(parse_json("```json\n{\"a\":2}\n```").unwrap()["a"], 2);
        assert!(parse_json("nope").is_err());
    }
}
