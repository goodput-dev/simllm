# Concepts

Understand the realism model behind SimLLM's synthetic LLM behavior.

## Overview

SimLLM is a synthetic upstream: it never calls a real provider. Instead it generates each response entirely in-process from a seeded RNG, modeling the behaviors that actually break LLM gateways:

- **Latency** — time to first token (TTFT) and inter-token latency (ITL), sampled from configurable distributions
- **Load drift** — TTFT, ITL, and the 429 rate-limit probability rise with current RPS
- **Error injection** — rate limits (429), server errors (500), and timeouts
- **Quality degradation** — refusals, invalid structured output, and degrade modes
- **Determinism** — same seed + same request order ⇒ identical behavior, so CI runs reproduce

Because all of this is local and deterministic, SimLLM also runs fully offline — see [Trust & Supply Chain](../trust/index.md).

## Key Concepts

| Concept | Description |
|---------|-------------|
| [Architecture](architecture.md) | Crate layout and the per-request pipeline |
| [Determinism](determinism.md) | Seeding model and reproducible runs |
| [Load Drift](load-drift.md) | How behavior changes with RPS via drift points |
| [Streaming](streaming.md) | SSE token cadence, TTFT/ITL, mid-stream abort |
| [Error Injection](error-injection.md) | 429/500/timeout, refusals, quality degradation |

## How a request is handled

```
Request arrives (POST /v1/chat/completions)
     │
     ▼
┌────────────────────┐
│ Select profile     │ ← matched by the request's `model` name
└─────────┬──────────┘
          │
          ▼
┌────────────────────┐
│ Derive request RNG │ ← request `seed`, else next ordered seed from the dispenser
└─────────┬──────────┘
          │
          ▼
┌────────────────────┐
│ Sample load (RPS)  │ ← sliding-window RPS feeds drift interpolation
└─────────┬──────────┘
          │
          ▼
┌────────────────────┐
│ Pre-flight checks  │ ← 429? 500? refusal?  (one RNG stream, in order)
└─────────┬──────────┘
          │
          ▼
┌────────────────────┐
│ Sample TTFT        │ ← + drift; then check timeout
└─────────┬──────────┘
          │
          ▼
┌────────────────────┐
│ Generate + stream  │ ← per-token ITL sleep; possible mid-stream abort / degrade
└─────────┬──────────┘
          │
          ▼
  SSE chunks → [DONE]   (or complete JSON for non-streaming)
```

All random draws for a single request come from **one** `ChaCha8Rng` stream seeded once, so the order of checks above is part of what makes a request reproducible.

## Realism philosophy

SimLLM prioritizes **behavioral realism** over response content:

1. **Timing is the product** — TTFT and ITL match the distributions you configure; content is synthetic filler.
2. **Errors are realistic** — 429s climb under load, timeouts fire after TTFT, streams abort mid-flight.
3. **Load affects behavior** — latency and the rate-limit probability interpolate with current RPS.
4. **Determinism by default** — fix `server.seed` (or pass a per-request `seed`) and runs reproduce.

This lets you stress-test gateway retry logic, timeout handling, circuit breakers, and fallbacks without incurring real API costs — and without phoning home.
