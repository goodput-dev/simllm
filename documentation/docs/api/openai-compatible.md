# OpenAI-Compatible API

SimLLM implements OpenAI's Chat Completions API for drop-in compatibility.

## POST /v1/chat/completions

Create a chat completion (streaming or non-streaming).

### Request

```bash
curl http://localhost:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer sk-anything" \
  -d '{
    "model": "gpt-4o",
    "messages": [
      {"role": "system", "content": "You are a helpful assistant."},
      {"role": "user", "content": "Hello!"}
    ],
    "stream": false,
    "max_tokens": 100,
    "temperature": 0.7
  }'
```

### Request Body

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `model` | string | Yes | Model name (matches profile name) |
| `messages` | array | Yes | Conversation messages |
| `stream` | boolean | No | Enable SSE streaming (default: false) |
| `max_tokens` | integer | No | Maximum output tokens |
| `temperature` | number | No | Sampling temperature (ignored) |
| `seed` | integer | No | Random seed for reproducibility |

### Message Format

```json
{
  "role": "user|assistant|system",
  "content": "Message content"
}
```

### Non-Streaming Response

```json
{
  "id": "chatcmpl-abc123def456",
  "object": "chat.completion",
  "created": 1703123456,
  "model": "gpt-4o",
  "choices": [
    {
      "index": 0,
      "message": {
        "role": "assistant",
        "content": "Hello! How can I help you today?"
      },
      "finish_reason": "stop"
    }
  ],
  "usage": {
    "prompt_tokens": 25,
    "completion_tokens": 12,
    "total_tokens": 37
  }
}
```

### Streaming Response

With `"stream": true`, responses are Server-Sent Events:

```bash
curl http://localhost:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{"model": "gpt-4o", "messages": [{"role": "user", "content": "Hi"}], "stream": true}'
```

Response:

```
data: {"id":"chatcmpl-abc123","object":"chat.completion.chunk","created":1703123456,"model":"gpt-4o","choices":[{"index":0,"delta":{"role":"assistant"},"finish_reason":null}]}

data: {"id":"chatcmpl-abc123","object":"chat.completion.chunk","created":1703123456,"model":"gpt-4o","choices":[{"index":0,"delta":{"content":"Hello"},"finish_reason":null}]}

data: {"id":"chatcmpl-abc123","object":"chat.completion.chunk","created":1703123456,"model":"gpt-4o","choices":[{"index":0,"delta":{"content":"!"},"finish_reason":null}]}

data: {"id":"chatcmpl-abc123","object":"chat.completion.chunk","created":1703123456,"model":"gpt-4o","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}

data: [DONE]
```

### Finish Reasons

| Reason | Description |
|--------|-------------|
| `stop` | Normal completion |
| `length` | Max tokens reached |
| `content_filter` | Content filtered (refusal) |

### Error Responses

**400 Bad Request** - Invalid request:

```json
{
  "error": {
    "message": "Model 'unknown-model' not found",
    "type": "invalid_request_error",
    "code": "model_not_found"
  }
}
```

**429 Too Many Requests** - Rate limited:

```json
{
  "error": {
    "message": "Rate limit exceeded",
    "type": "rate_limit_error",
    "code": "rate_limit_exceeded"
  }
}
```

**500 Internal Server Error** - Server error:

```json
{
  "error": {
    "message": "Internal server error",
    "type": "server_error",
    "code": "internal_error"
  }
}
```

## GET /v1/models

List available models (profiles).

### Request

```bash
curl http://localhost:8080/v1/models
```

### Response

```json
{
  "object": "list",
  "data": [
    {
      "id": "gpt-4o",
      "object": "model",
      "created": 1703123456,
      "owned_by": "simllm"
    },
    {
      "id": "gpt-4o-mini",
      "object": "model",
      "created": 1703123456,
      "owned_by": "simllm"
    }
  ]
}
```

## Authentication

SimLLM accepts any API key for gateway compatibility:

```bash
curl -H "Authorization: Bearer sk-anything" ...
```

The API key is not validated but passed through in headers for gateway testing.

## Model Selection

The `model` field in requests is matched against profile names:

```yaml
profiles:
  - name: gpt-4o        # Matches model: "gpt-4o"
  - name: gpt-4o-mini   # Matches model: "gpt-4o-mini"
```

If no exact match is found, the first profile is used as default.

## Simulated Behaviors

### Latency

TTFT and ITL are simulated based on profile configuration:

- First chunk appears after TTFT delay
- Subsequent chunks have ITL delays between them

### Errors

Based on profile error configuration:

- 429 errors for rate limiting
- 500 errors for server failures
- Timeouts for slow requests

### Streaming Abort

Streams may abort mid-response based on `abort_midstream` configuration.

### Content

Token content is synthetically generated, not from a real model. The focus is on timing and behavior realism, not content.
