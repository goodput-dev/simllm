# Provider profiles

Provider profiles are declarative models of upstream behavior. They define how latency, tokens, errors, and quality change with load. Profiles are composable so each behavior can be tuned independently.

## Profile structure

A profile is composed of blocks:

- latency
- tokens
- streaming
- errors
- quality
- pricing

## Distributions

Supported distribution types should cover common latency and length shapes:

- lognormal: heavy tail for latency
- gamma: flexible tail behavior
- normal_pos: normal clipped at zero
- negbin: over-dispersed token counts
- beta: bounded distributions for cutoffs

## Load drift

Most characteristics worsen under load. Profiles can express drift by adding offsets or probabilities as load increases.

Example drift pattern:

```yaml
drift:
  signal: rps
  points:
    - { at: 0, add_ms: 0 }
    - { at: 200, add_ms: 1200 }
```

## Error modeling

Errors are modeled independently, with optional dependence on latency:

- 429 base rate with load drift
- 500 base rate
- timeouts conditioned on ttft
- partial stream aborts

## Quality modeling

Quality degradation is expressed as probability of a mode:

- refusal probability
- invalid JSON or schema mismatch
- tool-call malformation
- shortened or generic responses

## Pricing

Pricing models estimate cost and enable budget-based gating:

- input_per_1k
- output_per_1k
- retry amplification

## Example profile

```yaml
profiles:
  - name: openai_like_v1
    protocol: openai
    model_family: chat
    latency:
      ttft_ms:
        dist: lognormal
        p50: 420
        p95: 2400
        drift:
          signal: rps
          points:
            - { at: 0, add_ms: 0 }
            - { at: 200, add_ms: 1200 }
      itl_ms:
        dist: normal_pos
        mean: 28
        jitter_pct: 35
    tokens:
      input_overhead_tokens: 12
      output_len_tokens:
        dist: negbin
        mean: 260
        dispersion: 0.35
    streaming:
      abort_midstream:
        probability: 0.004
        cutoff_dist:
          dist: beta
          alpha: 2
          beta: 8
    errors:
      http:
        429:
          base_prob: 0.002
          drift:
            signal: rps
            points:
              - { at: 0, prob_add: 0.0 }
              - { at: 200, prob_add: 0.05 }
        500:
          base_prob: 0.001
      timeout:
        base_prob: 0.003
        when: "ttft_ms > 6000"
    quality:
      refusal:
        base_prob: 0.003
      structured_output_invalid_json:
        base_prob: 0.01
      degrade_modes:
        - name: generic_answer
          prob: 0.02
        - name: shorten
          prob: 0.03
    pricing:
      input_per_1k: 0.01
      output_per_1k: 0.03
```
