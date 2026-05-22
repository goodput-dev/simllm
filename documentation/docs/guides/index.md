# Guides

Practical guides for common SimLLM workflows and use cases.

## Featured Guide

<div class="grid cards" markdown>

-   :material-chart-timeline:{ .lg .middle } **Trace to Profile**

    ---

    Create realistic SimLLM profiles from production LLM traces. Capture real latencies, token distributions, and error rates to simulate actual provider behavior.

    [:octicons-arrow-right-24: Create profiles from traces](trace-to-profile.md)

</div>

## All Guides

| Guide | Description |
|-------|-------------|
| [**Creating Profiles from Traces**](trace-to-profile.md) | Capture production metrics and convert them to SimLLM profiles |
| [Gateway Load Testing](../integration/load-testing.md) | Benchmark LLM gateways with realistic synthetic load |
| [CI/CD Integration](../integration/testing.md) | Add SimLLM to your test pipeline |
| [Kubernetes Deployment](../deployment/kubernetes.md) | Deploy SimLLM in production-like environments |

## Why Profile from Traces?

SimLLM profiles are most valuable when they accurately reflect real-world behavior:

```
┌─────────────────────────────────────────────────────────────────────────┐
│                     Trace-Based Testing Workflow                        │
├─────────────────────────────────────────────────────────────────────────┤
│                                                                         │
│   Production         Capture         Analyze         Test               │
│   ┌─────────┐       ┌───────┐       ┌───────┐       ┌───────┐          │
│   │ OpenAI  │──────►│Traces │──────►│Profile│──────►│SimLLM │          │
│   │ Claude  │       │ JSONL │       │ YAML  │       │ Bench │          │
│   │ etc.    │       └───────┘       └───────┘       └───────┘          │
│   └─────────┘                                            │              │
│        ▲                                                 │              │
│        │              Validate & Iterate                 │              │
│        └─────────────────────────────────────────────────┘              │
│                                                                         │
└─────────────────────────────────────────────────────────────────────────┘
```

### Benefits

- **Realistic load testing** - Test against actual latency distributions, not theoretical values
- **Regression detection** - Catch gateway configuration issues before they hit production
- **Capacity planning** - Model real traffic patterns for infrastructure decisions
- **Cost estimation** - Accurate token counts for budget forecasting

## Quick Start

There are two ways to turn traces into a SimLLM profile:

- **Built-in fitter** — `simllm fit` (powered by the `simllm-fitter` crate)
  reads a trace file (`.json` or `.csv`) and emits a profile YAML directly. To
  *collect* traces from live traffic first, run `simllm proxy` as a recording
  pass-through.
- **Analysis script** — `scripts/analyze_traces.py` for a quick,
  dependency-light JSONL analysis when you don't want to run a binary.

```bash
# Option A: native fitter
simllm fit --input traces.json --output profile.yaml --model gpt-4o

# Option B: analysis script
python scripts/analyze_traces.py traces.jsonl --model gpt-4o -o profile.yaml
```

Then validate against your production baseline:

```bash
simllm serve --config profile.yaml &
simllm bench --gateway litellm -f profile.yaml --duration 5m --export-json results.json
```

See the [full trace-to-profile guide](trace-to-profile.md) for detailed instructions.
