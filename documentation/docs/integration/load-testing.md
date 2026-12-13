# Load Testing

Using SimLLM with load testing tools.

## Overview

SimLLM is ideal for load testing LLM applications because it:

- **Doesn't hit real APIs**: No rate limits or costs
- **Simulates realistic behavior**: Proper latencies and streaming
- **Supports high concurrency**: Handle thousands of requests
- **Provides load-aware drift**: Behavior degrades realistically under load

SimLLM ships its own load generator, `simllm-traffic`, which models realistic
user behavior (personas, think time, multi-turn sessions). Use it as the primary
tool for gateway load testing; generic HTTP tools (k6, Locust, Artillery, wrk)
are also covered below for raw throughput tests.

## simllm-traffic (Native Generator)

`simllm-traffic` is a separate binary in the workspace
(`crates/simllm-traffic`). It drives traffic through a gateway and renders a live
TUI dashboard with per-model stats and gateway health.

```bash
cargo build --release      # produces target/release/simllm-traffic
```

### CLI Usage

```bash
# Run a config against a running gateway
simllm-traffic --config traffic.yaml --gateway-url http://localhost:4000

# Run a built-in scenario for a set duration
simllm-traffic --config traffic.yaml --scenario load-spike --duration 10m

# Live TUI dashboard
simllm-traffic --config traffic.yaml --tui

# Reproducible run + JSON export
simllm-traffic --config traffic.yaml --seed 42 --export-json results.json
```

### Options

| Flag | Description | Default |
|------|-------------|---------|
| `-c, --config` | Configuration file | `traffic.yaml` |
| `--gateway-url` | Gateway URL (overrides config) | from config |
| `--scenario` | Scenario name (built-in or from config) | from config |
| `--duration` | Scenario duration (e.g. `5m`, `1h`) | from config |
| `--tui` | Enable the TUI dashboard | off |
| `--no-autostart` | Connect to existing services (don't auto-start) | off |
| `--setup` | Set up the Python venv and install LiteLLM | off |
| `--export-json` | Export results to a JSON file | — |
| `--seed` | Random seed for reproducibility | from config |
| `--prometheus-port` | Port for the generator's Prometheus metrics (`0` = any free port) | config, else `9091` |
| `--prometheus-host` | Address the metrics listener binds to | `127.0.0.1` |
| `--no-prometheus` | Don't start the metrics listener | off |
| `--gateway-pid` | PID of an external gateway to monitor | — |

### Traffic Config

```yaml
# traffic.yaml
seed: 42

gateway:
  gateway_type: litellm          # or ultrallm, direct, custom
  url: "http://localhost:4000"
  # api_key: sk-...              # sent as a Bearer token (litellm, ultrallm)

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
    prompt_categories: [coding, debugging]
    session:
      turns: { dist: negbin, mean: 4, dispersion: 0.5 }

model_selection:
  models:
    - { name: "gpt-4", weight: 0.5 }
    - { name: "gpt-4o-mini", weight: 0.3 }
    - { name: "claude-3-sonnet", weight: 0.2 }

scenario:
  name: steady-state
  duration: 5m
  warmup: 30s

monitoring:
  prometheus:
    enabled: true
    port: 9091
```

### Built-in Scenarios

| Scenario | Description |
|----------|-------------|
| `steady-state` | The configured users for the whole run |
| `ramp-up` | 10% of the configured users, linear ramp to 100%, then sustained |
| `load-spike` | Warmup, baseline, 3x the users, recovery |
| `fallback-test` | Steady load; its `model_failure` events are logged, not applied (configure failures in simllm) |
| `routing-stress` | 15 RPS paced arrivals, ramped in and down to 5 RPS at the end |

Phases set `target_rps` (paced arrivals; users are added when all are busy, up to
`max_users`), `target_concurrency` or `load_factor` (active users), and `ramp`
(`linear`, `exponential`, `step_function`). The timeline (`warmup`, phases,
`cooldown`) is scaled to `--duration`. Personas' `behavior.retry` and
`behavior.abandon_rate` are applied. See
[`docs/traffic-and-demo.md`](https://github.com/goodput-dev/simllm/blob/main/docs/traffic-and-demo.md)
for the full semantics.

The generator also serves its own metrics at `http://127.0.0.1:9091/metrics`
(`simllm_traffic_*`, plus `simllm_gateway_memory_bytes`,
`simllm_gateway_cpu_percent`, `simllm_gateway_threads` and
`simllm_gateway_open_fds` for the process given with `--gateway-pid`) for
correlating client-side load with gateway health.

### Full Demo Stack

The fastest way to see it end-to-end is the demo scripts, which build the
binaries, set up LiteLLM, and run SimLLM + gateway + traffic together:

```bash
./scripts/setup-demo.sh
./scripts/run-demo.sh --tui --scenario load-spike --duration 10m
```

## k6

[k6](https://k6.io) is a popular load testing tool with excellent JavaScript scripting.

### Basic Load Test

```javascript
// load-test.js
import http from 'k6/http';
import { check, sleep } from 'k6';

export const options = {
  vus: 10,
  duration: '60s',
};

export default function () {
  const payload = JSON.stringify({
    model: 'gpt-4o',
    messages: [
      { role: 'user', content: 'Hello, how are you?' }
    ],
    max_tokens: 100
  });

  const params = {
    headers: {
      'Content-Type': 'application/json',
      'Authorization': 'Bearer test-key',
    },
  };

  const res = http.post('http://localhost:8080/v1/chat/completions', payload, params);

  check(res, {
    'status is 200': (r) => r.status === 200,
    'has choices': (r) => JSON.parse(r.body).choices.length > 0,
  });

  sleep(1);
}
```

### Streaming Load Test

```javascript
// streaming-load-test.js
import http from 'k6/http';
import { check } from 'k6';

export const options = {
  vus: 50,
  duration: '120s',
};

export default function () {
  const payload = JSON.stringify({
    model: 'gpt-4o',
    messages: [{ role: 'user', content: 'Write a short story.' }],
    stream: true,
    max_tokens: 200
  });

  const params = {
    headers: {
      'Content-Type': 'application/json',
    },
    timeout: '60s',
  };

  const res = http.post('http://localhost:8080/v1/chat/completions', payload, params);

  check(res, {
    'status is 200': (r) => r.status === 200,
    'is streaming': (r) => r.body.includes('data:'),
    'has done marker': (r) => r.body.includes('[DONE]'),
  });
}
```

### Ramping Load Test

```javascript
// ramp-test.js
export const options = {
  stages: [
    { duration: '30s', target: 10 },   // Ramp up to 10 VUs
    { duration: '1m', target: 50 },    // Ramp up to 50 VUs
    { duration: '2m', target: 100 },   // Ramp up to 100 VUs
    { duration: '1m', target: 100 },   // Stay at 100 VUs
    { duration: '30s', target: 0 },    // Ramp down
  ],
  thresholds: {
    http_req_duration: ['p(95)<5000'],  // 95% under 5s
    http_req_failed: ['rate<0.05'],      // Error rate under 5%
  },
};
```

### k6 with Metrics

```javascript
// metrics-test.js
import http from 'k6/http';
import { Trend, Counter, Rate } from 'k6/metrics';

const ttft = new Trend('ttft_ms');
const tokens = new Counter('total_tokens');
const errorRate = new Rate('error_rate');

export default function () {
  const start = Date.now();

  const res = http.post(
    'http://localhost:8080/v1/chat/completions',
    JSON.stringify({
      model: 'gpt-4o',
      messages: [{ role: 'user', content: 'Hello' }]
    }),
    { headers: { 'Content-Type': 'application/json' } }
  );

  if (res.status === 200) {
    const body = JSON.parse(res.body);
    ttft.add(Date.now() - start);
    tokens.add(body.usage.total_tokens);
    errorRate.add(0);
  } else {
    errorRate.add(1);
  }
}
```

## Locust

[Locust](https://locust.io) is a Python-based load testing framework.

### Basic Locust Test

```python
# locustfile.py
from locust import HttpUser, task, between

class LLMUser(HttpUser):
    wait_time = between(1, 3)
    host = "http://localhost:8080"

    @task
    def chat_completion(self):
        self.client.post(
            "/v1/chat/completions",
            json={
                "model": "gpt-4o",
                "messages": [{"role": "user", "content": "Hello!"}],
                "max_tokens": 100
            },
            headers={"Content-Type": "application/json"}
        )

    @task(2)  # 2x weight
    def streaming_chat(self):
        with self.client.post(
            "/v1/chat/completions",
            json={
                "model": "gpt-4o",
                "messages": [{"role": "user", "content": "Tell me a story"}],
                "stream": True,
                "max_tokens": 200
            },
            headers={"Content-Type": "application/json"},
            stream=True,
            catch_response=True
        ) as response:
            # Process streaming response
            content = b""
            for chunk in response.iter_content(chunk_size=1024):
                content += chunk
            if b"[DONE]" in content:
                response.success()
            else:
                response.failure("Stream incomplete")
```

### Running Locust

```bash
# Web UI mode
locust -f locustfile.py

# Headless mode
locust -f locustfile.py --headless -u 100 -r 10 --run-time 5m
```

### Locust with Custom Metrics

```python
# locustfile.py
from locust import HttpUser, task, events
import time

class LLMUser(HttpUser):
    @task
    def chat_completion(self):
        start = time.time()

        response = self.client.post(
            "/v1/chat/completions",
            json={
                "model": "gpt-4o",
                "messages": [{"role": "user", "content": "Hello"}]
            }
        )

        if response.status_code == 200:
            data = response.json()
            ttft = (time.time() - start) * 1000

            events.request.fire(
                request_type="TTFT",
                name="Time to First Token",
                response_time=ttft,
                response_length=0,
                exception=None,
                context={}
            )
```

## Artillery

[Artillery](https://artillery.io) is a modern load testing toolkit.

### Basic Artillery Test

```yaml
# artillery-config.yml
config:
  target: "http://localhost:8080"
  phases:
    - duration: 60
      arrivalRate: 10
      name: "Warm up"
    - duration: 120
      arrivalRate: 50
      name: "Ramp up"
    - duration: 180
      arrivalRate: 100
      name: "Sustained load"

scenarios:
  - name: "Chat completion"
    flow:
      - post:
          url: "/v1/chat/completions"
          headers:
            Content-Type: "application/json"
          json:
            model: "gpt-4o"
            messages:
              - role: "user"
                content: "Hello, how are you?"
            max_tokens: 100
          expect:
            - statusCode: 200
```

### Running Artillery

```bash
artillery run artillery-config.yml
artillery run artillery-config.yml --output report.json
artillery report report.json
```

## wrk

[wrk](https://github.com/wg/wrk) is a high-performance HTTP benchmarking tool.

### Basic wrk Test

```lua
-- chat.lua
wrk.method = "POST"
wrk.headers["Content-Type"] = "application/json"
wrk.body = [[{
  "model": "gpt-4o",
  "messages": [{"role": "user", "content": "Hello"}],
  "max_tokens": 50
}]]
```

```bash
wrk -t12 -c400 -d60s -s chat.lua http://localhost:8080/v1/chat/completions
```

## SimLLM Configuration for Load Testing

Load-aware behavior is expressed with a `drift` block on a distribution (or on
an error probability), keyed on a `signal` (`rps` or `queue_depth`) and a list of
interpolation `points`. `add_ms` increases latency; `prob_add` increases an
error probability.

### High Throughput Config

```yaml
# load-test-config.yaml
server:
  listen: 0.0.0.0:8080
  # Omit seed for realistic variance

profiles:
  - name: gpt-4o
    protocol: openai
    latency:
      ttft_ms:
        dist: lognormal
        p50: 200
        p95: 500
        drift:
          signal: rps
          points:
            - { at: 0,   add_ms: 0 }
            - { at: 100, add_ms: 800 }
      itl_ms:
        dist: normal_pos
        mean: 30
        jitter_pct: 35
    tokens:
      output_len_tokens:
        dist: negbin
        mean: 100
        dispersion: 0.4
    errors:
      http:
        429:
          base_prob: 0.01
          drift:
            signal: rps
            points:
              - { at: 0,  prob_add: 0 }
              - { at: 80, prob_add: 0.10 }
        500:
          base_prob: 0.001
```

### Stress Test Config

```yaml
# stress-test-config.yaml
profiles:
  - name: stress-model
    protocol: openai
    latency:
      ttft_ms:
        dist: lognormal
        p50: 100
        p95: 200
        drift:
          signal: rps
          points:
            - { at: 0,  add_ms: 0 }
            - { at: 50, add_ms: 5000 }
      itl_ms:
        dist: normal_pos
        mean: 30
        jitter_pct: 30
    tokens:
      output_len_tokens: { dist: negbin, mean: 100, dispersion: 0.4 }
    errors:
      http:
        429:
          base_prob: 0.0
          drift:
            signal: rps
            points:
              - { at: 0,  prob_add: 0 }
              - { at: 50, prob_add: 0.50 }
```

## Monitoring During Load Tests

### Real-time Metrics

```bash
# Watch RPS and latency
watch -n 1 'curl -s http://localhost:8080/artifacts/load | jq'
```

### Prometheus Queries

```promql
# Request rate
rate(simllm_requests_total[1m])

# P95 TTFT during test
histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[1m]))

# Error rate
rate(simllm_errors_total[1m]) / rate(simllm_requests_total[1m])

# Active requests
simllm_active_requests
```

### Grafana Dashboard

Create a dashboard with:

1. **Request Rate** - `rate(simllm_requests_total[1m])`
2. **TTFT P50/P95** - Histogram quantiles
3. **Error Rate** - Error percentage
4. **Active Requests** - Concurrent requests gauge
5. **Token Throughput** - `rate(simllm_tokens_out_total[1m])`

## Load Test Scenarios

### 1. Baseline Performance

```yaml
# Find maximum throughput with acceptable latency
# Start low, increase until p95 > SLA

k6 run --vus 10 --duration 5m baseline.js
k6 run --vus 50 --duration 5m baseline.js
k6 run --vus 100 --duration 5m baseline.js
```

### 2. Spike Testing

```javascript
export const options = {
  stages: [
    { duration: '1m', target: 10 },
    { duration: '10s', target: 200 },  // Sudden spike
    { duration: '1m', target: 200 },
    { duration: '10s', target: 10 },   // Sudden drop
    { duration: '1m', target: 10 },
  ],
};
```

### 3. Endurance Testing

```javascript
export const options = {
  vus: 50,
  duration: '4h',  // Long duration
  thresholds: {
    http_req_duration: ['p(95)<3000'],
    http_req_failed: ['rate<0.02'],
  },
};
```

### 4. Breakpoint Testing

```javascript
export const options = {
  executor: 'ramping-arrival-rate',
  startRate: 10,
  timeUnit: '1s',
  preAllocatedVUs: 500,
  stages: [
    { target: 500, duration: '10m' },  // Ramp until break
  ],
};
```

## Analyzing Results

### Key Metrics to Watch

| Metric | Good | Warning | Critical |
|--------|------|---------|----------|
| P95 TTFT | < 1s | 1-3s | > 3s |
| Error Rate | < 1% | 1-5% | > 5% |
| Throughput | Stable | Declining | Erratic |

### Post-Test Analysis

```bash
# Collect final summary
curl http://localhost:8080/artifacts/summary > final-summary.json

# Export Prometheus data
curl 'http://prometheus:9090/api/v1/query_range?query=simllm_requests_total&start=...'
```

### Report Generation

```python
# generate_report.py
import json
import matplotlib.pyplot as plt

# Load k6 results
with open('k6-results.json') as f:
    results = json.load(f)

# Plot latency distribution
plt.figure(figsize=(10, 6))
plt.hist(results['metrics']['http_req_duration']['values'], bins=50)
plt.xlabel('Latency (ms)')
plt.ylabel('Frequency')
plt.title('Request Latency Distribution')
plt.savefig('latency-distribution.png')
```

## Best Practices

1. **Warm up first**: Run a short warm-up before measuring
2. **Use realistic patterns**: Vary message sizes and types
3. **Monitor SimLLM metrics**: Compare with your application metrics
4. **Test load drift**: Verify behavior degrades as expected
5. **Save results**: Keep historical data for comparison
6. **Test error handling**: Include error scenarios in load tests
7. **Validate streaming**: Ensure SSE works under load
