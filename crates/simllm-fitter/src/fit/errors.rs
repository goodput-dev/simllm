//! Error rate fitting from traces

use crate::trace::TraceRecord;
use simllm_core::config::{ErrorWithDrift, ErrorsConfig, HttpErrorsConfig};

/// Fitted error rates
#[derive(Debug, Clone)]
pub struct ErrorRates {
    /// Rate limit (429) error rate
    pub rate_limit_rate: f64,
    /// Server error (5xx) error rate
    pub server_error_rate: f64,
    /// Total error rate
    pub total_error_rate: f64,
}

/// Fit error rates from trace records
pub fn fit_error_rates(traces: &[TraceRecord]) -> ErrorRates {
    if traces.is_empty() {
        return ErrorRates {
            rate_limit_rate: 0.0,
            server_error_rate: 0.0,
            total_error_rate: 0.0,
        };
    }

    let total = traces.len() as f64;

    let rate_limit_count = traces.iter().filter(|t| t.status_code == Some(429)).count() as f64;

    let server_error_count = traces
        .iter()
        .filter(|t| matches!(t.status_code, Some(code) if (500..600).contains(&code)))
        .count() as f64;

    let total_error_count = traces.iter().filter(|t| !t.is_success()).count() as f64;

    ErrorRates {
        rate_limit_rate: rate_limit_count / total,
        server_error_rate: server_error_count / total,
        total_error_rate: total_error_count / total,
    }
}

impl ErrorRates {
    /// Convert to SimLLM ErrorsConfig
    pub fn to_errors_config(&self) -> Option<ErrorsConfig> {
        // Only create config if there are actual errors
        if self.rate_limit_rate <= 0.0 && self.server_error_rate <= 0.0 {
            return None;
        }

        Some(ErrorsConfig {
            http: HttpErrorsConfig {
                rate_limit: if self.rate_limit_rate > 0.0 {
                    Some(ErrorWithDrift {
                        base_prob: self.rate_limit_rate,
                        drift: None,
                    })
                } else {
                    None
                },
                server_error: if self.server_error_rate > 0.0 {
                    Some(ErrorWithDrift {
                        base_prob: self.server_error_rate,
                        drift: None,
                    })
                } else {
                    None
                },
                ..Default::default()
            },
            timeout: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn make_trace(status_code: u16) -> TraceRecord {
        TraceRecord {
            request_id: "test".to_string(),
            timestamp: Utc::now(),
            model: "test-model".to_string(),
            ttft_ms: Some(100.0),
            total_latency_ms: Some(500.0),
            itl_samples_ms: vec![],
            input_tokens: Some(100),
            output_tokens: Some(50),
            status_code: Some(status_code),
            error: if status_code != 200 {
                Some("error".to_string())
            } else {
                None
            },
            stream: false,
        }
    }

    #[test]
    fn test_fit_error_rates() {
        let traces = vec![
            make_trace(200),
            make_trace(200),
            make_trace(200),
            make_trace(200),
            make_trace(200),
            make_trace(200),
            make_trace(200),
            make_trace(429), // rate limit
            make_trace(500), // server error
            make_trace(200),
        ];

        let rates = fit_error_rates(&traces);

        assert!((rates.rate_limit_rate - 0.1).abs() < 0.01);
        assert!((rates.server_error_rate - 0.1).abs() < 0.01);
        assert!((rates.total_error_rate - 0.2).abs() < 0.01);
    }

    #[test]
    fn test_fit_error_rates_empty() {
        let rates = fit_error_rates(&[]);
        assert_eq!(rates.rate_limit_rate, 0.0);
        assert_eq!(rates.server_error_rate, 0.0);
        assert_eq!(rates.total_error_rate, 0.0);
    }
}
