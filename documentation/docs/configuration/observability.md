# Observability Configuration

Configure OpenTelemetry tracing and Prometheus metrics.

## Configuration

```yaml
observability:
  otel:
    enabled: true
    endpoint: http://otel-collector:4318

  prometheus:
    enabled: true
```

## OpenTelemetry

### Basic Configuration

```yaml
observability:
  otel:
    enabled: true
    endpoint: http://localhost:4318
```

| Field | Description |
|-------|-------------|
| `enabled` | Enable/disable OTel tracing |
| `endpoint` | OTLP endpoint URL |

### Common Endpoints

| Collector | Endpoint |
|-----------|----------|
| OTel Collector | `http://otel-collector:4318` |
| Jaeger | `http://jaeger:4318` |
| Grafana Tempo | `http://tempo:4318` |

### Span Attributes

Each request span includes:

| Attribute | Description |
|-----------|-------------|
| `request_id` | Unique request identifier |
| `model` | Requested model name |
| `profile` | Selected profile |
| `bot_type` | Selected bot type |
| `llm.tokens.input` | Input token count |
| `llm.tokens.output` | Output token count |
| `llm.ttft_ms` | Time to first token |
| `llm.itl_ms_avg` | Average inter-token latency |
| `llm.stream` | Whether streaming |
| `llm.stream.aborted` | Whether stream was aborted |

## Prometheus

### Basic Configuration

```yaml
observability:
  prometheus:
    enabled: true
```

When enabled, metrics are exposed at `/metrics`.

### Metrics Exposed

**Counters:**

| Metric | Labels | Description |
|--------|--------|-------------|
| `simllm_requests_total` | profile, bot_type, model | Total requests |
| `simllm_tokens_in_total` | profile, bot_type, model | Total input tokens |
| `simllm_tokens_out_total` | profile, bot_type, model | Total output tokens |
| `simllm_errors_total` | profile, code | Total errors |
| `simllm_stream_aborts_total` | profile | Total stream aborts |

**Histograms:**

| Metric | Labels | Description |
|--------|--------|-------------|
| `simllm_ttft_seconds` | profile, bot_type, model | Time to first token |
| `simllm_itl_seconds` | profile, bot_type, model | Inter-token latency |
| `simllm_request_duration_seconds` | profile, bot_type, model | Total request duration |

**Gauges:**

| Metric | Description |
|--------|-------------|
| `simllm_current_rps` | Current requests per second |
| `simllm_queue_depth` | Current queue depth |
| `simllm_active_requests` | Currently active requests |

### Scrape Configuration

Prometheus scrape config:

```yaml
scrape_configs:
  - job_name: 'simllm'
    static_configs:
      - targets: ['simllm:8080']
    metrics_path: /metrics
```

## Complete Example

```yaml
observability:
  otel:
    enabled: true
    endpoint: http://otel-collector:4318

  prometheus:
    enabled: true
```

## Disabling Observability

For minimal overhead:

```yaml
observability:
  otel:
    enabled: false
  prometheus:
    enabled: false
```

!!! note
    Basic logging is always enabled regardless of these settings.

## Docker Compose Integration

```yaml
services:
  simllm:
    image: simllm/simllm:latest
    ports:
      - "8080:8080"
    environment:
      - OTEL_EXPORTER_OTLP_ENDPOINT=http://otel-collector:4318

  otel-collector:
    image: otel/opentelemetry-collector:latest
    ports:
      - "4318:4318"

  prometheus:
    image: prom/prometheus:latest
    ports:
      - "9090:9090"
    volumes:
      - ./prometheus.yml:/etc/prometheus/prometheus.yml
```

## Grafana Dashboard

Import the SimLLM dashboard for visualization:

1. Add Prometheus as a data source
2. Import dashboard ID: `XXXXX` (coming soon)

Or use these example queries:

```promql
# Request rate
rate(simllm_requests_total[5m])

# P95 TTFT
histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m]))

# Error rate
rate(simllm_errors_total[5m]) / rate(simllm_requests_total[5m])
```
