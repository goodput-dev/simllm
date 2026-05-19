pub mod anthropic;

use axum::response::sse::Event;
use serde::Serialize;

/// Create an SSE event from a serializable value
pub fn create_event<T: Serialize>(data: &T) -> Result<Event, serde_json::Error> {
    let json = serde_json::to_string(data)?;
    Ok(Event::default().data(json))
}

/// Create the final [DONE] event
pub fn done_event() -> Event {
    Event::default().data("[DONE]")
}

/// Create an error event
pub fn error_event(message: &str, error_type: &str) -> Event {
    let error = serde_json::json!({
        "error": {
            "message": message,
            "type": error_type,
        }
    });
    Event::default().data(error.to_string())
}
