# SimLLM

**Synthetic LLM provider for gateway testing — signed, dependency-light, fully offline.**

SimLLM is a realism layer for LLM gateways. It acts as a synthetic upstream provider that behaves like real models under load: streaming token timing, refusal and error patterns, cost accounting, and quality degradation. Test your LLM infrastructure without spending money on real providers — and without installing an unverifiable dependency into your CI.

> **The trustworthy companion to [UltraLLM](https://github.com/goodput-dev/ultrallm).** A single signed Rust binary with **no telemetry and no external calls** — it generates every response locally and deterministically — shipped with cosign-signed releases, a CycloneDX SBOM, and SLSA build provenance. Safe to drop into CI and air-gapped test environments. See [Trust & Supply Chain](trust/index.md).

**Zero real tokens spent. Full realism achieved.**

## Why SimLLM?

LLM infrastructure breaks in ways that ordinary HTTP mocks cannot simulate:

| Challenge | What SimLLM does |
|-----------|------------------|
| TTFT spikes under queueing | Load-aware latency drift |
| Token cadence varies with output length | Realistic inter-token latency distributions |
| Partial streams and mid-stream aborts | Configurable mid-stream abort probabilities |
| Provider-specific 429 / retry patterns | Per-profile error injection (with load drift) |
| Structured-output failures under stress | Quality-degradation modeling |

SimLLM lets you stress-test gateway retry logic, timeout handling, circuit breakers, and fallbacks with zero real tokens spent — and because everything is seeded, runs are **reproducible** in CI.

## Key Features

| Feature | Description |
|---------|-------------|
| **OpenAI-compatible API** | Drop-in replacement via `base_url` substitution, with streaming SSE |
| **Provider Profiles** | Model latency, errors, quality, and cost per synthetic "provider" |
| **Bot Types** | Weighted prompt mixes (helpdesk, tool_user, summarizer, safety_edge, …) |
| **Load-aware Drift** | Latency and error rates rise with RPS / queue depth |
| **Deterministic Seeds** | Same seed → same behavior; reproducible CI runs |
| **Observability** | Prometheus metrics and opt-in OpenTelemetry export |
| **Single Binary** | Dependency-light, signed, offline; easy Docker / Kubernetes deploy |

## Architecture

```
┌─────────────────┐     ┌─────────────┐     ┌─────────────────┐
│  Load Generator │────>│   Gateway   │────>│     SimLLM      │
│  (k6 / Locust /  │     │  (LiteLLM /  │     │ (synthetic LLM) │
│  simllm-traffic) │     │  UltraLLM)   │     │                 │
└─────────────────┘     └─────────────┘     └────────┬────────┘
                                                      │
                                            ┌─────────▼─────────┐
                                            │  Metrics/Traces   │
                                            │ (Prometheus/OTel) │
                                            └───────────────────┘
```

SimLLM integrates at the gateway layer via `base_url` substitution — no SDK hooks required. Because it never calls a real provider, the whole stack runs offline. See [Concepts → Architecture](concepts/architecture.md).

## Quick Start

**1. Build and run SimLLM:**

```bash
cargo build --release
./target/release/simllm serve --config simllm.example.yaml
```

**2. Verify it's up:**

```bash
curl http://localhost:8080/health
curl http://localhost:8080/v1/models
```

**3. Point your gateway (or client) at it:**

```bash
export OPENAI_BASE_URL=http://localhost:8080/v1
```

The default listen address is `0.0.0.0:8080`; set `server.seed` for reproducible runs.

## Example Configuration

This matches the shipped `simllm.example.yaml`:

```yaml
server:
  listen: 0.0.0.0:8080
  seed: 42                       # reproducible runs

profiles:
  - name: openai_like_v1
    protocol: openai
    model_family: chat
    latency:
      ttft_ms:
        dist: lognormal
        p50: 420
        p95: 2400
        drift:                   # load-aware latency increase
          signal: rps
          points:
            - { at: 0,   add_ms: 0 }
            - { at: 200, add_ms: 1200 }
      itl_ms:
        dist: normal_pos
        mean: 28
        jitter_pct: 35
    tokens:
      input_overhead_tokens: 12
      output_len_tokens:
        dist: negbin
        mean: 260
        dispersion: 0.35
    streaming:
      abort_midstream:
        probability: 0.004
    errors:
      http:
        429: { base_prob: 0.002 }
        500: { base_prob: 0.001 }
    quality:
      structured_output_invalid_json: { base_prob: 0.01 }
    pricing:
      input_per_1k: 0.01
      output_per_1k: 0.03

bots:
  - name: helpdesk
    weight: 0.35
    prompt_set: helpdesk
  - name: tool_user
    weight: 0.25
    prompt_set: tool_calls
    tool_call_rate: 0.6
  - name: summarizer
    weight: 0.20
    prompt_set: long_context
  - name: safety_edge
    weight: 0.20
    prompt_set: safety_edge
    refusal_bias: 1.5

observability:
  prometheus:
    enabled: true
    listen: 0.0.0.0:9090
```

See [Configuration](configuration/index.md) for the full schema and [Concepts](concepts/index.md) for how each field shapes behavior.

## Next Steps

<div class="grid cards" markdown>

-   :material-rocket-launch:{ .lg .middle } **Getting Started**

    ---

    Install SimLLM and run your first test in minutes

    [:octicons-arrow-right-24: Quick Start](getting-started/quickstart.md)

-   :material-cog:{ .lg .middle } **Concepts**

    ---

    Latency drift, ITL distributions, error injection, determinism

    [:octicons-arrow-right-24: Concepts](concepts/index.md)

-   :material-shield-check:{ .lg .middle } **Trust & Supply Chain**

    ---

    Signed, SBOM'd, SLSA-attested, offline by design

    [:octicons-arrow-right-24: Trust](trust/index.md)

-   :material-speedometer:{ .lg .middle } **Integration**

    ---

    Wire SimLLM into your gateway and load tests

    [:octicons-arrow-right-24: Integration](integration/index.md)

</div>
