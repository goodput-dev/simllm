# Artifacts Endpoints

JSON endpoints for test summaries and runtime information.

## GET /artifacts/summary

Returns test summary statistics.

### Request

```bash
curl http://localhost:8080/artifacts/summary
```

### Response

```json
{
  "total_requests": 15234,
  "active_requests": 12,
  "current_rps": 45.2,
  "profiles": ["gpt-4o", "gpt-4o-mini"],
  "uptime_secs": 3600
}
```

| Field | Type | Description |
|-------|------|-------------|
| `total_requests` | integer | Total requests processed |
| `active_requests` | integer | Currently in-flight requests |
| `current_rps` | number | Current requests per second |
| `profiles` | array | List of configured profile names |
| `uptime_secs` | integer | Server uptime in seconds |

### Use Cases

- CI/CD test summary
- Dashboard widgets
- Health monitoring

## GET /artifacts/load

Returns current load statistics.

### Request

```bash
curl http://localhost:8080/artifacts/load
```

### Response

```json
{
  "current_rps": 45.2,
  "queue_depth": 12,
  "active_requests": 12
}
```

| Field | Type | Description |
|-------|------|-------------|
| `current_rps` | number | Requests per second (1s window) |
| `queue_depth` | integer | Current queue depth |
| `active_requests` | integer | In-flight requests |

### Use Cases

- Auto-scaling decisions
- Load monitoring
- Drift signal verification

## GET /artifacts/models

Returns configured model (profile) information.

### Request

```bash
curl http://localhost:8080/artifacts/models
```

### Response

```json
{
  "models": [
    {
      "name": "gpt-4o",
      "protocol": "openai",
      "model_family": "gpt4"
    },
    {
      "name": "gpt-4o-mini",
      "protocol": "openai",
      "model_family": "gpt4"
    }
  ]
}
```

| Field | Type | Description |
|-------|------|-------------|
| `name` | string | Profile/model name |
| `protocol` | string | Protocol type |
| `model_family` | string | Optional model family |

## GET /artifacts/bots

Returns configured bot information.

### Request

```bash
curl http://localhost:8080/artifacts/bots
```

### Response

```json
{
  "bots": [
    {
      "name": "helpdesk",
      "weight": 0.5
    },
    {
      "name": "analyst",
      "weight": 0.3
    },
    {
      "name": "tool_user",
      "weight": 0.2
    }
  ]
}
```

| Field | Type | Description |
|-------|------|-------------|
| `name` | string | Bot name |
| `weight` | number | Selection weight |

## GET /artifacts/config

Returns configuration summary.

### Request

```bash
curl http://localhost:8080/artifacts/config
```

### Response

```json
{
  "server_listen": "0.0.0.0:8080",
  "storage_path": "./simllm_data",
  "profile_count": 2,
  "bot_count": 3,
  "otel_enabled": true,
  "prometheus_enabled": true
}
```

| Field | Type | Description |
|-------|------|-------------|
| `server_listen` | string | Listen address |
| `storage_path` | string | Data directory |
| `profile_count` | integer | Number of profiles |
| `bot_count` | integer | Number of bots |
| `otel_enabled` | boolean | OpenTelemetry status |
| `prometheus_enabled` | boolean | Prometheus status |

## CI/CD Integration

### GitHub Actions

```yaml
- name: Run load test
  run: |
    ./simllm --config test.yaml &
    sleep 5
    k6 run load-test.js

- name: Collect artifacts
  run: |
    curl -s http://localhost:8080/artifacts/summary > summary.json
    curl -s http://localhost:8080/artifacts/load > load.json

- name: Upload artifacts
  uses: actions/upload-artifact@v3
  with:
    name: simllm-results
    path: |
      summary.json
      load.json
```

### Test Validation

```bash
#!/bin/bash
# Check error rate
summary=$(curl -s http://localhost:8080/artifacts/summary)
requests=$(echo $summary | jq '.total_requests')

if [ "$requests" -lt 1000 ]; then
  echo "Insufficient requests: $requests"
  exit 1
fi

echo "Test passed with $requests requests"
```

### Grafana Annotations

```bash
# Create annotation at test start/end
curl -X POST http://grafana:3000/api/annotations \
  -H "Content-Type: application/json" \
  -d '{
    "text": "Load test completed",
    "tags": ["simllm", "load-test"]
  }'
```

## Polling for Metrics

```bash
# Continuous monitoring
while true; do
  curl -s http://localhost:8080/artifacts/load | jq '.current_rps'
  sleep 1
done
```

## Response Codes

| Code | Description |
|------|-------------|
| 200 | Success |
| 500 | Internal error |

All artifact endpoints return JSON with `Content-Type: application/json`.
