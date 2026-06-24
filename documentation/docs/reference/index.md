# Reference

Complete reference documentation for SimLLM.

## Quick Links

| Reference | Description |
|-----------|-------------|
| [CLI](cli.md) | Command-line interface |
| [Config Schema](config-schema.md) | Full configuration reference |
| [Metrics Reference](metrics-reference.md) | All Prometheus metrics |
| [Environment Variables](environment-vars.md) | Environment variable overrides |

## CLI Quick Reference

```bash
# Serve (default subcommand; "serve" may be omitted)
simllm serve --config simllm.yaml

# Override listen address / storage path
simllm serve --config simllm.yaml --listen 0.0.0.0:9000 --storage /var/lib/simllm

# Load-test a gateway
simllm bench --gateway litellm --duration 60s --concurrency 10

# Fit a profile from captured traces
simllm fit -i traces.json -o fitted.yaml

# Capture traffic from a real upstream
simllm proxy --upstream https://api.openai.com --output traces.json

# Help / version
simllm --help
simllm --version
```

See the [CLI reference](cli.md) for the full `serve`, `bench`, `fit`, and `proxy` options.

## Config Quick Reference

```yaml
server:
  listen: "0.0.0.0:8080"    # Listen address
  seed: 42                   # Random seed for determinism

profiles:
  - name: string             # Model name
    protocol: openai         # Protocol type
    latency:                 # Latency configuration
      ttft_ms: Distribution
      itl_ms: Distribution
    tokens:                  # Token configuration
      input_overhead_tokens: u32
      output_len_tokens: Distribution
    streaming:               # Streaming behavior
      abort_midstream:
        probability: f64
    errors:                  # Error injection
      http:
        429: { base_prob: f64 }
        500: { base_prob: f64 }
    quality:                 # Quality degradation
      refusal: { base_prob: f64 }
    pricing:                 # Cost tracking
      input_per_1k: f64
      output_per_1k: f64

bots:
  - name: string             # Bot identifier
    weight: f64              # Selection weight (all weights must sum to 1.0)
    prompt_set: string       # Required prompt-set identifier

observability:
  otel:
    enabled: bool
    endpoint: string
  prometheus:
    enabled: bool
    listen: string           # Exporter listen address

storage:                     # Top-level section (not under server)
  path: string               # Data directory
```

## Distribution Types

| Type | Parameters | Use Case |
|------|------------|----------|
| `lognormal` | `p50`, `p95` | TTFT latency |
| `gamma` | `shape`, `scale` | Heavy-tailed latency |
| `normal_pos` | `mean`, `jitter_pct` | ITL timing |
| `negbin` | `mean`, `dispersion` | Token counts |
| `beta` | `alpha`, `beta` | Abort cutoff |
