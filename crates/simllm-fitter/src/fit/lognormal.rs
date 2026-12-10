//! Lognormal distribution fitting
//!
//! Fits lognormal distribution parameters (p50, p95) from samples
//! using Maximum Likelihood Estimation.
//!
//! The lognormal distribution is ideal for latency data because:
//! - It only produces positive values
//! - It's right-skewed (long tail of slow requests)
//! - It's well-characterized by percentiles

use super::{FitResult, FitterError};

/// Fitted lognormal parameters
#[derive(Debug, Clone)]
pub struct LognormalParams {
    /// 50th percentile (median)
    pub p50: f64,
    /// 95th percentile
    pub p95: f64,
    /// Underlying mu parameter (mean of log values)
    pub mu: f64,
    /// Underlying sigma parameter (std dev of log values)
    pub sigma: f64,
}

/// Fit lognormal distribution from samples, returning (p50, p95)
///
/// Uses Maximum Likelihood Estimation:
/// - mu = mean(ln(x))
/// - sigma = std(ln(x))
/// - p50 = exp(mu)
/// - p95 = exp(mu + 1.645 * sigma)
pub fn fit_lognormal(
    samples: &[f64],
    min_samples: usize,
) -> Result<FitResult<LognormalParams>, FitterError> {
    // Filter to positive values only
    let positive_samples: Vec<f64> = samples.iter().filter(|&&x| x > 0.0).copied().collect();

    if positive_samples.len() < min_samples {
        return Err(FitterError::InsufficientSamples(
            positive_samples.len(),
            min_samples,
        ));
    }

    // Take log of samples
    let log_samples: Vec<f64> = positive_samples.iter().map(|&x| x.ln()).collect();

    let n = log_samples.len() as f64;

    // MLE for mu (mean of log values)
    let mu = log_samples.iter().sum::<f64>() / n;

    // MLE for sigma (std dev of log values)
    let variance = log_samples.iter().map(|x| (x - mu).powi(2)).sum::<f64>() / n;
    let sigma = variance.sqrt();

    if sigma <= 0.0 {
        return Err(FitterError::InvalidParameters(
            "Computed sigma is zero or negative".to_string(),
        ));
    }

    // Convert to p50 and p95
    // For lognormal: p50 = exp(mu), p95 = exp(mu + 1.645 * sigma)
    let p50 = mu.exp();
    let p95 = (mu + 1.645 * sigma).exp();

    // Validate p95 > p50
    if p95 <= p50 {
        return Err(FitterError::InvalidParameters(format!(
            "Invalid fit: p95 ({}) <= p50 ({})",
            p95, p50
        )));
    }

    // Compute fit quality using Kolmogorov-Smirnov statistic
    let fit_quality = compute_ks_statistic(&positive_samples, mu, sigma);

    Ok(FitResult {
        params: LognormalParams {
            p50,
            p95,
            mu,
            sigma,
        },
        n_samples: positive_samples.len(),
        fit_quality,
    })
}

/// Compute Kolmogorov-Smirnov statistic for lognormal fit
fn compute_ks_statistic(samples: &[f64], mu: f64, sigma: f64) -> f64 {
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let n = sorted.len() as f64;
    let mut max_diff = 0.0f64;

    for (i, &x) in sorted.iter().enumerate() {
        // Empirical CDF
        let ecdf = (i + 1) as f64 / n;

        // Theoretical CDF for lognormal
        let z = (x.ln() - mu) / sigma;
        let tcdf = normal_cdf(z);

        max_diff = max_diff.max((ecdf - tcdf).abs());
    }

    max_diff
}

/// Standard normal CDF approximation
fn normal_cdf(x: f64) -> f64 {
    // Approximation using error function
    0.5 * (1.0 + erf(x / std::f64::consts::SQRT_2))
}

/// Error function approximation (Abramowitz and Stegun)
fn erf(x: f64) -> f64 {
    let a1 = 0.254829592;
    let a2 = -0.284496736;
    let a3 = 1.421413741;
    let a4 = -1.453152027;
    let a5 = 1.061405429;
    let p = 0.3275911;

    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let x = x.abs();

    let t = 1.0 / (1.0 + p * x);
    let y = 1.0 - (((((a5 * t + a4) * t) + a3) * t + a2) * t + a1) * t * (-x * x).exp();

    sign * y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fit_lognormal_basic() {
        // Generate samples from known lognormal (mu=6, sigma=0.5)
        // p50 = exp(6) = 403, p95 = exp(6 + 1.645*0.5) = 913
        let samples = vec![
            300.0, 350.0, 400.0, 450.0, 380.0, 420.0, 500.0, 600.0, 320.0, 410.0, 390.0, 440.0,
            360.0, 480.0, 550.0, 700.0, 310.0, 370.0, 430.0, 460.0, 340.0, 520.0, 580.0, 650.0,
            290.0, 400.0, 450.0, 470.0, 350.0, 530.0,
        ];

        let result = fit_lognormal(&samples, 10).unwrap();

        // Check that p50 and p95 are reasonable
        assert!(result.params.p50 > 0.0);
        assert!(result.params.p95 > result.params.p50);
        assert_eq!(result.n_samples, 30);
    }

    #[test]
    fn test_fit_lognormal_insufficient_samples() {
        let samples = vec![100.0, 200.0, 300.0];
        let result = fit_lognormal(&samples, 10);
        assert!(matches!(
            result,
            Err(FitterError::InsufficientSamples(3, 10))
        ));
    }
}
