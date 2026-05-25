# Streaming

How SimLLM simulates Server-Sent Events (SSE) streaming.

## Overview

Real LLM APIs stream responses token-by-token over SSE. SimLLM reproduces this with realistic timing:

- **Time to first token (TTFT)** — the initial delay
- **Inter-token latency (ITL)** — the gap between tokens, which sets the cadence
- **Mid-stream abort** — a stream that drops before completing
- **Quality degradation** — a shortened or generic body

All timing is sampled from the profile's distributions (plus [load drift](load-drift.md)) using the request's seeded RNG, so the *sampled* TTFT/ITL values are reproducible.

## SSE format

SimLLM emits OpenAI-style chunks and terminates with `[DONE]`:

```
data: {"id":"chatcmpl-…","object":"chat.completion.chunk","model":"openai_like_v1","choices":[{"index":0,"delta":{"role":"assistant"},"finish_reason":null}]}

data: {"id":"chatcmpl-…","object":"chat.completion.chunk","model":"openai_like_v1","choices":[{"index":0,"delta":{"content":"Hello "},"finish_reason":null}]}

data: {"id":"chatcmpl-…","object":"chat.completion.chunk","model":"openai_like_v1","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}

data: [DONE]
```

| Chunk | Content |
|-------|---------|
| First | role-only delta (`role: "assistant"`), no content |
| Content | one whitespace-tokenized token in `delta.content` |
| Final | empty delta with `finish_reason: "stop"` |
| Done | `data: [DONE]` |

The only `finish_reason` emitted on success is `"stop"`. Axum keeps the connection alive with periodic keep-alives (every 15s).

## How a stream is produced

```
1. Sample TTFT (+ drift)
2. Timeout check → if it fires, emit a stream error and stop
3. Sleep for TTFT
4. Decide mid-stream abort (and its cutoff token)
5. Pick content: a degrade mode body, else normal content
6. Whitespace-tokenize the content
7. Emit the role chunk
8. For each token (up to the cutoff): sample ITL, sleep, emit the content chunk
9. If aborting: stop after the cutoff (surface StreamAborted) — no final chunk
   Otherwise: emit the final chunk with finish_reason "stop"
10. Emit data: [DONE]
```

The **per-token ITL sleep in step 8 is what creates the token cadence** — each token is preceded by a freshly sampled ITL delay.

## TTFT

The delay before the first token:

```yaml
profiles:
  - name: openai_like_v1
    protocol: openai
    latency:
      ttft_ms:
        dist: lognormal
        p50: 420
        p95: 2400
```

```
Request                  First token
   │                          │
   ├──────────────────────────┤
   │           TTFT           │
   └──────────────────────────┘
```

TTFT can rise with load via a `drift` block — see [Load Drift](load-drift.md).

## ITL

The gap between successive tokens:

```yaml
latency:
  itl_ms:
    dist: normal_pos
    mean: 28
    jitter_pct: 35
```

```
tok1   tok2   tok3   tok4
  │      │      │      │
  ├──────┼──────┼──────┤
  │ ITL  │ ITL  │ ITL  │
  └──────┴──────┴──────┘
```

`normal_pos` (mean + percentage jitter, clipped to ≥ 0) is a natural fit for ITL. A fresh ITL is sampled per token, so cadence varies across the stream.

### Approximate total duration

```
duration ≈ TTFT + tokens * mean_ITL
```

## Output length

The number of tokens is sampled from `tokens.output_len_tokens`. A negative-binomial (`negbin`) distribution captures the over-dispersed length of real completions:

```yaml
tokens:
  input_overhead_tokens: 12         # added to prompt-token accounting
  output_len_tokens:
    dist: negbin
    mean: 260
    dispersion: 0.35
```

## Mid-stream abort

```yaml
streaming:
  abort_midstream:
    probability: 0.004        # 0.4% of streams
    cutoff_dist:              # optional — where the abort lands
      dist: beta
      alpha: 2.0
      beta: 5.0               # Beta(2,5) tends to abort early
```

```
Normal:  role ─ tok1 ─ tok2 ─ … ─ tokN ─ [stop] ─ [DONE]
Aborted: role ─ tok1 ─ tok2 ─ X (StreamAborted)        — no [stop] chunk
```

When abort fires, the cutoff token index is `output_tokens × cutoff_ratio` (≥ 1), where `cutoff_ratio` is sampled from `cutoff_dist` or uniformly in [0,1] if omitted. A `beta` distribution lets you bias aborts early (`Beta(2,5)`) or late (`Beta(5,2)`). See [Error Injection](error-injection.md).

## Streaming vs non-streaming

```bash
# Streaming
curl -N http://localhost:8080/v1/chat/completions \
  -H 'Content-Type: application/json' \
  -d '{"model":"openai_like_v1","stream":true,"messages":[{"role":"user","content":"Hi"}]}'

# Non-streaming
curl http://localhost:8080/v1/chat/completions \
  -H 'Content-Type: application/json' \
  -d '{"model":"openai_like_v1","stream":false,"messages":[{"role":"user","content":"Hi"}]}'
```

Non-streaming returns a complete JSON body after the simulated delay; the response is generated through the same timing model.

## Monitoring streaming

```promql
# TTFT p95
histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m]))

# ITL p95
histogram_quantile(0.95, rate(simllm_itl_seconds_bucket[5m]))
```

## Client examples

### Python (OpenAI SDK)

```python
from openai import OpenAI

client = OpenAI(base_url="http://localhost:8080/v1", api_key="anything")

stream = client.chat.completions.create(
    model="openai_like_v1",
    messages=[{"role": "user", "content": "Hello"}],
    stream=True,
)
for chunk in stream:
    delta = chunk.choices[0].delta.content
    if delta:
        print(delta, end="", flush=True)
```

### Measuring TTFT

```python
import time
start = time.time()
ttft = None
for chunk in stream:
    if ttft is None and chunk.choices[0].delta.content:
        ttft = time.time() - start
        print(f"TTFT: {ttft*1000:.0f}ms")
```

## Best practices

1. **Match real provider timing** — set TTFT/ITL from observed production percentiles.
2. **Test abort handling** — ensure your client tolerates a stream that ends without `finish_reason: "stop"`.
3. **Use `normal_pos` for ITL, `negbin` for length** — they fit real cadence and output-length shapes.
4. **Track TTFT/ITL percentiles** under load to confirm drift behaves as configured.
