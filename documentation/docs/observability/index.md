# Observability

Monitor SimLLM with OpenTelemetry, Prometheus, and structured logging.

## Overview

SimLLM provides comprehensive observability out of the box:

- **OpenTelemetry** - Distributed tracing with LLM-specific attributes
- **Prometheus** - Metrics for latency, throughput, and errors
- **Structured Logging** - JSON logs with request context
- **Artifacts** - JSON exports for CI/CD integration

## Observability Stack

```
SimLLM
   │
   ├── /metrics ────────> Prometheus ────> Grafana
   │
   ├── OTel Spans ──────> Collector ─────> Jaeger/Tempo
   │
   └── Logs ────────────> stdout ─────────> Loki
```

## Sections

| Section | Description |
|---------|-------------|
| [OpenTelemetry](opentelemetry.md) | Tracing setup and attributes |
| [Prometheus](prometheus.md) | Metrics and Grafana dashboards |
| [Logging](logging.md) | Log format and fields |
| [Artifacts](artifacts.md) | JSON exports for CI |

## Configuration

```yaml
observability:
  otel:
    enabled: true
    endpoint: http://otel-collector:4318
  prometheus:
    enabled: true
```

## Key Metrics

| Metric | Type | Description |
|--------|------|-------------|
| `simllm_requests_total` | Counter | Total requests by profile/bot |
| `simllm_ttft_seconds` | Histogram | Time to first token |
| `simllm_request_duration_seconds` | Histogram | Total request duration |
| `simllm_errors_total` | Counter | Errors by code |
| `simllm_active_requests` | Gauge | Current in-flight requests |

## Trace Attributes

Each span includes:

- `request_id` - Unique request identifier
- `model` - Requested model name
- `profile` - Selected profile
- `llm.tokens.input` - Input token count
- `llm.tokens.output` - Output token count
- `llm.ttft_ms` - Time to first token
- `llm.stream.aborted` - Whether stream was aborted
