# Quick Start

Get SimLLM running and make your first request in 5 minutes.

## Step 1: Create a Configuration File

Create a file named `simllm.yaml`:

```yaml
server:
  listen: 0.0.0.0:8080
  seed: 42

profiles:
  - name: gpt-4o
    protocol: openai
    latency:
      ttft_ms:
        dist: lognormal
        p50: 500
        p95: 2000
      itl_ms:
        dist: normal_pos
        mean: 30
        jitter_pct: 30
    tokens:
      input_overhead_tokens: 10
      output_len_tokens:
        dist: negbin
        mean: 100
        dispersion: 0.5

bots:
  - name: default
    weight: 1.0

observability:
  prometheus:
    enabled: true
```

## Step 2: Start SimLLM

```bash
simllm --config simllm.yaml
```

You should see:

```
INFO  SimLLM server listening on 0.0.0.0:8080
INFO  Endpoints:
INFO    POST /v1/chat/completions  - OpenAI-compatible chat completions
INFO    GET  /v1/models            - List available models
INFO    GET  /health               - Health check
INFO    GET  /metrics              - Prometheus metrics
```

## Step 3: Make a Request

### Non-streaming Request

```bash
curl http://localhost:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "gpt-4o",
    "messages": [
      {"role": "user", "content": "Hello, how are you?"}
    ]
  }'
```

Response:

```json
{
  "id": "chatcmpl-abc123",
  "object": "chat.completion",
  "created": 1234567890,
  "model": "gpt-4o",
  "choices": [
    {
      "index": 0,
      "message": {
        "role": "assistant",
        "content": "Hello! I'm doing well, thank you for asking..."
      },
      "finish_reason": "stop"
    }
  ],
  "usage": {
    "prompt_tokens": 15,
    "completion_tokens": 42,
    "total_tokens": 57
  }
}
```

### Streaming Request

```bash
curl http://localhost:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "gpt-4o",
    "messages": [
      {"role": "user", "content": "Hello"}
    ],
    "stream": true
  }'
```

You'll see Server-Sent Events:

```
data: {"id":"chatcmpl-abc123","object":"chat.completion.chunk","choices":[{"delta":{"role":"assistant"}}]}

data: {"id":"chatcmpl-abc123","object":"chat.completion.chunk","choices":[{"delta":{"content":"Hello"}}]}

data: {"id":"chatcmpl-abc123","object":"chat.completion.chunk","choices":[{"delta":{"content":"!"}}]}

data: [DONE]
```

## Step 4: Check Metrics

View Prometheus metrics:

```bash
curl http://localhost:8080/metrics
```

View current load:

```bash
curl http://localhost:8080/artifacts/load
```

## Step 5: Point Your Gateway

If you're using a gateway like LiteLLM:

```bash
export OPENAI_BASE_URL=http://localhost:8080
export OPENAI_API_KEY=sk-simllm  # Any key works
```

Your existing applications will now use SimLLM!

## What's Next?

- [First Configuration](first-config.md) - Customize your setup
- [Configuration Reference](../configuration/index.md) - Full configuration options
- [Load Testing](../integration/load-testing.md) - Run load tests with k6
