# Streaming

How SimLLM simulates Server-Sent Events (SSE) streaming behavior.

## Overview

Real LLM APIs stream responses token-by-token using Server-Sent Events. SimLLM accurately simulates this streaming behavior, including:

- Time to First Token (TTFT)
- Inter-Token Latency (ITL)
- Stream abort/disconnect
- Token chunking patterns

## SSE Protocol

### Event Format

SimLLM follows the OpenAI SSE format:

```
data: {"id":"chatcmpl-abc","object":"chat.completion.chunk","created":1703123456,"model":"gpt-4o","choices":[{"index":0,"delta":{"content":"Hello"},"finish_reason":null}]}

data: {"id":"chatcmpl-abc","object":"chat.completion.chunk","created":1703123456,"model":"gpt-4o","choices":[{"index":0,"delta":{"content":" world"},"finish_reason":null}]}

data: {"id":"chatcmpl-abc","object":"chat.completion.chunk","created":1703123456,"model":"gpt-4o","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}

data: [DONE]
```

### Event Types

| Event | Description |
|-------|-------------|
| First chunk | Contains `role: "assistant"` |
| Content chunks | Contains `content` in delta |
| Final chunk | Contains `finish_reason` |
| Done | `[DONE]` marker |

## Timing Simulation

### TTFT (Time to First Token)

The delay before the first token is sent:

```
Request     First Token
   │             │
   ▼             ▼
   ├─────────────┤
   │    TTFT     │
   │   ~200ms    │
   └─────────────┘
```

Configuration:

```yaml
profiles:
  - name: gpt-4o
    latency:
      ttft:
        type: lognormal
        p50_ms: 200
        p95_ms: 500
```

### ITL (Inter-Token Latency)

Delay between subsequent tokens:

```
Token 1   Token 2   Token 3   Token 4
   │         │         │         │
   ▼         ▼         ▼         ▼
   ├─────────┼─────────┼─────────┤
   │   ITL   │   ITL   │   ITL   │
   │  ~30ms  │  ~35ms  │  ~28ms  │
   └─────────┴─────────┴─────────┘
```

Configuration:

```yaml
profiles:
  - name: gpt-4o
    latency:
      itl:
        type: lognormal
        p50_ms: 30
        p95_ms: 80
```

### Total Stream Duration

```
Total Duration = TTFT + (token_count - 1) * avg_ITL

Example:
  TTFT: 200ms
  Tokens: 100
  Avg ITL: 30ms

  Duration = 200 + (100 - 1) * 30 = 3170ms
```

## Configuration Examples

### Fast Model

```yaml
profiles:
  - name: gpt-4o-mini
    latency:
      ttft:
        type: lognormal
        p50_ms: 100
        p95_ms: 200
      itl:
        type: lognormal
        p50_ms: 15
        p95_ms: 40
```

### Slow Reasoning Model

```yaml
profiles:
  - name: o1-preview
    latency:
      ttft:
        type: lognormal
        p50_ms: 5000    # 5 second "thinking" time
        p95_ms: 15000
      itl:
        type: lognormal
        p50_ms: 20
        p95_ms: 50
```

### Variable Latency

```yaml
profiles:
  - name: variable-model
    latency:
      ttft:
        type: gamma
        shape: 2.0
        scale: 100.0   # Higher variance
      itl:
        type: gamma
        shape: 3.0
        scale: 10.0
```

## Stream Abort

SimLLM can simulate mid-stream disconnections:

```yaml
profiles:
  - name: unreliable
    streaming:
      abort_rate: 0.05   # 5% of streams abort
      abort_after:
        type: beta
        alpha: 2.0
        beta: 5.0        # Tends to abort early
```

### Abort Behavior

```
Normal Stream:
  ├──Token 1──Token 2──Token 3──...──Token N──[DONE]

Aborted Stream:
  ├──Token 1──Token 2──Token 3──X (connection closed)
                                 │
                            No [DONE] sent
```

### Abort Position Distribution

The `abort_after` parameter controls where in the stream the abort occurs:

```yaml
streaming:
  abort_rate: 0.1
  abort_after:
    # Beta(2, 5) - tends to abort early (20-30% through)
    type: beta
    alpha: 2.0
    beta: 5.0

    # Beta(5, 2) - tends to abort late (70-80% through)
    type: beta
    alpha: 5.0
    beta: 2.0

    # Beta(1, 1) - uniform, equal chance anywhere
    type: beta
    alpha: 1.0
    beta: 1.0
```

## Token Chunking

### Single Token Chunks

Default behavior - each SSE event contains one token:

```
data: {"delta":{"content":"Hello"}}
data: {"delta":{"content":" "}}
data: {"delta":{"content":"world"}}
data: {"delta":{"content":"!"}}
```

### Multi-Token Chunks

Some providers batch multiple tokens:

```yaml
profiles:
  - name: batched
    streaming:
      tokens_per_chunk:
        type: negbin
        r: 2
        p: 0.5    # Average ~2 tokens per chunk
```

Result:

```
data: {"delta":{"content":"Hello world"}}
data: {"delta":{"content":"! How"}}
data: {"delta":{"content":" are you?"}}
```

## Cutoff Distribution

Control output length distribution:

```yaml
profiles:
  - name: gpt-4o
    tokens:
      output:
        type: lognormal
        p50: 150
        p95: 500

      cutoff:
        type: normal_pos
        mean: 0.95
        std: 0.1
```

The `cutoff` determines what fraction of potential tokens are generated:

- `cutoff: 1.0` - Generate all tokens
- `cutoff: 0.5` - Generate half the potential tokens
- Distribution allows for variation

## Streaming vs Non-Streaming

SimLLM handles both modes:

### Streaming Request

```bash
curl -X POST http://localhost:8080/v1/chat/completions \
  -d '{"model": "gpt-4o", "stream": true, "messages": [...]}'
```

Response is SSE events with timing simulation.

### Non-Streaming Request

```bash
curl -X POST http://localhost:8080/v1/chat/completions \
  -d '{"model": "gpt-4o", "stream": false, "messages": [...]}'
```

Response is complete JSON after simulated delay:

```
Total delay = TTFT + token_count * avg_ITL
```

## Backpressure Handling

SimLLM handles slow clients gracefully:

```
Fast Generator          Slow Client
      │                      │
      ▼                      ▼
  ┌───────┐  Backpressure  ┌───────┐
  │ Token │───────────────▶│ Read  │
  │ Queue │    (bounded)   │       │
  └───────┘                └───────┘
      │                        │
      │   If queue full:       │
      │   Generator waits      │
      ▼                        ▼
```

Configuration:

```yaml
server:
  stream_buffer_size: 32  # Max queued chunks
```

## Monitoring Streaming

### Metrics

```promql
# TTFT histogram
histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m]))

# ITL histogram
histogram_quantile(0.95, rate(simllm_itl_seconds_bucket[5m]))

# Stream abort rate
rate(simllm_stream_aborts_total[5m]) / rate(simllm_requests_total[5m])
```

### Tracing

OpenTelemetry spans include:

| Attribute | Description |
|-----------|-------------|
| `llm.stream` | Whether streaming was used |
| `llm.ttft_ms` | Actual TTFT in milliseconds |
| `llm.itl_ms_avg` | Average ITL |
| `llm.stream.aborted` | Whether stream was aborted |
| `llm.tokens.output` | Number of tokens streamed |

## Client Implementation

### Python with OpenAI SDK

```python
from openai import OpenAI

client = OpenAI(
    base_url="http://localhost:8080/v1",
    api_key="anything"
)

# Streaming
stream = client.chat.completions.create(
    model="gpt-4o",
    messages=[{"role": "user", "content": "Hello"}],
    stream=True
)

for chunk in stream:
    if chunk.choices[0].delta.content:
        print(chunk.choices[0].delta.content, end="", flush=True)
```

### JavaScript with Fetch

```javascript
const response = await fetch('http://localhost:8080/v1/chat/completions', {
  method: 'POST',
  headers: { 'Content-Type': 'application/json' },
  body: JSON.stringify({
    model: 'gpt-4o',
    messages: [{ role: 'user', content: 'Hello' }],
    stream: true
  })
});

const reader = response.body.getReader();
const decoder = new TextDecoder();

while (true) {
  const { done, value } = await reader.read();
  if (done) break;

  const chunk = decoder.decode(value);
  // Parse SSE events
  for (const line of chunk.split('\n')) {
    if (line.startsWith('data: ') && line !== 'data: [DONE]') {
      const data = JSON.parse(line.slice(6));
      console.log(data.choices[0]?.delta?.content || '');
    }
  }
}
```

### curl

```bash
curl -N http://localhost:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "gpt-4o",
    "messages": [{"role": "user", "content": "Hello"}],
    "stream": true
  }'
```

The `-N` flag disables buffering to see tokens in real-time.

## Testing Streaming Behavior

### TTFT Verification

```python
import time
from openai import OpenAI

client = OpenAI(base_url="http://localhost:8080/v1", api_key="x")

start = time.time()
first_token_time = None

stream = client.chat.completions.create(
    model="gpt-4o",
    messages=[{"role": "user", "content": "Hello"}],
    stream=True
)

for chunk in stream:
    if first_token_time is None and chunk.choices[0].delta.content:
        first_token_time = time.time()
        ttft = first_token_time - start
        print(f"TTFT: {ttft*1000:.0f}ms")
```

### ITL Measurement

```python
token_times = []
for chunk in stream:
    if chunk.choices[0].delta.content:
        token_times.append(time.time())

itls = [token_times[i] - token_times[i-1] for i in range(1, len(token_times))]
print(f"Average ITL: {sum(itls)/len(itls)*1000:.0f}ms")
```

## Best Practices

1. **Match real provider timings**: Use observed TTFT/ITL from production
2. **Test abort handling**: Ensure your client handles disconnections
3. **Verify backpressure**: Test with slow consumers
4. **Monitor stream metrics**: Track TTFT/ITL percentiles in production
5. **Use appropriate distributions**: Lognormal typically matches real behavior
