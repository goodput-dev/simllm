use serde::{Deserialize, Serialize};

use super::ConfigError;
use crate::distribution::Distribution;

/// Complete provider profile configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProviderProfile {
    pub name: String,
    pub protocol: String,
    #[serde(default)]
    pub model_family: Option<String>,
    pub latency: LatencyConfig,
    pub tokens: TokensConfig,
    #[serde(default)]
    pub streaming: Option<StreamingConfig>,
    #[serde(default)]
    pub errors: Option<ErrorsConfig>,
    #[serde(default)]
    pub quality: Option<QualityConfig>,
    #[serde(default)]
    pub pricing: Option<PricingConfig>,
}

impl ProviderProfile {
    pub fn validate(&self) -> Result<(), ConfigError> {
        self.latency.ttft_ms.dist.validate()?;
        self.latency.itl_ms.dist.validate()?;
        self.tokens.output_len_tokens.validate()?;
        Ok(())
    }
}

/// Latency configuration for TTFT and ITL
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LatencyConfig {
    pub ttft_ms: DistributionWithDrift,
    pub itl_ms: DistributionWithDrift,
}

/// Distribution with optional load-aware drift
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DistributionWithDrift {
    #[serde(flatten)]
    pub dist: Distribution,
    #[serde(default)]
    pub drift: Option<DriftConfig>,
}

/// Drift configuration for load-aware behavior
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DriftConfig {
    pub signal: DriftSignal,
    pub points: Vec<DriftPoint>,
}

/// Signal type for drift calculation
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DriftSignal {
    Rps,
    QueueDepth,
}

/// A single drift point for interpolation
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DriftPoint {
    pub at: f64,
    #[serde(default)]
    pub add_ms: Option<f64>,
    #[serde(default)]
    pub prob_add: Option<f64>,
}

/// Token configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TokensConfig {
    #[serde(default)]
    pub input_overhead_tokens: u32,
    pub output_len_tokens: Distribution,
}

/// Streaming behavior configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct StreamingConfig {
    #[serde(default)]
    pub abort_midstream: Option<AbortConfig>,
}

/// Mid-stream abort configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AbortConfig {
    pub probability: f64,
    #[serde(default)]
    pub cutoff_dist: Option<Distribution>,
}

/// Error injection configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ErrorsConfig {
    #[serde(default)]
    pub http: HttpErrorsConfig,
    #[serde(default)]
    pub timeout: Option<TimeoutConfig>,
}

/// HTTP error configuration
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct HttpErrorsConfig {
    #[serde(rename = "429", default)]
    pub rate_limit: Option<ErrorWithDrift>,
    #[serde(rename = "500", default)]
    pub server_error: Option<ErrorWithDrift>,
}

/// Error probability with optional drift
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ErrorWithDrift {
    pub base_prob: f64,
    #[serde(default)]
    pub drift: Option<DriftConfig>,
}

/// Timeout configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TimeoutConfig {
    pub base_prob: f64,
    #[serde(default)]
    pub when: Option<String>,
}

/// Quality degradation configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct QualityConfig {
    #[serde(default)]
    pub refusal: Option<ProbabilityConfig>,
    #[serde(default)]
    pub structured_output_invalid_json: Option<ProbabilityConfig>,
    #[serde(default)]
    pub degrade_modes: Option<Vec<DegradeMode>>,
}

/// Simple probability configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProbabilityConfig {
    pub base_prob: f64,
}

/// Quality degradation mode
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DegradeMode {
    pub name: String,
    pub prob: f64,
}

/// Pricing configuration for cost accounting
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PricingConfig {
    pub input_per_1k: f64,
    pub output_per_1k: f64,
}

impl PricingConfig {
    /// Calculate cost for given token counts
    pub fn calculate_cost(&self, input_tokens: u32, output_tokens: u32) -> f64 {
        (input_tokens as f64 / 1000.0) * self.input_per_1k
            + (output_tokens as f64 / 1000.0) * self.output_per_1k
    }
}

/// Interpolate drift points to get the adjustment value at a given load level
pub fn interpolate_drift(points: &[DriftPoint], load: f64) -> f64 {
    if points.is_empty() {
        return 0.0;
    }

    // Below first point
    if load <= points[0].at {
        return points[0].add_ms.unwrap_or(0.0);
    }

    // Above last point
    if load >= points.last().unwrap().at {
        return points.last().unwrap().add_ms.unwrap_or(0.0);
    }

    // Linear interpolation between points
    for window in points.windows(2) {
        if load >= window[0].at && load < window[1].at {
            let ratio = (load - window[0].at) / (window[1].at - window[0].at);
            let low = window[0].add_ms.unwrap_or(0.0);
            let high = window[1].add_ms.unwrap_or(0.0);
            return low + (high - low) * ratio;
        }
    }

    0.0
}

/// Interpolate drift points for probability adjustment
pub fn interpolate_drift_prob(points: &[DriftPoint], load: f64) -> f64 {
    if points.is_empty() {
        return 0.0;
    }

    if load <= points[0].at {
        return points[0].prob_add.unwrap_or(0.0);
    }

    if load >= points.last().unwrap().at {
        return points.last().unwrap().prob_add.unwrap_or(0.0);
    }

    for window in points.windows(2) {
        if load >= window[0].at && load < window[1].at {
            let ratio = (load - window[0].at) / (window[1].at - window[0].at);
            let low = window[0].prob_add.unwrap_or(0.0);
            let high = window[1].prob_add.unwrap_or(0.0);
            return low + (high - low) * ratio;
        }
    }

    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_interpolate_drift() {
        let points = vec![
            DriftPoint {
                at: 0.0,
                add_ms: Some(0.0),
                prob_add: None,
            },
            DriftPoint {
                at: 200.0,
                add_ms: Some(1200.0),
                prob_add: None,
            },
        ];

        assert_eq!(interpolate_drift(&points, 0.0), 0.0);
        assert_eq!(interpolate_drift(&points, 100.0), 600.0);
        assert_eq!(interpolate_drift(&points, 200.0), 1200.0);
        assert_eq!(interpolate_drift(&points, 300.0), 1200.0);
    }

    #[test]
    fn test_pricing_calculation() {
        let pricing = PricingConfig {
            input_per_1k: 0.01,
            output_per_1k: 0.03,
        };

        let cost = pricing.calculate_cost(1000, 1000);
        assert!((cost - 0.04).abs() < 0.0001);
    }
}
