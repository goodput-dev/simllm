# Docker Deployment

Running SimLLM in Docker containers.

SimLLM ships a multi-stage [`docker/Dockerfile`](https://github.com/goodput-dev/simllm/blob/main/docker/Dockerfile)
that builds a single `simllm` binary into a minimal `debian:bookworm-slim`
runtime image running as a non-root user. The image carries no provider
credentials and makes no outbound calls — SimLLM generates responses locally,
so containers run fully offline.

!!! note "Signed images, verifiable supply chain"
    Released artifacts (binaries and images) are **cosign-signed** and published
    with a CycloneDX SBOM and SLSA build provenance. Verify before pulling into
    CI — see [Supply-Chain Provenance](https://github.com/goodput-dev/simllm/blob/main/docs/PROVENANCE.md).
    When you build locally from the `Dockerfile`, the resulting image inherits
    the same dependency-light, no-phone-home posture.

## Build the Image

```bash
# From the repository root
docker build -t simllm:latest -f docker/Dockerfile .
```

Image details (from `docker/Dockerfile`):

- Builder: `rust:1.75-slim`
- Runtime: `debian:bookworm-slim`
- User: `simllm` (non-root)
- Config path: `/etc/simllm/config.yaml`
- Data path: `/var/lib/simllm`
- Exposed ports: `8080` (API + metrics), `9090` (Prometheus listen)
- Entrypoint: `simllm`, default command `serve --config /etc/simllm/config.yaml`
- Built-in `HEALTHCHECK` against `/health`

## Run

```bash
docker run -d \
  --name simllm \
  -p 8080:8080 \
  -p 9090:9090 \
  -v "$(pwd)/simllm.example.yaml:/etc/simllm/config.yaml:ro" \
  simllm:latest
```

### Verify

```bash
docker logs simllm
curl http://localhost:8080/health
curl http://localhost:8080/v1/models
```

## Configuration

### Volume Mount

The default command loads `/etc/simllm/config.yaml`. Mount your config there:

```bash
docker run -d \
  -v "$(pwd)/simllm.yaml:/etc/simllm/config.yaml:ro" \
  simllm:latest
```

To use a different path, override the command:

```bash
docker run -d \
  -v "$(pwd)/configs:/configs:ro" \
  simllm:latest serve --config /configs/my-config.yaml
```

### Logging Verbosity

```bash
docker run -d \
  -e RUST_LOG=simllm=info \
  -v "$(pwd)/simllm.yaml:/etc/simllm/config.yaml:ro" \
  simllm:latest
```

The seed for deterministic runs is set in the config file (`server.seed`),
not via an environment variable.

## Docker Compose

SimLLM ships ready-to-use compose templates under
[`docker/templates/`](https://github.com/goodput-dev/simllm/tree/main/docker/templates).
They are layered: a base file defines the SimLLM service, and gateway overlays
add a gateway in front of it.

| Template | Purpose |
|----------|---------|
| `compose-base.yaml` | SimLLM service alone (build + health check + bench network) |
| `compose-litellm.yaml` | LiteLLM gateway overlay (`ghcr.io/berriai/litellm:main-latest`) |
| `compose-portkey.yaml` | Portkey gateway overlay (`portkeyai/gateway:latest`) |

### SimLLM Only

`compose-base.yaml` builds the image from `docker/Dockerfile` and requires a
config file via the `SIMLLM_CONFIG` variable:

```bash
SIMLLM_CONFIG=$(pwd)/simllm.example.yaml \
  docker compose -f docker/templates/compose-base.yaml up
```

It publishes `${SIMLLM_PORT:-8080}` and `${SIMLLM_METRICS_PORT:-9090}` and waits
on a `/health` health check before reporting healthy.

### SimLLM + LiteLLM Gateway

Layer the LiteLLM overlay on top of the base. The overlay starts only after the
SimLLM service reports healthy (`depends_on: condition: service_healthy`):

```bash
SIMLLM_CONFIG=$(pwd)/simllm.example.yaml \
LITELLM_CONFIG=$(pwd)/docker/configs/litellm_config.yaml \
  docker compose \
    -f docker/templates/compose-base.yaml \
    -f docker/templates/compose-litellm.yaml \
    up
```

The bundled [`docker/configs/litellm_config.yaml`](https://github.com/goodput-dev/simllm/blob/main/docker/configs/litellm_config.yaml)
routes every model (`gpt-4`, `gpt-4o-mini`, `claude-3-sonnet`, `error-prone`,
`high-load`, …) at `http://simllm:8080/v1` with a fake key — see
[Gateway Integration](../integration/gateways.md).

### SimLLM + Portkey Gateway

```bash
SIMLLM_CONFIG=$(pwd)/simllm.example.yaml \
  docker compose \
    -f docker/templates/compose-base.yaml \
    -f docker/templates/compose-portkey.yaml \
    up
```

### With an Observability Stack

You can extend the base with Prometheus/Grafana. SimLLM exposes Prometheus
metrics at `/metrics` on the API port:

```yaml
# compose-observability.yaml (layer on top of compose-base.yaml)
services:
  prometheus:
    image: prom/prometheus:latest
    ports:
      - "9091:9090"
    volumes:
      - ./prometheus.yml:/etc/prometheus/prometheus.yml
    networks:
      - bench-net

  grafana:
    image: grafana/grafana:latest
    ports:
      - "3000:3000"
    depends_on:
      - prometheus
    networks:
      - bench-net
```

A matching scrape config:

```yaml
# prometheus.yml
scrape_configs:
  - job_name: 'simllm'
    metrics_path: /metrics
    static_configs:
      - targets: ['simllm:8080']
```

## Health Checks

The image defines a `HEALTHCHECK` against `/health`. The compose templates set
their own interval/retry policy:

```yaml
healthcheck:
  test: ["CMD", "curl", "-f", "http://localhost:8080/health"]
  interval: 5s
  timeout: 3s
  retries: 10
  start_period: 10s
```

Check status:

```bash
docker inspect --format='{{.State.Health.Status}}' simllm
```

## Networking

### Bridge Network

The templates attach services to a shared `bench-net` bridge network so the
gateway can reach SimLLM by service name (`http://simllm:8080`).

```yaml
services:
  simllm:
    image: ghcr.io/goodput-dev/simllm:latest
    networks:
      - bench-net

networks:
  bench-net:
    driver: bridge
```

### Service Discovery

Point any OpenAI-compatible client or gateway at the SimLLM service name:

```yaml
services:
  app:
    image: your-app:latest
    environment:
      - OPENAI_BASE_URL=http://simllm:8080/v1
```

## Resource Limits

```yaml
services:
  simllm:
    image: ghcr.io/goodput-dev/simllm:latest
    deploy:
      resources:
        limits:
          cpus: '2'
          memory: 512M
        reservations:
          cpus: '0.5'
          memory: 128M
```

## Logging

```bash
docker logs simllm
docker logs -f simllm          # Follow
docker logs --tail 100 simllm  # Last 100 lines
```

```yaml
services:
  simllm:
    image: ghcr.io/goodput-dev/simllm:latest
    logging:
      driver: json-file
      options:
        max-size: "10m"
        max-file: "3"
    environment:
      - RUST_LOG=simllm=debug
```

## Production-Style Hardening

Because SimLLM holds no secrets and never calls out, it locks down cleanly:

```yaml
services:
  simllm:
    image: ghcr.io/goodput-dev/simllm:latest
    read_only: true
    security_opt:
      - no-new-privileges:true
    cap_drop:
      - ALL
    restart: unless-stopped
```

## Troubleshooting

### Container Won't Start

```bash
docker logs simllm
docker run -it simllm:latest --help
```

### Config Not Loading

```bash
docker exec simllm cat /etc/simllm/config.yaml
```

### Port Conflicts

```bash
lsof -i :8080
docker run -p 8081:8080 simllm:latest
```

### Network Issues

```bash
docker run --rm --network simllm-bench-network curlimages/curl \
  curl http://simllm:8080/health
```
