use serde::Serialize;
use std::path::Path;

use crate::TelemetryError;

/// Summary statistics artifact
#[derive(Debug, Clone, Serialize)]
pub struct SummaryArtifact {
    pub total_requests: u64,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub error_count: u64,
    pub abort_count: u64,
    pub ttft_p50_ms: f64,
    pub ttft_p95_ms: f64,
    pub ttft_p99_ms: f64,
    pub itl_p50_ms: f64,
    pub itl_p95_ms: f64,
    pub itl_p99_ms: f64,
    pub duration_secs: f64,
    pub avg_rps: f64,
}

/// Cost summary artifact
#[derive(Debug, Clone, Serialize)]
pub struct CostArtifact {
    pub total_cost_usd: f64,
    pub input_cost_usd: f64,
    pub output_cost_usd: f64,
    pub cost_per_request_usd: f64,
    pub retry_amplification_factor: f64,
}

/// Error summary artifact
#[derive(Debug, Clone, Serialize)]
pub struct ErrorsArtifact {
    pub total_errors: u64,
    pub errors_by_code: std::collections::HashMap<u16, u64>,
    pub error_rate: f64,
    pub timeout_count: u64,
    pub refusal_count: u64,
    pub abort_count: u64,
}

/// Export artifacts to JSON files
pub struct ArtifactExporter {
    output_dir: std::path::PathBuf,
}

impl ArtifactExporter {
    pub fn new(output_dir: impl AsRef<Path>) -> Self {
        Self {
            output_dir: output_dir.as_ref().to_path_buf(),
        }
    }

    /// Export summary artifact
    pub fn export_summary(&self, summary: &SummaryArtifact) -> Result<(), TelemetryError> {
        let path = self.output_dir.join("summary.json");
        let content = serde_json::to_string_pretty(summary)
            .map_err(|e| TelemetryError::Io(std::io::Error::new(std::io::ErrorKind::Other, e)))?;
        std::fs::write(path, content)?;
        Ok(())
    }

    /// Export cost artifact
    pub fn export_cost(&self, cost: &CostArtifact) -> Result<(), TelemetryError> {
        let path = self.output_dir.join("cost.json");
        let content = serde_json::to_string_pretty(cost)
            .map_err(|e| TelemetryError::Io(std::io::Error::new(std::io::ErrorKind::Other, e)))?;
        std::fs::write(path, content)?;
        Ok(())
    }

    /// Export errors artifact
    pub fn export_errors(&self, errors: &ErrorsArtifact) -> Result<(), TelemetryError> {
        let path = self.output_dir.join("errors.json");
        let content = serde_json::to_string_pretty(errors)
            .map_err(|e| TelemetryError::Io(std::io::Error::new(std::io::ErrorKind::Other, e)))?;
        std::fs::write(path, content)?;
        Ok(())
    }

    /// Export all artifacts
    pub fn export_all(
        &self,
        summary: &SummaryArtifact,
        cost: &CostArtifact,
        errors: &ErrorsArtifact,
    ) -> Result<(), TelemetryError> {
        std::fs::create_dir_all(&self.output_dir)?;
        self.export_summary(summary)?;
        self.export_cost(cost)?;
        self.export_errors(errors)?;
        Ok(())
    }
}

/// Calculate percentile from sorted values
pub fn percentile(sorted_values: &[f64], p: f64) -> f64 {
    if sorted_values.is_empty() {
        return 0.0;
    }
    let idx = ((sorted_values.len() as f64) * p) as usize;
    sorted_values
        .get(idx.min(sorted_values.len() - 1))
        .copied()
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_percentile() {
        let values: Vec<f64> = (1..=100).map(|x| x as f64).collect();

        assert!((percentile(&values, 0.50) - 50.0).abs() < 2.0);
        assert!((percentile(&values, 0.95) - 95.0).abs() < 2.0);
        assert!((percentile(&values, 0.99) - 99.0).abs() < 2.0);
    }
}
