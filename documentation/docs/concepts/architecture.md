# Architecture

Understanding SimLLM's internal architecture and design decisions.

## System Overview

SimLLM is designed as a high-performance, deterministic LLM behavior simulator. It processes requests through a pipeline that mimics real LLM provider behavior while maintaining full control over timing and outputs.

```
┌─────────────────────────────────────────────────────────────────────┐
│                           SimLLM Server                             │
├─────────────────────────────────────────────────────────────────────┤
│                                                                     │
│  ┌──────────────┐    ┌──────────────┐    ┌──────────────────────┐  │
│  │   HTTP API   │───▶│   Router     │───▶│   Request Handler    │  │
│  │  (Axum)      │    │              │    │                      │  │
│  └──────────────┘    └──────────────┘    └──────────┬───────────┘  │
│                                                      │              │
│                                                      ▼              │
│  ┌──────────────┐    ┌──────────────┐    ┌──────────────────────┐  │
│  │   Profile    │◀───│   Selector   │◀───│   Request Context    │  │
│  │   Store      │    │              │    │   (model, seed)      │  │
│  └──────────────┘    └──────────────┘    └──────────────────────┘  │
│                                                      │              │
│                                                      ▼              │
│  ┌──────────────┐    ┌──────────────┐    ┌──────────────────────┐  │
│  │  Bot Types   │───▶│  Generator   │───▶│   Response Stream    │  │
│  │              │    │              │    │   (SSE chunks)       │  │
│  └──────────────┘    └──────────────┘    └──────────────────────┘  │
│                                                      │              │
│                                                      ▼              │
│  ┌──────────────────────────────────────────────────────────────┐  │
│  │                    Observability Layer                        │  │
│  │         (OpenTelemetry Traces, Prometheus Metrics)           │  │
│  └──────────────────────────────────────────────────────────────┘  │
│                                                                     │
└─────────────────────────────────────────────────────────────────────┘
```

## Crate Structure

SimLLM is organized as a Cargo workspace with specialized crates:

```
simllm/
├── crates/
│   ├── simllm-core/       # Core types, config, profiles, bots
│   ├── simllm-store/      # State management and persistence
│   ├── simllm-ipc/        # Inter-process communication
│   ├── simllm-generator/  # Response generation engine
│   ├── simllm-server/     # HTTP server and API
│   └── simllm-telemetry/  # Observability (OTel, Prometheus)
└── src/                   # Binary entry point
```

### simllm-core

The foundation crate containing:

- **Configuration types**: YAML parsing and validation
- **Profile definitions**: Latency, tokens, errors, quality settings
- **Bot types**: Conversation patterns and weights
- **Distribution types**: Statistical distribution implementations

### simllm-store

Manages runtime state:

- **Profile store**: Loaded profiles and selection logic
- **Bot store**: Bot configurations and weighted selection
- **Request tracking**: Active requests, RPS calculation
- **Persistence**: Optional state persistence to disk

### simllm-generator

The response generation engine:

- **Token generation**: Synthetic content with configurable vocabulary
- **Timing simulation**: TTFT, ITL delays with jitter
- **Error injection**: Rate limits, timeouts, server errors
- **Quality degradation**: Refusals, truncation, repetition

### simllm-server

HTTP server implementation:

- **OpenAI-compatible API**: `/v1/chat/completions`, `/v1/models`
- **Health endpoints**: `/health`, `/ready`
- **Metrics endpoint**: `/metrics`
- **Artifacts endpoints**: `/artifacts/*`

### simllm-telemetry

Observability infrastructure:

- **OpenTelemetry**: OTLP exporter, span attributes
- **Prometheus**: Metrics registry, histogram buckets
- **Logging**: Structured logging with tracing

## Request Flow

### 1. Request Reception

```rust
// Incoming request is parsed
POST /v1/chat/completions
{
  "model": "gpt-4o",
  "messages": [...],
  "stream": true
}
```

### 2. Profile Selection

The router matches the `model` field against configured profiles:

```
Request model: "gpt-4o"
         │
         ▼
┌─────────────────┐
│ Profile Lookup  │
│                 │
│ gpt-4o ────────▶│ Match found
│ gpt-4o-mini     │
│ claude-3        │
└─────────────────┘
         │
         ▼
   Selected: gpt-4o profile
```

### 3. Bot Selection

A bot type is selected based on weights:

```
Configured bots:
  helpdesk:  50% ─┐
  analyst:   30% ─┼─▶ Weighted random selection
  tool_user: 20% ─┘
         │
         ▼
   Selected: helpdesk bot
```

### 4. Load-Aware Adjustments

Current RPS affects behavior parameters:

```
Current RPS: 45
         │
         ▼
┌─────────────────────────────────────┐
│ Load Drift Interpolation            │
│                                     │
│ Baseline TTFT: 200ms               │
│ Under load:    500ms (at 100 RPS)  │
│                                     │
│ Interpolated:  335ms               │
└─────────────────────────────────────┘
```

### 5. Response Generation

The generator produces tokens with appropriate timing:

```
┌─────────────────────────────────────────────┐
│ Token Generation Timeline                    │
│                                             │
│ ──┬──────────┬───┬───┬───┬───┬──────────▶  │
│   │          │   │   │   │   │              │
│   │   TTFT   │ITL│ITL│ITL│ITL│              │
│   │  335ms   │45 │52 │48 │50 │              │
│   │          │ms │ms │ms │ms │              │
│   ▼          ▼   ▼   ▼   ▼   ▼              │
│ Request    Token Token Token Token          │
│ Start        1    2    3    4   ...         │
└─────────────────────────────────────────────┘
```

### 6. Error Injection (if triggered)

Based on profile error rates:

```
Error check:
  Rate limit (429): 1% chance
  Server error (500): 0.1% chance
  Timeout: 0.5% chance
         │
         ▼
  Random roll: 0.3%
         │
         ▼
  Trigger: Rate limit error (429)
```

## Determinism Model

SimLLM achieves reproducibility through careful seeding:

```
Global Seed (42)
      │
      ├──▶ Request 1 Seed: hash(42, request_id_1)
      │         │
      │         ├──▶ Profile selection
      │         ├──▶ Bot selection
      │         ├──▶ Token content
      │         ├──▶ Latency sampling
      │         └──▶ Error decisions
      │
      ├──▶ Request 2 Seed: hash(42, request_id_2)
      │         └──▶ ...
      │
      └──▶ Request N Seed: hash(42, request_id_n)
                └──▶ ...
```

Each request derives its own RNG from the global seed combined with request-specific data, ensuring:

- Same global seed + same request = same behavior
- Different requests get independent randomness
- Load order doesn't affect individual request outcomes

## Streaming Architecture

SSE streaming is implemented with backpressure-aware channels:

```
┌──────────────────────────────────────────────────────────┐
│ Streaming Pipeline                                        │
│                                                          │
│  Generator          Channel         HTTP Response        │
│  ┌────────┐        ┌───────┐       ┌──────────────┐     │
│  │ Token  │──────▶│ MPSC  │─────▶│ SSE Encoder  │     │
│  │ Source │        │ Queue │       │              │     │
│  └────────┘        └───────┘       └──────────────┘     │
│       │                                   │              │
│       │            Backpressure           │              │
│       ◀───────────────────────────────────┘              │
│                                                          │
│  If client slow: Generator pauses                        │
│  If client disconnects: Stream aborts cleanly            │
└──────────────────────────────────────────────────────────┘
```

## Memory Model

SimLLM is designed for low memory footprint:

- **No conversation history storage**: Each request is independent
- **Streaming output**: Tokens sent immediately, not buffered
- **Shared profiles**: Profiles loaded once, referenced by all requests
- **Bounded metrics**: Histogram buckets have fixed cardinality

Typical memory usage:

| Component | Memory |
|-----------|--------|
| Base runtime | ~10 MB |
| Per profile | ~1 KB |
| Per active request | ~5 KB |
| Metrics registry | ~500 KB |

## Concurrency Model

SimLLM uses Tokio for async I/O:

```
┌─────────────────────────────────────────────┐
│ Tokio Runtime                               │
│                                             │
│  ┌─────────────┐  ┌─────────────┐          │
│  │   Worker    │  │   Worker    │  ...     │
│  │   Thread    │  │   Thread    │          │
│  └──────┬──────┘  └──────┬──────┘          │
│         │                │                  │
│         ▼                ▼                  │
│  ┌──────────────────────────────────────┐  │
│  │         Task Scheduler               │  │
│  │                                      │  │
│  │  Request 1 ─┐                        │  │
│  │  Request 2 ─┼─▶ Cooperative          │  │
│  │  Request 3 ─┤   Multitasking         │  │
│  │  ...       ─┘                        │  │
│  └──────────────────────────────────────┘  │
└─────────────────────────────────────────────┘
```

- **Non-blocking I/O**: All network operations are async
- **Work stealing**: Tasks distributed across worker threads
- **Cooperative yielding**: Long operations yield to scheduler
- **Graceful shutdown**: In-flight requests complete on SIGTERM

## Extension Points

### Custom Distributions

Implement the `Distribution` trait:

```rust
pub trait Distribution: Send + Sync {
    fn sample(&self, rng: &mut impl Rng) -> f64;
}
```

### Custom Token Generators

Implement the `TokenSource` trait:

```rust
pub trait TokenSource: Send + Sync {
    fn next_token(&mut self) -> Option<String>;
}
```

### Custom Error Modes

Add new error types to the generator's error injection system.

## Performance Characteristics

| Metric | Value |
|--------|-------|
| Request overhead | < 1ms |
| Memory per request | ~5 KB |
| Max concurrent requests | 10,000+ |
| Startup time | < 100ms |
| Shutdown time | < 5s |

## Design Principles

1. **Behavior fidelity over content fidelity**: Timing and error patterns matter more than response content
2. **Determinism by default**: Same inputs produce same outputs
3. **Observable by design**: Built-in metrics and tracing
4. **Minimal dependencies**: Core functionality with optional features
5. **Configuration over code**: Behavior changes without recompilation
