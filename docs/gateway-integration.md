# Gateway integration

SimLLM integrates by impersonating an upstream provider. Your gateway sends OpenAI-compatible requests to SimLLM instead of a real provider.

## Standard flow

```
Load Generator -> Gateway -> SimLLM
```

Set the gateway base URL to point at SimLLM. No SDK changes are required.

## LiteLLM example

```bash
export OPENAI_BASE_URL=http://simllm:8080
export OPENAI_API_KEY=any
```

If LiteLLM uses provider routing, set the upstream for the relevant model group to SimLLM.

## Portkey example

```bash
export PORTKEY_BASE_URL=http://simllm:8080
export PORTKEY_API_KEY=any
```

Route test traffic to the SimLLM upstream while keeping production routing intact.

## Custom gateway

- Replace the upstream host for OpenAI-style requests
- Keep headers and query params intact
- Preserve streaming semantics (SSE)

## TLS and auth

- SimLLM can run behind your gateway with mTLS or internal-only access
- API keys can be stubbed or validated locally if desired

## Common pitfalls

- Ensure the gateway does not buffer streaming responses
- Avoid retry loops at both gateway and load generator layers
- Confirm that response bodies are passed through unchanged
