//! Demo profiles for SimLLM Bench
//!
//! Pre-configured SimLLM profiles for common testing scenarios.

use crate::DemoProfile;

/// Get the SimLLM configuration YAML for a demo profile
pub fn get_demo_profile(profile: DemoProfile) -> &'static str {
    match profile {
        DemoProfile::Gpt4Like => GPT4_LIKE_PROFILE,
        DemoProfile::Gpt4MiniLike => GPT4_MINI_LIKE_PROFILE,
        DemoProfile::Claude3Like => CLAUDE3_LIKE_PROFILE,
        DemoProfile::ErrorProne => ERROR_PRONE_PROFILE,
        DemoProfile::HighLoad => HIGH_LOAD_PROFILE,
    }
}

/// GPT-4 like profile: moderate latency, low error rate
const GPT4_LIKE_PROFILE: &str = r#"
# GPT-4 Like Profile
# Moderate latency with realistic variance

defaults:
  ttft:
    distribution: log_normal
    params:
      p50_ms: 450
      p95_ms: 2200

  itl:
    distribution: gamma
    params:
      mean_ms: 35
      std_dev_ms: 15

  output_tokens:
    distribution: normal
    params:
      mean: 150
      std_dev: 80
      min: 10
      max: 500

  errors:
    rate: 0.002
    types:
      - code: 429
        weight: 0.6
        message: "Rate limit exceeded"
      - code: 500
        weight: 0.3
        message: "Internal server error"
      - code: 503
        weight: 0.1
        message: "Service unavailable"

models:
  gpt-4:
    inherit: defaults

  gpt-4-turbo:
    ttft:
      params:
        p50_ms: 350
        p95_ms: 1800
    itl:
      params:
        mean_ms: 25
        std_dev_ms: 10
"#;

/// GPT-4 Mini like profile: fast responses
const GPT4_MINI_LIKE_PROFILE: &str = r#"
# GPT-4 Mini Like Profile
# Fast responses with low latency

defaults:
  ttft:
    distribution: log_normal
    params:
      p50_ms: 180
      p95_ms: 800

  itl:
    distribution: gamma
    params:
      mean_ms: 15
      std_dev_ms: 8

  output_tokens:
    distribution: normal
    params:
      mean: 100
      std_dev: 50
      min: 5
      max: 300

  errors:
    rate: 0.001
    types:
      - code: 429
        weight: 0.7
        message: "Rate limit exceeded"
      - code: 500
        weight: 0.3
        message: "Internal server error"

models:
  gpt-4o-mini:
    inherit: defaults
"#;

/// Claude-3 like profile: slower TTFT, thoughtful responses
const CLAUDE3_LIKE_PROFILE: &str = r#"
# Claude-3 Like Profile
# Slower TTFT but consistent generation

defaults:
  ttft:
    distribution: log_normal
    params:
      p50_ms: 800
      p95_ms: 3500

  itl:
    distribution: gamma
    params:
      mean_ms: 40
      std_dev_ms: 20

  output_tokens:
    distribution: normal
    params:
      mean: 200
      std_dev: 100
      min: 20
      max: 800

  errors:
    rate: 0.005
    types:
      - code: 429
        weight: 0.5
        message: "Rate limit exceeded"
      - code: 500
        weight: 0.3
        message: "Internal server error"
      - code: 529
        weight: 0.2
        message: "Overloaded"

models:
  claude-3-opus:
    inherit: defaults
    ttft:
      params:
        p50_ms: 1200
        p95_ms: 5000

  claude-3-sonnet:
    inherit: defaults
"#;

/// Error-prone profile: high error rates for testing error handling
const ERROR_PRONE_PROFILE: &str = r#"
# Error-Prone Profile
# High error rates for testing retry logic and error handling

defaults:
  ttft:
    distribution: log_normal
    params:
      p50_ms: 500
      p95_ms: 2000

  itl:
    distribution: gamma
    params:
      mean_ms: 30
      std_dev_ms: 15

  output_tokens:
    distribution: normal
    params:
      mean: 100
      std_dev: 50
      min: 10
      max: 300

  errors:
    rate: 0.15
    types:
      - code: 429
        weight: 0.4
        message: "Rate limit exceeded. Please retry after 30 seconds."
      - code: 500
        weight: 0.25
        message: "Internal server error"
      - code: 502
        weight: 0.15
        message: "Bad gateway"
      - code: 503
        weight: 0.15
        message: "Service temporarily unavailable"
      - code: 504
        weight: 0.05
        message: "Gateway timeout"

models:
  error-prone:
    inherit: defaults
"#;

/// High-load profile: aggressive drift for stress testing
const HIGH_LOAD_PROFILE: &str = r#"
# High-Load Profile
# Simulates degradation under heavy load with drift

defaults:
  ttft:
    distribution: log_normal
    params:
      p50_ms: 300
      p95_ms: 1500
    drift:
      type: linear
      rate_per_minute: 50
      max_multiplier: 3.0

  itl:
    distribution: gamma
    params:
      mean_ms: 25
      std_dev_ms: 12
    drift:
      type: linear
      rate_per_minute: 5
      max_multiplier: 2.0

  output_tokens:
    distribution: normal
    params:
      mean: 120
      std_dev: 60
      min: 10
      max: 400

  errors:
    rate: 0.02
    drift:
      type: exponential
      rate_per_minute: 0.01
      max_rate: 0.20
    types:
      - code: 429
        weight: 0.5
        message: "Rate limit exceeded"
      - code: 503
        weight: 0.3
        message: "Service overloaded"
      - code: 504
        weight: 0.2
        message: "Gateway timeout"

models:
  high-load:
    inherit: defaults
"#;
