//! Anthropic Claude SSE event helpers
//!
//! Claude uses a different SSE format than OpenAI:
//! - Uses `event:` field with named event types
//! - Explicit block management (start/delta/stop)
//! - Different JSON payload structure

use axum::response::sse::Event;
use simllm_core::types::anthropic::{
    ContentBlockDeltaEvent, ContentBlockStartEvent, ContentBlockStopEvent,
    MessageDeltaEvent, MessageStartEvent, MessageStopEvent, PingEvent,
};

/// Create a message_start event
pub fn message_start_event(request_id: &str, model: &str, input_tokens: u32) -> Event {
    let data = MessageStartEvent::new(request_id, model, input_tokens);
    Event::default()
        .event("message_start")
        .data(serde_json::to_string(&data).unwrap())
}

/// Create a content_block_start event
pub fn content_block_start_event(index: u32) -> Event {
    let data = ContentBlockStartEvent::new(index);
    Event::default()
        .event("content_block_start")
        .data(serde_json::to_string(&data).unwrap())
}

/// Create a content_block_delta event with text
pub fn content_block_delta_event(index: u32, text: &str) -> Event {
    let data = ContentBlockDeltaEvent::new(index, text.to_string());
    Event::default()
        .event("content_block_delta")
        .data(serde_json::to_string(&data).unwrap())
}

/// Create a content_block_stop event
pub fn content_block_stop_event(index: u32) -> Event {
    let data = ContentBlockStopEvent::new(index);
    Event::default()
        .event("content_block_stop")
        .data(serde_json::to_string(&data).unwrap())
}

/// Create a message_delta event with stop reason and output tokens
pub fn message_delta_event(stop_reason: &str, output_tokens: u32) -> Event {
    let data = MessageDeltaEvent::new(stop_reason.to_string(), output_tokens);
    Event::default()
        .event("message_delta")
        .data(serde_json::to_string(&data).unwrap())
}

/// Create a message_stop event (final event)
pub fn message_stop_event() -> Event {
    let data = MessageStopEvent::new();
    Event::default()
        .event("message_stop")
        .data(serde_json::to_string(&data).unwrap())
}

/// Create a ping event for keep-alive
pub fn ping_event() -> Event {
    let data = PingEvent::new();
    Event::default()
        .event("ping")
        .data(serde_json::to_string(&data).unwrap())
}

/// Create an error event for streaming errors
pub fn error_event(error_type: &str, message: &str) -> Event {
    let data = serde_json::json!({
        "type": "error",
        "error": {
            "type": error_type,
            "message": message
        }
    });
    Event::default()
        .event("error")
        .data(data.to_string())
}
