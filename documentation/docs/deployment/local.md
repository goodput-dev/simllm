# Local Development

Running SimLLM locally for development and testing.

## Quick Start

### Binary Installation

```bash
# Download latest release
curl -L https://github.com/example/simllm/releases/latest/download/simllm-linux-amd64 -o simllm
chmod +x simllm

# Run with default config
./simllm --config config.yaml
```

### From Source

```bash
# Clone and build
git clone https://github.com/example/simllm.git
cd simllm
cargo build --release

# Run
./target/release/simllm --config config.yaml
```

## Basic Configuration

Create a minimal `config.yaml`:

```yaml
server:
  listen: 127.0.0.1:8080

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
```

## Development Workflow

### Hot Reload

SimLLM doesn't support hot config reload. Restart for config changes:

```bash
# Terminal 1: Run SimLLM
./simllm --config config.yaml

# Terminal 2: Edit config and restart
# Edit config.yaml
pkill simllm && ./simllm --config config.yaml
```

### Watch Mode with cargo-watch

```bash
# Install cargo-watch
cargo install cargo-watch

# Auto-rebuild on source changes
cargo watch -x 'run -- --config config.yaml'
```

### Development Config

Use fast, deterministic settings for development:

```yaml
# dev-config.yaml
server:
  listen: 127.0.0.1:8080
  seed: 42  # Deterministic

profiles:
  - name: gpt-4o
    latency:
      ttft:
        type: constant   # No variance
        value_ms: 50
      itl:
        type: constant
        value_ms: 10
    tokens:
      output:
        type: constant
        value: 50
```

## IDE Integration

### VS Code

```json
// .vscode/launch.json
{
  "version": "0.2.0",
  "configurations": [
    {
      "type": "lldb",
      "request": "launch",
      "name": "Debug SimLLM",
      "cargo": {
        "args": ["build", "--bin=simllm", "--package=simllm"],
        "filter": {
          "name": "simllm",
          "kind": "bin"
        }
      },
      "args": ["--config", "config.yaml"],
      "cwd": "${workspaceFolder}"
    }
  ]
}
```

### Environment Variables

```bash
# .env for local development
RUST_LOG=simllm=debug
SIMLLM_CONFIG=./config.yaml
SIMLLM_LISTEN=127.0.0.1:8080
```

## Testing Locally

### Verify Startup

```bash
# Start SimLLM
./simllm --config config.yaml &

# Check health
curl http://localhost:8080/health
# {"status":"healthy"}

# List models
curl http://localhost:8080/v1/models
```

### Test Chat Completion

```bash
curl -X POST http://localhost:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "gpt-4o",
    "messages": [{"role": "user", "content": "Hello!"}]
  }'
```

### Test Streaming

```bash
curl -N http://localhost:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "gpt-4o",
    "messages": [{"role": "user", "content": "Hello!"}],
    "stream": true
  }'
```

## Multiple Instances

### Different Ports

```bash
# Instance 1
./simllm --config config1.yaml --listen 127.0.0.1:8080 &

# Instance 2
./simllm --config config2.yaml --listen 127.0.0.1:8081 &
```

### Different Profiles

```yaml
# fast-config.yaml
profiles:
  - name: gpt-4o-mini
    latency:
      ttft:
        type: constant
        value_ms: 50

# slow-config.yaml
profiles:
  - name: gpt-4o
    latency:
      ttft:
        type: lognormal
        p50_ms: 500
        p95_ms: 2000
```

## Logs and Debugging

### Log Levels

```bash
# Minimal logging
RUST_LOG=warn ./simllm --config config.yaml

# Debug logging
RUST_LOG=simllm=debug ./simllm --config config.yaml

# Trace logging (verbose)
RUST_LOG=simllm=trace ./simllm --config config.yaml
```

### Log Output

```
2024-01-15T10:30:00.000Z  INFO simllm::server > Starting SimLLM on 127.0.0.1:8080
2024-01-15T10:30:00.001Z  INFO simllm::config > Loaded 2 profiles
2024-01-15T10:30:00.001Z  INFO simllm::config > Loaded 3 bot types
2024-01-15T10:30:00.002Z  INFO simllm::server > Server ready with seed: 42
```

### Request Logging

```bash
# Enable request logging
RUST_LOG=simllm::server::routes=debug ./simllm --config config.yaml
```

## Local Metrics

### Prometheus Endpoint

```bash
curl http://localhost:8080/metrics
```

### Artifacts

```bash
# Summary
curl http://localhost:8080/artifacts/summary | jq

# Current load
curl http://localhost:8080/artifacts/load | jq
```

## Integration with Local Services

### With Local LLM Gateway

```yaml
# docker-compose.yaml for local dev
services:
  simllm:
    build: .
    ports:
      - "8080:8080"
    volumes:
      - ./config.yaml:/config.yaml

  gateway:
    image: your-gateway:dev
    ports:
      - "4000:4000"
    environment:
      - UPSTREAM_URL=http://simllm:8080
```

### With Local Application

```python
# app.py
from openai import OpenAI

client = OpenAI(
    base_url="http://localhost:8080/v1",
    api_key="dev-key"
)

response = client.chat.completions.create(
    model="gpt-4o",
    messages=[{"role": "user", "content": "Hello"}]
)
```

## Troubleshooting

### Port Already in Use

```bash
# Find process using port
lsof -i :8080

# Kill and restart
pkill simllm
./simllm --config config.yaml
```

### Config Errors

```bash
# Validate config syntax
cat config.yaml | yq .

# Check for typos
./simllm --config config.yaml 2>&1 | head -20
```

### Permission Issues

```bash
# Make binary executable
chmod +x simllm

# Check file permissions
ls -la config.yaml
```

## Development Tips

1. **Use `--seed`** for reproducible debugging
2. **Enable debug logs** for request tracing
3. **Use constant distributions** for predictable behavior
4. **Keep configs in version control**
5. **Test with curl before integrating**
