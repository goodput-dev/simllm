# Metrics Endpoint

Prometheus metrics for monitoring SimLLM performance and behavior.

## GET /metrics

Returns Prometheus-format metrics.

### Request

```bash
curl http://localhost:8080/metrics
```

### Response

```
# HELP simllm_requests_total Total number of requests processed
# TYPE simllm_requests_total counter
simllm_requests_total{profile="gpt-4o",bot_type="helpdesk",model="gpt-4o"} 1523

# HELP simllm_ttft_seconds Time to first token in seconds
# TYPE simllm_ttft_seconds histogram
simllm_ttft_seconds_bucket{profile="gpt-4o",bot_type="helpdesk",model="gpt-4o",le="0.1"} 45
simllm_ttft_seconds_bucket{profile="gpt-4o",bot_type="helpdesk",model="gpt-4o",le="0.5"} 892
simllm_ttft_seconds_bucket{profile="gpt-4o",bot_type="helpdesk",model="gpt-4o",le="1"} 1234
simllm_ttft_seconds_bucket{profile="gpt-4o",bot_type="helpdesk",model="gpt-4o",le="+Inf"} 1523
simllm_ttft_seconds_sum{profile="gpt-4o",bot_type="helpdesk",model="gpt-4o"} 687.45
simllm_ttft_seconds_count{profile="gpt-4o",bot_type="helpdesk",model="gpt-4o"} 1523

# HELP simllm_active_requests Number of active requests
# TYPE simllm_active_requests gauge
simllm_active_requests 12
```

## Metrics Reference

### Counters

| Metric | Labels | Description |
|--------|--------|-------------|
| `simllm_requests_total` | profile, bot_type, model | Total requests processed |
| `simllm_tokens_in_total` | profile, bot_type, model | Total input tokens |
| `simllm_tokens_out_total` | profile, bot_type, model | Total output tokens |
| `simllm_cost_usd_total` | profile, bot_type, model | Total cost (microdollars) |
| `simllm_errors_total` | profile, code | Total errors by HTTP code |
| `simllm_stream_aborts_total` | profile | Total stream aborts |

### Histograms

| Metric | Labels | Description |
|--------|--------|-------------|
| `simllm_ttft_seconds` | profile, bot_type, model | Time to first token |
| `simllm_itl_seconds` | profile, bot_type, model | Inter-token latency |
| `simllm_request_duration_seconds` | profile, bot_type, model | Total request duration |

### Gauges

| Metric | Description |
|--------|-------------|
| `simllm_current_rps` | Current requests per second |
| `simllm_queue_depth` | Current queue depth |
| `simllm_active_requests` | Currently active requests |

## Labels

### Common Labels

| Label | Description | Example |
|-------|-------------|---------|
| `profile` | Profile name | `gpt-4o` |
| `bot_type` | Bot type name | `helpdesk` |
| `model` | Requested model | `gpt-4o` |

### Error Labels

| Label | Description | Example |
|-------|-------------|---------|
| `code` | HTTP status code | `429`, `500` |

## Prometheus Configuration

### Scrape Config

```yaml
scrape_configs:
  - job_name: 'simllm'
    scrape_interval: 15s
    static_configs:
      - targets: ['simllm:8080']
    metrics_path: /metrics
```

### Kubernetes ServiceMonitor

```yaml
apiVersion: monitoring.coreos.com/v1
kind: ServiceMonitor
metadata:
  name: simllm
spec:
  selector:
    matchLabels:
      app: simllm
  endpoints:
    - port: http
      path: /metrics
      interval: 15s
```

## Example Queries

### Request Rate

```promql
# Total request rate
rate(simllm_requests_total[5m])

# Request rate by profile
sum by (profile) (rate(simllm_requests_total[5m]))
```

### Latency

```promql
# P50 TTFT
histogram_quantile(0.5, rate(simllm_ttft_seconds_bucket[5m]))

# P95 TTFT
histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m]))

# P99 request duration
histogram_quantile(0.99, rate(simllm_request_duration_seconds_bucket[5m]))
```

### Error Rate

```promql
# Overall error rate
rate(simllm_errors_total[5m]) / rate(simllm_requests_total[5m])

# 429 rate
rate(simllm_errors_total{code="429"}[5m])

# Stream abort rate
rate(simllm_stream_aborts_total[5m]) / rate(simllm_requests_total[5m])
```

### Throughput

```promql
# Tokens per second
rate(simllm_tokens_out_total[5m])

# Cost per hour (convert from microdollars)
rate(simllm_cost_usd_total[1h]) / 1000000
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

## Grafana Dashboard

Example dashboard panels:

1. **Request Rate** - `rate(simllm_requests_total[5m])`
2. **TTFT P95** - `histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m]))`
3. **Error Rate** - Error rate calculation
4. **Active Requests** - `simllm_active_requests`
5. **Token Throughput** - `rate(simllm_tokens_out_total[5m])`

## Alerting Rules

```yaml
groups:
  - name: simllm
    rules:
      - alert: HighErrorRate
        expr: |
          rate(simllm_errors_total[5m]) / rate(simllm_requests_total[5m]) > 0.05
        for: 2m
        labels:
          severity: warning
        annotations:
          summary: "SimLLM error rate above 5%"

      - alert: HighLatency
        expr: |
          histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m])) > 5
        for: 5m
        labels:
          severity: warning
        annotations:
          summary: "SimLLM P95 TTFT above 5 seconds"
```
