# Load Testing

Using SimLLM with load testing tools.

## Overview

SimLLM is ideal for load testing LLM applications because it:

- **Doesn't hit real APIs**: No rate limits or costs
- **Simulates realistic behavior**: Proper latencies and streaming
- **Supports high concurrency**: Handle thousands of requests
- **Provides load-aware drift**: Behavior degrades realistically under load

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

### High Throughput Config

```yaml
# load-test-config.yaml
server:
  listen: 0.0.0.0:8080
  # No seed for realistic variance

profiles:
  - name: gpt-4o
    latency:
      ttft:
        base:
          type: lognormal
          p50_ms: 200
          p95_ms: 500
        under_load:
          rps_threshold: 100
          type: lognormal
          p50_ms: 500
          p95_ms: 2000
      itl:
        base:
          type: lognormal
          p50_ms: 30
          p95_ms: 80
        under_load:
          rps_threshold: 100
          type: lognormal
          p50_ms: 60
          p95_ms: 150

    tokens:
      output:
        type: lognormal
        p50: 100
        p95: 300

    errors:
      rate_limit:
        base_rate: 0.01
        under_load:
          rps_threshold: 80
          rate: 0.10
      server_error:
        rate: 0.001
```

### Stress Test Config

```yaml
# stress-test-config.yaml
profiles:
  - name: stress-model
    latency:
      ttft:
        base:
          type: lognormal
          p50_ms: 100
          p95_ms: 200
        under_load:
          rps_threshold: 50
          type: lognormal
          p50_ms: 2000
          p95_ms: 10000

    errors:
      rate_limit:
        under_load:
          rps_threshold: 50
          rate: 0.50
      timeout:
        under_load:
          rps_threshold: 100
          rate: 0.20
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
