//! Positive-clipped normal distribution fitting
//!
//! Fits NormalPos parameters (mean, jitter_pct) from samples.
//! Used when data is approximately normal but clipped at zero.

use super::{FitResult, FitterError};

/// Fitted NormalPos parameters
#[derive(Debug, Clone)]
pub struct NormalPosParams {
    /// Mean of the distribution
    pub mean: f64,
    /// Jitter as percentage of mean (std_dev / mean * 100)
    pub jitter_pct: f64,
}

/// Fit positive-clipped normal distribution, returning (mean, jitter_pct)
///
/// Simply computes mean and coefficient of variation from samples.
pub fn fit_normal_pos(
    samples: &[f64],
    min_samples: usize,
) -> Result<FitResult<NormalPosParams>, FitterError> {
    // Filter to positive values only
    let positive_samples: Vec<f64> = samples.iter().filter(|&&x| x > 0.0).copied().collect();

    if positive_samples.len() < min_samples {
        return Err(FitterError::InsufficientSamples(
            positive_samples.len(),
            min_samples,
        ));
    }

    let n = positive_samples.len() as f64;

    // Compute mean
    let mean = positive_samples.iter().sum::<f64>() / n;

    if mean <= 0.0 {
        return Err(FitterError::InvalidParameters(
            "Mean is zero or negative".to_string(),
        ));
    }

    // Compute standard deviation
    let variance = positive_samples
        .iter()
        .map(|x| (x - mean).powi(2))
        .sum::<f64>()
        / n;
    let std_dev = variance.sqrt();

    // Jitter percentage = (std_dev / mean) * 100
    let jitter_pct = (std_dev / mean) * 100.0;

    // Clamp jitter_pct to valid range [0, 100]
    let jitter_pct = jitter_pct.clamp(0.0, 100.0);

    // Fit quality: how well does normal assumption hold?
    // Use skewness as indicator (normal should have skewness ~0)
    let fit_quality = compute_fit_quality(&positive_samples, mean, std_dev);

    Ok(FitResult {
        params: NormalPosParams { mean, jitter_pct },
        n_samples: positive_samples.len(),
        fit_quality,
    })
}

/// Compute fit quality based on skewness
fn compute_fit_quality(samples: &[f64], mean: f64, std_dev: f64) -> f64 {
    if std_dev <= 0.0 {
        return 0.0;
    }

    let n = samples.len() as f64;

    // Compute skewness
    let skewness = samples
        .iter()
        .map(|x| ((x - mean) / std_dev).powi(3))
        .sum::<f64>()
        / n;

    // Normal distribution has skewness = 0
    // Return absolute skewness as fit quality (lower is better)
    skewness.abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fit_normal_pos_basic() {
        // Samples roughly from normal(mean=50, std=10) => jitter = 20%
        let samples = vec![
            45.0, 48.0, 50.0, 52.0, 55.0, 42.0, 47.0, 51.0, 53.0, 58.0, 44.0, 49.0, 50.0, 54.0,
            56.0, 43.0, 46.0, 52.0, 55.0, 57.0, 41.0, 48.0, 51.0, 53.0, 59.0, 45.0, 47.0, 50.0,
            54.0, 60.0,
        ];

        let result = fit_normal_pos(&samples, 10).unwrap();

        assert!(result.params.mean > 0.0);
        assert!(result.params.jitter_pct >= 0.0);
        assert!(result.params.jitter_pct <= 100.0);
        assert_eq!(result.n_samples, 30);

        // Mean should be close to 50
        assert!(result.params.mean > 45.0 && result.params.mean < 55.0);
    }

    #[test]
    fn test_fit_normal_pos_insufficient_samples() {
        let samples = vec![10.0, 20.0, 30.0];
        let result = fit_normal_pos(&samples, 10);
        assert!(matches!(
            result,
            Err(FitterError::InsufficientSamples(3, 10))
        ));
    }
}
