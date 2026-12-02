//! The errors of a failed REST request (Eris's `lib/errors/`): `DiscordHTTPError` when Discord
//! answers with an HTTP error and no JSON error code, `DiscordRESTError` when it answers with a
//! JSON error.

use std::backtrace::Backtrace;
use std::fmt;

use serde_json::Value;

/// What a failed request was and what Discord answered, shared by both error kinds.
#[derive(Debug)]
pub struct FailedRequest {
    /// HTTP method of the request.
    pub method: String,
    /// Path of the request (base URL, endpoint and query string), as Eris's `req.path`.
    pub path: String,
    /// HTTP status code of the response.
    pub status: u16,
    /// Reason phrase of the status (`Bad Gateway`).
    pub status_message: String,
    /// Headers of the response (Eris's `headers` getter reads a `headers` field of the body
    /// instead, which Discord never sends).
    pub headers: Vec<(String, String)>,
    /// The body of the response: parsed JSON, or the text as a JSON string, or `null` when empty.
    pub response: Value,
    /// The call site of the request (Eris appends the stack captured before queueing).
    pub backtrace: Backtrace,
}

/// A request failed with an HTTP error and no JSON error code, such as a `502 Bad Gateway`
/// (Eris's `DiscordHTTPError`).
#[derive(Debug)]
pub struct DiscordHttpError {
    /// The request and the response.
    pub request: FailedRequest,
    message: String,
}

impl DiscordHttpError {
    /// The error of a failed request: `<status> <status message> on <METHOD> <path>`, followed by
    /// one line per array field of the body.
    pub fn new(request: FailedRequest) -> Self {
        let mut message = format!(
            "{} {} on {} {}",
            request.status, request.status_message, request.method, request.path
        );
        let errors = Self::flatten_errors(&request.response, "");
        if !errors.is_empty() {
            message.push_str("\n  ");
            message.push_str(&errors.join("\n  "));
        }
        Self { request, message }
    }

    /// The HTTP status code (Eris's `code`).
    pub fn code(&self) -> u16 {
        self.request.status
    }

    /// The message.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The error name, `DiscordHTTPError`.
    pub fn name(&self) -> &'static str {
        "DiscordHTTPError"
    }

    /// The headers of the response.
    pub fn headers(&self) -> &[(String, String)] {
        &self.request.headers
    }

    /// One `<prefix><field>: <value>` line per element of each array field, skipping `message`
    /// and `code`; other fields are ignored.
    pub fn flatten_errors(errors: &Value, key_prefix: &str) -> Vec<String> {
        let mut messages = Vec::new();
        let Some(object) = errors.as_object() else {
            return messages;
        };
        for (field, value) in object {
            if field == "message" || field == "code" {
                continue;
            }
            if let Some(list) = value.as_array() {
                messages.extend(list.iter().map(|v| format!("{key_prefix}{field}: {}", js_string(v))));
            }
        }
        messages
    }
}

impl fmt::Display for DiscordHttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.name(), self.message)
    }
}

impl std::error::Error for DiscordHttpError {}

/// A request failed with a JSON error from Discord, such as `Missing Permissions` or `Unknown
/// Message` (Eris's `DiscordRESTError`).
#[derive(Debug)]
pub struct DiscordRestError {
    /// The request and the response.
    pub request: FailedRequest,
    code: i64,
    message: String,
}

impl DiscordRestError {
    /// The error of a JSON error answer: Discord's message (`Unknown error` without one) followed
    /// by one line per invalid field.
    pub fn new(request: FailedRequest) -> Self {
        let response = &request.response;
        let code = match response.get("code") {
            Some(Value::Number(n)) => n.as_f64().map_or(-1, |f| f as i64),
            Some(Value::String(s)) => s.trim().parse::<f64>().map_or(-1, |f| f as i64),
            Some(Value::Bool(true)) => 1,
            _ => -1,
        };
        let code = if code == 0 { -1 } else { code };
        let mut message = match response.get("message") {
            Some(Value::String(s)) if !s.is_empty() => s.clone(),
            Some(v) if crate::util::json::is_truthy(v) => js_string(v),
            _ => "Unknown error".to_string(),
        };
        match response.get("errors") {
            Some(errors) if crate::util::json::is_truthy(errors) => {
                message.push_str("\n  ");
                message.push_str(&Self::flatten_errors(errors, "").join("\n  "));
            }
            _ => {
                let errors = Self::flatten_errors(response, "");
                if !errors.is_empty() {
                    message.push_str("\n  ");
                    message.push_str(&errors.join("\n  "));
                }
            }
        }
        Self { request, code, message }
    }

    /// Discord's JSON error code, or `-1` when it sent none (Eris's `code`).
    pub fn code(&self) -> i64 {
        self.code
    }

    /// The message.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The error name, `DiscordRESTError [<code>]`.
    pub fn name(&self) -> String {
        format!("DiscordRESTError [{}]", self.code)
    }

    /// The headers of the response.
    pub fn headers(&self) -> &[(String, String)] {
        &self.request.headers
    }

    /// Flattens Discord's nested error object into `path.to.field: message` lines.
    pub fn flatten_errors(errors: &Value, key_prefix: &str) -> Vec<String> {
        let mut messages = Vec::new();
        let Some(object) = errors.as_object() else {
            return messages;
        };
        for (field, value) in object {
            if field == "message" || field == "code" {
                continue;
            }
            if field == "_errors" {
                for e in value.as_array().into_iter().flatten() {
                    let text = js_string(e.get("message").unwrap_or(&Value::Null));
                    messages.push(if key_prefix.is_empty() {
                        text
                    } else {
                        format!("{key_prefix}: {text}")
                    });
                }
                continue;
            }
            if let Some(list) = value.get("_errors").filter(|v| crate::util::json::is_truthy(v)) {
                for e in list.as_array().into_iter().flatten() {
                    let text = js_string(e.get("message").unwrap_or(&Value::Null));
                    messages.push(format!("{key_prefix}{field}: {text}"));
                }
            } else if let Some(list) = value.as_array() {
                messages.extend(list.iter().map(|v| format!("{key_prefix}{field}: {}", js_string(v))));
            } else if value.is_object() {
                messages.extend(Self::flatten_errors(value, &format!("{key_prefix}{field}.")));
            }
        }
        messages
    }
}

impl fmt::Display for DiscordRestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.name(), self.message)
    }
}

impl std::error::Error for DiscordRestError {}

/// A JSON value as JavaScript's string conversion writes it (`"text"` without quotes).
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".to_string(),
        Value::Array(list) => list.iter().map(js_string).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests;
