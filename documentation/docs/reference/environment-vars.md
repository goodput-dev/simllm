# Environment Variables

SimLLM is configured almost entirely through its [YAML config](config-schema.md) and
[CLI flags](cli.md). Only a small number of environment variables are honored.

!!! note "`SIMLLM_*` variables mirror flags"
    `simllm serve` reads `SIMLLM_CONFIG`, `SIMLLM_LISTEN`, `SIMLLM_STORAGE`,
    `SIMLLM_FIXTURES`, `SIMLLM_REPLAY` and `SIMLLM_OTLP_GENAI_ENDPOINT` as fallbacks
    for the matching flags (a flag wins over the variable). There is no `SIMLLM_SEED`: the seed lives in the config file. The
    OpenTelemetry endpoint and service name come from the config file and a fixed
    service name; `OTEL_*` environment variables are not consulted.

## Honored Variables

| Variable | Applies to | Description |
|----------|------------|-------------|
| `RUST_LOG` | all subcommands | Tracing filter (level + per-module directives) |
| `RUST_BACKTRACE` | all subcommands | Backtrace verbosity on panic/error |
| `TOKIO_WORKER_THREADS` | all subcommands | Tokio runtime worker-thread count |
| `SIMLLM_CONFIG` | `simllm serve` | Config file path (`--config` fallback; default `simllm.yaml`) |
| `SIMLLM_LISTEN` | `simllm serve` | Listen address (`--listen` fallback; overrides `server.listen`) |
| `SIMLLM_STORAGE` | `simllm serve` | Storage path (`--storage` fallback; overrides `storage.path`) |
| `SIMLLM_FIXTURES` | `simllm serve` | Fixtures file (`--fixtures` fallback; overrides `server.fixtures`) |
| `SIMLLM_REPLAY` | `simllm serve` | Recording to replay (`--replay` fallback; overrides `server.replay`) |
| `SIMLLM_OTLP_GENAI_ENDPOINT` | `simllm serve` | OTLP/HTTP collector for GenAI spans (`--otlp-genai-endpoint` fallback) |
| `SIMLLM_IMAGE` | `simllm bench` | Container image for the simllm service (default `ghcr.io/goodput-dev/simllm:latest`) |
| `LLM_API_KEY` | `simllm proxy` | Upstream API key (clap `--api-key` fallback) |

## RUST_LOG

Controls tracing output via `tracing_subscriber`'s `EnvFilter`
(`EnvFilter::from_default_env()`). Supports a global level and per-module directives.

```bash
# Global level
export RUST_LOG=info

# Per-module levels
export RUST_LOG=simllm_server=debug,tower_http=info

# Trace a single crate
export RUST_LOG=simllm_generator=trace
```

**Levels:** `error`, `warn`, `info`, `debug`, `trace`.

The server initializes tracing at `info` by default (the OTel and console layers add an
`info` directive); set `RUST_LOG` to override.

```bash
# Verbose server logging
RUST_LOG=debug simllm serve --config simllm.yaml

# Verbose traffic generator
RUST_LOG=simllm_traffic=debug simllm-traffic --config traffic.yaml
```

## RUST_BACKTRACE

Standard Rust variable. Enables backtraces when the process errors or panics (SimLLM
returns `anyhow::Result` from `main`).

```bash
export RUST_BACKTRACE=1     # backtrace on panic/error
# export RUST_BACKTRACE=full # full backtrace
```

**Values:** `0` (disabled), `1` (enabled), `full`.

## TOKIO_WORKER_THREADS

Standard Tokio variable, honored by the `#[tokio::main]` multi-threaded runtime. Sets the
number of worker threads.

```bash
export TOKIO_WORKER_THREADS=4
simllm serve --config simllm.yaml
```

**Default:** number of available CPU cores.

## LLM_API_KEY

Fallback for the `simllm proxy --api-key` flag (the capture proxy's upstream API key). It is
declared with clap's `env = "LLM_API_KEY"`, so the flag takes precedence when both are set.

```bash
export LLM_API_KEY=sk-...
simllm proxy --upstream https://api.openai.com --output traces.json
```

## Docker / Compose

Only the honored variables above have any effect. A typical Compose service relies on the
config file for everything else:

```yaml
services:
  simllm:
    image: ghcr.io/goodput-dev/simllm:latest
    command: ["serve", "--config", "/config/simllm.yaml"]
    ports:
      - "8080:8080"
      - "9090:9090"   # Prometheus exporter (observability.prometheus.listen)
    environment:
      - RUST_LOG=simllm_server=info
      - TOKIO_WORKER_THREADS=4
    volumes:
      - ./simllm.yaml:/config/simllm.yaml:ro
```

## Troubleshooting

### Log level not changing

```bash
# Confirm the variable name and value
echo "$RUST_LOG"

# Common mistake: there is no LOG_LEVEL variable
# export LOG_LEVEL=debug   # WRONG — ignored
export RUST_LOG=debug      # correct
```

### Expecting a SIMLLM_* override to work

There are none. Pass `--config`, `--listen`, or `--storage` on the `serve` command instead:

```bash
simllm serve --config simllm.yaml --listen 0.0.0.0:9000 --storage /var/lib/simllm
```
