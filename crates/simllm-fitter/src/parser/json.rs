//! JSON trace parser

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use crate::fit::FitterError;
use crate::trace::{TraceDataset, TraceMetadata, TraceRecord};

/// Parse traces from a JSON file
///
/// Supports two formats:
/// 1. Full dataset format: `{"traces": [...], "metadata": {...}}`
/// 2. Array of traces: `[{...}, {...}, ...]`
pub fn parse_json(path: &Path) -> Result<TraceDataset, FitterError> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);

    // Try parsing as full dataset first
    let value: serde_json::Value = serde_json::from_reader(reader)
        .map_err(|e| FitterError::ParseError(format!("JSON parse error: {}", e)))?;

    if let Some(obj) = value.as_object() {
        if obj.contains_key("traces") {
            // Full dataset format
            let dataset: TraceDataset = serde_json::from_value(value)
                .map_err(|e| FitterError::ParseError(format!("Dataset parse error: {}", e)))?;
            return Ok(dataset);
        }
    }

    // Try as array of traces
    if value.is_array() {
        let traces: Vec<TraceRecord> = serde_json::from_value(value)
            .map_err(|e| FitterError::ParseError(format!("Traces array parse error: {}", e)))?;

        return Ok(TraceDataset {
            traces,
            metadata: TraceMetadata {
                source: path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("unknown")
                    .to_string(),
                collection_period: None,
                total_requests: 0,
            },
        });
    }

    Err(FitterError::ParseError(
        "JSON must be either a dataset object or array of traces".to_string(),
    ))
}

/// Parse traces from a JSON string
pub fn parse_json_str(json: &str) -> Result<TraceDataset, FitterError> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| FitterError::ParseError(format!("JSON parse error: {}", e)))?;

    if let Some(obj) = value.as_object() {
        if obj.contains_key("traces") {
            let dataset: TraceDataset = serde_json::from_value(value)
                .map_err(|e| FitterError::ParseError(format!("Dataset parse error: {}", e)))?;
            return Ok(dataset);
        }
    }

    if value.is_array() {
        let traces: Vec<TraceRecord> = serde_json::from_value(value)
            .map_err(|e| FitterError::ParseError(format!("Traces array parse error: {}", e)))?;

        return Ok(TraceDataset {
            traces,
            metadata: TraceMetadata::default(),
        });
    }

    Err(FitterError::ParseError(
        "JSON must be either a dataset object or array of traces".to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_json_str_array() {
        let json = r#"[
            {
                "request_id": "req-1",
                "timestamp": "2024-01-15T10:30:00Z",
                "model": "gpt-4",
                "ttft_ms": 420.5,
                "total_latency_ms": 3200.0,
                "itl_samples_ms": [28.1, 32.4, 25.6],
                "input_tokens": 150,
                "output_tokens": 245,
                "status_code": 200,
                "stream": true
            }
        ]"#;

        let dataset = parse_json_str(json).unwrap();
        assert_eq!(dataset.traces.len(), 1);
        assert_eq!(dataset.traces[0].model, "gpt-4");
        assert_eq!(dataset.traces[0].ttft_ms, Some(420.5));
    }

    #[test]
    fn test_parse_json_str_dataset() {
        let json = r#"{
            "traces": [
                {
                    "timestamp": "2024-01-15T10:30:00Z",
                    "model": "claude-3",
                    "ttft_ms": 300.0,
                    "status_code": 200
                }
            ],
            "metadata": {
                "source": "test",
                "total_requests": 100
            }
        }"#;

        let dataset = parse_json_str(json).unwrap();
        assert_eq!(dataset.traces.len(), 1);
        assert_eq!(dataset.metadata.source, "test");
        assert_eq!(dataset.metadata.total_requests, 100);
    }
}
