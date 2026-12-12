# Health Check Endpoints

SimLLM provides health and readiness endpoints for container orchestration.

## GET /health

Basic health check endpoint.

### Request

```bash
curl http://localhost:8080/health
```

### Response

**Healthy (200 OK):**

```json
{
  "status": "healthy"
}
```

### Use Cases

- Container health checks
- Load balancer health probes
- Monitoring system checks

### Docker Health Check

```dockerfile
HEALTHCHECK --interval=30s --timeout=3s \
  CMD curl -f http://localhost:8080/health || exit 1
```

### Kubernetes Liveness Probe

```yaml
livenessProbe:
  httpGet:
    path: /health
    port: 8080
  initialDelaySeconds: 5
  periodSeconds: 10
```

## GET /ready

Readiness check endpoint. Indicates whether the server is ready to accept traffic.

### Request

```bash
curl http://localhost:8080/ready
```

### Response

**Ready (200 OK):**

```json
{
  "status": "ready"
}
```

### Use Cases

- Kubernetes readiness probes
- Graceful startup handling
- Traffic routing decisions

### Kubernetes Readiness Probe

```yaml
readinessProbe:
  httpGet:
    path: /ready
    port: 8080
  initialDelaySeconds: 3
  periodSeconds: 5
```

## Complete Kubernetes Configuration

```yaml
apiVersion: apps/v1
kind: Deployment
metadata:
  name: simllm
spec:
  replicas: 3
  template:
    spec:
      containers:
      - name: simllm
        image: ghcr.io/goodput-dev/simllm:latest
        ports:
        - containerPort: 8080
        livenessProbe:
          httpGet:
            path: /health
            port: 8080
          initialDelaySeconds: 5
          periodSeconds: 10
          timeoutSeconds: 3
          failureThreshold: 3
        readinessProbe:
          httpGet:
            path: /ready
            port: 8080
          initialDelaySeconds: 3
          periodSeconds: 5
          timeoutSeconds: 2
          failureThreshold: 2
```

## Docker Compose

```yaml
services:
  simllm:
    image: ghcr.io/goodput-dev/simllm:latest
    ports:
      - "8080:8080"
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:8080/health"]
      interval: 30s
      timeout: 3s
      retries: 3
      start_period: 10s
```

## Monitoring Integration

### Prometheus

Health status can be monitored via metrics:

```promql
# Check if service is up
up{job="simllm"}
```

### Alerting

```yaml
groups:
  - name: simllm
    rules:
      - alert: SimLLMDown
        expr: up{job="simllm"} == 0
        for: 1m
        labels:
          severity: critical
        annotations:
          summary: "SimLLM instance is down"
```
