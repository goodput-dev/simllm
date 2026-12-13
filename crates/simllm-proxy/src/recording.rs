//! Recorded exchanges: the JSON Lines format `simllm proxy --record` writes
//! and `simllm serve --replay` reads.
//!
//! One line per request/response pair. Request bodies are stored as JSON when
//! they parse as JSON, otherwise as a string. Response bodies are stored as
//! text, or base64 (`response_base64`) when they are not UTF-8 (audio, images).
//! Credentials are never recorded: no request headers are kept.

use std::io::{BufRead, Write};
use std::path::Path;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Exchange {
    pub method: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub query: String,
    #[serde(default)]
    pub request: Value,
    pub status: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_base64: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
}

impl Exchange {
    /// Stores a request body as JSON if it parses, otherwise as a string.
    pub fn request_value(body: &[u8]) -> Value {
        if body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(body).into_owned()))
    }

    pub fn set_response(&mut self, body: &[u8]) {
        match std::str::from_utf8(body) {
            Ok(s) => self.response = Some(s.to_string()),
            Err(_) => {
                self.response_base64 = Some(base64::engine::general_purpose::STANDARD.encode(body))
            }
        }
    }

    pub fn response_bytes(&self) -> Vec<u8> {
        if let Some(b) = &self.response_base64 {
            return base64::engine::general_purpose::STANDARD
                .decode(b)
                .unwrap_or_default();
        }
        self.response.clone().unwrap_or_default().into_bytes()
    }

    /// The replay lookup key: method, path and the request body with object
    /// keys sorted (so key order does not matter). `stream` is part of the
    /// key, since streamed and unstreamed responses differ.
    pub fn key(&self) -> String {
        replay_key(&self.method, &self.path, &self.request)
    }
}

pub fn replay_key(method: &str, path: &str, request: &Value) -> String {
    format!(
        "{} {} {}",
        method.to_ascii_uppercase(),
        path,
        canonical(request)
    )
}

fn canonical(v: &Value) -> String {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .into_iter()
                .map(|k| format!("{}:{}", Value::String(k.clone()), canonical(&m[k])))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(a) => format!(
            "[{}]",
            a.iter().map(canonical).collect::<Vec<_>>().join(",")
        ),
        other => other.to_string(),
    }
}

/// Appends exchanges to a JSON Lines file.
pub struct Recorder {
    file: parking_lot::Mutex<std::fs::File>,
}

impl Recorder {
    pub fn open(path: &Path) -> std::io::Result<Self> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        Ok(Self {
            file: parking_lot::Mutex::new(file),
        })
    }

    pub fn write(&self, ex: &Exchange) {
        let mut line = serde_json::to_string(ex).unwrap_or_default();
        line.push('\n');
        if let Err(e) = self.file.lock().write_all(line.as_bytes()) {
            tracing::warn!("failed to record exchange: {e}");
        }
    }
}

/// Reads a JSON Lines recording. Blank lines and lines starting with `#` are
/// skipped.
pub fn load(path: &Path) -> anyhow::Result<Vec<Exchange>> {
    let f = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut out = Vec::new();
    for (i, line) in f.lines().enumerate() {
        let line = line?;
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let ex: Exchange = serde_json::from_str(t)
            .map_err(|e| anyhow::anyhow!("{}:{}: {e}", path.display(), i + 1))?;
        out.push(ex);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn key_ignores_object_key_order() {
        let a = replay_key("post", "/v1/x", &json!({"a": 1, "b": [{"c": 2, "d": 3}]}));
        let b = replay_key("POST", "/v1/x", &json!({"b": [{"d": 3, "c": 2}], "a": 1}));
        assert_eq!(a, b);
        let c = replay_key("POST", "/v1/x", &json!({"a": 1, "b": [{"c": 2, "d": 4}]}));
        assert_ne!(a, c);
    }

    #[test]
    fn binary_responses_round_trip() {
        let mut ex = Exchange {
            method: "POST".into(),
            path: "/v1/audio/speech".into(),
            query: String::new(),
            request: json!({}),
            status: 200,
            content_type: Some("audio/mpeg".into()),
            response: None,
            response_base64: None,
            ttft_ms: None,
            duration_ms: None,
            timestamp: None,
        };
        ex.set_response(&[0xff, 0xfb, 0x90, 0xc4]);
        assert!(ex.response.is_none());
        assert_eq!(ex.response_bytes(), vec![0xff, 0xfb, 0x90, 0xc4]);
        let line = serde_json::to_string(&ex).unwrap();
        let back: Exchange = serde_json::from_str(&line).unwrap();
        assert_eq!(back, ex);
    }
}
