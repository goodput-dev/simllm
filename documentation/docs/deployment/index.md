# Deployment

Deploy SimLLM locally, in Docker, or on Kubernetes.

## Overview

SimLLM ships as a single, dependency-light Rust binary (`simllm`), which makes
deployment straightforward across environments. Because SimLLM is a *synthetic*
upstream — it generates responses locally and never calls an external provider
or telemetry endpoint — it runs fully offline and is safe to drop into CI and
air-gapped test environments.

!!! note "Trustworthy by design"
    Release binaries and container images are **cosign-signed** and ship with a
    CycloneDX SBOM and SLSA build provenance, so you can verify what you deploy
    before it lands in a pipeline. See [Supply-Chain Provenance](https://github.com/goodput-dev/simllm/blob/main/docs/PROVENANCE.md)
    and [`SECURITY.md`](https://github.com/goodput-dev/simllm/blob/main/SECURITY.md).

## Deployment Options

| Option | Best For |
|--------|----------|
| [Local](local.md) | Development and testing |
| [Docker](docker.md) | Container-based deployments and the demo stack |
| [Kubernetes](kubernetes.md) | Orchestrated, production-like environments |
| [Scaling](scaling.md) | Horizontal scaling strategies |

## Quick Deploy

=== "Local"

    ```bash
    # Build from source, then run the server
    cargo build --release
    ./target/release/simllm serve --config simllm.example.yaml
    ```

=== "Docker"

    ```bash
    # Build the image from the provided Dockerfile
    docker build -t simllm:latest -f docker/Dockerfile .

    docker run -p 8080:8080 -p 9090:9090 \
      -v "$(pwd)/simllm.example.yaml:/etc/simllm/config.yaml:ro" \
      simllm:latest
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
            image: ghcr.io/goodput-dev/simllm:latest
            args: ["serve", "--config", "/config/config.yaml"]
            ports:
            - containerPort: 8080
    ```

## Resource Requirements

SimLLM is lightweight and CPU-bound (it only does async I/O and local sampling).

| Deployment | CPU | Memory | Notes |
|------------|-----|--------|-------|
| Development | 1 core | 256MB | Single instance |
| Production-like | 2+ cores | 512MB | Per replica |
| High Load | 4+ cores | 1GB | For high-RPS routing/stress tests |

## Ports

| Port | Purpose |
|------|---------|
| 8080 | HTTP API + `/metrics` (configurable via `server.listen`) |
| 9090 | Prometheus listen address (`observability.prometheus.listen`) |

The default entrypoint runs `simllm serve --config /etc/simllm/config.yaml`.
