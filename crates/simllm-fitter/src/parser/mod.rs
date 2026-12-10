//! Trace data parsers for JSON and CSV formats

mod csv_parser;
mod json;

pub use csv_parser::{parse_csv, parse_csv_str};
pub use json::{parse_json, parse_json_str};

use crate::fit::FitterError;
use crate::trace::TraceDataset;
use std::path::Path;

/// Parse traces from a file, auto-detecting format by extension
pub fn parse_file(path: &Path) -> Result<TraceDataset, FitterError> {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");

    match extension.to_lowercase().as_str() {
        "json" => parse_json(path),
        "csv" => parse_csv(path),
        _ => Err(FitterError::ParseError(format!(
            "Unknown file extension: {}. Supported: .json, .csv",
            extension
        ))),
    }
}
