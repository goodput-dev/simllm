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

```yaml
# docker-compose.yaml
services:
  simllm-1:
    image: simllm/simllm:latest
    ports:
      - "8081:8080"
    command: ["--config", "/config.yaml", "--seed", "42"]

  simllm-2:
    image: simllm/simllm:latest
    ports:
      - "8082:8080"
    command: ["--config", "/config.yaml", "--seed", "42"]

  simllm-3:
    image: simllm/simllm:latest
    ports:
      - "8083:8080"
    command: ["--config", "/config.yaml", "--seed", "42"]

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
    image: simllm/simllm:latest
    volumes:
      - ./fast-config.yaml:/config.yaml

# Slow model deployment
  simllm-slow:
    image: simllm/simllm:latest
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

```bash
# Increase worker threads
TOKIO_WORKER_THREADS=4 simllm --config config.yaml
```

### Connection Pooling

For upstream connections (if any):

```yaml
server:
  connection_pool_size: 100
```

### Streaming Buffer

```yaml
server:
  stream_buffer_size: 64  # Chunks per request
```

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
# Headroom calculation
1 - (sum(rate(simllm_requests_total[5m])) / sum(simllm_max_requests))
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

To test high-load behavior with multiple instances:

```yaml
# Use lower threshold per instance
profiles:
  - name: gpt-4o
    latency:
      ttft:
        under_load:
          rps_threshold: 30  # Lower for distributed testing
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
