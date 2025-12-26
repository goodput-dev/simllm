# Configuration Schema

Complete YAML configuration reference.

## Schema Overview

```yaml
server:
  listen: string           # Server address
  seed: integer           # Random seed (optional)
  storage: string         # Storage path (optional)

profiles:                 # List of provider profiles
  - name: string
    latency: LatencyConfig
    tokens: TokenConfig
    errors: ErrorConfig
    quality: QualityConfig
    pricing: PricingConfig
    streaming: StreamingConfig

bots:                     # List of bot types
  - name: string
    weight: number
    overrides: ProfileOverrides

observability:
  otel: OTelConfig
  prometheus: PrometheusConfig
```

## Server

### server.listen

Server bind address.

```yaml
server:
  listen: "0.0.0.0:8080"    # All interfaces
  listen: "127.0.0.1:8080"  # Localhost only
  listen: "[::]:8080"       # IPv6
```

**Type**: string
**Default**: `0.0.0.0:8080`
**Required**: No

### server.seed

Random seed for deterministic behavior.

```yaml
server:
  seed: 42
```

**Type**: integer (u64)
**Default**: Random
**Required**: No

### server.storage

Path for data persistence.

```yaml
server:
  storage: "./simllm_data"
  storage: "/var/lib/simllm"
```

**Type**: string (path)
**Default**: `./simllm_data`
**Required**: No

## Profiles

### profiles[].name

Profile identifier, matched against model name in requests.

```yaml
profiles:
  - name: gpt-4o
  - name: gpt-4o-mini
```

**Type**: string
**Required**: Yes

### profiles[].latency

Latency timing configuration.

```yaml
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
```

#### latency.ttft

Time to first token distribution.

```yaml
latency:
  ttft:
    # Simple distribution
    type: lognormal
    p50_ms: 200
    p95_ms: 500

    # With load drift
    base:
      type: lognormal
      p50_ms: 200
      p95_ms: 500
    under_load:
      rps_threshold: 100
      type: lognormal
      p50_ms: 800
      p95_ms: 2000
```

#### latency.itl

Inter-token latency distribution.

```yaml
latency:
  itl:
    type: lognormal
    p50_ms: 30
    p95_ms: 80
```

### profiles[].tokens

Token count configuration.

```yaml
profiles:
  - name: gpt-4o
    tokens:
      output:
        type: lognormal
        p50: 100
        p95: 300
      input_multiplier: 1.0
      cutoff:
        type: normal_pos
        mean: 0.95
        std: 0.1
```

#### tokens.output

Output token count distribution.

```yaml
tokens:
  output:
    type: lognormal
    p50: 100
    p95: 300
```

#### tokens.input_multiplier

Multiplier for input token estimation.

```yaml
tokens:
  input_multiplier: 1.2  # Estimate 20% more than message length
```

**Type**: number
**Default**: 1.0

#### tokens.cutoff

Fraction of potential tokens to generate.

```yaml
tokens:
  cutoff:
    type: beta
    alpha: 5.0
    beta: 1.0  # Tends toward 1.0 (full output)
```

### profiles[].errors

Error injection configuration.

```yaml
profiles:
  - name: gpt-4o
    errors:
      rate_limit:
        rate: 0.05
        retry_after_ms: 60000
      server_error:
        rate: 0.01
      timeout:
        rate: 0.02
        delay_ms: 30000
      bad_gateway:
        rate: 0.005
      unavailable:
        rate: 0.01
        retry_after_ms: 30000
```

#### errors.rate_limit

HTTP 429 rate limit errors.

```yaml
errors:
  rate_limit:
    rate: 0.05              # 5% of requests
    retry_after_ms: 60000   # Retry-After header value

    # With load drift
    base_rate: 0.01
    under_load:
      rps_threshold: 50
      rate: 0.20
```

#### errors.server_error

HTTP 500 internal server errors.

```yaml
errors:
  server_error:
    rate: 0.01
```

#### errors.timeout

Request timeout (connection closed).

```yaml
errors:
  timeout:
    rate: 0.02
    delay_ms: 30000  # Delay before closing
```

#### errors.bad_gateway

HTTP 502 bad gateway errors.

```yaml
errors:
  bad_gateway:
    rate: 0.005
```

#### errors.unavailable

HTTP 503 service unavailable errors.

```yaml
errors:
  unavailable:
    rate: 0.01
    retry_after_ms: 30000
```

### profiles[].quality

Quality degradation configuration.

```yaml
profiles:
  - name: gpt-4o
    quality:
      refusal:
        rate: 0.01
      truncation:
        rate: 0.02
        at_fraction:
          type: beta
          alpha: 2.0
          beta: 5.0
      repetition:
        rate: 0.005
        pattern: loop
      empty_response:
        rate: 0.001
```

#### quality.refusal

Model refuses to respond.

```yaml
quality:
  refusal:
    rate: 0.01  # 1% refusal rate
```

#### quality.truncation

Response cut short.

```yaml
quality:
  truncation:
    rate: 0.02
    at_fraction:
      type: beta
      alpha: 2.0
      beta: 5.0  # Truncates early
```

#### quality.repetition

Response contains repetition.

```yaml
quality:
  repetition:
    rate: 0.005
    pattern: loop  # or "stutter"
```

#### quality.empty_response

Empty response returned.

```yaml
quality:
  empty_response:
    rate: 0.001
```

### profiles[].pricing

Cost calculation configuration.

```yaml
profiles:
  - name: gpt-4o
    pricing:
      input_per_1k: 0.01   # $0.01 per 1K input tokens
      output_per_1k: 0.03  # $0.03 per 1K output tokens
```

### profiles[].streaming

Streaming behavior configuration.

```yaml
profiles:
  - name: gpt-4o
    streaming:
      abort_rate: 0.05
      abort_after:
        type: beta
        alpha: 2.0
        beta: 5.0
      tokens_per_chunk:
        type: constant
        value: 1
```

#### streaming.abort_rate

Probability of mid-stream abort.

```yaml
streaming:
  abort_rate: 0.05  # 5% abort rate
```

#### streaming.abort_after

Position in stream where abort occurs (0-1).

```yaml
streaming:
  abort_after:
    type: beta
    alpha: 2.0
    beta: 5.0  # Aborts early
```

#### streaming.tokens_per_chunk

Tokens per SSE chunk.

```yaml
streaming:
  tokens_per_chunk:
    type: constant
    value: 1  # One token per chunk
```

## Distributions

### lognormal

Log-normal distribution specified by percentiles.

```yaml
type: lognormal
p50_ms: 200  # Median
p95_ms: 500  # 95th percentile
```

### gamma

Gamma distribution.

```yaml
type: gamma
shape: 2.0
scale: 100.0
```

### normal_pos

Positive normal distribution (values < 0 resampled).

```yaml
type: normal_pos
mean: 0.95
std: 0.1
```

### negbin

Negative binomial distribution (discrete).

```yaml
type: negbin
r: 5
p: 0.3
```

### beta

Beta distribution (values 0-1).

```yaml
type: beta
alpha: 2.0
beta: 5.0
```

### constant

Fixed value (no randomness).

```yaml
type: constant
value: 100
value_ms: 200  # For time values
```

## Bots

### bots[].name

Bot type identifier.

```yaml
bots:
  - name: helpdesk
  - name: analyst
```

**Type**: string
**Required**: Yes

### bots[].weight

Selection weight for weighted random choice.

```yaml
bots:
  - name: helpdesk
    weight: 0.5   # 50%
  - name: analyst
    weight: 0.3   # 30%
  - name: tool_user
    weight: 0.2   # 20%
```

**Type**: number (0-1)
**Required**: Yes

### bots[].overrides

Profile overrides when this bot is selected.

```yaml
bots:
  - name: verbose_bot
    weight: 0.1
    overrides:
      tokens:
        output:
          type: lognormal
          p50: 500
          p95: 1000
```

## Observability

### observability.otel

OpenTelemetry configuration.

```yaml
observability:
  otel:
    enabled: true
    endpoint: http://otel-collector:4318
```

#### otel.enabled

Enable/disable OpenTelemetry tracing.

**Type**: boolean
**Default**: false

#### otel.endpoint

OTLP HTTP endpoint URL.

**Type**: string
**Required**: When enabled

### observability.prometheus

Prometheus metrics configuration.

```yaml
observability:
  prometheus:
    enabled: true
```

#### prometheus.enabled

Enable/disable Prometheus metrics endpoint.

**Type**: boolean
**Default**: false

## Complete Example

```yaml
server:
  listen: "0.0.0.0:8080"
  seed: 42
  storage: "./simllm_data"

profiles:
  - name: gpt-4o
    latency:
      ttft:
        base:
          type: lognormal
          p50_ms: 200
          p95_ms: 500
        under_load:
          rps_threshold: 100
          type: lognormal
          p50_ms: 800
          p95_ms: 2000
      itl:
        type: lognormal
        p50_ms: 30
        p95_ms: 80

    tokens:
      output:
        type: lognormal
        p50: 100
        p95: 300
      cutoff:
        type: normal_pos
        mean: 0.95
        std: 0.1

    errors:
      rate_limit:
        rate: 0.01
        retry_after_ms: 60000
      server_error:
        rate: 0.001

    quality:
      refusal:
        rate: 0.005

    pricing:
      input_per_1k: 0.01
      output_per_1k: 0.03

    streaming:
      abort_rate: 0.01

  - name: gpt-4o-mini
    latency:
      ttft:
        type: lognormal
        p50_ms: 100
        p95_ms: 200
      itl:
        type: lognormal
        p50_ms: 15
        p95_ms: 40

    tokens:
      output:
        type: lognormal
        p50: 80
        p95: 200

    pricing:
      input_per_1k: 0.0001
      output_per_1k: 0.0002

bots:
  - name: helpdesk
    weight: 0.5
  - name: analyst
    weight: 0.3
  - name: tool_user
    weight: 0.2

observability:
  otel:
    enabled: true
    endpoint: http://otel-collector:4318
  prometheus:
    enabled: true
```

## Validation

SimLLM validates configuration at startup:

- Profile names must be unique
- Bot weights must sum to approximately 1.0
- Distribution parameters must be valid
- Required fields must be present

Invalid configurations will cause startup failure with descriptive error messages.
