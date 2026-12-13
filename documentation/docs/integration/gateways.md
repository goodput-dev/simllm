# Gateway Integration

Pointing an LLM gateway at SimLLM as a synthetic provider.

## Overview

SimLLM exists to test LLM gateways — the proxy layer that adds routing, load
balancing, retries, fallbacks, and budgets. Because SimLLM is OpenAI-compatible,
you integrate it by **substituting the provider base URL** for SimLLM's address
(`http://<host>:8080/v1`) and using any non-empty API key (SimLLM does not
authenticate — it is a synthetic upstream that never calls out).

This makes SimLLM the trustworthy testing companion to gateways like
[**UltraLLM**](https://github.com/goodput-dev/ultrallm), LiteLLM, and Portkey: it
exercises the gateway under realistic latency, streaming, error, and cost
behavior without spending on real providers.

```
┌────────────┐     ┌──────────────────────┐     ┌─────────────────────┐
│  Your test │────▶│  Gateway             │────▶│  SimLLM             │
│  / app     │     │  (UltraLLM, LiteLLM, │     │  base_url           │
│            │     │   Portkey, …)        │     │  http://simllm:8080 │
└────────────┘     └──────────────────────┘     └─────────────────────┘
                          routing / retries           synthetic responses
                          fallbacks / budgets         (latency, errors, cost)
```

The model name a client requests must map (through the gateway) to a SimLLM
**profile name**. SimLLM selects the profile by the model in the request.

## Ready-Made Compose Templates

SimLLM ships layered Docker Compose templates under
[`docker/templates/`](https://github.com/goodput-dev/simllm/tree/main/docker/templates):

| Template | Gateway image |
|----------|---------------|
| `compose-base.yaml` | — (SimLLM only) |
| `compose-litellm.yaml` | `ghcr.io/berriai/litellm:main-latest` |
| `compose-portkey.yaml` | `portkeyai/gateway:latest` (override with `PORTKEY_IMAGE`) |
| `compose-ultrallm.yaml` | `ghcr.io/goodput-dev/ultrallm:latest` (override with `ULTRALLM_IMAGE`) |

Each gateway overlay declares `depends_on: simllm: condition: service_healthy`,
so the gateway starts only once SimLLM passes its `/health` check.

`simllm bench --gateway litellm|portkey|ultrallm` generates an equivalent
stack itself (see [the bench command](../reference/cli.md#simllm-bench)); the
templates are for running the same stack by hand.

## LiteLLM

[LiteLLM](https://github.com/BerriAI/litellm) is a popular OpenAI-compatible
proxy. SimLLM bundles a working config at
[`docker/configs/litellm_config.yaml`](https://github.com/goodput-dev/simllm/blob/main/docker/configs/litellm_config.yaml)
that routes every model to SimLLM:

```yaml
# docker/configs/litellm_config.yaml (excerpt)
model_list:
  - model_name: gpt-4
    litellm_params:
      model: openai/gpt-4
      api_base: http://simllm:8080/v1
      api_key: sk-simllm-fake-key

  - model_name: claude-3-sonnet
    litellm_params:
      model: openai/claude-3-sonnet
      api_base: http://simllm:8080/v1
      api_key: sk-simllm-fake-key

litellm_settings:
  telemetry: false
  request_timeout: 120
  stream: true

general_settings:
  master_key: sk-simllm-bench-1234
```

Bring up SimLLM + LiteLLM:

```bash
SIMLLM_CONFIG=$(pwd)/simllm.example.yaml \
LITELLM_CONFIG=$(pwd)/docker/configs/litellm_config.yaml \
  docker compose \
    -f docker/templates/compose-base.yaml \
    -f docker/templates/compose-litellm.yaml \
    up
```

Send a request through the gateway (port 4000):

```bash
curl http://localhost:4000/v1/chat/completions \
  -H "Authorization: Bearer sk-simllm-bench-1234" \
  -H "Content-Type: application/json" \
  -d '{"model":"gpt-4","messages":[{"role":"user","content":"Hi"}]}'
```

### Testing LiteLLM Features

Drive gateway behavior by shaping the SimLLM profile. The example config defines
high-error and high-latency profiles for exactly this. The relevant config
schema:

```yaml
# simllm.yaml profile knobs that exercise a gateway
profiles:
  - name: gpt-4
    protocol: openai
    latency:
      ttft_ms:
        dist: lognormal
        p50: 800
        p95: 2500
        drift:                 # latency rises with load
          signal: rps
          points:
            - { at: 0,   add_ms: 0 }
            - { at: 100, add_ms: 2000 }
      itl_ms:
        dist: normal_pos
        mean: 30
        jitter_pct: 30
    tokens:
      output_len_tokens: { dist: negbin, mean: 250, dispersion: 0.5 }
    streaming:
      abort_midstream: { probability: 0.01 }   # exercise partial streams
    errors:
      http:
        429: { base_prob: 0.05 }               # exercise retries / fallbacks
        500: { base_prob: 0.02 }
```

| Gateway feature to test | SimLLM knob |
|-------------------------|-------------|
| Retries / fallbacks | `errors.http.429` / `errors.http.500` `base_prob` (optionally with `drift`) |
| Timeout handling | high `latency.ttft_ms` (e.g. `p50: 5000`) vs. a low gateway `request_timeout` |
| Partial-stream handling | `streaming.abort_midstream.probability` |
| Load-aware degradation | `drift` blocks on latency and error probabilities |
| Cost/budget accounting | `pricing.input_per_1k` / `pricing.output_per_1k` |

LiteLLM's own routing/fallback settings live in the LiteLLM config:

```yaml
router_settings:
  num_retries: 2
  allowed_fails: 3
  cooldown_time: 30
litellm_settings:
  fallbacks:
    - gpt-4: [gpt-4o-mini, claude-3-sonnet]
```

## Portkey

[Portkey](https://portkey.ai) is an AI gateway. Bring it up in front of SimLLM
with the bundled overlay (gateway on port 8787):

```bash
SIMLLM_CONFIG=$(pwd)/simllm.example.yaml \
  docker compose \
    -f docker/templates/compose-base.yaml \
    -f docker/templates/compose-portkey.yaml \
    up
```

The open-source Portkey gateway has no routing config file: each request says
where to go with headers. To send a request to SimLLM, set the provider to
`openai` and the custom host to SimLLM's OpenAI base URL **as the gateway
container sees it**, including `/v1`:

```bash
curl http://localhost:8787/v1/chat/completions \
  -H "Content-Type: application/json" \
  -H "x-portkey-provider: openai" \
  -H "x-portkey-custom-host: http://simllm:8080/v1" \
  -H "Authorization: Bearer sk-simllm-fake-key" \
  -d '{"model": "gpt-4", "messages": [{"role": "user", "content": "Hi"}]}'
```

Without `x-portkey-provider` (or an `x-portkey-config`), the gateway answers
every request with
`Either x-portkey-config or x-portkey-provider header is required`.
The `Authorization` value is passed on to SimLLM, which ignores it.

Newer Portkey gateway versions refuse custom hosts on private networks unless
they are listed in the comma-separated `TRUSTED_CUSTOM_HOSTS` environment
variable; the overlay sets `TRUSTED_CUSTOM_HOSTS=simllm`. If you run SimLLM
somewhere else, add that host name.

With the Portkey SDK, the same routing is:

```javascript
import Portkey from 'portkey-ai';

const portkey = new Portkey({
  baseURL: "http://localhost:8787/v1",      // the gateway
  provider: "openai",
  customHost: "http://simllm:8080/v1",      // SimLLM, as the gateway sees it
  apiKey: "sk-simllm-fake-key"
});
```

## UltraLLM

[UltraLLM](https://github.com/goodput-dev/ultrallm) is an OpenAI-compatible
gateway that reads a LiteLLM-style `model_list`. SimLLM bundles a config at
[`docker/configs/ultrallm_config.yaml`](https://github.com/goodput-dev/simllm/blob/main/docker/configs/ultrallm_config.yaml)
that routes the bench models to SimLLM, and an overlay that serves the gateway
on port 4000:

```bash
export MASTER_KEY="sk-$(openssl rand -hex 32)" JWT_SECRET="$(openssl rand -hex 32)"
SIMLLM_CONFIG=$(pwd)/simllm.example.yaml \
ULTRALLM_CONFIG=$(pwd)/docker/configs/ultrallm_config.yaml \
  docker compose \
    -f docker/templates/compose-base.yaml \
    -f docker/templates/compose-ultrallm.yaml \
    up
```

UltraLLM refuses to start with weak secrets: `MASTER_KEY` and `JWT_SECRET`
must each be at least 32 characters and must not contain placeholder words
such as `dev`, `test`, `change` or `secret`. Clients send
`Authorization: Bearer $MASTER_KEY`; the health route is `GET /health`.
`simllm bench --gateway ultrallm` generates fresh random secrets for each run.

To drive an UltraLLM you already run with `simllm-traffic`, use
`gateway_type: ultrallm` (see [Load Testing](load-testing.md)).

## Other OpenAI-Compatible Gateways

Any gateway that lets you set a provider `base_url` (or `api_base`) works the
same way. For a gateway with a LiteLLM-compatible `model_list`, point a
model's `api_base` at SimLLM:

```yaml
model_list:
  - model_name: gpt-4
    litellm_params:
      model: openai/gpt-4
      api_base: http://simllm:8080/v1   # SimLLM synthetic upstream
      api_key: sk-simllm-fake-key
```

This lets you exercise a gateway's routing, fallbacks, cost tracking, and budget
enforcement against SimLLM's synthetic latency/error/cost behavior — no real
provider spend, and no unverified dependency in your test path.

## Custom Gateways

For a bespoke gateway, point its upstream at SimLLM and forward streaming
responses:

```python
from flask import Flask, request, Response
import requests

app = Flask(__name__)
SIMLLM_URL = "http://localhost:8080"

@app.route('/v1/chat/completions', methods=['POST'])
def proxy_chat():
    # gateway logic: auth, rate limiting, retries, fallbacks ...
    resp = requests.post(
        f"{SIMLLM_URL}/v1/chat/completions",
        json=request.json,
        headers={"Content-Type": "application/json"},
        stream=True,
    )
    return Response(
        resp.iter_content(chunk_size=1024),
        status=resp.status_code,
        content_type=resp.headers.get('Content-Type'),
    )
```

## Comparing Gateway vs. Upstream Metrics

SimLLM and your gateway both emit metrics; compare them to attribute overhead:

```promql
# SimLLM-reported TTFT (upstream)
histogram_quantile(0.95, rate(simllm_ttft_seconds_bucket[5m]))

# Gateway-reported latency should be slightly higher (gateway + network)
histogram_quantile(0.95, rate(gateway_request_duration_seconds_bucket[5m]))
```

## Troubleshooting

### Gateway Not Connecting

```bash
curl http://localhost:8080/health
docker compose -f docker/templates/compose-base.yaml \
  -f docker/templates/compose-litellm.yaml exec gateway \
  curl -f http://simllm:8080/health
```

### Rate Limits / Errors Not Triggering

Error injection is probabilistic (and may scale with `drift`). Generate enough
load — for example with the bundled traffic generator (see
[Load Testing](load-testing.md)) — and confirm the profile's `errors.http`
probabilities are non-zero.

### Streaming Not Passing Through

```bash
# Direct to SimLLM
curl -N http://localhost:8080/v1/chat/completions \
  -d '{"model":"gpt-4","stream":true,"messages":[{"role":"user","content":"hi"}]}'

# Through the gateway
curl -N http://localhost:4000/v1/chat/completions \
  -H "Authorization: Bearer sk-simllm-bench-1234" \
  -d '{"model":"gpt-4","stream":true,"messages":[{"role":"user","content":"hi"}]}'
```

Both should stream tokens (`data: …` chunks ending in `data: [DONE]`).
