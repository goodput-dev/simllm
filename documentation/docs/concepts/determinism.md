# Determinism

How SimLLM ensures reproducible behavior for reliable testing.

## Overview

Deterministic behavior means the same inputs always produce the same outputs. This is essential for:

- **Reproducible tests**: Failed tests can be reliably reproduced
- **Debugging**: Isolate issues without random variation
- **Comparison**: Compare different gateway configurations fairly
- **CI/CD**: Consistent results across test runs

## Seeding Strategy

SimLLM uses a hierarchical seeding approach:

```
Global Seed (from config or CLI)
       │
       ├──▶ Server Seed
       │         │
       │         ├──▶ Request 1 Seed = hash(server_seed, request_id)
       │         │         │
       │         │         ├──▶ Profile selection RNG
       │         │         ├──▶ Bot selection RNG
       │         │         ├──▶ Latency sampling RNG
       │         │         ├──▶ Token generation RNG
       │         │         └──▶ Error injection RNG
       │         │
       │         ├──▶ Request 2 Seed = hash(server_seed, request_id)
       │         │         └──▶ ...
       │         │
       │         └──▶ Request N Seed = ...
       │
       └──▶ All randomness derived from seed
```

## Configuration

### Setting the Seed

```yaml
# In config file
server:
  seed: 42

# Or via CLI
simllm --config config.yaml --seed 42
```

### Default Behavior

Without an explicit seed, SimLLM generates a random seed at startup and logs it:

```
INFO  simllm::server > Starting with seed: 847293651
```

You can use this seed to reproduce a specific run.

## Request-Level Determinism

Each request gets its own deterministic RNG:

```rust
// Conceptual implementation
fn create_request_rng(server_seed: u64, request_id: &str) -> ChaCha8Rng {
    let mut hasher = DefaultHasher::new();
    server_seed.hash(&mut hasher);
    request_id.hash(&mut hasher);
    ChaCha8Rng::seed_from_u64(hasher.finish())
}
```

This means:

- Request order doesn't affect outcomes
- Parallel requests don't interfere
- Same request ID + same seed = same behavior

## What Is Deterministic

### Always Deterministic (with same seed)

| Component | Behavior |
|-----------|----------|
| Profile selection | Same model → same profile |
| Bot selection | Same weighted random choice |
| Token content | Same synthetic tokens |
| Token count | Same output length |
| TTFT value | Same sampled delay |
| ITL values | Same inter-token timings |
| Error injection | Same error/success decisions |
| Quality degradation | Same degradation modes |

### Not Deterministic

| Component | Reason |
|-----------|--------|
| Wall-clock timestamps | System time varies |
| Actual response time | System load varies |
| Request order | Network timing varies |
| RPS calculation | Depends on actual timing |

## Load Drift and Determinism

Load-aware behavior drift introduces a challenge: RPS depends on actual timing, which isn't deterministic.

### Solution 1: Disable Load Drift for Testing

```yaml
profiles:
  - name: gpt-4o
    latency:
      ttft:
        # Only base, no under_load
        type: lognormal
        p50_ms: 200
        p95_ms: 500
```

### Solution 2: Fixed RPS Override

```yaml
server:
  seed: 42
  fixed_rps: 50  # Override RPS calculation
```

### Solution 3: Accept Load Drift Variation

For realistic testing, accept that load-dependent behavior will vary:

```yaml
# Test at controlled RPS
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

# Use consistent load generation
# k6 with --vus 50 --duration 60s
```

## Distributed Determinism

When running multiple SimLLM instances:

### Same Seed, Same Behavior

```yaml
# Instance 1
server:
  seed: 42
  listen: 0.0.0.0:8080

# Instance 2
server:
  seed: 42
  listen: 0.0.0.0:8081
```

Same request to either instance produces same behavior.

### Request Routing Considerations

Load balancers introduce non-determinism in which instance receives a request. For full determinism:

1. **Consistent hashing**: Route same request IDs to same instance
2. **Single instance**: Use one SimLLM for reproducible tests
3. **Seed per instance**: Different seeds for capacity testing

## Using Seeds in CI/CD

### Fixed Seed for Regression Tests

```yaml
# .github/workflows/test.yml
jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - name: Run SimLLM
        run: |
          simllm --config test.yaml --seed 42 &
          sleep 2

      - name: Run tests
        run: pytest tests/
```

### Random Seed with Logging

```yaml
jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - name: Generate seed
        run: echo "SEED=$RANDOM" >> $GITHUB_ENV

      - name: Run SimLLM
        run: |
          echo "Using seed: $SEED"
          simllm --config test.yaml --seed $SEED &
          sleep 2

      - name: Run tests
        run: pytest tests/

      - name: Save seed on failure
        if: failure()
        run: echo "Failed with seed: $SEED"
```

### Reproducing Failures

```bash
# From CI logs: "Failed with seed: 847293"
simllm --config test.yaml --seed 847293
# Run the failing test again
pytest tests/test_that_failed.py
```

## Request ID Strategies

Request IDs affect per-request determinism:

### Client-Provided IDs

```bash
curl -X POST http://localhost:8080/v1/chat/completions \
  -H "X-Request-ID: my-stable-id" \
  -d '{"model": "gpt-4o", "messages": [...]}'
```

### Generated IDs

SimLLM generates UUIDs if no ID provided. For determinism, always provide consistent request IDs.

### Seed-Based IDs

Derive request IDs from test case names:

```python
def test_chat_completion():
    request_id = hashlib.sha256(b"test_chat_completion").hexdigest()[:16]
    response = client.chat(
        model="gpt-4o",
        messages=[...],
        extra_headers={"X-Request-ID": request_id}
    )
```

## Verification

### Check Determinism

Run the same request twice with same seed:

```bash
# Start with seed
simllm --config test.yaml --seed 42 &

# First request
curl -s http://localhost:8080/v1/chat/completions \
  -H "X-Request-ID: test-1" \
  -d '{"model": "gpt-4o", "messages": [{"role": "user", "content": "Hi"}]}' \
  | jq '.choices[0].message.content' > response1.txt

# Restart with same seed
pkill simllm
simllm --config test.yaml --seed 42 &

# Same request
curl -s http://localhost:8080/v1/chat/completions \
  -H "X-Request-ID: test-1" \
  -d '{"model": "gpt-4o", "messages": [{"role": "user", "content": "Hi"}]}' \
  | jq '.choices[0].message.content' > response2.txt

# Compare
diff response1.txt response2.txt
# Should be identical
```

### Determinism Test Suite

```python
import hashlib

def test_determinism():
    """Verify same seed produces same results."""
    seed = 42
    request_id = "determinism-test"

    results = []
    for _ in range(3):
        # Restart server with same seed
        restart_simllm(seed=seed)

        response = call_chat_completion(
            model="gpt-4o",
            messages=[{"role": "user", "content": "Hello"}],
            request_id=request_id
        )
        results.append(response["choices"][0]["message"]["content"])

    # All results should be identical
    assert results[0] == results[1] == results[2]
```

## Best Practices

### 1. Always Log Seeds

```yaml
# Start script
echo "Starting SimLLM with seed: $SEED"
simllm --seed $SEED --config config.yaml
```

### 2. Use Stable Request IDs

```python
# Good: Derived from test name
request_id = f"test_{test_name}"

# Bad: Random UUID
request_id = str(uuid.uuid4())
```

### 3. Document Known Seeds

```yaml
# test-seeds.yaml
regression_test: 42
load_test: 12345
error_scenario: 98765
```

### 4. Separate Deterministic and Realistic Tests

```yaml
# deterministic-test.yaml
server:
  seed: 42
profiles:
  - name: gpt-4o
    latency:
      ttft:
        type: constant  # No randomness
        value_ms: 200

# realistic-test.yaml
server:
  # Random seed (not specified)
profiles:
  - name: gpt-4o
    latency:
      ttft:
        type: lognormal
        p50_ms: 200
        p95_ms: 500
```

## Limitations

1. **Timing not guaranteed**: Actual wall-clock delays vary
2. **Load drift depends on RPS**: Which depends on timing
3. **External factors**: System load, network latency
4. **Multi-instance**: Request routing adds non-determinism

For maximum determinism, use single-instance SimLLM with fixed seed and consistent request IDs.
