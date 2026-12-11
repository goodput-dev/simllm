# Local Development

Running SimLLM locally for development and testing.

## Quick Start

### From Source

SimLLM is a Cargo workspace; building produces the `simllm` server binary and
the `simllm-traffic` load generator.

```bash
# Clone and build
git clone https://github.com/goodput-dev/simllm.git
cd simllm
cargo build --release

# Run the server with the example config
./target/release/simllm serve --config simllm.example.yaml
```

### Signed Release Binaries

Released binaries are cosign-signed and ship with an SBOM and SLSA provenance.
Verify a download before running it (see
[Supply-Chain Provenance](https://github.com/goodput-dev/simllm/blob/main/docs/PROVENANCE.md)):

```bash
sha256sum --check SHA256SUMS.txt
cosign verify-blob \
  --certificate simllm-<tag>-<target>.tar.gz.pem \
  --signature   simllm-<tag>-<target>.tar.gz.sig \
  --certificate-identity-regexp 'https://github.com/.*/.github/workflows/release.yml@.*' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  simllm-<tag>-<target>.tar.gz
```

## CLI Overview

The `simllm` binary exposes several subcommands. `serve` is the default when no
subcommand is given.

| Subcommand | Purpose |
|------------|---------|
| `serve` | Start the synthetic provider server |
| `bench` | Run a built-in load-testing benchmark |
| `fit` | Fit a profile from trace data (JSON/CSV) |
| `proxy` | Capture proxy that learns profiles from real traffic |

`serve` flags:

| Flag | Description | Default |
|------|-------------|---------|
| `-c, --config` | Path to configuration file | `simllm.yaml` |
| `-l, --listen` | Override listen address | from config |
| `--storage` | Override storage path | from config |

```bash
./target/release/simllm serve --config simllm.yaml --listen 127.0.0.1:8080
```

## Basic Configuration

SimLLM configuration uses provider *profiles* with distribution-based latency
and token models. A minimal `simllm.yaml`:

```yaml
server:
  listen: 127.0.0.1:8080
  seed: 42   # Deterministic, reproducible runs

profiles:
  - name: gpt-4o
    protocol: openai
    model_family: chat
    latency:
      ttft_ms:
        dist: lognormal
        p50: 200
        p95: 500
      itl_ms:
        dist: normal_pos
        mean: 30
        jitter_pct: 30
    tokens:
      output_len_tokens:
        dist: negbin
        mean: 100
        dispersion: 0.4

observability:
  prometheus:
    enabled: true
    listen: 0.0.0.0:9090

storage:
  path: ./simllm_data
```

See the full annotated [`simllm.example.yaml`](https://github.com/goodput-dev/simllm/blob/main/simllm.example.yaml)
for drift, error injection, quality degradation, pricing, and bot types.

## Development Workflow

### Restart on Config Change

SimLLM does not hot-reload config; restart to pick up changes:

```bash
# Terminal 1
./target/release/simllm serve --config simllm.yaml

# Terminal 2 (after editing simllm.yaml)
pkill simllm && ./target/release/simllm serve --config simllm.yaml
```

### Watch Mode with cargo-watch

```bash
cargo install cargo-watch
cargo watch -x 'run -- serve --config simllm.yaml'
```

### Deterministic Dev Config

Use constant-ish distributions and a fixed seed for predictable behavior. Note
the supported distributions are `lognormal` (`p50`/`p95`), `gamma`
(`shape`/`scale`), `normal_pos` (`mean`/`jitter_pct`), and `negbin`
(`mean`/`dispersion`). For near-constant latency, use a tight `normal_pos`:

```yaml
server:
  listen: 127.0.0.1:8080
  seed: 42

profiles:
  - name: gpt-4o
    protocol: openai
    latency:
      ttft_ms:
        dist: normal_pos
        mean: 50
        jitter_pct: 0
      itl_ms:
        dist: normal_pos
        mean: 10
        jitter_pct: 0
    tokens:
      output_len_tokens:
        dist: negbin
        mean: 50
        dispersion: 5
```

## IDE Integration

### VS Code (launch.json)

```json
{
  "version": "0.2.0",
  "configurations": [
    {
      "type": "lldb",
      "request": "launch",
      "name": "Debug SimLLM",
      "cargo": {
        "args": ["build", "--bin=simllm", "--package=simllm-server"],
        "filter": { "name": "simllm", "kind": "bin" }
      },
      "args": ["serve", "--config", "simllm.example.yaml"],
      "cwd": "${workspaceFolder}"
    }
  ]
}
```

## Testing Locally

### Verify Startup

```bash
./target/release/simllm serve --config simllm.example.yaml &

curl http://localhost:8080/health
curl http://localhost:8080/v1/models
```

### Chat Completion

```bash
curl -X POST http://localhost:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "openai_like_v1",
    "messages": [{"role": "user", "content": "Hello!"}]
  }'
```

### Streaming (SSE)

```bash
curl -N http://localhost:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "openai_like_v1",
    "messages": [{"role": "user", "content": "Hello!"}],
    "stream": true
  }'
```

The model name must match a configured profile `name`. The example config
defines `openai_like_v1`.

## Full Demo Stack

For an end-to-end local stack (SimLLM + LiteLLM gateway + traffic generator
with a TUI dashboard), use the demo scripts:

```bash
# One-time setup: creates a Python venv, installs LiteLLM, builds binaries
./scripts/setup-demo.sh

# Run the demo with the TUI dashboard
./scripts/run-demo.sh --tui

# Or a specific scenario
./scripts/run-demo.sh --scenario load-spike --duration 10m
```

See [Load Testing](../integration/load-testing.md) for the traffic generator and
[Gateway Integration](../integration/gateways.md) for the gateway setup.

## Local Metrics and Artifacts

```bash
# Prometheus metrics
curl http://localhost:8080/metrics

# CI-friendly JSON artifacts
curl http://localhost:8080/artifacts/summary | jq
curl http://localhost:8080/artifacts/load | jq
```

## Logs and Debugging

```bash
# Minimal
RUST_LOG=warn ./target/release/simllm serve --config simllm.yaml

# Debug
RUST_LOG=simllm=debug ./target/release/simllm serve --config simllm.yaml
```

## Troubleshooting

### Port Already in Use

```bash
lsof -i :8080
pkill simllm
./target/release/simllm serve --config simllm.yaml
```

### Config Errors

```bash
# Validate YAML syntax
yq . simllm.yaml

# Surface parse/validation errors
./target/release/simllm serve --config simllm.yaml 2>&1 | head -20
```

## Development Tips

1. **Set `server.seed`** in config for reproducible debugging.
2. **Enable debug logs** with `RUST_LOG=simllm=debug` for request tracing.
3. **Use tight `normal_pos`** distributions for near-constant timing.
4. **Keep configs in version control.**
5. **Test with `curl` before integrating** a gateway or client.
