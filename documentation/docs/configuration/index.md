# Configuration

SimLLM is configured via a YAML file that defines server settings, provider profiles, bot types, and observability options.

## Configuration File Structure

```yaml
server:          # Server settings (listen address, seed)
  listen: 0.0.0.0:8080
  seed: 42

profiles:        # Provider behavior profiles
  - name: gpt-4o
    latency: ...
    tokens: ...
    errors: ...

bots:            # Request archetypes
  - name: helpdesk
    weight: 0.5

observability:   # Metrics and tracing
  prometheus:
    enabled: true

storage:         # Persistence settings
  path: ./simllm_data
```

## Sections

| Section | Description |
|---------|-------------|
| [Server](server.md) | Listen address, seed, storage path |
| [Profiles](profiles.md) | Latency, tokens, errors, quality, pricing |
| [Bot Types](bots.md) | Request archetypes and weights |
| [Observability](observability.md) | OpenTelemetry and Prometheus |
| [Distributions](distributions.md) | Statistical distributions reference |

## Minimal Configuration

```yaml
server:
  listen: 0.0.0.0:8080

profiles:
  - name: default
    protocol: openai
    latency:
      ttft_ms:
        dist: lognormal
        p50: 500
        p95: 2000
      itl_ms:
        dist: normal_pos
        mean: 30
        jitter_pct: 30
    tokens:
      input_overhead_tokens: 10
      output_len_tokens:
        dist: negbin
        mean: 100
        dispersion: 0.5

bots:
  - name: default
    weight: 1.0          # All bot weights must sum to 1.0
    prompt_set: helpdesk # Required
```

## CLI Overrides

A few server settings can be overridden via `serve` CLI flags (`serve` is the default
subcommand, so it may be omitted):

```bash
simllm serve --config simllm.yaml \
       --listen 0.0.0.0:9000 \
       --storage /var/lib/simllm
```

See [CLI Reference](../reference/cli.md) for all options.
