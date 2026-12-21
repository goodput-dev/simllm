# Configuration Schema

Complete YAML configuration reference, derived from the `Config` struct in
`simllm-core` (`crates/simllm-core/src/config/`).

## Schema Overview

```yaml
server:                   # Required
  listen: string          # Bind address, e.g. "0.0.0.0:8080"
  seed: integer           # Optional u64 seed for determinism
  seed_from_request: bool # Optional: same request, same answer
  api_keys: [string]      # Optional: require one of these keys (401 otherwise)
  strict_models: bool     # Optional: unknown models get 404 instead of the first profile
  fixtures: string        # Optional: scripted-responses YAML file
  replay: string          # Optional: JSON Lines recording to replay

profiles:                 # Required: list of provider profiles
  - name: string
    protocol: string      # "openai" or "anthropic" (every endpoint and dialect is served either way)
    model_family: string  # Optional free-form label
    aliases: [string]     # Optional: other model names that pick this profile
    context_window: int   # Optional: longer prompts get the provider's context-length error
    embedding_dimensions: int     # Optional: default embedding size
    caching: CachingConfig        # Optional: prefix cache (cached-token usage)
    rate_limits: RateLimitConfig  # Optional: rate-limit headers, enforced if asked
    reasoning: ReasoningConfig    # Optional: reasoning tokens
    latency: LatencyConfig
    tokens: TokensConfig
    streaming: StreamingConfig    # Optional
    errors: ErrorsConfig          # Optional
    quality: QualityConfig        # Optional
    pricing: PricingConfig        # Optional

bots:                     # Required: list of bot archetypes
  - name: string
    weight: number        # All weights must sum to 1.0
    prompt_set: string    # Required
    turns: Distribution            # Optional
    output_len_tokens: Distribution # Optional
    tool_call_rate: number          # Optional, 0..1
    structured_output_rate: number  # Optional, 0..1
    refusal_bias: number            # Optional multiplier

observability:            # Optional (defaults to none)
  otel: OtelConfig
  prometheus: PrometheusConfig
  genai_traces: GenAiTracesConfig   # OTLP GenAI spans, one per model call

storage:                  # Optional (top-level section)
  path: string            # Default "./simllm_data"
```

## Server

### server.listen

Server bind address (`host:port`).

```yaml
server:
  listen: "0.0.0.0:8080"    # All interfaces
  # listen: "127.0.0.1:8080"  # Localhost only
  # listen: "[::]:8080"       # IPv6
```

| | |
|---|---|
| Type | string |
| Required | Yes |
| CLI override | `--listen` |

### server.seed

Random seed for deterministic behavior. When omitted, a seed is derived from the system
clock at startup.

```yaml
server:
  seed: 42
```

| | |
|---|---|
| Type | integer (u64) |
| Required | No |
| Default | system-time-derived |

### server.seed_from_request, api_keys, strict_models, fixtures, replay

```yaml
server:
  seed_from_request: true    # seed each request from its model and prompt
  api_keys: [test-key]       # Bearer, x-api-key, api-key, x-goog-api-key or ?key=
  strict_models: true        # unknown model -> 404 in the provider's error format
  fixtures: fixtures.yaml    # see the fixtures guide
  replay: session.jsonl      # see the record and replay guide
```

`--fixtures` / `SIMLLM_FIXTURES` and `--replay` / `SIMLLM_REPLAY` override the last two.

!!! note "Storage is a top-level section"
    Storage is configured under the top-level `storage:` key, **not** under `server:`.
    See [storage](#storage) below.

## Profiles

A profile defines how SimLLM behaves when serving a given model. Profiles are matched by
the request's `model` field; if no profile matches, the **first** profile is used as the
default.

### profiles[].name

Profile identifier, matched against the model name in requests.

| | |
|---|---|
| Type | string |
| Required | Yes |

### profiles[].protocol

Wire protocol for this profile.

```yaml
protocol: openai      # /v1/chat/completions
# protocol: anthropic # /v1/messages
```

| | |
|---|---|
| Type | string |
| Required | Yes |

### profiles[].model_family

Optional free-form grouping label (e.g. `chat`). Surfaced in `/artifacts/models`.

| | |
|---|---|
| Type | string |
| Required | No |

### profiles[].latency

Latency configuration. Both `ttft_ms` and `itl_ms` are required and each is a
[distribution](#distributions) that may carry an optional `drift` block.

```yaml
latency:
  ttft_ms:
    dist: lognormal
    p50: 420
    p95: 2400
    drift:                  # optional load-aware adjustment
      signal: rps           # "rps" or "queue_depth"
      points:
        - { at: 0,   add_ms: 0 }
        - { at: 200, add_ms: 1200 }
  itl_ms:
    dist: normal_pos
    mean: 28
    jitter_pct: 35
```

| Field | Description |
|-------|-------------|
| `ttft_ms` | Time-to-first-token distribution (+ optional `drift`) |
| `itl_ms` | Inter-token-latency distribution (+ optional `drift`) |

#### drift

Load-aware adjustment applied on top of a sampled value.

```yaml
drift:
  signal: rps               # "rps" or "queue_depth"
  points:
    - { at: 0,   add_ms: 0 }      # latency drift uses add_ms
    - { at: 200, add_ms: 1200 }
```

| Field | Description |
|-------|-------------|
| `signal` | `rps` or `queue_depth` |
| `points[].at` | Signal value at this interpolation point |
| `points[].add_ms` | Milliseconds added (latency drift) |
| `points[].prob_add` | Probability added (error-probability drift) |

Values are linearly interpolated between points and clamped to the first/last point
outside the configured range. Use `add_ms` for `latency.*` drift and `prob_add` for error
`base_prob` drift.

### profiles[].tokens

Token-count configuration.

```yaml
tokens:
  input_overhead_tokens: 12      # added to estimated input tokens (default 0)
  output_len_tokens:             # required output-length distribution
    dist: negbin
    mean: 260
    dispersion: 0.35
```

| Field | Description |
|-------|-------------|
| `input_overhead_tokens` | u32 added to the input token estimate (default `0`) |
| `output_len_tokens` | Required [distribution](#distributions) for output length |

### profiles[].streaming

Optional streaming behavior.

```yaml
streaming:
  abort_midstream:
    probability: 0.004           # chance of a mid-stream abort
    cutoff_dist:                 # optional: where in the stream to abort (0..1)
      dist: beta
      alpha: 2
      beta: 5
```

| Field | Description |
|-------|-------------|
| `abort_midstream.probability` | Probability of a mid-stream abort |
| `abort_midstream.cutoff_dist` | Optional distribution for abort position |

### profiles[].errors

Optional error injection: HTTP `400`, `401`, `403`, `404`, `429`, `500`, `502`, `503`, `504` and `529`, each with a `base_prob` and optional `drift`, plus a `timeout` mode. Errors are rendered in the dialect of the endpoint that was called.

```yaml
errors:
  http:
    429:
      base_prob: 0.002
      drift:                     # optional, uses prob_add points
        signal: rps
        points:
          - { at: 0,   prob_add: 0 }
          - { at: 200, prob_add: 0.02 }
    500:
      base_prob: 0.001
  timeout:
    base_prob: 0.0005
    when: "ttft_ms > 6000"       # optional free-form condition string
```

| Field | Description |
|-------|-------------|
| `http.429` | Rate-limit error: `base_prob` (+ optional `drift`) |
| `http.500` | Server error: `base_prob` (+ optional `drift`) |
| `http.400` … `http.529` | Any of 400, 401, 403, 404, 502, 503, 504, 529, same shape |
| `timeout.base_prob` | Timeout probability |
| `timeout.when` | Optional condition string |
| `timeout.hang_ms` | Optional: hold a timed-out request this many ms before the 504, so the client's own timeout fires first |

### profiles[].aliases, context_window, caching, rate_limits, reasoning

```yaml
profiles:
  - name: fast
    aliases: [gpt-4o, claude-sonnet-4-5, gemini-2.0-flash]
    context_window: 128000
    embedding_dimensions: 1536
    caching: { enabled: true, min_prefix_tokens: 1024 }
    rate_limits: { requests_per_minute: 500, tokens_per_minute: 200000, enforce: false }
    reasoning: { always: false, tokens: { dist: lognormal, p50: 300, p95: 1200 } }
```

| Field | Notes |
|-------|-------|
| `aliases` | Extra model names for this profile |
| `context_window` | Prompts over it get the provider's context-length error |
| `caching.min_prefix_tokens` | A repeated prompt prefix at least this long is reported as cached (default 1024). Anthropic and Bedrock cache only where the request marks `cache_control` / `cachePoint` |
| `rate_limits` | Values for the rate-limit headers; `enforce: true` returns 429 when exceeded (default limits 10000 rpm, 10M tpm) |
| `reasoning` | Reasoning tokens for requests that ask for reasoning, or always when `always: true` |

### profiles[].quality

Optional quality-degradation configuration.

```yaml
quality:
  refusal:
    base_prob: 0.002
  structured_output_invalid_json:
    base_prob: 0.01
  degrade_modes:
    - name: shortened
      prob: 0.005
    - name: repetitive
      prob: 0.003
```

| Field | Description |
|-------|-------------|
| `refusal.base_prob` | Probability the model refuses |
| `structured_output_invalid_json.base_prob` | Probability of malformed JSON |
| `degrade_modes[]` | List of `{ name, prob }` degradation modes |

### profiles[].pricing

Optional cost-accounting configuration.

```yaml
pricing:
  input_per_1k: 0.01
  output_per_1k: 0.03
```

| Field | Description |
|-------|-------------|
| `input_per_1k` | USD per 1K input tokens |
| `output_per_1k` | USD per 1K output tokens |

## Distributions

Distributions are tagged by the `dist` field. The available variants are:

### lognormal

Specified by percentiles. Used for TTFT.

```yaml
dist: lognormal
p50: 420      # median
p95: 2400     # 95th percentile (must be > p50)
```

### gamma

```yaml
dist: gamma
shape: 2.0
scale: 200.0
```

### normal_pos

Normal distribution clipped to non-negative values. Used for ITL.

```yaml
dist: normal_pos
mean: 28
jitter_pct: 35   # std dev = mean * jitter_pct / 100, range 0..100
```

### negbin

Negative binomial (over-dispersed integer counts). Used for token counts and turn counts.

```yaml
dist: negbin
mean: 260
dispersion: 0.35
```

### beta

Bounded `[0, 1]` distribution. Used for stream-abort cutoff position.

```yaml
dist: beta
alpha: 2.0
beta: 5.0
```

## Bots

Bots are user-defined request archetypes selected by weight on each request.

### bots[].name

| | |
|---|---|
| Type | string |
| Required | Yes |

### bots[].weight

Selection weight. **All bot weights must sum to 1.0** (validated within ±0.01 at startup);
each must be in `0.0`–`1.0`. Weights are not auto-normalized.

| | |
|---|---|
| Type | number |
| Required | Yes |

### bots[].prompt_set

Prompt-set identifier (free-form string, e.g. `helpdesk`, `tool_calls`, `long_context`).

| | |
|---|---|
| Type | string |
| Required | Yes |

### bots[].turns

Optional per-conversation turn-count [distribution](#distributions).

### bots[].output_len_tokens

Optional output-length [distribution](#distributions) overriding the profile default.

### bots[].tool_call_rate

Optional probability (`0.0`–`1.0`) of including tool/function calls.

### bots[].structured_output_rate

Optional probability (`0.0`–`1.0`) of requesting structured (JSON) output.

### bots[].refusal_bias

Optional multiplier applied to the profile's `quality.refusal.base_prob`. Defaults to `1.0`.

## Observability

### observability.otel

```yaml
observability:
  otel:
    enabled: true
    endpoint: http://otel-collector:4318
```

| Field | Type | Notes |
|-------|------|-------|
| `enabled` | boolean | Required when `otel` is present |
| `endpoint` | string | OTLP endpoint (gRPC/tonic exporter) |

### observability.prometheus

```yaml
observability:
  prometheus:
    enabled: true
    listen: 0.0.0.0:9090
```

| Field | Type | Notes |
|-------|------|-------|
| `enabled` | boolean | Required when `prometheus` is present |
| `listen` | string | Listen address for the exporter |

!!! note "Metrics endpoint"
    When Prometheus is enabled, `/metrics` is served on the main HTTP port and, when
    `listen` is set to a different address, on that address too. A bind failure there is
    logged and does not stop the server.

### observability.genai_traces

```yaml
observability:
  genai_traces:
    endpoint: http://localhost:4318   # OTLP/HTTP; /v1/traces is appended
    service_name: simllm
    headers: {}
    flush_interval_ms: 1000
```

One OTLP span per simulated model call with OpenTelemetry GenAI attributes (`gen_ai.*`),
sent as OTLP/HTTP JSON. `--otlp-genai-endpoint` / `SIMLLM_OTLP_GENAI_ENDPOINT` overrides
the endpoint. See [OpenTelemetry](../observability/opentelemetry.md).

## Storage

Top-level section for the persistent store.

```yaml
storage:
  path: ./simllm_data    # default
```

| Field | Type | Default | CLI override |
|-------|------|---------|--------------|
| `path` | string | `./simllm_data` | `--storage` |

## Complete Example

```yaml
server:
  listen: 0.0.0.0:8080
  seed: 42

profiles:
  - name: openai_like_v1
    protocol: openai
    model_family: chat
    latency:
      ttft_ms:
        dist: lognormal
        p50: 420
        p95: 2400
        drift:
          signal: rps
          points:
            - { at: 0,   add_ms: 0 }
            - { at: 200, add_ms: 1200 }
      itl_ms:
        dist: normal_pos
        mean: 28
        jitter_pct: 35
    tokens:
      input_overhead_tokens: 12
      output_len_tokens:
        dist: negbin
        mean: 260
        dispersion: 0.35
    streaming:
      abort_midstream:
        probability: 0.004
    errors:
      http:
        429: { base_prob: 0.002 }
        500: { base_prob: 0.001 }
    quality:
      structured_output_invalid_json: { base_prob: 0.01 }
    pricing:
      input_per_1k: 0.01
      output_per_1k: 0.03

bots:
  - name: helpdesk
    weight: 0.5
    prompt_set: helpdesk
    turns:
      dist: negbin
      mean: 2
      dispersion: 0.5
  - name: tool_user
    weight: 0.5
    prompt_set: tool_calls
    tool_call_rate: 0.6
    structured_output_rate: 0.5

observability:
  otel:
    enabled: false
    endpoint: http://otel-collector:4318
  prometheus:
    enabled: true
    listen: 0.0.0.0:9090

storage:
  path: ./simllm_data
```

## Validation

SimLLM validates configuration at startup and fails to load on error:

- Bot `weight` values must sum to `1.0` (within ±0.01), and each must be in `0.0`–`1.0`.
- `tool_call_rate` and `structured_output_rate` must be in `0.0`–`1.0`.
- Distribution parameters must be valid: `lognormal` requires `p50 > 0` and `p95 > p50`;
  `gamma` requires `shape > 0`, `scale > 0`; `normal_pos` requires `mean >= 0` and
  `jitter_pct` in `0..100`; `negbin` requires `mean > 0`, `dispersion > 0`; `beta` requires
  `alpha > 0`, `beta > 0`.

Invalid configurations cause startup failure with a descriptive error message.
```