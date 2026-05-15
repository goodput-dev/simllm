# Load Drift

How SimLLM simulates behavior changes under varying load conditions.

## Overview

Real LLM providers exhibit different behavior patterns as load increases. Response times grow, error rates increase, and quality may degrade. SimLLM's load drift feature simulates these realistic patterns.

```
Performance vs Load
     │
     │                          ╱
TTFT │                       ╱
     │                    ╱
     │                 ╱
     │              ╱
     │           ╱
     │        ╱
     │     ╱
     │  ╱
     │╱
     └────────────────────────────▶
                             RPS
```

## Configuration

Load drift is configured within profile sections:

```yaml
profiles:
  - name: gpt-4o
    latency:
      ttft:
        base:
          type: lognormal
          p50_ms: 200
          p95_ms: 500
        under_load:
          rps_threshold: 100
          type: lognormal
          p50_ms: 800
          p95_ms: 2000
```

### Parameters

| Field | Description |
|-------|-------------|
| `base` | Behavior at low/normal load |
| `under_load.rps_threshold` | RPS at which `under_load` values apply |
| `under_load.*` | Behavior at or above threshold |

## Interpolation

SimLLM linearly interpolates between base and under_load values based on current RPS:

```
                    Current RPS
                         │
                         ▼
     ┌───────────────────┼───────────────────┐
     │                   │                   │
   Base                  │              Under Load
  (0 RPS)                │            (threshold RPS)
     │                   │                   │
     │◀──────────────────┼──────────────────▶│
     │     Interpolation │  Zone             │
     │                   │                   │
     └───────────────────┴───────────────────┘
                         │
                         ▼
                  Effective Value
```

### Formula

```
factor = min(current_rps / rps_threshold, 1.0)
effective = base + (under_load - base) * factor
```

### Example Calculation

```
Configuration:
  base.p50_ms: 200
  under_load.p50_ms: 800
  rps_threshold: 100

At 50 RPS:
  factor = 50 / 100 = 0.5
  effective_p50 = 200 + (800 - 200) * 0.5 = 500ms

At 75 RPS:
  factor = 75 / 100 = 0.75
  effective_p50 = 200 + (800 - 200) * 0.75 = 650ms

At 100+ RPS:
  factor = 1.0 (capped)
  effective_p50 = 800ms
```

## RPS Calculation

Current RPS is calculated using a sliding window:

```
Time Window: 1 second
     │
     ├───────────────────────────────────────┤
     │    Request timestamps in window       │
     │                                       │
     │  t=0.1  t=0.3  t=0.5  t=0.7  t=0.9   │
     │    │      │      │      │      │     │
     │    ▼      ▼      ▼      ▼      ▼     │
     │    ●      ●      ●      ●      ●     │
     │                                       │
     ├───────────────────────────────────────┤
     │         Count: 5 requests             │
     │         RPS: 5                        │
     └───────────────────────────────────────┘
```

### Implementation Details

- Window size: 1 second (configurable)
- Updates: On each request arrival
- Memory: Bounded circular buffer
- Accuracy: ±10% at high RPS

## Driftable Parameters

Load drift can be applied to multiple aspects:

### Latency Drift

```yaml
latency:
  ttft:
    base:
      type: lognormal
      p50_ms: 200
      p95_ms: 500
    under_load:
      rps_threshold: 100
      type: lognormal
      p50_ms: 800
      p95_ms: 2000

  itl:
    base:
      type: lognormal
      p50_ms: 30
      p95_ms: 80
    under_load:
      rps_threshold: 100
      type: lognormal
      p50_ms: 60
      p95_ms: 150
```

### Error Rate Drift

```yaml
errors:
  rate_limit:
    base_rate: 0.01      # 1% at low load
    under_load:
      rps_threshold: 80
      rate: 0.15         # 15% at high load

  server_error:
    base_rate: 0.001     # 0.1% at low load
    under_load:
      rps_threshold: 100
      rate: 0.05         # 5% at high load
```

### Quality Drift

```yaml
quality:
  refusal:
    base_rate: 0.005     # 0.5% at low load
    under_load:
      rps_threshold: 100
      rate: 0.02         # 2% at high load
```

## Multiple Thresholds

You can define multiple load tiers:

```yaml
latency:
  ttft:
    base:
      type: lognormal
      p50_ms: 200
      p95_ms: 500

    tiers:
      - rps_threshold: 50
        type: lognormal
        p50_ms: 400
        p95_ms: 1000

      - rps_threshold: 100
        type: lognormal
        p50_ms: 800
        p95_ms: 2000

      - rps_threshold: 200
        type: lognormal
        p50_ms: 2000
        p95_ms: 5000
```

## Monitoring Load Drift

### Via Metrics

```promql
# Current RPS
simllm_current_rps

# TTFT percentiles (should increase with RPS)
histogram_quantile(0.50, rate(simllm_ttft_seconds_bucket[1m]))
histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[1m]))

# Correlation analysis
simllm_current_rps / histogram_quantile(0.50, rate(simllm_ttft_seconds_bucket[1m]))
```

### Via Artifacts

```bash
# Check current load
curl http://localhost:8080/artifacts/load
```

```json
{
  "current_rps": 75.5,
  "queue_depth": 23,
  "active_requests": 45
}
```

### Via Tracing

OpenTelemetry spans include load context:

| Attribute | Description |
|-----------|-------------|
| `simllm.rps` | RPS at request time |
| `simllm.load_factor` | Interpolation factor (0-1) |
| `simllm.effective_ttft_p50` | Interpolated TTFT p50 |

## Use Cases

### Gateway Timeout Testing

Test how your gateway handles slow responses under load:

```yaml
profiles:
  - name: slow-under-load
    latency:
      ttft:
        base:
          type: lognormal
          p50_ms: 100
          p95_ms: 200
        under_load:
          rps_threshold: 50
          type: lognormal
          p50_ms: 5000    # 5 seconds!
          p95_ms: 10000
```

### Rate Limit Testing

Simulate increased rate limiting under load:

```yaml
profiles:
  - name: rate-limit-test
    errors:
      rate_limit:
        base_rate: 0.0
        under_load:
          rps_threshold: 30
          rate: 0.5    # 50% rate limited at 30+ RPS
```

### Capacity Planning

Model provider behavior at different load levels:

```yaml
profiles:
  - name: capacity-model
    latency:
      ttft:
        base:
          type: lognormal
          p50_ms: 150
          p95_ms: 300
        tiers:
          - rps_threshold: 100
            p50_ms: 200
            p95_ms: 500
          - rps_threshold: 500
            p50_ms: 500
            p95_ms: 1500
          - rps_threshold: 1000
            p50_ms: 2000
            p95_ms: 8000
```

## Best Practices

### 1. Realistic Thresholds

Base thresholds on observed production data:

```yaml
# Good: Based on real provider limits
under_load:
  rps_threshold: 100  # Observed degradation point

# Bad: Arbitrary values
under_load:
  rps_threshold: 1000000  # Never reached
```

### 2. Gradual Degradation

Make drift gradual, not cliff-like:

```yaml
# Good: Multiple tiers
tiers:
  - rps_threshold: 50
    p50_ms: 300
  - rps_threshold: 100
    p50_ms: 500
  - rps_threshold: 200
    p50_ms: 1000

# Bad: Single huge jump
under_load:
  rps_threshold: 50
  p50_ms: 5000  # Too sudden
```

### 3. Correlate Parameters

Drift related parameters together:

```yaml
# Good: Error rate and latency both increase
latency:
  ttft:
    under_load:
      rps_threshold: 100
      p50_ms: 800
errors:
  rate_limit:
    under_load:
      rps_threshold: 100
      rate: 0.1

# Bad: Mismatched thresholds
latency:
  ttft:
    under_load:
      rps_threshold: 100
      p50_ms: 800
errors:
  rate_limit:
    under_load:
      rps_threshold: 50  # Different threshold
      rate: 0.1
```

### 4. Test Your Drift Configuration

Verify behavior at different load levels:

```bash
# Generate load at different levels
for rps in 10 50 100 200; do
  echo "Testing at $rps RPS..."
  k6 run --vus $rps --duration 30s load-test.js
  curl http://localhost:8080/artifacts/summary
done
```

## Limitations

1. **Single-instance RPS**: Load is measured per SimLLM instance
2. **No warmup modeling**: Drift is instantaneous based on current RPS
3. **Linear interpolation**: Real providers may have non-linear patterns
4. **1-second window**: Very short spikes may not trigger drift
