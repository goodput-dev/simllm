# CLI Reference

Command-line interface for SimLLM.

## Synopsis

```bash
simllm [COMMAND] [OPTIONS]
```

SimLLM uses subcommands for different operations:

| Command | Description |
|---------|-------------|
| `serve` | Start the SimLLM server (default when no subcommand is given) |
| `bench` | Run load testing benchmark |
| `fit` | Fit a profile from trace data |
| `proxy` | Run a capture proxy to learn from production traffic |

## simllm serve

Start the SimLLM synthetic LLM server.

```bash
simllm serve [OPTIONS]
simllm [OPTIONS]  # 'serve' is the default command
```

### Options

| Option | Short | Description | Default |
|--------|-------|-------------|---------|
| `--config` | `-c` | Path to configuration file | `simllm.yaml` |
| `--listen` | `-l` | Override server listen address | From config |
| `--storage` | | Override storage path | From config |
| `--fixtures` | | Scripted-responses YAML (env `SIMLLM_FIXTURES`; overrides `server.fixtures`) | |
| `--replay` | | Recorded exchanges to replay (env `SIMLLM_REPLAY`; overrides `server.replay`) | |
| `--otlp-genai-endpoint` | | Export OTLP GenAI spans here (env `SIMLLM_OTLP_GENAI_ENDPOINT`) | |
| `--help` | `-h` | Print help | |

### Examples

```bash
# Start with config file
simllm serve --config config.yaml

# Shorthand (serve is default)
simllm --config config.yaml

# Override listen address
simllm serve -c config.yaml --listen 0.0.0.0:3000

# Debug logging
RUST_LOG=debug simllm serve -c dev-config.yaml
```

---

## simllm bench

Run load testing benchmark against LLM gateways using Docker Compose orchestration.

```bash
simllm bench [OPTIONS]
```

### Options

| Option | Short | Description | Default |
|--------|-------|-------------|---------|
| `--gateway` | | Gateway to test (`litellm`, `portkey`, `ultrallm`) | `litellm` |
| `--duration` | `-d` | Test duration (e.g., "30s", "5m", "1h") | `60s` |
| `--concurrency` | `-c` | Number of concurrent connections | `10` |
| `--rps-limit` | | Maximum requests per second (0 = unlimited) | `0` |
| `--ramp-up` | | Ramp-up time for concurrency | `5s` |
| `--demo-profile` | | Use built-in demo profile | |
| `--config` | `-f` | Custom SimLLM config file | |
| `--model` | `-m` | Model name to use in requests | `gpt-4` |
| `--simllm-port` | | Host port for the SimLLM container | `8080` |
| `--gateway-port` | | Host port for the gateway container | `4000` LiteLLM and ultrallm, `8787` Portkey |
| `--project-name` | | Docker Compose project name | `simllm-bench` |
| `--keep-alive` | | Keep containers running after test | `false` |
| `--pull` | | Pull latest images before running | `false` |
| `--no-tui` | | Disable TUI, output to stdout | `false` |
| `--export-json` | | Export results to JSON file | |
| `--verbose` | `-v` | Verbose logging | `false` |
| `--help` | `-h` | Print help | |

### Gateways

| Gateway | How the bench routes to SimLLM | Health check |
|---------|--------------------------------|--------------|
| `litellm` | Generated `model_list` with `api_base: http://simllm:8080/v1`; requests carry LiteLLM's master key | `/health/liveliness` |
| `portkey` | Every request carries `x-portkey-provider: openai` and `x-portkey-custom-host: http://simllm:8080/v1`; the container gets `TRUSTED_CUSTOM_HOSTS=simllm` | `/` |
| `ultrallm` | Generated `model_list` like LiteLLM's; a random `MASTER_KEY` and `JWT_SECRET` per run, requests carry `Authorization: Bearer <MASTER_KEY>` | `/health` |

Images can be overridden with `SIMLLM_IMAGE`, `LITELLM_IMAGE`, `PORTKEY_IMAGE`
and `ULTRALLM_IMAGE` (defaults: `ghcr.io/goodput-dev/simllm:latest`,
`ghcr.io/berriai/litellm:main-latest`, `portkeyai/gateway:latest`,
`ghcr.io/goodput-dev/ultrallm:latest`), for example to bench a locally built
gateway.

### Demo Profiles

Built-in profiles for common testing scenarios:

| Profile | TTFT p50 | TTFT p95 | Error Rate | Use Case |
|---------|----------|----------|------------|----------|
| `gpt4-like` | 450ms | 2200ms | 0.2% | Standard testing |
| `gpt4-mini-like` | 180ms | 800ms | 0.1% | Fast response testing |
| `claude3-like` | 800ms | 3500ms | 0.5% | Slow TTFT testing |
| `error-prone` | 500ms | 2000ms | 15% | Error handling testing |
| `high-load` | 300ms | 1500ms | drift | Load drift testing |

### Examples

```bash
# Basic benchmark with LiteLLM
simllm bench --gateway litellm --duration 60s --concurrency 10

# Use Portkey with demo profile
simllm bench --gateway portkey --demo-profile gpt4-like --duration 5m

# ultrallm, using a locally built image
ULTRALLM_IMAGE=ultrallm:local simllm bench --gateway ultrallm --duration 2m

# Custom config from production traces
simllm bench --gateway litellm -f my-profile.yaml --concurrency 50

# High concurrency stress test
simllm bench --gateway litellm --demo-profile high-load -c 100 -d 10m

# Rate-limited test
simllm bench --gateway litellm --rps-limit 50 --duration 2m

# Text mode (no TUI) with JSON export
simllm bench --no-tui --export-json results.json --duration 5m

# Keep containers running for debugging
simllm bench --gateway litellm --keep-alive --duration 1m
```

### TUI Controls

When running in TUI mode (default):

| Key | Action |
|-----|--------|
| `q` / `Esc` | Quit benchmark |
| `p` | Pause/resume |
| `e` | Export results |

### Output

The benchmark displays real-time metrics. Besides the client-side panels, a
**simllm (server side)** panel shows what SimLLM itself reports, polled once a
second from `GET /artifacts/load` (active requests, queue depth, RPS),
`GET /artifacts/summary` (`total_requests`, `uptime_secs`), `GET /metrics`
(injected errors by status code, stream aborts, tokens, mean TTFT and latency)
and `GET /health`. Comparing it with the client side shows what the gateway
added: retries, fallbacks, its own errors and latency. A final server-side
snapshot is printed with the summary and exported under `server`.

```
┌────────────────────────────────────────────────────────────────┐
│ SimLLM Bench v0.1.0    Gateway: LiteLLM    [02:30 / 05:00]    │
├────────────────────────────────────────────────────────────────┤
│ Progress [████████████████████░░░░░░░░░░░░░░░░░░░░░░░░░] 50%  │
├─────────────────────┬──────────────────────────────────────────┤
│ Stats               │ TTFT Latency                             │
│ RPS: 142.3          │ p50: 487ms ████████░░░░░░░░              │
│ Avg RPS: 138.7      │ p95: 2134ms ███████████████░░            │
│                     │ p99: 4521ms ███████████████████          │
│ Active: 10          ├──────────────────────────────────────────┤
│ Total: 8,532        │ Total Latency                            │
│ Success: 99.2%      │ p50: 1247ms ████████████░░░░             │
│ Failed: 68          │ p95: 3892ms █████████████████░           │
├─────────────────────┴──────────────────────────────────────────┤
│ RPS: ▁▂▃▅▆▇█▇▆▅▄▃▂▃▄▅▆▇█▇▆▅▃▂▁▂▃▄▅▆▇█▇▆▅▄▃▂▁▂▃▄▅▆▇█▇▆▅▃      │
├────────────────────────────────────────────────────────────────┤
│ Errors: HTTP 429: 52  |  HTTP 500: 12  |  HTTP 503: 4         │
├────────────────────────────────────────────────────────────────┤
│ [q] Quit   [p] Pause   [e] Export                              │
└────────────────────────────────────────────────────────────────┘
```

### JSON Export Format

```json
{
  "duration_seconds": 300,
  "total_requests": 8532,
  "success_count": 8464,
  "failure_count": 68,
  "success_rate": 99.2,
  "average_rps": 138.7,
  "ttft": {
    "p50_ms": 487,
    "p95_ms": 2134,
    "p99_ms": 4521
  },
  "total_latency": {
    "p50_ms": 1247,
    "p95_ms": 3892,
    "p99_ms": 6234
  },
  "tokens": {
    "p50": 156,
    "p95": 342,
    "p99": 512
  },
  "errors": {
    "HTTP 429": 52,
    "HTTP 500": 12,
    "HTTP 503": 4
  },
  "rps_samples": [138, 142, 145, 139, ...],
  "server": {
    "reachable": true,
    "total_requests": 8540,
    "active_requests": 0,
    "failed_requests": 64,
    "errors_by_code": { "429": 50, "500": 10, "503": 4 },
    "uptime_secs": 312,
    ...
  }
}
```

`server` is omitted when SimLLM could not be reached at the end of the run.

---

## simllm fit

Fit a provider profile from captured trace data (JSON or CSV) and write it as YAML.

```bash
simllm fit [OPTIONS]
```

### Options

| Option | Short | Description | Default |
|--------|-------|-------------|---------|
| `--input` | `-i` | Input trace file (JSON or CSV) | _(required)_ |
| `--output` | `-o` | Output profile file (YAML) | _(required)_ |
| `--model` | | Filter traces by model name | all models |
| `--name` | | Name for the fitted profile | `fitted_profile` |
| `--min-samples` | | Minimum samples required for fitting | `30` |
| `--help` | `-h` | Print help | |

### Examples

```bash
# Fit a profile from a trace dump
simllm fit -i traces.json -o fitted.yaml

# Fit only one model, with a custom profile name
simllm fit -i traces.json -o gpt4.yaml --model gpt-4 --name gpt4_fitted

# Require more samples before fitting
simllm fit -i traces.csv -o fitted.yaml --min-samples 100
```

---

## simllm proxy

Run a capture proxy in front of a real upstream LLM API to record traces for later fitting.
Every path is forwarded with its method, query, headers and body, and response bodies are
streamed back unchanged (SSE, NDJSON and binary). Timing traces are kept for model calls
(OpenAI, Anthropic, Gemini, Bedrock, Cohere and Ollama paths).

```bash
simllm proxy [OPTIONS]
```

### Options

| Option | Short | Description | Default |
|--------|-------|-------------|---------|
| `--upstream` | | Upstream LLM API URL | _(required)_ |
| `--listen` | | Address to listen on | `0.0.0.0:8080` |
| `--output` | `-o` | Output file for captured traces (JSON) | memory only |
| `--api-key` | | API key passed to upstream when the client sends none (env: `LLM_API_KEY`) | |
| `--record` | | Append every exchange to this JSON Lines file, for `simllm serve --replay` | |
| `--help` | `-h` | Print help | |

When `--output` is omitted, traces are kept in memory and retrievable via `GET /proxy/traces`.

### Proxy Endpoints

| Method | Path | Description |
|--------|------|-------------|
| any | `/*` | Forwarded to the upstream |
| `GET` | `/proxy/traces` | Retrieve captured traces |
| `POST` | `/proxy/flush` | Flush traces to the output file |

### Examples

```bash
# Capture to a file
export LLM_API_KEY=sk-...
simllm proxy --upstream https://api.openai.com --output traces.json

# Record whole exchanges, then replay them offline
simllm proxy --upstream https://api.openai.com --record session.jsonl
simllm serve --config simllm.yaml --replay session.jsonl

# Capture in memory and pull traces via the API
simllm proxy --upstream https://api.openai.com --listen 0.0.0.0:8080
curl http://localhost:8080/proxy/traces
```

---

## Environment Variables

SimLLM does not define any `SIMLLM_*` environment variables. The variables that affect the
CLI are:

| Variable | Applies to | Description |
|----------|------------|-------------|
| `RUST_LOG` | all subcommands | Tracing filter (e.g. `info`, `simllm_server=debug`) |
| `RUST_BACKTRACE` | all subcommands | Backtrace verbosity on panic/error |
| `TOKIO_WORKER_THREADS` | all subcommands | Tokio worker-thread count |
| `LLM_API_KEY` | `proxy` | Fallback for `--api-key` |

Server settings are overridden with CLI flags (`--config`, `--listen`, `--storage`), not
environment variables. See [Environment Variables](environment-vars.md) for details.

```bash
# Log level via RUST_LOG
RUST_LOG=debug simllm serve --config config.yaml

# Override config/listen/storage with flags
simllm serve --config override.yaml --listen 0.0.0.0:9000
```

---

## Exit Codes

| Code | Description |
|------|-------------|
| 0 | Success |
| 1 | General error |
| 2 | Configuration error |
| 130 | Interrupted (SIGINT) |
| 143 | Terminated (SIGTERM) |

---

## Signals

### SIGTERM / SIGINT

Graceful shutdown. SimLLM will:

1. Stop accepting new connections
2. Complete in-flight requests (up to 30s)
3. Flush metrics
4. Exit cleanly

```bash
# Graceful shutdown
kill -TERM $(pgrep simllm)

# Or press Ctrl+C in terminal
^C
```

---

## Help Output

```
$ simllm --help
SimLLM - Synthetic LLM provider for gateway testing

Usage: simllm [COMMAND]

Commands:
  serve  Start the SimLLM server
  bench  Run load testing benchmark
  fit    Fit a profile from trace data
  proxy  Run capture proxy to learn from production traffic
  help   Print this message or the help of the given subcommand(s)

Options:
  -h, --help     Print help
  -V, --version  Print version
```

```
$ simllm bench --help
Run load testing benchmark

Usage: simllm bench [OPTIONS]

Options:
      --gateway <GATEWAY>        Gateway to use for testing [default: litellm]
  -d, --duration <DURATION>      Test duration [default: 60s]
  -c, --concurrency <N>          Number of concurrent connections [default: 10]
      --rps-limit <RPS>          Maximum requests per second [default: 0]
      --ramp-up <DURATION>       Ramp-up time for concurrency [default: 5s]
      --demo-profile <PROFILE>   Use built-in demo profile
  -f, --config <FILE>            Custom SimLLM config file
  -m, --model <MODEL>            Model name to use [default: gpt-4]
      --project-name <NAME>      Docker Compose project name [default: simllm-bench]
      --keep-alive               Keep containers running after test
      --pull                     Pull latest images before running
      --no-tui                   Disable TUI, output to stdout
      --export-json <FILE>       Export results to JSON file
  -v, --verbose                  Verbose logging
  -h, --help                     Print help
```

---

## Troubleshooting

### Docker Not Found (bench command)

```bash
$ simllm bench --gateway litellm
Error: Docker compose failed: docker: command not found

# Fix: Install Docker
curl -fsSL https://get.docker.com | sh
```

### Port Already in Use

```bash
$ simllm serve --config config.yaml
Error: Failed to bind to 0.0.0.0:8080: Address already in use

# Fix: Use different port
simllm serve -c config.yaml --listen 0.0.0.0:8081

# Or find and kill existing process
lsof -i :8080
```

### Config Parse Error

```bash
$ simllm serve --config config.yaml
Error: Failed to parse config: expected mapping at line 5

# Fix: Validate YAML syntax
cat -n config.yaml | head -10
```

### Gateway Health Check Timeout (bench command)

```bash
$ simllm bench --gateway litellm
Error: Timeout waiting for services to be healthy

# Fix: Check Docker logs
docker compose -p simllm-bench logs

# Or increase start timeout by checking container status
docker ps -a
```
