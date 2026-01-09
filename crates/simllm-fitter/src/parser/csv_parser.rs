//! CSV trace parser

use std::fs::File;
use std::path::Path;

use chrono::{DateTime, Utc};
use csv::ReaderBuilder;
use serde::Deserialize;

use crate::trace::{TraceDataset, TraceRecord, TraceMetadata};
use crate::fit::FitterError;

/// CSV row format (may have some fields as strings that need parsing)
#[derive(Debug, Deserialize)]
struct CsvRow {
    #[serde(default)]
    request_id: String,

    timestamp: String,

    model: String,

    #[serde(default)]
    ttft_ms: Option<f64>,

    #[serde(default)]
    total_latency_ms: Option<f64>,

    /// ITL samples as JSON array string: "[28.1, 32.4]"
    #[serde(default)]
    itl_samples_ms: Option<String>,

    #[serde(default)]
    input_tokens: Option<u32>,

    #[serde(default)]
    output_tokens: Option<u32>,

    #[serde(default)]
    status_code: Option<u16>,

    #[serde(default)]
    error: Option<String>,

    #[serde(default)]
    stream: Option<bool>,
}

impl CsvRow {
    fn to_trace_record(self) -> Result<TraceRecord, FitterError> {
        // Parse timestamp
        let timestamp: DateTime<Utc> = self.timestamp.parse()
            .map_err(|e| FitterError::ParseError(format!(
                "Invalid timestamp '{}': {}", self.timestamp, e
            )))?;

        // Parse ITL samples from JSON array string
        let itl_samples_ms = if let Some(itl_str) = self.itl_samples_ms {
            let trimmed = itl_str.trim();
            if trimmed.is_empty() || trimmed == "[]" {
                Vec::new()
            } else {
                serde_json::from_str(trimmed)
                    .map_err(|e| FitterError::ParseError(format!(
                        "Invalid itl_samples_ms '{}': {}", itl_str, e
                    )))?
            }
        } else {
            Vec::new()
        };

        Ok(TraceRecord {
            request_id: self.request_id,
            timestamp,
            model: self.model,
            ttft_ms: self.ttft_ms,
            total_latency_ms: self.total_latency_ms,
            itl_samples_ms,
            input_tokens: self.input_tokens,
            output_tokens: self.output_tokens,
            status_code: self.status_code,
            error: self.error,
            stream: self.stream.unwrap_or(false),
        })
    }
}

/// Parse traces from a CSV file
pub fn parse_csv(path: &Path) -> Result<TraceDataset, FitterError> {
    let file = File::open(path)?;
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(file);

    let mut traces = Vec::new();
    let mut errors = Vec::new();

    for (idx, result) in reader.deserialize().enumerate() {
        match result {
            Ok(row) => {
                let row: CsvRow = row;
                match row.to_trace_record() {
                    Ok(trace) => traces.push(trace),
                    Err(e) => errors.push(format!("Row {}: {}", idx + 2, e)),
                }
            }
            Err(e) => {
                errors.push(format!("Row {}: CSV parse error: {}", idx + 2, e));
            }
        }
    }

    // Log errors if any but continue with valid traces
    if !errors.is_empty() {
        tracing::warn!(
            "Skipped {} rows with parse errors: {}",
            errors.len(),
            errors.first().unwrap_or(&"".to_string())
        );
    }

    if traces.is_empty() {
        return Err(FitterError::ParseError(
            "No valid traces found in CSV file".to_string()
        ));
    }

    Ok(TraceDataset {
        traces,
        metadata: TraceMetadata {
            source: path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unknown")
                .to_string(),
            collection_period: None,
            total_requests: 0,
        },
    })
}

/// Parse traces from a CSV string
pub fn parse_csv_str(csv: &str) -> Result<TraceDataset, FitterError> {
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(csv.as_bytes());

    let mut traces = Vec::new();

    for result in reader.deserialize() {
        let row: CsvRow = result
            .map_err(|e| FitterError::ParseError(format!("CSV parse error: {}", e)))?;
        traces.push(row.to_trace_record()?);
    }

    if traces.is_empty() {
        return Err(FitterError::ParseError(
            "No traces found in CSV".to_string()
        ));
    }

    Ok(TraceDataset {
        traces,
        metadata: TraceMetadata::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_csv_str() {
        let csv = r#"request_id,timestamp,model,ttft_ms,total_latency_ms,itl_samples_ms,input_tokens,output_tokens,status_code,stream
req-1,2024-01-15T10:30:00Z,gpt-4,420.5,3200.0,"[28.1,32.4]",150,245,200,true
req-2,2024-01-15T10:30:05Z,gpt-4,510.2,2800.0,"[30.1,28.4]",120,180,200,true"#;

        let dataset = parse_csv_str(csv).unwrap();
        assert_eq!(dataset.traces.len(), 2);
        assert_eq!(dataset.traces[0].model, "gpt-4");
        assert_eq!(dataset.traces[0].ttft_ms, Some(420.5));
        assert_eq!(dataset.traces[0].itl_samples_ms, vec![28.1, 32.4]);
    }

    #[test]
    fn test_parse_csv_str_empty_itl() {
        let csv = r#"request_id,timestamp,model,ttft_ms,status_code
req-1,2024-01-15T10:30:00Z,gpt-4,420.5,200"#;

        let dataset = parse_csv_str(csv).unwrap();
        assert_eq!(dataset.traces.len(), 1);
        assert!(dataset.traces[0].itl_samples_ms.is_empty());
    }
}
