# Deployment

SimLLM is delivered as a single static binary. It runs directly or inside Docker and Kubernetes with minimal runtime dependencies.

## Local run

```bash
./simllm serve --config simllm.yaml
```

## Docker

```bash
docker run --rm -p 8080:8080 -v $(pwd)/simllm.yaml:/etc/simllm.yaml \
  simllm:latest serve --config /etc/simllm.yaml
```

Recommended container properties:

- read-only filesystem
- drop all Linux capabilities
- run as non-root

## Kubernetes

```yaml
apiVersion: apps/v1
kind: Deployment
metadata:
  name: simllm
spec:
  replicas: 2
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
          image: ghcr.io/goodput-dev/simllm:latest
          args: ["serve", "--config", "/etc/simllm.yaml"]
          ports:
            - containerPort: 8080
          volumeMounts:
            - name: simllm-config
              mountPath: /etc/simllm.yaml
              subPath: simllm.yaml
      volumes:
        - name: simllm-config
          configMap:
            name: simllm-config
```

## Scaling

- scale horizontally to match gateway concurrency
- keep profiles deterministic by pinning seed per replica
- pin CPU to avoid jitter in token timing
