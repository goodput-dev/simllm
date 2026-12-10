//! Gamma distribution fitting
//!
//! Fits gamma distribution parameters (shape, scale) from samples
//! using Method of Moments estimation.
//!
//! The gamma distribution is useful for:
//! - Inter-token latency (ITL) modeling
//! - Processing time distributions

use super::{FitResult, FitterError};

/// Fitted gamma parameters
#[derive(Debug, Clone)]
pub struct GammaParams {
    /// Shape parameter (k or alpha)
    pub shape: f64,
    /// Scale parameter (theta)
    pub scale: f64,
}

/// Fit gamma distribution from samples, returning (shape, scale)
///
/// Uses Method of Moments:
/// - mean = shape * scale
/// - variance = shape * scale^2
/// - Therefore: scale = variance / mean, shape = mean^2 / variance
pub fn fit_gamma(
    samples: &[f64],
    min_samples: usize,
) -> Result<FitResult<GammaParams>, FitterError> {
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

    // Compute variance
    let variance = positive_samples
        .iter()
        .map(|x| (x - mean).powi(2))
        .sum::<f64>()
        / n;

    if variance <= 0.0 {
        // All samples are the same - degenerate case
        // Return shape=infinity-like (very large), scale=small
        return Ok(FitResult {
            params: GammaParams {
                shape: 1000.0,
                scale: mean / 1000.0,
            },
            n_samples: positive_samples.len(),
            fit_quality: 0.0,
        });
    }

    // Method of moments:
    // scale = variance / mean
    // shape = mean^2 / variance
    let scale = variance / mean;
    let shape = mean.powi(2) / variance;

    if shape <= 0.0 || scale <= 0.0 {
        return Err(FitterError::InvalidParameters(format!(
            "Invalid parameters: shape={}, scale={}",
            shape, scale
        )));
    }

    // Compute fit quality
    let fit_quality = compute_fit_quality(&positive_samples, shape, scale);

    Ok(FitResult {
        params: GammaParams { shape, scale },
        n_samples: positive_samples.len(),
        fit_quality,
    })
}

/// Compute fit quality metric for gamma distribution
fn compute_fit_quality(samples: &[f64], shape: f64, scale: f64) -> f64 {
    // Use coefficient of variation of residuals
    let theoretical_mean = shape * scale;
    let theoretical_var = shape * scale * scale;

    let n = samples.len() as f64;
    let sample_mean = samples.iter().sum::<f64>() / n;
    let sample_var = samples
        .iter()
        .map(|x| (x - sample_mean).powi(2))
        .sum::<f64>()
        / n;

    // Relative error in mean and variance
    let mean_error = ((sample_mean - theoretical_mean) / theoretical_mean).abs();
    let var_error = ((sample_var - theoretical_var) / theoretical_var).abs();

    (mean_error + var_error) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fit_gamma_basic() {
        // Samples roughly from gamma(shape=4, scale=10) => mean=40, var=400
        let samples = vec![
            25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 28.0, 33.0, 38.0, 42.0, 48.0, 52.0, 60.0,
            32.0, 37.0, 43.0, 47.0, 53.0, 58.0, 26.0, 31.0, 36.0, 41.0, 46.0, 51.0, 56.0, 29.0,
            34.0, 39.0,
        ];

        let result = fit_gamma(&samples, 10).unwrap();

        assert!(result.params.shape > 0.0);
        assert!(result.params.scale > 0.0);
        assert_eq!(result.n_samples, 30);
    }

    #[test]
    fn test_fit_gamma_insufficient_samples() {
        let samples = vec![10.0, 20.0, 30.0];
        let result = fit_gamma(&samples, 10);
        assert!(matches!(
            result,
            Err(FitterError::InsufficientSamples(3, 10))
        ));
    }
}
