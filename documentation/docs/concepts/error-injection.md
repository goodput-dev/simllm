# Error Injection

Simulating failure modes and quality degradation.

## Overview

Real LLM providers experience various failure modes: rate limiting, server errors, timeouts, and quality degradation. SimLLM can inject these errors to test your application's resilience.

## Error Types

### Rate Limits (429)

Simulates provider rate limiting:

```yaml
profiles:
  - name: gpt-4o
    errors:
      rate_limit:
        rate: 0.05          # 5% of requests
        retry_after_ms: 60000  # Suggested retry time
```

Response:

```json
{
  "error": {
    "message": "Rate limit exceeded",
    "type": "rate_limit_error",
    "code": "rate_limit_exceeded"
  }
}
```

Headers:

```
HTTP/1.1 429 Too Many Requests
Retry-After: 60
```

### Server Errors (500)

Simulates internal server errors:

```yaml
profiles:
  - name: gpt-4o
    errors:
      server_error:
        rate: 0.01          # 1% of requests
```

Response:

```json
{
  "error": {
    "message": "Internal server error",
    "type": "server_error",
    "code": "internal_error"
  }
}
```

### Timeouts

Simulates request timeouts:

```yaml
profiles:
  - name: gpt-4o
    errors:
      timeout:
        rate: 0.02          # 2% of requests
        delay_ms: 30000     # Delay before timeout
```

Behavior: Server waits `delay_ms` then closes connection without response.

### Bad Gateway (502)

Simulates upstream failures:

```yaml
profiles:
  - name: gpt-4o
    errors:
      bad_gateway:
        rate: 0.005         # 0.5% of requests
```

### Service Unavailable (503)

Simulates capacity issues:

```yaml
profiles:
  - name: gpt-4o
    errors:
      unavailable:
        rate: 0.01
        retry_after_ms: 30000
```

## Conditional Errors

Trigger errors based on conditions:

### Load-Based Errors

```yaml
profiles:
  - name: gpt-4o
    errors:
      rate_limit:
        base_rate: 0.01     # 1% normally
        under_load:
          rps_threshold: 50
          rate: 0.20        # 20% at high load
```

### Time-Based Errors

```yaml
profiles:
  - name: gpt-4o
    errors:
      server_error:
        when:
          time_range:
            start: "09:00"
            end: "10:00"    # Peak hours
        rate: 0.05
```

### Request-Based Errors

```yaml
profiles:
  - name: gpt-4o
    errors:
      timeout:
        when:
          token_count_gt: 1000  # Long requests
        rate: 0.10
```

## Quality Degradation

Beyond hard errors, simulate quality issues:

### Refusals

Model refuses to respond:

```yaml
profiles:
  - name: gpt-4o
    quality:
      refusal:
        rate: 0.01          # 1% refusal rate
```

Response:

```json
{
  "choices": [{
    "message": {
      "role": "assistant",
      "content": "I'm unable to help with that request."
    },
    "finish_reason": "content_filter"
  }]
}
```

### Truncation

Response cut short:

```yaml
profiles:
  - name: gpt-4o
    quality:
      truncation:
        rate: 0.02
        at_fraction:
          type: beta
          alpha: 2.0
          beta: 5.0         # Truncate early
```

Response ends mid-sentence with `finish_reason: "length"`.

### Repetition

Model repeats content:

```yaml
profiles:
  - name: gpt-4o
    quality:
      repetition:
        rate: 0.01
        pattern: "loop"     # Repeating phrases
```

### Empty Response

Returns no content:

```yaml
profiles:
  - name: gpt-4o
    quality:
      empty_response:
        rate: 0.005
```

## Error Distribution

### Uniform Errors

Same rate for all requests:

```yaml
errors:
  rate_limit:
    rate: 0.05
```

### Burst Errors

Errors come in clusters:

```yaml
errors:
  rate_limit:
    mode: burst
    burst_size: 10
    burst_frequency: 0.01   # 1% chance of burst
```

When triggered, next 10 requests get rate limited.

### Sequential Errors

Errors after N successful requests:

```yaml
errors:
  rate_limit:
    mode: sequential
    success_before_error: 100  # Error every 100th request
```

## Multiple Error Types

Configure multiple error types together:

```yaml
profiles:
  - name: gpt-4o
    errors:
      rate_limit:
        rate: 0.05
      server_error:
        rate: 0.01
      timeout:
        rate: 0.02
```

Error selection priority:
1. First matching error type is used
2. Only one error per request

## Error Response Formats

### OpenAI Format

```json
{
  "error": {
    "message": "Rate limit exceeded",
    "type": "rate_limit_error",
    "code": "rate_limit_exceeded",
    "param": null
  }
}
```

### Anthropic Format

```json
{
  "type": "error",
  "error": {
    "type": "rate_limit_error",
    "message": "Rate limit exceeded"
  }
}
```

## Monitoring Errors

### Metrics

```promql
# Error rate by type
rate(simllm_errors_total[5m])

# Error rate by HTTP code
sum by (code) (rate(simllm_errors_total[5m]))

# Rate limit percentage
rate(simllm_errors_total{code="429"}[5m]) / rate(simllm_requests_total[5m])
```

### Tracing

Error spans include:

| Attribute | Description |
|-----------|-------------|
| `error` | `true` for error responses |
| `error.type` | Error category |
| `http.status_code` | HTTP status |
| `error.message` | Error message |

### Artifacts

```bash
curl http://localhost:8080/artifacts/summary
```

```json
{
  "total_requests": 10000,
  "errors": {
    "429": 523,
    "500": 98,
    "502": 45
  }
}
```

## Testing Patterns

### Retry Logic Testing

```yaml
# High error rate to test retries
profiles:
  - name: flaky
    errors:
      server_error:
        rate: 0.50          # 50% failure
```

Test that your client retries appropriately.

### Circuit Breaker Testing

```yaml
profiles:
  - name: degraded
    errors:
      server_error:
        mode: burst
        burst_size: 20
        burst_frequency: 0.1
```

Test that circuit breaker trips after burst.

### Fallback Testing

```yaml
profiles:
  - name: primary
    errors:
      unavailable:
        rate: 1.0           # Always fail

  - name: fallback
    errors: {}              # Never fail
```

Test that fallback model is used.

### Timeout Handling

```yaml
profiles:
  - name: slow
    latency:
      ttft:
        type: lognormal
        p50_ms: 5000
        p95_ms: 30000
    errors:
      timeout:
        rate: 0.1
        delay_ms: 60000
```

Test client timeout configuration.

## Configuration Examples

### Production-Like Errors

```yaml
profiles:
  - name: gpt-4o-production
    errors:
      rate_limit:
        base_rate: 0.001
        under_load:
          rps_threshold: 100
          rate: 0.05
      server_error:
        rate: 0.0001
      timeout:
        rate: 0.001
    quality:
      refusal:
        rate: 0.005
```

### Stress Testing

```yaml
profiles:
  - name: chaos
    errors:
      rate_limit:
        rate: 0.20
      server_error:
        rate: 0.10
      timeout:
        rate: 0.10
      bad_gateway:
        rate: 0.05
    quality:
      truncation:
        rate: 0.05
      repetition:
        rate: 0.02
```

### Specific Scenario Testing

```yaml
# Test 429 handling only
profiles:
  - name: rate-limit-test
    errors:
      rate_limit:
        rate: 0.25
        retry_after_ms: 1000

# Test timeout handling only
profiles:
  - name: timeout-test
    errors:
      timeout:
        rate: 0.50
        delay_ms: 10000
```

## Best Practices

### 1. Start with Low Rates

```yaml
# Good: Start conservative
errors:
  rate_limit:
    rate: 0.01

# Bad: Too aggressive initially
errors:
  rate_limit:
    rate: 0.50
```

### 2. Match Production Rates

Use observed production error rates:

```yaml
# Based on production metrics
errors:
  rate_limit:
    rate: 0.002   # 0.2% observed
  server_error:
    rate: 0.0005  # 0.05% observed
```

### 3. Test Combinations

Real failures often cascade:

```yaml
errors:
  rate_limit:
    rate: 0.05
  timeout:
    rate: 0.02
quality:
  truncation:
    rate: 0.01
```

### 4. Document Test Scenarios

```yaml
# Scenario: Gateway overload
# Expected: Client should use exponential backoff
profiles:
  - name: overload-scenario
    errors:
      rate_limit:
        rate: 0.30
        retry_after_ms: 5000
```

### 5. Verify Error Handling

```python
def test_rate_limit_retry():
    """Verify retry logic on 429 errors."""
    # Configure high rate limit rate
    # Verify client retries with backoff
    # Verify eventual success
```

## Limitations

1. **Error ordering**: Cannot guarantee specific error sequences
2. **State**: Errors are stateless (no "quota" tracking)
3. **Correlation**: Errors are per-request, not per-client
4. **Timing**: Timeout delays are simulated, not real TCP timeouts
