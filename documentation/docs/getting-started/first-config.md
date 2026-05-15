# First Configuration

Create a custom SimLLM configuration tailored to your testing needs.

## Configuration Overview

A SimLLM configuration has four main sections:

```yaml
server:        # How SimLLM listens
profiles:      # Model behavior simulation
bots:          # Request type mix
observability: # Metrics and tracing
```

## Server Configuration

```yaml
server:
  listen: 0.0.0.0:8080   # Listen address
  seed: 42               # Random seed for reproducibility
```

!!! tip "Deterministic Testing"
    Setting a `seed` makes test runs reproducible. The same seed produces the same sequence of latencies and errors.

## Profile Configuration

Profiles define how the simulated LLM behaves. Each profile models:

- **Latency**: Time to first token (TTFT) and inter-token latency (ITL)
- **Tokens**: Output length distribution
- **Errors**: Rate limit and server error probabilities
- **Quality**: Refusal and degradation rates

### Example: GPT-4 Style Profile

```yaml
profiles:
  - name: gpt-4o
    protocol: openai

    latency:
      ttft_ms:
        dist: lognormal
        p50: 500       # Median: 500ms
        p95: 2500      # 95th percentile: 2.5s
        drift:
          signal: rps
          points:
            - { at: 0, add_ms: 0 }
            - { at: 100, add_ms: 500 }    # +500ms at 100 RPS
            - { at: 500, add_ms: 2000 }   # +2s at 500 RPS
      itl_ms:
        dist: normal_pos
        mean: 25
        jitter_pct: 30

    tokens:
      input_overhead_tokens: 10
      output_len_tokens:
        dist: negbin
        mean: 150
        dispersion: 0.4

    errors:
      http:
        429: { base_prob: 0.005 }   # 0.5% rate limit
        500: { base_prob: 0.001 }   # 0.1% server error

    quality:
      refusal: { base_prob: 0.002 }  # 0.2% refusal

    pricing:
      input_per_1k: 0.01
      output_per_1k: 0.03
```

### Example: Fast Model Profile

```yaml
profiles:
  - name: gpt-4o-mini
    protocol: openai

    latency:
      ttft_ms:
        dist: lognormal
        p50: 150
        p95: 600
      itl_ms:
        dist: normal_pos
        mean: 12
        jitter_pct: 25

    tokens:
      input_overhead_tokens: 8
      output_len_tokens:
        dist: negbin
        mean: 80
        dispersion: 0.5

    pricing:
      input_per_1k: 0.0001
      output_per_1k: 0.0002
```

## Bot Configuration

Bots define different request archetypes. Weights determine selection probability:

```yaml
bots:
  - name: helpdesk
    weight: 0.5        # 50% of requests

  - name: analyst
    weight: 0.3        # 30% of requests
    turns:
      dist: negbin
      mean: 3
      dispersion: 0.8

  - name: tool_user
    weight: 0.2        # 20% of requests
    tool_call_rate: 0.8
    structured_output_rate: 0.6
```

## Observability Configuration

Enable metrics and tracing:

```yaml
observability:
  prometheus:
    enabled: true

  otel:
    enabled: true
    endpoint: http://otel-collector:4318

storage:
  path: ./simllm_data
```

## Complete Example

Here's a production-ready configuration:

```yaml
server:
  listen: 0.0.0.0:8080
  seed: 12345

profiles:
  - name: gpt-4o
    protocol: openai
    latency:
      ttft_ms:
        dist: lognormal
        p50: 450
        p95: 2200
        drift:
          signal: rps
          points:
            - { at: 0, add_ms: 0 }
            - { at: 200, add_ms: 800 }
      itl_ms:
        dist: normal_pos
        mean: 28
        jitter_pct: 35
    tokens:
      input_overhead_tokens: 12
      output_len_tokens:
        dist: negbin
        mean: 200
        dispersion: 0.35
    streaming:
      abort_midstream:
        probability: 0.003
    errors:
      http:
        429: { base_prob: 0.004 }
        500: { base_prob: 0.001 }
    quality:
      refusal: { base_prob: 0.002 }
      structured_output_invalid_json: { base_prob: 0.008 }
    pricing:
      input_per_1k: 0.01
      output_per_1k: 0.03

bots:
  - name: support_chat
    weight: 0.4
  - name: data_analyst
    weight: 0.3
  - name: code_assistant
    weight: 0.2
  - name: safety_edge
    weight: 0.1
    refusal_bias: 5.0

observability:
  prometheus:
    enabled: true

storage:
  path: ./simllm_data
```

## Validation

Test your configuration:

```bash
# Start with verbose logging
RUST_LOG=debug simllm --config simllm.yaml

# Make test requests
curl http://localhost:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{"model": "gpt-4o", "messages": [{"role": "user", "content": "test"}]}'

# Check metrics
curl http://localhost:8080/metrics | grep simllm_
```

## Next Steps

- [Profiles Reference](../configuration/profiles.md) - Full profile options
- [Distributions Guide](../configuration/distributions.md) - Understanding distributions
- [Load Drift](../concepts/load-drift.md) - How behavior changes under load
