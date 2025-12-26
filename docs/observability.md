# Observability

SimLLM emits telemetry for latency, tokens, errors, and cost. This lets you validate gateway policies and alerting without changing load generators.

## OpenTelemetry spans

Each request produces a span with attributes such as:

- llm.tokens.input
- llm.tokens.output
- llm.cost.usd
- llm.ttft_ms
- llm.itl_ms
- llm.stream.aborted
- llm.quality.degraded

## Prometheus metrics

Suggested metrics include:

- simllm_requests_total
- simllm_request_latency_ms
- simllm_ttft_ms
- simllm_tokens_in_total
- simllm_tokens_out_total
- simllm_cost_usd_total
- simllm_stream_abort_total
- simllm_error_total{code="429"}

## Logs

- request_id and trace_id per request
- profile and bot type used
- error mode and degrade mode when triggered

## Artifacts

Optional JSON artifacts can be exported per run for CI:

- summary.json with p50/p95/p99
- cost.json with total spend estimate
- errors.json with error counts
