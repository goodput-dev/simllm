# Logging

Structured logging for debugging and monitoring.

## Overview

SimLLM uses structured logging with configurable verbosity levels. Logs are output to stderr in a human-readable format suitable for both development and production.

## Log Levels

### Available Levels

| Level | Description | Use Case |
|-------|-------------|----------|
| `error` | Errors only | Production (minimal) |
| `warn` | Warnings and errors | Production (default) |
| `info` | General information | Production (verbose) |
| `debug` | Debug information | Development |
| `trace` | Detailed tracing | Debugging issues |

### Setting Log Level

```bash
# Environment variable
RUST_LOG=info simllm serve --config config.yaml

# Per-module
RUST_LOG=simllm=debug,simllm::server=trace simllm serve --config config.yaml

# Multiple modules
RUST_LOG=simllm=info,tower_http=debug simllm serve --config config.yaml
```

## Log Format

### Default Format

```
2024-01-15T10:30:00.123Z  INFO simllm::server > Starting SimLLM on 0.0.0.0:8080
2024-01-15T10:30:00.124Z  INFO simllm::config > Loaded 2 profiles
2024-01-15T10:30:00.125Z  INFO simllm::config > Loaded 3 bot types
2024-01-15T10:30:00.126Z  INFO simllm::server > Server ready with seed: 42
```

### Structured Fields

```
2024-01-15T10:30:05.456Z DEBUG simllm::handler > request{id="abc123" model="gpt-4o"}
2024-01-15T10:30:05.789Z DEBUG simllm::handler > response{id="abc123" tokens=150 ttft_ms=235}
```

## Log Categories

### Startup Logs

```
INFO  simllm::server > Starting SimLLM on 0.0.0.0:8080
INFO  simllm::config > Loaded configuration from config.yaml
INFO  simllm::config > Loaded 2 profiles: gpt-4o, gpt-4o-mini
INFO  simllm::config > Loaded 3 bot types: helpdesk, analyst, tool_user
INFO  simllm::telemetry > OpenTelemetry enabled: http://otel-collector:4318
INFO  simllm::telemetry > Prometheus enabled: /metrics
INFO  simllm::server > Server ready with seed: 42
```

### Request Logs

```
DEBUG simllm::handler > Incoming request id="abc123" model="gpt-4o" stream=true
DEBUG simllm::handler > Selected profile="gpt-4o" bot="helpdesk"
DEBUG simllm::handler > Generated tokens=150 ttft_ms=235 itl_avg_ms=32
DEBUG simllm::handler > Request complete id="abc123" duration_ms=5120
```

### Error Logs

```
WARN  simllm::handler > Rate limit triggered id="def456" profile="gpt-4o"
ERROR simllm::handler > Request failed id="ghi789" error="timeout"
ERROR simllm::server > Connection error: Connection reset by peer
```

## Configuration Examples

### Development

```bash
# Verbose logging for development
RUST_LOG=simllm=debug simllm serve --config config.yaml
```

Output:
```
DEBUG simllm::config > Parsing profile: gpt-4o
DEBUG simllm::config > TTFT distribution: LogNormal { p50: 200, p95: 500 }
DEBUG simllm::handler > Request abc123: model=gpt-4o stream=true
DEBUG simllm::generator > Sampling TTFT: 235ms
DEBUG simllm::generator > Token 1: "Hello"
DEBUG simllm::generator > Token 2: " world"
...
```

### Production

```bash
# Minimal logging for production
RUST_LOG=warn simllm serve --config config.yaml
```

Output:
```
WARN  simllm::handler > Rate limit triggered profile="gpt-4o"
ERROR simllm::server > Internal error: database connection failed
```

### Debugging Specific Issues

```bash
# Debug only request handling
RUST_LOG=simllm::handler=debug simllm serve --config config.yaml

# Debug HTTP layer
RUST_LOG=tower_http=debug simllm serve --config config.yaml

# Trace everything
RUST_LOG=trace simllm serve --config config.yaml
```

## Docker Logging

### View Logs

```bash
# Follow logs
docker logs -f simllm

# Last 100 lines
docker logs --tail 100 simllm

# Since timestamp
docker logs --since 2024-01-15T10:00:00 simllm
```

### Log Drivers

```yaml
# docker-compose.yaml
services:
  simllm:
    image: ghcr.io/goodput-dev/simllm:latest
    environment:
      - RUST_LOG=info
    logging:
      driver: json-file
      options:
        max-size: "10m"
        max-file: "3"
```

### Logging to External Systems

```yaml
# Fluentd
logging:
  driver: fluentd
  options:
    fluentd-address: localhost:24224
    tag: simllm

# Loki
logging:
  driver: loki
  options:
    loki-url: http://loki:3100/loki/api/v1/push
    loki-batch-size: "400"
```

## Kubernetes Logging

### View Logs

```bash
# Pod logs
kubectl logs -l app=simllm

# Follow logs
kubectl logs -f deployment/simllm

# Previous container logs
kubectl logs -l app=simllm --previous
```

### Log Level via ConfigMap

```yaml
apiVersion: v1
kind: ConfigMap
metadata:
  name: simllm-env
data:
  RUST_LOG: "simllm=info"
---
apiVersion: apps/v1
kind: Deployment
spec:
  template:
    spec:
      containers:
      - name: simllm
        envFrom:
        - configMapRef:
            name: simllm-env
```

### Sidecar for Log Collection

```yaml
containers:
- name: simllm
  image: ghcr.io/goodput-dev/simllm:latest

- name: fluentbit
  image: fluent/fluent-bit:latest
  volumeMounts:
  - name: varlog
    mountPath: /var/log
```

## Log Aggregation

### Loki + Grafana

```yaml
# docker-compose.yaml
services:
  simllm:
    image: ghcr.io/goodput-dev/simllm:latest
    logging:
      driver: loki
      options:
        loki-url: http://loki:3100/loki/api/v1/push

  loki:
    image: grafana/loki:latest
    ports:
      - "3100:3100"

  grafana:
    image: grafana/grafana:latest
    ports:
      - "3000:3000"
```

### LogQL Queries

```logql
# All SimLLM logs
{job="simllm"}

# Error logs only
{job="simllm"} |= "ERROR"

# Request logs
{job="simllm"} |= "request"

# Parse structured logs
{job="simllm"} | json | model="gpt-4o"
```

### ELK Stack

```yaml
services:
  simllm:
    image: ghcr.io/goodput-dev/simllm:latest
    logging:
      driver: gelf
      options:
        gelf-address: "udp://logstash:12201"
```

## Log Analysis

### Common Patterns

```bash
# Count errors
grep -c "ERROR" simllm.log

# Find rate limits
grep "Rate limit" simllm.log

# Extract request IDs
grep -oP 'id="[^"]+"' simllm.log | sort | uniq -c

# Calculate request rate
grep "Request complete" simllm.log | wc -l
```

### Performance Analysis

```bash
# Find slow requests (TTFT > 1000ms)
grep -E 'ttft_ms=[0-9]{4,}' simllm.log

# Average TTFT
grep -oP 'ttft_ms=\K[0-9]+' simllm.log | awk '{sum+=$1; count++} END {print sum/count}'
```

## Correlation with Traces

### Request ID Correlation

Logs include request IDs that match trace spans:

```
Log:   DEBUG simllm::handler > Request id="abc123" model="gpt-4o"
Trace: Span { request_id: "abc123", model: "gpt-4o", ... }
```

### Finding Related Traces

1. Find request ID in logs
2. Search traces by `request_id` attribute
3. Correlate timing information

## Best Practices

1. **Use appropriate levels** - `info` for production, `debug` for development
2. **Include request IDs** - Enable correlation with traces
3. **Rotate logs** - Use log drivers with size limits
4. **Aggregate centrally** - Use Loki, ELK, or similar
5. **Monitor log volume** - High volume may indicate issues
6. **Secure sensitive data** - Logs don't include request bodies

## Troubleshooting

### No Logs Appearing

```bash
# Check RUST_LOG is set
echo $RUST_LOG

# Try explicit level
RUST_LOG=simllm=info simllm serve --config config.yaml

# Check stderr redirection
simllm serve --config config.yaml 2>&1 | head
```

### Too Many Logs

```bash
# Reduce verbosity
RUST_LOG=warn simllm serve --config config.yaml

# Filter specific modules
RUST_LOG=simllm=info,tower_http=warn simllm serve --config config.yaml
```

### Missing Request Logs

```bash
# Enable handler debug logs
RUST_LOG=simllm::handler=debug simllm serve --config config.yaml
```
