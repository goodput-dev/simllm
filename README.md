# SimLLM

SimLLM is a realism layer for LLM gateways. It acts as a synthetic upstream provider that behaves like real models under load: streaming token timing, refusal and error patterns, cost accounting, and quality degradation. Load generators (k6, Locust, JMeter) drive traffic; SimLLM makes the responses realistic without spending money on real providers.

## Why SimLLM

LLM infrastructure breaks in ways that ordinary HTTP mocks cannot simulate:

- time to first token spikes under queueing
- token cadence changes with output length
- partial streams and mid-stream aborts occur
- 429 behavior and retry patterns are provider-specific
- structured outputs fail at higher rates under stress

SimLLM lets you test those behaviors with zero real tokens spent.

## What it does

- OpenAI-compatible API surface with streaming SSE
- Provider profiles that model latency, errors, and cost
- Bot types to generate realistic prompt mixes
- Load-aware drift (latency and error rates increase with traffic)
- Deterministic seeds for repeatable CI runs
- OTel and Prometheus metrics out of the box
- Single static binary for Docker and Kubernetes

## Architecture at a glance

```
Load Generator -> Gateway -> SimLLM (synthetic provider)
                         -> Metrics (OTel/Prometheus)
```

SimLLM integrates at the gateway layer via base_url substitution. No SDK hooks are required.

## Quick start (local)

1) Run SimLLM with a profile and bot mix:

```bash
./simllm serve --config simllm.yaml
```

2) Point your gateway to SimLLM:

```bash
export OPENAI_BASE_URL=http://localhost:8080
```

3) Run your existing load test:

```bash
k6 run tests/llm.js
```

## Example config

```yaml
server:
  listen: 0.0.0.0:8080
  seed: 42

profiles:
  - name: openai_like_v1
    protocol: openai
    latency:
      ttft_ms:
        dist: lognormal
        p50: 420
        p95: 2400
        drift:
          signal: rps
          points:
            - { at: 0, add_ms: 0 }
            - { at: 200, add_ms: 1200 }
      itl_ms:
        dist: normal_pos
        mean: 28
        jitter_pct: 35
    tokens:
      input_overhead_tokens: 12
      output_len_tokens:
        dist: negbin
        mean: 260
        dispersion: 0.35
    streaming:
      abort_midstream:
        probability: 0.004
    errors:
      http:
        429: { base_prob: 0.002 }
        500: { base_prob: 0.001 }
    quality:
      structured_output_invalid_json: { base_prob: 0.01 }
    pricing:
      input_per_1k: 0.01
      output_per_1k: 0.03

bots:
  - name: support_chat
    weight: 0.5
    prompt_set: helpdesk
  - name: tool_user
    weight: 0.3
    prompt_set: tool_calls
  - name: summarizer
    weight: 0.2
    prompt_set: long_context

observability:
  otel:
    enabled: true
    endpoint: http://otel-collector:4318
  prometheus:
    enabled: true
    listen: 0.0.0.0:9090
```

## Bot types (prompt archetypes)

Bot types shape the request mix and stress different gateway behaviors.

- helpdesk: short answers, fast TTFT
- analyst: longer reasoning and structured summaries
- tool_user: tool calls, structured outputs
- retriever: large context windows and citations
- summarizer: long prompts and long outputs
- safety_edge: higher refusal probabilities
- conversational: multi-turn, high context reuse

## Documentation

- docs/overview.md
- docs/gateway-integration.md
- docs/provider-profiles.md
- docs/bot-types.md
- docs/observability.md
- docs/deployment.md
- docs/roadmap.md

## Roadmap snapshot

- Phase 1: Core realism engine (OpenAI-compatible server, profile engine, streaming)
- Phase 2: Gateway integration hardening (presets, deterministic CI mode, exporters)
- Phase 3: Bot types and prompt mixes (built-in bots, multi-turn, tool-call stress)
- Phase 4: Maximum realism features (partial streams, retry cost models, quality degradation)
- Phase 5: Profile fitting tools (trace import, regression detection, calibration)
- Phase 6: Protocol expansion (Anthropic-style messages, multi-provider composition)

See docs/roadmap.md for details.

## Status

This repository currently contains design documentation and configuration examples. Implementation details will land iteratively with the roadmap.
