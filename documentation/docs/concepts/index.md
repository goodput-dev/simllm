# Concepts

Understand the core concepts behind SimLLM's realistic LLM simulation.

## Overview

SimLLM simulates real LLM provider behavior by modeling:

- **Latency patterns** - Time to first token (TTFT) and inter-token latency (ITL)
- **Load drift** - Behavior changes under increased traffic
- **Error injection** - Rate limits, server errors, timeouts
- **Quality degradation** - Refusals, malformed outputs, shortened responses
- **Determinism** - Reproducible results for CI/CD

## Key Concepts

| Concept | Description |
|---------|-------------|
| [Architecture](architecture.md) | System design and data flow |
| [Load Drift](load-drift.md) | How behavior changes with RPS |
| [Determinism](determinism.md) | Reproducible test runs |
| [Streaming](streaming.md) | SSE token streaming behavior |
| [Error Injection](error-injection.md) | Error modes and quality degradation |

## How It Works

```
Request arrives
     │
     ▼
┌─────────────────┐
│  Select Profile │ ← Based on model name
└────────┬────────┘
         │
         ▼
┌─────────────────┐
│   Select Bot    │ ← Weighted random
└────────┬────────┘
         │
         ▼
┌─────────────────┐
│ Check Preflight │ ← Rate limits, errors
│     Errors      │
└────────┬────────┘
         │
         ▼
┌─────────────────┐
│ Generate Stream │ ← TTFT → ITL delays → tokens
└────────┬────────┘
         │
         ▼
   SSE Response
```

## Realism Philosophy

SimLLM prioritizes **behavioral realism** over response content:

1. **Timing is accurate** - TTFT and ITL match real provider distributions
2. **Errors are realistic** - 429s spike under load, timeouts occur mid-stream
3. **Content is synthetic** - Token content is generated, not from real models
4. **Load affects behavior** - Latency and errors increase with RPS

This approach lets you stress-test gateway retry logic, timeout handling, and circuit breakers without incurring real API costs.
