# API Reference

SimLLM serves the APIs of OpenAI, Anthropic, Gemini and Vertex AI, AWS Bedrock, Cohere, Azure OpenAI and Ollama in each provider's own wire format, plus endpoints for health checks, metrics and test artifacts. The [provider and endpoint support table](providers.md) lists every route.

## Base URL

```
http://localhost:8080
```

## Endpoints Overview

### OpenAI-Compatible

| Method | Endpoint | Description |
|--------|----------|-------------|
| `POST` | `/v1/chat/completions` | Chat completions (streaming and non-streaming) |
| `POST` | `/v1/completions` | Legacy completions, with `echo` and prompt logprobs |
| `POST` | `/v1/responses` | Responses API (streaming and non-streaming) |
| `POST` | `/v1/embeddings` | Embeddings |
| `POST` | `/v1/images/generations` | Images (also `/edits`, `/variations`) |
| `POST` | `/v1/audio/speech` | Speech (also `/transcriptions`, `/translations`) |
| `POST` | `/v1/moderations` | Moderations |
| | `/v1/files`, `/v1/batches` | Files and batches |
| `GET` | `/v1/models` | List available models |

Other providers' routes are listed in the [support table](providers.md).

### Health & Readiness

| Method | Endpoint | Description |
|--------|----------|-------------|
| `GET` | `/health` | Health check |
| `GET` | `/ready` | Readiness check |

### Observability

| Method | Endpoint | Description |
|--------|----------|-------------|
| `GET` | `/metrics` | Prometheus metrics |

### Artifacts

| Method | Endpoint | Description |
|--------|----------|-------------|
| `GET` | `/artifacts/summary` | Test summary statistics |
| `GET` | `/artifacts/load` | Current load (RPS, queue depth) |
| `GET` | `/artifacts/models` | Configured models |
| `GET` | `/artifacts/bots` | Configured bots |
| `GET` | `/artifacts/config` | Configuration summary |

## Authentication

SimLLM accepts any API key for compatibility:

```bash
curl -H "Authorization: Bearer sk-anything" ...
```

The API key is not validated but is passed through for gateway compatibility.

## Sections

| Section | Description |
|---------|-------------|
| [OpenAI Compatible](openai-compatible.md) | Chat completions and models |
| [Health Checks](health.md) | Health and readiness endpoints |
| [Metrics](metrics.md) | Prometheus metrics endpoint |
| [Artifacts](artifacts.md) | Test artifact endpoints |
