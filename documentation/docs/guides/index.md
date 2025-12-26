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

1. **Capture traces** from your production LLM calls (OpenTelemetry, logs, or middleware)

2. **Run the analysis script** to extract distribution parameters:
   ```bash
   python analyze_traces.py traces.jsonl --model gpt-4o -o profile.yaml
   ```

3. **Validate with SimLLM Bench**:
   ```bash
   simllm bench --gateway litellm -f profile.yaml --duration 5m
   ```

4. **Compare** the benchmark results against your production baseline

See the [full trace-to-profile guide](trace-to-profile.md) for detailed instructions.
