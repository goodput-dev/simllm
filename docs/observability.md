# Observability

simllm reports what it served, so you can check gateway policies, dashboards and alerts against known traffic.

## GenAI traces (OTLP)

simllm can export one span per simulated model call, using the attribute names from the OpenTelemetry GenAI semantic conventions. A trace store such as LMStore, Jaeger or Tempo then receives the same kind of spans an instrumented application would send for its LLM calls, with realistic volume, latency, token counts and errors, and no provider bill.

```yaml
observability:
  genai_traces:
    endpoint: http://localhost:4318     # OTLP/HTTP; /v1/traces is appended
    service_name: simllm                # resource service.name
    headers: { authorization: "Bearer <collector token>" }
    flush_interval_ms: 1000
```

You can also set the endpoint with `--otlp-genai-endpoint` or `SIMLLM_OTLP_GENAI_ENDPOINT`. Spans are sent as OTLP/HTTP JSON in batches. If the collector is slow or down, spans are dropped with a warning, so requests are never delayed.

| Attribute | Value |
|---|---|
| `gen_ai.operation.name` | `chat`, `text_completion`, `embeddings`, `rerank`, `moderation`, `text_to_speech`, ... |
| `gen_ai.provider.name` (and `gen_ai.system`) | `openai`, `azure.ai.openai`, `anthropic`, `gcp.gemini`, `aws.bedrock`, `cohere`, `ollama` |
| `gen_ai.request.model`, `gen_ai.response.model` | The requested model, and the profile that answered |
| `gen_ai.response.id` | The request id |
| `gen_ai.response.finish_reasons` | e.g. `["stop"]` |
| `gen_ai.usage.input_tokens`, `gen_ai.usage.output_tokens` | Token usage; output includes reasoning |
| `gen_ai.usage.cache_read.input_tokens`, `gen_ai.usage.cache_creation.input_tokens` | Prompt-cache usage, when non-zero |
| `gen_ai.usage.reasoning.output_tokens` | Reasoning tokens, when non-zero |
| `error.type`, `http.response.status_code` | On errors; the span status is set to error. Aborted streams get `error.type = aborted` |
| `simllm.ttft_ms`, `simllm.stream`, `simllm.aborted` | simllm extras |

The span name is `{operation} {model}`, and the span kind is `CLIENT`.

`observability.otel` is separate. It exports simllm's own internal tracing spans over OTLP/gRPC and is mostly useful for debugging simllm itself.

## Prometheus metrics

`GET /metrics` serves Prometheus text when `observability.prometheus.enabled` is true. Setting `observability.prometheus.listen` (for example `0.0.0.0:9090`) also serves `/metrics` on that address. If that address cannot be bound, simllm logs a warning and keeps serving `/metrics` on the main listener.

Metric names are listed below. Metrics are labelled by profile, bot type and model; the full list is in the [metrics reference](../documentation/docs/reference/metrics-reference.md).

- `simllm_requests_total`, `simllm_errors_total{code}`, `simllm_stream_aborts_total`
- `simllm_ttft_seconds`, `simllm_itl_seconds`, `simllm_request_duration_seconds`
- `simllm_tokens_in_total`, `simllm_tokens_out_total`, `simllm_cost_usd_total`
- `simllm_active_requests`, `simllm_current_rps`, `simllm_queue_depth`

## Artifacts

These JSON endpoints are for CI assertions:

- `GET /artifacts/summary`: total and active requests, current RPS, profiles, uptime
- `/artifacts/load`
- `/artifacts/models`
- `/artifacts/bots`
- `/artifacts/config`

## Logs

Logs are structured `tracing` output on stderr. Use `RUST_LOG` to set the level.
