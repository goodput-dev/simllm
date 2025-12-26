# Docker Deployment

Running SimLLM in Docker containers.

## Quick Start

### Pull and Run

```bash
docker run -d \
  --name simllm \
  -p 8080:8080 \
  -v $(pwd)/config.yaml:/config.yaml \
  simllm/simllm:latest \
  --config /config.yaml
```

### Verify

```bash
docker logs simllm
curl http://localhost:8080/health
```

## Docker Images

### Available Tags

| Tag | Description |
|-----|-------------|
| `latest` | Latest stable release |
| `x.y.z` | Specific version |
| `main` | Latest main branch build |

### Image Details

```bash
docker inspect simllm/simllm:latest
```

- Base: `debian:bookworm-slim`
- Size: ~30MB
- User: `simllm` (non-root)
- Exposed ports: 8080

## Configuration

### Volume Mount

```bash
docker run -d \
  -v $(pwd)/config.yaml:/config.yaml \
  simllm/simllm:latest \
  --config /config.yaml
```

### Environment Variables

```bash
docker run -d \
  -e SIMLLM_LISTEN=0.0.0.0:8080 \
  -e SIMLLM_SEED=42 \
  -e RUST_LOG=info \
  simllm/simllm:latest
```

### Config via Docker Secrets

```bash
# Create secret
echo "server: {listen: 0.0.0.0:8080}" | docker secret create simllm-config -

# Use in swarm
docker service create \
  --secret simllm-config \
  simllm/simllm:latest \
  --config /run/secrets/simllm-config
```

## Docker Compose

### Basic Setup

```yaml
# docker-compose.yaml
services:
  simllm:
    image: simllm/simllm:latest
    ports:
      - "8080:8080"
    volumes:
      - ./config.yaml:/config.yaml
    command: ["--config", "/config.yaml"]
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:8080/health"]
      interval: 10s
      timeout: 3s
      retries: 3
      start_period: 5s
```

### With Observability Stack

```yaml
# docker-compose.yaml
services:
  simllm:
    image: simllm/simllm:latest
    ports:
      - "8080:8080"
    volumes:
      - ./config.yaml:/config.yaml
    command: ["--config", "/config.yaml"]
    depends_on:
      - otel-collector
    environment:
      - OTEL_EXPORTER_OTLP_ENDPOINT=http://otel-collector:4318

  otel-collector:
    image: otel/opentelemetry-collector:latest
    ports:
      - "4318:4318"
    volumes:
      - ./otel-config.yaml:/etc/otel/config.yaml
    command: ["--config", "/etc/otel/config.yaml"]

  prometheus:
    image: prom/prometheus:latest
    ports:
      - "9090:9090"
    volumes:
      - ./prometheus.yml:/etc/prometheus/prometheus.yml

  grafana:
    image: grafana/grafana:latest
    ports:
      - "3000:3000"
    depends_on:
      - prometheus
    volumes:
      - grafana-data:/var/lib/grafana

volumes:
  grafana-data:
```

### With Gateway

```yaml
# docker-compose.yaml
services:
  simllm:
    image: simllm/simllm:latest
    ports:
      - "8080:8080"
    volumes:
      - ./simllm-config.yaml:/config.yaml
    command: ["--config", "/config.yaml"]

  litellm:
    image: ghcr.io/berriai/litellm:main-latest
    ports:
      - "4000:4000"
    volumes:
      - ./litellm-config.yaml:/app/config.yaml
    command: ["--config", "/app/config.yaml"]
    depends_on:
      simllm:
        condition: service_healthy
```

## Health Checks

### Docker Health Check

```dockerfile
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
  CMD curl -f http://localhost:8080/health || exit 1
```

### Compose Health Check

```yaml
services:
  simllm:
    image: simllm/simllm:latest
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:8080/health"]
      interval: 10s
      timeout: 3s
      retries: 3
      start_period: 5s
```

### Check Health Status

```bash
docker inspect --format='{{.State.Health.Status}}' simllm
```

## Networking

### Bridge Network (Default)

```yaml
services:
  simllm:
    image: simllm/simllm:latest
    networks:
      - app-network

networks:
  app-network:
    driver: bridge
```

### Host Network

```bash
docker run --network host simllm/simllm:latest
```

### Service Discovery

```yaml
services:
  simllm:
    image: simllm/simllm:latest
    # Other services can access as http://simllm:8080

  app:
    image: your-app:latest
    environment:
      - OPENAI_API_BASE=http://simllm:8080/v1
```

## Resource Limits

### Memory and CPU

```yaml
services:
  simllm:
    image: simllm/simllm:latest
    deploy:
      resources:
        limits:
          cpus: '2'
          memory: 512M
        reservations:
          cpus: '0.5'
          memory: 128M
```

### Docker Run

```bash
docker run -d \
  --memory=512m \
  --cpus=2 \
  simllm/simllm:latest
```

## Logging

### View Logs

```bash
docker logs simllm
docker logs -f simllm  # Follow
docker logs --tail 100 simllm  # Last 100 lines
```

### Log Driver

```yaml
services:
  simllm:
    image: simllm/simllm:latest
    logging:
      driver: json-file
      options:
        max-size: "10m"
        max-file: "3"
```

### Log Level

```yaml
services:
  simllm:
    image: simllm/simllm:latest
    environment:
      - RUST_LOG=simllm=debug
```

## Building Custom Image

### Dockerfile

```dockerfile
FROM simllm/simllm:latest

# Add custom config
COPY config.yaml /config.yaml

# Set default command
CMD ["--config", "/config.yaml"]
```

### Build from Source

```dockerfile
FROM rust:1.75-slim AS builder

WORKDIR /app
COPY . .

RUN cargo build --release

FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y ca-certificates curl && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/simllm /usr/local/bin/

RUN useradd -r -s /bin/false simllm
USER simllm

EXPOSE 8080

ENTRYPOINT ["simllm"]
CMD ["--help"]
```

### Multi-Architecture Build

```bash
docker buildx build \
  --platform linux/amd64,linux/arm64 \
  -t simllm/simllm:latest \
  --push .
```

## Production Considerations

### Security

```yaml
services:
  simllm:
    image: simllm/simllm:latest
    read_only: true
    security_opt:
      - no-new-privileges:true
    cap_drop:
      - ALL
```

### Restart Policy

```yaml
services:
  simllm:
    image: simllm/simllm:latest
    restart: unless-stopped
```

### Graceful Shutdown

```bash
# Send SIGTERM for graceful shutdown
docker stop --time=30 simllm
```

SimLLM handles SIGTERM gracefully, completing in-flight requests.

## Troubleshooting

### Container Won't Start

```bash
# Check logs
docker logs simllm

# Run interactively
docker run -it simllm/simllm:latest --help
```

### Network Issues

```bash
# Check container IP
docker inspect -f '{{range.NetworkSettings.Networks}}{{.IPAddress}}{{end}}' simllm

# Test from another container
docker run --rm curlimages/curl curl http://simllm:8080/health
```

### Port Conflicts

```bash
# Check if port is in use
lsof -i :8080

# Use different port
docker run -p 8081:8080 simllm/simllm:latest
```

### Config Not Loading

```bash
# Verify mount
docker exec simllm cat /config.yaml

# Check permissions
docker exec simllm ls -la /config.yaml
```
