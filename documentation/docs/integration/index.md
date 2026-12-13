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
│    Gateway      │  ← UltraLLM, LiteLLM, Portkey, custom
│   (optional)    │
└────────┬────────┘
         │
         ▼
┌─────────────────┐
│     SimLLM      │  ← base_url substitution
└─────────────────┘
```

SimLLM ships layered Docker Compose templates
([`docker/templates/`](https://github.com/goodput-dev/simllm/tree/main/docker/templates))
for the LiteLLM, Portkey and UltraLLM gateways, plus the native `simllm-traffic` load
generator — so you can stand up a realistic gateway-under-test stack quickly.

## Sections

| Section | Description |
|---------|-------------|
| [Gateway Setup](gateways.md) | UltraLLM, LiteLLM, Portkey, custom gateways |
| [CI/CD Testing](testing.md) | GitHub Actions, GitLab CI integration |
| [Load Testing](load-testing.md) | The `simllm-traffic` generator, plus k6/Locust |

## Quick Integration

### Direct (No Gateway)

```bash
export OPENAI_BASE_URL=http://localhost:8080/v1
export OPENAI_API_KEY=sk-simllm   # any non-empty value; SimLLM does not auth

# Your existing code works unchanged
python your_app.py
```

### With a Gateway (LiteLLM / Portkey / UltraLLM)

Point the gateway's provider `api_base` at SimLLM and run it. Using the bundled
templates:

```bash
SIMLLM_CONFIG=$(pwd)/simllm.example.yaml \
LITELLM_CONFIG=$(pwd)/docker/configs/litellm_config.yaml \
  docker compose \
    -f docker/templates/compose-base.yaml \
    -f docker/templates/compose-litellm.yaml \
    up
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
