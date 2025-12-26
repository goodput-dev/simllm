# Gateway Integration

Using SimLLM with LLM gateways and proxies.

## Overview

SimLLM is designed to test LLM gateways - proxy layers that add features like load balancing, caching, retries, and fallbacks. By simulating realistic provider behavior, you can thoroughly test your gateway configuration.

## LiteLLM

[LiteLLM](https://github.com/BerriAI/litellm) is a popular LLM proxy that provides a unified interface to multiple providers.

### Basic Setup

```yaml
# litellm_config.yaml
model_list:
  - model_name: gpt-4o
    litellm_params:
      model: openai/gpt-4o
      api_base: http://simllm:8080/v1
      api_key: anything

  - model_name: gpt-4o-mini
    litellm_params:
      model: openai/gpt-4o-mini
      api_base: http://simllm:8080/v1
      api_key: anything
```

### Docker Compose

```yaml
services:
  simllm:
    image: simllm/simllm:latest
    ports:
      - "8080:8080"
    volumes:
      - ./simllm-config.yaml:/config.yaml
    command: ["--config", "/config.yaml"]

  litellm:
    image: ghcr.io/berriai/litellm:main-latest
    ports:
      - "4000:4000"
    volumes:
      - ./litellm_config.yaml:/app/config.yaml
    command: ["--config", "/app/config.yaml"]
    depends_on:
      - simllm
```

### Testing LiteLLM Features

#### Fallback Testing

```yaml
# simllm-config.yaml
profiles:
  - name: primary-model
    errors:
      rate_limit:
        rate: 0.50    # 50% rate limited

  - name: fallback-model
    errors: {}        # Always succeeds

# litellm_config.yaml
model_list:
  - model_name: gpt-4o
    litellm_params:
      model: openai/primary-model
      api_base: http://simllm:8080/v1
      api_key: anything

router_settings:
  routing_strategy: simple-shuffle
  num_retries: 2
  fallbacks:
    - model_name: gpt-4o
      fallback:
        - model_name: gpt-4o-fallback
          litellm_params:
            model: openai/fallback-model
            api_base: http://simllm:8080/v1
```

#### Retry Testing

```yaml
# simllm-config.yaml
profiles:
  - name: flaky-model
    errors:
      server_error:
        rate: 0.30    # 30% 500 errors

# litellm_config.yaml
router_settings:
  num_retries: 3
  retry_after: 1
```

#### Timeout Testing

```yaml
# simllm-config.yaml
profiles:
  - name: slow-model
    latency:
      ttft:
        type: lognormal
        p50_ms: 5000
        p95_ms: 15000

# litellm_config.yaml
litellm_settings:
  request_timeout: 10  # 10 second timeout
```

## Portkey

[Portkey](https://portkey.ai) is an AI gateway with advanced routing features.

### Configuration

```javascript
// portkey-config.js
const Portkey = require('portkey-ai');

const portkey = new Portkey({
  provider: "openai",
  customHost: "http://simllm:8080/v1",
  apiKey: "anything"
});
```

### Testing Portkey Features

#### Load Balancing

```yaml
# simllm-config.yaml with multiple profiles
profiles:
  - name: region-us
    latency:
      ttft:
        type: lognormal
        p50_ms: 100
        p95_ms: 200

  - name: region-eu
    latency:
      ttft:
        type: lognormal
        p50_ms: 150
        p95_ms: 300
```

#### Caching

```yaml
# Use deterministic responses for cache testing
server:
  seed: 42

profiles:
  - name: cacheable-model
    latency:
      ttft:
        type: constant
        value_ms: 500    # Slow enough to benefit from cache
```

## Custom Gateways

### Building a Test Gateway

```python
# Simple gateway example
from flask import Flask, request, Response
import requests

app = Flask(__name__)

SIMLLM_URL = "http://localhost:8080"

@app.route('/v1/chat/completions', methods=['POST'])
def proxy_chat():
    # Add your gateway logic here
    # - Authentication
    # - Rate limiting
    # - Retries
    # - Fallbacks

    response = requests.post(
        f"{SIMLLM_URL}/v1/chat/completions",
        json=request.json,
        headers={"Content-Type": "application/json"},
        stream=True
    )

    return Response(
        response.iter_content(chunk_size=1024),
        status=response.status_code,
        content_type=response.headers.get('Content-Type')
    )
```

### Testing Custom Gateway

```yaml
# simllm-config.yaml for gateway testing
profiles:
  - name: gpt-4o
    latency:
      ttft:
        base:
          type: lognormal
          p50_ms: 200
          p95_ms: 500
        under_load:
          rps_threshold: 50
          type: lognormal
          p50_ms: 1000
          p95_ms: 3000

    errors:
      rate_limit:
        base_rate: 0.01
        under_load:
          rps_threshold: 50
          rate: 0.20
```

## Gateway Testing Scenarios

### 1. Load Balancing Verification

```yaml
# Run multiple SimLLM instances with different latencies
# Instance 1 (port 8081)
profiles:
  - name: gpt-4o
    latency:
      ttft:
        type: constant
        value_ms: 100

# Instance 2 (port 8082)
profiles:
  - name: gpt-4o
    latency:
      ttft:
        type: constant
        value_ms: 200
```

Verify gateway distributes load appropriately.

### 2. Circuit Breaker Testing

```yaml
profiles:
  - name: unstable
    errors:
      server_error:
        mode: burst
        burst_size: 10
        burst_frequency: 0.1
```

Verify circuit breaker opens after error burst.

### 3. Retry Behavior

```yaml
profiles:
  - name: flaky
    errors:
      rate_limit:
        rate: 0.50
        retry_after_ms: 1000
```

Verify gateway respects `Retry-After` header.

### 4. Timeout Handling

```yaml
profiles:
  - name: slow
    latency:
      ttft:
        type: lognormal
        p50_ms: 10000    # Very slow
        p95_ms: 30000
```

Verify gateway timeout and fallback behavior.

### 5. Rate Limit Aggregation

```yaml
profiles:
  - name: rate-limited
    errors:
      rate_limit:
        rate: 0.10
        retry_after_ms: 60000
```

Verify gateway aggregates rate limits across clients.

## Metrics Comparison

Compare gateway metrics with SimLLM metrics:

```promql
# SimLLM reported TTFT
histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m]))

# Compare with gateway-reported TTFT
# (should be slightly higher due to gateway overhead)
histogram_quantile(0.95, rate(gateway_ttft_seconds_bucket[5m]))
```

## Docker Compose Template

Complete setup for gateway testing:

```yaml
version: '3.8'

services:
  simllm:
    image: simllm/simllm:latest
    ports:
      - "8080:8080"
    volumes:
      - ./simllm-config.yaml:/config.yaml
    command: ["--config", "/config.yaml"]
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:8080/health"]
      interval: 10s
      timeout: 3s
      retries: 3

  gateway:
    # Your gateway image
    image: your-gateway:latest
    ports:
      - "4000:4000"
    environment:
      - UPSTREAM_URL=http://simllm:8080
    depends_on:
      simllm:
        condition: service_healthy

  prometheus:
    image: prom/prometheus:latest
    ports:
      - "9090:9090"
    volumes:
      - ./prometheus.yml:/etc/prometheus/prometheus.yml

  grafana:
    image: grafana/grafana:latest
    ports:
      - "3000:3000"
    depends_on:
      - prometheus
```

## Troubleshooting

### Gateway Not Connecting

```bash
# Check SimLLM is running
curl http://localhost:8080/health

# Check from gateway container
docker exec gateway curl http://simllm:8080/health
```

### Unexpected Latencies

SimLLM latency doesn't include network overhead. Add gateway overhead to expected values:

```
Expected TTFT = SimLLM TTFT + Gateway Overhead + Network Latency
```

### Rate Limits Not Triggering

Ensure request rate is high enough to trigger load-aware errors:

```bash
# Generate sufficient load
k6 run --vus 100 --duration 60s load-test.js
```

### Streaming Issues

Verify gateway preserves SSE:

```bash
# Direct to SimLLM
curl -N http://localhost:8080/v1/chat/completions -d '{"model":"gpt-4o","stream":true,...}'

# Through gateway
curl -N http://localhost:4000/v1/chat/completions -d '{"model":"gpt-4o","stream":true,...}'
```

Both should stream tokens with similar timing.
