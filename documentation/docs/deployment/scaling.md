# Scaling

Strategies for scaling SimLLM for different use cases.

## Scaling Considerations

### When to Scale

| Scenario | Scale Strategy |
|----------|----------------|
| Higher throughput | Horizontal (more instances) |
| More memory per request | Vertical (larger instances) |
| Different behaviors | Multiple deployments |
| Geographic distribution | Regional deployments |

### Scaling Characteristics

SimLLM is designed to be horizontally scalable:

- **Stateless**: Each request is independent
- **Low memory**: ~5KB per active request
- **CPU-bound**: Primarily async I/O
- **No shared state**: Instances don't coordinate

## Horizontal Scaling

### Multiple Instances

The seed is defined in the config file (`server.seed`). Mount the same config
into each instance to share it; there is no `--seed` CLI flag on `serve`.

```yaml
# docker-compose.yaml
services:
  simllm-1:
    image: ghcr.io/goodput-dev/simllm:latest
    ports:
      - "8081:8080"
    command: ["serve", "--config", "/config.yaml"]

  simllm-2:
    image: ghcr.io/goodput-dev/simllm:latest
    ports:
      - "8082:8080"
    command: ["serve", "--config", "/config.yaml"]

  simllm-3:
    image: ghcr.io/goodput-dev/simllm:latest
    ports:
      - "8083:8080"
    command: ["serve", "--config", "/config.yaml"]

  nginx:
    image: nginx:alpine
    ports:
      - "8080:80"
    volumes:
      - ./nginx.conf:/etc/nginx/nginx.conf
    depends_on:
      - simllm-1
      - simllm-2
      - simllm-3
```

### NGINX Load Balancer

```nginx
# nginx.conf
upstream simllm {
    least_conn;
    server simllm-1:8080;
    server simllm-2:8080;
    server simllm-3:8080;
}

server {
    listen 80;

    location / {
        proxy_pass http://simllm;
        proxy_http_version 1.1;
        proxy_set_header Connection "";
        proxy_buffering off;
    }
}
```

### Kubernetes HPA

```yaml
apiVersion: autoscaling/v2
kind: HorizontalPodAutoscaler
metadata:
  name: simllm-hpa
spec:
  scaleTargetRef:
    apiVersion: apps/v1
    kind: Deployment
    name: simllm
  minReplicas: 2
  maxReplicas: 20
  metrics:
  - type: Resource
    resource:
      name: cpu
      target:
        type: Utilization
        averageUtilization: 70
```

## Determinism Across Instances

### Same Seed Strategy

All instances use the same seed for consistent behavior:

```yaml
# All instances
server:
  seed: 42
```

Same request to any instance produces same behavior (given same request ID).

### Request Routing for Determinism

For strict determinism, route same requests to same instance:

```nginx
upstream simllm {
    hash $request_body consistent;
    server simllm-1:8080;
    server simllm-2:8080;
    server simllm-3:8080;
}
```

### Per-Instance Seeds

Different seeds for testing variance:

```yaml
# Instance 1
server:
  seed: 1

# Instance 2
server:
  seed: 2

# Instance 3
server:
  seed: 3
```

## Load Distribution

### Round Robin

```nginx
upstream simllm {
    server simllm-1:8080;
    server simllm-2:8080;
    server simllm-3:8080;
}
```

### Least Connections

```nginx
upstream simllm {
    least_conn;
    server simllm-1:8080;
    server simllm-2:8080;
    server simllm-3:8080;
}
```

### Weighted Distribution

```nginx
upstream simllm {
    server simllm-1:8080 weight=3;  # 60%
    server simllm-2:8080 weight=1;  # 20%
    server simllm-3:8080 weight=1;  # 20%
}
```

## Multi-Profile Deployment

### Separate Deployments per Profile

```yaml
# Fast model deployment
services:
  simllm-fast:
    image: ghcr.io/goodput-dev/simllm:latest
    volumes:
      - ./fast-config.yaml:/config.yaml

# Slow model deployment
  simllm-slow:
    image: ghcr.io/goodput-dev/simllm:latest
    volumes:
      - ./slow-config.yaml:/config.yaml
```

### Route by Model

```nginx
map $request_body $backend {
    ~*"gpt-4o-mini" simllm-fast;
    ~*"gpt-4o" simllm-slow;
    default simllm-fast;
}

server {
    location /v1/chat/completions {
        proxy_pass http://$backend;
    }
}
```

## Resource Sizing

### Baseline Requirements

| Metric | Minimum | Recommended |
|--------|---------|-------------|
| CPU | 0.1 core | 0.5 core |
| Memory | 64 MB | 256 MB |
| Network | 1 Mbps | 10 Mbps |

### Per-Request Overhead

| Component | Memory | CPU |
|-----------|--------|-----|
| Active request | ~5 KB | Minimal |
| Streaming buffer | ~32 KB | Minimal |
| Metrics | Fixed ~500 KB | Negligible |

### Sizing Formula

```
Instances = (Target RPS * Avg Request Duration) / Concurrent Requests Per Instance

Example:
  Target: 1000 RPS
  Avg Duration: 2 seconds
  Concurrent per instance: 200

  Instances = (1000 * 2) / 200 = 10 instances
```

## Performance Tuning

### Tokio Runtime

SimLLM uses the multi-threaded Tokio runtime. Cap the worker pool with the
standard Tokio environment variable when pinning instances to specific cores:

```bash
TOKIO_WORKER_THREADS=4 simllm serve --config config.yaml
```

### Scale Out, Not Up

SimLLM is intentionally minimal: it has no upstream connection pool (it never
calls out) and no tunable stream buffer. To raise capacity, add replicas behind
a load balancer rather than tuning per-instance internals.

## Monitoring Scaled Deployments

### Aggregate Metrics

```promql
# Total RPS across all instances
sum(rate(simllm_requests_total[1m]))

# Average TTFT across instances
avg(histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m])))

# Error rate per instance
rate(simllm_errors_total[5m]) by (instance)
```

### Instance Health

```promql
# Active requests per instance
simllm_active_requests by (instance)

# Request distribution
rate(simllm_requests_total[1m]) by (instance)
```

### Capacity Planning

```promql
# In-flight load across the fleet
sum(simllm_active_requests)

# Throughput vs. a target capacity you define (replace TARGET_RPS)
sum(rate(simllm_requests_total[5m])) / TARGET_RPS
```

## Auto-Scaling Strategies

### CPU-Based

```yaml
apiVersion: autoscaling/v2
kind: HorizontalPodAutoscaler
spec:
  metrics:
  - type: Resource
    resource:
      name: cpu
      target:
        type: Utilization
        averageUtilization: 70
```

### Request-Based

```yaml
apiVersion: autoscaling/v2
kind: HorizontalPodAutoscaler
spec:
  metrics:
  - type: Pods
    pods:
      metric:
        name: simllm_active_requests
      target:
        type: AverageValue
        averageValue: "100"
```

### RPS-Based

```yaml
apiVersion: autoscaling/v2
kind: HorizontalPodAutoscaler
spec:
  metrics:
  - type: External
    external:
      metric:
        name: simllm_current_rps
      target:
        type: Value
        value: "1000"
```

## Load Drift Considerations

### Per-Instance RPS

Load drift is calculated per instance:

```
Instance 1: 50 RPS → moderate drift
Instance 2: 50 RPS → moderate drift
Total: 100 RPS

vs.

Single instance: 100 RPS → high drift
```

### Simulating High Load

Drift is configured with a `drift` block keyed on a `signal` (`rps` or
`queue_depth`) and a set of interpolation `points`. When running multiple
instances, lower the per-instance drift points so the fleet reaches its degraded
band at a lower per-instance RPS:

```yaml
profiles:
  - name: gpt-4o
    protocol: openai
    latency:
      ttft_ms:
        dist: lognormal
        p50: 200
        p95: 500
        drift:
          signal: rps
          points:
            # Per-instance thresholds, lowered for a 3-replica fleet
            - { at: 0, add_ms: 0 }
            - { at: 30, add_ms: 300 }
            - { at: 60, add_ms: 1500 }
```

### Aggregate Load Awareness

For consistent drift across instances (advanced):

1. Share RPS metrics via external store
2. Use Prometheus federated queries
3. Implement custom coordination

## Best Practices

1. **Use same seed** for deterministic behavior across instances
2. **Monitor per-instance metrics** to identify hot spots
3. **Start with 2+ replicas** for availability
4. **Set resource limits** to prevent runaway usage
5. **Use readiness probes** for proper load balancing
6. **Plan for surge capacity** with auto-scaling
7. **Test scaling behavior** before production

## Troubleshooting Scaled Deployments

### Uneven Load Distribution

```bash
# Check request distribution
kubectl top pods -l app=simllm
```

### Instance Failures

```bash
# Check pod status
kubectl get pods -l app=simllm -o wide

# Check recent events
kubectl get events --sort-by=.lastTimestamp
```

### Performance Degradation

```promql
# Identify slow instances
topk(3, histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m])) by (instance))
```
