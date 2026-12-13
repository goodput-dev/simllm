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
a gateway, set `gateway_type: litellm`, `ultrallm` (or `custom`) and point `url` at it; see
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
| `--prometheus-port` | Port for the generator's own Prometheus metrics; `0` picks a free port | config, else `9091` |
| `--prometheus-host` | Address the metrics listener binds to | `127.0.0.1` |
| `--no-prometheus` | Don't start the metrics listener | off |
| `--gateway-pid` | PID of the gateway (or simllm) process to watch for CPU, memory, threads and FDs | none |
| `--export-json` | Write final results (counts incl. `retry_count`, `abandoned_count`, `dropped_arrivals`; latency and TTFT percentiles; errors by code; requests by model) to JSON | none |

### Scenarios and phases

A scenario shapes load over the run. Its timeline is `warmup`, then each phase in
order, then `cooldown`; the whole timeline is stretched or compressed to the run's
duration (the scenario's `duration`, or `--duration`), so `--scenario load-spike
--duration 2m` keeps the spike, just shorter. A scenario without phases runs the
configured users for the whole run.

Each phase sets one or both of:

- **`target_rps`**: new turns start at this rate (open loop). A turn goes to a user
  who has finished their think time; when every user is busy, the generator adds a
  user (same persona mix as the config) up to `max_users` (scenario field, default
  1000). Arrivals that find no user even then are counted as `dropped_arrivals`.
  Retries are on top of the target rate.
- **`target_concurrency`** (absolute) or **`load_factor`** (relative to the personas'
  total `concurrent_users`): without `target_rps`, how many users are active (each
  sends, thinks, sends again); with `target_rps`, the most users that may serve the
  rate.

`ramp: { ramp_type: linear | exponential | { step_function: { steps: N } }, duration }`
moves from the previous phase's targets (zero for the first phase) to this phase's
over the ramp duration. `warmup` ramps linearly from zero to the first phase's
targets, `cooldown` from the last phase's targets to zero. Requests during warmup
and cooldown are counted in the results.

`events` run on the same (scaled) clock: `{ type: spike, multiplier }` multiplies the
target rate (or the active users in phases without one) for the event's `duration`;
`{ type: pause }` stops new turns until its `duration` ends or a `{ type: resume }`
event. `{ type: model_failure }` is **not applied**: the generator cannot make the
server fail, so it logs a warning; configure the failure on the simllm side
(fault profiles, `errors`) instead.

```yaml
scenario:
  name: spike-test
  duration: 10m
  warmup: 30s
  phases:
    - { name: baseline, duration: 4m, load_factor: 1.0 }
    - name: spike
      duration: 2m
      target_rps: 40
      ramp: { ramp_type: linear, duration: 20s }
    - { name: recovery, duration: 4m, load_factor: 1.0 }
  events:
    - { at: 9m, event: { type: pause }, duration: 15s }
```

The built-in scenarios are defined in
[`crates/simllm-traffic/src/scenario/builtin.rs`](../crates/simllm-traffic/src/scenario/builtin.rs):

| Scenario | Default length | Shape |
|---|---|---|
| `steady-state` | 10m | The configured users for the whole run (the default when no scenario is set) |
| `ramp-up` | 15m | 10% of the configured users, linear ramp to 100% over 10m, 5m sustained |
| `load-spike` | 15m | 1m warmup, 5m baseline, 2m at 3x the users (30s ramp), 8m recovery (1m ramp) |
| `fallback-test` | 10m | Steady load plus two `model_failure` events, which are logged, not applied |
| `routing-stress` | 5m | 15 RPS (30s ramp from zero), held 4m, then down to 5 RPS |

`--scenario` takes a built-in name or the name of the config's own scenario.

### User behaviour: retries and abandonment

`behavior.retry` (`max_retries`, default 3; `retry_on`, default `[429, 500, 502, 503,
504]`; `backoff`: `exponential` from `backoff_base_ms` (default 1000) doubling up to
30 s, `{ type: linear, increment_secs }` or `{ type: fixed, delay_secs }`) resends a
failed turn with the same prompt and model. Every attempt is a request in the results
(its error shows under errors by code); `retry_count` counts the resends. Connection
and mid-stream errors carry no status code and are not retried. Set `max_retries: 0`
to turn retries off.

`behavior.abandon_rate` is the probability that a user stops reading a streamed reply:
after a uniformly random number of content chunks (1 to half of `max_tokens`) the user
closes the stream. Abandoned requests count as successes and in `abandoned_count`; their
TTFT is recorded, their total latency is not.

### Metrics endpoint

The generator serves its own metrics in Prometheus text format at
`http://127.0.0.1:9091/metrics` (`--prometheus-port`, `--prometheus-host`;
`monitoring.prometheus` in the config; `--no-prometheus` or `enabled: false` to turn it
off; an explicit `--prometheus-port` turns it on). If the port is taken, the run goes on
without it and logs a warning. Series:

| Metric | Type |
|---|---|
| `simllm_traffic_requests_total{model}` | counter |
| `simllm_traffic_success_total` | counter |
| `simllm_traffic_errors_total{code}` (`code="none"`: connection or stream error) | counter |
| `simllm_traffic_retries_total`, `simllm_traffic_abandoned_total`, `simllm_traffic_dropped_arrivals_total` | counter |
| `simllm_traffic_in_flight`, `simllm_traffic_rps` (10 s window), `simllm_traffic_tokens_per_second` | gauge |
| `simllm_traffic_active_users`, `simllm_traffic_target_rps` (paced phases only), `simllm_traffic_paused`, `simllm_traffic_phase_info{phase}` | gauge |
| `simllm_traffic_latency_seconds`, `simllm_traffic_ttft_seconds` (quantiles 0.5, 0.95, 0.99) | summary |
| `simllm_gateway_memory_bytes`, `simllm_gateway_cpu_percent`, `simllm_gateway_threads`, `simllm_gateway_open_fds` (with `--gateway-pid`) | gauge |

### Dashboard

With `--tui` the generator shows: scenario progress; the current phase and its target
(RPS or closed loop), RPS, active users, in-flight requests, success rate, TTFT and
latency percentiles, tokens/s, retries, abandoned streams and dropped arrivals;
per-model request counts and errors; process stats for the watched PID, in a panel
titled by the target (`Process: direct @ 127.0.0.1:8080`, `Process: LiteLLM @ ...`);
an RPS sparkline; and errors by HTTP code. The dashboard closes when the run ends.
Keys: `q` (or Ctrl+C) quit, `p` pause/resume new turns, `e` write the results JSON
(to the `--export-json` path, else `simllm-traffic-results.json`).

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

`simllm bench` brings up simllm and a gateway (LiteLLM, Portkey or ultrallm) with Docker
Compose, runs a load test with a dashboard, and tears the stack down. It needs Docker.
Run `simllm bench --help` for options (`--gateway`, `--duration`, `--concurrency`,
`--rps-limit`, `--demo-profile`, `--export-json`, `--no-tui`, ...). Compose templates are in
[`docker/templates/`](../docker/templates/).

- **LiteLLM** and **ultrallm** get a generated `model_list` routing the bench models to
  `http://simllm:8080/v1`. ultrallm gets a random `MASTER_KEY` and `JWT_SECRET` per run.
- **Portkey** (open source) has no routing config: each request carries
  `x-portkey-provider: openai` and `x-portkey-custom-host: http://simllm:8080/v1`, and the
  container is started with `TRUSTED_CUSTOM_HOSTS=simllm`.
- Images: `SIMLLM_IMAGE`, `LITELLM_IMAGE`, `PORTKEY_IMAGE`, `ULTRALLM_IMAGE` override the
  defaults.
- The **simllm (server side)** panel polls simllm's `/artifacts/load`, `/artifacts/summary`,
  `/metrics` and `/health`; the final snapshot goes into the summary and the JSON export
  (`server`).

## Troubleshooting

- **Port in use:** pass `--listen 127.0.0.1:<port>` to `simllm serve`.
- **Traffic generator cannot connect:** check `curl <url>/health` against simllm, or the
  gateway's own health route; with `gateway_type: litellm` the generator checks LiteLLM's health
  endpoint, with `gateway_type: ultrallm` it checks `/health`.
- **Verbose logs:** `RUST_LOG=debug simllm serve ...`, `RUST_LOG=simllm_traffic=debug simllm-traffic ...`.
