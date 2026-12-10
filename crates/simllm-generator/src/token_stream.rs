use async_stream::stream;
use futures_util::Stream;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use std::time::Duration;
use tokio::time::sleep;

use simllm_core::config::{BotConfig, ProviderProfile};

use crate::{ContentGenerator, GeneratorError, TimingCalculator};

/// Token chunk emitted during streaming
#[derive(Debug, Clone)]
pub struct TokenChunk {
    pub content: Option<String>,
    pub is_first: bool,
    pub is_final: bool,
    pub finish_reason: Option<String>,
}

/// Generator for streaming token responses
pub struct TokenStreamGenerator {
    rng: ChaCha8Rng,
    profile: ProviderProfile,
    current_load: f64,
    content_generator: ContentGenerator,
}

impl TokenStreamGenerator {
    /// Create a new generator with deterministic seeding
    pub fn new(seed: u64, profile: ProviderProfile, current_load: f64) -> Self {
        Self {
            rng: ChaCha8Rng::seed_from_u64(seed),
            profile,
            current_load,
            content_generator: ContentGenerator::new(),
        }
    }

    /// Generate output token count based on profile
    pub fn sample_output_tokens(&mut self) -> u32 {
        self.profile
            .tokens
            .output_len_tokens
            .sample_u32(&mut self.rng)
    }

    /// Check for pre-flight errors (before any tokens are sent)
    pub fn check_preflight_error(&mut self, bot: Option<&BotConfig>) -> Option<GeneratorError> {
        let timing = TimingCalculator::new(&self.profile, self.current_load);

        // Check rate limit
        if timing.should_rate_limit(&mut self.rng) {
            return Some(GeneratorError::RateLimit);
        }

        // Check server error
        if timing.should_server_error(&mut self.rng) {
            return Some(GeneratorError::ServerError);
        }

        // Check refusal
        let refusal_bias = bot.and_then(|b| b.refusal_bias);
        if timing.should_refuse(&mut self.rng, refusal_bias) {
            return Some(GeneratorError::Refusal);
        }

        None
    }

    /// Generate a complete (non-streaming) response
    pub async fn generate_complete(
        &mut self,
        output_tokens: u32,
        _bot: Option<&BotConfig>,
    ) -> Result<(String, f64, f64), GeneratorError> {
        let timing = TimingCalculator::new(&self.profile, self.current_load);

        // Sample TTFT
        let ttft_ms = timing.sample_ttft(&mut self.rng);

        // Check timeout
        if timing.should_timeout(&mut self.rng, ttft_ms) {
            return Err(GeneratorError::Timeout);
        }

        // Wait for TTFT
        sleep(Duration::from_micros((ttft_ms * 1000.0) as u64)).await;

        // Check for quality degradation
        if let Some(mode) = timing.select_degrade_mode(&mut self.rng) {
            let content =
                self.content_generator
                    .generate_degraded(&mut self.rng, &mode, output_tokens);
            return Ok((content, ttft_ms, 0.0));
        }

        // Generate content
        let content = self
            .content_generator
            .generate(&mut self.rng, output_tokens);

        // Calculate average ITL (for metrics)
        let itl_samples: Vec<f64> = (0..output_tokens.min(10))
            .map(|_| timing.sample_itl(&mut self.rng))
            .collect();
        let avg_itl = if itl_samples.is_empty() {
            0.0
        } else {
            itl_samples.iter().sum::<f64>() / itl_samples.len() as f64
        };

        Ok((content, ttft_ms, avg_itl))
    }

    /// Generate a streaming response
    pub fn generate_stream(
        mut self,
        _request_id: String,
        _model: String,
        output_tokens: u32,
    ) -> impl Stream<Item = Result<TokenChunk, GeneratorError>> {
        stream! {
            let timing = TimingCalculator::new(&self.profile, self.current_load);
            let _created = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs();

            // Sample TTFT
            let ttft_ms = timing.sample_ttft(&mut self.rng);

            // Check timeout
            if timing.should_timeout(&mut self.rng, ttft_ms) {
                yield Err(GeneratorError::Timeout);
                return;
            }

            // Wait for TTFT
            sleep(Duration::from_micros((ttft_ms * 1000.0) as u64)).await;

            // Check for stream abort
            let abort_at = timing.should_abort_stream(&mut self.rng, output_tokens);

            // Check for quality degradation
            let content = if let Some(mode) = timing.select_degrade_mode(&mut self.rng) {
                self.content_generator.generate_degraded(&mut self.rng, &mode, output_tokens)
            } else {
                self.content_generator.generate(&mut self.rng, output_tokens)
            };

            // Tokenize content
            let tokens = ContentGenerator::tokenize(&content);
            let tokens_to_emit = abort_at.map(|a| a as usize).unwrap_or(tokens.len());

            // Emit first chunk with role
            yield Ok(TokenChunk {
                content: None,
                is_first: true,
                is_final: false,
                finish_reason: None,
            });

            // Emit content chunks
            for (i, token) in tokens.iter().take(tokens_to_emit).enumerate() {
                // Sample ITL and wait
                let itl_ms = timing.sample_itl(&mut self.rng);
                sleep(Duration::from_micros((itl_ms * 1000.0) as u64)).await;

                let _is_last_content = i == tokens_to_emit - 1;

                yield Ok(TokenChunk {
                    content: Some(format!("{} ", token)),
                    is_first: false,
                    is_final: false,
                    finish_reason: None,
                });
            }

            // Check if we're aborting
            if abort_at.is_some() {
                yield Err(GeneratorError::StreamAborted { tokens_sent: tokens_to_emit as u32 });
                return;
            }

            // Emit final chunk
            yield Ok(TokenChunk {
                content: None,
                is_first: false,
                is_final: true,
                finish_reason: Some("stop".to_string()),
            });
        }
    }

    /// Calculate cost for a request
    pub fn calculate_cost(&self, input_tokens: u32, output_tokens: u32) -> f64 {
        self.profile
            .pricing
            .as_ref()
            .map(|p| p.calculate_cost(input_tokens, output_tokens))
            .unwrap_or(0.0)
    }
}

/// Seed dispenser for deterministic request handling
pub struct SeedDispenser {
    base_seed: u64,
    counter: std::sync::atomic::AtomicU64,
}

impl SeedDispenser {
    pub fn new(base_seed: u64) -> Self {
        Self {
            base_seed,
            counter: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// Get the next seed (deterministic based on request order)
    pub fn next_seed(&self) -> u64 {
        let counter = self
            .counter
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.base_seed
            .wrapping_add(counter.wrapping_mul(0x9E3779B97F4A7C15))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;
    use simllm_core::config::*;
    use simllm_core::distribution::Distribution;

    fn create_test_profile() -> ProviderProfile {
        ProviderProfile {
            name: "test".to_string(),
            protocol: "openai".to_string(),
            model_family: None,
            latency: LatencyConfig {
                ttft_ms: DistributionWithDrift {
                    dist: Distribution::NormalPos {
                        mean: 10.0,
                        jitter_pct: 10.0,
                    },
                    drift: None,
                },
                itl_ms: DistributionWithDrift {
                    dist: Distribution::NormalPos {
                        mean: 5.0,
                        jitter_pct: 10.0,
                    },
                    drift: None,
                },
            },
            tokens: TokensConfig {
                input_overhead_tokens: 10,
                output_len_tokens: Distribution::Negbin {
                    mean: 50.0,
                    dispersion: 0.5,
                },
            },
            streaming: None,
            errors: None,
            quality: None,
            pricing: Some(PricingConfig {
                input_per_1k: 0.01,
                output_per_1k: 0.03,
            }),
        }
    }

    #[tokio::test]
    async fn test_complete_generation() {
        let profile = create_test_profile();
        let mut generator = TokenStreamGenerator::new(42, profile, 0.0);

        let (content, ttft_ms, _itl_avg) = generator.generate_complete(50, None).await.unwrap();

        assert!(!content.is_empty());
        assert!(ttft_ms > 0.0);
    }

    #[tokio::test]
    async fn test_streaming_generation() {
        let profile = create_test_profile();
        let generator = TokenStreamGenerator::new(42, profile, 0.0);

        let stream =
            generator.generate_stream("test-123".to_string(), "test-model".to_string(), 10);
        let chunks: Vec<_> = stream.collect().await;

        // Should have at least initial + some content + final
        assert!(chunks.len() >= 3);

        // First chunk should have is_first = true
        if let Ok(first) = &chunks[0] {
            assert!(first.is_first);
        }

        // Last successful chunk should have is_final = true
        let last_ok = chunks.iter().rev().find(|c| c.is_ok());
        if let Some(Ok(last)) = last_ok {
            assert!(last.is_final);
        }
    }

    #[test]
    fn test_seed_dispenser() {
        let dispenser = SeedDispenser::new(12345);

        let seed1 = dispenser.next_seed();
        let seed2 = dispenser.next_seed();
        let seed3 = dispenser.next_seed();

        // Seeds should be different
        assert_ne!(seed1, seed2);
        assert_ne!(seed2, seed3);

        // Same base seed should produce same sequence
        let dispenser2 = SeedDispenser::new(12345);
        assert_eq!(dispenser2.next_seed(), seed1);
    }
}
