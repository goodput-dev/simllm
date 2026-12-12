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

/// How many output tokens a response gets, and whether a client limit cut it short.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputBudget {
    /// Tokens to generate; never more than the client's limit.
    pub tokens: u32,
    /// True when the profile wanted more tokens than the client allowed, so the
    /// response must end with finish_reason "length" (Anthropic: "max_tokens").
    pub length_limited: bool,
}

impl OutputBudget {
    /// Cap a sampled length at an optional client limit (`max_tokens` and friends).
    pub fn new(sampled: u32, limit: Option<u32>) -> Self {
        match limit {
            Some(max) if sampled > max => Self {
                tokens: max,
                length_limited: true,
            },
            _ => Self {
                tokens: sampled,
                length_limited: false,
            },
        }
    }

    /// OpenAI finish_reason for a response that ran to its budget.
    pub fn finish_reason(&self) -> &'static str {
        if self.length_limited {
            "length"
        } else {
            "stop"
        }
    }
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

    /// Sample an output length from the profile and cap it at the client's limit.
    pub fn output_budget(&mut self, limit: Option<u32>) -> OutputBudget {
        OutputBudget::new(self.sample_output_tokens(), limit)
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
            // Degraded modes may produce fixed text; never exceed the budget.
            let content = ContentGenerator::truncate(&content, output_tokens as usize);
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

    /// Generate a streaming response that ends with finish_reason "stop"
    pub fn generate_stream(
        self,
        request_id: String,
        model: String,
        output_tokens: u32,
    ) -> impl Stream<Item = Result<TokenChunk, GeneratorError>> {
        self.generate_stream_limited(request_id, model, output_tokens, false)
    }

    /// Generate a streaming response of at most `output_tokens` content tokens.
    /// When `length_limited` is true the final chunk carries finish_reason "length".
    pub fn generate_stream_limited(
        mut self,
        _request_id: String,
        _model: String,
        output_tokens: u32,
        length_limited: bool,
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

            // Tokenize content; never emit more than the budget
            let mut tokens = ContentGenerator::tokenize(&content);
            tokens.truncate(output_tokens as usize);
            let tokens_to_emit = abort_at
                .map(|a| (a as usize).min(tokens.len()))
                .unwrap_or(tokens.len());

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
                finish_reason: Some(if length_limited { "length" } else { "stop" }.to_string()),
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
            aliases: Vec::new(),
            context_window: None,
            embedding_dimensions: None,
            caching: None,
            rate_limits: None,
            reasoning: None,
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
    fn test_output_budget_caps_at_limit() {
        assert_eq!(
            OutputBudget::new(42, Some(40)),
            OutputBudget {
                tokens: 40,
                length_limited: true
            }
        );
        assert_eq!(OutputBudget::new(42, Some(40)).finish_reason(), "length");
        assert_eq!(
            OutputBudget::new(40, Some(40)),
            OutputBudget {
                tokens: 40,
                length_limited: false
            }
        );
        assert_eq!(OutputBudget::new(10, None).tokens, 10);
        assert_eq!(OutputBudget::new(10, None).finish_reason(), "stop");
    }

    #[tokio::test]
    async fn test_stream_never_exceeds_budget() {
        for seed in 0..20 {
            let mut generator = TokenStreamGenerator::new(seed, create_test_profile(), 0.0);
            let budget = generator.output_budget(Some(7));
            assert!(budget.tokens <= 7);
            let chunks: Vec<_> = generator
                .generate_stream_limited(
                    "r".to_string(),
                    "m".to_string(),
                    budget.tokens,
                    budget.length_limited,
                )
                .collect()
                .await;
            let content_chunks = chunks
                .iter()
                .filter(|c| {
                    matches!(
                        c,
                        Ok(TokenChunk {
                            content: Some(_),
                            ..
                        })
                    )
                })
                .count();
            assert_eq!(content_chunks as u32, budget.tokens, "seed {seed}");
            let last = chunks.last().unwrap().as_ref().unwrap();
            assert_eq!(last.finish_reason.as_deref(), Some(budget.finish_reason()));
        }
    }

    #[tokio::test]
    async fn test_degraded_complete_respects_budget() {
        let mut profile = create_test_profile();
        profile.quality = Some(QualityConfig {
            refusal: None,
            structured_output_invalid_json: None,
            degrade_modes: Some(vec![DegradeMode {
                name: "generic_answer".to_string(),
                prob: 1.0,
            }]),
        });
        let mut generator = TokenStreamGenerator::new(1, profile, 0.0);
        let (content, _, _) = generator.generate_complete(3, None).await.unwrap();
        assert_eq!(ContentGenerator::count_tokens(&content), 3);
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
