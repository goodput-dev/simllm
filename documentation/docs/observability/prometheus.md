# Prometheus Metrics

Metrics collection and monitoring with Prometheus.

## Overview

SimLLM exposes Prometheus-format metrics at `/metrics` for monitoring request rates, latencies, errors, and resource usage.

## Configuration

### Enable Prometheus

```yaml
observability:
  prometheus:
    enabled: true
```

When enabled, metrics are available at `http://localhost:8080/metrics`.

## Metrics Reference

### Counters

#### simllm_requests_total

Total requests processed.

```promql
simllm_requests_total{profile="gpt-4o", bot_type="helpdesk", model="gpt-4o"}
```

| Label | Description |
|-------|-------------|
| `profile` | Selected profile name |
| `bot_type` | Selected bot type |
| `model` | Requested model name |

#### simllm_tokens_in_total

Total input tokens processed.

```promql
simllm_tokens_in_total{profile="gpt-4o", bot_type="helpdesk", model="gpt-4o"}
```

#### simllm_tokens_out_total

Total output tokens generated.

```promql
simllm_tokens_out_total{profile="gpt-4o", bot_type="helpdesk", model="gpt-4o"}
```

#### simllm_errors_total

Total errors by HTTP status code.

```promql
simllm_errors_total{profile="gpt-4o", code="429"}
```

| Label | Description |
|-------|-------------|
| `profile` | Profile name |
| `code` | HTTP status code (429, 500, etc.) |

#### simllm_stream_aborts_total

Total streams aborted mid-response.

```promql
simllm_stream_aborts_total{profile="gpt-4o"}
```

### Histograms

#### simllm_ttft_seconds

Time to first token histogram.

```promql
simllm_ttft_seconds_bucket{profile="gpt-4o", le="0.5"}
simllm_ttft_seconds_sum{profile="gpt-4o"}
simllm_ttft_seconds_count{profile="gpt-4o"}
```

Default buckets: 0.05, 0.1, 0.25, 0.5, 1, 2.5, 5, 10 seconds

#### simllm_itl_seconds

Inter-token latency histogram.

```promql
simllm_itl_seconds_bucket{profile="gpt-4o", le="0.1"}
```

Default buckets: 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1 seconds

#### simllm_request_duration_seconds

Total request duration histogram.

```promql
simllm_request_duration_seconds_bucket{profile="gpt-4o", le="5"}
```

Default buckets: 0.1, 0.5, 1, 2.5, 5, 10, 30, 60 seconds

### Gauges

#### simllm_current_rps

Current requests per second (1-second window).

```promql
simllm_current_rps
```

#### simllm_queue_depth

Current request queue depth.

```promql
simllm_queue_depth
```

#### simllm_active_requests

Currently in-flight requests.

```promql
simllm_active_requests
```

## Prometheus Configuration

### Scrape Config

```yaml
# prometheus.yml
scrape_configs:
  - job_name: 'simllm'
    scrape_interval: 15s
    static_configs:
      - targets: ['simllm:8080']
    metrics_path: /metrics
```

### Multiple Instances

```yaml
scrape_configs:
  - job_name: 'simllm'
    static_configs:
      - targets:
        - 'simllm-1:8080'
        - 'simllm-2:8080'
        - 'simllm-3:8080'
```

### Kubernetes ServiceMonitor

```yaml
apiVersion: monitoring.coreos.com/v1
kind: ServiceMonitor
metadata:
  name: simllm
  labels:
    app: simllm
spec:
  selector:
    matchLabels:
      app: simllm
  endpoints:
  - port: http
    path: /metrics
    interval: 15s
```

## Common Queries

### Request Rate

```promql
# Total request rate
rate(simllm_requests_total[5m])

# Request rate by profile
sum by (profile) (rate(simllm_requests_total[5m]))

# Request rate by model
sum by (model) (rate(simllm_requests_total[5m]))
```

### Latency Percentiles

```promql
# TTFT P50
histogram_quantile(0.50, rate(simllm_ttft_seconds_bucket[5m]))

# TTFT P95
histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m]))

# TTFT P99
histogram_quantile(0.99, rate(simllm_ttft_seconds_bucket[5m]))

# Request duration P95
histogram_quantile(0.95, rate(simllm_request_duration_seconds_bucket[5m]))
```

### Error Rate

```promql
# Overall error rate
sum(rate(simllm_errors_total[5m])) / sum(rate(simllm_requests_total[5m]))

# Error rate by code
rate(simllm_errors_total[5m]) by (code)

# Rate limit (429) rate
rate(simllm_errors_total{code="429"}[5m])

# Server error (500) rate
rate(simllm_errors_total{code="500"}[5m])
```

### Token Throughput

```promql
# Output tokens per second
rate(simllm_tokens_out_total[5m])

# Input tokens per second
rate(simllm_tokens_in_total[5m])

# Tokens by profile
sum by (profile) (rate(simllm_tokens_out_total[5m]))
```

### Stream Metrics

```promql
# Stream abort rate
rate(simllm_stream_aborts_total[5m]) / rate(simllm_requests_total[5m])

# Successful stream rate
1 - (rate(simllm_stream_aborts_total[5m]) / rate(simllm_requests_total[5m]))
```

### Current Load

```promql
# Current RPS
simllm_current_rps

# Active requests
simllm_active_requests

# Queue depth
simllm_queue_depth
```

## Alerting Rules

### High Error Rate

```yaml
groups:
  - name: simllm
    rules:
      - alert: SimLLMHighErrorRate
        expr: |
          sum(rate(simllm_errors_total[5m]))
          / sum(rate(simllm_requests_total[5m])) > 0.05
        for: 2m
        labels:
          severity: warning
        annotations:
          summary: "SimLLM error rate above 5%"
          description: "Error rate is {{ $value | humanizePercentage }}"
```

### High Latency

```yaml
      - alert: SimLLMHighLatency
        expr: |
          histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m])) > 5
        for: 5m
        labels:
          severity: warning
        annotations:
          summary: "SimLLM P95 TTFT above 5 seconds"
          description: "P95 TTFT is {{ $value }}s"
```

### Rate Limiting

```yaml
      - alert: SimLLMRateLimiting
        expr: |
          rate(simllm_errors_total{code="429"}[5m]) > 10
        for: 1m
        labels:
          severity: info
        annotations:
          summary: "SimLLM experiencing rate limits"
          description: "429 errors: {{ $value }}/s"
```

### Instance Down

```yaml
      - alert: SimLLMDown
        expr: up{job="simllm"} == 0
        for: 1m
        labels:
          severity: critical
        annotations:
          summary: "SimLLM instance is down"
```

## Grafana Dashboard

### Dashboard JSON

Import this dashboard for SimLLM monitoring:

```json
{
  "dashboard": {
    "title": "SimLLM Metrics",
    "panels": [
      {
        "title": "Request Rate",
        "type": "graph",
        "targets": [
          {
            "expr": "sum(rate(simllm_requests_total[5m]))"
          }
        ]
      },
      {
        "title": "TTFT P95",
        "type": "gauge",
        "targets": [
          {
            "expr": "histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m]))"
          }
        ]
      },
      {
        "title": "Error Rate",
        "type": "graph",
        "targets": [
          {
            "expr": "sum(rate(simllm_errors_total[5m])) / sum(rate(simllm_requests_total[5m]))"
          }
        ]
      },
      {
        "title": "Active Requests",
        "type": "stat",
        "targets": [
          {
            "expr": "simllm_active_requests"
          }
        ]
      }
    ]
  }
}
```

### Key Panels

1. **Request Rate** - `rate(simllm_requests_total[5m])`
2. **TTFT Heatmap** - `simllm_ttft_seconds_bucket`
3. **Error Rate** - Error percentage over time
4. **Token Throughput** - `rate(simllm_tokens_out_total[5m])`
5. **Active Requests** - `simllm_active_requests`
6. **Latency Percentiles** - P50, P95, P99

## Recording Rules

Precompute expensive queries:

```yaml
groups:
  - name: simllm_recording
    rules:
      - record: simllm:request_rate:5m
        expr: sum(rate(simllm_requests_total[5m]))

      - record: simllm:ttft_p95:5m
        expr: histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m]))

      - record: simllm:error_rate:5m
        expr: |
          sum(rate(simllm_errors_total[5m]))
          / sum(rate(simllm_requests_total[5m]))

      - record: simllm:tokens_per_second:5m
        expr: sum(rate(simllm_tokens_out_total[5m]))
```

## Troubleshooting

### Metrics Not Appearing

```bash
# Check endpoint
curl http://localhost:8080/metrics

# Check Prometheus targets
curl http://prometheus:9090/api/v1/targets
```

### High Cardinality

Monitor cardinality:

```promql
# Check label cardinality
count by (__name__) ({__name__=~"simllm_.*"})
```

### Missing Labels

Ensure all requests include required fields:

```bash
# Check for unlabeled metrics
curl http://localhost:8080/metrics | grep 'simllm_requests_total{}'
```

## Best Practices

1. **Use recording rules** for dashboard queries
2. **Set appropriate scrape intervals** (15-30s)
3. **Alert on symptoms** not causes
4. **Monitor cardinality** to avoid explosion
5. **Use histogram quantiles** not averages
6. **Correlate with traces** using exemplars
