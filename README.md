# SimLLM

**Synthetic LLM Provider for Gateway Testing — signed, dependency-light, fully offline.**

SimLLM is a realism layer for LLM gateways. It acts as a synthetic upstream provider that behaves like real models under load: streaming token timing, refusal and error patterns, cost accounting, and quality degradation. Test your LLM infrastructure without spending money on real providers — and without installing an unverifiable dependency into your CI.

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange)](https://www.rust-lang.org/)
[![Releases: signed + SBOM + SLSA](https://img.shields.io/badge/releases-signed%20%2B%20SBOM%20%2B%20SLSA-success)](docs/PROVENANCE.md)
[![SLSA Build L2](https://img.shields.io/badge/SLSA-Build_L2-blue)](docs/PROVENANCE.md#slsa-level)
[![Security policy](https://img.shields.io/badge/security-policy-informational)](SECURITY.md)

> The trustworthy companion to [UltraLLM](https://github.com/goodput-dev/ultrallm): a synthetic upstream you can drop into CI and air-gapped test environments with confidence. A single signed Rust binary, **no telemetry, no external calls** (it generates responses locally), with cosign-signed releases, a published SBOM, and SLSA build provenance — so your *test* infrastructure isn't a supply-chain blind spot. See [SECURITY.md](SECURITY.md).

## Table of Contents

- [Why SimLLM](#why-simllm)
- [Trust & Supply Chain](#trust--supply-chain)
- [Features](#features)
- [Architecture](#architecture)
- [Quick Start](#quick-start)
- [End-to-End Demo](#end-to-end-demo)
- [Configuration Reference](#configuration-reference)
- [Traffic Generator](#traffic-generator)
- [Monitoring & Observability](#monitoring--observability)
- [API Reference](#api-reference)
- [Development](#development)
- [Troubleshooting](#troubleshooting)
- [Roadmap](#roadmap)

## Why SimLLM

LLM infrastructure breaks in ways that ordinary HTTP mocks cannot simulate:

| Challenge | What SimLLM Does |
|-----------|------------------|
| TTFT spikes under queueing | Models load-aware latency drift |
| Token cadence varies with output length | Realistic inter-token latency distributions |
| Partial streams and mid-stream aborts | Configurable abort probabilities |
| Provider-specific 429/retry patterns | Per-profile error injection |
| Structured output failures under stress | Quality degradation modeling |

**Zero real tokens spent. Full realism achieved.**

## Trust & Supply Chain

Test doubles get installed straight into CI and developer machines, so they are a supply-chain entry point — exactly the path exploited in the March-2026 LLM-proxy compromise. SimLLM is built to be a dependency you can *verify*, not just trust:

| Property | How |
|---|---|
| **Signed, attested releases** | cosign-signed binaries, CycloneDX SBOM, SLSA build provenance, Rekor transparency log — verify before installing ([docs/PROVENANCE.md](docs/PROVENANCE.md)) |
| **Single dependency-light binary** | one signed Rust binary; no interpreted dependency tree to compromise |
| **No phone-home, offline by design** | synthetic responses are generated locally — SimLLM never calls an external provider or telemetry endpoint; runs air-gapped out of the box |
| **Supply-chain gating in CI** | `cargo-deny` (RUSTSEC advisories + license allow-list + source provenance) and OpenSSF Scorecard |

This mirrors the trust posture of its companion gateway, [UltraLLM](https://github.com/goodput-dev/ultrallm) — see [SECURITY.md](SECURITY.md).

## Features

- **OpenAI-compatible API** - Drop-in replacement via `base_url` substitution
- **Streaming SSE** - Realistic token-by-token streaming with configurable timing
- **Provider Profiles** - Model latency, errors, and cost for different "providers"
- **Load-aware Drift** - Latency and error rates increase with traffic
- **Deterministic Seeds** - Repeatable CI runs with fixed random seeds
- **Built-in Metrics** - OpenTelemetry and Prometheus out of the box
- **Traffic Generator** - Realistic user simulation with personas and scenarios
- **Gateway Monitoring** - Track LiteLLM memory, CPU, and response times

## Architecture

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                              SimLLM Demo Stack                              │
├─────────────────────┬─────────────────────┬─────────────────────────────────┤
│                     │                     │                                 │
│  simllm-traffic     │   LiteLLM Gateway   │      SimLLM Server              │
│  ─────────────────  │   ───────────────   │      ────────────────           │
│                     │                     │                                 │
│  • User personas    │   • Model routing   │      • Provider profiles        │
│  • Think time       │   • Load balancing  │      • Latency simulation       │
│  • Multi-turn       │   • Fallbacks       │      • Error injection          │
│  • Session state    │   • Retries         │      • Token streaming          │
│                     │                     │                                 │
│  Port: N/A          │   Port: 4000        │      Port: 8080                 │
│                     │                     │                                 │
└─────────┬───────────┴──────────┬──────────┴──────────────┬──────────────────┘
          │                      │                         │
          │    HTTP Requests     │     Proxied Requests    │
          └──────────────────────┴─────────────────────────┘
                                 │
                    ┌────────────┴────────────┐
                    │   Prometheus Metrics    │
                    │   ────────────────────  │
                    │   • Request latencies   │
                    │   • Error rates         │
                    │   • Gateway memory/CPU  │
                    │   • Tokens per second   │
                    └─────────────────────────┘
```

## Quick Start

### Prerequisites

- **Rust** 1.75+ (`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`)
- **Python** 3.8+ (for LiteLLM gateway)
- **curl** (for health checks)

### Option 1: Run SimLLM Only

```bash
# Clone and build
git clone https://github.com/goodput-dev/simllm.git
cd simllm
cargo build --release

# Run with example config
./target/release/simllm serve --config simllm.example.yaml

# Test the endpoint
curl http://localhost:8080/health
curl http://localhost:8080/v1/models
```

### Option 2: Full Demo Stack (Recommended)

```bash
# One-time setup (creates Python venv, installs LiteLLM, builds binaries)
./scripts/setup-demo.sh

# Run the demo with TUI dashboard
./scripts/run-demo.sh --tui

# Or run with specific scenario
./scripts/run-demo.sh --scenario load-spike --duration 10m
```

### Option 3: Docker Compose

```bash
cd docker/demo
docker compose up
```

## End-to-End Demo

The demo system includes three components:

### 1. SimLLM Server
Simulates multiple LLM providers with different characteristics:

| Profile | TTFT p50 | TTFT p95 | Error Rate | Use Case |
|---------|----------|----------|------------|----------|
| `gpt-4` | 800ms | 2500ms | 1% | Premium model simulation |
| `gpt-4o-mini` | 200ms | 600ms | 0.5% | Fast model simulation |
| `claude-3-sonnet` | 600ms | 2000ms | 0.8% | Alternative provider |
| `error-prone` | 1000ms | 5000ms | 30% | Fallback testing |
| `high-load` | 2000ms | 8000ms | 5% | Stress testing |

### 2. LiteLLM Gateway
Routes requests to SimLLM with:
- Model-based routing
- Automatic fallbacks (e.g., `gpt-4` → `gpt-4o-mini` → `claude-3-sonnet`)
- Retry logic
- Load balancing

### 3. Traffic Generator
Simulates realistic user behavior:

| Persona | Weight | Think Time | Session Turns | Categories |
|---------|--------|------------|---------------|------------|
| Developer | 40% | Adaptive (3-30s) | ~4 turns | coding, debugging |
| Casual User | 40% | 10-60s (lognormal) | ~2 turns | qa, writing |
| Power User | 20% | Fixed 1s | ~8 turns | coding, analysis |

### Running the Demo

```bash
# Basic run
./scripts/run-demo.sh

# With TUI dashboard
./scripts/run-demo.sh --tui

# Specific scenario
./scripts/run-demo.sh --scenario fallback-test --duration 5m

# High-load routing stress test
./scripts/run-demo.sh --tui --scenario routing-stress \
    --traffic-config examples/demo/traffic-stress.yaml

# Custom worker count and ports
./scripts/run-demo.sh --workers 4 --simllm-port 8081 --litellm-port 4001
```

### Demo Script Options

| Option | Description | Default |
|--------|-------------|---------|
| `--scenario NAME` | Scenario to run | `steady-state` |
| `--duration TIME` | Test duration (e.g., "5m", "10m") | `5m` |
| `--tui` | Enable TUI dashboard | disabled |
| `--workers N` | Number of LiteLLM workers | `4` |
| `--traffic-config FILE` | Custom traffic config file | `traffic.yaml` |
| `--simllm-port PORT` | SimLLM server port | `8080` |
| `--litellm-port PORT` | LiteLLM gateway port | `4000` |
| `--prometheus-port PORT` | Prometheus metrics port | `9091` |

### Available Scenarios

| Scenario | Description | RPS | Duration |
|----------|-------------|-----|----------|
| `steady-state` | Constant load for baseline measurement | ~0.3 | 10m |
| `ramp-up` | Gradual increase from 10% to 100% load | 0→100 | 15m |
| `load-spike` | Normal → 5x spike → recovery | 30→150 | 15m |
| `fallback-test` | Inject model failures to test fallbacks | ~40 | 10m |
| `routing-stress` | High concurrency to stress gateway routing | ~15 | 5m |

## Configuration Reference

### SimLLM Server (`simllm.yaml`)

```yaml
server:
  listen: 0.0.0.0:8080
  seed: 42  # For reproducible runs

profiles:
  - name: gpt-4
    protocol: openai
    model_family: chat
    latency:
      ttft_ms:
        dist: lognormal
        p50: 800
        p95: 2500
        drift:  # Load-aware latency increase
          signal: rps
          points:
            - { at: 0, add_ms: 0 }
            - { at: 100, add_ms: 2000 }
      itl_ms:
        dist: normal_pos
        mean: 30
        jitter_pct: 30
    tokens:
      output_len_tokens:
        dist: negbin
        mean: 250
        dispersion: 0.5
    errors:
      http:
        429: { base_prob: 0.005 }
        500: { base_prob: 0.005 }

observability:
  prometheus:
    enabled: true
    listen: 0.0.0.0:9090
```

### LiteLLM Gateway (`litellm_config.yaml`)

```yaml
model_list:
  # Multiple deployments per model for routing stress testing
  - model_name: gpt-4
    litellm_params:
      model: gpt-4                          # Must match SimLLM profile name
      api_base: http://localhost:8080/v1
      api_key: sk-simllm-demo
      rpm: 10                               # Rate limit for routing decisions
    model_info:
      id: gpt4-low

  - model_name: gpt-4
    litellm_params:
      model: gpt-4
      api_base: http://localhost:8080/v1
      api_key: sk-simllm-demo
      rpm: 30
    model_info:
      id: gpt4-high

router_settings:
  routing_strategy: simple-shuffle          # Weighted by capacity
  enable_pre_call_check: true               # Check rate limits before call
  num_retries: 2
  allowed_fails: 3
  cooldown_time: 30

litellm_settings:
  fallbacks:
    - gpt-4: [gpt-4o-mini, claude-3-sonnet]
```

### Traffic Generator (`traffic.yaml`)

```yaml
seed: 42

gateway:
  gateway_type: litellm
  url: "http://localhost:4000"

personas:
  - name: developer
    weight: 0.4
    concurrent_users: 5
    behavior:
      think_time:
        type: adaptive
        base_seconds: 3.0
        per_token_seconds: 0.05
        max_seconds: 30.0
    prompt_categories:
      - coding
      - debugging
    session:
      turns:
        dist: negbin
        mean: 4
        dispersion: 0.5

model_selection:
  models:
    - name: "gpt-4"
      weight: 0.5
    - name: "gpt-4o-mini"
      weight: 0.3
    - name: "claude-3-sonnet"
      weight: 0.2

scenario:
  name: steady-state
  duration: 5m
  warmup: 30s

monitoring:
  prometheus:
    enabled: true
    port: 9091
```

## Traffic Generator

The `simllm-traffic` binary generates realistic LLM traffic patterns.

### CLI Usage

```bash
# Basic usage
simllm-traffic --config traffic.yaml

# Connect to existing gateway
simllm-traffic --config traffic.yaml --gateway-url http://localhost:4000

# Run specific scenario
simllm-traffic --scenario load-spike --duration 10m

# With TUI dashboard
simllm-traffic --config traffic.yaml --tui

# Export results
simllm-traffic --config traffic.yaml --export-json results.json

# Full options
simllm-traffic --help
```

### Options

| Flag | Description | Default |
|------|-------------|---------|
| `-c, --config` | Configuration file | `traffic.yaml` |
| `--gateway-url` | Gateway URL (overrides config) | - |
| `--scenario` | Scenario name | from config |
| `--duration` | Test duration (e.g., "5m", "1h") | from config |
| `--tui` | Enable TUI dashboard | false |
| `--no-autostart` | Don't auto-start services | false |
| `--seed` | Random seed | from config |
| `--prometheus-port` | Metrics port | 9091 |
| `--export-json` | Export results to JSON | - |

### TUI Dashboard

The TUI provides real-time visibility into traffic, per-model stats, and gateway health:

```
┌─ SimLLM Traffic Demo ─────────────────────────────────────────────────────────────┐
│ Scenario: routing-stress  │  02:34 / 05:00                                        │
├─────────────────────────────────────────────────────────────────────────── Progress
│ ████████████████████░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░  51%                           │
├─ Traffic Stats ────────────┬─ Model Stats ──────────┬─ Gateway (LiteLLM) ──────────┤
│  RPS: 12.4   Users: 30     │  gpt-4        847 (58%)│  Workers: 4                  │
│  In-flight: 8  Success: 97%│  gpt-4o-mini  412 (28%)│  Memory: 482 MB              │
│  Total: 1,459              │  claude-3     198 (14%)│  CPU: 45.2%                  │
│                            │                        │  Threads: 16  FDs: 124       │
│  TTFT p50: 425ms p95: 2.1s │                        │                              │
│  Lat p50: 1.2s p95: 4.8s   │                        │  Resp p50: 1.2s              │
│  Tokens/s: 892             │                        │  Resp p95: 4.8s              │
├─ RPS History ──────────────┴────────────────────────┴──────────────────────────────┤
│  ▁▂▃▄▅▆▇█▇▆▅▅▆▇██▇▆▅▄▅▆▇█▇▆▅▄▃▄▅▆▇█▇▆▅▄▃▂▃▄▅▆                                    │
├─ Errors ───────────────────────────────────────────────────────────────────────────┤
│  429: 12  |  500: 3  |  503: 1                                                     │
└─ [q] Quit  [p] Pause  [e] Export ──────────────────────────────────────────────────┘
```

**Dashboard sections:**
- **Traffic Stats**: RPS, concurrent users, in-flight requests, latency percentiles
- **Model Stats**: Per-model request counts and distribution with error highlighting
- **Gateway Stats**: Worker count, memory, CPU, threads, file descriptors
- **RPS History**: Sparkline showing request rate over time
- **Errors**: Breakdown of error codes (429, 500, 503, etc.)

## Monitoring & Observability

### Prometheus Metrics

SimLLM exposes metrics at `http://localhost:9090/metrics`:

```prometheus
# Server metrics
simllm_requests_total{model="gpt-4",status="success"} 1234
simllm_request_duration_seconds{model="gpt-4",quantile="0.95"} 2.4
simllm_tokens_generated_total{model="gpt-4"} 45678

# Traffic generator metrics (port 9091)
simllm_traffic_requests_total{status="success"} 2834
simllm_traffic_latency_seconds_bucket{le="1.0"} 2456
simllm_gateway_memory_bytes{type="rss"} 548405248
simllm_gateway_cpu_percent 34.2
```

### Grafana Dashboard

Import the provided dashboard from `docker/grafana/dashboards/simllm.json` or create panels for:

- Request rate by model
- Latency percentiles (p50, p95, p99)
- Error rate by type (429, 500, timeout)
- Gateway memory and CPU usage
- Token throughput

### OpenTelemetry

Enable OTLP export in `simllm.yaml`:

```yaml
observability:
  otel:
    enabled: true
    endpoint: http://otel-collector:4318
```

## API Reference

### Endpoints

| Method | Path | Description |
|--------|------|-------------|
| `POST` | `/v1/chat/completions` | OpenAI-compatible chat completions |
| `GET` | `/v1/models` | List available models |
| `GET` | `/health` | Health check |
| `GET` | `/ready` | Readiness check |
| `GET` | `/metrics` | Prometheus metrics |
| `GET` | `/artifacts/summary` | Test run summary |
| `GET` | `/artifacts/load` | Current load statistics |
| `GET` | `/artifacts/models` | Configured models |
| `GET` | `/artifacts/config` | Configuration summary |

### Chat Completions

```bash
curl -X POST http://localhost:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "gpt-4",
    "messages": [{"role": "user", "content": "Hello!"}],
    "stream": true
  }'
```

### Response Format

Non-streaming:
```json
{
  "id": "chatcmpl-abc123",
  "object": "chat.completion",
  "model": "gpt-4",
  "choices": [{
    "index": 0,
    "message": {"role": "assistant", "content": "Hello! How can I help?"},
    "finish_reason": "stop"
  }],
  "usage": {"prompt_tokens": 10, "completion_tokens": 8, "total_tokens": 18}
}
```

Streaming (SSE):
```
data: {"choices":[{"delta":{"content":"Hello"}}]}

data: {"choices":[{"delta":{"content":"!"}}]}

data: {"choices":[{"finish_reason":"stop"}]}

data: [DONE]
```

## Development

### Project Structure

```
simllm/
├── crates/
│   ├── simllm-core/       # Core types, distributions, config
│   ├── simllm-server/     # HTTP server, OpenAI API
│   ├── simllm-generator/  # Response generation engine
│   ├── simllm-store/      # Persistence layer
│   ├── simllm-ipc/        # Inter-process communication
│   ├── simllm-telemetry/  # Metrics and tracing
│   ├── simllm-bench/      # Load testing utilities
│   └── simllm-traffic/    # Traffic generator with TUI
├── scripts/
│   ├── setup-demo.sh      # Demo environment setup
│   └── run-demo.sh        # Demo runner
├── examples/
│   └── demo/              # Example configurations
└── docker/
    └── demo/              # Docker Compose setup
```

### Building

```bash
# Debug build
cargo build

# Release build
cargo build --release

# Run tests
cargo test

# Run specific crate tests
cargo test -p simllm-traffic

# Check formatting
cargo fmt --check

# Run clippy
cargo clippy
```

### Adding a New Provider Profile

1. Add profile to `simllm.yaml`:
```yaml
profiles:
  - name: my-new-model
    protocol: openai
    latency:
      ttft_ms: { dist: lognormal, p50: 500, p95: 1500 }
      itl_ms: { dist: normal_pos, mean: 25, jitter_pct: 30 }
    errors:
      http:
        429: { base_prob: 0.01 }
```

2. Add routing in `litellm_config.yaml`:
```yaml
model_list:
  - model_name: my-new-model
    litellm_params:
      model: my-new-model               # Must match SimLLM profile name exactly
      api_base: http://localhost:8080/v1
      api_key: sk-simllm-demo
```

### Adding a New Traffic Scenario

Edit `crates/simllm-traffic/src/scenario/builtin.rs`:

```rust
pub fn my_scenario() -> ScenarioConfig {
    ScenarioConfig {
        name: "my-scenario".to_string(),
        duration: DurationSpec::String("10m".to_string()),
        phases: vec![
            PhaseConfig {
                name: "warmup".to_string(),
                duration: DurationSpec::String("1m".to_string()),
                target_concurrency: Some(5),
                ..Default::default()
            },
            // ... more phases
        ],
        ..Default::default()
    }
}
```

## Troubleshooting

### Common Issues

**SimLLM won't start**
```bash
# Check if port is in use
lsof -i :8080

# Check logs
cat logs/demo/simllm.log
```

**LiteLLM connection refused**
```bash
# Ensure venv is set up
./scripts/setup-demo.sh

# Check LiteLLM logs
cat logs/demo/litellm.log

# Verify LiteLLM is running
curl http://localhost:4000/health/liveliness
```

**Traffic generator can't connect**
```bash
# Test gateway health
curl http://localhost:4000/health/liveliness

# Test SimLLM directly
curl http://localhost:8080/health

# Run with verbose logging
RUST_LOG=debug simllm-traffic --config traffic.yaml
```

**High memory usage**
- Reduce `concurrent_users` in traffic config
- Decrease session `turns` mean
- Use shorter `duration`

### Debug Logging

```bash
# SimLLM server
RUST_LOG=debug ./target/release/simllm serve --config simllm.yaml

# Traffic generator
RUST_LOG=simllm_traffic=debug ./target/release/simllm-traffic --config traffic.yaml
```

## Roadmap

- [x] Core realism engine (OpenAI-compatible server, streaming)
- [x] Provider profiles with latency/error modeling
- [x] Traffic generator with user personas
- [x] Gateway monitoring (memory, CPU, response times)
- [x] TUI dashboard
- [ ] Anthropic Claude API compatibility
- [ ] Profile fitting from production traces
- [ ] Multi-region simulation
- [ ] Kubernetes operator

See [docs/roadmap.md](docs/roadmap.md) for details.

## License

MIT License - see [LICENSE](LICENSE) for details.

## Contributing

Contributions are welcome! Please read our contributing guidelines and submit PRs to the `main` branch.

1. Fork the repository
2. Create a feature branch (`git checkout -b feature/amazing-feature`)
3. Commit your changes (`git commit -m 'Add amazing feature'`)
4. Push to the branch (`git push origin feature/amazing-feature`)
5. Open a Pull Request
