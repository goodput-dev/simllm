//! Negative binomial distribution fitting
//!
//! Fits negative binomial parameters (mean, dispersion) from count data.
//! Used for over-dispersed count data like token counts.
//!
//! The negative binomial is preferred over Poisson when:
//! - Variance > Mean (over-dispersion)
//! - Count data has a long tail

use super::{FitResult, FitterError};

/// Fitted negative binomial parameters
#[derive(Debug, Clone)]
pub struct NegbinParams {
    /// Mean of the distribution
    pub mean: f64,
    /// Dispersion parameter (higher = more variance)
    pub dispersion: f64,
}

/// Fit negative binomial distribution from samples, returning (mean, dispersion)
///
/// For negative binomial:
/// - variance = mean + mean^2 / r (where r is the shape parameter)
/// - dispersion = mean / r
///
/// Solving: r = mean^2 / (variance - mean)
/// dispersion = mean / r = (variance - mean) / mean
pub fn fit_negbin(
    samples: &[u32],
    min_samples: usize,
) -> Result<FitResult<NegbinParams>, FitterError> {
    if samples.len() < min_samples {
        return Err(FitterError::InsufficientSamples(samples.len(), min_samples));
    }

    // Filter out zeros for fitting (though they're valid in negbin)
    let float_samples: Vec<f64> = samples.iter().map(|&x| x as f64).collect();

    if float_samples.is_empty() {
        return Err(FitterError::NoValidSamples);
    }

    let n = float_samples.len() as f64;

    // Compute mean
    let mean = float_samples.iter().sum::<f64>() / n;

    if mean <= 0.0 {
        return Err(FitterError::InvalidParameters(
            "Mean is zero or negative".to_string(),
        ));
    }

    // Compute variance
    let variance = float_samples
        .iter()
        .map(|x| (x - mean).powi(2))
        .sum::<f64>()
        / n;

    // Check for under-dispersion (variance <= mean)
    // In this case, Poisson would be more appropriate, but we return
    // negbin with dispersion = mean (which approximates Poisson)
    let dispersion = if variance <= mean {
        // Under-dispersed or equi-dispersed: use Poisson-like
        mean
    } else {
        // Over-dispersed: compute dispersion
        // r = mean^2 / (variance - mean)
        // dispersion = mean / r = (variance - mean) / mean
        (variance - mean) / mean
    };

    // Ensure dispersion is positive and reasonable
    let dispersion = dispersion.max(0.01);

    // Compute fit quality
    let fit_quality = compute_fit_quality(&float_samples, mean, dispersion);

    Ok(FitResult {
        params: NegbinParams { mean, dispersion },
        n_samples: samples.len(),
        fit_quality,
    })
}

/// Compute fit quality metric
fn compute_fit_quality(samples: &[f64], mean: f64, dispersion: f64) -> f64 {
    // Theoretical variance for negative binomial
    let r = mean / dispersion;
    let theoretical_var = mean + mean * mean / r;

    let n = samples.len() as f64;
    let sample_mean = samples.iter().sum::<f64>() / n;
    let sample_var = samples
        .iter()
        .map(|x| (x - sample_mean).powi(2))
        .sum::<f64>()
        / n;

    // Relative error
    let mean_error = ((sample_mean - mean) / mean).abs();
    let var_error = if theoretical_var > 0.0 {
        ((sample_var - theoretical_var) / theoretical_var).abs()
    } else {
        0.0
    };

    (mean_error + var_error) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fit_negbin_basic() {
        // Samples with mean ~100 and some over-dispersion
        let samples: Vec<u32> = vec![
            80, 90, 100, 110, 120, 75, 95, 105, 115, 125, 70, 85, 98, 112, 130, 78, 92, 102, 118,
            128, 72, 88, 97, 108, 122, 77, 93, 103, 116, 126,
        ];

        let result = fit_negbin(&samples, 10).unwrap();

        assert!(result.params.mean > 0.0);
        assert!(result.params.dispersion > 0.0);
        assert_eq!(result.n_samples, 30);

        // Mean should be close to ~100
        assert!(result.params.mean > 80.0 && result.params.mean < 120.0);
    }

    #[test]
    fn test_fit_negbin_insufficient_samples() {
        let samples: Vec<u32> = vec![10, 20, 30];
        let result = fit_negbin(&samples, 10);
        assert!(matches!(
            result,
            Err(FitterError::InsufficientSamples(3, 10))
        ));
    }
}
