# Traffic generator and gateway demo stack

This page holds the long-form material that used to live in the README: the
`simllm-traffic` load generator, its dashboard, and the LiteLLM demo stack.

![simllm-traffic dashboard](assets/traffic-tui.png)

## simllm-traffic

`simllm-traffic` simulates users rather than a flat request rate. Each persona
has a number of concurrent users, think time between turns, multi-turn sessions,
retry behaviour and prompt categories. Requests are spread over models by weight.

```bash
cargo build --release --bins

# talk to simllm directly, no gateway in between
./target/release/simllm serve --config examples/demo/simllm.yaml &
./target/release/simllm-traffic -c scripts/screenshots/traffic-direct.yaml \
  --gateway-url http://127.0.0.1:8080 --duration 1m --tui
```

`scripts/screenshots/traffic-direct.yaml` uses `gateway_type: direct`. To go through
a gateway, set `gateway_type: litellm` (or `custom`) and point `url` at it; see
[`examples/demo/traffic.yaml`](../examples/demo/traffic.yaml) for a fully commented config.

### Options

| Flag | Description | Default |
|---|---|---|
| `-c, --config` | Traffic configuration file | `traffic.yaml` |
| `--gateway-url` | Gateway URL (overrides config, disables auto-start) | from config |
| `--scenario` | Built-in scenario name | from config |
| `--duration` | Scenario duration, e.g. `30s`, `5m`, `1h` | from scenario |
| `--tui` | Show the ratatui dashboard | off |
| `--no-autostart` | Connect to already-running services | off |
| `--setup` | Create the Python venv and install LiteLLM (needs `auto_start.python_venv`) | off |
| `--seed` | Random seed | from config |
| `--prometheus-port` | Port for the generator's own metrics | `9091` |
| `--gateway-pid` | PID of the gateway (or simllm) process to watch for CPU, memory, threads and FDs | none |
| `--export-json` | Write final results (counts, latency and TTFT percentiles, errors by code, requests by model) to JSON | none |

### Built-in scenarios

Defined in [`crates/simllm-traffic/src/scenario/builtin.rs`](../crates/simllm-traffic/src/scenario/builtin.rs).

| Scenario | Shape |
|---|---|
| `steady-state` | Constant load, 10 minutes |
| `ramp-up` | Linear ramp over 10 minutes, then 5 minutes sustained |
| `load-spike` | Baseline, a short spike, then recovery |
| `fallback-test` | Normal load with failure injection, to exercise gateway fallbacks |
| `routing-stress` | Ramp, high-concurrency stress phase, cooldown |

`--duration` overrides the scenario's total length.

### Dashboard

With `--tui` the generator shows: scenario progress; RPS, users, in-flight requests,
success rate, TTFT and latency percentiles and tokens/s; per-model request counts and
errors; process stats for the watched PID; an RPS sparkline; and errors by HTTP code.
Keys: `q` quit, `p` pause, `e` export.

## LiteLLM demo stack

The scripts in `scripts/` run simllm behind a local LiteLLM proxy and drive it with
`simllm-traffic`. They need Python 3 for LiteLLM.

```bash
./scripts/setup-demo.sh          # creates .venv-demo, installs LiteLLM, builds binaries
./scripts/run-demo.sh --tui      # simllm + LiteLLM + traffic generator
./scripts/run-demo.sh --scenario load-spike --duration 10m
```

`run-demo.sh` options: `--scenario`, `--duration`, `--tui`, `--workers`, `--gateway`,
`--traffic-config`, `--simllm-port`, `--litellm-port`, `--prometheus-port`.
Configs live in [`examples/demo/`](../examples/demo/): `simllm.yaml` (profiles `gpt-4`,
`gpt-4o-mini`, `claude-3-sonnet`, `error-prone`, `high-load`), `litellm_config.yaml`
(routing, retries, fallbacks such as `gpt-4 → gpt-4o-mini → claude-3-sonnet`),
`traffic.yaml` and `traffic-stress.yaml`.

Model names in the gateway config must match simllm profile names exactly. A request for
an unknown model is served by the first profile in the config.

## simllm bench

`simllm bench` brings up simllm and a gateway (LiteLLM or Portkey) with Docker Compose,
runs a load test with a dashboard, and tears the stack down. It needs Docker.
Run `simllm bench --help` for options (`--gateway`, `--duration`, `--concurrency`,
`--rps-limit`, `--demo-profile`, `--export-json`, `--no-tui`, ...). Compose templates are in
[`docker/templates/`](../docker/templates/).

## Troubleshooting

- **Port in use:** pass `--listen 127.0.0.1:<port>` to `simllm serve`.
- **Traffic generator cannot connect:** check `curl <url>/health` against simllm, or the
  gateway's own health route; with `gateway_type: litellm` the generator checks LiteLLM's health endpoint.
- **Verbose logs:** `RUST_LOG=debug simllm serve ...`, `RUST_LOG=simllm_traffic=debug simllm-traffic ...`.
