use rand::{Rng, RngExt}; // rand 0.10: Rng = core trait (bounds), RngExt = .random()
use rand_distr::{Beta, Gamma, LogNormal, Normal};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::ConfigError;

#[derive(Debug, Error)]
pub enum DistributionError {
    #[error("Invalid distribution parameters: {0}")]
    InvalidParameters(String),
    #[error("Sampling failed: {0}")]
    SamplingFailed(String),
}

/// Distribution specification from YAML configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "dist", rename_all = "snake_case")]
pub enum Distribution {
    /// Log-normal distribution specified by p50 and p95 percentiles
    Lognormal { p50: f64, p95: f64 },
    /// Gamma distribution with shape and scale parameters
    Gamma { shape: f64, scale: f64 },
    /// Normal distribution clipped to positive values
    NormalPos { mean: f64, jitter_pct: f64 },
    /// Negative binomial distribution (for over-dispersed counts)
    Negbin { mean: f64, dispersion: f64 },
    /// Beta distribution (for bounded [0,1] values)
    Beta { alpha: f64, beta: f64 },
}

impl Distribution {
    /// Validate distribution parameters
    pub fn validate(&self) -> Result<(), ConfigError> {
        match self {
            Distribution::Lognormal { p50, p95 } => {
                if *p50 <= 0.0 || *p95 <= 0.0 {
                    return Err(ConfigError::ValidationError(
                        "Lognormal p50 and p95 must be positive".to_string(),
                    ));
                }
                if *p95 <= *p50 {
                    return Err(ConfigError::ValidationError(
                        "Lognormal p95 must be greater than p50".to_string(),
                    ));
                }
            }
            Distribution::Gamma { shape, scale } => {
                if *shape <= 0.0 || *scale <= 0.0 {
                    return Err(ConfigError::ValidationError(
                        "Gamma shape and scale must be positive".to_string(),
                    ));
                }
            }
            Distribution::NormalPos { mean, jitter_pct } => {
                if *mean < 0.0 {
                    return Err(ConfigError::ValidationError(
                        "NormalPos mean must be non-negative".to_string(),
                    ));
                }
                if *jitter_pct < 0.0 || *jitter_pct > 100.0 {
                    return Err(ConfigError::ValidationError(
                        "NormalPos jitter_pct must be between 0 and 100".to_string(),
                    ));
                }
            }
            Distribution::Negbin { mean, dispersion } => {
                if *mean <= 0.0 {
                    return Err(ConfigError::ValidationError(
                        "Negbin mean must be positive".to_string(),
                    ));
                }
                if *dispersion <= 0.0 {
                    return Err(ConfigError::ValidationError(
                        "Negbin dispersion must be positive".to_string(),
                    ));
                }
            }
            Distribution::Beta { alpha, beta } => {
                if *alpha <= 0.0 || *beta <= 0.0 {
                    return Err(ConfigError::ValidationError(
                        "Beta alpha and beta must be positive".to_string(),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Sample a value from this distribution
    pub fn sample<R: Rng>(&self, rng: &mut R) -> f64 {
        use rand_distr::Distribution as RandDistribution;

        match self {
            Distribution::Lognormal { p50, p95 } => {
                // Convert p50/p95 to mu/sigma for log-normal
                let mu = p50.ln();
                let sigma = (p95.ln() - p50.ln()) / 1.645;
                let dist = LogNormal::new(mu, sigma).unwrap();
                dist.sample(rng)
            }
            Distribution::Gamma { shape, scale } => {
                let dist = Gamma::new(*shape, *scale).unwrap();
                dist.sample(rng)
            }
            Distribution::NormalPos { mean, jitter_pct } => {
                let std_dev = mean * jitter_pct / 100.0;
                if std_dev <= 0.0 {
                    return *mean;
                }
                let dist = Normal::new(*mean, std_dev).unwrap();
                dist.sample(rng).max(0.0) // Clip to positive
            }
            Distribution::Negbin { mean, dispersion } => {
                // Negative binomial as gamma-Poisson mixture
                let r = mean / dispersion;
                let theta = *dispersion;
                let gamma_dist = Gamma::new(r, theta).unwrap();
                let lambda: f64 = gamma_dist.sample(rng);

                // Sample from Poisson with rate lambda
                if lambda > 20.0 {
                    let normal = Normal::new(lambda, lambda.sqrt()).unwrap();
                    normal.sample(rng).max(0.0).round()
                } else {
                    // Direct Poisson sampling for small lambda
                    let l = (-lambda).exp();
                    let mut k = 0;
                    let mut p = 1.0;
                    loop {
                        k += 1;
                        p *= rng.random::<f64>();
                        if p <= l {
                            break;
                        }
                    }
                    (k - 1) as f64
                }
            }
            Distribution::Beta { alpha, beta } => {
                let dist = Beta::new(*alpha, *beta).unwrap();
                dist.sample(rng)
            }
        }
    }

    /// Sample and return as an integer (useful for token counts)
    pub fn sample_u32<R: Rng>(&self, rng: &mut R) -> u32 {
        self.sample(rng).round().max(0.0) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    #[test]
    fn test_lognormal_sampling() {
        let dist = Distribution::Lognormal {
            p50: 420.0,
            p95: 2400.0,
        };
        let mut rng = ChaCha8Rng::seed_from_u64(42);

        let samples: Vec<f64> = (0..1000).map(|_| dist.sample(&mut rng)).collect();

        // Check samples are positive
        assert!(samples.iter().all(|&x| x > 0.0));

        // Check rough distribution (median should be near p50)
        let mut sorted = samples.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let median = sorted[500];
        assert!(median > 300.0 && median < 600.0);
    }

    #[test]
    fn test_normal_pos_clipping() {
        let dist = Distribution::NormalPos {
            mean: 10.0,
            jitter_pct: 50.0,
        };
        let mut rng = ChaCha8Rng::seed_from_u64(42);

        let samples: Vec<f64> = (0..1000).map(|_| dist.sample(&mut rng)).collect();

        // All samples should be non-negative
        assert!(samples.iter().all(|&x| x >= 0.0));
    }

    #[test]
    fn test_beta_bounded() {
        let dist = Distribution::Beta {
            alpha: 2.0,
            beta: 8.0,
        };
        let mut rng = ChaCha8Rng::seed_from_u64(42);

        let samples: Vec<f64> = (0..1000).map(|_| dist.sample(&mut rng)).collect();

        // All samples should be in [0, 1]
        assert!(samples.iter().all(|&x| (0.0..=1.0).contains(&x)));
    }

    #[test]
    fn test_distribution_validation() {
        assert!(Distribution::Lognormal {
            p50: 100.0,
            p95: 200.0
        }
        .validate()
        .is_ok());
        assert!(Distribution::Lognormal {
            p50: -1.0,
            p95: 200.0
        }
        .validate()
        .is_err());
        assert!(Distribution::Lognormal {
            p50: 200.0,
            p95: 100.0
        }
        .validate()
        .is_err());

        assert!(Distribution::Beta {
            alpha: 2.0,
            beta: 5.0
        }
        .validate()
        .is_ok());
        assert!(Distribution::Beta {
            alpha: -1.0,
            beta: 5.0
        }
        .validate()
        .is_err());
    }
}
