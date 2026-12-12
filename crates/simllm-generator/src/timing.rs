use rand::{Rng, RngExt};
use simllm_core::config::{
    interpolate_drift, interpolate_drift_prob, DriftConfig, DriftSignal, ProviderProfile,
};

/// Timing calculator for TTFT and ITL with load-aware drift
pub struct TimingCalculator<'a> {
    profile: &'a ProviderProfile,
    current_load: f64,
    queue_depth: f64,
}

impl<'a> TimingCalculator<'a> {
    /// Drift input is `current_load` (requests per second) for every signal.
    pub fn new(profile: &'a ProviderProfile, current_load: f64) -> Self {
        Self {
            profile,
            current_load,
            queue_depth: current_load,
        }
    }

    /// Drift reads requests per second for `signal: rps` and in-flight
    /// requests for `signal: queue_depth`.
    pub fn with_signals(profile: &'a ProviderProfile, rps: f64, queue_depth: f64) -> Self {
        Self {
            profile,
            current_load: rps,
            queue_depth,
        }
    }

    /// Sample time to first token (TTFT) in milliseconds
    pub fn sample_ttft<R: Rng>(&self, rng: &mut R) -> f64 {
        let base = self.profile.latency.ttft_ms.dist.sample(rng);
        let drift = self.calculate_latency_drift(&self.profile.latency.ttft_ms.drift);
        (base + drift).max(0.0)
    }

    /// Sample inter-token latency (ITL) in milliseconds
    pub fn sample_itl<R: Rng>(&self, rng: &mut R) -> f64 {
        let base = self.profile.latency.itl_ms.dist.sample(rng);
        let drift = self.calculate_latency_drift(&self.profile.latency.itl_ms.drift);
        (base + drift).max(0.0)
    }

    /// Calculate latency drift based on current load
    fn calculate_latency_drift(&self, drift_config: &Option<DriftConfig>) -> f64 {
        match drift_config {
            Some(config) => {
                let x = match config.signal {
                    DriftSignal::Rps => self.current_load,
                    DriftSignal::QueueDepth => self.queue_depth,
                };
                interpolate_drift(&config.points, x)
            }
            None => 0.0,
        }
    }

    /// Check if we should inject a rate limit error
    pub fn should_rate_limit<R: Rng>(&self, rng: &mut R) -> bool {
        if let Some(errors) = &self.profile.errors {
            if let Some(rate_limit) = &errors.http.rate_limit {
                let base_prob = rate_limit.base_prob;
                let drift_prob = rate_limit
                    .drift
                    .as_ref()
                    .map(|d| interpolate_drift_prob(&d.points, self.current_load))
                    .unwrap_or(0.0);
                let total_prob = base_prob + drift_prob;
                return rng.random::<f64>() < total_prob;
            }
        }
        false
    }

    /// Check if we should inject a server error
    pub fn should_server_error<R: Rng>(&self, rng: &mut R) -> bool {
        if let Some(errors) = &self.profile.errors {
            if let Some(server_error) = &errors.http.server_error {
                return rng.random::<f64>() < server_error.base_prob;
            }
        }
        false
    }

    /// Check if we should timeout
    pub fn should_timeout<R: Rng>(&self, rng: &mut R, ttft_ms: f64) -> bool {
        if let Some(errors) = &self.profile.errors {
            if let Some(timeout) = &errors.timeout {
                // Check conditional if present
                if let Some(condition) = &timeout.when {
                    // Simple parsing for "ttft_ms > N"
                    if condition.starts_with("ttft_ms >") {
                        if let Some(threshold_str) = condition.strip_prefix("ttft_ms >") {
                            if let Ok(threshold) = threshold_str.trim().parse::<f64>() {
                                if ttft_ms <= threshold {
                                    return false;
                                }
                            }
                        }
                    }
                }
                return rng.random::<f64>() < timeout.base_prob;
            }
        }
        false
    }

    /// Check if we should refuse the request
    pub fn should_refuse<R: Rng>(&self, rng: &mut R, refusal_bias: Option<f64>) -> bool {
        if let Some(quality) = &self.profile.quality {
            if let Some(refusal) = &quality.refusal {
                let prob = refusal.base_prob * refusal_bias.unwrap_or(1.0);
                return rng.random::<f64>() < prob;
            }
        }
        false
    }

    /// Check if we should return invalid JSON for structured output
    pub fn should_invalid_json<R: Rng>(&self, rng: &mut R) -> bool {
        if let Some(quality) = &self.profile.quality {
            if let Some(invalid) = &quality.structured_output_invalid_json {
                return rng.random::<f64>() < invalid.base_prob;
            }
        }
        false
    }

    /// Check if stream should abort and at what point
    pub fn should_abort_stream<R: Rng>(&self, rng: &mut R, total_tokens: u32) -> Option<u32> {
        if let Some(streaming) = &self.profile.streaming {
            if let Some(abort) = &streaming.abort_midstream {
                if rng.random::<f64>() < abort.probability {
                    // Determine cutoff point
                    let cutoff_ratio = abort
                        .cutoff_dist
                        .as_ref()
                        .map(|d| d.sample(rng))
                        .unwrap_or_else(|| rng.random::<f64>());
                    let abort_at = ((total_tokens as f64) * cutoff_ratio) as u32;
                    return Some(abort_at.max(1));
                }
            }
        }
        None
    }

    /// Select a quality degradation mode if applicable
    pub fn select_degrade_mode<R: Rng>(&self, rng: &mut R) -> Option<String> {
        if let Some(quality) = &self.profile.quality {
            if let Some(modes) = &quality.degrade_modes {
                let r: f64 = rng.random();
                let mut cumulative = 0.0;
                for mode in modes {
                    cumulative += mode.prob;
                    if r < cumulative {
                        return Some(mode.name.clone());
                    }
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand_chacha::ChaCha8Rng;
    use simllm_core::config::*;
    use simllm_core::distribution::Distribution;

    fn create_test_profile() -> ProviderProfile {
        ProviderProfile {
            name: "test".to_string(),
            protocol: "openai".to_string(),
            model_family: None,
            latency: LatencyConfig {
                ttft_ms: DistributionWithDrift {
                    dist: Distribution::Lognormal {
                        p50: 100.0,
                        p95: 500.0,
                    },
                    drift: Some(DriftConfig {
                        signal: DriftSignal::Rps,
                        points: vec![
                            DriftPoint {
                                at: 0.0,
                                add_ms: Some(0.0),
                                prob_add: None,
                            },
                            DriftPoint {
                                at: 100.0,
                                add_ms: Some(500.0),
                                prob_add: None,
                            },
                        ],
                    }),
                },
                itl_ms: DistributionWithDrift {
                    dist: Distribution::NormalPos {
                        mean: 20.0,
                        jitter_pct: 30.0,
                    },
                    drift: None,
                },
            },
            tokens: TokensConfig {
                input_overhead_tokens: 10,
                output_len_tokens: Distribution::Negbin {
                    mean: 100.0,
                    dispersion: 0.5,
                },
            },
            streaming: Some(StreamingConfig {
                abort_midstream: Some(AbortConfig {
                    probability: 0.1,
                    cutoff_dist: Some(Distribution::Beta {
                        alpha: 2.0,
                        beta: 8.0,
                    }),
                }),
            }),
            errors: Some(ErrorsConfig {
                http: HttpErrorsConfig {
                    rate_limit: Some(ErrorWithDrift {
                        base_prob: 0.01,
                        drift: None,
                    }),
                    server_error: Some(ErrorWithDrift {
                        base_prob: 0.001,
                        drift: None,
                    }),
                    ..Default::default()
                },
                timeout: None,
            }),
            quality: Some(QualityConfig {
                refusal: Some(ProbabilityConfig { base_prob: 0.01 }),
                structured_output_invalid_json: None,
                degrade_modes: None,
            }),
            pricing: Some(PricingConfig {
                input_per_1k: 0.01,
                output_per_1k: 0.03,
            }),
            aliases: Vec::new(),
            context_window: None,
            embedding_dimensions: None,
            caching: None,
            rate_limits: None,
            reasoning: None,
        }
    }

    #[test]
    fn test_ttft_sampling_with_drift() {
        let profile = create_test_profile();
        let mut rng = ChaCha8Rng::seed_from_u64(42);

        // Low load - no drift
        let calc_low = TimingCalculator::new(&profile, 0.0);
        let ttft_low: Vec<f64> = (0..100).map(|_| calc_low.sample_ttft(&mut rng)).collect();

        // High load - should add drift
        let calc_high = TimingCalculator::new(&profile, 100.0);
        let ttft_high: Vec<f64> = (0..100).map(|_| calc_high.sample_ttft(&mut rng)).collect();

        let avg_low: f64 = ttft_low.iter().sum::<f64>() / 100.0;
        let avg_high: f64 = ttft_high.iter().sum::<f64>() / 100.0;

        // High load should have higher average due to drift
        assert!(avg_high > avg_low);
    }
}
