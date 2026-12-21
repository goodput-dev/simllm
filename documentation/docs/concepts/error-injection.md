# Error Injection

Simulating failure modes and quality degradation.

## Overview

Real LLM providers fail in characteristic ways: rate limiting, server errors, timeouts, refusals, and malformed output under stress. SimLLM injects these so you can test your gateway's retries, timeouts, circuit breakers, and fallbacks — all from a single seeded RNG stream, so failures are reproducible.

Two families:

- **HTTP errors** (`errors`) — 429, 500, and timeouts. These short-circuit with a non-200 status.
- **Quality degradation** (`quality`) — refusals, invalid structured output, and degrade modes. These return *valid* HTTP 200 responses with degraded content.

## HTTP errors

```yaml
profiles:
  - name: openai_like_v1
    protocol: openai
    errors:
      http:
        429: { base_prob: 0.002 }
        500: { base_prob: 0.001 }
      timeout:
        base_prob: 0.0
```

Only the `429` (rate limit) and `500` (server error) status codes are modeled under `errors.http`; timeouts are configured separately under `errors.timeout`.

### Rate limit (429)

```yaml
errors:
  http:
    429:
      base_prob: 0.01           # 1% of requests
      drift:                    # optional: climb with load
        signal: rps
        points:
          - { at: 0,   prob_add: 0 }
          - { at: 100, prob_add: 0.15 }
```

The effective probability is `base_prob + drift`. Maps to **HTTP 429**. This is the only error whose probability responds to [load drift](load-drift.md).

### Server error (500)

```yaml
errors:
  http:
    500: { base_prob: 0.001 }   # 0.1%
```

Maps to **HTTP 500**. Uses `base_prob` only — a `drift` block here is currently ignored.

### Timeout

```yaml
errors:
  timeout:
    base_prob: 0.02             # 2%
    when: "ttft_ms > 1000"      # optional condition
```

Timeout is evaluated **after TTFT is sampled**. If `when` is set (only the form `"ttft_ms > N"` is supported), the timeout can only fire when the sampled TTFT exceeds `N`; otherwise it never fires for that request. When triggered it maps to **HTTP 504 (Gateway Timeout)**.

The 504 is sent as soon as the TTFT has passed. Most clients retry it: the OpenAI and Anthropic SDKs retry 5xx responses with exponential backoff, and a gateway in front of them may retry again, so a test against an always-timeout profile can spend minutes retrying. Set the client's retry count to 0 (for example `max_retries=0`) in such tests.

To test the client's own read timeout instead, set `hang_ms`. A timed-out request then holds the connection open for that many milliseconds before the 504 is sent, so a client with a shorter timeout gives up first:

```yaml
errors:
  timeout:
    base_prob: 1.0
    hang_ms: 600000             # hold for 10 minutes, then 504
```

`examples/ci/simllm.yaml` has both: the `timeout` profile (fast 504) and the `hang` profile (`hang_ms: 600000`).

### Evaluation order

Per request, off the single RNG stream:

1. **Pre-flight** (before any tokens): rate limit (429) → server error (500) → refusal. The first to fire wins.
2. **After TTFT is sampled**: timeout.

This fixed order is what makes a given seed reproduce the same outcome.

## Quality degradation

Configured under `quality`. These produce HTTP 200 responses with degraded content rather than error statuses.

### Refusals

```yaml
quality:
  refusal:
    base_prob: 0.01
```

Effective refusal probability is `base_prob × refusal_bias`, where `refusal_bias` comes from the **selected bot** (default `1.0`). A `safety_edge` bot, for example, sets `refusal_bias: 1.5` to refuse 50% more often. A refusal returns a canned refusal message as a normal completion.

### Invalid structured output

```yaml
quality:
  structured_output_invalid_json:
    base_prob: 0.01
```

With this set, a fraction of responses return deliberately broken JSON — exercising your gateway's / client's structured-output parsing and repair paths.

### Degrade modes

```yaml
quality:
  degrade_modes:
    - { name: shorten,         prob: 0.02 }
    - { name: generic_answer,  prob: 0.01 }
```

`degrade_modes` is a list of `{ name, prob }`, selected by cumulative probability. Recognized modes:

| `name` | Effect |
|--------|--------|
| `shorten` | Emits roughly half the intended tokens |
| `generic_answer` | Returns canned generic text instead of the normal content |

Names other than these fall through to normal generation, so you can define placeholders without breaking responses.

## Mid-stream abort

Streaming responses can abort partway, simulating a dropped upstream connection. This lives under `streaming`, not `errors`:

```yaml
streaming:
  abort_midstream:
    probability: 0.004          # 0.4% of streams abort
    cutoff_dist:                # optional: where in the stream it aborts
      dist: beta
      alpha: 2.0
      beta: 5.0                 # tends to abort early
```

When an abort fires, SimLLM emits the role chunk and content chunks up to the cutoff token, then surfaces a `StreamAborted` (no final `finish_reason: "stop"` chunk). The cutoff token index is `total_tokens × cutoff_ratio`, where `cutoff_ratio` is sampled from `cutoff_dist` (a `beta` distribution is natural for a [0,1] fraction) or uniformly if omitted. See [Streaming](streaming.md).

## Monitoring errors

### Metrics

```promql
# Errors by type / status
rate(simllm_errors_total[5m])

# 429 fraction of all requests
rate(simllm_errors_total{code="429"}[5m]) / rate(simllm_requests_total[5m])
```

### Artifacts

```bash
curl http://localhost:8080/artifacts/summary
```

## Testing patterns

### Retry logic

```yaml
profiles:
  - name: flaky
    protocol: openai
    latency:
      ttft_ms: { dist: lognormal, p50: 200, p95: 500 }
      itl_ms:  { dist: normal_pos, mean: 25, jitter_pct: 30 }
    tokens:
      output_len_tokens: { dist: negbin, mean: 120, dispersion: 0.4 }
    errors:
      http:
        500: { base_prob: 0.5 }   # 50% failure — verify the client retries
```

### Fallback testing

```yaml
profiles:
  - name: primary
    protocol: openai
    latency:
      ttft_ms: { dist: lognormal, p50: 200, p95: 500 }
      itl_ms:  { dist: normal_pos, mean: 25, jitter_pct: 30 }
    tokens:
      output_len_tokens: { dist: negbin, mean: 120, dispersion: 0.4 }
    errors:
      http:
        429: { base_prob: 1.0 }   # always rate-limited
  - name: fallback
    protocol: openai
    latency:
      ttft_ms: { dist: lognormal, p50: 200, p95: 500 }
      itl_ms:  { dist: normal_pos, mean: 25, jitter_pct: 30 }
    tokens:
      output_len_tokens: { dist: negbin, mean: 120, dispersion: 0.4 }
    # no errors → always succeeds; verify the gateway routes here
```

### Timeout handling

```yaml
profiles:
  - name: slow
    protocol: openai
    latency:
      ttft_ms: { dist: lognormal, p50: 5000, p95: 30000 }
      itl_ms:  { dist: normal_pos, mean: 25, jitter_pct: 30 }
    tokens:
      output_len_tokens: { dist: negbin, mean: 120, dispersion: 0.4 }
    errors:
      timeout:
        base_prob: 0.5
        when: "ttft_ms > 3000"   # only the slow requests time out
```

## Best practices

1. **Start with low rates** and ramp up — production-like first, chaos later.
2. **Match observed production rates** for realistic baselines.
3. **Use 429 drift** to model load-correlated rejection (it's the error that drifts).
4. **Document the scenario** each profile encodes, so reviewers know the intent.

## Limitations

1. **Status codes are 429 / 500 / 504** — no 502/503 modeling.
2. **Errors are stateless** — no per-client quota tracking or guaranteed sequences.
3. **Timeouts are simulated** — a sampled delay (plus `hang_ms` if set) then a 504, not a real TCP timeout.
4. **Drift applies only to 429** — 500 and timeout use `base_prob` alone.
