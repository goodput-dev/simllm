//! Statistical fitting algorithms for distribution parameters

mod errors;
mod gamma;
mod lognormal;
mod negbin;
mod normal;

pub use errors::fit_error_rates;
pub use gamma::fit_gamma;
pub use lognormal::fit_lognormal;
pub use negbin::fit_negbin;
pub use normal::fit_normal_pos;

use thiserror::Error;

/// Configuration for the fitting process
#[derive(Debug, Clone)]
pub struct FitterConfig {
    /// Minimum number of samples required for fitting
    pub min_samples: usize,

    /// Distribution selection mode
    pub distribution_selection: DistributionSelectionMode,

    /// Confidence level for parameter estimates (e.g., 0.95)
    pub confidence_level: f64,
}

impl Default for FitterConfig {
    fn default() -> Self {
        Self {
            min_samples: 30,
            distribution_selection: DistributionSelectionMode::Auto,
            confidence_level: 0.95,
        }
    }
}

/// How to select the best distribution type
#[derive(Debug, Clone, Default)]
pub enum DistributionSelectionMode {
    /// Automatically select based on goodness-of-fit
    #[default]
    Auto,
    /// Prefer lognormal for latency distributions
    PreferLognormal,
    /// Prefer gamma for latency distributions
    PreferGamma,
}

/// Errors that can occur during fitting
#[derive(Debug, Error)]
pub enum FitterError {
    #[error("Insufficient samples: got {0}, need at least {1}")]
    InsufficientSamples(usize, usize),

    #[error("No valid samples in data")]
    NoValidSamples,

    #[error("Invalid distribution parameters: {0}")]
    InvalidParameters(String),

    #[error("Fitting failed: {0}")]
    FittingFailed(String),

    #[error("Parse error: {0}")]
    ParseError(String),

    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),
}

/// Result of fitting a distribution
#[derive(Debug, Clone)]
pub struct FitResult<T> {
    /// The fitted parameters
    pub params: T,

    /// Number of samples used
    pub n_samples: usize,

    /// Goodness of fit metric (lower is better)
    pub fit_quality: f64,
}

/// Basic statistics for a sample
#[derive(Debug, Clone)]
pub struct SampleStats {
    pub mean: f64,
    pub variance: f64,
    pub std_dev: f64,
    pub min: f64,
    pub max: f64,
    pub median: f64,
    pub p95: f64,
    pub skewness: f64,
}

impl SampleStats {
    /// Compute statistics from samples
    pub fn from_samples(samples: &[f64]) -> Option<Self> {
        if samples.is_empty() {
            return None;
        }

        let n = samples.len() as f64;
        let mean = samples.iter().sum::<f64>() / n;
        let variance = samples.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
        let std_dev = variance.sqrt();

        let mut sorted = samples.to_vec();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());

        let min = sorted[0];
        let max = sorted[sorted.len() - 1];
        let median = percentile(&sorted, 0.50);
        let p95 = percentile(&sorted, 0.95);

        // Compute skewness
        let skewness = if std_dev > 0.0 {
            let m3 = samples
                .iter()
                .map(|x| ((x - mean) / std_dev).powi(3))
                .sum::<f64>()
                / n;
            m3
        } else {
            0.0
        };

        Some(Self {
            mean,
            variance,
            std_dev,
            min,
            max,
            median,
            p95,
            skewness,
        })
    }
}

/// Compute percentile from sorted samples
pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = (p * (sorted.len() - 1) as f64).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}
