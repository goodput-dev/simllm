# Environment Variables

Environment variable reference for SimLLM configuration.

## Configuration Variables

### SIMLLM_CONFIG

Path to configuration file.

```bash
export SIMLLM_CONFIG=/etc/simllm/config.yaml
simllm
```

**CLI equivalent:** `--config`
**Priority:** CLI > Environment > Default

### SIMLLM_LISTEN

Server listen address.

```bash
export SIMLLM_LISTEN=0.0.0.0:8080
simllm
```

**CLI equivalent:** `--listen`
**Default:** `0.0.0.0:8080`

### SIMLLM_SEED

Random seed for deterministic behavior.

```bash
export SIMLLM_SEED=42
simllm
```

**CLI equivalent:** `--seed`
**Default:** Random

### SIMLLM_STORAGE

Storage path for data persistence.

```bash
export SIMLLM_STORAGE=/var/lib/simllm
simllm
```

**CLI equivalent:** `--storage`
**Default:** `./simllm_data`

## Logging Variables

### RUST_LOG

Log level and filtering.

```bash
# Set global log level
export RUST_LOG=info

# Set per-module levels
export RUST_LOG=simllm=debug,tower_http=info

# Enable trace for specific module
export RUST_LOG=simllm::handler=trace
```

**Levels:** `error`, `warn`, `info`, `debug`, `trace`
**Default:** `warn`

#### Examples

```bash
# Production: minimal logging
RUST_LOG=warn simllm --config config.yaml

# Development: verbose logging
RUST_LOG=simllm=debug simllm --config config.yaml

# Debugging: trace everything
RUST_LOG=trace simllm --config config.yaml

# Debug specific module
RUST_LOG=simllm::generator=debug simllm --config config.yaml

# Multiple modules
RUST_LOG=simllm=info,tower_http=debug,hyper=warn simllm --config config.yaml
```

### RUST_BACKTRACE

Enable backtraces on panic.

```bash
export RUST_BACKTRACE=1
simllm --config config.yaml
```

**Values:** `0` (disabled), `1` (enabled), `full` (full backtrace)
**Default:** `0`

## OpenTelemetry Variables

### OTEL_EXPORTER_OTLP_ENDPOINT

OTLP exporter endpoint (overrides config).

```bash
export OTEL_EXPORTER_OTLP_ENDPOINT=http://otel-collector:4318
simllm --config config.yaml
```

**Default:** From config file

### OTEL_SERVICE_NAME

Service name for traces.

```bash
export OTEL_SERVICE_NAME=simllm-production
simllm --config config.yaml
```

**Default:** `simllm`

### OTEL_RESOURCE_ATTRIBUTES

Additional resource attributes.

```bash
export OTEL_RESOURCE_ATTRIBUTES=deployment.environment=production,service.version=1.0.0
simllm --config config.yaml
```

### OTEL_TRACES_SAMPLER

Sampling strategy.

```bash
export OTEL_TRACES_SAMPLER=parentbased_traceidratio
export OTEL_TRACES_SAMPLER_ARG=0.1  # 10% sampling
simllm --config config.yaml
```

**Values:** `always_on`, `always_off`, `traceidratio`, `parentbased_always_on`, `parentbased_always_off`, `parentbased_traceidratio`

## Runtime Variables

### TOKIO_WORKER_THREADS

Number of Tokio runtime worker threads.

```bash
export TOKIO_WORKER_THREADS=4
simllm --config config.yaml
```

**Default:** Number of CPU cores

### MALLOC_ARENA_MAX

Limit glibc memory arenas (reduces memory fragmentation).

```bash
export MALLOC_ARENA_MAX=2
simllm --config config.yaml
```

**Recommendation:** Set to 2-4 in containerized environments

## Docker Environment

### Docker Run

```bash
docker run -d \
  -e SIMLLM_LISTEN=0.0.0.0:8080 \
  -e SIMLLM_SEED=42 \
  -e RUST_LOG=info \
  -e OTEL_EXPORTER_OTLP_ENDPOINT=http://otel-collector:4318 \
  simllm/simllm:latest
```

### Docker Compose

```yaml
services:
  simllm:
    image: simllm/simllm:latest
    environment:
      - SIMLLM_CONFIG=/config/config.yaml
      - SIMLLM_SEED=42
      - RUST_LOG=simllm=info
      - OTEL_EXPORTER_OTLP_ENDPOINT=http://otel-collector:4318
      - OTEL_SERVICE_NAME=simllm
      - TOKIO_WORKER_THREADS=4
```

### Environment File

```bash
# .env
SIMLLM_CONFIG=/config/config.yaml
SIMLLM_SEED=42
RUST_LOG=simllm=info
OTEL_EXPORTER_OTLP_ENDPOINT=http://otel-collector:4318
```

```yaml
services:
  simllm:
    image: simllm/simllm:latest
    env_file:
      - .env
```

## Kubernetes Environment

### ConfigMap

```yaml
apiVersion: v1
kind: ConfigMap
metadata:
  name: simllm-env
data:
  RUST_LOG: "simllm=info"
  OTEL_SERVICE_NAME: "simllm"
  TOKIO_WORKER_THREADS: "4"
```

### Deployment

```yaml
apiVersion: apps/v1
kind: Deployment
spec:
  template:
    spec:
      containers:
      - name: simllm
        image: simllm/simllm:latest
        envFrom:
        - configMapRef:
            name: simllm-env
        env:
        - name: SIMLLM_SEED
          value: "42"
        - name: OTEL_EXPORTER_OTLP_ENDPOINT
          value: "http://otel-collector:4318"
```

### Secret Reference

```yaml
env:
- name: SIMLLM_API_KEY
  valueFrom:
    secretKeyRef:
      name: simllm-secrets
      key: api-key
```

## Priority Order

Environment variables are overridden by CLI options:

1. **CLI options** (highest priority)
2. **Environment variables**
3. **Config file values**
4. **Default values** (lowest priority)

Example:

```bash
# Environment sets seed to 42
export SIMLLM_SEED=42

# CLI overrides to 100
simllm --config config.yaml --seed 100
# Effective seed: 100
```

## Debugging Environment

### Print Resolved Configuration

```bash
# Enable debug logging to see resolved config
RUST_LOG=simllm::config=debug simllm --config config.yaml
```

### Verify Environment

```bash
# Print all SIMLLM_ variables
env | grep SIMLLM_

# Print all relevant variables
env | grep -E '(SIMLLM_|RUST_|OTEL_|TOKIO_)'
```

## Common Patterns

### Development

```bash
export RUST_LOG=simllm=debug
export SIMLLM_SEED=42
simllm --config dev-config.yaml
```

### Production

```bash
export RUST_LOG=warn
export OTEL_EXPORTER_OTLP_ENDPOINT=http://otel-collector:4318
export OTEL_SERVICE_NAME=simllm-prod
export TOKIO_WORKER_THREADS=8
export MALLOC_ARENA_MAX=2
simllm --config /etc/simllm/config.yaml
```

### CI/CD

```bash
export SIMLLM_SEED=$RANDOM
export RUST_LOG=info
simllm --config test-config.yaml &
# Save seed for reproducibility
echo "SEED=$SIMLLM_SEED" >> $GITHUB_OUTPUT
```

### Containerized

```bash
# Dockerfile or docker-compose
ENV RUST_LOG=warn
ENV SIMLLM_LISTEN=0.0.0.0:8080
ENV TOKIO_WORKER_THREADS=4
ENV MALLOC_ARENA_MAX=2
```

## Troubleshooting

### Variable Not Taking Effect

```bash
# Check if set correctly
echo $SIMLLM_SEED

# Check if being overridden by CLI
simllm --help  # Shows default values

# Enable debug to see resolved values
RUST_LOG=simllm::config=debug simllm --config config.yaml
```

### Log Level Not Working

```bash
# Verify RUST_LOG syntax
export RUST_LOG=simllm=debug

# Not this (common mistake)
export LOG_LEVEL=debug  # Wrong variable name
```

### OTel Not Connecting

```bash
# Verify endpoint is reachable
curl http://otel-collector:4318/v1/traces

# Check environment
echo $OTEL_EXPORTER_OTLP_ENDPOINT
```
