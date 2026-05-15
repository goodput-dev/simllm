# Distributions

SimLLM uses statistical distributions to model realistic variation in latency, token counts, and other behaviors.

## Overview

Real LLM providers don't have constant latency or fixed output lengths. SimLLM uses distributions to model this natural variation:

- **Latency**: Log-normal for TTFT, normal for ITL
- **Token counts**: Negative binomial for over-dispersed counts
- **Abort position**: Beta for bounded [0,1] values

## Distribution Types

### Lognormal

Best for **time to first token (TTFT)** - values are always positive with a long right tail.

```yaml
dist: lognormal
p50: 500          # Median (50th percentile)
p95: 2500         # 95th percentile
```

| Parameter | Description |
|-----------|-------------|
| `p50` | Median value |
| `p95` | 95th percentile (must be > p50) |

**How it works:**

The p50 and p95 values are converted to log-normal parameters:

- μ = ln(p50)
- σ = (ln(p95) - ln(p50)) / 1.645

**Example values with p50=500, p95=2500:**

| Percentile | Value |
|------------|-------|
| 50th | 500ms |
| 75th | ~1000ms |
| 90th | ~1800ms |
| 95th | 2500ms |
| 99th | ~4500ms |

### Gamma

Alternative for **latency** with more control over shape.

```yaml
dist: gamma
shape: 2.0        # Shape parameter (k)
scale: 200.0      # Scale parameter (θ)
```

| Parameter | Description |
|-----------|-------------|
| `shape` | Controls distribution shape (k > 0) |
| `scale` | Scales the distribution (θ > 0) |

**Properties:**

- Mean = shape × scale
- Variance = shape × scale²
- Higher shape = more symmetric
- Lower shape = more right-skewed

### Normal Positive (normal_pos)

Best for **inter-token latency (ITL)** - variation around a mean, clipped to positive.

```yaml
dist: normal_pos
mean: 25          # Average value
jitter_pct: 30    # Percentage variation (std dev = mean × jitter_pct / 100)
```

| Parameter | Description |
|-----------|-------------|
| `mean` | Center of distribution |
| `jitter_pct` | Variation as percentage (0-100) |

**How it works:**

- Standard deviation = mean × (jitter_pct / 100)
- Values below 0 are clipped to 0

**Example with mean=25, jitter_pct=30:**

| Percentile | Value |
|------------|-------|
| 5th | ~12ms |
| 50th | 25ms |
| 95th | ~38ms |

### Negative Binomial (negbin)

Best for **token counts** - integer values with over-dispersion (variance > mean).

```yaml
dist: negbin
mean: 200         # Average count
dispersion: 0.4   # Dispersion parameter (higher = more variance)
```

| Parameter | Description |
|-----------|-------------|
| `mean` | Expected value |
| `dispersion` | Over-dispersion (0-1 typical) |

**Properties:**

- Always produces non-negative integers
- Higher dispersion = wider spread
- Models "bursty" behavior

**Example with mean=200, dispersion=0.4:**

| Percentile | Value |
|------------|-------|
| 10th | ~100 tokens |
| 50th | ~180 tokens |
| 90th | ~350 tokens |

### Beta

Best for **bounded [0,1] values** like abort cutoff position.

```yaml
dist: beta
alpha: 2.0        # Shape parameter α
beta: 5.0         # Shape parameter β
```

| Parameter | Description |
|-----------|-------------|
| `alpha` | Controls left side (α > 0) |
| `beta` | Controls right side (β > 0) |

**Common shapes:**

| Alpha | Beta | Shape | Use Case |
|-------|------|-------|----------|
| 2 | 5 | Left-skewed | Early abort |
| 5 | 2 | Right-skewed | Late abort |
| 2 | 2 | Symmetric | Random position |
| 1 | 1 | Uniform | Any position equally |

## Use Cases

### TTFT Latency

```yaml
latency:
  ttft_ms:
    dist: lognormal
    p50: 500
    p95: 2500
```

Why lognormal?

- Always positive
- Long right tail (occasional slow requests)
- Easy to specify with percentiles

### ITL Timing

```yaml
latency:
  itl_ms:
    dist: normal_pos
    mean: 25
    jitter_pct: 30
```

Why normal_pos?

- Centered around typical token time
- Symmetric variation
- Clipped to prevent negative values

### Output Length

```yaml
tokens:
  output_len_tokens:
    dist: negbin
    mean: 200
    dispersion: 0.4
```

Why negbin?

- Integer values
- Over-dispersed (some very long, some very short)
- Models real output length distribution

### Abort Position

```yaml
streaming:
  abort_midstream:
    probability: 0.005
    cutoff_dist:
      dist: beta
      alpha: 2
      beta: 5
```

Why beta?

- Bounded between 0 and 1
- Shape controls where aborts happen
- α=2, β=5 means aborts tend to happen early

## Drift with Distributions

Distributions can include load-based drift:

```yaml
ttft_ms:
  dist: lognormal
  p50: 500
  p95: 2500
  drift:
    signal: rps
    points:
      - { at: 0, add_ms: 0 }
      - { at: 100, add_ms: 300 }
      - { at: 500, add_ms: 1500 }
```

The drift adds to the sampled value based on current RPS.

See [Load Drift](../concepts/load-drift.md) for details.

## Validation

SimLLM validates distribution parameters:

| Distribution | Validation |
|--------------|------------|
| lognormal | p50 > 0, p95 > p50 |
| gamma | shape > 0, scale > 0 |
| normal_pos | mean ≥ 0, jitter_pct ∈ [0, 100] |
| negbin | mean > 0, dispersion > 0 |
| beta | alpha > 0, beta > 0 |

Invalid parameters cause configuration errors at startup.
