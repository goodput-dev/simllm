# Artifacts

JSON endpoints for test summaries and CI/CD integration.

## Overview

SimLLM provides artifact endpoints that return JSON data suitable for CI/CD pipelines, dashboards, and automation scripts.

## Endpoints

### GET /artifacts/summary

Returns overall test summary statistics.

```bash
curl http://localhost:8080/artifacts/summary
```

Response:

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
| `total_requests` | integer | Total requests processed since start |
| `active_requests` | integer | Currently in-flight requests |
| `current_rps` | number | Current requests per second |
| `profiles` | array | List of configured profile names |
| `uptime_secs` | integer | Server uptime in seconds |

### GET /artifacts/load

Returns current load statistics.

```bash
curl http://localhost:8080/artifacts/load
```

Response:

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

### GET /artifacts/models

Returns configured model (profile) information.

```bash
curl http://localhost:8080/artifacts/models
```

Response:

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

### GET /artifacts/bots

Returns configured bot information.

```bash
curl http://localhost:8080/artifacts/bots
```

Response:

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

### GET /artifacts/config

Returns configuration summary.

```bash
curl http://localhost:8080/artifacts/config
```

Response:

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

## CI/CD Integration

### GitHub Actions

```yaml
name: Load Test

on: [push]

jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4

      - name: Start SimLLM
        run: |
          docker run -d --name simllm -p 8080:8080 \
            -v ${{ github.workspace }}/config.yaml:/config.yaml \
            simllm/simllm:latest
          sleep 5

      - name: Run load test
        run: k6 run load-test.js

      - name: Collect artifacts
        run: |
          mkdir -p artifacts
          curl -s http://localhost:8080/artifacts/summary > artifacts/summary.json
          curl -s http://localhost:8080/artifacts/load > artifacts/load.json

      - name: Upload artifacts
        uses: actions/upload-artifact@v3
        with:
          name: simllm-results
          path: artifacts/

      - name: Validate results
        run: |
          requests=$(jq '.total_requests' artifacts/summary.json)
          if [ "$requests" -lt 1000 ]; then
            echo "Insufficient requests: $requests"
            exit 1
          fi
```

### GitLab CI

```yaml
load_test:
  stage: test
  services:
    - name: simllm/simllm:latest
      alias: simllm
  script:
    - k6 run load-test.js
    - curl -s http://simllm:8080/artifacts/summary > summary.json
  artifacts:
    paths:
      - summary.json
    when: always
```

### Jenkins

```groovy
pipeline {
    agent any
    stages {
        stage('Load Test') {
            steps {
                sh 'docker run -d --name simllm -p 8080:8080 simllm/simllm:latest'
                sh 'sleep 5'
                sh 'k6 run load-test.js'
                sh 'curl -s http://localhost:8080/artifacts/summary > summary.json'
            }
            post {
                always {
                    archiveArtifacts artifacts: 'summary.json'
                    sh 'docker stop simllm'
                }
            }
        }
    }
}
```

## Validation Scripts

### Basic Validation

```bash
#!/bin/bash
# validate-test.sh

set -e

SUMMARY=$(curl -s http://localhost:8080/artifacts/summary)
LOAD=$(curl -s http://localhost:8080/artifacts/load)

# Check minimum requests
REQUESTS=$(echo $SUMMARY | jq '.total_requests')
if [ "$REQUESTS" -lt 1000 ]; then
    echo "FAIL: Only $REQUESTS requests (minimum: 1000)"
    exit 1
fi

# Check RPS
RPS=$(echo $LOAD | jq '.current_rps')
echo "Current RPS: $RPS"

# Check no active requests at end
ACTIVE=$(echo $SUMMARY | jq '.active_requests')
if [ "$ACTIVE" -gt 0 ]; then
    echo "WARN: $ACTIVE requests still active"
fi

echo "PASS: Test completed with $REQUESTS requests"
```

### Threshold Validation

```bash
#!/bin/bash
# check-thresholds.sh

SUMMARY=$(curl -s http://localhost:8080/artifacts/summary)

# Extract values
TOTAL=$(echo $SUMMARY | jq '.total_requests')
RPS=$(echo $SUMMARY | jq '.current_rps')

# Define thresholds
MIN_REQUESTS=10000
MIN_RPS=100

# Validate
PASS=true

if [ "$TOTAL" -lt "$MIN_REQUESTS" ]; then
    echo "FAIL: total_requests ($TOTAL) < $MIN_REQUESTS"
    PASS=false
fi

if (( $(echo "$RPS < $MIN_RPS" | bc -l) )); then
    echo "FAIL: current_rps ($RPS) < $MIN_RPS"
    PASS=false
fi

if [ "$PASS" = true ]; then
    echo "All thresholds passed"
    exit 0
else
    exit 1
fi
```

## Dashboard Integration

### Grafana Annotations

```bash
# Create annotation at test start
curl -X POST http://grafana:3000/api/annotations \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $GRAFANA_TOKEN" \
  -d '{
    "text": "Load test started",
    "tags": ["simllm", "load-test"]
  }'

# Run test
k6 run load-test.js

# Create annotation with results
SUMMARY=$(curl -s http://localhost:8080/artifacts/summary)
REQUESTS=$(echo $SUMMARY | jq '.total_requests')

curl -X POST http://grafana:3000/api/annotations \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $GRAFANA_TOKEN" \
  -d "{
    \"text\": \"Load test completed: $REQUESTS requests\",
    \"tags\": [\"simllm\", \"load-test\"]
  }"
```

### Custom Dashboard

```python
# dashboard_updater.py
import requests
import json

def update_dashboard():
    # Get SimLLM artifacts
    summary = requests.get("http://localhost:8080/artifacts/summary").json()
    load = requests.get("http://localhost:8080/artifacts/load").json()

    # Update dashboard data
    dashboard_data = {
        "simllm": {
            "total_requests": summary["total_requests"],
            "current_rps": load["current_rps"],
            "active_requests": summary["active_requests"],
            "uptime": summary["uptime_secs"]
        }
    }

    # Push to dashboard API
    requests.post(
        "http://dashboard:8000/api/metrics",
        json=dashboard_data
    )
```

## Polling for Metrics

### Continuous Monitoring

```bash
#!/bin/bash
# monitor.sh

while true; do
    LOAD=$(curl -s http://localhost:8080/artifacts/load)
    RPS=$(echo $LOAD | jq -r '.current_rps')
    ACTIVE=$(echo $LOAD | jq -r '.active_requests')

    echo "$(date +%H:%M:%S) RPS: $RPS Active: $ACTIVE"
    sleep 1
done
```

### Python Monitor

```python
import time
import requests

def monitor_simllm(duration_seconds=60):
    start = time.time()
    samples = []

    while time.time() - start < duration_seconds:
        try:
            load = requests.get("http://localhost:8080/artifacts/load").json()
            samples.append({
                "timestamp": time.time(),
                "rps": load["current_rps"],
                "active": load["active_requests"]
            })
        except requests.RequestException as e:
            print(f"Error: {e}")

        time.sleep(1)

    return samples

# Analyze results
samples = monitor_simllm(60)
avg_rps = sum(s["rps"] for s in samples) / len(samples)
max_active = max(s["active"] for s in samples)
print(f"Average RPS: {avg_rps:.1f}")
print(f"Max Active: {max_active}")
```

## Report Generation

### JSON Report

```python
import json
import requests
from datetime import datetime

def generate_report():
    summary = requests.get("http://localhost:8080/artifacts/summary").json()
    load = requests.get("http://localhost:8080/artifacts/load").json()
    models = requests.get("http://localhost:8080/artifacts/models").json()
    config = requests.get("http://localhost:8080/artifacts/config").json()

    report = {
        "timestamp": datetime.utcnow().isoformat(),
        "summary": summary,
        "load": load,
        "models": models["models"],
        "config": config
    }

    with open("report.json", "w") as f:
        json.dump(report, f, indent=2)

    return report
```

### HTML Report

```python
def generate_html_report():
    summary = requests.get("http://localhost:8080/artifacts/summary").json()

    html = f"""
    <!DOCTYPE html>
    <html>
    <head><title>SimLLM Test Report</title></head>
    <body>
        <h1>SimLLM Test Report</h1>
        <p>Generated: {datetime.now()}</p>

        <h2>Summary</h2>
        <table>
            <tr><td>Total Requests</td><td>{summary['total_requests']}</td></tr>
            <tr><td>Current RPS</td><td>{summary['current_rps']:.1f}</td></tr>
            <tr><td>Uptime</td><td>{summary['uptime_secs']}s</td></tr>
            <tr><td>Profiles</td><td>{', '.join(summary['profiles'])}</td></tr>
        </table>
    </body>
    </html>
    """

    with open("report.html", "w") as f:
        f.write(html)
```

## Best Practices

1. **Collect at test end** - Wait for active requests to complete
2. **Store artifacts** - Archive for historical comparison
3. **Validate thresholds** - Fail CI on threshold violations
4. **Include in reports** - Add to test documentation
5. **Poll sparingly** - 1-second intervals for monitoring
6. **Handle errors** - Retry on transient failures
