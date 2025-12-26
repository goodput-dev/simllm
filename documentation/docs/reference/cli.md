# CLI Reference

Command-line interface for SimLLM.

## Synopsis

```bash
simllm [COMMAND] [OPTIONS]
```

SimLLM uses subcommands for different operations:

| Command | Description |
|---------|-------------|
| `serve` | Start the SimLLM server (default) |
| `bench` | Run load testing benchmark |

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
| `--gateway` | | Gateway to test (`litellm`, `portkey`) | `litellm` |
| `--duration` | `-d` | Test duration (e.g., "30s", "5m", "1h") | `60s` |
| `--concurrency` | `-c` | Number of concurrent connections | `10` |
| `--rps-limit` | | Maximum requests per second (0 = unlimited) | `0` |
| `--ramp-up` | | Ramp-up time for concurrency | `5s` |
| `--demo-profile` | | Use built-in demo profile | |
| `--config` | `-f` | Custom SimLLM config file | |
| `--model` | `-m` | Model name to use in requests | `gpt-4` |
| `--project-name` | | Docker Compose project name | `simllm-bench` |
| `--keep-alive` | | Keep containers running after test | `false` |
| `--pull` | | Pull latest images before running | `false` |
| `--no-tui` | | Disable TUI, output to stdout | `false` |
| `--export-json` | | Export results to JSON file | |
| `--verbose` | `-v` | Verbose logging | `false` |
| `--help` | `-h` | Print help | |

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

The benchmark displays real-time metrics:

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
  "rps_samples": [138, 142, 145, 139, ...]
}
```

---

## Environment Variables

| Variable | CLI Option | Description |
|----------|------------|-------------|
| `SIMLLM_CONFIG` | `--config` | Config file path |
| `SIMLLM_LISTEN` | `--listen` | Listen address |
| `SIMLLM_STORAGE` | `--storage` | Storage path |
| `RUST_LOG` | | Log level (error, warn, info, debug, trace) |

CLI options take precedence over environment variables.

```bash
# Using environment variables
export SIMLLM_CONFIG=/etc/simllm/config.yaml
export RUST_LOG=info
simllm serve

# CLI overrides environment
export SIMLLM_CONFIG=default.yaml
simllm serve --config override.yaml  # Uses override.yaml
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
