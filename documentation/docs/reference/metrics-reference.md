# Metrics Reference

Complete reference for all Prometheus metrics.

## Counters

### simllm_requests_total

Total number of requests processed.

| Label | Description | Example |
|-------|-------------|---------|
| `profile` | Selected profile name | `gpt-4o` |
| `bot_type` | Selected bot type | `helpdesk` |
| `model` | Requested model name | `gpt-4o` |

**Example queries:**

```promql
# Total request rate
rate(simllm_requests_total[5m])

# Requests by profile
sum by (profile) (rate(simllm_requests_total[5m]))

# Requests by bot type
sum by (bot_type) (rate(simllm_requests_total[5m]))
```

### simllm_tokens_in_total

Total input tokens processed.

| Label | Description | Example |
|-------|-------------|---------|
| `profile` | Selected profile name | `gpt-4o` |
| `bot_type` | Selected bot type | `helpdesk` |
| `model` | Requested model name | `gpt-4o` |

**Example queries:**

```promql
# Input tokens per second
rate(simllm_tokens_in_total[5m])

# Average input tokens per request
rate(simllm_tokens_in_total[5m]) / rate(simllm_requests_total[5m])
```

### simllm_tokens_out_total

Total output tokens generated.

| Label | Description | Example |
|-------|-------------|---------|
| `profile` | Selected profile name | `gpt-4o` |
| `bot_type` | Selected bot type | `helpdesk` |
| `model` | Requested model name | `gpt-4o` |

**Example queries:**

```promql
# Output tokens per second
rate(simllm_tokens_out_total[5m])

# Token throughput by profile
sum by (profile) (rate(simllm_tokens_out_total[5m]))
```

### simllm_cost_usd_total

Total simulated cost in microdollars (1/1,000,000 USD).

| Label | Description | Example |
|-------|-------------|---------|
| `profile` | Selected profile name | `gpt-4o` |
| `bot_type` | Selected bot type | `helpdesk` |
| `model` | Requested model name | `gpt-4o` |

**Example queries:**

```promql
# Cost per hour (convert to dollars)
rate(simllm_cost_usd_total[1h]) / 1000000

# Cost by profile
sum by (profile) (rate(simllm_cost_usd_total[5m])) / 1000000
```

### simllm_errors_total

Total errors by HTTP status code.

| Label | Description | Example |
|-------|-------------|---------|
| `profile` | Profile name | `gpt-4o` |
| `code` | HTTP status code | `429`, `500` |

**Example queries:**

```promql
# Total error rate
rate(simllm_errors_total[5m])

# Errors by code
sum by (code) (rate(simllm_errors_total[5m]))

# Rate limit (429) rate
rate(simllm_errors_total{code="429"}[5m])

# Server error (500) rate
rate(simllm_errors_total{code="500"}[5m])

# Error percentage
sum(rate(simllm_errors_total[5m])) / sum(rate(simllm_requests_total[5m])) * 100
```

### simllm_stream_aborts_total

Total streams aborted mid-response.

| Label | Description | Example |
|-------|-------------|---------|
| `profile` | Profile name | `gpt-4o` |

**Example queries:**

```promql
# Stream abort rate
rate(simllm_stream_aborts_total[5m])

# Abort percentage
rate(simllm_stream_aborts_total[5m]) / rate(simllm_requests_total[5m]) * 100
```

## Histograms

### simllm_ttft_seconds

Time to first token in seconds.

| Label | Description | Example |
|-------|-------------|---------|
| `profile` | Selected profile name | `gpt-4o` |
| `bot_type` | Selected bot type | `helpdesk` |
| `model` | Requested model name | `gpt-4o` |

!!! note "No custom buckets"
    SimLLM registers histograms with the exporter defaults (`PrometheusBuilder::new()`); no
    custom bucket boundaries are configured. Exact `_bucket`/quantile output depends on the
    `metrics-exporter-prometheus` defaults.

**Example queries:**

```promql
# P50 TTFT
histogram_quantile(0.50, rate(simllm_ttft_seconds_bucket[5m]))

# P95 TTFT
histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m]))

# P99 TTFT
histogram_quantile(0.99, rate(simllm_ttft_seconds_bucket[5m]))

# TTFT by profile
histogram_quantile(0.95, sum by (profile, le) (rate(simllm_ttft_seconds_bucket[5m])))

# Average TTFT
rate(simllm_ttft_seconds_sum[5m]) / rate(simllm_ttft_seconds_count[5m])

# Requests under 500ms
sum(rate(simllm_ttft_seconds_bucket{le="0.5"}[5m])) / sum(rate(simllm_ttft_seconds_count[5m]))
```

### simllm_itl_seconds

Inter-token latency in seconds.

| Label | Description | Example |
|-------|-------------|---------|
| `profile` | Selected profile name | `gpt-4o` |
| `bot_type` | Selected bot type | `helpdesk` |
| `model` | Requested model name | `gpt-4o` |

**Example queries:**

```promql
# P50 ITL
histogram_quantile(0.50, rate(simllm_itl_seconds_bucket[5m]))

# P95 ITL
histogram_quantile(0.95, rate(simllm_itl_seconds_bucket[5m]))

# Average ITL
rate(simllm_itl_seconds_sum[5m]) / rate(simllm_itl_seconds_count[5m])
```

### simllm_request_duration_seconds

Total request duration in seconds.

| Label | Description | Example |
|-------|-------------|---------|
| `profile` | Selected profile name | `gpt-4o` |
| `bot_type` | Selected bot type | `helpdesk` |
| `model` | Requested model name | `gpt-4o` |

**Example queries:**

```promql
# P50 duration
histogram_quantile(0.50, rate(simllm_request_duration_seconds_bucket[5m]))

# P95 duration
histogram_quantile(0.95, rate(simllm_request_duration_seconds_bucket[5m]))

# P99 duration
histogram_quantile(0.99, rate(simllm_request_duration_seconds_bucket[5m]))

# Requests under 5 seconds
sum(rate(simllm_request_duration_seconds_bucket{le="5"}[5m])) / sum(rate(simllm_request_duration_seconds_count[5m]))
```

## Gauges

### simllm_current_rps

Current requests per second (1-second sliding window).

**Example queries:**

```promql
# Current RPS
simllm_current_rps

# RPS over time (use for graphing)
simllm_current_rps
```

### simllm_queue_depth

Current request queue depth.

**Example queries:**

```promql
# Current queue depth
simllm_queue_depth

# Average queue depth over time
avg_over_time(simllm_queue_depth[5m])
```

### simllm_active_requests

Currently in-flight requests.

**Example queries:**

```promql
# Current active requests
simllm_active_requests

# Maximum active requests in last hour
max_over_time(simllm_active_requests[1h])
```

## Dashboard Queries

### Overview Panel

```promql
# Request rate
sum(rate(simllm_requests_total[5m]))

# Error rate percentage
sum(rate(simllm_errors_total[5m])) / sum(rate(simllm_requests_total[5m])) * 100

# P95 TTFT
histogram_quantile(0.95, sum(rate(simllm_ttft_seconds_bucket[5m])) by (le))

# Active requests
simllm_active_requests
```

### Latency Panel

```promql
# TTFT percentiles
histogram_quantile(0.50, sum(rate(simllm_ttft_seconds_bucket[5m])) by (le))
histogram_quantile(0.95, sum(rate(simllm_ttft_seconds_bucket[5m])) by (le))
histogram_quantile(0.99, sum(rate(simllm_ttft_seconds_bucket[5m])) by (le))

# Duration percentiles
histogram_quantile(0.50, sum(rate(simllm_request_duration_seconds_bucket[5m])) by (le))
histogram_quantile(0.95, sum(rate(simllm_request_duration_seconds_bucket[5m])) by (le))
histogram_quantile(0.99, sum(rate(simllm_request_duration_seconds_bucket[5m])) by (le))
```

### Throughput Panel

```promql
# Requests per second
sum(rate(simllm_requests_total[5m]))

# Tokens per second
sum(rate(simllm_tokens_out_total[5m]))

# By profile
sum by (profile) (rate(simllm_requests_total[5m]))
```

### Error Panel

```promql
# Error rate by code
sum by (code) (rate(simllm_errors_total[5m]))

# Rate limit rate
rate(simllm_errors_total{code="429"}[5m])

# Server error rate
rate(simllm_errors_total{code="500"}[5m])

# Stream abort rate
rate(simllm_stream_aborts_total[5m])
```

## Recording Rules

Recommended recording rules for frequently used queries:

```yaml
groups:
  - name: simllm_recording_rules
    rules:
      # Request rate
      - record: simllm:requests:rate5m
        expr: sum(rate(simllm_requests_total[5m]))

      # Error rate
      - record: simllm:errors:rate5m
        expr: sum(rate(simllm_errors_total[5m]))

      # Error percentage
      - record: simllm:error_percentage:rate5m
        expr: |
          sum(rate(simllm_errors_total[5m]))
          / sum(rate(simllm_requests_total[5m])) * 100

      # TTFT P50
      - record: simllm:ttft_p50:rate5m
        expr: histogram_quantile(0.50, sum(rate(simllm_ttft_seconds_bucket[5m])) by (le))

      # TTFT P95
      - record: simllm:ttft_p95:rate5m
        expr: histogram_quantile(0.95, sum(rate(simllm_ttft_seconds_bucket[5m])) by (le))

      # TTFT P99
      - record: simllm:ttft_p99:rate5m
        expr: histogram_quantile(0.99, sum(rate(simllm_ttft_seconds_bucket[5m])) by (le))

      # Token throughput
      - record: simllm:tokens_out:rate5m
        expr: sum(rate(simllm_tokens_out_total[5m]))

      # By profile
      - record: simllm:requests_by_profile:rate5m
        expr: sum by (profile) (rate(simllm_requests_total[5m]))
```

## Alerting Rules

Recommended alerting rules:

```yaml
groups:
  - name: simllm_alerts
    rules:
      - alert: SimLLMHighErrorRate
        expr: simllm:error_percentage:rate5m > 5
        for: 2m
        labels:
          severity: warning
        annotations:
          summary: "SimLLM error rate above 5%"

      - alert: SimLLMHighLatency
        expr: simllm:ttft_p95:rate5m > 5
        for: 5m
        labels:
          severity: warning
        annotations:
          summary: "SimLLM P95 TTFT above 5 seconds"

      - alert: SimLLMDown
        expr: up{job="simllm"} == 0
        for: 1m
        labels:
          severity: critical
        annotations:
          summary: "SimLLM instance is down"

      - alert: SimLLMHighRateLimiting
        expr: rate(simllm_errors_total{code="429"}[5m]) > 10
        for: 1m
        labels:
          severity: info
        annotations:
          summary: "SimLLM rate limiting detected"
```

## Label Cardinality

Monitor label cardinality to avoid high cardinality issues:

```promql
# Unique label combinations
count by (__name__) ({__name__=~"simllm_.*"})

# Profile cardinality
count(count by (profile) (simllm_requests_total))

# Bot type cardinality
count(count by (bot_type) (simllm_requests_total))
```

SimLLM uses fixed, low-cardinality labels to prevent metric explosion.
