//! Profile fitting from trace data
//!
//! Orchestrates the fitting process to generate a complete ProviderProfile
//! from production trace data.

use simllm_core::config::{DistributionWithDrift, LatencyConfig, ProviderProfile, TokensConfig};
use simllm_core::distribution::Distribution;

use crate::fit::{
    fit_error_rates, fit_gamma, fit_lognormal, fit_negbin, fit_normal_pos,
    DistributionSelectionMode, FitterConfig, FitterError, SampleStats,
};
use crate::trace::TraceDataset;

/// Profile fitter that generates ProviderProfile from traces
pub struct ProfileFitter {
    config: FitterConfig,
}

impl ProfileFitter {
    /// Create a new profile fitter with default config
    pub fn new() -> Self {
        Self {
            config: FitterConfig::default(),
        }
    }

    /// Create with custom configuration
    pub fn with_config(config: FitterConfig) -> Self {
        Self { config }
    }

    /// Fit a complete profile from trace data
    pub fn fit_profile(
        &self,
        dataset: &TraceDataset,
        name: &str,
    ) -> Result<ProviderProfile, FitterError> {
        // Get successful traces only
        let successful = dataset.successful_traces();

        if successful.len() < self.config.min_samples {
            return Err(FitterError::InsufficientSamples(
                successful.len(),
                self.config.min_samples,
            ));
        }

        // Fit TTFT distribution
        let ttft_samples = dataset.ttft_samples();
        let ttft_dist = self.fit_latency_distribution(&ttft_samples)?;

        // Fit ITL distribution
        let itl_samples = dataset.itl_samples();
        let itl_dist = if itl_samples.len() >= self.config.min_samples {
            self.fit_latency_distribution(&itl_samples)?
        } else {
            // Fall back to estimated ITL based on TTFT if not enough samples
            self.estimate_itl_from_ttft(&ttft_dist)
        };

        // Fit output token distribution
        let token_samples = dataset.output_token_samples();
        let token_dist = self.fit_token_distribution(&token_samples)?;

        // Fit error rates
        let error_rates = fit_error_rates(&dataset.traces);
        let errors_config = error_rates.to_errors_config();

        // Determine model based on first trace
        let model_name = dataset
            .traces
            .first()
            .map(|t| t.model.clone())
            .unwrap_or_else(|| name.to_string());

        Ok(ProviderProfile {
            name: name.to_string(),
            protocol: "openai".to_string(), // Default to OpenAI protocol
            model_family: Some("chat".to_string()),
            latency: LatencyConfig {
                ttft_ms: DistributionWithDrift {
                    dist: ttft_dist,
                    drift: None,
                },
                itl_ms: DistributionWithDrift {
                    dist: itl_dist,
                    drift: None,
                },
            },
            tokens: TokensConfig {
                input_overhead_tokens: 0,
                output_len_tokens: token_dist,
            },
            streaming: None,
            errors: errors_config,
            quality: None,
            pricing: None,
        })
    }

    /// Fit latency distribution from samples
    fn fit_latency_distribution(&self, samples: &[f64]) -> Result<Distribution, FitterError> {
        if samples.is_empty() {
            return Err(FitterError::NoValidSamples);
        }

        match self.config.distribution_selection {
            DistributionSelectionMode::Auto => {
                // Compute sample statistics to guide selection
                let stats =
                    SampleStats::from_samples(samples).ok_or(FitterError::NoValidSamples)?;

                // Lognormal is generally best for latency
                // Use gamma if skewness is low (more symmetric)
                if stats.skewness > 1.0 {
                    // Highly right-skewed: use lognormal
                    self.fit_as_lognormal(samples)
                } else if stats.skewness > 0.5 {
                    // Moderately skewed: try both and pick better fit
                    let lognormal = self.fit_as_lognormal(samples);
                    let gamma = self.fit_as_gamma(samples);

                    match (lognormal, gamma) {
                        (Ok(ln), Ok(gm)) => {
                            // Compare fit quality
                            // For now, prefer lognormal as it's more commonly used
                            Ok(ln)
                        }
                        (Ok(ln), Err(_)) => Ok(ln),
                        (Err(_), Ok(gm)) => Ok(gm),
                        (Err(e), Err(_)) => Err(e),
                    }
                } else {
                    // Low skewness: try NormalPos
                    self.fit_as_normal_pos(samples)
                        .or_else(|_| self.fit_as_lognormal(samples))
                }
            }
            DistributionSelectionMode::PreferLognormal => self.fit_as_lognormal(samples),
            DistributionSelectionMode::PreferGamma => self.fit_as_gamma(samples),
        }
    }

    fn fit_as_lognormal(&self, samples: &[f64]) -> Result<Distribution, FitterError> {
        let result = fit_lognormal(samples, self.config.min_samples)?;
        Ok(Distribution::Lognormal {
            p50: result.params.p50,
            p95: result.params.p95,
        })
    }

    fn fit_as_gamma(&self, samples: &[f64]) -> Result<Distribution, FitterError> {
        let result = fit_gamma(samples, self.config.min_samples)?;
        Ok(Distribution::Gamma {
            shape: result.params.shape,
            scale: result.params.scale,
        })
    }

    fn fit_as_normal_pos(&self, samples: &[f64]) -> Result<Distribution, FitterError> {
        let result = fit_normal_pos(samples, self.config.min_samples)?;
        Ok(Distribution::NormalPos {
            mean: result.params.mean,
            jitter_pct: result.params.jitter_pct,
        })
    }

    /// Fit token count distribution
    fn fit_token_distribution(&self, samples: &[u32]) -> Result<Distribution, FitterError> {
        if samples.len() < self.config.min_samples {
            // Not enough samples, return reasonable default
            let mean = if samples.is_empty() {
                256.0 // Default
            } else {
                samples.iter().map(|&x| x as f64).sum::<f64>() / samples.len() as f64
            };

            return Ok(Distribution::Negbin {
                mean,
                dispersion: mean * 0.5, // Moderate dispersion
            });
        }

        let result = fit_negbin(samples, self.config.min_samples)?;
        Ok(Distribution::Negbin {
            mean: result.params.mean,
            dispersion: result.params.dispersion,
        })
    }

    /// Estimate ITL from TTFT when not enough ITL samples
    fn estimate_itl_from_ttft(&self, ttft_dist: &Distribution) -> Distribution {
        // ITL is typically much smaller than TTFT
        // Estimate as ~5-10% of TTFT values
        match ttft_dist {
            Distribution::Lognormal { p50, p95 } => {
                Distribution::NormalPos {
                    mean: p50 * 0.07, // ~7% of TTFT p50
                    jitter_pct: 30.0,
                }
            }
            Distribution::Gamma { shape, scale } => {
                let mean = shape * scale;
                Distribution::NormalPos {
                    mean: mean * 0.07,
                    jitter_pct: 30.0,
                }
            }
            Distribution::NormalPos { mean, jitter_pct } => Distribution::NormalPos {
                mean: mean * 0.07,
                jitter_pct: *jitter_pct,
            },
            _ => Distribution::NormalPos {
                mean: 30.0, // Reasonable default ITL
                jitter_pct: 30.0,
            },
        }
    }
}

impl Default for ProfileFitter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::{TraceMetadata, TraceRecord};
    use chrono::Utc;

    fn make_trace(ttft: f64, output_tokens: u32) -> TraceRecord {
        TraceRecord {
            request_id: uuid::Uuid::new_v4().to_string(),
            timestamp: Utc::now(),
            model: "test-model".to_string(),
            ttft_ms: Some(ttft),
            total_latency_ms: Some(ttft * 10.0),
            itl_samples_ms: vec![ttft * 0.05, ttft * 0.06, ttft * 0.04],
            input_tokens: Some(100),
            output_tokens: Some(output_tokens),
            status_code: Some(200),
            error: None,
            stream: true,
        }
    }

    #[test]
    fn test_fit_profile_basic() {
        // Generate synthetic traces
        let traces: Vec<TraceRecord> = (0..100)
            .map(|i| {
                let ttft = 400.0 + (i as f64 % 20.0) * 10.0 + (i as f64 % 7.0) * 50.0;
                let tokens = 200 + (i % 50) as u32;
                make_trace(ttft, tokens)
            })
            .collect();

        let dataset = TraceDataset {
            traces,
            metadata: TraceMetadata::default(),
        };

        // Distribution selection is explicitly PreferLognormal here: the default
        // Auto mode picks a distribution from sample statistics (this synthetic
        // sawtooth fixture is not right-skewed enough for Auto to select
        // lognormal), and this test exercises the lognormal fit path.
        let fitter = ProfileFitter::with_config(FitterConfig {
            distribution_selection: DistributionSelectionMode::PreferLognormal,
            ..Default::default()
        });
        let profile = fitter.fit_profile(&dataset, "fitted-model").unwrap();

        assert_eq!(profile.name, "fitted-model");
        assert_eq!(profile.protocol, "openai");

        // Check that distributions were fitted
        match &profile.latency.ttft_ms.dist {
            Distribution::Lognormal { p50, p95 } => {
                assert!(*p50 > 0.0);
                assert!(*p95 > *p50);
            }
            _ => panic!("Expected lognormal for TTFT"),
        }
    }
}
