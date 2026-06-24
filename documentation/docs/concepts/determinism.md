# Determinism

How SimLLM produces reproducible behavior for reliable testing.

## Why determinism matters

Deterministic behavior means the same inputs always produce the same outputs:

- **Reproducible tests** — a failing run can be replayed exactly.
- **Debugging** — isolate issues without random variation.
- **Fair comparison** — evaluate two gateway configs against identical synthetic behavior.
- **CI/CD** — consistent results across runs and machines.

SimLLM generates everything locally from a seeded RNG, so determinism is a first-class property, not an afterthought.

## The RNG

SimLLM uses **`rand_chacha::ChaCha8Rng`**. Each request gets its **own** RNG, seeded once:

```rust
ChaCha8Rng::seed_from_u64(seed)
```

Every random draw for that request — output length, error checks, refusal, TTFT, per-token ITL, abort, degrade mode, content — comes from this single stream, in a fixed order. That ordering is part of the reproducibility contract: change the order of checks and you change the outcome, so it is stable across releases for a given seed.

## Where the seed comes from

```
server.seed (config)  ──or──  random nanosecond time if unset
        │
        ▼
   SeedDispenser(base_seed)
        │   next_seed() = base_seed + counter * 0x9E3779B97F4A7C15
        │                 (counter increments per request, in arrival order)
        ▼
   per-request seed ──▶ ChaCha8Rng
```

Two ways a request's seed is chosen (see the chat handler):

1. **Explicit per-request seed** — if the request body includes a `seed`, that exact value is used:
   ```json
   { "model": "openai_like_v1", "messages": [...], "seed": 123 }
   ```
   This is the most robust way to pin a single request, because it does not depend on arrival order.

2. **Ordered dispenser** — otherwise the next seed from the `SeedDispenser` is used. With a fixed `server.seed`, the *Nth request to arrive* always gets the same seed.

!!! important "Determinism is by request order, not request ID"
    SimLLM does **not** key reproducibility off a request ID or hash. The server assigns each request a fresh UUID for logging, but the RNG seed comes from either the explicit `seed` field or the arrival-order counter. For order-independent reproducibility of a specific call, send an explicit `seed`.

## Configuration

```yaml
server:
  listen: 0.0.0.0:8080
  seed: 42        # fix for reproducible runs; omit for a random per-startup seed
```

If `seed` is omitted, SimLLM derives `base_seed` from the current time at startup, so runs differ. Pin it for CI.

## What is and isn't deterministic

### Deterministic (fixed `server.seed` + fixed request order, or explicit per-request `seed`)

| Component | Behavior |
|-----------|----------|
| Output token count | Same sampled length |
| Token content | Same synthetic tokens |
| TTFT / ITL **values** | Same sampled millisecond values |
| Error decisions | Same 429 / 500 / timeout outcomes |
| Refusal | Same refuse / proceed decision |
| Mid-stream abort | Same abort decision and cutoff point |
| Degrade mode | Same selected mode |

### Not deterministic

| Component | Reason |
|-----------|--------|
| Wall-clock timestamps | System time varies |
| Actual elapsed latency | Sampled delays are *intended* values; real `sleep` wakeups jitter with OS scheduling |
| Current RPS | Depends on real arrival timing |
| Load drift contribution | Depends on RPS, which depends on timing |

So the *sampled* TTFT/ITL are reproducible, but the wall-clock time you observe is not identical to the millisecond.

## Determinism and load drift

Load drift adds a contribution that depends on current RPS — which is timing-dependent and therefore not deterministic. To keep a test fully reproducible:

- **Omit `drift`** from the profile's `ttft_ms` / `itl_ms` and from the `429` error, so behavior depends only on the seed.
- Or drive a **steady, controlled RPS** and accept that the drift contribution will be approximately, not exactly, repeatable.

```yaml
# Fully reproducible profile (no drift)
profiles:
  - name: deterministic
    protocol: openai
    latency:
      ttft_ms: { dist: lognormal, p50: 200, p95: 500 }   # no `drift:` block
      itl_ms:  { dist: normal_pos, mean: 25, jitter_pct: 30 }
    tokens:
      output_len_tokens: { dist: negbin, mean: 120, dispersion: 0.4 }
```

## Reproducing a run

```bash
# Start with a fixed seed
./target/release/simllm serve --config test.yaml   # server.seed: 42

# Send the same request twice with an explicit per-request seed
curl -s http://localhost:8080/v1/chat/completions \
  -H 'Content-Type: application/json' \
  -d '{"model":"deterministic","messages":[{"role":"user","content":"Hi"}],"seed":7}' \
  | jq -r '.choices[0].message.content'
```

The content for a given `(server.seed, request seed)` pair is identical across restarts.

## CI/CD patterns

### Fixed seed for regression tests

```yaml
# .github/workflows/test.yml
steps:
  - name: Run SimLLM
    run: |
      ./simllm serve --config test.yaml &   # config pins server.seed: 42
      sleep 2
  - name: Run tests
    run: pytest tests/         # tests send explicit per-request `seed` values
```

### Per-request seeds in tests

```python
def test_chat_completion():
    resp = client.chat.completions.create(
        model="deterministic",
        messages=[{"role": "user", "content": "Hello"}],
        extra_body={"seed": 7},   # pin this call regardless of arrival order
    )
    assert resp.choices[0].message.content  # stable across runs
```

## Multiple instances

Two SimLLM instances with the same `server.seed` produce the same *sequence* of per-request seeds, but a load balancer decides which instance sees which request, so the arrival-order mapping diverges. For order-independent reproducibility across instances, send explicit per-request `seed`s; for a single reproducible source of truth, run one instance.

## Limitations

1. **Wall-clock timing isn't pinned** — only the sampled values are.
2. **Drift depends on RPS** — which depends on real timing.
3. **Ordered seeds are order-sensitive** — use explicit per-request `seed`s when order can vary.
