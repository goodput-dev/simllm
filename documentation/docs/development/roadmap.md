# Roadmap

Future plans and upcoming features for SimLLM.

## Current Status

SimLLM is in active development. Core functionality is stable and suitable for production testing environments.

### Stable Features

- OpenAI-compatible chat completions API
- SSE streaming with realistic timing
- Multiple profile and bot type support
- Statistical distributions (lognormal, gamma, beta, normal, negbin)
- Load-aware behavior drift
- Deterministic seeding
- Error injection (429, 500, timeouts)
- Quality degradation (refusals, truncation)
- Prometheus metrics
- OpenTelemetry tracing
- Health and readiness endpoints
- Artifacts endpoints for CI/CD

## Planned Features

### Near Term

#### Multi-turn Conversation Simulation

Simulate realistic multi-turn conversations with context-aware responses.

```yaml
conversations:
  memory_length: 10
  context_influence: 0.3
```

#### Function Calling / Tool Use

Simulate OpenAI function calling and tool use patterns.

```yaml
profiles:
  - name: gpt-4o
    tools:
      call_rate: 0.3
      parallel_calls: true
      execution_time:
        type: lognormal
        p50_ms: 500
        p95_ms: 2000
```

#### Structured Output

Simulate JSON mode and structured outputs.

```yaml
profiles:
  - name: gpt-4o
    structured_output:
      json_mode: true
      schema_compliance: 0.99
```

### Medium Term

#### Vision/Multi-modal Support

Simulate vision API endpoints for multi-modal testing.

```yaml
profiles:
  - name: gpt-4o
    vision:
      enabled: true
      processing_time:
        type: lognormal
        p50_ms: 1000
        p95_ms: 3000
```

#### Embedding API

Simulate embedding endpoints.

```yaml
endpoints:
  embeddings:
    enabled: true
    latency:
      type: lognormal
      p50_ms: 50
      p95_ms: 150
    dimension: 1536
```

#### Anthropic API Compatibility

Native Anthropic Claude API format support.

```yaml
protocols:
  - openai
  - anthropic
```

#### Batch API

Simulate batch processing endpoints.

```yaml
endpoints:
  batch:
    enabled: true
    processing_time:
      type: lognormal
      p50_ms: 60000
      p95_ms: 300000
```

### Long Term

#### Chaos Engineering Mode

Advanced failure injection for resilience testing.

```yaml
chaos:
  enabled: true
  scenarios:
    - type: network_partition
      duration_ms: 5000
      probability: 0.01
    - type: latency_spike
      multiplier: 10
      probability: 0.05
```

#### Real Provider Learning

Learn timing patterns from real provider traffic.

```bash
simllm learn --provider openai --duration 1h --output learned-profile.yaml
```

#### Distributed Mode

Coordinated multi-instance operation for distributed testing.

```yaml
cluster:
  enabled: true
  coordinator: http://simllm-coordinator:9000
  instance_id: simllm-1
```

#### Web UI

Visual configuration and monitoring interface.

```bash
simllm serve --ui --port 8081
```

## Version History

### v0.1.0 (Current)

- Initial release
- OpenAI-compatible API
- Core distribution types
- Prometheus metrics
- OpenTelemetry tracing
- Docker support

## Contributing to Roadmap

We welcome input on the roadmap:

1. **Feature Requests**: Open an issue with `[Feature]` prefix
2. **Use Cases**: Share your testing scenarios
3. **Priorities**: Vote on existing feature requests
4. **Implementation**: Contribute PRs for planned features

## Feature Voting

Vote for features by adding a thumbs-up reaction to the corresponding GitHub issue.

| Feature | Issue | Votes |
|---------|-------|-------|
| Function Calling | #12 | Vote |
| Vision Support | #15 | Vote |
| Anthropic API | #18 | Vote |
| Batch API | #21 | Vote |

## Release Schedule

- **Patch releases**: As needed for bug fixes
- **Minor releases**: Monthly with new features
- **Major releases**: Annually with breaking changes

## Deprecation Policy

- Features are deprecated with one minor version notice
- Deprecated features are removed in the next major version
- Critical security fixes may bypass deprecation

## Feedback

Share feedback on the roadmap:

- GitHub Issues: Feature requests and bug reports
- GitHub Discussions: General questions and ideas
- Discord: Real-time community discussion

Your input helps prioritize development efforts!
