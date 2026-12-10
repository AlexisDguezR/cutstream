//! Chat with an OpenAI-compatible API and get JSON back. Used for the local
//! model (llama-server on this computer) and for cloud providers that speak
//! the same API: OpenAI, Gemini, Groq, OpenRouter, Ollama…
//!
//! Providers differ in what they accept, so a request steps down when one
//! is rejected (HTTP 400): a strict JSON schema, then plain JSON mode with
//! the schema in the prompt, then plain text. The JSON is read tolerantly
//! (code fences, text around it). Cloud requests send no `max_tokens` or
//! `temperature`: newer OpenAI models reject both.

use serde_json::{json, Value};
use std::time::Duration;

pub struct ChatRequest<'a> {
    /// e.g. "http://127.0.0.1:9931/v1" or "https://api.openai.com/v1"
    pub base_url: &'a str,
    pub api_key: Option<&'a str>,
    pub model: &'a str,
    pub system: &'a str,
    pub user: &'a str,
    pub schema: &'a Value,
    /// Sent only when set (the local model); cloud requests leave it out.
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
}

/// How the answer's format is requested, strictest first.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Format {
    Schema,
    JsonMode,
    Plain,
}

const ATTEMPTS: u32 = 4;

/// Send the chat and parse the answer as JSON.
pub fn chat_json(req: &ChatRequest) -> Result<Value, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(900))
        .build()
        .map_err(|e| e.to_string())?;
    let mut format = Format::Schema;
    let mut attempt = 0;
    loop {
        match send(&client, req, format) {
            Ok(v) => return Ok(v),
            Err(Failure::Unsupported(msg)) => {
                format = match format {
                    Format::Schema => Format::JsonMode,
                    Format::JsonMode => Format::Plain,
                    Format::Plain => return Err(msg),
                };
            }
            Err(Failure::Retry(msg, wait)) => {
                attempt += 1;
                if attempt >= ATTEMPTS {
                    return Err(msg);
                }
                std::thread::sleep(Duration::from_secs(wait.unwrap_or(2u64 << attempt).min(30)));
            }
            Err(Failure::Fatal(msg)) => return Err(msg),
        }
    }
}

enum Failure {
    /// The provider rejected the request (400): try a simpler format.
    Unsupported(String),
    Retry(String, Option<u64>),
    Fatal(String),
}

fn body(req: &ChatRequest, format: Format) -> Value {
    let mut user = req.user.to_string();
    if format != Format::Schema {
        user.push_str(&format!(
            "\n\nAnswer with only a JSON object that follows this JSON schema, nothing else:\n{}",
            req.schema
        ));
    }
    let mut body = json!({
        "model": req.model,
        "messages": [
            {"role": "system", "content": req.system},
            {"role": "user", "content": user},
        ],
    });
    match format {
        Format::Schema => {
            body["response_format"] = json!({
                "type": "json_schema",
                "json_schema": {"name": "result", "strict": true, "schema": req.schema},
            })
        }
        Format::JsonMode => body["response_format"] = json!({"type": "json_object"}),
        Format::Plain => {}
    }
    if let Some(n) = req.max_tokens {
        body["max_tokens"] = json!(n);
    }
    if let Some(t) = req.temperature {
        body["temperature"] = json!(t);
    }
    body
}

fn send(client: &reqwest::blocking::Client, req: &ChatRequest, format: Format) -> Result<Value, Failure> {
    let url = format!("{}/chat/completions", req.base_url.trim().trim_end_matches('/'));
    let mut call = client.post(&url).json(&body(req, format));
    if let Some(key) = req.api_key.filter(|k| !k.is_empty()) {
        call = call.bearer_auth(key);
    }
    let resp = call
        .send()
        .map_err(|e| Failure::Retry(tr!("Couldn't reach the AI at {}: {e}", "No se pudo conectar con la IA en {}: {e}", req.base_url), None))?;
    let status = resp.status().as_u16();
    let wait = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    let text = resp.text().unwrap_or_default();
    let reply: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if status != 200 {
        return Err(http_failure(status, &reply, req, wait));
    }
    let choice = &reply["choices"][0];
    if choice.is_null() {
        return Err(Failure::Fatal(tr!(
            "The AI at {} sent an answer CutStream can't read. Check the address in Settings.",
            "La IA en {} envió una respuesta que CutStream no puede leer. Revisa la dirección en Ajustes.",
            req.base_url
        )));
    }
    if let Some(refusal) = choice["message"]["refusal"].as_str().filter(|r| !r.is_empty()) {
        return Err(Failure::Fatal(tr!("The AI declined to pick clips: {refusal}", "La IA no quiso elegir clips: {refusal}")));
    }
    if choice["finish_reason"] == "length" {
        return Err(Failure::Fatal(tr!("The AI's answer was cut off before it finished.", "La respuesta de la IA se cortó antes de terminar.")));
    }
    let content = choice["message"]["content"].as_str().unwrap_or("");
    if content.trim().is_empty() {
        return Err(Failure::Retry(tr!("The AI's answer was empty.", "La respuesta de la IA llegó vacía."), None));
    }
    parse_json(content).map_err(|e| match format {
        // Unreadable without a schema: try asking more strictly is not an
        // option, so a fresh attempt is the best bet.
        Format::Plain => Failure::Retry(e, None),
        _ => Failure::Unsupported(e),
    })
}

fn http_failure(status: u16, reply: &Value, req: &ChatRequest, wait: Option<u64>) -> Failure {
    // OpenAI-style errors: {"error": {"message", "type", "code"}}; some
    // providers send a list or a bare string.
    let error = if reply["error"].is_object() {
        &reply["error"]
    } else if reply[0]["error"].is_object() {
        &reply[0]["error"]
    } else {
        reply
    };
    let detail = error["message"]
        .as_str()
        .or_else(|| reply["error"].as_str())
        .unwrap_or("no details")
        .to_string();
    let code = error["code"].as_str().or_else(|| error["type"].as_str()).unwrap_or("");
    match status {
        400 | 422 => Failure::Unsupported(tr!("The AI rejected the request: {detail}", "La IA rechazó la solicitud: {detail}")),
        401 => Failure::Fatal(tr!("The AI provider rejected the API key. Check it in Settings → Clip picking.", "El proveedor de IA rechazó la clave de API. Revísala en Ajustes → Selección de clips.")),
        402 => Failure::Fatal(tr!("The AI provider reports a billing problem: {detail}", "El proveedor de IA reporta un problema de facturación: {detail}")),
        403 => Failure::Fatal(tr!("This API key isn't allowed to use {}: {detail}", "Esta clave de API no tiene permiso para usar {}: {detail}", req.model)),
        404 => Failure::Fatal(tr!(
            "The model \"{}\" or the address {} wasn't found. Check both in Settings.",
            "No se encontró el modelo \"{}\" o la dirección {}. Revisa ambos en Ajustes.",
            req.model, req.base_url
        )),
        429 if code == "insufficient_quota" => {
            Failure::Fatal(tr!("Your AI provider account is out of credits or quota.", "Tu cuenta del proveedor de IA se quedó sin créditos o cuota."))
        }
        429 => Failure::Retry(tr!("The AI provider is rate limiting this key. Try again in a minute.", "El proveedor de IA está limitando las solicitudes de esta clave. Inténtalo de nuevo en un minuto."), wait),
        500..=599 => Failure::Retry(tr!("The AI provider is having trouble ({status}). Try again later.", "El proveedor de IA tiene problemas ({status}). Inténtalo más tarde."), wait),
        _ => Failure::Fatal(tr!("The AI returned an error ({status}): {detail}", "La IA devolvió un error ({status}): {detail}")),
    }
}

/// The JSON object in a model's answer, tolerating code fences and text
/// around it.
pub fn parse_json(text: &str) -> Result<Value, String> {
    let t = text.trim();
    if let Ok(v) = serde_json::from_str::<Value>(t) {
        return Ok(v);
    }
    match (t.find('{'), t.rfind('}')) {
        (Some(a), Some(b)) if b > a => serde_json::from_str(&t[a..=b])
            .map_err(|e| tr!("The AI's answer wasn't valid JSON: {e}", "La respuesta de la IA no era JSON válido: {e}")),
        _ => Err(tr!("The AI's answer wasn't JSON.", "La respuesta de la IA no era JSON.")),
    }
}

/// A scripted local HTTP server for tests: answers each request with the
/// next canned response and records what it received.
#[cfg(test)]
pub mod mock {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Clone)]
    pub struct Received {
        pub head: String,
        pub body: serde_json::Value,
    }

    /// Start a server that answers with `responses` (raw HTTP), in order.
    /// Returns its base URL and the requests it got.
    pub fn serve(responses: Vec<String>) -> (String, Arc<Mutex<Vec<Received>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let got = Arc::new(Mutex::new(Vec::new()));
        let got2 = got.clone();
        std::thread::spawn(move || {
            for response in responses {
                let Ok((stream, _)) = listener.accept() else { return };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    head.push_str(&line);
                }
                let len = head
                    .lines()
                    .find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap()))
                    .unwrap_or(0);
                let mut body = vec![0; len];
                reader.read_exact(&mut body).unwrap();
                got2.lock().unwrap().push(Received {
                    head: head.to_lowercase(),
                    body: serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null),
                });
                let mut stream = stream;
                stream.write_all(response.as_bytes()).unwrap();
                let _ = stream.flush();
            }
        });
        (url, got)
    }

    pub fn http(status: &str, headers: &str, content_type: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\n{headers}connection: close\r\n\r\n{body}",
            body.len()
        )
    }

    pub fn json(status: &str, body: &serde_json::Value) -> String {
        http(status, "", "application/json", &body.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_fenced_and_wrapped_json() {
        assert_eq!(parse_json(r#"{"a":1}"#).unwrap()["a"], 1);
        assert_eq!(parse_json("```json\n{\"a\":2}\n```").unwrap()["a"], 2);
        assert_eq!(parse_json("Here you go: {\"a\":3} hope it helps").unwrap()["a"], 3);
        assert!(parse_json("nope").is_err());
    }

    fn req(schema: &Value) -> ChatRequest<'_> {
        ChatRequest {
            base_url: "https://x/v1",
            api_key: Some("k"),
            model: "m",
            system: "s",
            user: "u",
            schema,
            max_tokens: None,
            temperature: None,
        }
    }

    #[test]
    fn formats_step_down() {
        let schema = json!({"type": "object"});
        let r = req(&schema);
        let strict = body(&r, Format::Schema);
        assert_eq!(strict["response_format"]["type"], "json_schema");
        assert!(strict.get("max_tokens").is_none() && strict.get("temperature").is_none());
        let json_mode = body(&r, Format::JsonMode);
        assert_eq!(json_mode["response_format"]["type"], "json_object");
        assert!(json_mode["messages"][1]["content"].as_str().unwrap().contains("JSON schema"));
        assert!(body(&r, Format::Plain).get("response_format").is_none());
    }

    #[test]
    fn classifies_provider_errors() {
        let schema = json!({});
        let r = req(&schema);
        assert!(matches!(http_failure(400, &json!({"error": {"message": "bad"}}), &r, None), Failure::Unsupported(_)));
        assert!(matches!(http_failure(401, &Value::Null, &r, None), Failure::Fatal(_)));
        assert!(matches!(
            http_failure(429, &json!({"error": {"code": "insufficient_quota"}}), &r, None),
            Failure::Fatal(_)
        ));
        assert!(matches!(http_failure(429, &Value::Null, &r, Some(3)), Failure::Retry(_, Some(3))));
        assert!(matches!(http_failure(503, &json!([{"error": {"message": "x"}}]), &r, None), Failure::Retry(_, None)));
    }

    #[test]
    fn steps_down_when_a_provider_rejects_json_schema() {
        use super::mock;
        let ok = json!({"choices": [{"message": {"content": "```json\n{\"picks\": []}\n```"}, "finish_reason": "stop"}]});
        let (url, got) = mock::serve(vec![
            mock::json("400 Bad Request", &json!({"error": {"message": "response_format json_schema not supported"}})),
            mock::http("503 Service Unavailable", "retry-after: 0\r\n", "application/json", "{}"),
            mock::json("200 OK", &ok),
        ]);
        let schema = json!({"type": "object"});
        let r = ChatRequest { base_url: &format!("{url}/v1/"), ..req(&schema) };
        assert_eq!(chat_json(&r).unwrap(), json!({"picks": []}));
        let got = got.lock().unwrap();
        assert_eq!(got.len(), 3);
        assert!(got[0].head.starts_with("post /v1/chat/completions "));
        assert!(got[0].head.contains("authorization: bearer k"));
        assert_eq!(got[0].body["response_format"]["type"], "json_schema");
        // After the 400: JSON mode, kept through the 503 retry.
        assert_eq!(got[1].body["response_format"]["type"], "json_object");
        assert_eq!(got[2].body["response_format"]["type"], "json_object");
    }

    #[test]
    fn a_bad_key_stops_at_once() {
        use super::mock;
        let (url, got) = mock::serve(vec![mock::json("401 Unauthorized", &json!({"error": {"message": "bad key"}}))]);
        let schema = json!({});
        let e = chat_json(&ChatRequest { base_url: &url, ..req(&schema) }).unwrap_err();
        assert!(e.contains("API key"), "{e}");
        assert_eq!(got.lock().unwrap().len(), 1);
    }
}

#[cfg(test)]
mod live {
    use super::*;
    /// cargo test live_openai_bad_key -- --ignored
    #[test]
    #[ignore]
    fn live_openai_bad_key() {
        let schema = json!({"type": "object", "properties": {"ok": {"type": "boolean"}}, "required": ["ok"], "additionalProperties": false});
        let e = chat_json(&ChatRequest {
            base_url: "https://api.openai.com/v1",
            api_key: Some("sk-not-a-real-key"),
            model: "gpt-5-mini",
            system: "s",
            user: "u",
            schema: &schema,
            max_tokens: None,
            temperature: None,
        })
        .unwrap_err();
        assert!(e.contains("API key"), "{e}");
    }
}
