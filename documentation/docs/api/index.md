# API Reference

SimLLM provides an OpenAI-compatible API plus additional endpoints for health checks, metrics, and test artifacts.

## Base URL

```
http://localhost:8080
```

## Endpoints Overview

### OpenAI-Compatible

| Method | Endpoint | Description |
|--------|----------|-------------|
| `POST` | `/v1/chat/completions` | Chat completions (streaming and non-streaming) |
| `GET` | `/v1/models` | List available models |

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
