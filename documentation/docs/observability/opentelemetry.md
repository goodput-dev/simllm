# OpenTelemetry

Distributed tracing with OpenTelemetry.

## Overview

SimLLM exports traces via OpenTelemetry Protocol (OTLP) to help you understand request flow, latencies, and errors across your LLM infrastructure.

## GenAI traces

`observability.genai_traces` (or `--otlp-genai-endpoint`) exports one span per
simulated model call, carrying the OpenTelemetry GenAI semantic-convention attributes
(`gen_ai.operation.name`, `gen_ai.provider.name`, `gen_ai.request.model`,
`gen_ai.usage.*`, `gen_ai.response.finish_reasons`, `error.type`), as OTLP/HTTP JSON to
`<endpoint>/v1/traces`. Use it to fill LMStore or any OTLP backend with realistic LLM
traces:

```yaml
observability:
  genai_traces:
    endpoint: http://localhost:4318
```

The rest of this page covers `observability.otel`, which exports simllm's own internal
spans over gRPC.

## Configuration

### Enable OpenTelemetry

```yaml
observability:
  otel:
    enabled: true
    endpoint: http://otel-collector:4318
```

### Configuration Options

| Field | Description | Default |
|-------|-------------|---------|
| `enabled` | Enable OTel tracing | `false` |
| `endpoint` | OTLP HTTP endpoint | Required |

## Span Structure

### Request Span

Each chat completion request creates a span:

```
Span (chat completion request)
├── request_id: "abc123"
├── model: "gpt-4o"
├── profile: "openai_like_v1"
├── bot_type: "helpdesk"
├── llm.stream: true
├── llm.tokens.input: 25
├── llm.tokens.output: 150
├── llm.cost.usd: 0.0042
├── llm.ttft_ms: 235
├── llm.itl_ms_avg: 32
├── llm.stream.aborted: false
├── llm.quality.degraded: false
└── llm.error.code: <set only on error>
```

### Span Attributes

These attributes are recorded on the request span (see
`LlmSpanAttributes` in `simllm-telemetry`):

| Attribute | Type | Description |
|-----------|------|-------------|
| `request_id` | string | Unique request identifier |
| `model` | string | Requested model name |
| `profile` | string | Selected profile name |
| `bot_type` | string | Selected bot type |
| `llm.stream` | bool | Streaming enabled |
| `llm.tokens.input` | int | Input token count |
| `llm.tokens.output` | int | Output token count |
| `llm.cost.usd` | float | Estimated cost for the request (USD) |
| `llm.ttft_ms` | float | Time to first token (ms) |
| `llm.itl_ms_avg` | float | Average inter-token latency (ms) |
| `llm.stream.aborted` | bool | Stream was aborted mid-response |
| `llm.quality.degraded` | bool | Quality degradation was applied |
| `llm.error.code` | string | Error code (set only when the request errors) |

## Collector Configuration

### OTel Collector

```yaml
# otel-collector-config.yaml
receivers:
  otlp:
    protocols:
      http:
        endpoint: 0.0.0.0:4318

processors:
  batch:
    timeout: 1s
    send_batch_size: 1024

exporters:
  jaeger:
    endpoint: jaeger:14250
    tls:
      insecure: true

  otlp:
    endpoint: tempo:4317
    tls:
      insecure: true

service:
  pipelines:
    traces:
      receivers: [otlp]
      processors: [batch]
      exporters: [jaeger, otlp]
```

### Docker Compose

SimLLM reads the OTLP endpoint from its config file
(`observability.otel.endpoint`), not from an environment variable. Mount a
config that enables OTel and points at the collector:

```yaml
services:
  simllm:
    image: ghcr.io/goodput-dev/simllm:latest
    # config.yaml contains:
    #   observability:
    #     otel:
    #       enabled: true
    #       endpoint: http://otel-collector:4318
    volumes:
      - ./config.yaml:/etc/simllm/config.yaml:ro

  otel-collector:
    image: otel/opentelemetry-collector:latest
    ports:
      - "4318:4318"
    volumes:
      - ./otel-collector-config.yaml:/etc/otel/config.yaml
    command: ["--config", "/etc/otel/config.yaml"]
```

## Backend Integration

### Jaeger

```yaml
# otel-collector-config.yaml
exporters:
  jaeger:
    endpoint: jaeger:14250
    tls:
      insecure: true
```

```yaml
# docker-compose.yaml
services:
  jaeger:
    image: jaegertracing/all-in-one:latest
    ports:
      - "16686:16686"  # UI
      - "14250:14250"  # gRPC
```

### Grafana Tempo

```yaml
# otel-collector-config.yaml
exporters:
  otlp:
    endpoint: tempo:4317
    tls:
      insecure: true
```

```yaml
# docker-compose.yaml
services:
  tempo:
    image: grafana/tempo:latest
    ports:
      - "4317:4317"
    volumes:
      - ./tempo.yaml:/etc/tempo/tempo.yaml
    command: ["-config.file=/etc/tempo/tempo.yaml"]
```

### Honeycomb

```yaml
# otel-collector-config.yaml
exporters:
  otlp:
    endpoint: "api.honeycomb.io:443"
    headers:
      "x-honeycomb-team": "${HONEYCOMB_API_KEY}"
```

### Datadog

```yaml
# otel-collector-config.yaml
exporters:
  datadog:
    api:
      key: ${DD_API_KEY}
```

## Trace Context Propagation

### W3C Trace Context

SimLLM supports W3C Trace Context headers:

```bash
curl -X POST http://localhost:8080/v1/chat/completions \
  -H "traceparent: 00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01" \
  -H "tracestate: congo=t61rcWkgMzE" \
  -d '{"model": "gpt-4o", "messages": [...]}'
```

### Parent-Child Relationships

```
Gateway Span (parent)
└── SimLLM Span (child)
    ├── request_id: "abc123"
    ├── model: "gpt-4o"
    └── ...
```

## Sampling

### Head Sampling (at SimLLM)

Currently, SimLLM traces all requests. Use collector sampling:

```yaml
# otel-collector-config.yaml
processors:
  probabilistic_sampler:
    sampling_percentage: 10  # Sample 10%
```

### Tail Sampling (at collector)

```yaml
processors:
  tail_sampling:
    decision_wait: 10s
    policies:
      - name: errors
        type: status_code
        status_code:
          status_codes: [ERROR]
      - name: slow
        type: latency
        latency:
          threshold_ms: 5000
      - name: random
        type: probabilistic
        probabilistic:
          sampling_percentage: 5
```

## Querying Traces

### Jaeger Queries

```
# Find slow requests
service=simllm operation=chat_completion minDuration=1s

# Find errors
service=simllm error=true

# Find specific model
service=simllm tags={"model":"gpt-4o"}
```

### Grafana Tempo Queries

```
# TraceQL
{ resource.service.name="simllm" && span.llm.ttft_ms > 1000 }

# Find by request ID
{ span.request_id="abc123" }
```

## Metrics from Traces

### RED Metrics

Generate Request, Error, Duration metrics from traces:

```yaml
# otel-collector-config.yaml
connectors:
  spanmetrics:
    histogram:
      explicit:
        buckets: [100ms, 250ms, 500ms, 1s, 2.5s, 5s, 10s]
    dimensions:
      - name: model
      - name: profile

service:
  pipelines:
    traces:
      receivers: [otlp]
      exporters: [spanmetrics]
    metrics:
      receivers: [spanmetrics]
      exporters: [prometheus]
```

## Troubleshooting

### No Traces Appearing

```bash
# Check SimLLM logs
docker logs simllm | grep -i otel

# Check collector is receiving
docker logs otel-collector | grep -i simllm

# Test OTLP endpoint
curl -v http://localhost:4318/v1/traces
```

### Missing Attributes

Ensure SimLLM version supports all attributes:

```bash
simllm --version
```

### High Cardinality

Avoid using high-cardinality values in attributes:

```yaml
# Good: limited values
profile: "gpt-4o"
bot_type: "helpdesk"

# Bad: unbounded values
request_body: "..."  # Not included
user_id: "..."       # Not included
```

## Best Practices

1. **Use collector** instead of direct export
2. **Sample in production** to reduce costs
3. **Set trace context** from gateway for correlation
4. **Monitor collector health** alongside SimLLM
5. **Use tail sampling** to capture errors and slow requests
6. **Correlate with metrics** using trace exemplars
