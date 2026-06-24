# Provider Profiles

Profiles define how SimLLM simulates LLM provider behavior including latency, tokens, errors, and pricing.

## Profile Structure

```yaml
profiles:
  - name: gpt-4o                    # Model name (matches request)
    protocol: openai                # Protocol type ("openai" or "anthropic")
    model_family: chat              # Optional free-form grouping label

    latency:                        # Timing configuration
      ttft_ms: ...                  # Time to first token
      itl_ms: ...                   # Inter-token latency

    tokens:                         # Token configuration
      input_overhead_tokens: 10
      output_len_tokens: ...

    streaming:                      # Streaming behavior
      abort_midstream: ...

    errors:                         # Error injection
      http: ...
      timeout: ...

    quality:                        # Quality degradation
      refusal: ...
      structured_output_invalid_json: ...
      degrade_modes: ...

    pricing:                        # Cost tracking
      input_per_1k: 0.01
      output_per_1k: 0.03
```

## Latency Configuration

### Time to First Token (TTFT)

```yaml
latency:
  ttft_ms:
    dist: lognormal
    p50: 500          # Median: 500ms
    p95: 2500         # 95th percentile: 2.5s
    drift:
      signal: rps
      points:
        - { at: 0, add_ms: 0 }
        - { at: 100, add_ms: 500 }
        - { at: 500, add_ms: 2000 }
```

| Field | Description |
|-------|-------------|
| `dist` | Distribution type (`lognormal`, `gamma`, `normal_pos`, `negbin`, `beta`) |
| `p50` | Median value in milliseconds (lognormal) |
| `p95` | 95th percentile in milliseconds (lognormal) |
| `drift` | Load-based adjustment (optional) |

!!! note "Drift points"
    A `drift` block has a `signal` (`rps` or `queue_depth`) and a list of `points`. Each point has `at` (the signal value) plus either `add_ms` (for latency drift) or `prob_add` (for error-probability drift). Values are linearly interpolated between points, clamped to the first/last point outside the range. Use `add_ms` for `latency.*` and `prob_add` for error `base_prob` drift.

### Inter-Token Latency (ITL)

```yaml
latency:
  itl_ms:
    dist: normal_pos
    mean: 25          # Average: 25ms per token
    jitter_pct: 30    # ±30% variation
```

| Field | Description |
|-------|-------------|
| `dist` | Distribution type (`normal_pos`, `gamma`, etc.) |
| `mean` | Mean value in milliseconds (normal_pos) |
| `jitter_pct` | Percentage variation, 0–100 (normal_pos) |

## Token Configuration

```yaml
tokens:
  input_overhead_tokens: 12        # Added to input count
  output_len_tokens:
    dist: negbin
    mean: 200                      # Average output length
    dispersion: 0.4                # Variance control
```

| Field | Description |
|-------|-------------|
| `input_overhead_tokens` | System prompt overhead |
| `output_len_tokens` | Output length distribution |

## Streaming Configuration

```yaml
streaming:
  abort_midstream:
    probability: 0.005             # 0.5% abort rate
    cutoff_dist:
      dist: beta
      alpha: 2
      beta: 5                      # Tends to abort early
```

| Field | Description |
|-------|-------------|
| `probability` | Chance of mid-stream abort |
| `cutoff_dist` | Where in the stream to abort (0-1) |

## Error Configuration

### HTTP Errors

```yaml
errors:
  http:
    429:
      base_prob: 0.005             # 0.5% base rate
      drift:
        signal: rps
        points:
          - { at: 0, prob_add: 0 }
          - { at: 200, prob_add: 0.02 }
    500:
      base_prob: 0.001             # 0.1% base rate
```

### Timeout

```yaml
errors:
  timeout:
    base_prob: 0.001
    when: "ttft_ms > 5000"         # Conditional on slow TTFT
```

## Quality Configuration

```yaml
quality:
  refusal:
    base_prob: 0.002               # 0.2% refusal rate

  structured_output_invalid_json:
    base_prob: 0.01                # 1% invalid JSON

  degrade_modes:
    - name: shortened
      prob: 0.005
    - name: repetitive
      prob: 0.003
```

| Mode | Description |
|------|-------------|
| `refusal` | Model refuses the request |
| `structured_output_invalid_json` | Returns malformed JSON |
| `shortened` | Truncated response |
| `repetitive` | Repetitive content |

## Pricing Configuration

```yaml
pricing:
  input_per_1k: 0.01               # $0.01 per 1K input tokens
  output_per_1k: 0.03              # $0.03 per 1K output tokens
```

Used for cost tracking in metrics and artifacts.

## Complete Example

```yaml
profiles:
  - name: gpt-4o
    protocol: openai
    model_family: gpt4

    latency:
      ttft_ms:
        dist: lognormal
        p50: 450
        p95: 2200
        drift:
          signal: rps
          points:
            - { at: 0, add_ms: 0 }
            - { at: 100, add_ms: 300 }
            - { at: 300, add_ms: 1000 }
      itl_ms:
        dist: normal_pos
        mean: 28
        jitter_pct: 35

    tokens:
      input_overhead_tokens: 12
      output_len_tokens:
        dist: negbin
        mean: 180
        dispersion: 0.35

    streaming:
      abort_midstream:
        probability: 0.004
        cutoff_dist:
          dist: beta
          alpha: 2
          beta: 5

    errors:
      http:
        429:
          base_prob: 0.003
          drift:
            signal: rps
            points:
              - { at: 0, prob_add: 0 }
              - { at: 200, prob_add: 0.015 }
        500:
          base_prob: 0.001
      timeout:
        base_prob: 0.0005
        when: "ttft_ms > 6000"

    quality:
      refusal:
        base_prob: 0.002
      structured_output_invalid_json:
        base_prob: 0.008

    pricing:
      input_per_1k: 0.01
      output_per_1k: 0.03
```

## Model Matching

Profiles are matched by the `model` field in requests:

```bash
# Matches profile with name "gpt-4o"
curl ... -d '{"model": "gpt-4o", ...}'
```

If no exact match is found, the first profile is used as default.

## Multiple Profiles

Define multiple profiles for different models:

```yaml
profiles:
  - name: gpt-4o
    latency:
      ttft_ms: { dist: lognormal, p50: 500, p95: 2500 }
      ...

  - name: gpt-4o-mini
    latency:
      ttft_ms: { dist: lognormal, p50: 150, p95: 600 }
      ...

  - name: claude-3-opus
    latency:
      ttft_ms: { dist: lognormal, p50: 800, p95: 4000 }
      ...
```
