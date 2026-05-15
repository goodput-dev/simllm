# Server Configuration

Configure SimLLM's server settings including listen address, seed, and storage.

## Configuration

```yaml
server:
  listen: 0.0.0.0:8080   # Listen address and port
  seed: 42               # Random seed for determinism
```

## Options

### `listen`

The address and port SimLLM listens on.

| Property | Value |
|----------|-------|
| Type | `string` |
| Default | `0.0.0.0:8080` |
| CLI Override | `--listen` |

**Examples:**

```yaml
# Listen on all interfaces, port 8080
listen: 0.0.0.0:8080

# Listen only on localhost
listen: 127.0.0.1:8080

# Custom port
listen: 0.0.0.0:3000
```

### `seed`

Random seed for deterministic behavior. When set, SimLLM produces reproducible sequences of latencies, errors, and outputs.

| Property | Value |
|----------|-------|
| Type | `u64` (optional) |
| Default | Random (based on system time) |

**Examples:**

```yaml
# Deterministic mode
seed: 42

# Different seed for different test scenarios
seed: 12345
```

!!! tip "CI/CD Usage"
    Use a fixed seed for reproducible CI runs. The same seed produces identical behavior across runs.

!!! warning "Distributed Deployments"
    When running multiple SimLLM instances, use different seeds to avoid identical behavior patterns.

## Storage Configuration

```yaml
storage:
  path: ./simllm_data   # Data directory
```

### `path`

Directory for persistent storage (sessions, metrics cache).

| Property | Value |
|----------|-------|
| Type | `string` |
| Default | `./simllm_data` |
| CLI Override | `--storage` |

**Examples:**

```yaml
# Default path
storage:
  path: ./simllm_data

# Custom path
storage:
  path: /var/lib/simllm

# Temporary (useful for testing)
storage:
  path: /tmp/simllm
```

## CLI Overrides

Server settings can be overridden via CLI flags:

```bash
# Override listen address
simllm --config simllm.yaml --listen 0.0.0.0:9000

# Override storage path
simllm --config simllm.yaml --storage /var/lib/simllm

# Combine overrides
simllm --config simllm.yaml \
       --listen 0.0.0.0:9000 \
       --storage /var/lib/simllm
```

## Complete Example

```yaml
server:
  listen: 0.0.0.0:8080
  seed: 42

storage:
  path: ./simllm_data
```

## Environment Considerations

### Development

```yaml
server:
  listen: 127.0.0.1:8080  # Localhost only
  # No seed - random behavior
```

### CI/CD

```yaml
server:
  listen: 0.0.0.0:8080
  seed: 12345  # Fixed seed for reproducibility

storage:
  path: /tmp/simllm_ci  # Temporary storage
```

### Production

```yaml
server:
  listen: 0.0.0.0:8080
  # No seed - realistic randomness

storage:
  path: /var/lib/simllm  # Persistent storage
```
