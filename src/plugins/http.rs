//! Small HTTP helpers over NSH's `fetch` (which also runs on the web).

use nsh_core::prelude::*;
use serde_json::Value;

/// A failed request: its status (0 when it never got one) and message.
#[derive(Clone, Debug, PartialEq)]
pub struct HttpError {
    pub status: u16,
    pub message: String,
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.status == 0 {
            write!(f, "{}", self.message)
        } else {
            write!(f, "HTTP {}: {}", self.status, self.message)
        }
    }
}

impl From<HttpError> for String {
    fn from(e: HttpError) -> String {
        e.to_string()
    }
}

/// Sends `request`; a JSON body (`Value::Null` when empty), or the error the
/// provider wrote.
pub async fn json(request: HttpRequest) -> Result<Value, HttpError> {
    let response = fetch(request)
        .await
        .map_err(|e| HttpError { status: 0, message: e.to_string() })?;
    let status = response.status();
    let body = response.text();
    let value: Value = if body.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&body).unwrap_or(Value::String(body.clone()))
    };
    if response.ok() {
        Ok(value)
    } else {
        let message = value
            .pointer("/error/message")
            .or_else(|| value.pointer("/error_description"))
            .or_else(|| value.pointer("/error"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| body.chars().take(200).collect());
        Err(HttpError { status, message })
    }
}

/// `application/x-www-form-urlencoded` of `pairs`.
pub fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// A string at `pointer`, or "".
pub fn str_at(value: &Value, pointer: &str) -> String {
    value.pointer(pointer).and_then(Value::as_str).unwrap_or_default().to_owned()
}
