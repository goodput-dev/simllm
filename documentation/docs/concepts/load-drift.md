# Load Drift

How SimLLM makes behavior degrade as load rises — the way real providers do.

## Overview

Real LLM providers slow down and start rejecting requests as traffic climbs: TTFT grows, inter-token latency stretches, and 429s appear. SimLLM models this with **drift points** — a piecewise-linear curve mapping a load signal to an additive adjustment.

```
adjustment
     │                         ●  (at: 200, add_ms: 1200)
     │                      ╱
     │                   ╱
     │                ╱
     │             ╱
     │          ╱
     │       ╱
     ●━━━━╱   (at: 0, add_ms: 0)
     └──────────────────────────▶  load signal (RPS)
```

## The `drift` block

Drift attaches to a distribution (for latency) or to an error probability. It is **optional** — omit it and behavior depends only on the base distribution and seed.

```yaml
latency:
  ttft_ms:
    dist: lognormal
    p50: 420
    p95: 2400
    drift:
      signal: rps
      points:
        - { at: 0,   add_ms: 0 }
        - { at: 200, add_ms: 1200 }
```

| Field | Meaning |
|-------|---------|
| `signal` | The load signal to interpolate against: `rps` or `queue_depth` |
| `points` | A list of `{ at, … }` points, ascending by `at` |
| `points[].at` | The load value at this point |
| `points[].add_ms` | Additive **latency** adjustment in ms (used by `ttft_ms` / `itl_ms`) |
| `points[].prob_add` | Additive **probability** adjustment (used by error drift, e.g. `429`) |

!!! note "Which signal is actually used"
    The `signal` field accepts `rps` or `queue_depth`, but the current runtime always feeds the sliding-window **RPS** value into drift interpolation. Author profiles around RPS; `queue_depth` is parsed but not yet wired as the drift input.

## How interpolation works

SimLLM does **piecewise-linear interpolation** between adjacent points, clamped at the ends:

- At or below the **first** point's `at`: use the first point's value.
- At or above the **last** point's `at`: use the last point's value (no extrapolation).
- In between: linearly interpolate the value by the ratio across the segment.

```
value(load) = low + (high - low) * (load - at_low) / (at_high - at_low)
```

### Worked example (latency)

```yaml
drift:
  signal: rps
  points:
    - { at: 0,   add_ms: 0 }
    - { at: 200, add_ms: 1200 }
```

```
load = 0    → add_ms = 0          (clamped to first point)
load = 100  → add_ms = 600        (halfway between 0 and 1200)
load = 200  → add_ms = 1200       (clamped to last point)
load = 300  → add_ms = 1200       (no extrapolation past the last point)
```

The adjustment is **added** to the value sampled from the base distribution, then clamped to be non-negative:

```
effective_ttft = sample(ttft_ms.dist) + interpolate(drift.points, current_rps)
```

So the base distribution still provides the per-request variation; drift shifts the whole curve up under load.

## Latency drift (TTFT and ITL)

Both `ttft_ms` and `itl_ms` accept a `drift` block. Use `add_ms` points.

```yaml
latency:
  ttft_ms:
    dist: lognormal
    p50: 200
    p95: 500
    drift:
      signal: rps
      points:
        - { at: 0,   add_ms: 0 }
        - { at: 50,  add_ms: 200 }
        - { at: 100, add_ms: 800 }   # multiple points → gradual, non-cliff degradation
  itl_ms:
    dist: normal_pos
    mean: 28
    jitter_pct: 35
    drift:
      signal: rps
      points:
        - { at: 0,   add_ms: 0 }
        - { at: 100, add_ms: 20 }
```

## Error-rate drift (429)

The `429` rate-limit probability can drift up with load using `prob_add` points. The effective probability is `base_prob + interpolate_prob(points, current_rps)`:

```yaml
errors:
  http:
    429:
      base_prob: 0.002
      drift:
        signal: rps
        points:
          - { at: 0,   prob_add: 0 }
          - { at: 100, prob_add: 0.15 }   # ~15% extra rate-limiting at 100 RPS
```

!!! warning "Only 429 drifts today"
    Load drift is applied to TTFT, ITL, and the **429** rate-limit probability. The `500` server-error and `timeout` checks use their `base_prob` only — they currently ignore any `drift` block. Model load-correlated rejection through the 429 probability.

## How current RPS is measured

A sliding-window `LoadTracker` counts request arrivals over a window (1 second by default) to produce the current RPS that feeds interpolation. Very short spikes inside one window may not move the value much.

## Inspecting load

```bash
curl http://localhost:8080/artifacts/load
```

```json
{ "current_rps": 75.5, "queue_depth": 23, "in_flight": 45 }
```

`/health` also reports current RPS and queue depth.

## Use cases

### Timeout testing — slow under load

```yaml
profiles:
  - name: slow-under-load
    protocol: openai
    latency:
      ttft_ms:
        dist: lognormal
        p50: 100
        p95: 200
        drift:
          signal: rps
          points:
            - { at: 0,  add_ms: 0 }
            - { at: 50, add_ms: 5000 }   # +5s once you push 50 RPS
      itl_ms: { dist: normal_pos, mean: 20, jitter_pct: 30 }
    tokens:
      output_len_tokens: { dist: negbin, mean: 150, dispersion: 0.4 }
```

### Rate-limit testing under load

```yaml
errors:
  http:
    429:
      base_prob: 0.0
      drift:
        signal: rps
        points:
          - { at: 0,  prob_add: 0.0 }
          - { at: 30, prob_add: 0.5 }   # 50% rate-limited at 30+ RPS
```

## Best practices

1. **Base thresholds on observed data** — pick `at` values near where your real provider degrades.
2. **Use several points** for gradual degradation instead of a single cliff.
3. **Correlate latency and errors** — raise TTFT and the 429 probability at similar `at` values.
4. **Verify by sweeping load** — run at increasing RPS and watch `/artifacts/load` and your TTFT metrics climb.

## Limitations

1. **RPS is per-instance** — each SimLLM measures only its own arrivals.
2. **Linear between points** — real curves may be non-linear; approximate with more points.
3. **No extrapolation** — values are clamped beyond the last point.
4. **Only RPS drives drift today** — `queue_depth` is parsed but not used as the input signal.
