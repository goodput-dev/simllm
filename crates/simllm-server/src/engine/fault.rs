//! Errors in each provider's own wire format.

use axum::{
    http::{HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

use super::Dialect;

/// An error to return instead of a completion.
#[derive(Debug, Clone)]
pub struct Fault {
    pub status: u16,
    pub message: String,
    /// Seconds a client should wait (429/503/529): sent as `retry-after`.
    pub retry_after: Option<u64>,
    /// OpenAI `param`.
    pub param: Option<String>,
    /// OpenAI `code` override (for example `context_length_exceeded`).
    pub code: Option<String>,
}

impl Fault {
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            retry_after: match status {
                429 => Some(1),
                503 | 529 => Some(2),
                _ => None,
            },
            param: None,
            code: None,
        }
    }

    /// The default message for an injected status code.
    pub fn injected(status: u16) -> Self {
        let msg = match status {
            400 => "Invalid request (injected by simllm).",
            401 => "Incorrect API key provided.",
            403 => "You do not have permission to use this model.",
            404 => "The requested model or resource does not exist.",
            408 => "The request timed out.",
            429 => "Rate limit reached. Please try again later.",
            500 => "The server had an error while processing your request.",
            502 => "Bad gateway.",
            503 => "The service is temporarily unavailable.",
            504 => "The request timed out before a response was generated.",
            529 => "The model is currently overloaded. Please try again later.",
            _ => "Request failed.",
        };
        Self::new(status, msg)
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(400, message)
    }

    pub fn param(mut self, p: &str) -> Self {
        self.param = Some(p.to_string());
        self
    }

    pub fn code(mut self, c: &str) -> Self {
        self.code = Some(c.to_string());
        self
    }

    pub fn unauthorized() -> Self {
        Self::new(401, "Incorrect API key provided.").code("invalid_api_key")
    }

    pub fn model_not_found(model: &str) -> Self {
        Self::new(
            404,
            format!("The model `{model}` does not exist or you do not have access to it."),
        )
        .code("model_not_found")
    }

    pub fn not_found(what: &str) -> Self {
        Self::new(404, format!("No such {what}."))
    }

    /// Render in the given dialect.
    pub fn render(&self, dialect: Dialect, request_id: &str) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut extra: Vec<(&'static str, String)> = Vec::new();
        let body: Value = match dialect {
            Dialect::OpenAI => {
                let (ty, default_code): (&str, Option<&str>) = match self.status {
                    400 | 404 | 413 | 422 => ("invalid_request_error", None),
                    401 => ("invalid_request_error", Some("invalid_api_key")),
                    403 => ("permission_error", None),
                    429 => ("requests", Some("rate_limit_exceeded")),
                    _ => ("server_error", None),
                };
                json!({"error": {
                    "message": self.message,
                    "type": ty,
                    "param": self.param,
                    "code": self.code.as_deref().or(default_code),
                }})
            }
            Dialect::Azure => {
                let code = self.code.clone().unwrap_or_else(|| match self.status {
                    404 => "DeploymentNotFound".to_string(),
                    s => s.to_string(),
                });
                json!({"error": {
                    "code": code,
                    "message": self.message,
                    "param": self.param,
                    "type": if self.status >= 500 { Value::from("server_error") } else { Value::Null },
                    "status": self.status,
                }})
            }
            Dialect::Anthropic => {
                let ty = match self.status {
                    400 | 422 => "invalid_request_error",
                    401 => "authentication_error",
                    403 => "permission_error",
                    404 => "not_found_error",
                    413 => "request_too_large",
                    429 => "rate_limit_error",
                    504 => "timeout_error",
                    529 => "overloaded_error",
                    _ => "api_error",
                };
                json!({"type": "error", "error": {"type": ty, "message": self.message}, "request_id": request_id})
            }
            Dialect::Gemini => {
                let st = match self.status {
                    400 | 422 => "INVALID_ARGUMENT",
                    401 => "UNAUTHENTICATED",
                    403 => "PERMISSION_DENIED",
                    404 => "NOT_FOUND",
                    429 => "RESOURCE_EXHAUSTED",
                    499 => "CANCELLED",
                    501 => "UNIMPLEMENTED",
                    503 | 529 => "UNAVAILABLE",
                    504 => "DEADLINE_EXCEEDED",
                    _ => "INTERNAL",
                };
                let mut err = json!({"code": self.status, "message": self.message, "status": st});
                if let Some(s) = self.retry_after {
                    err["details"] = json!([{
                        "@type": "type.googleapis.com/google.rpc.RetryInfo",
                        "retryDelay": format!("{s}s")
                    }]);
                }
                json!({ "error": err })
            }
            Dialect::Bedrock => {
                let ty = bedrock_error_type(self.status);
                extra.push((
                    "x-amzn-errortype",
                    format!("{ty}:http://internal.amazon.com/coral/com.amazon.bedrock/"),
                ));
                json!({"message": self.message})
            }
            Dialect::Cohere => json!({"id": request_id, "message": self.message}),
            Dialect::Ollama => json!({"error": self.message}),
        };
        let mut resp = (status, Json(body)).into_response();
        let h = resp.headers_mut();
        for (k, v) in extra {
            if let Ok(v) = HeaderValue::from_str(&v) {
                h.insert(HeaderName::from_static(k), v);
            }
        }
        if let Some(s) = self.retry_after {
            h.insert("retry-after", HeaderValue::from(s));
            if matches!(dialect, Dialect::OpenAI | Dialect::Azure) {
                h.insert("retry-after-ms", HeaderValue::from(s * 1000));
            }
        }
        if dialect == Dialect::Anthropic && self.status == 429 {
            h.insert(
                "anthropic-ratelimit-requests-remaining",
                HeaderValue::from_static("0"),
            );
        }
        resp
    }
}

pub fn bedrock_error_type(status: u16) -> &'static str {
    match status {
        400 | 422 => "ValidationException",
        401 => "UnrecognizedClientException",
        403 => "AccessDeniedException",
        404 => "ResourceNotFoundException",
        408 | 504 => "ModelTimeoutException",
        424 => "ModelErrorException",
        429 => "ThrottlingException",
        502 | 503 | 529 => "ServiceUnavailableException",
        _ => "InternalServerException",
    }
}
