# Creating Profiles from Production Traces

One of SimLLM's most powerful capabilities is **replaying real production behavior** in your test environment. By capturing traces from actual LLM API calls, you can create profiles that accurately simulate your specific usage patterns, latencies, and error rates.

## Why Profile from Traces?

| Benefit | Description |
|---------|-------------|
| **Realistic Testing** | Test against actual latency distributions, not guesses |
| **Regression Detection** | Catch gateway issues before they hit production |
| **Capacity Planning** | Model real load patterns for scaling decisions |
| **Cost Estimation** | Accurate token distributions for budget forecasting |

## What to Capture

For accurate simulation, capture these metrics from production:

```
┌─────────────────────────────────────────────────────────────────┐
│                    LLM Request Lifecycle                        │
├─────────────────────────────────────────────────────────────────┤
│                                                                 │
│  Request ──► [TTFT] ──► Token ──► Token ──► ... ──► Complete   │
│              ▲           │         │                 │          │
│              │           └─[ITL]───┘                 │          │
│              │                                       │          │
│              └──────────── Total Latency ────────────┘          │
│                                                                 │
└─────────────────────────────────────────────────────────────────┘
```

### Required Metrics

| Metric | Field | Description |
|--------|-------|-------------|
| **TTFT** | Time to First Token | Time from request to first streamed chunk |
| **ITL** | Inter-Token Latency | Time between consecutive tokens |
| **Output Tokens** | Token count | Number of tokens in response |
| **Input Tokens** | Token count | Prompt tokens (including system) |
| **Status Code** | HTTP status | Success/error codes (200, 429, 500, etc.) |

### Optional Metrics

| Metric | Purpose |
|--------|---------|
| Request timestamp | For time-of-day patterns |
| Model name | Per-model profiling |
| Prompt type | Different behaviors per use case |
| Abort events | Mid-stream disconnections |

## Two Paths: Native Fitter vs. Analysis Script

SimLLM gives you two ways to fit a profile from traces:

| Path | Tool | When to use |
|------|------|-------------|
| **Native fitter** | `simllm fit` (the `simllm-fitter` crate) | You have a trace file (`.json` or `.csv`) and want a profile YAML straight from the SimLLM binary — no Python. |
| **Analysis script** | [`scripts/analyze_traces.py`](https://github.com/goodput-dev/simllm/blob/main/scripts/analyze_traces.py) | Quick exploratory analysis of a JSONL file with printed percentiles. |

To *collect* the traces in the first place, you can also run SimLLM's recording
proxy in front of your real provider:

```bash
# Record real traffic to a trace file, then fit from it
simllm proxy --upstream https://api.openai.com --listen 0.0.0.0:8080 --output traces.json
simllm fit --input traces.json --output profile.yaml --model gpt-4o
```

`simllm fit` flags:

| Flag | Description | Default |
|------|-------------|---------|
| `-i, --input` | Input trace file (`.json` or `.csv`) | required |
| `-o, --output` | Output profile YAML | required |
| `--model` | Filter traces by model name | all |
| `--name` | Name for the fitted profile | `fitted_profile` |
| `--min-samples` | Minimum samples required to fit | `30` |

`simllm proxy` flags:

| Flag | Description | Default |
|------|-------------|---------|
| `--upstream` | Upstream LLM API URL to forward to | required |
| `--listen` | Address to listen on | `0.0.0.0:8080` |
| `-o, --output` | Captured-traces output file (JSON) | — |
| `--api-key` | API key passed upstream (env `LLM_API_KEY`) | — |

The rest of this guide walks through the analysis-script path (and the metrics
to capture), which produces the same profile schema as the native fitter.

## Capturing Traces

### Option 1: OpenTelemetry Instrumentation

If your gateway or application uses OpenTelemetry, add spans for LLM calls:

```python
from opentelemetry import trace
from opentelemetry.trace import SpanKind
import time

tracer = trace.get_tracer(__name__)

async def call_llm(prompt: str, model: str):
    with tracer.start_as_current_span(
        "llm.chat.completion",
        kind=SpanKind.CLIENT,
        attributes={
            "llm.model": model,
            "llm.prompt_tokens": count_tokens(prompt),
        }
    ) as span:
        start = time.perf_counter()
        first_token_time = None
        token_times = []
        total_tokens = 0

        async for chunk in stream_completion(prompt, model):
            now = time.perf_counter()

            if first_token_time is None:
                first_token_time = now
                ttft_ms = (first_token_time - start) * 1000
                span.set_attribute("llm.ttft_ms", ttft_ms)
            else:
                itl_ms = (now - token_times[-1]) * 1000
                token_times.append(now)

            total_tokens += 1
            yield chunk

        span.set_attribute("llm.completion_tokens", total_tokens)
        span.set_attribute("llm.total_latency_ms", (time.perf_counter() - start) * 1000)
```

### Option 2: Gateway Logs

Parse structured logs from your LLM gateway. Example LiteLLM log format:

```json
{
  "timestamp": "2024-01-15T10:30:45Z",
  "model": "gpt-4o",
  "status": 200,
  "ttft_ms": 523,
  "total_latency_ms": 2847,
  "prompt_tokens": 156,
  "completion_tokens": 234
}
```

### Option 3: Middleware Capture

Add middleware to capture metrics:

```python
# FastAPI middleware example
import time
from collections import defaultdict

metrics_store = defaultdict(list)

@app.middleware("http")
async def capture_llm_metrics(request, call_next):
    if "/v1/chat/completions" in request.url.path:
        start = time.perf_counter()
        response = await call_next(request)

        metrics_store["requests"].append({
            "model": request.state.model,
            "ttft_ms": request.state.ttft_ms,
            "itl_ms": request.state.itl_samples,
            "output_tokens": request.state.completion_tokens,
            "status": response.status_code,
            "total_ms": (time.perf_counter() - start) * 1000
        })

        return response
    return await call_next(request)
```

## Analyzing Traces

Once you have captured traces, analyze them to extract distribution parameters.

### Python Analysis Script

```python
#!/usr/bin/env python3
"""
Analyze LLM traces and generate SimLLM profile configuration.

Usage:
    python scripts/analyze_traces.py traces.jsonl --model gpt-4o
"""

import json
import numpy as np
from scipy import stats
import argparse

def load_traces(filepath: str, model: str = None):
    """Load traces from JSONL file."""
    traces = []
    with open(filepath) as f:
        for line in f:
            trace = json.loads(line)
            if model is None or trace.get("model") == model:
                traces.append(trace)
    return traces

def analyze_latency(values: list, name: str):
    """Analyze latency distribution and find best-fit parameters."""
    arr = np.array([v for v in values if v is not None and v > 0])

    if len(arr) < 10:
        print(f"  Warning: Only {len(arr)} samples for {name}")
        return None

    # Calculate percentiles
    p50 = np.percentile(arr, 50)
    p95 = np.percentile(arr, 95)
    p99 = np.percentile(arr, 99)

    # For TTFT, log-normal is typically best fit
    # For ITL, normal or gamma works well

    # Fit log-normal
    log_arr = np.log(arr)
    mu = np.mean(log_arr)
    sigma = np.std(log_arr)

    print(f"\n  {name}:")
    print(f"    Samples: {len(arr)}")
    print(f"    p50: {p50:.0f}ms")
    print(f"    p95: {p95:.0f}ms")
    print(f"    p99: {p99:.0f}ms")
    print(f"    Log-normal params: μ={mu:.3f}, σ={sigma:.3f}")

    return {
        "p50": round(p50),
        "p95": round(p95),
        "p99": round(p99),
        "mean": round(np.mean(arr)),
        "std": round(np.std(arr)),
    }

def analyze_tokens(values: list, name: str):
    """Analyze token count distribution."""
    arr = np.array([v for v in values if v is not None and v > 0])

    if len(arr) < 10:
        return None

    mean = np.mean(arr)
    variance = np.var(arr)

    # Negative binomial dispersion parameter
    # variance = mean + mean^2 / r, so r = mean^2 / (variance - mean)
    if variance > mean:
        dispersion = mean ** 2 / (variance - mean)
    else:
        dispersion = 10  # Low variance, use high dispersion

    print(f"\n  {name}:")
    print(f"    Samples: {len(arr)}")
    print(f"    Mean: {mean:.0f}")
    print(f"    Std: {np.std(arr):.0f}")
    print(f"    Min: {np.min(arr)}, Max: {np.max(arr)}")
    print(f"    Neg-binomial dispersion: {dispersion:.2f}")

    return {
        "mean": round(mean),
        "dispersion": round(dispersion, 2),
    }

def analyze_errors(traces: list):
    """Analyze error rates by status code."""
    total = len(traces)
    errors = {}

    for trace in traces:
        status = trace.get("status", 200)
        if status != 200:
            errors[status] = errors.get(status, 0) + 1

    print("\n  Error rates:")
    error_config = {}
    for status, count in sorted(errors.items()):
        rate = count / total
        print(f"    HTTP {status}: {count}/{total} ({rate*100:.2f}%)")
        error_config[status] = round(rate, 4)

    return error_config

def generate_profile(model: str, ttft: dict, itl: dict, tokens: dict, errors: dict):
    """Generate SimLLM profile YAML."""

    profile = f"""profiles:
  - name: {model}
    protocol: openai

    latency:
      ttft_ms:
        dist: lognormal
        p50: {ttft['p50']}
        p95: {ttft['p95']}
      itl_ms:
        dist: normal_pos
        mean: {itl['mean']}
        jitter_pct: {round(itl['std'] / itl['mean'] * 100) if itl['mean'] > 0 else 30}

    tokens:
      output_len_tokens:
        dist: negbin
        mean: {tokens['mean']}
        dispersion: {tokens['dispersion']}

    errors:
      http:"""

    for status, rate in errors.items():
        profile += f"""
        {status}:
          base_prob: {rate}"""

    if not errors:
        profile += """
        429:
          base_prob: 0.001"""

    return profile

def main():
    parser = argparse.ArgumentParser(description="Analyze LLM traces for SimLLM profiling")
    parser.add_argument("traces", help="Path to traces JSONL file")
    parser.add_argument("--model", help="Filter by model name")
    parser.add_argument("--output", "-o", help="Output YAML file")
    args = parser.parse_args()

    print(f"Loading traces from {args.traces}...")
    traces = load_traces(args.traces, args.model)
    print(f"Loaded {len(traces)} traces" + (f" for model {args.model}" if args.model else ""))

    if not traces:
        print("No traces found!")
        return

    # Analyze
    print("\n" + "="*60)
    print("ANALYSIS RESULTS")
    print("="*60)

    ttft = analyze_latency([t.get("ttft_ms") for t in traces], "TTFT")
    itl = analyze_latency([t.get("itl_mean_ms") for t in traces], "ITL (mean)")
    tokens = analyze_tokens([t.get("completion_tokens") for t in traces], "Output Tokens")
    errors = analyze_errors(traces)

    # Generate profile
    model = args.model or traces[0].get("model", "custom-model")
    profile = generate_profile(model, ttft, itl or {"mean": 25, "std": 8}, tokens, errors)

    print("\n" + "="*60)
    print("GENERATED SIMLLM PROFILE")
    print("="*60)
    print(profile)

    if args.output:
        with open(args.output, "w") as f:
            f.write(profile)
        print(f"\nProfile saved to {args.output}")

if __name__ == "__main__":
    main()
```

### Example Trace Format

Create a JSONL file with one trace per line:

```jsonl
{"model":"gpt-4o","ttft_ms":523,"itl_mean_ms":28,"completion_tokens":156,"status":200}
{"model":"gpt-4o","ttft_ms":487,"itl_mean_ms":31,"completion_tokens":203,"status":200}
{"model":"gpt-4o","ttft_ms":1245,"itl_mean_ms":25,"completion_tokens":89,"status":200}
{"model":"gpt-4o","ttft_ms":null,"itl_mean_ms":null,"completion_tokens":0,"status":429}
{"model":"gpt-4o","ttft_ms":612,"itl_mean_ms":29,"completion_tokens":312,"status":200}
```

### Running the Analysis

```bash
# Analyze all traces
python scripts/analyze_traces.py production_traces.jsonl -o simllm-profile.yaml

# Filter by model
python scripts/analyze_traces.py production_traces.jsonl --model gpt-4o -o gpt4o-profile.yaml
```

Example output:

```
Loading traces from production_traces.jsonl...
Loaded 15847 traces for model gpt-4o

============================================================
ANALYSIS RESULTS
============================================================

  TTFT:
    Samples: 15623
    p50: 487ms
    p95: 2134ms
    p99: 4521ms
    Log-normal params: μ=6.189, σ=0.734

  ITL (mean):
    Samples: 15623
    p50: 27ms
    p95: 45ms
    p99: 62ms
    Log-normal params: μ=3.296, σ=0.312

  Output Tokens:
    Samples: 15623
    Mean: 178
    Std: 142
    Min: 1, Max: 2048
    Neg-binomial dispersion: 0.42

  Error rates:
    HTTP 429: 234/15847 (1.48%)
    HTTP 500: 23/15847 (0.15%)
    HTTP 503: 12/15847 (0.08%)
```

## Adding Load Drift

Production systems often show degraded performance under load. Add drift based on your observations:

```yaml
profiles:
  - name: gpt-4o
    latency:
      ttft_ms:
        dist: lognormal
        p50: 487
        p95: 2134
        drift:
          signal: rps
          points:
            # Observed: TTFT increases ~200ms at 100 RPS
            - { at: 0, add_ms: 0 }
            - { at: 50, add_ms: 100 }
            - { at: 100, add_ms: 200 }
            - { at: 200, add_ms: 500 }

    errors:
      http:
        429:
          base_prob: 0.005
          drift:
            signal: rps
            points:
              # Observed: 429s spike above 150 RPS
              - { at: 0, add_prob: 0 }
              - { at: 150, add_prob: 0.02 }
              - { at: 300, add_prob: 0.10 }
```

## Validating Your Profile

After creating a profile, validate it matches production:

### 1. Run SimLLM with the Profile

```bash
simllm serve --config my-profile.yaml
```

### 2. Run a Load Test

```bash
simllm bench --gateway litellm --duration 5m --concurrency 20 --export-json results.json
```

### 3. Compare Distributions

```python
import json
import numpy as np

# Load benchmark results
with open("results.json") as f:
    simllm = json.load(f)

# Load production baseline
with open("production_baseline.json") as f:
    prod = json.load(f)

# Compare TTFT
print("TTFT Comparison:")
print(f"  Production p50: {prod['ttft']['p50_ms']:.0f}ms")
print(f"  SimLLM p50:     {simllm['ttft']['p50_ms']:.0f}ms")
print(f"  Difference:     {abs(prod['ttft']['p50_ms'] - simllm['ttft']['p50_ms']):.0f}ms")
```

## Complete Workflow

```mermaid
flowchart LR
    A[Production Traffic] --> B[Capture Traces]
    B --> C[Export JSONL]
    C --> D[Run Analysis Script]
    D --> E[Generate Profile YAML]
    E --> F[Add Drift Rules]
    F --> G[Validate with Bench]
    G --> H{Matches Production?}
    H -->|No| F
    H -->|Yes| I[Use in CI/CD]
```

## Tips for Accurate Profiles

1. **Capture during peak hours** - Include high-load periods for realistic drift modeling

2. **Segment by prompt type** - Different use cases may have different latency characteristics

3. **Update periodically** - Provider behavior changes; refresh profiles quarterly

4. **Include rare events** - Capture enough data to model p99 and error rates accurately

5. **Validate continuously** - Compare SimLLM metrics against production dashboards

## Next Steps

- [Load Testing Guide](../integration/load-testing.md) - Use your profile for load testing
- [Distributions Reference](../configuration/distributions.md) - Fine-tune distribution parameters
- [Load Drift](../concepts/load-drift.md) - Model degradation under load
