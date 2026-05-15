# Integration

Integrate SimLLM with your existing LLM infrastructure and testing tools.

## Overview

SimLLM is designed to slot into existing LLM infrastructure with minimal changes:

1. **Gateway Integration** - Replace the real provider URL with SimLLM
2. **Load Testing** - Use your existing load testing tools
3. **CI/CD** - Run deterministic tests in your pipeline

## Integration Points

```
┌─────────────────┐
│  Your App/Test  │
└────────┬────────┘
         │
         ▼
┌─────────────────┐
│    Gateway      │  ← LiteLLM, Portkey, custom
│   (optional)    │
└────────┬────────┘
         │
         ▼
┌─────────────────┐
│     SimLLM      │  ← base_url substitution
└─────────────────┘
```

## Sections

| Section | Description |
|---------|-------------|
| [Gateway Setup](gateways.md) | LiteLLM, Portkey, custom gateways |
| [CI/CD Testing](testing.md) | GitHub Actions, GitLab CI integration |
| [Load Testing](load-testing.md) | k6, Locust, JMeter examples |

## Quick Integration

### Direct (No Gateway)

```bash
export OPENAI_BASE_URL=http://localhost:8080
export OPENAI_API_KEY=sk-simllm

# Your existing code works unchanged
python your_app.py
```

### With LiteLLM

```bash
export OPENAI_API_BASE=http://localhost:8080
litellm --config config.yaml
```

### With k6

```javascript
import http from 'k6/http';

export default function() {
  http.post('http://localhost:8080/v1/chat/completions', JSON.stringify({
    model: 'gpt-4o',
    messages: [{role: 'user', content: 'Hello'}]
  }), {
    headers: {'Content-Type': 'application/json'}
  });
}
```
