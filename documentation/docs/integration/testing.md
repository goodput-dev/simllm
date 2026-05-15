# CI/CD Testing

Integrating SimLLM into your continuous integration pipelines.

## Overview

SimLLM enables reliable LLM integration testing in CI/CD by providing:

- **Deterministic behavior**: Same tests pass consistently
- **No API costs**: No external API calls needed
- **Fast execution**: Simulated latencies, not real ones
- **Failure testing**: Inject errors to test resilience

## GitHub Actions

### Basic Integration

```yaml
# .github/workflows/test.yml
name: LLM Integration Tests

on: [push, pull_request]

jobs:
  test:
    runs-on: ubuntu-latest

    steps:
      - uses: actions/checkout@v4

      - name: Start SimLLM
        run: |
          docker run -d --name simllm \
            -p 8080:8080 \
            -v ${{ github.workspace }}/simllm-config.yaml:/config.yaml \
            simllm/simllm:latest \
            --config /config.yaml --seed 42

      - name: Wait for SimLLM
        run: |
          timeout 30 bash -c 'until curl -s http://localhost:8080/health; do sleep 1; done'

      - name: Run tests
        run: pytest tests/
        env:
          OPENAI_API_BASE: http://localhost:8080/v1
          OPENAI_API_KEY: test-key

      - name: Collect artifacts
        if: always()
        run: |
          curl -s http://localhost:8080/artifacts/summary > test-summary.json
          curl -s http://localhost:8080/metrics > metrics.txt

      - name: Upload artifacts
        if: always()
        uses: actions/upload-artifact@v3
        with:
          name: simllm-results
          path: |
            test-summary.json
            metrics.txt

      - name: Stop SimLLM
        if: always()
        run: docker stop simllm
```

### Matrix Testing

Test with different configurations:

```yaml
jobs:
  test:
    runs-on: ubuntu-latest
    strategy:
      matrix:
        scenario:
          - name: normal
            config: configs/normal.yaml
          - name: high-latency
            config: configs/high-latency.yaml
          - name: error-prone
            config: configs/error-prone.yaml

    steps:
      - uses: actions/checkout@v4

      - name: Start SimLLM (${{ matrix.scenario.name }})
        run: |
          docker run -d --name simllm \
            -p 8080:8080 \
            -v ${{ github.workspace }}/${{ matrix.scenario.config }}:/config.yaml \
            simllm/simllm:latest

      - name: Run tests
        run: pytest tests/ -m ${{ matrix.scenario.name }}
```

### Parallel Jobs

```yaml
jobs:
  unit-tests:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - run: pytest tests/unit/

  integration-tests:
    runs-on: ubuntu-latest
    services:
      simllm:
        image: simllm/simllm:latest
        ports:
          - 8080:8080
    steps:
      - uses: actions/checkout@v4
      - run: pytest tests/integration/
        env:
          OPENAI_API_BASE: http://localhost:8080/v1
```

## GitLab CI

```yaml
# .gitlab-ci.yml
stages:
  - test

variables:
  OPENAI_API_BASE: http://simllm:8080/v1
  OPENAI_API_KEY: test-key

test:
  stage: test
  image: python:3.11
  services:
    - name: simllm/simllm:latest
      alias: simllm
  before_script:
    - pip install -r requirements.txt
    - |
      for i in $(seq 1 30); do
        curl -s http://simllm:8080/health && break
        sleep 1
      done
  script:
    - pytest tests/
  after_script:
    - curl -s http://simllm:8080/artifacts/summary > summary.json
  artifacts:
    paths:
      - summary.json
    when: always
```

## CircleCI

```yaml
# .circleci/config.yml
version: 2.1

jobs:
  test:
    docker:
      - image: python:3.11
      - image: simllm/simllm:latest
        name: simllm

    steps:
      - checkout

      - run:
          name: Wait for SimLLM
          command: |
            for i in $(seq 1 30); do
              curl -s http://simllm:8080/health && exit 0
              sleep 1
            done
            exit 1

      - run:
          name: Install dependencies
          command: pip install -r requirements.txt

      - run:
          name: Run tests
          command: pytest tests/
          environment:
            OPENAI_API_BASE: http://simllm:8080/v1
            OPENAI_API_KEY: test-key

      - store_artifacts:
          path: test-results/
```

## Test Patterns

### Basic Integration Test

```python
# tests/test_chat.py
import pytest
from openai import OpenAI

@pytest.fixture
def client():
    return OpenAI(
        base_url="http://localhost:8080/v1",
        api_key="test"
    )

def test_chat_completion(client):
    response = client.chat.completions.create(
        model="gpt-4o",
        messages=[{"role": "user", "content": "Hello"}]
    )
    assert response.choices[0].message.content
    assert response.usage.total_tokens > 0

def test_streaming(client):
    stream = client.chat.completions.create(
        model="gpt-4o",
        messages=[{"role": "user", "content": "Hello"}],
        stream=True
    )
    chunks = list(stream)
    assert len(chunks) > 0
    assert chunks[-1].choices[0].finish_reason == "stop"
```

### Error Handling Test

```python
# tests/test_errors.py
import pytest
from openai import OpenAI, RateLimitError

@pytest.fixture
def error_client():
    """Client pointing to error-prone profile."""
    return OpenAI(
        base_url="http://localhost:8080/v1",
        api_key="test"
    )

def test_rate_limit_handling(error_client):
    """Verify application handles rate limits correctly."""
    errors = 0
    successes = 0

    for _ in range(100):
        try:
            error_client.chat.completions.create(
                model="rate-limited-model",  # Profile with high error rate
                messages=[{"role": "user", "content": "Hi"}]
            )
            successes += 1
        except RateLimitError:
            errors += 1

    # With 20% error rate, expect 15-25 errors
    assert 10 <= errors <= 35
    assert successes > 50
```

### Timeout Test

```python
# tests/test_timeout.py
import pytest
import time
from openai import OpenAI, APITimeoutError

def test_timeout_handling():
    client = OpenAI(
        base_url="http://localhost:8080/v1",
        api_key="test",
        timeout=2.0  # 2 second timeout
    )

    # slow-model has 5s+ TTFT
    with pytest.raises(APITimeoutError):
        client.chat.completions.create(
            model="slow-model",
            messages=[{"role": "user", "content": "Hello"}]
        )
```

### Determinism Test

```python
# tests/test_determinism.py
def test_deterministic_responses():
    """Same seed produces same responses."""
    client = OpenAI(
        base_url="http://localhost:8080/v1",
        api_key="test"
    )

    responses = []
    for _ in range(3):
        # Restart SimLLM with same seed between runs
        response = client.chat.completions.create(
            model="gpt-4o",
            messages=[{"role": "user", "content": "Hello"}],
            extra_headers={"X-Request-ID": "determinism-test"}
        )
        responses.append(response.choices[0].message.content)

    # All responses should be identical
    assert responses[0] == responses[1] == responses[2]
```

## Test Configuration Files

### Normal Operations

```yaml
# configs/normal.yaml
server:
  listen: 0.0.0.0:8080
  seed: 42

profiles:
  - name: gpt-4o
    latency:
      ttft:
        type: constant
        value_ms: 100
      itl:
        type: constant
        value_ms: 20
    tokens:
      output:
        type: constant
        value: 50
```

### Error Scenarios

```yaml
# configs/error-prone.yaml
server:
  listen: 0.0.0.0:8080
  seed: 42

profiles:
  - name: rate-limited-model
    errors:
      rate_limit:
        rate: 0.20
        retry_after_ms: 1000

  - name: server-error-model
    errors:
      server_error:
        rate: 0.15

  - name: slow-model
    latency:
      ttft:
        type: constant
        value_ms: 5000
```

### High Latency

```yaml
# configs/high-latency.yaml
server:
  listen: 0.0.0.0:8080
  seed: 42

profiles:
  - name: gpt-4o
    latency:
      ttft:
        type: lognormal
        p50_ms: 2000
        p95_ms: 5000
      itl:
        type: lognormal
        p50_ms: 100
        p95_ms: 300
```

## Test Assertions

### Latency Assertions

```python
import time

def test_latency_within_bounds():
    start = time.time()
    response = client.chat.completions.create(
        model="gpt-4o",
        messages=[{"role": "user", "content": "Hi"}]
    )
    duration = time.time() - start

    # Should complete within expected time
    # (based on simllm config)
    assert 0.1 < duration < 2.0
```

### Token Count Assertions

```python
def test_token_counts():
    response = client.chat.completions.create(
        model="gpt-4o",
        messages=[{"role": "user", "content": "Hello"}],
        max_tokens=100
    )

    assert response.usage.completion_tokens <= 100
    assert response.usage.prompt_tokens > 0
```

### Streaming Assertions

```python
def test_streaming_chunks():
    start = time.time()
    first_chunk_time = None

    stream = client.chat.completions.create(
        model="gpt-4o",
        messages=[{"role": "user", "content": "Hello"}],
        stream=True
    )

    chunks = []
    for chunk in stream:
        if first_chunk_time is None and chunk.choices[0].delta.content:
            first_chunk_time = time.time()
        chunks.append(chunk)

    # Verify TTFT
    ttft = first_chunk_time - start
    assert 0.05 < ttft < 0.5

    # Verify chunks received
    assert len(chunks) > 2
```

## Artifacts and Reporting

### Collect Test Summary

```bash
#!/bin/bash
# collect-artifacts.sh

# Get summary
curl -s http://localhost:8080/artifacts/summary > artifacts/summary.json

# Get metrics
curl -s http://localhost:8080/metrics > artifacts/metrics.txt

# Parse key metrics
total=$(jq '.total_requests' artifacts/summary.json)
echo "Total requests: $total"
```

### JUnit Integration

```python
# conftest.py
import pytest
import requests

@pytest.fixture(scope="session", autouse=True)
def collect_simllm_metrics(request):
    yield
    # After all tests
    summary = requests.get("http://localhost:8080/artifacts/summary").json()
    print(f"\nSimLLM Summary:")
    print(f"  Total requests: {summary['total_requests']}")
    print(f"  Active: {summary['active_requests']}")
```

### Custom Test Report

```python
# Generate HTML report with SimLLM metrics
def generate_report():
    summary = requests.get("http://localhost:8080/artifacts/summary").json()
    metrics = requests.get("http://localhost:8080/artifacts/load").json()

    html = f"""
    <html>
    <body>
    <h1>LLM Integration Test Report</h1>
    <h2>SimLLM Summary</h2>
    <ul>
        <li>Total Requests: {summary['total_requests']}</li>
        <li>Current RPS: {metrics['current_rps']}</li>
        <li>Uptime: {summary['uptime_secs']}s</li>
    </ul>
    </body>
    </html>
    """
    with open("report.html", "w") as f:
        f.write(html)
```

## Best Practices

1. **Use fixed seeds** for reproducible tests
2. **Separate test configs** for different scenarios
3. **Collect artifacts** for debugging failures
4. **Use constant distributions** for predictable timing
5. **Test error paths** with dedicated error configs
6. **Validate both success and failure** cases
7. **Keep tests fast** with minimal latency configs
