# Architecture

Understanding SimLLM's internal architecture and design decisions.

## System overview

SimLLM is a deterministic, synthetic LLM behavior simulator. It processes each request through a pipeline that mimics real provider behavior — latency, errors, streaming cadence, cost — while keeping full, reproducible control over timing and outputs. It never proxies to a real model: every response is generated locally from a seeded RNG.

```
┌─────────────────────────────────────────────────────────────────────┐
│                           SimLLM Server (Axum)                       │
├─────────────────────────────────────────────────────────────────────┤
│                                                                     │
│  HTTP API ──▶ Router ──▶ Chat handler                               │
│                              │                                       │
│                              ▼                                       │
│   Profile store ◀── model lookup        LoadTracker (sliding RPS)   │
│                              │                    │                  │
│                              ▼                    ▼                  │
│   SeedDispenser ──▶ TokenStreamGenerator ──▶ TimingCalculator       │
│        (per-request ChaCha8Rng)                   │                  │
│                              │                    ▼                  │
│                              ▼            drift interpolation        │
│                    SSE chunks / JSON                                 │
│                              │                                       │
│                              ▼                                       │
│              Observability (Prometheus metrics, opt-in OTel)        │
└─────────────────────────────────────────────────────────────────────┘
```

## Crate structure

SimLLM is a Cargo workspace of focused crates (see `Cargo.toml`):

| Crate | Responsibility |
|-------|----------------|
| `simllm-core` | Config types, profiles, bots, and the `Distribution` enum |
| `simllm-store` | Runtime state and optional persistence (`storage.path`) |
| `simllm-ipc` | Inter-process communication |
| `simllm-generator` | Response generation: timing, content, errors, abort, degrade |
| `simllm-server` | Axum HTTP server and OpenAI/Anthropic-compatible routes |
| `simllm-telemetry` | Prometheus metrics and OpenTelemetry export |
| `simllm-traffic` | Traffic generator with personas and TUI |
| `simllm-bench` | Built-in load-testing harness |
| `simllm-fitter` | Fit profiles from captured traces |
| `simllm-proxy` | Proxy/forwarding component |

The main binary is `simllm`; run it with `simllm serve --config <file>`.

### simllm-core

- **Configuration types** — YAML parsing and validation for `server`, `profiles`, `bots`, `observability`, `storage`.
- **`Distribution`** — the statistical distributions (`lognormal`, `gamma`, `normal_pos`, `negbin`, `beta`); serde-tagged on the `dist` key.
- **Profiles** — `ProviderProfile` with `latency`, `tokens`, `streaming`, `errors`, `quality`, `pricing`.
- **Bots** — weighted prompt-mix definitions and the `BotSelector`.

### simllm-generator

- **`TimingCalculator`** — samples TTFT/ITL with load-aware drift; decides errors, refusals, aborts, and degrade modes.
- **`TokenStreamGenerator`** — owns one per-request `ChaCha8Rng` and produces streaming token chunks or a complete response.
- **`ContentGenerator`** — synthetic token content, plus refusal / invalid-JSON / degraded variants.
- **`SeedDispenser`** — hands out deterministic per-request seeds in arrival order.

### simllm-server

OpenAI-compatible HTTP API plus health, metrics, and artifacts endpoints (see [API Reference](../api/index.md)).

## Request flow

### 1. Reception

```
POST /v1/chat/completions
{
  "model": "openai_like_v1",
  "messages": [...],
  "stream": true,
  "seed": 123            // optional — pins this request's RNG
}
```

### 2. Profile selection

The handler matches the request's `model` field against configured profile `name`s. `/v1/models` lists those names (owned by `simllm`).

### 3. Per-request seeding

```
request.seed present?
   ├─ yes → use it directly
   └─ no  → SeedDispenser.next_seed()  =  base_seed + counter * 0x9E3779B97F4A7C15
                                          (counter increments per request, in arrival order)
            │
            ▼
   ChaCha8Rng::seed_from_u64(seed)   ← one RNG stream for the whole request
```

See [Determinism](determinism.md) for the full model.

### 4. Load-aware adjustment

A sliding-window `LoadTracker` (default 1-second window) computes current RPS. That value is fed into drift interpolation for TTFT, ITL, and the 429 probability. (The `drift.signal` field accepts `rps` or `queue_depth`, but the runtime currently feeds RPS as the drift input regardless.)

### 5. Pre-flight checks

Before any tokens, in this fixed order off the single RNG stream: rate limit (429) → server error (500) → refusal. The first that fires short-circuits the response.

### 6. Generation

```
Token timeline
 ──┬──────────┬───┬───┬───┬──────▶
   │   TTFT   │ITL│ITL│ITL│
   ▼          ▼   ▼   ▼   ▼
 start       tok1 tok2 tok3 ...
```

TTFT is sampled (plus drift), a timeout may be injected, then for each token an ITL is sampled and slept before the chunk is emitted. A mid-stream abort or a quality-degrade mode may apply. See [Streaming](streaming.md) and [Error Injection](error-injection.md).

## Determinism model

```
server.seed (or random nanos if unset)
      │
      ├─ request 1 → seed = base + 0·k      → ChaCha8Rng → all draws
      ├─ request 2 → seed = base + 1·k      → ChaCha8Rng → all draws
      └─ request N → seed = base + (N-1)·k  (k = 0x9E3779B97F4A7C15)
```

A request may instead carry its own `seed`, which is used verbatim. Same `server.seed` + same request order (or same explicit per-request `seed`) ⇒ identical behavior. See [Determinism](determinism.md).

## Streaming architecture

SSE is produced with an `async_stream` generator wrapped in Axum's `Sse` (keep-alive every 15s). The generator yields a role chunk, then content chunks paced by sampled ITL sleeps, then a final chunk with `finish_reason: "stop"` — or, on abort, it stops early and the stream surfaces `StreamAborted`. Every stream terminates with `data: [DONE]`. See [Streaming](streaming.md).

## Design principles

1. **Behavior fidelity over content fidelity** — timing and error patterns matter more than wording.
2. **Determinism by default** — same inputs produce same outputs.
3. **Offline & dependency-light** — no external calls, a small signed binary ([Trust](../trust/index.md)).
4. **Observable** — built-in Prometheus metrics and opt-in OTel.
5. **Configuration over code** — change behavior in YAML without recompiling.
