# SimLLM

**Synthetic LLM provider for gateway testing**

SimLLM is a realism layer for LLM gateways. It acts as a synthetic upstream provider that behaves like real models under load: streaming token timing, refusal and error patterns, cost accounting, and quality degradation.

Load generators (k6, Locust, JMeter) drive traffic; SimLLM makes the responses realistic without spending money on real providers.

## Why SimLLM?

LLM infrastructure breaks in ways that ordinary HTTP mocks cannot simulate:

- **Time to first token spikes** under queueing
- **Token cadence changes** with output length
- **Partial streams and mid-stream aborts** occur
- **429 behavior and retry patterns** are provider-specific
- **Structured outputs fail** at higher rates under stress

SimLLM lets you test those behaviors with zero real tokens spent.

## Key Features

| Feature | Description |
|---------|-------------|
| **OpenAI-compatible API** | Drop-in replacement with streaming SSE |
| **Provider Profiles** | Model latency, errors, and cost realistically |
| **Bot Types** | Generate realistic prompt mixes |
| **Load-aware Drift** | Latency and errors increase with traffic |
| **Deterministic Seeds** | Repeatable CI runs |
| **Observability** | OpenTelemetry and Prometheus out of the box |
| **Single Binary** | Easy Docker and Kubernetes deployment |

## Architecture

```
┌─────────────────┐     ┌─────────────┐     ┌─────────────────┐
│  Load Generator │────>│   Gateway   │────>│     SimLLM      │
│  (k6, Locust)   │     │  (LiteLLM)  │     │ (synthetic LLM) │
└─────────────────┘     └─────────────┘     └────────┬────────┘
                                                      │
                                            ┌─────────▼─────────┐
                                            │  Metrics/Traces   │
                                            │ (OTel/Prometheus) │
                                            └───────────────────┘
```

SimLLM integrates at the gateway layer via `base_url` substitution. No SDK hooks required.

## Quick Start

**1. Run SimLLM:**

```bash
./simllm --config simllm.yaml
```

**2. Point your gateway:**

```bash
export OPENAI_BASE_URL=http://localhost:8080
```

**3. Run your load test:**

```bash
k6 run tests/llm.js
```

## Example Configuration

```yaml
server:
  listen: 0.0.0.0:8080
  seed: 42

profiles:
  - name: gpt-4o
    protocol: openai
    latency:
      ttft_ms:
        dist: lognormal
        p50: 420
        p95: 2400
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
    errors:
      http:
        429: { base_prob: 0.002 }
        500: { base_prob: 0.001 }

bots:
  - name: helpdesk
    weight: 0.5
  - name: tool_user
    weight: 0.3
  - name: summarizer
    weight: 0.2

observability:
  prometheus:
    enabled: true
```

## Bot Types

Bot types shape the request mix and stress different gateway behaviors:

| Bot Type | Description |
|----------|-------------|
| `helpdesk` | Short answers, fast TTFT |
| `analyst` | Longer reasoning, structured summaries |
| `tool_user` | Tool calls, structured outputs |
| `retriever` | Large context windows, citations |
| `summarizer` | Long prompts and outputs |
| `safety_edge` | Higher refusal probabilities |
| `conversational` | Multi-turn, high context reuse |

## Create Profiles from Production Traces

The most powerful SimLLM workflow: **capture real LLM traces and replay them in testing**.

```
┌──────────────┐      ┌──────────────┐      ┌──────────────┐      ┌──────────────┐
│  Production  │─────►│   Capture    │─────►│   Analyze    │─────►│   SimLLM     │
│  LLM Calls   │      │   Traces     │      │   & Profile  │      │   Bench      │
└──────────────┘      └──────────────┘      └──────────────┘      └──────────────┘
     Real $$$              JSONL              YAML Config         Zero Cost Test
```

**Why profile from traces?**

- Test against **actual latency distributions**, not guesses
- Catch gateway regressions **before production**
- Model **real load patterns** for capacity planning

[:octicons-arrow-right-24: Create profiles from traces](guides/trace-to-profile.md){ .md-button .md-button--primary }

## Built-in Benchmarking

SimLLM includes a load testing harness with real-time TUI:

```bash
# Benchmark with LiteLLM gateway
simllm bench --gateway litellm --demo-profile gpt4-like --duration 5m

# Use a custom profile from production traces
simllm bench --gateway portkey -f my-profile.yaml --concurrency 50
```

<div class="grid" markdown>

```
┌────────────────────────────────────────────┐
│ SimLLM Bench     Gateway: LiteLLM   02:30  │
├────────────────────────────────────────────┤
│ Progress [███████████████░░░░░░░░░░░] 62%  │
├────────────────────────────────────────────┤
│ RPS: 142.3        TTFT p50: 487ms          │
│ Active: 10        TTFT p95: 2134ms         │
│ Success: 99.2%    Total p50: 1.2s          │
├────────────────────────────────────────────┤
│ RPS: ▁▂▃▅▆▇█▇▆▅▄▃▂▃▄▅▆▇█▇▆▅▃▂▁▂▃▄▅▆       │
└────────────────────────────────────────────┘
```

| Demo Profile | TTFT p50 | Use Case |
|--------------|----------|----------|
| `gpt4-like` | 450ms | Standard testing |
| `gpt4-mini-like` | 180ms | Fast responses |
| `claude3-like` | 800ms | Slow TTFT |
| `error-prone` | 500ms | 15% errors |
| `high-load` | 300ms | Drift testing |

</div>

## Next Steps

<div class="grid cards" markdown>

-   :material-chart-timeline:{ .lg .middle } **Trace to Profile**

    ---

    Create SimLLM profiles from production LLM traces

    [:octicons-arrow-right-24: Guide](guides/trace-to-profile.md)

-   :material-rocket-launch:{ .lg .middle } **Getting Started**

    ---

    Install SimLLM and run your first test in 5 minutes

    [:octicons-arrow-right-24: Quick Start](getting-started/quickstart.md)

-   :material-cog:{ .lg .middle } **Configuration**

    ---

    Learn how to configure profiles, bots, and observability

    [:octicons-arrow-right-24: Configuration Guide](configuration/index.md)

-   :material-speedometer:{ .lg .middle } **Load Testing**

    ---

    Benchmark your gateway with `simllm bench`

    [:octicons-arrow-right-24: Load Testing](integration/load-testing.md)

</div>
