<div align="center">

# simllm

**Test your LLM gateway against realistic providers without spending a token: every major provider's API, with streaming, latency, errors and load drift, fully offline.**

[![CI](https://github.com/goodput-dev/simllm/actions/workflows/ci.yml/badge.svg)](https://github.com/goodput-dev/simllm/actions/workflows/ci.yml)
[![Licence: MIT](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![Docs](https://img.shields.io/badge/docs-simllm.goodput.dev-c6ef3a.svg)](https://simllm.goodput.dev)
[![Releases: signed + SBOM + SLSA](https://img.shields.io/badge/releases-signed%20%2B%20SBOM%20%2B%20SLSA-success)](docs/PROVENANCE.md)

[Website](https://simllm.goodput.dev) · [Docs](documentation/docs/index.md) · [Quickstart](#quickstart-in-60-seconds) · [Part of Goodput OSS](https://github.com/goodput-dev)

</div>

simllm is a synthetic upstream LLM provider. Point your gateway, SDK or test suite at it instead of OpenAI, Anthropic, Gemini, Bedrock, Cohere, Azure OpenAI or Ollama, and it answers in that provider's wire format like a real model under load: time to first token, token-by-token cadence, 429s and 500s, mid-stream aborts, refusals and cost, all drawn from distributions you configure per "provider profile". It is a single Rust binary that generates everything locally and never calls out.

<p align="center">
  <img src="docs/assets/hero.png" alt="Terminal: simllm serve starts with the demo config and lists its OpenAI- and Anthropic-compatible endpoints; a curl request with max_tokens 6 then streams a gpt-4o-mini chat completion as server-sent events, one token per chunk, six tokens, ending with finish_reason length and [DONE] (chunk ids and timestamps trimmed)" width="860">
</p>

## Why simllm

- **Find gateway bugs before your users do:** reproduce TTFT spikes, slow token streams, rate limits, server errors and aborted streams on demand, instead of waiting for a provider incident.
- **Run load tests for free:** thousands of realistic requests cost nothing, so you can test routing, retries, fallbacks and budgets as often as CI runs.
- **Get the same run twice:** a fixed seed makes latency, content and error sequences repeatable, so a flaky test is a real regression.
- **Model your own providers:** capture real traffic with `simllm proxy`, fit a profile with `simllm fit`, and replay that behaviour offline.
- **Drop it into CI with confidence:** no network calls, no telemetry, and releases are signed with an SBOM and SLSA provenance ([SECURITY.md](SECURITY.md)).

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/goodput-dev/simllm/main/install.sh | sh   # Linux, macOS
brew install goodput-dev/tap/simllm                                                     # Homebrew
docker run --rm -p 8080:8080 ghcr.io/goodput-dev/simllm                                 # container
cargo install --locked --git https://github.com/goodput-dev/simllm simllm-server simllm-traffic  # from source
```

The script downloads the release archive for your OS and CPU (static musl builds on Linux), checks its sha256 and puts `simllm` and `simllm-traffic` in `~/.local/bin` (`INSTALL_DIR` to change it, `SIMLLM_VERSION=v0.2.0` to pin). Release archives for Linux x86_64/aarch64 (gnu and musl) and macOS x86_64/arm64 are on the [releases page](https://github.com/goodput-dev/simllm/releases), each with a `.sha256`, a cosign signature and SLSA provenance. More in the [install guide](https://simllm.goodput.dev/docs/install/).

## Quickstart in 60 seconds

Start the server with the demo profiles (the config is in [`examples/demo/`](examples/demo/simllm.yaml), and inside each release archive under `examples/`):

```bash
simllm serve --config examples/demo/simllm.yaml   # listens on :8080
```

In a second terminal, send it OpenAI-style requests:

```bash
curl -s localhost:8080/v1/models

curl -sN localhost:8080/v1/chat/completions -H 'Content-Type: application/json' \
  -d '{"model":"gpt-4o-mini","stream":true,"messages":[{"role":"user","content":"Hi"}]}'
```

The `model` field picks a profile (`gpt-4`, `gpt-4o-mini`, `claude-3-sonnet`, `error-prone`, `high-load` in the demo config). Point any official SDK at `http://localhost:8080`: OpenAI (`/v1`), Anthropic, google-genai (Gemini and Vertex), boto3 `bedrock-runtime`, Cohere, `AzureOpenAI` and Ollama clients all work unchanged.

Then put some load on it with the traffic generator and watch the dashboard:

```bash
simllm-traffic -c scripts/screenshots/traffic-direct.yaml \
  --gateway-url http://127.0.0.1:8080 --duration 1m --tui
```

<p align="center">
  <img src="docs/assets/traffic-tui.png" alt="simllm-traffic dashboard 39 seconds into a steady-state run with 60 simulated users: RPS 8.5, 95.8% success, TTFT p50 422 ms and p95 2150 ms, 1986 tokens per second; per-model counts for gpt-4, gpt-4o-mini, claude-3-sonnet and error-prone with their errors; memory, CPU, threads and file descriptors of the simllm process; an RPS sparkline; and errors by code (500: 4, 429: 10)" width="860">
</p>

Everything simllm serves is also on `GET /metrics` in Prometheus format, labelled by profile, bot type and model:

<p align="center">
  <img src="docs/assets/metrics.png" alt="Terminal: curl of /metrics after a burst of requests showing simllm_errors_total by profile and HTTP code (429 and 500 from the error-prone profile), simllm_requests_total per profile for the developer bot type, and the p99 simllm_ttft_seconds per profile" width="860">
</p>

## Features

| Area | What you get |
|---|---|
| **APIs** | OpenAI chat, completions, responses, embeddings, images, audio, moderations, files, batches and models; Anthropic messages; Gemini and Vertex AI, native and through their OpenAI-compatible endpoints; Bedrock Converse and InvokeModel with event-stream framing; Cohere chat, embed and rerank; Azure OpenAI deployment routes; Ollama. See the [endpoint and dialect support table](docs/endpoints.md) |
| **Correctness** | Tool calls (streamed and not), logprobs including prompt logprobs with `echo`, usage with cached and reasoning tokens, `stream_options.include_usage`, JSON-schema output, provider-specific error bodies and rate-limit headers. Every dialect is tested in CI with its official SDK |
| **Latency** | Per-profile TTFT and inter-token latency distributions (lognormal, gamma, positive normal, negative binomial, beta), with load-aware drift: latency rises as RPS rises |
| **Failure injection** | Per-profile probabilities for HTTP 400/401/403/404/429/500/502/503/504/529, timeouts, mid-stream aborts and refusals; enforced rate limits and context windows; `x-simllm-fault` forces one per request |
| **Scripted answers** | [Fixtures](docs/fixtures.md) map request matchers to canned content, tool calls or errors; [record and replay](docs/replay.md) serves captured real traffic back offline |
| **Tokens and cost** | Output-length distributions, input overhead tokens, per-profile pricing, cost counters |
| **Bot types** | Weighted request archetypes (helpdesk, tool user, summariser, ...) that shape prompts, turn counts and refusal bias ([docs/bot-types.md](docs/bot-types.md)) |
| **Determinism** | `server.seed` makes runs repeatable; `server.seed_from_request` gives the same request the same answer every time |
| **Observability** | Prometheus `/metrics`; [OTLP GenAI traces](docs/observability.md) (one `gen_ai.*` span per simulated call, for LMStore or any OTLP backend); JSON summaries under `/artifacts/*` for CI assertions |
| **Traffic generator** | `simllm-traffic`: personas with think time, multi-turn sessions and retries; built-in scenarios (`steady-state`, `ramp-up`, `load-spike`, `fallback-test`, `routing-stress`); ratatui dashboard; JSON export ([docs/traffic-and-demo.md](docs/traffic-and-demo.md)) |
| **Profile fitting** | `simllm proxy` forwards real upstream traffic and records timing traces (and, with `--record`, whole exchanges for replay); `simllm fit` turns JSON or CSV traces into a profile YAML ([guide](documentation/docs/guides/trace-to-profile.md)) |
| **Gateway bench** | `simllm bench` brings up simllm plus LiteLLM or Portkey with Docker Compose and load-tests the pair |

### Binaries

| Binary | Commands |
|---|---|
| `simllm` | `serve`, `bench`, `fit`, `proxy` |
| `simllm-traffic` | traffic generator and dashboard |

### Crates

| Crate | Role |
|---|---|
| `simllm-server` | HTTP server and the `simllm` binary |
| `simllm-generator` | token streams, timing and synthetic content |
| `simllm-core` | config, profiles, distributions, shared types |
| `simllm-fitter` | fits profiles from traces |
| `simllm-proxy` | capture proxy in front of a real provider |
| `simllm-traffic` | load and scenario engine, ratatui TUI |
| `simllm-bench` | Docker-based gateway benchmark |
| `simllm-telemetry` | Prometheus and OpenTelemetry |
| `simllm-store` | sled-backed session and metrics store |
| `simllm-ipc` | worker pool messaging |

## Roadmap

- Speech output as opus, aac and flac ([#44](https://github.com/goodput-dev/simllm/issues/44))
- Anthropic Message Batches and Files APIs ([#45](https://github.com/goodput-dev/simllm/issues/45))
- OpenAI Realtime (WebSocket) and the remaining OpenAI surfaces ([#46](https://github.com/goodput-dev/simllm/issues/46))
- Gemini cachedContents, files and Live API ([#47](https://github.com/goodput-dev/simllm/issues/47))
- Bedrock: opt-in SigV4 verification, ApplyGuardrail, CountTokens ([#48](https://github.com/goodput-dev/simllm/issues/48))
- Replay with the recorded pacing ([#49](https://github.com/goodput-dev/simllm/issues/49))
- Multi-provider profile composition per gateway policy
- Baseline-versus-load regression reports from fitted profiles

Longer notes: [docs/roadmap.md](docs/roadmap.md).

## How it fits

simllm is part of Goodput OSS. Each tool stands on its own; they work best together.

| tool | what it does | site |
|---|---|---|
| **[ultrallm](https://github.com/goodput-dev/ultrallm)** | Run every LLM provider behind one gateway your security team will approve: OpenAI-compatible, virtual keys, budgets, caching, guardrails, tamper-evident audit and signed builds. | [ultrallm.goodput.dev](https://ultrallm.goodput.dev) |
| **[LMStore](https://github.com/goodput-dev/lmstore)** | See what your models actually did: store every trace over OTLP and query it with **LMQL**, a query language built for LLM traces. | [lmstore.goodput.dev](https://lmstore.goodput.dev) |
| **simllm** (this repo) | Test your LLM stack without paying for tokens: a synthetic provider with realistic streaming, latency, refusals and errors, fully offline. | [simllm.goodput.dev](https://simllm.goodput.dev) |
| **[lmdistill](https://github.com/goodput-dev/lmdistill)** | Research automated distillation end to end: find the workloads worth distilling, generate data from a teacher, train a student and check it before it ships. | [lmdistill.goodput.dev](https://lmdistill.goodput.dev) |
| **[route-switch](https://github.com/goodput-dev/route-switch)** | Route across providers and let prompts improve themselves: an OpenAI-compatible router with MIPROv2 prompt optimisation and per-route analytics. | [route-switch.goodput.dev](https://route-switch.goodput.dev) |
| **[goodput](https://github.com/goodput-dev/goodput)** | Drive Goodput from your terminal or scripts: workloads, receipts, guards, estimates and chat. | [docs.goodput.dev](https://docs.goodput.dev) |

simllm stands in for real providers wherever the other tools need an upstream: put it behind ultrallm or route-switch to test routing, retries and budgets in CI, and use it as the offline, keyless upstream for captures across the suite (lmdistill's screenshots use it).

## Docs and configuration

- **APIs:** [endpoint and dialect support](docs/endpoints.md), [fixtures](docs/fixtures.md), [record and replay](docs/replay.md).
- **Configuration:** [`simllm.example.yaml`](simllm.example.yaml) is a minimal annotated config; [`examples/demo/`](examples/demo/) has the five demo profiles, a LiteLLM config and traffic configs. Reference: [provider profiles](docs/provider-profiles.md), [bot types](docs/bot-types.md), [config schema](documentation/docs/reference/config-schema.md).
- **Docs site:** [simllm.goodput.dev/docs](https://simllm.goodput.dev/docs/): install, testing with SDKs, CI, fault injection, traffic and bench, metrics, API and CLI reference.
- **Tests and CI:** [`examples/ci/simllm.yaml`](examples/ci/simllm.yaml) has one fast, seeded profile per failure mode (`fast`, `always-429`, `always-500`, `flaky`, `timeout`, `hang`, `aborts`, `refuses`, `slow`); the container image ships it as `/etc/simllm/ci.yaml` (`SIMLLM_CONFIG=/etc/simllm/ci.yaml`).
- **Install:** [installation](documentation/docs/getting-started/installation.md) (release archives, building from source).
- **Gateways:** [gateway integration](docs/gateway-integration.md), [traffic generator and LiteLLM demo stack](docs/traffic-and-demo.md).
- **Operations:** [observability](docs/observability.md), [deployment](docs/deployment.md), [API reference](documentation/docs/api/index.md).
- **Trust:** [SECURITY.md](SECURITY.md), [verifying a release](docs/PROVENANCE.md), [OpenSSF credentials](docs/COMPLIANCE_OSSF.md).

The full docs site sources are in [`documentation/`](documentation/) (MkDocs).

## Development

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --workspace

# SDK conformance: official OpenAI, Anthropic, google-genai, boto3, Cohere and Ollama clients
cargo build -p simllm-server
pip install -r conformance/requirements.txt
pytest conformance
```

`scripts/screenshots/run.sh` regenerates the images in `docs/assets/` from real runs (it needs `tmux` and a headless Chromium).

### Releasing

1. Move the `[Unreleased]` entries in [CHANGELOG.md](CHANGELOG.md) under a new `## [X.Y.Z] - YYYY-MM-DD` heading and bump the crate versions.
2. Tag `vX.Y.Z` on main and push the tag (`git tag vX.Y.Z && git push origin vX.Y.Z`).
3. The release workflow builds, signs and publishes; the GitHub Release notes are that CHANGELOG.md section. If the section is missing, the release job fails.

## Contributing, security, licence

Issues and pull requests are welcome; run the three commands above before opening one. Report security problems privately through GitHub's "Report a vulnerability", not in a public issue (see [SECURITY.md](SECURITY.md)).

MIT, see [LICENSE](LICENSE). © Goodput
