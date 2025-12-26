# Deployment

Deploy SimLLM locally, in Docker, or on Kubernetes.

## Overview

SimLLM is distributed as a single static binary, making deployment straightforward across environments.

## Deployment Options

| Option | Best For |
|--------|----------|
| [Local](local.md) | Development and testing |
| [Docker](docker.md) | Container-based deployments |
| [Kubernetes](kubernetes.md) | Production orchestration |
| [Scaling](scaling.md) | Horizontal scaling strategies |

## Quick Deploy

=== "Local"

    ```bash
    ./simllm --config simllm.yaml
    ```

=== "Docker"

    ```bash
    docker run -p 8080:8080 \
      -v $(pwd)/simllm.yaml:/config/simllm.yaml \
      simllm/simllm:latest \
      --config /config/simllm.yaml
    ```

=== "Kubernetes"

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
            ports:
            - containerPort: 8080
    ```

## Resource Requirements

| Deployment | CPU | Memory | Notes |
|------------|-----|--------|-------|
| Development | 1 core | 256MB | Single instance |
| Production | 2+ cores | 512MB | Per replica |
| High Load | 4+ cores | 1GB | For >1000 RPS |

## Ports

| Port | Purpose |
|------|---------|
| 8080 | HTTP API (configurable) |
| 9090 | Prometheus metrics (if enabled) |
