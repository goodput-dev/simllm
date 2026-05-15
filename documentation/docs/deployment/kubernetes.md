# Kubernetes Deployment

Running SimLLM on Kubernetes.

## Quick Start

### Basic Deployment

```yaml
# simllm-deployment.yaml
apiVersion: apps/v1
kind: Deployment
metadata:
  name: simllm
  labels:
    app: simllm
spec:
  replicas: 1
  selector:
    matchLabels:
      app: simllm
  template:
    metadata:
      labels:
        app: simllm
    spec:
      containers:
      - name: simllm
        image: simllm/simllm:latest
        args: ["--config", "/config/config.yaml"]
        ports:
        - containerPort: 8080
          name: http
        volumeMounts:
        - name: config
          mountPath: /config
        livenessProbe:
          httpGet:
            path: /health
            port: 8080
          initialDelaySeconds: 5
          periodSeconds: 10
        readinessProbe:
          httpGet:
            path: /ready
            port: 8080
          initialDelaySeconds: 3
          periodSeconds: 5
      volumes:
      - name: config
        configMap:
          name: simllm-config
---
apiVersion: v1
kind: Service
metadata:
  name: simllm
spec:
  selector:
    app: simllm
  ports:
  - port: 8080
    targetPort: 8080
    name: http
---
apiVersion: v1
kind: ConfigMap
metadata:
  name: simllm-config
data:
  config.yaml: |
    server:
      listen: 0.0.0.0:8080
    profiles:
      - name: gpt-4o
        latency:
          ttft:
            type: lognormal
            p50_ms: 200
            p95_ms: 500
```

### Deploy

```bash
kubectl apply -f simllm-deployment.yaml
kubectl get pods -l app=simllm
kubectl logs -l app=simllm
```

## Configuration

### ConfigMap

```yaml
apiVersion: v1
kind: ConfigMap
metadata:
  name: simllm-config
data:
  config.yaml: |
    server:
      listen: 0.0.0.0:8080
      seed: 42

    profiles:
      - name: gpt-4o
        latency:
          ttft:
            type: lognormal
            p50_ms: 200
            p95_ms: 500
          itl:
            type: lognormal
            p50_ms: 30
            p95_ms: 80
        tokens:
          output:
            type: lognormal
            p50: 100
            p95: 300

    bots:
      - name: helpdesk
        weight: 0.5
      - name: analyst
        weight: 0.3
      - name: tool_user
        weight: 0.2

    observability:
      prometheus:
        enabled: true
```

### Secret for Sensitive Data

```yaml
apiVersion: v1
kind: Secret
metadata:
  name: simllm-secrets
type: Opaque
stringData:
  api-key: "your-api-key"  # If needed for upstream
```

## Scaling

### Horizontal Pod Autoscaler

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
  maxReplicas: 10
  metrics:
  - type: Resource
    resource:
      name: cpu
      target:
        type: Utilization
        averageUtilization: 70
  - type: Pods
    pods:
      metric:
        name: simllm_active_requests
      target:
        type: AverageValue
        averageValue: "100"
```

### Multiple Replicas with Same Seed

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
        image: simllm/simllm:latest
        args:
        - "--config"
        - "/config/config.yaml"
        - "--seed"
        - "42"  # Same seed for all replicas
```

## Health Probes

### Complete Probe Configuration

```yaml
containers:
- name: simllm
  image: simllm/simllm:latest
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
  startupProbe:
    httpGet:
      path: /health
      port: 8080
    initialDelaySeconds: 0
    periodSeconds: 2
    failureThreshold: 30
```

## Resource Management

### Resource Requests and Limits

```yaml
containers:
- name: simllm
  image: simllm/simllm:latest
  resources:
    requests:
      cpu: "100m"
      memory: "128Mi"
    limits:
      cpu: "1000m"
      memory: "512Mi"
```

### Pod Disruption Budget

```yaml
apiVersion: policy/v1
kind: PodDisruptionBudget
metadata:
  name: simllm-pdb
spec:
  minAvailable: 1
  selector:
    matchLabels:
      app: simllm
```

## Observability

### ServiceMonitor for Prometheus

```yaml
apiVersion: monitoring.coreos.com/v1
kind: ServiceMonitor
metadata:
  name: simllm
  labels:
    app: simllm
spec:
  selector:
    matchLabels:
      app: simllm
  endpoints:
  - port: http
    path: /metrics
    interval: 15s
```

### PodMonitor

```yaml
apiVersion: monitoring.coreos.com/v1
kind: PodMonitor
metadata:
  name: simllm
spec:
  selector:
    matchLabels:
      app: simllm
  podMetricsEndpoints:
  - port: http
    path: /metrics
```

### OpenTelemetry Collector Sidecar

```yaml
containers:
- name: simllm
  image: simllm/simllm:latest
  env:
  - name: OTEL_EXPORTER_OTLP_ENDPOINT
    value: "http://localhost:4318"

- name: otel-collector
  image: otel/opentelemetry-collector:latest
  args: ["--config=/etc/otel/config.yaml"]
  volumeMounts:
  - name: otel-config
    mountPath: /etc/otel
```

## Ingress

### NGINX Ingress

```yaml
apiVersion: networking.k8s.io/v1
kind: Ingress
metadata:
  name: simllm
  annotations:
    nginx.ingress.kubernetes.io/proxy-body-size: "10m"
    nginx.ingress.kubernetes.io/proxy-read-timeout: "300"
spec:
  ingressClassName: nginx
  rules:
  - host: simllm.example.com
    http:
      paths:
      - path: /
        pathType: Prefix
        backend:
          service:
            name: simllm
            port:
              number: 8080
```

### With TLS

```yaml
apiVersion: networking.k8s.io/v1
kind: Ingress
metadata:
  name: simllm
  annotations:
    cert-manager.io/cluster-issuer: letsencrypt-prod
spec:
  tls:
  - hosts:
    - simllm.example.com
    secretName: simllm-tls
  rules:
  - host: simllm.example.com
    http:
      paths:
      - path: /
        pathType: Prefix
        backend:
          service:
            name: simllm
            port:
              number: 8080
```

## Helm Chart

### Basic values.yaml

```yaml
# values.yaml
replicaCount: 2

image:
  repository: simllm/simllm
  tag: latest
  pullPolicy: IfNotPresent

service:
  type: ClusterIP
  port: 8080

config:
  server:
    listen: "0.0.0.0:8080"
    seed: 42
  profiles:
    - name: gpt-4o
      latency:
        ttft:
          type: lognormal
          p50_ms: 200
          p95_ms: 500

resources:
  requests:
    cpu: 100m
    memory: 128Mi
  limits:
    cpu: 1000m
    memory: 512Mi

autoscaling:
  enabled: true
  minReplicas: 2
  maxReplicas: 10
  targetCPUUtilization: 70

prometheus:
  enabled: true
  serviceMonitor:
    enabled: true
```

### Install with Helm

```bash
helm install simllm ./charts/simllm -f values.yaml
helm upgrade simllm ./charts/simllm -f values.yaml
```

## Network Policies

### Restrict Ingress

```yaml
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: simllm-policy
spec:
  podSelector:
    matchLabels:
      app: simllm
  policyTypes:
  - Ingress
  ingress:
  - from:
    - podSelector:
        matchLabels:
          app: gateway
    ports:
    - port: 8080
```

## Testing in Kubernetes

### Port Forward

```bash
kubectl port-forward svc/simllm 8080:8080
curl http://localhost:8080/health
```

### Exec into Pod

```bash
kubectl exec -it deployment/simllm -- /bin/sh
curl http://localhost:8080/health
```

### Test from Another Pod

```bash
kubectl run curl --image=curlimages/curl --rm -it -- \
  curl http://simllm:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{"model":"gpt-4o","messages":[{"role":"user","content":"Hi"}]}'
```

## Troubleshooting

### Pod Not Starting

```bash
kubectl describe pod -l app=simllm
kubectl logs -l app=simllm --previous
```

### Config Not Loading

```bash
kubectl exec -it deployment/simllm -- cat /config/config.yaml
```

### Network Issues

```bash
kubectl run debug --image=nicolaka/netshoot --rm -it -- \
  curl http://simllm:8080/health
```

### Metrics Not Scraped

```bash
kubectl port-forward svc/simllm 8080:8080
curl http://localhost:8080/metrics
```
