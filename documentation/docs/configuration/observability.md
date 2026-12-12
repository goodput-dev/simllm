# Observability Configuration

Configure OpenTelemetry tracing and Prometheus metrics.

## Configuration

```yaml
observability:
  otel:
    enabled: true
    endpoint: http://otel-collector:4317

  prometheus:
    enabled: true
    listen: 0.0.0.0:9090
```

## OpenTelemetry

### Basic Configuration

```yaml
observability:
  otel:
    enabled: true
    endpoint: http://localhost:4317
```

| Field | Description |
|-------|-------------|
| `enabled` | Enable/disable OTel tracing |
| `endpoint` | OTLP endpoint URL |

!!! note "OTLP transport"
    SimLLM exports traces over OTLP **gRPC** (tonic exporter). Point `endpoint` at the
    collector's gRPC OTLP port (commonly `:4317`). The endpoint and the fixed service name
    (`simllm`) come from the config — `OTEL_*` environment variables are not consulted.

### Common Endpoints

| Collector | Endpoint |
|-----------|----------|
| OTel Collector | `http://otel-collector:4317` |
| Jaeger | `http://jaeger:4317` |
| Grafana Tempo | `http://tempo:4317` |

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
| `llm.cost.usd` | Estimated cost in USD |
| `llm.ttft_ms` | Time to first token |
| `llm.itl_ms_avg` | Average inter-token latency |
| `llm.stream` | Whether streaming |
| `llm.stream.aborted` | Whether stream was aborted |
| `llm.quality.degraded` | Whether quality degradation was applied |
| `llm.error.code` | HTTP error code, if any |

## Prometheus

### Basic Configuration

```yaml
observability:
  prometheus:
    enabled: true
    listen: 0.0.0.0:9090
```

When enabled, metrics are exposed at `/metrics`.

### Metrics Exposed

**Counters:**

| Metric | Labels | Description |
|--------|--------|-------------|
| `simllm_requests_total` | profile, bot_type, model | Total requests |
| `simllm_tokens_in_total` | profile, bot_type, model | Total input tokens |
| `simllm_tokens_out_total` | profile, bot_type, model | Total output tokens |
| `simllm_cost_usd_total` | profile, bot_type, model | Total estimated cost (microdollars) |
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
    endpoint: http://otel-collector:4317

  prometheus:
    enabled: true
    listen: 0.0.0.0:9090
```

## Disabling Observability

For minimal overhead, omit the `observability` section entirely (it defaults to no OTel and
no Prometheus), or disable each backend explicitly:

```yaml
observability:
  otel:
    enabled: false
    endpoint: http://otel-collector:4317
  prometheus:
    enabled: false
    listen: 0.0.0.0:9090
```

!!! note
    Basic logging is always enabled regardless of these settings.

## Docker Compose Integration

The OTLP endpoint comes from the config file (mounted below), not from environment
variables:

```yaml
services:
  simllm:
    image: ghcr.io/goodput-dev/simllm:latest
    command: ["serve", "--config", "/config/simllm.yaml"]
    ports:
      - "8080:8080"   # API + /metrics
      - "9090:9090"   # Prometheus exporter (observability.prometheus.listen)
    volumes:
      - ./simllm.yaml:/config/simllm.yaml:ro

  otel-collector:
    image: otel/opentelemetry-collector:latest
    ports:
      - "4317:4317"   # OTLP gRPC

  prometheus:
    image: prom/prometheus:latest
    ports:
      - "9091:9090"
    volumes:
      - ./prometheus.yml:/etc/prometheus/prometheus.yml
```

With `observability.otel.endpoint: http://otel-collector:4317` in `simllm.yaml`.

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
