//! Demo profiles for SimLLM Bench
//!
//! Each demo profile is a complete simllm config (the same schema `simllm serve`
//! loads). Every model the bench's LiteLLM config routes to gets a profile with the
//! demo's latency, length and error settings, so any `--model` the gateway knows
//! is served with the same behaviour.

use crate::DemoProfile;

/// Models the generated LiteLLM config routes to simllm (see orchestrator.rs).
pub const BENCH_MODELS: &[&str] = &[
    "gpt-4",
    "gpt-4-turbo",
    "gpt-4o-mini",
    "claude-3-opus",
    "claude-3-sonnet",
];

struct Demo {
    ttft_p50: f64,
    ttft_p95: f64,
    itl_mean: f64,
    out_mean: f64,
    p429: f64,
    p500: f64,
    /// Extra TTFT (ms) at 0, 25 and 50 RPS; None for no drift.
    drift: Option<[f64; 3]>,
}

fn demo(profile: DemoProfile) -> Demo {
    match profile {
        DemoProfile::Gpt4Like => Demo {
            ttft_p50: 450.0,
            ttft_p95: 2200.0,
            itl_mean: 35.0,
            out_mean: 150.0,
            p429: 0.002,
            p500: 0.001,
            drift: None,
        },
        DemoProfile::Gpt4MiniLike => Demo {
            ttft_p50: 180.0,
            ttft_p95: 800.0,
            itl_mean: 15.0,
            out_mean: 120.0,
            p429: 0.001,
            p500: 0.001,
            drift: None,
        },
        DemoProfile::Claude3Like => Demo {
            ttft_p50: 800.0,
            ttft_p95: 3500.0,
            itl_mean: 30.0,
            out_mean: 250.0,
            p429: 0.003,
            p500: 0.002,
            drift: None,
        },
        DemoProfile::ErrorProne => Demo {
            ttft_p50: 500.0,
            ttft_p95: 2500.0,
            itl_mean: 30.0,
            out_mean: 100.0,
            p429: 0.10,
            p500: 0.10,
            drift: None,
        },
        DemoProfile::HighLoad => Demo {
            ttft_p50: 300.0,
            ttft_p95: 1500.0,
            itl_mean: 25.0,
            out_mean: 120.0,
            p429: 0.02,
            p500: 0.01,
            drift: Some([0.0, 1000.0, 3000.0]),
        },
    }
}

/// Get the SimLLM configuration YAML for a demo profile
pub fn get_demo_profile(profile: DemoProfile) -> String {
    let d = demo(profile);
    let drift = match d.drift {
        Some([a, b, c]) => format!(
            "\n        drift:\n          signal: rps\n          points:\n            - {{ at: 0, add_ms: {a} }}\n            - {{ at: 25, add_ms: {b} }}\n            - {{ at: 50, add_ms: {c} }}"
        ),
        None => String::new(),
    };
    let mut yaml = format!(
        "# simllm bench demo profile: {profile}\nserver:\n  listen: 0.0.0.0:8080\n  seed: 42\n\nprofiles:\n"
    );
    for model in BENCH_MODELS {
        yaml.push_str(&format!(
            r#"  - name: {model}
    protocol: openai
    latency:
      ttft_ms:
        dist: lognormal
        p50: {ttft_p50}
        p95: {ttft_p95}{drift}
      itl_ms:
        dist: normal_pos
        mean: {itl_mean}
        jitter_pct: 30
    tokens:
      input_overhead_tokens: 10
      output_len_tokens:
        dist: negbin
        mean: {out_mean}
        dispersion: 0.5
    errors:
      http:
        429: {{ base_prob: {p429} }}
        500: {{ base_prob: {p500} }}
"#,
            ttft_p50 = d.ttft_p50,
            ttft_p95 = d.ttft_p95,
            itl_mean = d.itl_mean,
            out_mean = d.out_mean,
            p429 = d.p429,
            p500 = d.p500,
        ));
    }
    yaml.push_str(
        r#"
bots:
  - name: bench
    weight: 1.0
    prompt_set: general

observability:
  prometheus:
    enabled: true
    listen: 0.0.0.0:9090
"#,
    );
    yaml
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::ValueEnum;

    #[test]
    fn every_demo_profile_is_a_valid_simllm_config() {
        for p in DemoProfile::value_variants() {
            let yaml = get_demo_profile(*p);
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("simllm.yaml");
            std::fs::write(&path, &yaml).unwrap();
            let config = simllm_core::config::load_config(&path)
                .unwrap_or_else(|e| panic!("{p}: {e}\n{yaml}"));
            let names: Vec<_> = config.profiles.iter().map(|p| p.name.as_str()).collect();
            assert_eq!(names, BENCH_MODELS);
        }
    }
}
